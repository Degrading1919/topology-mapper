//! Narrow normalization of WAN intent. Credentials and proposals are not
//! copied into the evidence graph.

use super::{attribute, interface};
use crate::model::*;
use ipnet::IpNet;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr},
};

type Statements = Vec<(String, SourceRef)>;
type SelectorParts = (Option<(String, SourceRef)>, Option<(String, SourceRef)>);

fn record(device: &mut Device, kind: &str, key: &str, reference: &SourceRef) -> String {
    let id = format!("@{kind}/{}", key.replace('%', "%25").replace('/', "%2f"));
    attribute(
        interface(device, &id, reference),
        "record_kind",
        kind,
        reference,
    );
    id
}

fn put(port: &mut Interface, name: &str, value: Option<&(String, SourceRef)>) {
    if let Some((value, reference)) = value {
        attribute(port, name, value, reference);
    }
}

fn selector(value: &str) -> Option<String> {
    value
        .parse::<IpNet>()
        .ok()
        .map(|net| net.trunc().to_string())
}

struct Acl {
    selectors: Statements,
    complete: bool,
}

impl Default for Acl {
    fn default() -> Self {
        Self {
            selectors: Vec::new(),
            complete: true,
        }
    }
}

impl Acl {
    fn add(&mut self, words: &[&str], reference: &SourceRef) {
        let words = if words.first().is_some_and(|w| w.parse::<u32>().is_ok()) {
            &words[1..]
        } else {
            words
        };
        if words.first() == Some(&"remark") {
            return;
        }
        let parse_net = |words: &[&str]| -> Option<(String, usize)> {
            match words {
                ["any", ..] => Some(("0.0.0.0/0".into(), 1)),
                ["host", ip, ..] => Some((format!("{}/32", ip.parse::<Ipv4Addr>().ok()?), 2)),
                [ip, wildcard, ..] => {
                    let mask = Ipv4Addr::from(!u32::from(wildcard.parse::<Ipv4Addr>().ok()?));
                    let length = ipnet::ip_mask_to_prefix(mask.into()).ok()?;
                    Some((selector(&format!("{ip}/{length}"))?, 2))
                }
                _ => None,
            }
        };
        if let ["permit", "ip", rest @ ..] = words
            && let Some((local, n)) = parse_net(rest)
            && let Some((remote, m)) = parse_net(&rest[n..])
            && n + m == rest.len()
        {
            self.selectors
                .push((format!("{local} {remote}"), reference.clone()));
        } else {
            self.complete = false;
        }
    }
}

#[derive(Default)]
struct Policy {
    peers: Statements,
    acl: Option<(String, SourceRef)>,
    dynamic: bool,
    reference: SourceRef,
}

#[derive(Default)]
struct Vxlan {
    source: Option<(String, SourceRef)>,
    mappings: BTreeMap<String, (String, SourceRef)>,
    flood: BTreeMap<String, Statements>,
}

#[derive(Default)]
pub(super) struct CliWan {
    map: Option<(String, String)>,
    acl: Option<String>,
    policies: BTreeMap<(String, String), Policy>,
    acls: BTreeMap<String, Acl>,
    bindings: Vec<(String, String, SourceRef)>,
    translations: Vec<(String, String, String, SourceRef)>,
    routes: Vec<(String, String, String, SourceRef)>,
    vxlan: BTreeMap<String, Vxlan>,
}

impl CliWan {
    pub(super) fn parse(
        &mut self,
        words: &[&str],
        indented: bool,
        reference: &SourceRef,
        port: Option<&str>,
    ) {
        if !indented {
            self.map = None;
            self.acl = None;
        }
        if indented && let Some(port) = port {
            match words {
                ["crypto", "map", name] => {
                    self.bindings
                        .push((port.into(), (*name).into(), reference.clone()))
                }
                ["vxlan", "source-interface", name] => {
                    self.vxlan.entry(port.into()).or_default().source =
                        Some(((*name).into(), reference.clone()));
                }
                ["vxlan", "vlan", vlan, "vni", value] => {
                    if vlan.parse::<u16>().is_ok_and(|v| (1..=4094).contains(&v))
                        && value
                            .parse::<u32>()
                            .is_ok_and(|v| (1..=16_777_215).contains(&v))
                    {
                        self.vxlan
                            .entry(port.into())
                            .or_default()
                            .mappings
                            .insert((*vlan).into(), ((*value).into(), reference.clone()));
                    }
                }
                ["vxlan", "vlan", vlan, "flood", "vtep", peers @ ..] => {
                    let statements = self
                        .vxlan
                        .entry(port.into())
                        .or_default()
                        .flood
                        .entry((*vlan).into())
                        .or_default();
                    statements.extend(
                        peers
                            .iter()
                            .filter(|ip| ip.parse::<IpAddr>().is_ok())
                            .map(|ip| ((*ip).into(), reference.clone())),
                    );
                }
                _ => {}
            }
        }
        match words {
            ["crypto", "map", name, sequence, "ipsec-isakmp", rest @ ..]
                if !indented && sequence.parse::<u32>().is_ok() =>
            {
                let key = ((*name).into(), (*sequence).into());
                let policy = self.policies.entry(key.clone()).or_default();
                policy.reference = reference.clone();
                policy.dynamic = matches!(rest, ["dynamic", ..]);
                self.map = Some(key);
            }
            ["set", "peer", peers @ ..] if indented => {
                if let Some(key) = &self.map {
                    self.policies.get_mut(key).unwrap().peers.extend(
                        peers
                            .iter()
                            .filter(|ip| ip.parse::<IpAddr>().is_ok())
                            .map(|ip| ((*ip).into(), reference.clone())),
                    );
                }
            }
            ["match", "address", acl] if indented => {
                if let Some(key) = &self.map {
                    self.policies.get_mut(key).unwrap().acl =
                        Some(((*acl).into(), reference.clone()));
                }
            }
            ["ip", "access-list", "extended", name] if !indented => self.acl = Some((*name).into()),
            ["access-list", name, statement @ ..] if !indented => {
                self.acls
                    .entry((*name).into())
                    .or_default()
                    .add(statement, reference);
            }
            [
                "ip",
                "nat",
                "inside",
                "source",
                "static",
                original,
                translated,
                options @ ..,
            ] if !indented => {
                if original.parse::<Ipv4Addr>().is_ok() && translated.parse::<Ipv4Addr>().is_ok() {
                    let vrf = options
                        .windows(2)
                        .find(|pair| pair[0] == "vrf")
                        .map_or("", |pair| pair[1]);
                    self.translations.push((
                        vrf.into(),
                        (*original).into(),
                        (*translated).into(),
                        reference.clone(),
                    ));
                }
            }
            ["ip", "route", rest @ ..] if !indented => {
                let (vrf, options) = match rest {
                    ["vrf", vrf, options @ ..] => (*vrf, options),
                    _ => ("", rest),
                };
                let route = match options {
                    [prefix, next, ..] if prefix.contains('/') => {
                        selector(prefix).map(|prefix| (prefix, *next))
                    }
                    [ip, mask, next, ..] => mask
                        .parse::<Ipv4Addr>()
                        .ok()
                        .and_then(|mask| {
                            ipnet::ip_mask_to_prefix(mask.into())
                                .ok()
                                .and_then(|length| selector(&format!("{ip}/{length}")))
                        })
                        .map(|prefix| (prefix, *next)),
                    _ => None,
                };
                if let Some((prefix, next)) = route {
                    self.routes
                        .push((vrf.into(), prefix, next.into(), reference.clone()));
                }
            }
            _ if indented => {
                if let Some(name) = &self.acl {
                    self.acls
                        .entry(name.clone())
                        .or_default()
                        .add(words, reference);
                }
            }
            _ => {}
        }
    }

    pub(super) fn finish(self, device: &mut Device, diagnostics: &mut Vec<Diagnostic>) {
        for (port, map, attach) in self.bindings {
            let key = interface_key(&port);
            let Some(wire) = device.interfaces.get(&key) else {
                continue;
            };
            let transport_vrf = wire.vrf.clone();
            let disabled = wire.disabled;
            for ((name, sequence), policy) in
                self.policies.iter().filter(|((name, _), _)| name == &map)
            {
                let id = record(
                    device,
                    "vpn",
                    &format!("{port}/{name}/{sequence}"),
                    &policy.reference,
                );
                let vpn = interface(device, &id, &policy.reference);
                vpn.disabled = disabled;
                attribute(vpn, "tunnel_source", &port, &attach);
                attribute(vpn, "tunnel_vrf", &transport_vrf, &attach);
                attribute(vpn, "tunnel_mode", "ipsec policy", &policy.reference);
                if let [(peer, reference)] = policy.peers.as_slice() {
                    attribute(vpn, "tunnel_destination", peer, reference);
                } else {
                    attribute(
                        vpn,
                        "tunnel_peer_unresolved",
                        if policy.dynamic {
                            "dynamic"
                        } else {
                            "missing_or_redundant"
                        },
                        &policy.reference,
                    );
                    for (i, (peer, reference)) in policy.peers.iter().enumerate() {
                        attribute(vpn, &format!("tunnel_alternate_peer:{i}"), peer, reference);
                    }
                }
                if let Some((acl, reference)) = &policy.acl {
                    attribute(vpn, "tunnel_acl", acl, reference);
                    if let Some(acl) = self.acls.get(acl) {
                        attribute(
                            vpn,
                            "tunnel_selectors_complete",
                            if acl.complete { "true" } else { "false" },
                            reference,
                        );
                        for (i, (value, reference)) in acl.selectors.iter().enumerate() {
                            attribute(vpn, &format!("tunnel_selector:{i}"), value, reference);
                        }
                    }
                }
            }
        }
        for (vrf, original, translated, reference) in self.translations {
            let id = record(
                device,
                "nat",
                &reference.line.unwrap_or_default().to_string(),
                &reference,
            );
            let entry = interface(device, &id, &reference);
            entry.vrf = vrf;
            attribute(entry, "nat_original", &original, &reference);
            attribute(entry, "nat_translated", &translated, &reference);
        }
        for (vrf, prefix, next, reference) in self.routes {
            let id = record(
                device,
                "route",
                &reference.line.unwrap_or_default().to_string(),
                &reference,
            );
            let entry = interface(device, &id, &reference);
            entry.vrf = vrf;
            attribute(entry, "route_prefix", &prefix, &reference);
            attribute(entry, "route_next", &next, &reference);
        }
        for (overlay, config) in self.vxlan {
            for (vlan, (vni, reference)) in config.mappings {
                let Some((source, source_ref)) = &config.source else {
                    diagnostics.push(Diagnostic::new(
                        "unresolved_vtep_source",
                        "VXLAN mapping has no configured source interface.",
                        vec![reference],
                    ));
                    continue;
                };
                let svi = format!("vlan{vlan}");
                let id = if device.interfaces.contains_key(&svi) {
                    svi
                } else {
                    record(device, "bridge", &format!("{overlay}/{vlan}"), &reference)
                };
                let attachment = interface(device, &id, &reference);
                attribute(attachment, "vxlan_vni", &vni, &reference);
                attribute(attachment, "vxlan_source", source, source_ref);
                attribute(attachment, "vxlan_vlan", &vlan, &reference);
                if let Some(flood) = config.flood.get(&vlan) {
                    for (i, (peer, reference)) in flood.iter().enumerate() {
                        attribute(attachment, &format!("vxlan_peer:{i}"), peer, reference);
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct Ike {
    peer: Option<(String, SourceRef)>,
    ip: Option<(String, SourceRef)>,
    external: Option<(String, SourceRef)>,
    dynamic: Option<SourceRef>,
}

#[derive(Default)]
struct JunosVpn {
    gateway: Option<(String, SourceRef)>,
    binding: Option<(String, SourceRef)>,
    selectors: BTreeMap<String, SelectorParts>,
}

#[derive(Default)]
pub(super) struct JunosWan {
    ike: BTreeMap<String, Ike>,
    vpns: BTreeMap<String, JunosVpn>,
    policy_use: BTreeSet<String>,
}

impl JunosWan {
    pub(super) fn parse(&mut self, path: &[&str], reference: &SourceRef) -> bool {
        match path {
            [
                "security",
                "ike",
                "gateway",
                name,
                key @ ("address" | "local-address" | "external-interface"),
                value,
            ] => {
                let ike = self.ike.entry((*name).into()).or_default();
                let target = match *key {
                    "address" => &mut ike.peer,
                    "local-address" => &mut ike.ip,
                    _ => &mut ike.external,
                };
                *target = Some(((*value).into(), reference.clone()));
            }
            ["security", "ike", "gateway", name, "dynamic", ..] => {
                self.ike.entry((*name).into()).or_default().dynamic = Some(reference.clone());
            }
            ["security", "ipsec", "vpn", name, "ike", "gateway", gateway] => {
                self.vpns.entry((*name).into()).or_default().gateway =
                    Some(((*gateway).into(), reference.clone()));
            }
            ["security", "ipsec", "vpn", name, "bind-interface", port] => {
                self.vpns.entry((*name).into()).or_default().binding =
                    Some(((*port).into(), reference.clone()));
            }
            [
                "security",
                "ipsec",
                "vpn",
                name,
                "traffic-selector",
                entry,
                direction @ ("local-ip" | "remote-ip"),
                prefix,
            ] if selector(prefix).is_some() => {
                let selectors = self
                    .vpns
                    .entry((*name).into())
                    .or_default()
                    .selectors
                    .entry((*entry).into())
                    .or_default();
                let target = if *direction == "local-ip" {
                    &mut selectors.0
                } else {
                    &mut selectors.1
                };
                *target = Some((selector(prefix).unwrap(), reference.clone()));
            }
            [
                "security",
                "policies",
                "from-zone",
                _,
                "to-zone",
                _,
                "policy",
                _,
                "then",
                "permit",
                "tunnel",
                "ipsec-vpn",
                name,
                ..,
            ] => {
                self.policy_use.insert((*name).into());
            }
            _ => return false,
        }
        true
    }

    pub(super) fn finish(self, device: &mut Device, diagnostics: &mut Vec<Diagnostic>) {
        let mut bindings = BTreeMap::new();
        for vpn in self.vpns.values() {
            if let Some((port, _)) = &vpn.binding {
                *bindings.entry(interface_key(port)).or_insert(0) += 1;
            }
        }
        for (name, vpn) in self.vpns {
            let Some((gateway, reference)) = vpn.gateway else {
                continue;
            };
            let Some(ike) = self.ike.get(&gateway) else {
                diagnostics.push(Diagnostic::new(
                    "unresolved_ike_gateway",
                    "VPN references an unknown IKE gateway.",
                    vec![reference],
                ));
                continue;
            };
            let (id, mode) = if let Some((binding, binding_ref)) = vpn.binding {
                if bindings[&interface_key(&binding)] > 1 {
                    diagnostics.push(Diagnostic::new(
                        "ambiguous_vpn_binding",
                        "Multiple IPsec VPNs bind the same tunnel interface.",
                        vec![binding_ref],
                    ));
                    continue;
                }
                (binding, "ipsec route")
            } else if self.policy_use.contains(&name) {
                (record(device, "vpn", &name, &reference), "ipsec policy")
            } else {
                continue;
            };
            let mut vrfs = BTreeSet::new();
            if let Some((external, _)) = &ike.external {
                let key = interface_key(external);
                for (name, port) in &device.interfaces {
                    if !port.addresses.is_empty()
                        && (*name == key
                            || port
                                .attributes
                                .get("parent")
                                .is_some_and(|parent| interface_key(&parent.value) == key))
                    {
                        vrfs.insert(port.vrf.clone());
                    }
                }
            }
            let transport_vrf = vrfs.first().cloned().unwrap_or_default();
            let port = interface(device, &id, &reference);
            attribute(port, "tunnel_mode", mode, &reference);
            attribute(port, "ipsec", "configured", &reference);
            if let Some((_, reference)) = &ike.external {
                attribute(port, "tunnel_vrf", &transport_vrf, reference);
            }
            if vrfs.len() <= 1 {
                put(
                    port,
                    "tunnel_source",
                    ike.ip.as_ref().or(ike.external.as_ref()),
                );
            } else {
                diagnostics.push(Diagnostic::new(
                    "ambiguous_tunnel_source_context",
                    "IKE external interface maps to multiple routing instances.",
                    vec![reference.clone()],
                ));
            }
            put(port, "tunnel_destination", ike.peer.as_ref());
            if let Some(reference) = &ike.dynamic {
                attribute(port, "tunnel_peer_unresolved", "dynamic", reference);
            }
            if !vpn.selectors.is_empty()
                && vpn
                    .selectors
                    .values()
                    .all(|(local, remote)| local.is_some() && remote.is_some())
            {
                attribute(port, "tunnel_selectors_complete", "true", &reference);
            }
            for (i, (local, remote)) in vpn.selectors.into_values().enumerate() {
                put(port, &format!("tunnel_selector_local:{i}"), local.as_ref());
                put(
                    port,
                    &format!("tunnel_selector_remote:{i}"),
                    remote.as_ref(),
                );
            }
        }
    }
}
