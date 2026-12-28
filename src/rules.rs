use crate::model::*;
use ipnet::IpNet;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key<'a>(&'a str, &'a str);
type Pairs<'a> = BTreeMap<(Key<'a>, Key<'a>), Vec<SourceRef>>;
type DirectPairs<'a> = BTreeMap<(Key<'a>, Key<'a>, IpNet), Vec<SourceRef>>;

struct TunnelIntent<'a> {
    key: Key<'a>,
    source: Key<'a>,
    remote: IpAddr,
    locals: BTreeMap<IpAddr, Vec<SourceRef>>,
    refs: Vec<SourceRef>,
}

pub(crate) struct Rules<'a> {
    devices: &'a BTreeMap<String, Device>,
    owners: BTreeMap<IpAddr, Vec<(Key<'a>, &'a Address)>>,
    names: BTreeMap<String, Vec<&'a str>>,
}

fn property<'a>(port: &'a Interface, name: &str) -> Option<&'a str> {
    port.attributes.get(name).map(|fact| fact.value.as_str())
}

fn tunnel(port: &Interface) -> bool {
    port.attributes.contains_key("tunnel_source")
        || port.attributes.contains_key("tunnel_destination")
        || port.attributes.contains_key("tunnel_mode")
        || port.attributes.contains_key("tunnel_peer_unresolved")
}

fn tunnel_protocol(port: &Interface) -> &str {
    property(port, "tunnel_mode")
        .and_then(|mode| mode.split_whitespace().next())
        .unwrap_or("gre")
}

fn lan_attachment(port: &Interface) -> bool {
    let key = interface_key(&port.name);
    property(port, "nat_role") == Some("inside")
        || property(port, "switchport_mode") == Some("access")
        || property(port, "record_kind") == Some("bridge")
        || property(port, "vxlan_vlan").is_some()
        || property(port, "svi_vlan").is_some()
        || property(port, "interface_kind") == Some("bridge")
        || property(port, "dhcp_role") == Some("server")
        || property(port, "interface_role") == Some("lan")
        || ["vlan", "irb", "bdi", "bvi"].iter().any(|prefix| {
            key.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.starts_with(|ch: char| ch.is_ascii_digit() || ch == '.')
            })
        })
}

fn ordered<'a>(a: Key<'a>, b: Key<'a>) -> (Key<'a>, Key<'a>) {
    if a < b { (a, b) } else { (b, a) }
}

fn endpoint(key: Key<'_>) -> Endpoint {
    Endpoint::Interface {
        device: key.0.into(),
        interface: key.1.into(),
    }
}

fn edge(
    kind: RelationshipKind,
    a: Endpoint,
    b: Endpoint,
    status: Status,
    rule: &str,
    references: impl IntoIterator<Item = SourceRef>,
) -> Relationship {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let references = references
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Relationship {
        kind,
        a,
        b,
        directed: false,
        status,
        rule: rule.into(),
        references,
        attributes: BTreeMap::new(),
    }
}

fn directed(
    kind: RelationshipKind,
    a: Endpoint,
    b: Endpoint,
    status: Status,
    rule: &str,
    references: impl IntoIterator<Item = SourceRef>,
) -> Relationship {
    let mut edge = edge(kind, a.clone(), b.clone(), status, rule, references);
    (edge.a, edge.b, edge.directed) = (a, b, true);
    edge
}

fn usable(ip: IpAddr) -> bool {
    !ip.is_unspecified()
        && !ip.is_loopback()
        && !ip.is_multicast()
        && match ip {
            IpAddr::V4(ip) => !ip.is_link_local(),
            IpAddr::V6(ip) => !ip.is_unicast_link_local(),
        }
}

fn shared_prefix(a: &Address, b: &Address) -> Option<IpNet> {
    if a.ip == b.ip || a.prefix_len != b.prefix_len {
        return None;
    }
    let prefix = IpNet::new(a.ip, a.prefix_len).ok()?.trunc();
    prefix.contains(&b.ip).then_some(prefix)
}

fn ospf_facts(a: &Interface, b: &Interface) -> Option<[SourceRef; 2]> {
    let area = |value: &str| {
        value
            .parse::<u32>()
            .ok()
            .or_else(|| value.parse::<Ipv4Addr>().ok().map(u32::from))
    };
    let (a_area, b_area) = (
        a.attributes.get("ospf_area")?,
        b.attributes.get("ospf_area")?,
    );
    let (a_network, b_network) = (property(a, "ospf_network"), property(b, "ospf_network"));
    if area(&a_area.value).is_none()
        || area(&a_area.value) != area(&b_area.value)
        || property(a, "ospf_passive") == Some("true")
        || property(b, "ospf_passive") == Some("true")
        || matches!((a_network, b_network), (Some(a), Some(b)) if a != b)
    {
        return None;
    }
    Some([a_area.reference.clone(), b_area.reference.clone()])
}

impl<'a> Rules<'a> {
    pub(crate) fn new(devices: &'a BTreeMap<String, Device>) -> Self {
        let mut rules = Self {
            devices,
            owners: BTreeMap::new(),
            names: BTreeMap::new(),
        };
        for (id, device) in devices {
            rules
                .names
                .entry(device.name.to_ascii_lowercase())
                .or_default()
                .push(id);
            for (name, port) in &device.interfaces {
                let key = Key(id, name);
                if rules.enabled(key) {
                    for address in port.addresses.iter().filter(|address| usable(address.ip)) {
                        rules
                            .owners
                            .entry(address.ip)
                            .or_default()
                            .push((key, address));
                    }
                }
            }
        }
        rules
    }

    fn port(&self, key: Key<'_>) -> &'a Interface {
        &self.devices[key.0].interfaces[key.1]
    }

    fn enabled(&self, key: Key<'_>) -> bool {
        let port = self.port(key);
        let parent = property(port, "physical_port")
            .or_else(|| property(port, "parent"))
            .or_else(|| key.1.rsplit_once('.').map(|parts| parts.0));
        !port.disabled
            && !port.attributes.contains_key("invalid_dot1q")
            && !parent
                .and_then(|name| self.devices[key.0].interfaces.get(&interface_key(name)))
                .is_some_and(|base| base.disabled)
    }

    fn actual_port(&self, supplied: &Port) -> Option<Key<'a>> {
        let device = if let Some((id, _)) = self.devices.get_key_value(&supplied.device) {
            id.as_str()
        } else {
            let [id] = self
                .names
                .get(&supplied.device.to_ascii_lowercase())?
                .as_slice()
            else {
                return None;
            };
            *id
        };
        let interfaces = &self.devices[device].interfaces;
        let (name, _) = interfaces
            .get_key_value(&interface_key(&supplied.interface))
            .or_else(|| {
                let physical = physical_port_key(&supplied.interface);
                let mut matches = interfaces
                    .iter()
                    .filter(|(key, _)| physical_port_key(key) == physical);
                let first = matches.next()?;
                if matches.next().is_none() {
                    Some(first)
                } else {
                    None
                }
            })?;
        Some(Key(device, name))
    }

    pub(crate) fn physical(
        &self,
        observations: &[Observation],
        output: &mut Vec<Relationship>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Pairs<'a> {
        let mut pairs = Pairs::new();
        let mut supplied = BTreeMap::<(Endpoint, Endpoint, String), Vec<SourceRef>>::new();
        for observation in observations {
            let known_a = self.actual_port(&observation.a);
            let known_b = self.actual_port(&observation.b);
            let resolve = |port: &Port, key: Option<Key<'a>>| {
                key.map(endpoint)
                    .unwrap_or_else(|| Endpoint::UnresolvedInterface {
                        name: port.device.to_ascii_lowercase(),
                        interface: interface_key(&port.interface),
                    })
            };
            let (a, b) = (
                resolve(&observation.a, known_a),
                resolve(&observation.b, known_b),
            );
            if a == b {
                diagnostics.push(Diagnostic::new(
                    "physical_self_link",
                    "Physical observation has identical endpoints.",
                    vec![observation.reference.clone()],
                ));
                continue;
            }
            if known_a.is_none() || known_b.is_none() {
                diagnostics.push(Diagnostic::new(
                    "unresolved_observation",
                    "An observed interface did not resolve uniquely.",
                    vec![observation.reference.clone()],
                ));
            }
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            supplied
                .entry((a, b, observation.method.clone()))
                .or_default()
                .push(observation.reference.clone());
            if let (Some(a), Some(b)) = (known_a, known_b) {
                pairs
                    .entry(ordered(a, b))
                    .or_default()
                    .push(observation.reference.clone());
            }
        }
        for ((a, b, method), refs) in supplied {
            output.push(edge(
                RelationshipKind::Physical,
                a,
                b,
                Status::Observed,
                &method,
                refs,
            ));
        }
        let mut degrees = BTreeMap::new();
        for &(a, b) in pairs.keys() {
            *degrees.entry(a).or_insert(0) += 1;
            *degrees.entry(b).or_insert(0) += 1;
        }
        pairs.retain(|(a, b), refs| {
            if degrees[a] == 1 && degrees[b] == 1 {
                return true;
            }
            diagnostics.push(Diagnostic::new(
                "conflicting_observations",
                "Multiple physical claims share a port.",
                refs.clone(),
            ));
            false
        });
        pairs
    }

    fn address_matches(&self, key: Key<'_>, peer: &Peer, ip: IpAddr) -> bool {
        self.port(key).vrf == peer.vrf
            && peer.local_source.as_ref().is_none_or(|source| {
                source.parse::<IpAddr>().map_or_else(
                    |_| interface_key(source) == key.1,
                    |expected| expected == ip,
                )
            })
    }

    pub(crate) fn bgp(&self, output: &mut Vec<Relationship>) -> DirectPairs<'a> {
        type PeerKey<'a> = (&'a str, usize);
        type Candidate<'a> = (PeerKey<'a>, Key<'a>, Key<'a>);
        let mut index = BTreeMap::<(&str, &str, IpAddr), Vec<(PeerKey<'_>, &Peer)>>::new();
        let mut peer_list = BTreeMap::new();
        for (id, device) in self.devices {
            for (i, peer) in device
                .peers
                .iter()
                .enumerate()
                .filter(|(_, peer)| !peer.disabled)
            {
                let key = (id.as_str(), i);
                index
                    .entry((id, &peer.vrf, peer.neighbor))
                    .or_default()
                    .push((key, peer));
                peer_list.insert(key, peer);
            }
        }
        let mut sources = BTreeMap::<(&str, &str, bool), Vec<(Key<'_>, &Address)>>::new();
        for entries in self.owners.values() {
            for &(key, address) in entries {
                sources
                    .entry((key.0, &self.port(key).vrf, address.ip.is_ipv6()))
                    .or_default()
                    .push((key, address));
            }
        }
        let mut matches =
            BTreeMap::<PeerKey<'_>, BTreeMap<Candidate<'_>, (Option<IpNet>, Vec<SourceRef>)>>::new(
            );
        for (&local_id, &local) in &peer_list {
            let Some(local_as) = local.remote_as else {
                continue;
            };
            let Some(local_ports) =
                sources.get(&(local_id.0, &local.vrf, local.neighbor.is_ipv6()))
            else {
                continue;
            };
            for &(b, remote_address) in self.owners.get(&local.neighbor).into_iter().flatten() {
                if b.0 == local_id.0 {
                    continue;
                }
                for &(a, local_address) in local_ports {
                    if !self.address_matches(a, local, local_address.ip) {
                        continue;
                    }
                    let key = (b.0, self.port(b).vrf.as_str(), local_address.ip);
                    for &(remote_id, remote) in index.get(&key).into_iter().flatten() {
                        if remote.local_as != local_as
                            || remote.remote_as != Some(local.local_as)
                            || !self.address_matches(b, remote, remote_address.ip)
                        {
                            continue;
                        }
                        let refs = [
                            &local.references[..],
                            &remote.references[..],
                            &[
                                local_address.reference.clone(),
                                remote_address.reference.clone(),
                            ],
                        ]
                        .concat();
                        let direct = shared_prefix(local_address, remote_address);
                        matches
                            .entry(local_id)
                            .or_default()
                            .insert((remote_id, a, b), (direct, refs));
                    }
                }
            }
        }
        // Numbered parallel sessions between the same ASes often admit
        // several syntactically reciprocal permutations. Prefer on-link
        // address pairs when a peer has such a candidate.
        for candidates in matches.values_mut() {
            if candidates.values().any(|(direct, _)| direct.is_some()) {
                candidates.retain(|_, (direct, _)| direct.is_some());
            }
        }
        let mut pairs = DirectPairs::new();
        for (id, peer) in peer_list {
            let candidates = matches.get(&id);
            if let Some(candidates) = candidates.filter(|c| c.len() == 1) {
                let (&(remote, a, b), (prefix, refs)) = candidates.first_key_value().unwrap();
                if matches
                    .get(&remote)
                    .is_some_and(|entries| entries.len() == 1 && entries.contains_key(&(id, b, a)))
                {
                    if id < remote {
                        output.push(edge(
                            RelationshipKind::BgpSession,
                            endpoint(a),
                            endpoint(b),
                            Status::Candidate,
                            "reciprocal_bgp_and_address_ownership",
                            refs.clone(),
                        ));
                        if let Some(prefix) = prefix {
                            let (a, b) = ordered(a, b);
                            pairs
                                .entry((a, b, *prefix))
                                .or_default()
                                .extend(refs.clone());
                        }
                    }
                    continue;
                }
            }
            output.push(directed(
                RelationshipKind::BgpPeerReference,
                Endpoint::RoutingInstance {
                    device: id.0.into(),
                    vrf: peer.vrf.clone(),
                },
                Endpoint::UnresolvedAddress {
                    device: id.0.into(),
                    vrf: peer.vrf.clone(),
                    address: peer.neighbor,
                },
                if candidates.is_some() {
                    Status::Ambiguous
                } else {
                    Status::Unresolved
                },
                "configured_address_reference",
                peer.references.clone(),
            ));
        }
        pairs
    }

    fn tag(&self, key: Key<'_>) -> String {
        let port = self.port(key);
        if tunnel(port) {
            return "overlay".into();
        }
        property(port, "dot1q").map_or_else(|| "untagged".into(), |tag| format!("dot1q:{tag}"))
    }

    fn local_membership(
        &self,
        key: Key<'_>,
        prefix: IpNet,
        address: &Address,
        output: &mut Vec<Relationship>,
        declared: bool,
    ) {
        let port = self.port(key);
        let identity = serde_json::to_string(&[key.0, key.1]).expect("string pair is serializable");
        output.push(edge(
            RelationshipKind::PrefixMembership,
            endpoint(key),
            Endpoint::PrefixSegment {
                scope: format!("@attachment/{identity}"),
                vrf: port.vrf.clone(),
                encapsulation: self.tag(key),
                prefix: prefix.to_string(),
            },
            if declared {
                Status::Configured
            } else {
                Status::Candidate
            },
            "local_prefix_attachment",
            [address.reference.clone(), port.reference.clone()],
        ));
    }

    pub(crate) fn connected(
        &self,
        wires: &Pairs<'a>,
        peers: &DirectPairs<'a>,
        output: &mut Vec<Relationship>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let mut groups =
            BTreeMap::<(&str, &str, String, IpNet), BTreeMap<Key<'_>, &Address>>::new();
        let mut ports = BTreeMap::<Key<'_>, BTreeMap<IpNet, &Address>>::new();
        let mut children = BTreeMap::<Key<'_>, Vec<Key<'_>>>::new();
        for (device_id, device) in self.devices {
            let transport: Vec<_> = device
                .interfaces
                .values()
                .filter_map(|port| property(port, "tunnel_source"))
                .collect();
            let payload_contexts: BTreeSet<_> = device
                .interfaces
                .values()
                .filter(|port| tunnel(port))
                .map(|port| port.vrf.as_str())
                .collect();
            for (name, port) in &device.interfaces {
                let key = Key(device_id, name);
                if !self.enabled(key)
                    || name.starts_with("loopback")
                    || property(port, "loopback") == Some("true")
                    || tunnel(port)
                {
                    continue;
                }
                if let Some(parent) = property(port, "physical_port")
                    .or_else(|| property(port, "parent"))
                    .or_else(|| name.rsplit_once('.').map(|p| p.0))
                    && let Some((parent, _)) =
                        device.interfaces.get_key_value(&interface_key(parent))
                {
                    children
                        .entry(Key(device_id, parent))
                        .or_default()
                        .push(key);
                }
                for address in &port.addresses {
                    let Ok(net) = IpNet::new(address.ip, address.prefix_len) else {
                        continue;
                    };
                    let net = net.trunc();
                    if !usable(address.ip)
                        || net.prefix_len() == if address.ip.is_ipv4() { 32 } else { 128 }
                    {
                        continue;
                    }
                    if let Some(previous) = ports.entry(key).or_default().insert(net, address)
                        && previous.ip != address.ip
                    {
                        diagnostics.push(Diagnostic::new(
                            "multiple_addresses_in_prefix",
                            "An interface has multiple addresses in one prefix.",
                            vec![previous.reference.clone(), address.reference.clone()],
                        ));
                    }
                    let declared = lan_attachment(port);
                    let gateway_local = payload_contexts.contains(port.vrf.as_str())
                        && property(port, "nat_role") != Some("outside")
                        && !transport.iter().any(|source| {
                            interface_key(source) == *name
                                || port
                                    .addresses
                                    .iter()
                                    .any(|addr| source.parse::<IpAddr>().ok() == Some(addr.ip))
                        });
                    if declared || gateway_local {
                        self.local_membership(key, net, address, output, declared);
                        continue;
                    }
                    groups
                        .entry((&device.scope, &port.vrf, self.tag(key), net))
                        .or_default()
                        .insert(key, address);
                }
            }
        }
        let mut observed = BTreeSet::new();
        let mut wire_peers = BTreeMap::new();
        for (&(a, b), refs) in wires {
            let linked_a =
                std::iter::once(a).chain(children.get(&a).into_iter().flatten().copied());
            let linked_b: Vec<_> = std::iter::once(b)
                .chain(children.get(&b).into_iter().flatten().copied())
                .collect();
            for a in linked_a {
                wire_peers
                    .entry(a)
                    .or_insert_with(BTreeSet::new)
                    .extend(linked_b.iter().copied());
                for &b in &linked_b {
                    wire_peers.entry(b).or_insert_with(BTreeSet::new).insert(a);
                    if a.0 == b.0 || self.tag(a) != self.tag(b) {
                        continue;
                    }
                    for (prefix, &address_a) in ports.get(&a).into_iter().flatten() {
                        if let Some(&address_b) = ports
                            .get(&b)
                            .and_then(|p| p.get(prefix))
                            .filter(|other| other.ip != address_a.ip)
                        {
                            observed.insert((ordered(a, b), *prefix));
                            self.adjacency(
                                output,
                                a,
                                b,
                                *prefix,
                                [address_a, address_b],
                                refs,
                                Status::Inferred,
                                "wire_and_connected_prefix",
                            );
                        }
                    }
                    let (left, right) = (self.port(a), self.port(b));
                    if self.enabled(a)
                        && self.enabled(b)
                        && [left, right]
                            .iter()
                            .all(|port| property(port, "ospf_network") == Some("point-to-point"))
                        && [left, right].iter().any(|port| {
                            property(port, "unnumbered").is_some()
                                || port
                                    .addresses
                                    .iter()
                                    .all(|addr| !addr.ip.is_ipv4() || addr.prefix_len == 32)
                        })
                        && let Some(areas) = ospf_facts(left, right)
                    {
                        let evidence = [left, right]
                            .into_iter()
                            .flat_map(|port| {
                                ["ospf_network", "unnumbered"]
                                    .into_iter()
                                    .filter_map(|key| port.attributes.get(key))
                            })
                            .map(|fact| fact.reference.clone());
                        let mut link = edge(
                            RelationshipKind::OspfAdjacency,
                            endpoint(a),
                            endpoint(b),
                            Status::Candidate,
                            "observed_wire_and_ospf_unnumbered",
                            refs.iter().cloned().chain(areas).chain(evidence),
                        );
                        link.attributes
                            .insert("transport".into(), "unnumbered".into());
                        output.push(link);
                    }
                }
            }
            let (left, right) = (self.port(a), self.port(b));
            if self.enabled(a)
                && self.enabled(b)
                && [left, right].iter().all(|port| {
                    property(port, "switchport_mode") == Some("access")
                        && property(port, "switchport_disabled").is_none()
                })
                && let (Some(va), Some(vb)) = (
                    left.attributes.get("access_vlan"),
                    right.attributes.get("access_vlan"),
                )
            {
                let mut link = edge(
                    RelationshipKind::L2AccessContinuity,
                    endpoint(a),
                    endpoint(b),
                    Status::Inferred,
                    "observed_wire_and_access_config",
                    [
                        refs.as_slice(),
                        &[va.reference.clone(), vb.reference.clone()],
                    ]
                    .concat(),
                );
                link.attributes.extend([
                    ("vlan_a".into(), va.value.clone()),
                    ("vlan_b".into(), vb.value.clone()),
                ]);
                output.push(link);
            }
        }
        for (&(a, b, prefix), refs) in peers {
            let left = (
                &self.devices[a.0].scope[..],
                &self.port(a).vrf[..],
                self.tag(a),
                prefix,
            );
            let right = (
                &self.devices[b.0].scope[..],
                &self.port(b).vrf[..],
                self.tag(b),
                prefix,
            );
            if left == right
                || left.2 != right.2
                || observed.contains(&((a, b), prefix))
                || wire_peers
                    .get(&a)
                    .is_some_and(|links| wire_peers.contains_key(&b) && !links.contains(&b))
            {
                continue;
            }
            // A direct BGP match can bridge independently named local
            // contexts. A shared segment still requires segment evidence.
            if let (Some(x), Some(y)) = (groups.get(&left), groups.get(&right))
                && x.len() == 1
                && y.len() == 1
                && let (Some(&fa), Some(&fb)) = (x.get(&a), y.get(&b))
            {
                self.adjacency(
                    output,
                    a,
                    b,
                    prefix,
                    [fa, fb],
                    refs,
                    Status::Candidate,
                    "reciprocal_bgp_across_local_contexts",
                );
            }
        }
        // For wider subnets require reciprocal next hops, plus at least
        // one host route to a unique address of the opposite router.
        let mut routes = BTreeMap::<(&str, &str, IpAddr), Vec<(&SourceRef, IpNet)>>::new();
        for (id, device) in self.devices {
            for p in device.interfaces.values().filter(|p| !p.disabled) {
                if let Some(next) = p.attributes.get("route_next")
                    && let Ok(ip) = next.value.parse()
                    && let Some(net) = property(p, "route_prefix").and_then(|s| s.parse().ok())
                {
                    routes
                        .entry((id, &p.vrf, ip))
                        .or_default()
                        .push((&next.reference, net));
                }
            }
        }
        for ((_, vrf, _, prefix), members) in groups {
            if members
                .keys()
                .map(|key| key.0)
                .collect::<BTreeSet<_>>()
                .len()
                < 2
            {
                continue;
            }
            let two_point = matches!(prefix, IpNet::V4(net) if net.prefix_len() >= 30)
                || matches!(prefix, IpNet::V6(net) if net.prefix_len() == 127);
            let ambiguous = members
                .values()
                .map(|a| a.ip)
                .collect::<BTreeSet<_>>()
                .len()
                != members.len()
                || (two_point && members.len() > 2);
            if ambiguous {
                diagnostics.push(Diagnostic::new(
                    "ambiguous_prefix",
                    format!("Multiple assignments can explain {prefix}."),
                    members.values().map(|a| a.reference.clone()).collect(),
                ));
            } else if members.len() == 2 {
                let mut list = members.iter();
                let (&a, &x) = list.next().unwrap();
                let (&b, &y) = list.next().unwrap();
                let pair = ordered(a, b);
                if observed.contains(&(pair, prefix)) {
                    continue;
                }
                let protocol = peers.get(&(pair.0, pair.1, prefix));
                let static_refs = (|| {
                    if two_point
                        || protocol.is_some()
                        || self.owners.get(&x.ip)?.len() != 1
                        || self.owners.get(&y.ip)?.len() != 1
                    {
                        return None;
                    }
                    let forward = routes.get(&(a.0, vrf, y.ip))?;
                    let reverse = routes.get(&(b.0, vrf, x.ip))?;
                    for (entries, peer) in [(forward, b), (reverse, a)] {
                        for (via, net) in entries {
                            let ip = net.addr();
                            if ip.is_ipv4() != x.ip.is_ipv4()
                                || prefix.contains(&ip)
                                || net.prefix_len() != if ip.is_ipv4() { 32 } else { 128 }
                            {
                                continue;
                            }
                            if let Some([(owner, addr)]) = self.owners.get(&ip).map(Vec::as_slice)
                                && owner.0 == peer.0
                                && self.port(*owner).vrf == vrf
                            {
                                return Some(vec![
                                    forward[0].0.clone(),
                                    reverse[0].0.clone(),
                                    (*via).clone(),
                                    addr.reference.clone(),
                                ]);
                            }
                        }
                    }
                    None
                })();
                if two_point || protocol.is_some() || static_refs.is_some() {
                    if let (Some(left), Some(_)) = (wire_peers.get(&a), wire_peers.get(&b))
                        && !left.contains(&b)
                    {
                        diagnostics.push(Diagnostic::new(
                            "prefix_may_be_indirect",
                            format!(
                                "Supplied wires do not directly connect endpoints for {prefix}."
                            ),
                            vec![x.reference.clone(), y.reference.clone()],
                        ));
                        continue;
                    }
                    let (refs, rule) = match (two_point, protocol, static_refs.as_deref()) {
                        (false, Some(refs), _) => {
                            (refs.as_slice(), "reciprocal_bgp_and_connected_prefix")
                        }
                        (false, None, Some(refs)) => {
                            (refs, "reciprocal_static_next_hops_and_host_route")
                        }
                        _ => (&[][..], "point_to_point_prefix"),
                    };
                    self.adjacency(output, a, b, prefix, [x, y], refs, Status::Candidate, rule);
                    continue;
                }
            }
            for (port, address) in members {
                self.local_membership(port, prefix, address, output, false);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn adjacency(
        &self,
        output: &mut Vec<Relationship>,
        a: Key<'a>,
        b: Key<'a>,
        prefix: IpNet,
        addresses: [&Address; 2],
        other: &[SourceRef],
        status: Status,
        rule: &str,
    ) {
        let refs = addresses
            .into_iter()
            .map(|a| a.reference.clone())
            .chain(other.iter().cloned())
            .collect::<Vec<_>>();
        let mut link = edge(
            RelationshipKind::RoutedAdjacency,
            endpoint(a),
            endpoint(b),
            status,
            rule,
            refs.clone(),
        );
        link.attributes.insert("prefix".into(), prefix.to_string());
        output.push(link);
        let (x, y) = (self.port(a), self.port(b));
        for (name, kind) in [
            ("mpls", RelationshipKind::MplsCapableLink),
            ("ldp_ipv4", RelationshipKind::MplsCapableLink),
        ] {
            let (Some(fa), Some(fb)) = (x.attributes.get(name), y.attributes.get(name)) else {
                continue;
            };
            let compatible = if name == "mpls" {
                fa.value == fb.value
            } else {
                matches!(prefix, IpNet::V4(_)) && fa.value == "enable" && fb.value == "enable"
            };
            if compatible {
                output.push(edge(
                    kind,
                    endpoint(a),
                    endpoint(b),
                    Status::Candidate,
                    if name == "mpls" {
                        "matching_interface_configuration"
                    } else {
                        "matching_ldp_configuration"
                    },
                    [
                        refs.as_slice(),
                        &[fa.reference.clone(), fb.reference.clone()],
                    ]
                    .concat(),
                ));
            }
        }
        if matches!(prefix, IpNet::V4(_))
            && let Some(areas) = ospf_facts(x, y)
        {
            output.push(edge(
                RelationshipKind::OspfAdjacency,
                endpoint(a),
                endpoint(b),
                Status::Candidate,
                "matching_interface_configuration",
                refs.into_iter().chain(areas),
            ));
        }
    }

    pub(crate) fn tunnels(
        &self,
        output: &mut Vec<Relationship>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let observed_transport: BTreeSet<_> = output
            .iter()
            .filter(|edge| {
                edge.kind == RelationshipKind::RoutedAdjacency
                    && edge.status == Status::Inferred
                    && edge.rule == "wire_and_connected_prefix"
            })
            .filter_map(|edge| {
                let Endpoint::Interface {
                    device: a,
                    interface: x,
                } = &edge.a
                else {
                    return None;
                };
                let Endpoint::Interface {
                    device: b,
                    interface: y,
                } = &edge.b
                else {
                    return None;
                };
                let (a_id, a_device) = self.devices.get_key_value(a)?;
                let (b_id, b_device) = self.devices.get_key_value(b)?;
                let (x, _) = a_device.interfaces.get_key_value(x)?;
                let (y, _) = b_device.interfaces.get_key_value(y)?;
                Some(ordered(Key(a_id, x), Key(b_id, y)))
            })
            .collect();
        let mut intents = Vec::<TunnelIntent<'_>>::new();
        for (device_id, device) in self.devices {
            let aliases: Vec<_> = device
                .interfaces
                .values()
                .filter_map(|record| {
                    let from = property(record, "nat_original")?.parse::<IpAddr>().ok()?;
                    let to = record.attributes.get("nat_translated")?;
                    Some((
                        record.vrf.as_str(),
                        from,
                        to.value.parse::<IpAddr>().ok()?,
                        to.reference.clone(),
                    ))
                })
                .collect();
            for (name, interface) in &device.interfaces {
                let key = Key(device_id, name);
                if !self.enabled(key) || !tunnel(interface) {
                    continue;
                }
                let mut refs: Vec<_> = interface
                    .attributes
                    .iter()
                    .filter(|(name, _)| name.starts_with("tunnel_"))
                    .map(|(_, fact)| fact.reference.clone())
                    .collect();
                let destination = property(interface, "tunnel_destination")
                    .and_then(|s| s.parse::<IpAddr>().ok());
                // The configured local binding is useful even for a dynamic
                // peer. Without a known address family require uniqueness
                // across both families.
                let family = destination.map(|ip| ip.is_ipv4()).or_else(|| {
                    (property(interface, "tunnel_mode") == Some("gre multipoint")).then_some(true)
                });
                let local = self.tunnel_sources(key, family);
                if let Some((&(transport, local_ip), address)) =
                    local.first_key_value().filter(|_| local.len() == 1)
                {
                    refs.push(address.reference.clone());
                    let mut source_edge = directed(
                        RelationshipKind::TunnelSource,
                        endpoint(key),
                        endpoint(transport),
                        Status::Configured,
                        "resolved_local_source",
                        refs.clone(),
                    );
                    source_edge
                        .attributes
                        .insert("source_ip".into(), local_ip.to_string());
                    output.push(source_edge);
                }
                let Some(destination) = destination else {
                    diagnostics.push(Diagnostic::new("unresolved_tunnel_peer",
                        "Tunnel remote endpoint is dynamic, non-IP, or absent in the supplied configuration.", refs));
                    continue;
                };
                let vrf = property(interface, "tunnel_vrf").unwrap_or("");
                if local.len() != 1 {
                    output.push(self.tunnel_reference(
                        key,
                        vrf,
                        destination,
                        refs,
                        local.len() > 1,
                    ));
                    continue;
                }
                let ((transport, local_ip), _) = local.into_iter().next().unwrap();
                let mut locals = BTreeMap::from([(local_ip, Vec::new())]);
                if tunnel_protocol(interface) == "ipsec" {
                    for (nat_vrf, original, translated, reference) in &aliases {
                        if *nat_vrf == vrf && *original == local_ip && *translated != local_ip {
                            locals
                                .entry(*translated)
                                .or_default()
                                .push(reference.clone());
                        }
                    }
                }
                intents.push(TunnelIntent {
                    key,
                    source: transport,
                    remote: destination,
                    locals,
                    refs,
                });
            }
        }
        let mut by_remote = BTreeMap::<IpAddr, Vec<usize>>::new();
        for (i, intent) in intents.iter().enumerate() {
            by_remote.entry(intent.remote).or_default().push(i);
        }
        let mut choices = vec![BTreeSet::new(); intents.len()];
        for (i, a) in intents.iter().enumerate() {
            let x = self.port(a.key);
            for local in a.locals.keys() {
                for &j in by_remote.get(local).into_iter().flatten() {
                    let b = &intents[j];
                    let y = self.port(b.key);
                    if a.key.0 != b.key.0
                        && a.remote != *local
                        && b.locals.contains_key(&a.remote)
                        && tunnel_protocol(x) == tunnel_protocol(y)
                        && property(x, "tunnel_key") == property(y, "tunnel_key")
                        && (tunnel_protocol(x) != "gre"
                            || property(x, "ipsec").is_some() == property(y, "ipsec").is_some())
                    {
                        choices[i].insert(j);
                    }
                }
            }
        }
        for (i, a) in intents.iter().enumerate() {
            let supports = |&j: &usize| {
                let b = &intents[j];
                observed_transport.contains(&ordered(a.source, b.source))
                    && a.locals[&b.remote].is_empty()
                    && b.locals[&a.remote].is_empty()
                    && self.port(a.source).addresses.iter().any(|address| {
                        IpNet::new(address.ip, address.prefix_len)
                            .is_ok_and(|net| net.contains(&a.remote))
                    })
                    && self.port(b.source).addresses.iter().any(|address| {
                        IpNet::new(address.ip, address.prefix_len)
                            .is_ok_and(|net| net.contains(&b.remote))
                    })
            };
            if choices[i].iter().any(supports) {
                choices[i].retain(supports);
            }
        }
        let mut matched = BTreeSet::new();
        let mut carriers = Pairs::new();
        loop {
            let eligible = |i: usize| {
                let a = &intents[i];
                choices[i]
                    .iter()
                    .copied()
                    .filter(|&j| {
                        let b = &intents[j];
                        if matched.contains(&j) {
                            return false;
                        }
                        let (outer_a, outer_b) =
                            (tunnel(self.port(a.source)), tunnel(self.port(b.source)));
                        (!outer_a && !outer_b)
                            || (outer_a
                                && outer_b
                                && carriers.contains_key(&ordered(a.source, b.source)))
                    })
                    .collect::<Vec<_>>()
            };
            let mut round = Vec::new();
            for i in (0..intents.len()).filter(|i| !matched.contains(i)) {
                if let [j] = eligible(i).as_slice()
                    && i < *j
                    && eligible(*j) == [i]
                {
                    round.push((i, *j));
                }
            }
            if round.is_empty() {
                break;
            }
            for (i, j) in round {
                let (a, b) = (&intents[i], &intents[j]);
                let carrier = carriers.get(&ordered(a.source, b.source));
                let (a_alias, b_alias) = (&a.locals[&b.remote], &b.locals[&a.remote]);
                let refs = a
                    .refs
                    .iter()
                    .chain(&b.refs)
                    .chain(a_alias)
                    .chain(b_alias)
                    .chain(carrier.into_iter().flatten())
                    .cloned()
                    .collect::<Vec<_>>();
                let mut link = edge(
                    RelationshipKind::Tunnel,
                    endpoint(a.key),
                    endpoint(b.key),
                    Status::Candidate,
                    "reciprocal_tunnel_endpoints",
                    refs.clone(),
                );
                link.attributes
                    .insert("protocol".into(), tunnel_protocol(self.port(a.key)).into());
                if carrier.is_some() {
                    link.attributes.insert("transport".into(), "nested".into());
                }
                if !(a_alias.is_empty() && b_alias.is_empty()) {
                    link.attributes
                        .insert("nat".into(), "configured_static_alias".into());
                }
                output.push(link);
                carriers.insert(ordered(a.key, b.key), refs);
                matched.extend([i, j]);
            }
        }
        for (i, intent) in intents
            .iter()
            .enumerate()
            .filter(|(i, _)| !matched.contains(i))
        {
            let vrf = property(self.port(intent.key), "tunnel_vrf").unwrap_or("");
            output.push(self.tunnel_reference(
                intent.key,
                vrf,
                intent.remote,
                intent.refs.clone(),
                !choices[i].is_empty(),
            ));
        }
        self.multipoint_tunnels(output);
    }

    fn tunnel_sources(
        &self,
        key: Key<'a>,
        ipv4: Option<bool>,
    ) -> BTreeMap<(Key<'a>, IpAddr), &'a Address> {
        let interface = self.port(key);
        let vrf = property(interface, "tunnel_vrf").unwrap_or("");
        let source = property(interface, "tunnel_source");
        let source_address = source.and_then(|value| value.parse::<IpAddr>().ok());
        let source_port = source.map(interface_key);
        let bound = property(interface, "tunnel_interface").map(interface_key);
        let mut result = BTreeMap::new();
        for (name, port) in &self.devices[key.0].interfaces {
            let candidate = Key(key.0, name);
            // A VPN bound to the same WAN port is not a second WAN
            // address. Only an explicit tunnel source can select it.
            let child = !tunnel(port)
                && property(port, "parent").is_some_and(|parent| {
                    source_port.as_deref() == Some(interface_key(parent).as_str())
                });
            if candidate == key
                || port.vrf != vrf
                || !self.enabled(candidate)
                || (source_address.is_some() && bound.as_ref().is_some_and(|id| id != name))
                || (source_address.is_none() && source_port.as_deref() != Some(name) && !child)
            {
                continue;
            }
            for address in &port.addresses {
                let ip = address.ip;
                if ipv4.is_none_or(|v4| ip.is_ipv4() == v4)
                    && usable(ip)
                    && source_address.is_none_or(|explicit| explicit == ip)
                {
                    result.insert((candidate, ip), address);
                }
            }
        }
        result
    }

    fn multipoint_tunnels(&self, output: &mut Vec<Relationship>) {
        let mut endpoints = BTreeMap::<(IpAddr, IpAddr), Vec<(Key<'_>, &Address)>>::new();
        let mut spokes = Vec::new();
        for (id, device) in self.devices {
            for (name, port) in &device.interfaces {
                let key = Key(id, name);
                if !self.enabled(key) || property(port, "tunnel_mode") != Some("gre multipoint") {
                    continue;
                }
                let local = self.tunnel_sources(key, Some(true));
                let Some((&(_, underlay_ip), &address)) =
                    local.first_key_value().filter(|_| local.len() == 1)
                else {
                    continue;
                };
                for overlay in port
                    .addresses
                    .iter()
                    .filter(|address| address.ip.is_ipv4() && usable(address.ip))
                {
                    endpoints
                        .entry((overlay.ip, underlay_ip))
                        .or_default()
                        .push((key, address));
                }
                spokes.push((key, address));
            }
        }
        for (spoke, spoke_address) in spokes {
            let port = self.port(spoke);
            for (name, nhs) in &port.attributes {
                let Some(overlay) = name.strip_prefix("nhrp_nhs:") else {
                    continue;
                };
                let Some(mapping) = port.attributes.get(&format!("nhrp_map:{overlay}")) else {
                    continue;
                };
                let (Ok(overlay), Ok(underlay)) =
                    (overlay.parse::<IpAddr>(), mapping.value.parse::<IpAddr>())
                else {
                    continue;
                };
                let Some([(hub, hub_address)]) =
                    endpoints.get(&(overlay, underlay)).map(Vec::as_slice)
                else {
                    continue;
                };
                let remote = self.port(*hub);
                if spoke.0 == hub.0
                    || property(port, "tunnel_key") != property(remote, "tunnel_key")
                    || property(port, "ipsec").is_some() != property(remote, "ipsec").is_some()
                {
                    continue;
                }
                let refs = [port, remote]
                    .into_iter()
                    .flat_map(|port| {
                        ["tunnel_mode", "tunnel_source", "tunnel_key"]
                            .into_iter()
                            .filter_map(|field| port.attributes.get(field))
                    })
                    .map(|fact| fact.reference.clone())
                    .chain([
                        nhs.reference.clone(),
                        mapping.reference.clone(),
                        spoke_address.reference.clone(),
                        hub_address.reference.clone(),
                    ]);
                let mut relationship = edge(
                    RelationshipKind::Tunnel,
                    endpoint(spoke),
                    endpoint(*hub),
                    Status::Configured,
                    "configured_nhrp_hub_mapping",
                    refs,
                );
                relationship
                    .attributes
                    .insert("protocol".into(), "gre".into());
                relationship.attributes.insert(
                    "spoke".into(),
                    serde_json::to_string(&endpoint(spoke)).expect("serializable endpoint"),
                );
                output.push(relationship);
            }
        }
    }

    fn tunnel_reference(
        &self,
        key: Key<'_>,
        vrf: &str,
        destination: IpAddr,
        refs: Vec<SourceRef>,
        ambiguous: bool,
    ) -> Relationship {
        directed(
            RelationshipKind::TunnelDestinationReference,
            endpoint(key),
            Endpoint::UnresolvedAddress {
                device: key.0.into(),
                vrf: vrf.into(),
                address: destination,
            },
            if ambiguous {
                Status::Ambiguous
            } else {
                Status::Unresolved
            },
            "configured_tunnel_destination",
            refs,
        )
    }

    pub(crate) fn services(&self, output: &mut Vec<Relationship>) {
        self.vxlan(output);
        for (id, device) in self.devices {
            for fact in &device.route_targets {
                let vrf = Endpoint::RoutingInstance {
                    device: id.clone(),
                    vrf: fact.vrf.clone(),
                };
                let target = Endpoint::RouteTarget {
                    value: fact.value.clone(),
                };
                if fact.import {
                    output.push(directed(
                        RelationshipKind::RouteTargetImport,
                        target.clone(),
                        vrf.clone(),
                        Status::Configured,
                        "configured_route_target",
                        [fact.reference.clone()],
                    ));
                }
                if fact.export {
                    output.push(directed(
                        RelationshipKind::RouteTargetExport,
                        vrf,
                        target,
                        Status::Configured,
                        "configured_route_target",
                        [fact.reference.clone()],
                    ));
                }
            }
        }
    }

    fn vxlan(&self, output: &mut Vec<Relationship>) {
        let mut vteps = BTreeMap::<(&str, IpAddr), Vec<Key<'_>>>::new();
        for (id, device) in self.devices {
            for (name, attachment) in &device.interfaces {
                let (Some(vni), Some(source)) = (
                    property(attachment, "vxlan_vni"),
                    property(attachment, "vxlan_source"),
                ) else {
                    continue;
                };
                let Some((source_name, transport)) =
                    device.interfaces.get_key_value(&interface_key(source))
                else {
                    continue;
                };
                let key = Key(id, name);
                if !self.enabled(key) || !self.enabled(Key(id, source_name)) {
                    continue;
                }
                let candidates: BTreeSet<_> = transport
                    .addresses
                    .iter()
                    .map(|address| address.ip)
                    .filter(|ip| usable(*ip))
                    .collect();
                if candidates.len() == 1 {
                    vteps
                        .entry((vni, candidates.into_iter().next().unwrap()))
                        .or_default()
                        .push(key);
                }
            }
        }
        for (&(vni, address), local) in &vteps {
            let [a] = local.as_slice() else {
                continue;
            };
            let local = self.port(*a);
            for peer in local
                .attributes
                .iter()
                .filter(|(key, _)| key.starts_with("vxlan_peer:"))
                .map(|(_, fact)| fact)
            {
                let Ok(peer_ip) = peer.value.parse::<IpAddr>() else {
                    continue;
                };
                let Some([b]) = vteps.get(&(vni, peer_ip)).map(Vec::as_slice) else {
                    continue;
                };
                if a >= b || a.0 == b.0 {
                    continue;
                }
                let remote = self.port(*b);
                let Some((_, reverse)) = remote.attributes.iter().find(|(key, fact)| {
                    key.starts_with("vxlan_peer:")
                        && fact.value.parse::<IpAddr>().ok() == Some(address)
                }) else {
                    continue;
                };
                let refs = [local, remote]
                    .into_iter()
                    .flat_map(|port| {
                        ["vxlan_vni", "vxlan_source"]
                            .into_iter()
                            .filter_map(|name| port.attributes.get(name))
                    })
                    .map(|fact| fact.reference.clone())
                    .chain([peer.reference.clone(), reverse.reference.clone()]);
                let mut link = edge(
                    RelationshipKind::L2AccessContinuity,
                    endpoint(*a),
                    endpoint(*b),
                    Status::Candidate,
                    "reciprocal_static_vxlan_membership",
                    refs,
                );
                link.attributes.insert("vni".into(), vni.into());
                output.push(link);
            }
        }
    }
}
