//! Address ownership and local tunnel associations for consumers that group
//! by device. Never use these presentation hints to change connectivity.
use crate::*;
use ipnet::IpNet;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AffinityBasis {
    TunnelAddress,
    TransportSource,
    TranslatedLanSelector,
    LanSelector,
    RoutingContext,
    SharedLan,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct TunnelAffinity {
    /// Always the gateway's end, even if this gateway is endpoint B.
    pub gateway: Endpoint,
    pub basis: AffinityBasis,
    pub status: Status,
    pub references: Vec<SourceRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AddressOrigin {
    pub owner: Port,
    pub routing_instance: String,
    pub ip: IpAddr,
    pub prefix_len: u8,
    pub reference: SourceRef,
    pub disabled: bool,
    pub lan: Option<Endpoint>,
    pub affinities: Vec<TunnelAffinity>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AddressAttribution {
    pub schema_version: u32,
    pub addresses: Vec<AddressOrigin>,
}

/// Map every configured interface address to the declaring device. Only
/// propagate hints across an actual LAN partition, never by raw IP equality.
pub fn attribute_addresses(snapshot: &Snapshot) -> AddressAttribution {
    let wan = analyze_wan(snapshot);
    let mut domains = BTreeMap::new();
    for lan in &wan.lans {
        if let Ok(prefix) = lan.prefix.parse::<IpNet>() {
            for member in &lan.attachments {
                domains.insert((member, prefix), &lan.id);
            }
        }
    }
    let mut endpoints = BTreeSet::new();
    let mut hints = BTreeMap::<&Endpoint, BTreeSet<TunnelAffinity>>::new();
    for tunnel in &wan.tunnels {
        for (end, links) in [
            (Some(&tunnel.a), &tunnel.local_lans),
            (tunnel.b.as_ref(), &tunnel.remote_lans),
        ] {
            let Some(gateway @ Endpoint::Interface { device, interface }) = end else {
                continue;
            };
            endpoints.insert(gateway);
            let Some(port) = snapshot
                .devices
                .get(device)
                .and_then(|d| d.interfaces.get(interface))
            else {
                continue;
            };
            if port.disabled {
                continue;
            }
            // Equal prefixes on this gateway can still belong to independent
            // VRFs. Keep alternatives instead of arbitrarily selecting one.
            let mut counts = BTreeMap::new();
            for link in links {
                if let Endpoint::PrefixSegment { prefix, .. } = &link.domain {
                    *counts.entry(prefix).or_insert(0usize) += 1;
                }
            }
            for link in links {
                let Endpoint::PrefixSegment { prefix, .. } = &link.domain else {
                    continue;
                };
                let basis = match link.rule.as_str() {
                    "configured_selector_and_static_nat" => AffinityBasis::TranslatedLanSelector,
                    "configured_local_selector" => AffinityBasis::LanSelector,
                    "local_routing_instance_candidate" => AffinityBasis::RoutingContext,
                    _ => continue,
                };
                let status = if counts[prefix] > 1 {
                    Status::Ambiguous
                } else {
                    Status::Candidate
                };
                hints
                    .entry(&link.domain)
                    .or_default()
                    .insert(TunnelAffinity {
                        gateway: gateway.clone(),
                        basis,
                        status,
                        references: link.references.clone(),
                    });
            }
        }
    }
    let mut transports = BTreeMap::<&Endpoint, Vec<&Relationship>>::new();
    for edge in &snapshot.relationships {
        if edge.kind == RelationshipKind::TunnelSource && edge.status == Status::Configured {
            transports.entry(&edge.b).or_default().push(edge);
        }
    }
    let mut addresses = vec![];
    for (device, router) in &snapshot.devices {
        for (interface, port) in &router.interfaces {
            if port.addresses.is_empty() {
                continue;
            }
            let owner = Port {
                device: device.clone(),
                interface: interface.clone(),
            };
            let end = Endpoint::Interface {
                device: device.clone(),
                interface: interface.clone(),
            };
            for addr in &port.addresses {
                let lan = IpNet::new(addr.ip, addr.prefix_len)
                    .ok()
                    .and_then(|net| domains.get(&(&end, net.trunc())).copied());
                let mut affinities = BTreeSet::new();
                if endpoints.contains(&end) {
                    affinities.insert(TunnelAffinity {
                        gateway: end.clone(),
                        basis: AffinityBasis::TunnelAddress,
                        status: Status::Configured,
                        references: vec![addr.reference.clone()],
                    });
                }
                for edge in transports.get(&end).into_iter().flatten() {
                    // The resolver cites the exact source address. Do not
                    // label every address on the same interface as transport.
                    let selected = match edge.attributes.get("source_ip") {
                        Some(ip) => ip.parse::<IpAddr>() == Ok(addr.ip),
                        None => {
                            edge.references.contains(&addr.reference)
                                && port
                                    .addresses
                                    .iter()
                                    .filter(|a| edge.references.contains(&a.reference))
                                    .count()
                                    == 1
                        }
                    };
                    if selected {
                        affinities.insert(TunnelAffinity {
                            gateway: edge.a.clone(),
                            basis: AffinityBasis::TransportSource,
                            status: Status::Configured,
                            references: edge.references.clone(),
                        });
                    }
                }
                if let Some(links) = lan.and_then(|id| hints.get(id)) {
                    for link in links {
                        let mut item = link.clone();
                        if !matches!(&item.gateway,Endpoint::Interface{device:id,..} if id==device)
                        {
                            item.basis = AffinityBasis::SharedLan;
                        }
                        affinities.insert(item);
                    }
                }
                addresses.push(AddressOrigin {
                    owner: owner.clone(),
                    routing_instance: port.vrf.clone(),
                    ip: addr.ip,
                    prefix_len: addr.prefix_len,
                    reference: addr.reference.clone(),
                    disabled: port.disabled,
                    lan: lan.cloned(),
                    affinities: affinities.into_iter().collect(),
                });
            }
        }
    }
    addresses.sort_by(|a, b| (&a.owner, a.ip, a.prefix_len).cmp(&(&b.owner, b.ip, b.prefix_len)));
    AddressAttribution {
        schema_version: 1,
        addresses,
    }
}
