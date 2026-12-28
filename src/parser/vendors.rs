//! Text backups are data, never scripts. Share the schema-1 fact builders
//! with the IOS and Junos paths. Keep platform-specific syntax local.
use super::{address, asn, attribute, device, fields, finish, interface, route_target};
use crate::model::*;
use ipnet::IpNet;
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr},
};
mod fortios;
mod panos;
mod routeros;
mod vrp;

type Parsed = (Option<Device>, Vec<Diagnostic>);

pub(super) fn detect(source: &Source) -> Option<Parsed> {
    let starts = |prefixes: &[&str]| {
        source
            .text
            .lines()
            .map(str::trim_start)
            .any(|s| prefixes.iter().any(|p| s.starts_with(p)))
    };
    let text = source.text.trim_start();
    if text.starts_with('<')
        && (text.starts_with("<?xml")
            || text.starts_with("<config")
            || text.starts_with("<response")
            || text.starts_with("<!--"))
    {
        return Some(panos::xml(source));
    }
    let (platform, parser): (&str, fn(&Source, &mut Device, &mut Vec<Diagnostic>)) = if starts(&[
        "#config-version=FG",
        "config system interface",
        "config system global",
        "config vpn ipsec phase1",
        "config router static",
        "config vdom",
        "config router bgp",
    ]) {
        ("fortios", fortios::parse)
    } else if starts(&[
        "/system identity",
        "/ip address",
        "/ipv6 address",
        "/interface ",
        "/ip ipsec ",
        "/routing bgp ",
        "/ip route",
        "/ip vrf",
        "/system/identity",
        "/ip/address",
        "/interface/",
    ]) {
        ("routeros", routeros::parse)
    } else if starts(&[
        "set deviceconfig system ",
        "set network interface ",
        "set network virtual-router ",
        "set network ike ",
        "set network tunnel ",
        "set vsys ",
        "set devices localhost.localdomain ",
    ]) {
        ("panos_set", panos::set)
    } else if starts(&[
        "set interface ethernet",
        "set interface \"ethernet",
        "set vrouter ",
        "set interface trust ",
        "set interface untrust ",
    ]) {
        ("screenos", screenos)
    } else if starts(&[
        "sysname ",
        "ip vpn-instance ",
        "interface Vlanif",
        "port default vlan ",
        "ip binding vpn-instance ",
        "!Software Version V",
        "vlan batch ",
    ]) {
        ("huawei_vrp", vrp::parse)
    } else {
        return None;
    };
    let mut dev = device(source, platform);
    let mut diagnostics = vec![];
    parser(source, &mut dev, &mut diagnostics);
    Some(finish(source, dev, diagnostics))
}

fn warn(diags: &mut Vec<Diagnostic>, code: &str, r: &SourceRef) {
    diags.push(Diagnostic::new(
        code,
        "Statement could not be fully normalized. Inspect the original source.",
        vec![r.clone()],
    ));
}

fn hostname(dev: &mut Device, n: &str, r: &SourceRef) {
    dev.name = n.into();
    dev.reference = r.clone();
}

fn context(p: &mut Interface, v: &str, r: &SourceRef) {
    p.vrf = v.into();
    attribute(p, "vrf", v, r);
}

// Quoted values can contain spaces, equals signs and escaped quotes.
// No environment expansion, expression evaluation or command execution.
fn split(s: &str) -> Option<Vec<String>> {
    let mut fields = vec![];
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' => word.push(chars.next()?),
            ch if !quoted && ch.is_whitespace() => {
                if !word.is_empty() {
                    fields.push(std::mem::take(&mut word))
                }
            }
            _ => word.push(c),
        }
    }
    if !word.is_empty() {
        fields.push(word)
    }
    (!quoted).then_some(fields)
}

fn cidr(input: &str, mask: Option<&str>) -> Option<String> {
    if let Ok(net) = input.parse::<IpNet>() {
        return Some(net.trunc().to_string());
    }
    let ip = input.parse::<IpAddr>().ok()?;
    let mask = mask?;
    let len = mask
        .parse::<u8>()
        .ok()
        .or_else(|| ipnet::ip_mask_to_prefix(mask.parse::<Ipv4Addr>().ok()?.into()).ok())?;
    Some(IpNet::new(ip, len).ok()?.trunc().to_string())
}

fn route(dev: &mut Device, vrf: &str, prefix: &str, next: &str, r: &SourceRef) {
    let key = format!("@route/{}-{}", r.line.unwrap_or(0), dev.interfaces.len());
    let p = interface(dev, &key, r);
    p.vrf = vrf.into();
    for (k, v) in [
        ("record_kind", "route"),
        ("route_prefix", prefix),
        ("route_next", next),
    ] {
        attribute(p, k, v, r);
    }
}

fn fixed(ip: &str) -> Option<IpAddr> {
    if let Ok(ip) = ip.parse::<IpAddr>() {
        return (!ip.is_unspecified()).then_some(ip);
    }
    let net = ip.parse::<IpNet>().ok()?;
    (net.prefix_len() == if net.addr().is_ipv4() { 32 } else { 128 }
        && !net.addr().is_unspecified())
    .then_some(net.addr())
}

fn target(p: &mut Interface, value: &str, r: &SourceRef) {
    if let Some(ip) = fixed(value) {
        attribute(p, "tunnel_destination", &ip.to_string(), r);
    } else {
        attribute(p, "tunnel_peer_unresolved", "dynamic_or_unspecified", r);
    }
}

fn source_context(dev: &mut Device) {
    let bindings: Vec<_> = dev
        .interfaces
        .iter()
        .filter_map(|(id, p)| {
            let src = p
                .attributes
                .get("tunnel_interface")
                .or_else(|| p.attributes.get("tunnel_source"))?;
            let underlay = dev.interfaces.get(&interface_key(&src.value))?;
            Some((id.clone(), underlay.vrf.clone(), src.reference.clone()))
        })
        .collect();
    for (id, v, r) in bindings {
        let p = dev.interfaces.get_mut(&id).unwrap();
        if !p.attributes.contains_key("tunnel_vrf") {
            attribute(p, "tunnel_vrf", &v, &r);
        }
    }
}

fn screenos(src: &Source, dev: &mut Device, d: &mut Vec<Diagnostic>) {
    for (i, line) in src.text.lines().enumerate() {
        let r = src.at(i + 1);
        let Some(tokens) = split(line) else {
            warn(d, "screenos_quotes", &r);
            continue;
        };
        let w = tokens.iter().map(String::as_str).collect::<Vec<_>>();
        match w.as_slice() {
            ["set", "hostname", n] => hostname(dev, n, &r),
            ["set", "interface", id, tail @ ..] => {
                let p = interface(dev, id, &r);
                if let Some((parent, _)) = id.split_once('.') {
                    attribute(p, "parent", parent, &r)
                }
                match tail {
                    ["zone", zone] => attribute(p, "zone", zone, &r),
                    ["tag", tag, "zone", zone] => {
                        attribute(p, "zone", zone, &r);
                        attribute(p, "dot1q", tag, &r);
                    }
                    ["ip", ip, mask @ ..] => address(p, ip, mask.first().copied(), &r, d),
                    ["manage-ip", ip] if fixed(ip).is_some() => attribute(p, "manage_ip", ip, &r),
                    ["disable"] => p.disabled = true,
                    _ => warn(d, "screenos_interface", &r),
                }
            }
            ["set", "vrouter", vr, "route", prefix, rest @ ..] => {
                if let Some(prefix) = cidr(prefix, None)
                    && let Some(next) = rest.windows(2).find(|m| m[0] == "gateway")
                {
                    route(dev, vr, &prefix, next[1], &r)
                } else {
                    warn(d, "screenos_route", &r)
                }
            }
            _ => {}
        }
    }
}
