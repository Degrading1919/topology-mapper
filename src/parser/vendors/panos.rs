//! Combine PAN-OS XML and set format before resolving named references.
use super::*;
use std::collections::BTreeSet;
type Fields = BTreeMap<String, Fact>;
#[derive(Default)]
struct Pan {
    autonomous: BTreeMap<String, (u32, SourceRef)>,
    off: BTreeSet<(String, String)>,
    neighbors: BTreeMap<(String, String, String), Fields>,
    ike: BTreeMap<String, Fields>,
    tunnels: BTreeMap<String, Fields>,
    routes: BTreeMap<(String, String), Fields>,
}
fn fact(v: &str, r: &SourceRef) -> Fact {
    Fact {
        value: v.to_string(),
        reference: r.clone(),
    }
}
fn store(map: &mut Fields, key: &str, v: &str, r: &SourceRef) {
    map.insert(key.into(), fact(v, r));
}
fn list<'a>(members: &[&'a str]) -> impl Iterator<Item = &'a str> {
    members
        .iter()
        .copied()
        .filter(|s| !matches!(*s, "[" | "]" | ""))
}

impl Pan {
    fn consume(&mut self, dev: &mut Device, w: &[&str], r: &SourceRef, d: &mut Vec<Diagnostic>) {
        match w {
            ["deviceconfig", "system", "hostname", n] => hostname(dev, n, r),
            ["network", "interface", family, tail @ ..] => {
                let (name, attrs, parent) = match tail {
                    ["units", unit, tail @ ..] => (*unit, tail, None),
                    [base, "layer3" | "layer2", "units", unit, tail @ ..] => {
                        (*unit, tail, Some(*base))
                    }
                    [base, "layer3" | "layer2", tail @ ..] | [base, tail @ ..] => {
                        (*base, tail, None)
                    }
                    _ => return,
                };
                if !matches!(
                    *family,
                    "ethernet" | "aggregate-ethernet" | "vlan" | "loopback" | "tunnel"
                ) {
                    return;
                }
                let p = interface(dev, name, r);
                attribute(p, "interface_kind", family, r);
                if let Some(parent) = parent {
                    attribute(p, "parent", parent, r)
                }
                match attrs {
                    ["ip", ip] | ["ipv6", "address", ip, ..] => address(p, ip, None, r, d),
                    ["tag", id] => attribute(p, "dot1q", id, r),
                    ["link-state", value] => p.disabled = *value == "down",
                    ["aggregate-group", name] => attribute(p, "aggregate_group", name, r),
                    ["mtu", value] => attribute(p, "mtu", value, r),
                    _ => {}
                }
            }
            ["network", "virtual-router", vr, "interface", members @ ..] => {
                for name in list(members) {
                    let p = interface(dev, name, r);
                    if p.vrf.is_empty() || p.vrf == *vr {
                        context(p, vr, r)
                    } else {
                        p.disabled = true;
                        warn(d, "panos_conflicting_vr", r)
                    }
                }
            }
            [
                "network",
                "virtual-router",
                vr,
                "protocol",
                "bgp",
                attrs @ ..,
            ] => match attrs {
                ["local-as", n] => {
                    if let Some(n) = asn(n) {
                        self.autonomous.insert(vr.to_string(), (n, r.clone()));
                    }
                }
                ["enable", "no"] => {
                    self.off.insert((vr.to_string(), String::new()));
                }
                ["peer-group", group, "enable", "no"] => {
                    self.off.insert((vr.to_string(), group.to_string()));
                }
                ["peer-group", group, "peer", name, opts @ ..] => {
                    let (k, v) = match opts {
                        ["peer-address", "ip", v] => ("ip", *v),
                        ["local-address", "ip", v] => ("local", v.split('/').next().unwrap()),
                        ["local-address", "interface", v] => ("port", *v),
                        [k @ ("peer-as" | "enable"), v] => (*k, *v),
                        _ => return,
                    };
                    store(
                        self.neighbors
                            .entry((vr.to_string(), group.to_string(), name.to_string()))
                            .or_default(),
                        k,
                        v,
                        r,
                    );
                }
                _ => {}
            },
            [
                "network",
                "virtual-router",
                vr,
                "routing-table",
                "ip" | "ipv6",
                "static-route",
                name,
                opts @ ..,
            ] => {
                let (k, v) = match opts {
                    ["destination", v] => ("dst", *v),
                    ["nexthop", "ip-address" | "ipv6-address", v] => ("next", *v),
                    ["nexthop", "discard", ..] => ("next", "Null0"),
                    ["interface", v] => ("port", *v),
                    _ => return,
                };
                store(
                    self.routes
                        .entry((vr.to_string(), name.to_string()))
                        .or_default(),
                    k,
                    v,
                    r,
                );
            }
            ["network", "ike", "gateway", name, opts @ ..] => {
                let (k, v) = match opts {
                    ["local-address", "interface", v] => ("tunnel_interface", *v),
                    ["local-address", "ip", v] => ("tunnel_source", v.split('/').next().unwrap()),
                    ["peer-address", "ip", v] => ("peer", *v),
                    ["peer-address", "dynamic" | "fqdn", ..] => ("peer", "dynamic"),
                    ["disabled", v] => ("disabled", *v),
                    _ => return,
                };
                store(self.ike.entry(name.to_string()).or_default(), k, v, r)
            }
            ["network", "tunnel", "ipsec", name, opts @ ..] => {
                let fields = self.tunnels.entry(name.to_string()).or_default();
                match opts {
                    ["auto-key", "ike-gateway", g] => {
                        if fields.get("gateway").is_some_and(|f| f.value != *g) {
                            store(fields, "multiple", "yes", r)
                        }
                        store(fields, "gateway", g, r)
                    }
                    [
                        "auto-key",
                        "proxy-id",
                        key,
                        side @ ("local" | "remote"),
                        prefix,
                    ] => {
                        if let Some(net) = cidr(prefix, None) {
                            store(fields, &format!("tunnel_selector_{side}:{key}"), &net, r)
                        }
                    }
                    [k @ ("tunnel-interface" | "disabled"), v] => store(fields, k, v, r),
                    _ => {}
                }
            }
            ["zone", zone, "network", "layer3", members @ ..]
            | ["vsys", _, "zone", zone, "network", "layer3", members @ ..] => {
                for name in list(members) {
                    attribute(interface(dev, name, r), "zone", zone, r);
                }
            }
            ["rulebase", "security" | "nat", "rules", _, ..]
            | ["vsys", _, "rulebase", "security" | "nat", "rules", _, ..] => {
                warn(d, "unmodeled_policy", r)
            }
            _ => {}
        }
    }
    fn apply(self, dev: &mut Device, d: &mut Vec<Diagnostic>) {
        for ((vr, group, _), f) in self.neighbors {
            let Some(peer) = f.get("ip") else {
                warn(d, "panos_peer", &f.values().next().unwrap().reference);
                continue;
            };
            if let (Some((local_as, start)), Some(neighbor)) =
                (self.autonomous.get(&vr), fixed(&peer.value))
            {
                let disabled = self.off.contains(&(vr.clone(), String::new()))
                    || self.off.contains(&(vr.clone(), group))
                    || f.get("enable").is_some_and(|v| v.value == "no");
                dev.peers.push(Peer {
                    vrf: vr,
                    neighbor,
                    disabled,
                    local_as: *local_as,
                    remote_as: f.get("peer-as").and_then(|n| asn(&n.value)),
                    local_source: f
                        .get("local")
                        .or_else(|| f.get("port"))
                        .map(|v| v.value.clone()),
                    references: std::iter::once(start.clone())
                        .chain(f.values().map(|v| v.reference.clone()))
                        .collect(),
                })
            } else {
                warn(d, "panos_peer", &peer.reference)
            }
        }
        for ((vr, _), f) in self.routes {
            if let Some(dst) = f.get("dst")
                && let Some(prefix) = cidr(&dst.value, None)
                && let Some(next) = f.get("next").or_else(|| f.get("port"))
            {
                route(dev, &vr, &prefix, &next.value, &next.reference)
            } else {
                warn(d, "panos_route", &f.values().next().unwrap().reference)
            }
        }
        for (_, mut f) in self.tunnels {
            if f.is_empty() {
                continue;
            }
            let Some(binding) = f.remove("tunnel-interface") else {
                warn(d, "panos_binding", &f.values().next().unwrap().reference);
                continue;
            };
            let p = interface(dev, &binding.value, &binding.reference);
            if p.attributes.contains_key("tunnel_mode") {
                p.disabled = true;
                warn(d, "panos_shared_binding", &binding.reference);
                continue;
            }
            attribute(p, "tunnel_mode", "ipsec ipv4", &binding.reference);
            p.disabled |= f.get("disabled").is_some_and(|f| f.value == "yes");
            let Some(g) = f.get("gateway") else {
                warn(d, "panos_ike_gateway", &binding.reference);
                continue;
            };
            if f.contains_key("multiple") {
                warn(d, "panos_ike_gateway", &g.reference);
                continue;
            }
            let Some(ike) = self.ike.get(&g.value) else {
                warn(d, "panos_ike_gateway", &g.reference);
                continue;
            };
            attribute(p, "tunnel_gateway", &g.value, &g.reference);
            p.disabled |= ike.get("disabled").is_some_and(|f| f.value == "yes");
            if let Some(peer) = ike.get("peer") {
                target(p, &peer.value, &peer.reference)
            }
            if let Some(src) = ike
                .get("tunnel_source")
                .or_else(|| ike.get("tunnel_interface"))
            {
                p.attributes.insert("tunnel_source".into(), src.clone());
            }
            if let Some(port) = ike.get("tunnel_interface") {
                p.attributes.insert("tunnel_interface".into(), port.clone());
            }
            p.attributes.extend(
                f.into_iter()
                    .filter(|(k, _)| k.starts_with("tunnel_selector_")),
            );
        }
        source_context(dev);
    }
}

pub(super) fn set(src: &Source, dev: &mut Device, d: &mut Vec<Diagnostic>) {
    let mut pan = Pan::default();
    for (i, s) in src.text.lines().enumerate() {
        let Some(line) = s.trim().strip_prefix("set ") else {
            continue;
        };
        let Some(tokens) = split(line) else {
            warn(d, "panos_quotes", &src.at(i + 1));
            continue;
        };
        let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
        let words = words
            .strip_prefix(&["devices", "localhost.localdomain"])
            .unwrap_or(&words);
        pan.consume(dev, words, &src.at(i + 1), d);
    }
    pan.apply(dev, d)
}

pub(super) fn xml(src: &Source) -> Parsed {
    let fail = |code| {
        (
            None,
            vec![Diagnostic::new(
                code,
                "Expected one PAN-OS firewall configuration.",
                vec![src.at(0)],
            )],
        )
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(
        &src.text,
        roxmltree::ParsingOptions {
            nodes_limit: 2_000_000,
            allow_dtd: false,
            entity_resolver: None,
        },
    ) else {
        return fail("invalid_xml");
    };
    let root = doc.root_element();
    let config = if root.has_tag_name("response") {
        root.children()
            .find(|n| n.has_tag_name("result"))
            .and_then(|r| r.children().find(|n| n.has_tag_name("config")))
    } else {
        Some(root).filter(|n| n.has_tag_name("config"))
    };
    let Some(config) = config else {
        return fail("unsupported_xml");
    };
    let entries = config
        .children()
        .filter(|n| n.has_tag_name("devices"))
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("entry"))
        .collect::<Vec<_>>();
    let [entry] = entries.as_slice() else {
        return fail("panos_device_scope");
    };
    if !entry
        .children()
        .any(|n| matches!(n.tag_name().name(), "network" | "deviceconfig" | "vsys"))
    {
        return fail("unsupported_xml");
    }
    let mut dev = device(src, "panos_xml");
    let mut d = vec![];
    let mut pan = Pan::default();
    let breaks = src
        .text
        .match_indices('\n')
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    for n in entry
        .descendants()
        .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()))
    {
        let mut path = vec![];
        let r = src.at(1 + breaks.partition_point(|i| *i < n.range().start));
        for part in n.ancestors().take_while(|a| a != entry) {
            if path.len() >= 96 {
                return fail("panos_xml_depth");
            }
            match part.tag_name().name() {
                "entry" => path.push(part.attribute("name").unwrap_or_default()),
                "member" => {}
                tag => path.push(tag),
            }
        }
        path.reverse();
        if let Some(text) = n.text().map(str::trim).filter(|s| !s.is_empty()) {
            path.push(text)
        }
        pan.consume(&mut dev, &path, &r, &mut d)
    }
    pan.apply(&mut dev, &mut d);
    finish(src, dev, d)
}
