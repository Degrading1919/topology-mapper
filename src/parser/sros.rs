//! Nokia SR OS MD-CLI snapshot normalization. The classic CLI and edit
//! scripts are intentionally separate dialects.

use super::{address, asn, attribute, device, finish, interface, route_target};
use crate::model::*;
use logos::Logos;
use std::{collections::BTreeMap, net::IpAddr};

#[derive(Logos, Debug, Clone, Copy, Eq, PartialEq)]
enum Token {
    #[regex(r"[ \t\r]+|#[^\r\n]*", logos::skip)]
    #[regex(r##"[^ \t\r\n{};"#\[\]]+"##)]
    Word,
    #[regex(r#""([^"\\\r\n]|\\[^\r\n])*""#)]
    Quoted,
    #[token("{")]
    Open,
    #[token("}")]
    Close,
    #[regex(r"/\*([^*]|\*+[^*/])*\*+/")]
    Comment,
    #[regex(r"[\[\]]", logos::skip)]
    #[regex(r"[;\n]")]
    Separator,
}

pub(super) fn detect(text: &str) -> bool {
    let mut opening = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("/configure ") {
            return true;
        }
        opening |= line.starts_with("configure {");
        if opening && (line.starts_with("router \"Base\"") || line.starts_with("router Base")) {
            return true;
        }
    }
    false
}

pub(super) fn commands<'a>(
    source: &'a Source,
    line_terminated: bool,
    mut consume: impl FnMut(&[&'a str], usize),
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut lexer = Token::lexer(&source.text);
    let mut stack: Vec<usize> = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    let mut line = 1;
    let mut first_line = 1;
    let mut flat = false;
    let mut invalid = false;
    let mut pending = 0;
    while let Some(token) = lexer.next() {
        match token {
            Ok(Token::Word | Token::Quoted) => {
                let word = lexer.slice();
                if path.len() == pending {
                    first_line = line;
                }
                if path.is_empty() && word == "/configure" {
                    flat = true;
                    path.push("configure");
                } else {
                    path.push(
                        word.strip_prefix('"')
                            .and_then(|s| s.strip_suffix('"'))
                            .unwrap_or(word),
                    );
                }
            }
            Ok(Token::Open | Token::Close) if flat => {}
            Ok(Token::Open) if path.len() > pending && !invalid && stack.len() < 64 => {
                stack.push(pending);
                pending = path.len();
            }
            Ok(Token::Close) if !stack.is_empty() => {
                if !invalid && path.len() > pending {
                    consume(&path, first_line);
                }
                pending = stack.pop().unwrap();
                path.truncate(pending);
                invalid = false;
            }
            Ok(Token::Separator) => {
                let newline = lexer.slice() == "\n";
                if line_terminated || !newline || flat {
                    if !invalid && path.len() > pending {
                        consume(&path, first_line);
                    }
                    path.truncate(pending);
                    flat = false;
                    invalid = false;
                }
                line += usize::from(newline);
            }
            Ok(Token::Comment) => {
                line += lexer.slice().bytes().filter(|byte| *byte == b'\n').count()
            }
            _ => {
                diagnostics.push(Diagnostic::new(
                    "malformed_brace_command",
                    "Unexpected configuration token or structural delimiter.",
                    vec![source.at(line)],
                ));
                invalid = true;
            }
        }
    }
    if !invalid && flat && path.len() > pending {
        consume(&path, first_line);
    }
    if !stack.is_empty() {
        diagnostics.push(Diagnostic::new(
            "truncated_brace_config",
            "One or more configuration blocks were left open.",
            vec![source.at(line)],
        ));
    }
}

#[derive(Default)]
struct PeerSettings {
    group: Option<String>,
    local_as: Option<u32>,
    remote_as: Option<u32>,
    source: Option<String>,
    disabled: Option<bool>,
    refs: Vec<SourceRef>,
}

impl PeerSettings {
    fn ingest(&mut self, path: &[&str], reference: &SourceRef) {
        match path {
            ["group", name] => self.group = Some((*name).into()),
            ["local-as", value, ..] => self.local_as = asn(value),
            ["peer-as", value] => self.remote_as = asn(value),
            ["local-address", value] => self.source = Some((*value).into()),
            ["admin-state", state] => self.disabled = Some(*state == "disable"),
            _ => return,
        }
        self.refs.push(reference.clone());
    }
}

#[derive(Default)]
struct Instance {
    asn: Option<(u32, SourceRef)>,
    disabled: bool,
    bgp: PeerSettings,
    groups: BTreeMap<String, PeerSettings>,
    peers: BTreeMap<IpAddr, PeerSettings>,
    ospf: BTreeMap<String, OspfProcess>,
    ldp_off: Option<SourceRef>,
}

#[derive(Default)]
struct OspfProcess {
    disabled: bool,
    ports: BTreeMap<String, BTreeMap<String, Fact>>,
}

#[derive(Default)]
struct Primary {
    ip: Option<(String, SourceRef)>,
    length: Option<(String, SourceRef)>,
}
fn port_key(vrf: &str, name: &str) -> String {
    if vrf.is_empty() {
        return interface_key(name);
    }
    let escape = |value: &str| value.replace('%', "%25").replace('/', "%2f");
    format!("vrf:{}/{}", escape(vrf), escape(name))
}

fn logical_port<'a>(
    device: &'a mut Device,
    vrf: &str,
    name: &str,
    reference: &SourceRef,
) -> &'a mut Interface {
    device
        .interfaces
        .entry(port_key(vrf, name))
        .or_insert_with(|| Interface {
            name: name.into(),
            reference: reference.clone(),
            vrf: vrf.into(),
            ..Interface::default()
        })
}

pub(super) fn parse(source: &Source) -> (Option<Device>, Vec<Diagnostic>) {
    let mut device = device(source, "nokia_sros_mdcli");
    let mut diagnostics = Vec::new();
    let mut instances = BTreeMap::<String, Instance>::new();
    let mut primary = BTreeMap::<(String, bool), Primary>::new();
    let mut syntax = Vec::new();
    commands(
        source,
        true,
        |path, line| {
            let reference = source.at(line);
            let (vrf, tail) = match path {
                ["configure", "system", "name", name] => {
                    device.name = (*name).into();
                    device.reference = reference;
                    return;
                }
                ["configure", "port", port, tail @ ..] => {
                    let entry = interface(&mut device, port, &reference);
                    if let ["admin-state", state] = tail {
                        entry.disabled = *state == "disable";
                    }
                    return;
                }
                ["configure", "router", "Base", tail @ ..] => ("", tail),
                ["configure", "router", vrf, tail @ ..]
                | ["configure", "service", "vprn", vrf, tail @ ..] => (*vrf, tail),
                _ => return,
            };
            let instance = instances.entry(vrf.into()).or_default();
            match tail {
                ["admin-state", state] => instance.disabled = *state == "disable",
                ["autonomous-system", value] => {
                    instance.asn = asn(value).map(|value| (value, reference))
                }
                ["interface", name, setting @ ..] => {
                    let port = logical_port(&mut device, vrf, name, &reference);
                    match setting {
                        ["port", name] => {
                            attribute(port, "physical_port", name, &reference);
                            interface(&mut device, name, &reference);
                        }
                        ["sap", sap, ..] => {
                            attribute(port, "sap", sap, &reference);
                            if let Some((wire, tag)) = sap.split_once(':') {
                                if wire
                                    .bytes()
                                    .next()
                                    .is_some_and(|byte| byte.is_ascii_digit())
                                {
                                    attribute(port, "physical_port", wire, &reference);
                                }
                                attribute(port, "dot1q", tag, &reference);
                            }
                        }
                        ["admin-state", state] => port.disabled = *state == "disable",
                        ["loopback", state] => attribute(port, "loopback", state, &reference),
                        [
                            family @ ("ipv4" | "ipv6"),
                            "primary",
                            "address" | "prefix-length",
                            value,
                        ] => {
                            let entry = primary
                                .entry((port_key(vrf, name), *family == "ipv6"))
                                .or_default();
                            if setting[2] == "address" {
                                entry.ip = Some(((*value).into(), reference));
                            } else {
                                entry.length = Some(((*value).into(), reference));
                            }
                        }
                        ["ipv6", "address", ip, "prefix-length", size] => {
                            address(port, &format!("{ip}/{size}"), None, &reference, &mut syntax);
                            attribute(port, &format!("prefix_length:{ip}"), size, &reference);
                        }
                        _ => {}
                    }
                }
                ["bgp", "group", name, settings @ ..] => instance
                    .groups
                    .entry((*name).into())
                    .or_default()
                    .ingest(settings, &reference),
                ["bgp", "neighbor", address, settings @ ..] => {
                    if let Ok(ip) = address.parse::<IpAddr>() {
                        instance
                            .peers
                            .entry(ip)
                            .or_default()
                            .ingest(settings, &reference);
                    }
                }
                ["bgp", settings @ ..] => instance.bgp.ingest(settings, &reference),
                ["ospf", process, "admin-state", state] => {
                    instance.ospf.entry((*process).into()).or_default().disabled =
                        *state == "disable";
                }
                ["ospf", process, "area", area, "interface", name, rest @ ..] => {
                    logical_port(&mut device, vrf, name, &reference);
                    let facts = instance
                        .ospf
                        .entry((*process).into())
                        .or_default()
                        .ports
                        .entry(port_key(vrf, name))
                        .or_default();
                    let record = |value: &str| Fact {
                        value: value.into(),
                        reference: reference.clone(),
                    };
                    facts
                        .entry("ospf_area".into())
                        .or_insert_with(|| record(area));
                    let property = match rest {
                        ["interface-type", value] => Some(("ospf_network", *value)),
                        ["passive", value] => Some(("ospf_passive", *value)),
                        ["admin-state", value] => Some(("ospf_interface_admin_state", *value)),
                        _ => None,
                    };
                    if let Some((name, value)) = property {
                        facts.insert(name.into(), record(value));
                    }
                }
                ["ldp", "admin-state", state] => {
                    instance.ldp_off = (*state == "disable").then_some(reference);
                }
                [
                    "ldp",
                    "interface-parameters",
                    "interface",
                    name,
                    "ipv4",
                    "admin-state",
                    mode,
                ] => {
                    attribute(
                        logical_port(&mut device, vrf, name, &reference),
                        "ldp_ipv4",
                        mode,
                        &reference,
                    );
                }
                [
                    "isis",
                    _,
                    "interface",
                    name,
                    key @ ("interface-type" | "level-capability" | "passive"),
                    value,
                ] => {
                    attribute(
                        logical_port(&mut device, vrf, name, &reference),
                        &format!("isis_{key}"),
                        value,
                        &reference,
                    );
                }
                ["bgp-ipvpn", "mpls", "vrf-target", "community", value] => {
                    route_target(&mut device, vrf, "both", value, reference)
                }
                [
                    "bgp-ipvpn",
                    "mpls",
                    "vrf-target",
                    direction @ ("import" | "export"),
                    value,
                ] => route_target(&mut device, vrf, direction, value, reference),
                _ => {}
            }
        },
        &mut diagnostics,
    );
    diagnostics.extend(syntax);
    for ((key, ipv6), fields) in primary {
        let port = device
            .interfaces
            .get_mut(&key)
            .expect("primary facts require an interface");
        match (fields.ip, fields.length) {
            (Some((ip, ip_ref)), Some((length, length_ref))) => {
                if ip.parse::<IpAddr>().is_ok_and(|ip| ip.is_ipv6() == ipv6) {
                    address(
                        port,
                        &format!("{ip}/{length}"),
                        None,
                        &ip_ref,
                        &mut diagnostics,
                    );
                    attribute(port, &format!("prefix_length:{ip}"), &length, &length_ref);
                } else {
                    diagnostics.push(Diagnostic::new(
                        "invalid_address",
                        "SR OS IP address is invalid or does not match its address family.",
                        vec![ip_ref, length_ref],
                    ));
                }
            }
            (Some((_, reference)), None) | (None, Some((_, reference))) => {
                diagnostics.push(Diagnostic::new(
                    "incomplete_sros_prefix",
                    "SR OS primary address requires both address and prefix length.",
                    vec![reference],
                ));
            }
            (None, None) => {}
        }
    }
    for (vrf, instance) in instances {
        if instance.disabled {
            for port in device
                .interfaces
                .values_mut()
                .filter(|port| port.vrf == vrf)
            {
                port.disabled = true;
            }
        }
        if let Some(reference) = &instance.ldp_off {
            for port in device
                .interfaces
                .values_mut()
                .filter(|port| port.vrf == vrf && port.attributes.contains_key("ldp_ipv4"))
            {
                attribute(port, "ldp_ipv4", "disable", reference);
            }
        }
        let mut ospf_ports = BTreeMap::<String, Vec<BTreeMap<String, Fact>>>::new();
        for process in instance
            .ospf
            .into_values()
            .filter(|process| !process.disabled)
        {
            for (key, facts) in process.ports {
                if !facts
                    .get("ospf_interface_admin_state")
                    .is_some_and(|fact| fact.value == "disable")
                {
                    ospf_ports.entry(key).or_default().push(facts);
                }
            }
        }
        for (key, mut facts) in ospf_ports {
            if facts.len() == 1 {
                let port = device
                    .interfaces
                    .get_mut(&key)
                    .expect("OSPF facts require an interface");
                port.attributes.extend(facts.pop().unwrap());
            } else {
                diagnostics.push(Diagnostic::new(
                    "ambiguous_ospf_process",
                    "Multiple enabled SR OS OSPF processes reference this interface.",
                    facts
                        .iter()
                        .filter_map(|process| process.get("ospf_area"))
                        .map(|area| area.reference.clone())
                        .collect(),
                ));
            }
        }
        for (neighbor, settings) in instance.peers {
            let group = settings
                .group
                .as_ref()
                .and_then(|group| instance.groups.get(group));
            let mut refs = settings.refs;
            refs.extend(
                group
                    .into_iter()
                    .flat_map(|group| group.refs.iter().cloned()),
            );
            refs.extend(instance.bgp.refs.iter().cloned());
            let local_as = settings
                .local_as
                .or(group.and_then(|group| group.local_as))
                .or(instance.bgp.local_as)
                .or_else(|| {
                    instance.asn.as_ref().map(|(value, reference)| {
                        refs.push(reference.clone());
                        *value
                    })
                });
            let Some(local_as) = local_as else {
                diagnostics.push(Diagnostic::new(
                    "missing_local_as",
                    "SR OS BGP peer local AS could not be resolved.",
                    refs,
                ));
                continue;
            };
            device.peers.push(Peer {
                vrf: vrf.clone(),
                neighbor,
                local_as,
                remote_as: settings
                    .remote_as
                    .or(group.and_then(|group| group.remote_as))
                    .or(instance.bgp.remote_as),
                local_source: settings
                    .source
                    .or_else(|| group.and_then(|group| group.source.clone()))
                    .or_else(|| instance.bgp.source.clone()),
                disabled: instance.disabled
                    || instance.bgp.disabled.unwrap_or(false)
                    || settings
                        .disabled
                        .or_else(|| group.and_then(|group| group.disabled))
                        .unwrap_or(false),
                references: refs,
            });
        }
    }
    finish(source, device, diagnostics)
}
