//! Canonical evidence and adapter interfaces.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;

#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct SourceRef {
    pub source: String,
    pub line: Option<usize>,
    pub pointer: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub text: String,
    pub format: Format,
    pub scope: String,
}

impl Source {
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
            format: Format::Auto,
            scope: String::new(),
        }
    }

    pub fn at(&self, line: usize) -> SourceRef {
        SourceRef {
            source: self.name.clone(),
            line: Some(line),
            pointer: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Auto,
    Cli,
    JunosSet,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Port {
    pub device: String,
    pub interface: String,
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub a: Port,
    pub b: Port,
    pub method: String,
    pub reference: SourceRef,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub detail: String,
    pub references: Vec<SourceRef>,
}

impl Diagnostic {
    pub(crate) fn new(code: &str, detail: impl Into<String>, references: Vec<SourceRef>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
            references,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub platform: String,
    pub scope: String,
    pub reference: SourceRef,
    pub interfaces: BTreeMap<String, Interface>,
    pub peers: Vec<Peer>,
    pub route_targets: Vec<RouteTarget>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    pub reference: SourceRef,
    pub vrf: String,
    pub disabled: bool,
    pub addresses: Vec<Address>,
    pub attributes: BTreeMap<String, Fact>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fact {
    pub value: String,
    pub reference: SourceRef,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Address {
    pub ip: IpAddr,
    pub prefix_len: u8,
    pub reference: SourceRef,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Peer {
    pub vrf: String,
    pub neighbor: IpAddr,
    pub local_as: u32,
    pub remote_as: Option<u32>,
    pub local_source: Option<String>,
    pub disabled: bool,
    pub references: Vec<SourceRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RouteTarget {
    pub vrf: String,
    pub value: String,
    pub import: bool,
    pub export: bool,
    pub reference: SourceRef,
}

/// Adapters normalize configuration into facts. A call is synchronous and may
/// return useful inventory alongside syntax or coverage diagnostics.
pub trait Adapter {
    fn parse(&self, source: &Source) -> (Option<Device>, Vec<Diagnostic>);
}

#[derive(Clone, Debug, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Endpoint {
    Interface {
        device: String,
        interface: String,
    },
    UnresolvedInterface {
        name: String,
        interface: String,
    },
    PrefixSegment {
        scope: String,
        vrf: String,
        encapsulation: String,
        prefix: String,
    },
    RouteTarget {
        value: String,
    },
    RoutingInstance {
        device: String,
        vrf: String,
    },
    UnresolvedAddress {
        device: String,
        vrf: String,
        address: IpAddr,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipKind {
    Physical,
    RoutedAdjacency,
    PrefixMembership,
    BgpSession,
    BgpPeerReference,
    MplsCapableLink,
    OspfAdjacency,
    L2AccessContinuity,
    Tunnel,
    TunnelSource,
    TunnelDestinationReference,
    RouteTargetImport,
    RouteTargetExport,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Observed,
    Configured,
    Inferred,
    Candidate,
    Ambiguous,
    Unresolved,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Relationship {
    pub kind: RelationshipKind,
    pub a: Endpoint,
    pub b: Endpoint,
    pub directed: bool,
    pub status: Status,
    pub rule: String,
    pub references: Vec<SourceRef>,
    pub attributes: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema_version: u32,
    /// Device keys are caller-supplied, unique source identifiers.
    pub devices: BTreeMap<String, Device>,
    pub relationships: Vec<Relationship>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    SourceParsed {
        completed: usize,
        total: usize,
    },
    InventoryReady {
        devices: usize,
    },
    Complete {
        relationships: usize,
        diagnostics: usize,
    },
}

pub fn interface_key(input: &str) -> String {
    let name = input.trim().to_ascii_lowercase();
    // IOS permits a space before the number. Preserve the source spelling
    // in Interface.name, but compare these like their compact forms.
    if let Some((kind @ ("vlan" | "port-channel"), number)) = name.split_once(char::is_whitespace)
        && let Ok(id) = number.trim().parse::<u16>()
    {
        return format!("{kind}{id}");
    }
    let prefix_end = name
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(name.len());
    let (prefix, suffix) = name.split_at(prefix_end);
    if !suffix.starts_with(|c: char| c.is_ascii_digit()) {
        return name;
    }
    let expanded = match prefix {
        "gi" => "gigabitethernet",
        "te" => "tengigabitethernet",
        "fa" => "fastethernet",
        "eth" | "et" => "ethernet",
        "lo" => "loopback",
        "po" => "port-channel",
        "tu" => "tunnel",
        _ => return name,
    };
    format!("{expanded}{suffix}")
}

/// Normalize the spelling of an externally identified physical port. Keep
/// inventory IDs intact. In particular, E1 is a common observed Ethernet
/// abbreviation, but a configured literal E1 is still a valid inventory ID.
pub fn physical_port_key(name: &str) -> String {
    let name = interface_key(name);
    match name.strip_prefix('e') {
        Some(rest)
            if !rest.is_empty()
                && rest
                    .split('/')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())) =>
        {
            format!("ethernet{rest}")
        }
        _ => name,
    }
}
