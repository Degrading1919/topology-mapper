//! Additive WAN analysis over the canonical schema-1 evidence graph.
use crate::*;
use ipnet::IpNet;
use petgraph::unionfind::UnionFind;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LanDomain {
    pub id: Endpoint,
    pub prefix: String,
    pub attachments: Vec<Endpoint>,
    pub references: Vec<SourceRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct StaticTranslation {
    pub device: String,
    pub routing_instance: String,
    pub original: IpAddr,
    pub translated: IpAddr,
    pub reference: SourceRef,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TunnelViability {
    Unverified,
    UnderlaySupported,
    ConfigurationConflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Reachability {
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VpnAttachment {
    pub domain: Endpoint,
    pub rule: String,
    pub references: Vec<SourceRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TunnelAssessment {
    pub a: Endpoint,
    pub b: Option<Endpoint>,
    pub configuration: Status,
    pub protocol: String,
    pub modeled_viability: TunnelViability,
    pub actual_inter_lan_reachability: Reachability,
    pub viability_basis: String,
    pub local_lans: Vec<VpnAttachment>,
    pub remote_lans: Vec<VpnAttachment>,
    pub references: Vec<SourceRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WanAnalysis {
    pub schema_version: u32,
    pub lans: Vec<LanDomain>,
    pub tunnels: Vec<TunnelAssessment>,
    pub layer2_extensions: Vec<Relationship>,
    pub static_translations: Vec<StaticTranslation>,
}

fn interface<'a>(snapshot: &'a Snapshot, end: &Endpoint) -> Option<(&'a Device, &'a Interface)> {
    let Endpoint::Interface { device, interface } = end else {
        return None;
    };
    let device = snapshot.devices.get(device)?;
    Some((device, device.interfaces.get(interface)?))
}

fn property<'a>(port: &'a Interface, name: &str) -> Option<&'a str> {
    port.attributes.get(name).map(|fact| fact.value.as_str())
}

fn pair(a: &Endpoint, b: &Endpoint) -> (Endpoint, Endpoint) {
    if a < b {
        (a.clone(), b.clone())
    } else {
        (b.clone(), a.clone())
    }
}

fn vlan(port: &Interface) -> Option<u16> {
    if port.disabled || property(port, "switchport_disabled").is_some() {
        return None;
    }
    let svi = interface_key(&port.name);
    property(port, "vxlan_vlan")
        .or_else(|| property(port, "svi_vlan"))
        .or_else(|| {
            if property(port, "switchport_mode") == Some("access") {
                property(port, "access_vlan")
            } else {
                svi.strip_prefix("vlan")
            }
        })
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|value| (1..=4094).contains(value))
}

fn lan_domains(snapshot: &Snapshot) -> Vec<LanDomain> {
    let mut interfaces = BTreeMap::new();
    let mut bridges = BTreeMap::<(&str, u16), Vec<usize>>::new();
    for (id, device) in &snapshot.devices {
        for (name, port) in &device.interfaces {
            let i = interfaces.len();
            interfaces.insert(
                Endpoint::Interface {
                    device: id.clone(),
                    interface: name.clone(),
                },
                i,
            );
            if let Some(vlan) = vlan(port) {
                bridges.entry((id, vlan)).or_default().push(i);
            }
        }
    }
    let mut components = UnionFind::new(interfaces.len());
    for members in bridges.values() {
        for port in &members[1..] {
            components.union(members[0], *port);
        }
    }
    let mut wire_evidence = Vec::new();
    for edge in &snapshot.relationships {
        if edge.kind == RelationshipKind::L2AccessContinuity
            && edge.status == Status::Inferred
            && let (Some(&a), Some(&b)) = (interfaces.get(&edge.a), interfaces.get(&edge.b))
        {
            components.union(a, b);
            wire_evidence.push((a, edge));
        }
    }
    let mut evidence = BTreeMap::<usize, BTreeSet<SourceRef>>::new();
    for (port, edge) in wire_evidence {
        evidence
            .entry(components.find(port))
            .or_default()
            .extend(edge.references.iter().cloned());
    }
    let mut domains = BTreeMap::<(usize, String), LanDomain>::new();
    // A shared provider subnet can have many gateway endpoints. A
    // transport-only prefix remains in the snapshot, outside payload LANs.
    let transport: BTreeSet<_> = snapshot
        .relationships
        .iter()
        .filter(|e| e.kind == RelationshipKind::TunnelSource)
        .map(|e| &e.b)
        .collect();
    for edge in &snapshot.relationships {
        if edge.kind != RelationshipKind::PrefixMembership || edge.rule != "local_prefix_attachment"
        {
            continue;
        }
        if edge.status == Status::Candidate && transport.contains(&edge.a) {
            continue;
        }
        let (Endpoint::Interface { .. }, Endpoint::PrefixSegment { prefix, .. }) =
            (&edge.a, &edge.b)
        else {
            continue;
        };
        let Some(&port) = interfaces.get(&edge.a) else {
            continue;
        };
        let component = components.find(port);
        let domain = domains
            .entry((component, prefix.clone()))
            .or_insert_with(|| LanDomain {
                id: edge.b.clone(),
                prefix: prefix.clone(),
                attachments: Vec::new(),
                references: evidence
                    .get(&component)
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect(),
            });
        domain.id = domain.id.clone().min(edge.b.clone());
        domain.attachments.push(edge.a.clone());
        domain.references.extend(edge.references.iter().cloned());
        if let Some((_, port)) = interface(snapshot, &edge.a) {
            for key in ["access_vlan", "vxlan_vlan", "svi_vlan", "vlan_binding"] {
                if let Some(fact) = port.attributes.get(key) {
                    domain.references.push(fact.reference.clone());
                }
            }
        }
    }
    let mut output: Vec<_> = domains.into_values().collect();
    for domain in &mut output {
        domain.attachments.sort();
        domain.attachments.dedup();
        domain.references.sort();
        domain.references.dedup();
    }
    output.sort_by(|a, b| a.id.cmp(&b.id));
    output
}

fn translations(snapshot: &Snapshot) -> Vec<StaticTranslation> {
    snapshot
        .devices
        .iter()
        .flat_map(|(id, device)| {
            device.interfaces.values().filter_map(|record| {
                let original = property(record, "nat_original")?.parse().ok()?;
                let translated = record.attributes.get("nat_translated")?;
                Some(StaticTranslation {
                    device: id.clone(),
                    routing_instance: record.vrf.clone(),
                    original,
                    translated: translated.value.parse().ok()?,
                    reference: translated.reference.clone(),
                })
            })
        })
        .collect()
}

type Selector = (IpNet, IpNet, Vec<SourceRef>);

fn selectors(port: &Interface) -> Vec<Selector> {
    let mut output = Vec::new();
    for (key, local) in &port.attributes {
        if let Some(index) = key.strip_prefix("tunnel_selector_local:") {
            if let Some(remote) = port
                .attributes
                .get(&format!("tunnel_selector_remote:{index}"))
                && let (Ok(a), Ok(b)) = (local.value.parse(), remote.value.parse())
            {
                output.push((
                    a,
                    b,
                    vec![local.reference.clone(), remote.reference.clone()],
                ));
            }
        } else if key.starts_with("tunnel_selector:")
            && let Some((a, b)) = local.value.split_once(' ')
            && let (Ok(a), Ok(b)) = (a.parse(), b.parse())
        {
            output.push((a, b, vec![local.reference.clone()]));
        }
    }
    output
}

fn overlaps(a: IpNet, b: IpNet) -> bool {
    a.contains(&b.network()) || b.contains(&a.network())
}

fn associated_lans(
    snapshot: &Snapshot,
    end: &Endpoint,
    lans: &[LanDomain],
    nat: &[StaticTranslation],
) -> Vec<VpnAttachment> {
    let Endpoint::Interface { device, .. } = end else {
        return Vec::new();
    };
    let Some((_, vpn)) = interface(snapshot, end) else {
        return Vec::new();
    };
    let selectors = selectors(vpn);
    let policy = property(vpn, "tunnel_mode") == Some("ipsec policy");
    let mut output = Vec::new();
    for lan in lans {
        let Ok(prefix) = lan.prefix.parse::<IpNet>() else {
            continue;
        };
        let local_contexts: BTreeSet<_> = lan
            .attachments
            .iter()
            .filter_map(|attachment| {
                let Endpoint::Interface { device: local, .. } = attachment else {
                    return None;
                };
                if local != device {
                    return None;
                }
                let (_, port) = interface(snapshot, attachment)?;
                (policy || vpn.vrf == port.vrf).then_some(port.vrf.as_str())
            })
            .collect();
        if local_contexts.is_empty() {
            continue;
        }
        let mut refs = BTreeSet::new();
        let mut translated = false;
        for (local, _, evidence) in &selectors {
            if overlaps(prefix, *local) {
                refs.extend(evidence.iter().cloned());
            }
            for translation in nat {
                if translation.device == *device
                    && local_contexts.contains(translation.routing_instance.as_str())
                    && prefix.contains(&translation.original)
                    && local.contains(&translation.translated)
                {
                    refs.extend(evidence.iter().cloned());
                    refs.insert(translation.reference.clone());
                    translated = true;
                }
            }
        }
        if refs.is_empty() && (policy || !selectors.is_empty()) {
            continue;
        }
        let rule = if translated {
            "configured_selector_and_static_nat"
        } else if !refs.is_empty() {
            "configured_local_selector"
        } else {
            "local_routing_instance_candidate"
        };
        refs.extend(lan.references.iter().cloned());
        refs.insert(vpn.reference.clone());
        output.push(VpnAttachment {
            domain: lan.id.clone(),
            rule: rule.into(),
            references: refs.into_iter().collect(),
        });
    }
    output
}

fn discard_conflict(snapshot: &Snapshot, end: &Endpoint) -> Option<SourceRef> {
    let (device, tunnel) = interface(snapshot, end)?;
    let destination = property(tunnel, "tunnel_destination")?
        .parse::<IpAddr>()
        .ok()?;
    let vrf = property(tunnel, "tunnel_vrf").unwrap_or("");
    let mut routes = BTreeMap::<u8, Vec<Option<SourceRef>>>::new();
    for port in device
        .interfaces
        .values()
        .filter(|port| !port.disabled && port.vrf == vrf)
    {
        for address in &port.addresses {
            if let Ok(prefix) = IpNet::new(address.ip, address.prefix_len)
                && prefix.contains(&destination)
            {
                routes.entry(prefix.prefix_len()).or_default().push(None);
            }
        }
        if let (Some(prefix), Some(next)) = (
            property(port, "route_prefix"),
            port.attributes.get("route_next"),
        ) && let Ok(prefix) = prefix.parse::<IpNet>()
            && prefix.contains(&destination)
        {
            routes.entry(prefix.prefix_len()).or_default().push(
                next.value
                    .eq_ignore_ascii_case("null0")
                    .then(|| next.reference.clone()),
            );
        }
    }
    let (_, longest) = routes.last_key_value()?;
    if longest.iter().all(Option::is_some) {
        longest.first().cloned().flatten()
    } else {
        None
    }
}

fn transport_prefix_matches(
    snapshot: &Snapshot,
    a: &Endpoint,
    b: &Endpoint,
    a_source: &Endpoint,
    b_source: &Endpoint,
) -> bool {
    let sourced = |end, source, remote| {
        let (_, tunnel) = interface(snapshot, end)?;
        let ip = property(tunnel, "tunnel_destination")?
            .parse::<IpAddr>()
            .ok()?;
        let (_, local) = interface(snapshot, source)?;
        let (_, remote) = interface(snapshot, remote)?;
        Some(
            remote.addresses.iter().any(|address| address.ip == ip)
                && local.addresses.iter().any(|address| {
                    IpNet::new(address.ip, address.prefix_len)
                        .is_ok_and(|prefix| prefix.contains(&ip))
                }),
        )
    };
    sourced(a, a_source, b_source) == Some(true) && sourced(b, b_source, a_source) == Some(true)
}

fn selectors_conflict(snapshot: &Snapshot, a: &Endpoint, b: &Endpoint) -> Option<Vec<SourceRef>> {
    let (_, a) = interface(snapshot, a)?;
    let (_, b) = interface(snapshot, b)?;
    if [a, b]
        .iter()
        .any(|port| property(port, "tunnel_selectors_complete") != Some("true"))
    {
        return None;
    }
    let (a, b) = (selectors(a), selectors(b));
    if a.is_empty()
        || b.is_empty()
        || a.iter().any(|(local, remote, _)| {
            b.iter().any(|(other_local, other_remote, _)| {
                overlaps(*local, *other_remote) && overlaps(*remote, *other_local)
            })
        })
    {
        return None;
    }
    Some(
        a.into_iter()
            .chain(b)
            .flat_map(|(_, _, refs)| refs)
            .collect(),
    )
}

/// Assess tunnels using only the supplied snapshot. An underlay finding
/// establishes evidence for transport, not IKE state or application traffic.
pub fn analyze_wan(snapshot: &Snapshot) -> WanAnalysis {
    let lans = lan_domains(snapshot);
    let static_translations = translations(snapshot);
    let mut sources = BTreeMap::new();
    let mut pairs = BTreeMap::new();
    let mut wires = BTreeMap::new();
    for edge in &snapshot.relationships {
        match edge.kind {
            RelationshipKind::TunnelSource => {
                sources.insert(edge.a.clone(), edge.b.clone());
            }
            RelationshipKind::Tunnel => {
                pairs.insert(pair(&edge.a, &edge.b), edge);
            }
            RelationshipKind::RoutedAdjacency
                if edge.status == Status::Inferred && edge.rule == "wire_and_connected_prefix" =>
            {
                wires.insert(pair(&edge.a, &edge.b), edge);
            }
            _ => {}
        }
    }
    let mut supported = BTreeMap::new();
    let mut tunnels = Vec::new();
    let mut paired_endpoints = BTreeSet::new();
    for (identity, edge) in &pairs {
        let mut assessment = tunnel_assessment(
            snapshot,
            &edge.a,
            Some(&edge.b),
            edge.status,
            &lans,
            &static_translations,
            edge.references.clone(),
        );
        if let Some(refs) = selectors_conflict(snapshot, &edge.a, &edge.b) {
            assessment.modeled_viability = TunnelViability::ConfigurationConflict;
            assessment.viability_basis = "disjoint_explicit_traffic_selectors".into();
            assessment.references.extend(refs);
        } else if let Some(reference) =
            discard_conflict(snapshot, &edge.a).or_else(|| discard_conflict(snapshot, &edge.b))
        {
            assessment.modeled_viability = TunnelViability::ConfigurationConflict;
            assessment.viability_basis = "longest_known_route_discards_peer".into();
            assessment.references.push(reference);
        } else if let (Some(a), Some(b)) = (sources.get(&edge.a), sources.get(&edge.b))
            && let Some(wire) = wires.get(&pair(a, b))
            && !edge.attributes.contains_key("nat")
            && transport_prefix_matches(snapshot, &edge.a, &edge.b, a, b)
        {
            assessment.modeled_viability = TunnelViability::UnderlaySupported;
            assessment.viability_basis = "connected_transport_with_supplied_wire".into();
            assessment
                .references
                .extend(wire.references.iter().cloned());
            supported.insert(identity.clone(), wire.references.clone());
        }
        paired_endpoints.extend([edge.a.clone(), edge.b.clone()]);
        tunnels.push(assessment);
    }
    loop {
        let before = supported.len();
        for item in tunnels
            .iter_mut()
            .filter(|item| item.modeled_viability == TunnelViability::Unverified)
        {
            let Some(b) = &item.b else {
                continue;
            };
            if let (Some(x), Some(y)) = (sources.get(&item.a), sources.get(b)) {
                let carrier = pair(x, y);
                if let Some(references) = supported.get(&carrier)
                    && pairs.contains_key(&carrier)
                    && transport_prefix_matches(snapshot, &item.a, b, x, y)
                {
                    item.modeled_viability = TunnelViability::UnderlaySupported;
                    item.viability_basis = "nested_transport_with_supported_outer_path".into();
                    item.references.extend(references.iter().cloned());
                    supported.insert(pair(&item.a, b), references.clone());
                }
            }
        }
        if before == supported.len() {
            break;
        }
    }
    for edge in snapshot
        .relationships
        .iter()
        .filter(|edge| edge.kind == RelationshipKind::TunnelDestinationReference)
    {
        tunnels.push(tunnel_assessment(
            snapshot,
            &edge.a,
            Some(&edge.b),
            edge.status,
            &lans,
            &static_translations,
            edge.references.clone(),
        ));
        paired_endpoints.insert(edge.a.clone());
    }
    for (id, device) in &snapshot.devices {
        for (key, port) in &device.interfaces {
            let end = Endpoint::Interface {
                device: id.clone(),
                interface: key.clone(),
            };
            if !paired_endpoints.contains(&end)
                && (property(port, "tunnel_mode").is_some()
                    || property(port, "tunnel_source").is_some())
            {
                let refs = port
                    .attributes
                    .iter()
                    .filter(|(key, _)| key.starts_with("tunnel_"))
                    .map(|(_, fact)| fact.reference.clone())
                    .collect();
                tunnels.push(tunnel_assessment(
                    snapshot,
                    &end,
                    None,
                    Status::Unresolved,
                    &lans,
                    &static_translations,
                    refs,
                ));
            }
        }
    }
    for assessment in &mut tunnels {
        assessment.references.sort();
        assessment.references.dedup();
    }
    tunnels.sort_by(|a, b| (&a.a, &a.b).cmp(&(&b.a, &b.b)));
    let layer2_extensions = snapshot
        .relationships
        .iter()
        .filter(|edge| edge.rule == "reciprocal_static_vxlan_membership")
        .cloned()
        .collect();
    WanAnalysis {
        schema_version: 1,
        lans,
        tunnels,
        layer2_extensions,
        static_translations,
    }
}

fn tunnel_assessment(
    snapshot: &Snapshot,
    a: &Endpoint,
    b: Option<&Endpoint>,
    configuration: Status,
    lans: &[LanDomain],
    nat: &[StaticTranslation],
    references: Vec<SourceRef>,
) -> TunnelAssessment {
    let protocol = interface(snapshot, a)
        .and_then(|(_, port)| property(port, "tunnel_mode"))
        .and_then(|mode| mode.split_whitespace().next())
        .unwrap_or("gre")
        .into();
    TunnelAssessment {
        a: a.clone(),
        b: b.cloned(),
        configuration,
        protocol,
        modeled_viability: TunnelViability::Unverified,
        actual_inter_lan_reachability: Reachability::Unknown,
        viability_basis: "insufficient_underlay_evidence".into(),
        local_lans: associated_lans(snapshot, a, lans, nat),
        remote_lans: b
            .map(|b| associated_lans(snapshot, b, lans, nat))
            .unwrap_or_default(),
        references,
    }
}
