use crate::model::*;
use ipnet::IpNet;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key<'a>(&'a str, &'a str);
type Pairs<'a> = BTreeMap<(Key<'a>, Key<'a>), Vec<SourceRef>>;

pub(crate) struct Rules<'a> {
    devices: &'a BTreeMap<String, Device>,
    owners: BTreeMap<IpAddr, Vec<(Key<'a>, &'a Address)>>,
    names: BTreeMap<String, Vec<&'a str>>,
}

fn property<'a>(port: &'a Interface, name: &str) -> Option<&'a str> {
    port.attributes.get(name).map(|fact| fact.value.as_str())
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
        let parent =
            property(port, "parent").or_else(|| key.1.rsplit_once('.').map(|parts| parts.0));
        !port.disabled
            && !parent
                .and_then(|name| self.devices[key.0].interfaces.get(&interface_key(name)))
                .is_some_and(|base| base.disabled)
    }

    fn actual_port(&self, supplied: &Port) -> Option<Key<'a>> {
        let [device] = self
            .names
            .get(&supplied.device.to_ascii_lowercase())?
            .as_slice()
        else {
            return None;
        };
        let (name, _) = self.devices[*device]
            .interfaces
            .get_key_value(&interface_key(&supplied.interface))?;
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

    pub(crate) fn bgp(&self, output: &mut Vec<Relationship>) -> Pairs<'a> {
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
        let mut matches = BTreeMap::<PeerKey<'_>, BTreeMap<Candidate<'_>, Vec<SourceRef>>>::new();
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
                        matches
                            .entry(local_id)
                            .or_default()
                            .insert((remote_id, a, b), refs);
                    }
                }
            }
        }
        let mut pairs = Pairs::new();
        for (id, peer) in peer_list {
            let candidates = matches.get(&id);
            if let Some(candidates) = candidates.filter(|c| c.len() == 1) {
                let (&(remote, a, b), refs) = candidates.first_key_value().unwrap();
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
                        pairs.entry(ordered(a, b)).or_default().extend(refs.clone());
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
        if property(port, "tunnel_destination").is_some() {
            return "overlay".into();
        }
        property(port, "dot1q").map_or_else(|| "untagged".into(), |tag| format!("dot1q:{tag}"))
    }

    pub(crate) fn connected(
        &self,
        wires: &Pairs<'a>,
        peers: &Pairs<'a>,
        output: &mut Vec<Relationship>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let mut groups =
            BTreeMap::<(&str, &str, String, IpNet), BTreeMap<Key<'_>, &Address>>::new();
        let mut ports = BTreeMap::<Key<'_>, BTreeMap<IpNet, &Address>>::new();
        let mut children = BTreeMap::<Key<'_>, Vec<Key<'_>>>::new();
        for (device_id, device) in self.devices {
            for (name, port) in &device.interfaces {
                let key = Key(device_id, name);
                if !self.enabled(key) || name.starts_with("loopback") {
                    continue;
                }
                if let Some(parent) =
                    property(port, "parent").or_else(|| name.rsplit_once('.').map(|p| p.0))
                {
                    if let Some((parent, _)) =
                        device.interfaces.get_key_value(&interface_key(parent))
                    {
                        children
                            .entry(Key(device_id, parent))
                            .or_default()
                            .push(key);
                    }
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
                    if let Some(previous) = ports.entry(key).or_default().insert(net, address) {
                        if previous.ip != address.ip {
                            diagnostics.push(Diagnostic::new(
                                "multiple_addresses_in_prefix",
                                "An interface has multiple addresses in one prefix.",
                                vec![previous.reference.clone(), address.reference.clone()],
                            ));
                        }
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
        for ((scope, vrf, encapsulation, prefix), members) in groups {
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
                let protocol = peers.get(&pair);
                if two_point || protocol.is_some() {
                    if let (Some(left), Some(_)) = (wire_peers.get(&a), wire_peers.get(&b)) {
                        if !left.contains(&b) {
                            diagnostics.push(Diagnostic::new(
                                "prefix_may_be_indirect",
                                format!(
                                    "Supplied wires do not directly connect endpoints for {prefix}."
                                ),
                                vec![x.reference.clone(), y.reference.clone()],
                            ));
                            continue;
                        }
                    }
                    let (refs, rule) = match (two_point, protocol) {
                        (false, Some(refs)) => {
                            (refs.as_slice(), "reciprocal_bgp_and_connected_prefix")
                        }
                        _ => (&[][..], "point_to_point_prefix"),
                    };
                    self.adjacency(output, a, b, prefix, [x, y], refs, Status::Candidate, rule);
                    continue;
                }
            }
            let segment = Endpoint::PrefixSegment {
                scope: scope.into(),
                vrf: vrf.into(),
                encapsulation,
                prefix: prefix.to_string(),
            };
            for (port, address) in members {
                output.push(edge(
                    RelationshipKind::PrefixMembership,
                    endpoint(port),
                    segment.clone(),
                    if ambiguous {
                        Status::Ambiguous
                    } else {
                        Status::Candidate
                    },
                    "shared_prefix",
                    [address.reference.clone()],
                ));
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
            ("ospf_area", RelationshipKind::OspfAdjacency),
        ] {
            let (Some(fa), Some(fb)) = (x.attributes.get(name), y.attributes.get(name)) else {
                continue;
            };
            let area = |value: &str| {
                value
                    .parse::<u32>()
                    .ok()
                    .or_else(|| value.parse::<Ipv4Addr>().ok().map(u32::from))
            };
            let compatible = if name == "mpls" {
                fa.value == fb.value
            } else {
                matches!(prefix, IpNet::V4(_))
                    && area(&fa.value).is_some()
                    && area(&fa.value) == area(&fb.value)
                    && property(x, "ospf_passive").is_none()
                    && property(y, "ospf_passive").is_none()
            };
            if compatible {
                output.push(edge(
                    kind,
                    endpoint(a),
                    endpoint(b),
                    Status::Candidate,
                    "matching_interface_configuration",
                    [
                        refs.as_slice(),
                        &[fa.reference.clone(), fb.reference.clone()],
                    ]
                    .concat(),
                ));
            }
        }
    }

    pub(crate) fn tunnels(&self, output: &mut Vec<Relationship>) {
        let mut pairs = BTreeMap::<(IpAddr, IpAddr), Vec<(Key<'_>, Vec<SourceRef>)>>::new();
        for (device_id, device) in self.devices {
            for (name, interface) in &device.interfaces {
                let key = Key(device_id, name);
                if !self.enabled(key) {
                    continue;
                }
                let Some(destination) = property(interface, "tunnel_destination")
                    .and_then(|s| s.parse::<IpAddr>().ok())
                else {
                    continue;
                };
                let vrf = property(interface, "tunnel_vrf").unwrap_or("");
                let source = property(interface, "tunnel_source");
                let mut refs = interface
                    .attributes
                    .iter()
                    .filter(|(name, _)| name.starts_with("tunnel_"))
                    .map(|(_, fact)| fact.reference.clone())
                    .collect::<Vec<_>>();
                let mut local = BTreeMap::new();
                for (&addr, owners) in &self.owners {
                    if addr.is_ipv4() != destination.is_ipv4() {
                        continue;
                    }
                    for &(port, address) in owners {
                        if port.0 == key.0
                            && port != key
                            && self.port(port).vrf == vrf
                            && source.is_some_and(|s| {
                                s.parse::<IpAddr>()
                                    .map_or_else(|_| interface_key(s) == port.1, |ip| ip == addr)
                            })
                        {
                            local.insert((port, addr), address);
                        }
                    }
                }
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
                let ((transport, local_ip), address) = local.into_iter().next().unwrap();
                refs.push(address.reference.clone());
                output.push(directed(
                    RelationshipKind::TunnelSource,
                    endpoint(key),
                    endpoint(transport),
                    Status::Configured,
                    "resolved_local_source",
                    refs.clone(),
                ));
                pairs
                    .entry((local_ip, destination))
                    .or_default()
                    .push((key, refs));
            }
        }
        for (&(from, to), entries) in &pairs {
            let opposite = pairs.get(&(to, from));
            if let ([(a, refs)], Some([(b, remote_refs)])) =
                (entries.as_slice(), opposite.map(Vec::as_slice))
            {
                let x = property(self.port(*a), "tunnel_mode");
                let y = property(self.port(*b), "tunnel_mode");
                if a.0 != b.0 && (x.is_none() || y.is_none() || x == y) {
                    if from < to {
                        output.push(edge(
                            RelationshipKind::Tunnel,
                            endpoint(*a),
                            endpoint(*b),
                            Status::Candidate,
                            "reciprocal_tunnel_endpoints",
                            [refs.as_slice(), remote_refs].concat(),
                        ));
                    }
                    continue;
                }
            }
            for (a, refs) in entries {
                let vrf = property(self.port(*a), "tunnel_vrf").unwrap_or("");
                output.push(self.tunnel_reference(*a, vrf, to, refs.clone(), opposite.is_some()));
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
}
