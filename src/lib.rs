//! In-process network reconstruction. Import adapters and presentation remain
//! separate from the deterministic evidence rules.
mod attribution;
mod lldp;
mod model;
mod parser;
mod rules;
mod source_index;
mod wan;

pub use attribution::*;
pub use lldp::openconfig_lldp;
pub use model::*;
pub use parser::BuiltinAdapters;
use petgraph::{algo::kosaraju_scc, graph::UnGraph};
pub use source_index::{ConfigIndex, ConfigRecord, index_config};
use std::collections::BTreeMap;
pub use wan::*;

pub fn reconstruct(sources: &[Source], observations: &[Observation]) -> Snapshot {
    reconstruct_with(sources, observations, &BuiltinAdapters, |_| {})
}

pub fn reconstruct_with(
    sources: &[Source],
    observations: &[Observation],
    adapter: &dyn Adapter,
    mut emit: impl FnMut(Event),
) -> Snapshot {
    let mut diagnostics = Vec::new();
    let mut devices = BTreeMap::new();
    let mut input = BTreeMap::<&str, Vec<&Source>>::new();
    for source in sources {
        input.entry(&source.name).or_default().push(source);
    }
    let total = input.len();
    for (index, (name, entries)) in input.into_iter().enumerate() {
        if let [source] = entries.as_slice() {
            let (device, notices) = adapter.parse(source);
            if let Some(device) = device {
                devices.insert(name.to_owned(), device);
            }
            diagnostics.extend(notices);
        } else {
            diagnostics.push(Diagnostic::new(
                "duplicate_source",
                "Source IDs must be unique.",
                vec![entries[0].at(0)],
            ));
        }
        emit(Event::SourceParsed {
            completed: index + 1,
            total,
        });
    }
    emit(Event::InventoryReady {
        devices: devices.len(),
    });
    let mut relationships = Vec::new();
    let rules = rules::Rules::new(&devices);
    let wires = rules.physical(observations, &mut relationships, &mut diagnostics);
    let peers = rules.bgp(&mut relationships);
    rules.connected(&wires, &peers, &mut relationships, &mut diagnostics);
    rules.tunnels(&mut relationships, &mut diagnostics);
    rules.services(&mut relationships);
    relationships.sort();
    relationships.dedup();
    diagnostics.sort_by(|a, b| {
        (&a.code, &a.detail, &a.references).cmp(&(&b.code, &b.detail, &b.references))
    });
    diagnostics.dedup();
    emit(Event::Complete {
        relationships: relationships.len(),
        diagnostics: diagnostics.len(),
    });
    Snapshot {
        schema_version: 1,
        devices,
        relationships,
        diagnostics,
    }
}

/// Parse Batfish's physical cable manifest as imported evidence. The caller
/// retains the original file under the supplied source identifier.
pub fn batfish_layer1(source: &Source) -> Result<Vec<Observation>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    struct End {
        hostname: String,
        #[serde(rename = "interfaceName")]
        interface: String,
    }
    #[derive(serde::Deserialize)]
    struct Wire {
        node1: End,
        node2: End,
    }
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Envelope {
        WithEdges { edges: Vec<Wire> },
        Bare(Vec<Wire>),
    }
    let (edges, root) = match serde_json::from_str(&source.text)? {
        Envelope::WithEdges { edges } => (edges, "/edges"),
        Envelope::Bare(edges) => (edges, ""),
    };
    Ok(edges
        .into_iter()
        .enumerate()
        .map(|(i, edge)| Observation {
            a: Port {
                device: edge.node1.hostname,
                interface: edge.node1.interface,
            },
            b: Port {
                device: edge.node2.hostname,
                interface: edge.node2.interface,
            },
            method: "batfish_layer1_input".into(),
            reference: SourceRef {
                source: source.name.clone(),
                line: None,
                pointer: Some(format!("{root}/{i}")),
            },
        })
        .collect())
}

/// Deterministically partition selected relationships into connected components.
/// Directed links are treated as weak connections by this inventory query.
pub fn components(
    snapshot: &Snapshot,
    kind: RelationshipKind,
    statuses: &[Status],
) -> Vec<Vec<Endpoint>> {
    let mut graph = UnGraph::<&Endpoint, ()>::new_undirected();
    let mut endpoints = BTreeMap::new();
    for edge in snapshot
        .relationships
        .iter()
        .filter(|edge| edge.kind == kind && statuses.contains(&edge.status))
    {
        let a = *endpoints
            .entry(&edge.a)
            .or_insert_with(|| graph.add_node(&edge.a));
        let b = *endpoints
            .entry(&edge.b)
            .or_insert_with(|| graph.add_node(&edge.b));
        graph.add_edge(a, b, ());
    }
    let mut result: Vec<Vec<Endpoint>> = kosaraju_scc(&graph)
        .into_iter()
        .map(|component| {
            let mut members: Vec<_> = component
                .into_iter()
                .map(|node| graph[node].clone())
                .collect();
            members.sort();
            members
        })
        .collect();
    result.sort();
    result
}
