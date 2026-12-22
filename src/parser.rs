use crate::model::*;
use ipnet::IpNet;
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr},
    path::Path,
};
mod sros;
mod vendors;
mod wan;

pub struct BuiltinAdapters;

impl Adapter for BuiltinAdapters {
    fn parse(&self, source: &Source) -> (Option<Device>, Vec<Diagnostic>) {
        if source.text.starts_with('\u{feff}') {
            let text = source.text.trim_start_matches('\u{feff}');
            return self.parse(&Source {
                name: source.name.clone(),
                text: text.into(),
                format: source.format,
                scope: source.scope.clone(),
            });
        }
        if source.format == Format::Auto
            && let Some(parsed) = vendors::detect(source)
        {
            return parsed;
        }
        if source.format == Format::Auto && sros::detect(&source.text) {
            return sros::parse(source);
        }
        if source.format == Format::Auto
            && source.text.lines().map(str::trim).any(|line| {
                matches!(
                    line,
                    "system {" | "interfaces {" | "routing-instances {" | "security {"
                )
            })
        {
            let mut device = device(source, "junos_hierarchical");
            let mut diagnostics = Vec::new();
            parse_junos(source, &mut device, &mut diagnostics, true);
            return finish(source, device, diagnostics);
        }
        let format = match source.format {
            Format::Auto
                if source.text.lines().any(|l| {
                    let l = l.trim_start();
                    [
                        "set system host-name ",
                        "set interfaces ",
                        "set routing-options ",
                        "set protocols ",
                    ]
                    .iter()
                    .any(|p| l.starts_with(p))
                }) =>
            {
                Format::JunosSet
            }
            Format::Auto
                if source.text.lines().any(|line| {
                    line.trim_start().starts_with("hostname ")
                        || line.trim_start().starts_with("interface ")
                }) =>
            {
                Format::Cli
            }
            format => format,
        };
        let mut diagnostics = Vec::new();
        let platform = match format {
            Format::Cli => "ios_style",
            Format::JunosSet => "junos_set",
            Format::Auto => {
                diagnostics.push(Diagnostic::new(
                    "unsupported_format",
                    "No adapter recognized this input.",
                    vec![source.at(0)],
                ));
                return (None, diagnostics);
            }
        };
        let mut device = device(source, platform);
        match format {
            Format::Cli => parse_cli(source, &mut device, &mut diagnostics),
            Format::JunosSet => parse_junos(source, &mut device, &mut diagnostics, false),
            Format::Auto => unreachable!(),
        }
        finish(source, device, diagnostics)
    }
}

fn device(source: &Source, platform: &str) -> Device {
    let path = Path::new(&source.name);
    let stem = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or(&source.name);
    let name = if stem.starts_with("show_") {
        path.parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or(stem)
    } else {
        stem.strip_suffix("-startup.partial").unwrap_or(stem)
    };
    Device {
        name: name.into(),
        scope: source.scope.clone(),
        platform: platform.into(),
        reference: source.at(0),
        interfaces: BTreeMap::new(),
        peers: Vec::new(),
        route_targets: Vec::new(),
    }
}

fn finish(
    source: &Source,
    device: Device,
    mut diagnostics: Vec<Diagnostic>,
) -> (Option<Device>, Vec<Diagnostic>) {
    if device.reference.line == Some(0) {
        diagnostics.push(Diagnostic::new(
            "filename_identity",
            "No configured hostname was found.",
            vec![source.at(0)],
        ));
    }
    if device.interfaces.is_empty() && device.peers.is_empty() && device.reference.line == Some(0) {
        diagnostics.push(Diagnostic::new(
            "empty_inventory",
            "No supported device facts were found.",
            vec![source.at(0)],
        ));
        return (None, diagnostics);
    }
    (Some(device), diagnostics)
}

fn interface<'a>(device: &'a mut Device, name: &str, reference: &SourceRef) -> &'a mut Interface {
    device
        .interfaces
        .entry(interface_key(name))
        .or_insert_with(|| Interface {
            name: name.into(),
            reference: reference.clone(),
            ..Interface::default()
        })
}

fn attribute(port: &mut Interface, key: &str, value: &str, reference: &SourceRef) {
    port.attributes.insert(
        key.into(),
        Fact {
            value: value.into(),
            reference: reference.clone(),
        },
    );
}

fn address(
    port: &mut Interface,
    input: &str,
    mask: Option<&str>,
    reference: &SourceRef,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let parsed = if input.contains('/') {
        input.parse::<IpNet>().ok()
    } else {
        input
            .parse::<Ipv4Addr>()
            .ok()
            .zip(mask.and_then(|s| s.parse::<Ipv4Addr>().ok()))
            .and_then(|(ip, mask)| {
                ipnet::ip_mask_to_prefix(mask.into())
                    .ok()
                    .and_then(|len| IpNet::new(ip.into(), len).ok())
            })
    };
    if let Some(net) = parsed {
        if !port
            .addresses
            .iter()
            .any(|a| a.ip == net.addr() && a.prefix_len == net.prefix_len())
        {
            port.addresses.push(Address {
                ip: net.addr(),
                prefix_len: net.prefix_len(),
                reference: reference.clone(),
            });
        }
    } else {
        diagnostics.push(Diagnostic::new(
            "invalid_address",
            "Address or prefix is dynamic or unsupported.",
            vec![reference.clone()],
        ));
    }
}

fn asn(input: &str) -> Option<u32> {
    if let Some((high, low)) = input.split_once('.') {
        return Some((high.parse::<u16>().ok()? as u32) << 16 | low.parse::<u16>().ok()? as u32);
    }
    input.parse().ok()
}

fn unsupported(words: &[&str], reference: &SourceRef, diagnostics: &mut Vec<Diagnostic>) {
    if let Some(keyword) = words.iter().find(|&&w| {
        matches!(
            w,
            "route-target"
                | "nat"
                | "isis"
                | "ospf"
                | "bgp"
                | "neighbor"
                | "evpn"
                | "vxlan"
                | "ipsec"
                | "l2vpn"
                | "mpls"
                | "apply-groups"
                | "address"
                | "switchport"
                | "standby"
                | "channel-group"
                | "tunnel"
                | "vrf"
                | "routing-instances"
                | "unnumbered"
        )
    }) {
        diagnostics.push(Diagnostic::new(
            "unmodeled_syntax",
            format!("Unsupported statement containing {keyword}."),
            vec![reference.clone()],
        ));
    }
}

// Some text exports strip indentation. Keep only unambiguous interface
// commands in that context, never a following global route or VRF definition.
fn flat_interface_command(words: &[&str]) -> bool {
    let words = words.strip_prefix(&["no"]).unwrap_or(words);
    matches!(
        words,
        ["ip" | "ipv4" | "ipv6", "address", ..]
            | [
                "switchport" | "channel-group" | "standby" | "description" | "shutdown",
                ..
            ]
            | ["ip", "vrf", "forwarding", _]
            | ["vrf", "forwarding" | "member", _]
    )
}

fn parse_cli(source: &Source, device: &mut Device, diagnostics: &mut Vec<Diagnostic>) {
    let mut port_name: Option<String> = None;
    let mut bgp = None;
    let mut neighbor = None;
    let mut vrf = "";
    let mut bgp_vrf = "";
    let mut base_bgp_vrf = "";
    let mut ospf_vrf = None;
    let mut ospf_passive = BTreeMap::new();
    let mut banner: Option<&str> = None;
    let mut peers = BTreeMap::new();
    let mut wan = wan::CliWan::default();
    for (i, raw) in source.text.lines().enumerate() {
        let reference = source.at(i + 1);
        let line = raw.trim();
        if let Some(marker) = banner {
            if line.contains(marker) {
                banner = None;
            }
            continue;
        }
        if line.is_empty() || line.starts_with(['#']) || line.starts_with("!!") {
            continue;
        }
        let words: Vec<_> = line.split_whitespace().collect();
        wan.parse(
            &words,
            raw.starts_with(char::is_whitespace),
            &reference,
            port_name.as_deref(),
        );
        if !raw.starts_with(char::is_whitespace)
            && !matches!(words[0], "exit" | "exit-address-family")
            && !(port_name.is_some() && flat_interface_command(&words))
        {
            (
                port_name,
                bgp,
                neighbor,
                vrf,
                bgp_vrf,
                base_bgp_vrf,
                ospf_vrf,
            ) = (None, None, None, "", "", "", None);
        }
        match words.as_slice() {
            ["!", ..] => {
                port_name = None;
                continue;
            }
            ["banner", _, text, ..] => {
                let marker_end = if text.starts_with('^') && text.len() > 1 {
                    2
                } else {
                    1
                };
                if let Some(marker) = text.get(..marker_end) {
                    let body = line.splitn(3, char::is_whitespace).nth(2).unwrap_or(text);
                    if body.matches(marker).count() < 2 {
                        banner = Some(marker);
                    }
                }
                continue;
            }
            ["hostname", name] => {
                device.name = (*name).into();
                device.reference = reference;
                continue;
            }
            ["interface", name, rest @ ..] => {
                let (name, rest) = match rest {
                    [id, tail @ ..]
                        if (name.eq_ignore_ascii_case("vlan")
                            || name.eq_ignore_ascii_case("port-channel"))
                            && id.parse::<u16>().is_ok() =>
                    {
                        (format!("{name} {id}"), tail)
                    }
                    _ => (name.to_string(), rest),
                };
                let port = interface(device, &name, &reference);
                port_name = Some(name);
                if let ["vrf", name] = rest {
                    port.vrf = (*name).into();
                }
                continue;
            }
            ["router", "bgp", local, rest @ ..] => {
                bgp = asn(local);
                if let ["vrf", name] = rest {
                    bgp_vrf = name;
                    base_bgp_vrf = name;
                }
                continue;
            }
            ["router", "ospf", rest @ ..] => {
                ospf_vrf = Some(match rest {
                    ["vrf", name] | [_, "vrf", name] => *name,
                    _ => "",
                });
                continue;
            }
            ["exit" | "exit-address-family"] => {
                port_name = None;
                if words[0] == "exit-address-family" {
                    bgp_vrf = base_bgp_vrf;
                }
                neighbor = None;
                continue;
            }
            _ => {}
        }
        if let Some(name) = port_name.as_deref() {
            let port = interface(device, name, &reference);
            match words.as_slice() {
                ["ip" | "ipv4" | "ipv6", "address", value, rest @ ..] => {
                    address(port, value, rest.first().copied(), &reference, diagnostics)
                }
                ["no", family @ ("ip" | "ipv4" | "ipv6"), "address"] => port
                    .addresses
                    .retain(|a| a.ip.is_ipv6() != (*family == "ipv6")),
                ["shutdown"] => port.disabled = true,
                ["no", "shutdown"] => port.disabled = false,
                ["vrf", "member" | "forwarding", name]
                | ["ip", "vrf", "forwarding", name]
                | ["vrf", name] => {
                    port.vrf = (*name).into();
                    attribute(port, "vrf", name, &reference);
                }
                ["encapsulation", "dot1q", tag, ..] => attribute(port, "dot1q", tag, &reference),
                ["tunnel", "mode", mode @ ("gre" | "ipsec"), transport, ..] => attribute(
                    port,
                    "tunnel_mode",
                    &format!("{mode} {transport}"),
                    &reference,
                ),
                [
                    "tunnel",
                    key @ ("source" | "destination" | "mode" | "vrf" | "key"),
                    value,
                    ..,
                ] => attribute(port, &format!("tunnel_{key}"), value, &reference),
                ["tunnel", "protection", "ipsec", "profile", name, ..] => {
                    attribute(port, "ipsec", "configured", &reference);
                    attribute(port, "tunnel_ipsec_profile", name, &reference)
                }
                ["switchport", "mode", mode] => {
                    attribute(port, "switchport_mode", mode, &reference)
                }
                ["switchport", "access", "vlan", vlan] => {
                    attribute(port, "access_vlan", vlan, &reference)
                }
                ["switchport", "trunk", "native", "vlan", id] => {
                    attribute(port, "native_vlan", id, &reference)
                }
                ["switchport", "trunk", "allowed", "vlan", values @ ..] if !values.is_empty() => {
                    attribute(
                        port,
                        &format!("trunk_allowed:{}", i + 1),
                        &values.join(" "),
                        &reference,
                    )
                }
                ["no", "switchport"] => attribute(port, "switchport_disabled", "true", &reference),
                [
                    "channel-group",
                    id,
                    "mode",
                    mode @ ("active" | "passive" | "on" | "auto" | "desirable"),
                ] if id.parse::<u16>().is_ok_and(|n| n > 0) => {
                    attribute(port, "channel_group", id, &reference);
                    attribute(port, "channel_mode", mode, &reference);
                }
                ["no", "channel-group", ids @ ..]
                    if ids.is_empty()
                        || matches!(ids, [id] if port.attributes.get("channel_group").is_some_and(|f| f.value == *id)) =>
                {
                    port.attributes.remove("channel_group");
                    port.attributes.remove("channel_mode");
                }
                // A virtual address is a local declaration. It does not
                // identify a physical owner, an active router or a shared LAN.
                ["standby", group, "ip", vip]
                    if group.parse::<u16>().is_ok_and(|n| n <= 4095)
                        && vip.parse::<Ipv4Addr>().is_ok() =>
                {
                    attribute(port, &format!("hsrp_ipv4:{group}"), vip, &reference);
                }
                ["no", "standby", group] | ["no", "standby", group, "ip"] => {
                    port.attributes.remove(&format!("hsrp_ipv4:{group}"));
                }
                ["no", "standby", group, "ip", vip] => {
                    let key = format!("hsrp_ipv4:{group}");
                    if port.attributes.get(&key).is_some_and(|f| f.value == *vip) {
                        port.attributes.remove(&key);
                    }
                }
                ["ip", "nat", mode @ ("inside" | "outside")] => {
                    attribute(port, "nat_role", mode, &reference)
                }
                ["ip", "nhrp", "nhs", overlay] if overlay.parse::<IpAddr>().is_ok() => attribute(
                    port,
                    &format!("nhrp_nhs:{overlay}"),
                    "configured",
                    &reference,
                ),
                ["ip", "nhrp", "map", overlay, underlay]
                    if overlay.parse::<IpAddr>().is_ok() && underlay.parse::<IpAddr>().is_ok() =>
                {
                    attribute(port, &format!("nhrp_map:{overlay}"), underlay, &reference)
                }
                ["mpls", "ip"] => attribute(port, "mpls", "enabled", &reference),
                ["no", "mpls", "ip"] => {
                    port.attributes.remove("mpls");
                }
                ["ip", "ospf", _, "area", area, ..]
                | ["ip", "router", "ospf", _, "area", area, ..] => {
                    attribute(port, "ospf_area", area, &reference)
                }
                ["ip", "ospf", "area", area, ..] => attribute(port, "ospf_area", area, &reference),
                ["ip", "ospf", "network", network] => {
                    attribute(port, "ospf_network", network, &reference)
                }
                ["ip" | "ipv4", "unnumbered", from] => {
                    attribute(port, "unnumbered", from, &reference)
                }
                ["ip", "ospf", "passive"] => attribute(port, "ospf_passive", "true", &reference),
                ["no", "ip", "ospf", "passive"] => {
                    attribute(port, "ospf_passive", "false", &reference)
                }
                ["description", ..] => {}
                _ => unsupported(&words, &reference, diagnostics),
            }
            continue;
        }
        if let Some(ospf_vrf) = ospf_vrf
            && let ["passive-interface", name] | ["no", "passive-interface", name] =
                words.as_slice()
        {
            ospf_passive.insert(
                (ospf_vrf, interface_key(name)),
                (words[0] != "no", reference),
            );
            continue;
        }
        if let Some(local_as) = bgp {
            let options = match words.as_slice() {
                ["vrf", name]
                | ["address-family", _, "vrf", name]
                | ["address-family", _, _, "vrf", name] => {
                    bgp_vrf = name;
                    neighbor = None;
                    continue;
                }
                ["neighbor", ip, options @ ..] => {
                    neighbor = ip.parse::<IpAddr>().ok();
                    options
                }
                ["remote-as" | "local-as" | "update-source" | "shutdown", ..] => words.as_slice(),
                _ => continue,
            };
            if let Some(ip) = neighbor {
                let peer = peers.entry((bgp_vrf, ip)).or_insert_with(|| Peer {
                    vrf: bgp_vrf.into(),
                    neighbor: ip,
                    local_as,
                    remote_as: None,
                    local_source: None,
                    disabled: false,
                    references: Vec::new(),
                });
                peer.references.push(reference);
                match options {
                    ["remote-as", value, ..] => peer.remote_as = asn(value),
                    ["local-as", value, ..] => {
                        if let Some(value) = asn(value) {
                            peer.local_as = value;
                        }
                    }
                    ["update-source", value, ..] => peer.local_source = Some((*value).into()),
                    ["shutdown", ..] => peer.disabled = true,
                    _ => {}
                }
            } else {
                unsupported(&words, &reference, diagnostics);
            }
            continue;
        }
        match words.as_slice() {
            ["vrf", "definition" | "instance" | "context", name] | ["ip", "vrf", name] => {
                vrf = name
            }
            [
                "route-target",
                direction @ ("import" | "export" | "both"),
                value,
                ..,
            ] if !vrf.is_empty() => route_target(device, vrf, direction, value, reference),
            _ => unsupported(&words, &reference, diagnostics),
        }
    }
    device.peers.extend(peers.into_values());
    wan.finish(device, diagnostics);
    for (name, port) in &mut device.interfaces {
        if port.attributes.contains_key("ospf_area")
            && let Some((passive, reference)) = ospf_passive
                .get(&(port.vrf.as_str(), name.clone()))
                .or_else(|| ospf_passive.get(&(port.vrf.as_str(), "default".to_owned())))
                .cloned()
        {
            attribute(
                port,
                "ospf_passive",
                if passive { "true" } else { "false" },
                &reference,
            );
        }
    }
}

fn route_target(
    device: &mut Device,
    vrf: &str,
    direction: &str,
    value: &str,
    reference: SourceRef,
) {
    device.route_targets.push(RouteTarget {
        vrf: vrf.into(),
        value: value.trim_start_matches("target:").into(),
        import: direction != "export",
        export: direction != "import",
        reference,
    });
}

#[derive(Default)]
struct Group<'a> {
    local_as: Option<u32>,
    remote_as: Option<u32>,
    source: Option<&'a str>,
    internal: bool,
    facts: Vec<SourceRef>,
    neighbors: BTreeMap<IpAddr, Group<'a>>,
}

fn parse_junos(
    source: &Source,
    device: &mut Device,
    diagnostics: &mut Vec<Diagnostic>,
    hierarchical: bool,
) {
    let mut groups = BTreeMap::<(&str, &str), Group<'_>>::new();
    let mut local_as = BTreeMap::new();
    let mut wan = wan::JunosWan::default();
    let mut records = Vec::new();
    let mut vlans = BTreeMap::new();
    if hierarchical {
        sros::commands(
            source,
            false,
            |words, line| {
                if !words.contains(&"inactive:") && !words.contains(&"replace:") {
                    records.push((words.to_vec(), line));
                }
            },
            diagnostics,
        );
    } else {
        records.extend(source.text.lines().enumerate().filter_map(|(i, raw)| {
            let raw = raw.trim_start().strip_prefix("set ")?;
            Some((raw.split_whitespace().collect::<Vec<_>>(), i + 1))
        }));
    }
    for (words, line) in &records {
        if let ["vlans", name, "vlan-id", id] = words.as_slice()
            && id.parse::<u16>().is_ok()
        {
            vlans.insert(*name, (*id, source.at(*line)));
        }
    }
    for (words, line) in records {
        let reference = source.at(line);
        let (vrf, path) = match words.as_slice() {
            ["routing-instances", vrf, tail @ ..] => (*vrf, tail),
            tail => ("", tail),
        };
        if wan.parse(path, &reference) {
            continue;
        }
        match path {
            ["system", "host-name", name] => {
                device.name = name.trim_matches('"').into();
                device.reference = reference;
            }
            ["interfaces", name, tail @ ..] => {
                let parent = interface(device, name, &reference);
                let mut port = parent;
                let statements = if let ["unit", unit, statements @ ..] = tail {
                    let full = format!("{name}.{unit}");
                    port = interface(device, &full, &reference);
                    attribute(port, "parent", name, &reference);
                    statements
                } else {
                    tail
                };
                match statements {
                    ["disable"] => port.disabled = true,
                    ["family", "inet" | "inet6", "address", prefix, ..] => {
                        address(port, prefix, None, &reference, diagnostics)
                    }
                    ["vlan-id", tag] => attribute(port, "dot1q", tag, &reference),
                    [
                        "family",
                        "ethernet-switching",
                        "interface-mode" | "port-mode",
                        mode,
                    ] => attribute(port, "switchport_mode", mode, &reference),
                    [
                        "family",
                        "ethernet-switching",
                        "vlan",
                        "members",
                        members @ ..,
                    ] => {
                        for member in members.iter().filter(|m| !matches!(**m, "[" | "]")) {
                            let id = vlans.get(member).map_or(*member, |v| v.0);
                            attribute(port, &format!("vlan_member:{id}"), id, &reference);
                        }
                    }
                    ["tunnel", key @ ("source" | "destination"), value, ..] => {
                        attribute(port, &format!("tunnel_{key}"), value, &reference)
                    }
                    _ => unsupported(statements, &reference, diagnostics),
                }
            }
            ["interface", name] if !vrf.is_empty() => {
                let port = interface(device, name, &reference);
                port.vrf = vrf.into();
                attribute(port, "vrf", vrf, &reference);
            }
            ["vlans", name, "l3-interface", svi] if vrf.is_empty() => {
                if let Some((id, r)) = vlans.get(name) {
                    let port = interface(device, svi, &reference);
                    attribute(port, "svi_vlan", id, r);
                    attribute(port, "vlan_binding", name, &reference);
                }
            }
            ["vrf-target", value] if !vrf.is_empty() => {
                route_target(device, vrf, "both", value, reference)
            }
            ["vrf-target", direction @ ("import" | "export"), value] if !vrf.is_empty() => {
                route_target(device, vrf, direction, value, reference)
            }
            ["routing-options", "autonomous-system", value, ..] => {
                local_as.insert(vrf, asn(value));
            }
            ["protocols", "bgp", "group", name, settings @ ..] => {
                let group = groups.entry((vrf, name)).or_default();
                let facts = if let ["neighbor", value, opts @ ..] = settings {
                    let Ok(ip) = value.parse() else {
                        unsupported(path, &reference, diagnostics);
                        continue;
                    };
                    (group.neighbors.entry(ip).or_default(), opts)
                } else {
                    (group, settings)
                };
                facts.0.facts.push(reference);
                match facts.1 {
                    ["local-address", value, ..] => facts.0.source = Some(value),
                    ["peer-as", value, ..] => facts.0.remote_as = asn(value),
                    ["local-as", value, ..] => facts.0.local_as = asn(value),
                    ["type", "internal"] => facts.0.internal = true,
                    _ => {}
                }
            }
            ["protocols", "mpls", "interface", name, ..] if *name != "all" => {
                attribute(
                    interface(device, name, &reference),
                    "mpls",
                    "enabled",
                    &reference,
                );
            }
            [
                "protocols",
                "ospf",
                "area",
                area,
                "interface",
                name,
                rest @ ..,
            ] if *name != "all" => {
                let port = interface(device, name, &reference);
                attribute(port, "ospf_area", area, &reference);
                if matches!(rest, ["passive" | "disable", ..]) {
                    attribute(port, "ospf_passive", "true", &reference);
                }
            }
            _ => unsupported(path, &reference, diagnostics),
        }
    }
    for port in device.interfaces.values_mut() {
        if port
            .attributes
            .get("switchport_mode")
            .is_some_and(|m| m.value == "access")
        {
            let mut members = port
                .attributes
                .iter()
                .filter(|(k, _)| k.starts_with("vlan_member:"));
            if let Some((_, fact)) = members.next()
                && members.next().is_none()
                && fact
                    .value
                    .parse::<u16>()
                    .is_ok_and(|v| (1..=4094).contains(&v))
            {
                port.attributes.insert("access_vlan".into(), fact.clone());
            }
        }
    }
    wan.finish(device, diagnostics);
    for ((vrf, _), group) in groups {
        for (ip, entry) in group.neighbors {
            let local = entry
                .local_as
                .or(group.local_as)
                .or_else(|| local_as.get(vrf).copied().flatten())
                .or_else(|| local_as.get("").copied().flatten());
            let Some(local_as) = local else {
                diagnostics.push(Diagnostic::new(
                    "missing_local_as",
                    format!("Could not resolve local AS for {ip}."),
                    entry.facts,
                ));
                continue;
            };
            device.peers.push(Peer {
                vrf: vrf.into(),
                neighbor: ip,
                local_as,
                remote_as: entry.remote_as.or(group.remote_as).or(if group.internal {
                    Some(local_as)
                } else {
                    None
                }),
                local_source: entry.source.or(group.source).map(str::to_owned),
                disabled: false,
                references: [entry.facts.as_slice(), &group.facts].concat(),
            });
        }
    }
}
