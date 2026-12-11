//! Vendor-neutral network model.
//!
//! Identity rules (the frontend relies on these):
//! * Every top-level object has a stable string `id` that is unique within its
//!   collection and **stable across re-imports of the same network** (derive it
//!   from hostname / interface names / addresses, never from a counter or a
//!   random value). The frontend keys diagram positions on these ids, so a
//!   stable id is what lets manual layout survive a re-import.
//! * Cross references use ids (`DeviceId`, `LinkId`, ...), never indexes.
//! * Interfaces are referenced as `(device id, interface name)` via
//!   [`InterfaceRef`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type DeviceId = String;
pub type LinkId = String;
pub type SiteId = String;
pub type SourceId = String;
pub type SubnetId = String;
pub type SessionId = String;
pub type TunnelId = String;
pub type FindingId = String;

/// Complete result of a reconstruction: one snapshot of one network.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NetworkModel {
    /// Must equal [`crate::SCHEMA_VERSION`] (major part checked).
    pub schema_version: String,
    pub snapshot: SnapshotMeta,
    pub sites: Vec<Site>,
    pub devices: Vec<Device>,
    pub links: Vec<Link>,
    pub subnets: Vec<Subnet>,
    pub vrfs: Vec<Vrf>,
    pub sessions: Vec<RoutingSession>,
    pub tunnels: Vec<Tunnel>,
    pub findings: Vec<Finding>,
    pub unresolved: Vec<Unresolved>,
    pub sources: Vec<SourceFile>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SnapshotMeta {
    /// Human name, e.g. "kestrel-global-wan".
    pub network_name: String,
    /// Snapshot label, conventionally ISO-8601 local time "2026-12-09 14:20".
    pub label: String,
    /// Name + version of the producer, e.g. "tm-backend 0.3.1" or "fixture".
    pub producer: String,
    /// True when the model came from fixture data and not a real parse.
    pub is_fixture: bool,
    /// Fraction 0..=1 of source lines that the parsers understood.
    pub parse_coverage: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Site {
    pub id: SiteId,
    pub name: String,
    /// Optional free-form description, e.g. "AS64496 · EVPN fabric".
    pub description: String,
    pub kind: SiteKind,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SiteKind {
    #[default]
    Generic,
    DataCenter,
    Campus,
    Branch,
    Carrier,
    Internet,
    Cloud,
    Management,
}

// ---------------------------------------------------------------- devices

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Device {
    pub id: DeviceId,
    pub hostname: String,
    pub site: Option<SiteId>,
    pub role: Role,
    pub vendor: Vendor,
    /// OS family, e.g. "junos", "ios-xe", "nx-os", "eos", "pan-os", "fortios".
    pub os: String,
    pub os_version: String,
    pub model: String,
    pub serial: String,
    pub mgmt_ip: Option<String>,
    /// Loopback / router-id addresses (CIDR or plain).
    pub loopbacks: Vec<String>,
    pub router_id: Option<String>,
    pub asn: Option<u32>,
    pub vrfs: Vec<String>,
    pub interfaces: Vec<Interface>,
    pub origin: Origin,
    pub confidence: Confidence,
    /// Sources this device was built from.
    pub sources: Vec<SourceId>,
    pub parse: ParseStats,
    pub evidence: Vec<Evidence>,
    /// Free key/values the backend wants to surface in the inspector.
    pub attributes: BTreeMap<String, String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Internet,
    ProviderEdge,
    Router,
    WanEdge,
    InternetEdge,
    Firewall,
    LoadBalancer,
    Spine,
    Core,
    Distribution,
    Leaf,
    Access,
    Switch,
    WirelessController,
    AccessPoint,
    CloudGateway,
    Server,
    TerminalServer,
    Host,
    Group,
    #[default]
    Unknown,
}

impl Role {
    /// Tier used by hierarchical layout: lower is higher on the page.
    pub fn tier(self) -> u8 {
        use Role::*;
        match self {
            Internet | CloudGateway => 0,
            ProviderEdge => 1,
            InternetEdge | WanEdge | Router => 2,
            Firewall | LoadBalancer => 3,
            Spine | Core => 4,
            Distribution | WirelessController => 5,
            Leaf | Access | Switch | TerminalServer => 6,
            AccessPoint | Server | Host | Group | Unknown => 7,
        }
    }
    pub const ALL: [Role; 21] = [
        Role::Internet, Role::ProviderEdge, Role::Router, Role::WanEdge, Role::InternetEdge,
        Role::Firewall, Role::LoadBalancer, Role::Spine, Role::Core, Role::Distribution,
        Role::Leaf, Role::Access, Role::Switch, Role::WirelessController, Role::AccessPoint,
        Role::CloudGateway, Role::Server, Role::TerminalServer, Role::Host, Role::Group, Role::Unknown,
    ];
    pub fn label(self) -> &'static str {
        use Role::*;
        match self {
            Internet => "Internet", ProviderEdge => "Provider edge", Router => "Router",
            WanEdge => "WAN edge", InternetEdge => "Internet edge", Firewall => "Firewall",
            LoadBalancer => "Load balancer", Spine => "Spine", Core => "Core",
            Distribution => "Distribution", Leaf => "Leaf", Access => "Access",
            Switch => "Switch", WirelessController => "Wireless controller",
            AccessPoint => "Access point", CloudGateway => "Cloud gateway", Server => "Server",
            TerminalServer => "Terminal server", Host => "Host", Group => "Group", Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    Cisco,
    Juniper,
    Arista,
    PaloAlto,
    Fortinet,
    Nokia,
    Huawei,
    Mikrotik,
    Linux,
    Cloud,
    Other,
    #[default]
    Unknown,
}

impl Vendor {
    pub fn label(self) -> &'static str {
        use Vendor::*;
        match self {
            Cisco => "Cisco", Juniper => "Juniper", Arista => "Arista", PaloAlto => "Palo Alto",
            Fortinet => "Fortinet", Nokia => "Nokia", Huawei => "Huawei", Mikrotik => "MikroTik",
            Linux => "Linux", Cloud => "Cloud", Other => "Other", Unknown => "Unknown",
        }
    }
    pub const ALL: [Vendor; 12] = [
        Vendor::Cisco, Vendor::Juniper, Vendor::Arista, Vendor::PaloAlto, Vendor::Fortinet,
        Vendor::Nokia, Vendor::Huawei, Vendor::Mikrotik, Vendor::Linux, Vendor::Cloud,
        Vendor::Other, Vendor::Unknown,
    ];
}

/// How an object came to exist in the model.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Built from a parsed configuration / show output.
    #[default]
    Parsed,
    /// Synthesised by the backend from indirect evidence (e.g. a PE inferred
    /// from eBGP neighbours). Drawn dashed amber with a "?".
    Inferred,
    /// Outside the analysed estate (ISP, Internet, customer).
    External,
    /// Created by hand in the frontend. The backend never emits this.
    Manual,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Low,
    Medium,
    #[default]
    High,
    /// Asserted by a human; never overridden by re-import.
    Asserted,
}

impl Confidence {
    pub fn bars(self) -> u8 {
        match self {
            Confidence::Low => 1,
            Confidence::Medium => 2,
            Confidence::High => 4,
            Confidence::Asserted => 4,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Confidence::Low => "Low",
            Confidence::Medium => "Medium",
            Confidence::High => "High",
            Confidence::Asserted => "Asserted",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ParseStats {
    pub lines_total: u32,
    pub lines_parsed: u32,
    pub lines_unrecognized: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Interface {
    pub name: String,
    pub description: String,
    pub kind: InterfaceKind,
    pub admin_up: bool,
    /// Operational state when known from show output; `None` = config only.
    pub oper_up: Option<bool>,
    pub addresses: Vec<String>,
    pub vrf: Option<String>,
    pub mtu: Option<u32>,
    pub speed_mbps: Option<u64>,
    /// Parent bundle (LAG / port-channel / ae) when this is a member.
    pub lag_parent: Option<String>,
    pub access_vlan: Option<u16>,
    pub trunk_vlans: Vec<u16>,
    /// Resolved neighbour, if the backend linked this interface.
    pub peer: Option<InterfaceRef>,
    /// How the peer was learned, e.g. "lldp", "p2p-subnet", "bgp".
    pub peer_via: Vec<Discovery>,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    #[default]
    Physical,
    Lag,
    Subinterface,
    Vlan,
    Loopback,
    Tunnel,
    Management,
    Other,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(default)]
pub struct InterfaceRef {
    pub device: DeviceId,
    /// Interface name; empty when the far end is unknown (inferred device).
    pub interface: String,
}

// ---------------------------------------------------------------- links

/// The layer a relationship belongs to. Every layer can be toggled
/// independently in the frontend.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    #[default]
    Physical,
    Lag,
    L2,
    L3,
    Igp,
    Bgp,
    OverlayIpsec,
    OverlayVxlan,
    Management,
}

impl Layer {
    pub const ALL: [Layer; 9] = [
        Layer::Physical, Layer::Lag, Layer::L2, Layer::L3, Layer::Igp, Layer::Bgp,
        Layer::OverlayIpsec, Layer::OverlayVxlan, Layer::Management,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Layer::Physical => "Physical",
            Layer::Lag => "LAG / port-channel",
            Layer::L2 => "L2 · VLAN domains",
            Layer::L3 => "L3 · subnets",
            Layer::Igp => "OSPF / IS-IS",
            Layer::Bgp => "BGP sessions",
            Layer::OverlayIpsec => "Overlay · IPsec/GRE",
            Layer::OverlayVxlan => "Overlay · VXLAN/EVPN",
            Layer::Management => "Management / OOB",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Discovery {
    /// Both ends agree in LLDP/CDP.
    Lldp,
    /// One side only in LLDP/CDP.
    LldpOneSided,
    /// /30, /31, /127 with exactly two members in one VRF.
    P2pSubnet,
    /// Shared multi-access subnet.
    SharedSubnet,
    /// Routing adjacency (OSPF/IS-IS/BGP neighbour statements).
    RoutingAdjacency,
    /// Tunnel endpoint configuration.
    TunnelEndpoint,
    /// MAC / ARP table correlation.
    MacArp,
    /// Interface description (weak).
    Description,
    /// Drawn or asserted by a human.
    Manual,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Link {
    pub id: LinkId,
    pub a: InterfaceRef,
    pub b: InterfaceRef,
    pub layer: Layer,
    pub speed_mbps: Option<u64>,
    /// Member links for a LAG, as `(a-side, b-side)` interface names.
    pub members: Vec<(String, String)>,
    /// Address on each side, e.g. "10.1.0.1/31".
    pub a_address: Option<String>,
    pub b_address: Option<String>,
    pub vrf: Option<String>,
    pub mtu: (Option<u32>, Option<u32>),
    pub origin: Origin,
    pub confidence: Confidence,
    pub discovered_by: Vec<Discovery>,
    pub evidence: Vec<Evidence>,
    /// Short label the backend suggests for the middle of the link.
    pub label: Option<String>,
}

// ---------------------------------------------------------------- L3

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Vrf {
    pub name: String,
    pub route_distinguishers: Vec<String>,
    pub import_targets: Vec<String>,
    pub export_targets: Vec<String>,
    pub devices: Vec<DeviceId>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Subnet {
    pub id: SubnetId,
    /// Prefix in CIDR form.
    pub prefix: String,
    pub vrf: Option<String>,
    pub members: Vec<InterfaceRef>,
    pub gateway: Option<String>,
    pub vlan: Option<u16>,
    pub description: String,
    /// Other subnets (by id) this one overlaps with.
    pub overlaps: Vec<SubnetId>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    #[default]
    Bgp,
    Ospf,
    Isis,
    Eigrp,
    Rip,
    Static,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SessionEnd {
    pub device: DeviceId,
    pub address: Option<String>,
    pub asn: Option<u32>,
    pub vrf: Option<String>,
    pub interface: Option<String>,
    /// Policies (route-maps, policy-statements) applied on this side.
    pub policies: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RoutingSession {
    pub id: SessionId,
    pub protocol: Protocol,
    pub a: SessionEnd,
    pub b: SessionEnd,
    /// OSPF/IS-IS area, BGP peer-group, etc.
    pub area_or_group: Option<String>,
    /// "ebgp", "ibgp", "rr-client"...
    pub kind: String,
    pub confidence: Confidence,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TunnelKind {
    #[default]
    Ipsec,
    Gre,
    Dmvpn,
    Vxlan,
    Mpls,
    SdWan,
    Other,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tunnel {
    pub id: TunnelId,
    pub kind: TunnelKind,
    pub a: InterfaceRef,
    pub b: InterfaceRef,
    pub a_endpoint: Option<String>,
    pub b_endpoint: Option<String>,
    pub vni: Option<u32>,
    pub vrf: Option<String>,
    /// Number of tunnels this entry stands for (bundled tunnels), default 1.
    pub count: u32,
    pub confidence: Confidence,
    pub evidence: Vec<Evidence>,
}

// ---------------------------------------------------------------- evidence

/// A pointer from a derived fact to the source text that proves it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Evidence {
    pub source: SourceId,
    /// 1-based inclusive line range.
    pub line_start: u32,
    pub line_end: u32,
    /// Identifier of the parser rule that produced the fact.
    pub rule: String,
    /// Short human description of the fact, e.g. "vrf member", "peer AS".
    pub fact: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SourceFile {
    pub id: SourceId,
    /// Path relative to the import root, forward slashes.
    pub path: String,
    pub sha256: String,
    pub vendor: Vendor,
    pub kind: SourceKind,
    /// Redacted text. Optional: the backend may omit large files and the
    /// frontend will show "source not embedded".
    pub text: Option<String>,
    /// Lines (1-based) that were redacted.
    pub redacted_lines: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    #[default]
    RunningConfig,
    StartupConfig,
    ShowOutput,
    Inventory,
    Other,
}

// ---------------------------------------------------------------- findings

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warn,
    #[default]
    Info,
}

/// Reference to any model object, used by findings and unresolved items.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(tag = "type", content = "id", rename_all = "snake_case")]
pub enum ObjectRef {
    Device(DeviceId),
    Interface(InterfaceRef),
    Link(LinkId),
    Subnet(SubnetId),
    Session(SessionId),
    Tunnel(TunnelId),
    Site(SiteId),
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum FindingState {
    #[default]
    Open,
    Accepted,
    Snoozed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Finding {
    pub id: FindingId,
    pub severity: Severity,
    /// "addressing", "topology", "overlap", "consistency", "mtu", ...
    pub category: String,
    /// Short object label shown in the Object column.
    pub object_label: String,
    pub objects: Vec<ObjectRef>,
    pub message: String,
    /// Short evidence pointer shown in the Evidence column.
    pub evidence_label: String,
    pub evidence: Vec<Evidence>,
    pub state: FindingState,
    /// Identifier of the check that produced this finding.
    pub check: String,
}

/// Something the backend could not resolve and wants a human to look at.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Unresolved {
    pub id: String,
    pub device: Option<DeviceId>,
    pub object: Option<ObjectRef>,
    pub message: String,
    /// Suggested action labels, e.g. "Attach config…", "Resolve…".
    pub actions: Vec<String>,
    pub evidence: Vec<Evidence>,
}

// ---------------------------------------------------------------- helpers

impl NetworkModel {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }
    pub fn source(&self, id: &str) -> Option<&SourceFile> {
        self.sources.iter().find(|s| s.id == id)
    }
    pub fn link(&self, id: &str) -> Option<&Link> {
        self.links.iter().find(|l| l.id == id)
    }
    /// Checks the schema major version.
    pub fn is_compatible(&self) -> bool {
        let major = |s: &str| s.split('.').next().unwrap_or("").to_string();
        major(&self.schema_version) == major(crate::SCHEMA_VERSION)
    }
    pub fn vendor_list(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .devices
            .iter()
            .filter(|d| d.origin == Origin::Parsed && !d.os.is_empty())
            .map(|d| d.os.clone())
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

impl Device {
    pub fn interface(&self, name: &str) -> Option<&Interface> {
        self.interfaces.iter().find(|i| i.name == name)
    }
}
