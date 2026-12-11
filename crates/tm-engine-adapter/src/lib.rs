//! # tm-engine-adapter — the reconstruction engine behind the frontend contract
//!
//! This crate is the **only** place that knows both the engine's canonical
//! types (`topology_mapper_engine::Snapshot`, `Relationship`, `Endpoint`, ...)
//! and the frontend's display model (`tm_model::NetworkModel`). When the
//! engine grows, this file is what changes; the frontend does not.
//!
//! Responsibilities:
//! * read the files the user picked (the engine does no I/O),
//! * call `reconstruct_with` and forward its progress events,
//! * convert the snapshot to `NetworkModel` (see the mapping table in
//!   `docs/INTEGRATION.md`).
//!
//! Presentation-only heuristics (device role from hostname, OS badge) live
//! here, are marked `heuristic` in device attributes, and never feed back into
//! the engine.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use tm_model::api::*;
use tm_model::*;
use topology_mapper_engine as engine;
use engine::{Endpoint, RelationshipKind as K, Status};

pub struct EngineBackend {
    /// Optional physical observations (e.g. Batfish layer1) to pass along.
    pub observations: Vec<engine::Observation>,
}

impl Default for EngineBackend {
    fn default() -> Self {
        Self { observations: vec![] }
    }
}

impl Backend for EngineBackend {
    fn info(&self) -> BackendInfo {
        BackendInfo {
            name: "topology-mapper-engine".into(),
            version: "0.1.0".into(),
            is_fixture: false,
            capabilities: Capabilities { import: true, analyze: false, path_trace: false, what_if: false, diff: false },
            supported_os: vec!["ios-style".into(), "junos-set".into()],
        }
    }

    fn import(&mut self, req: &ImportRequest, progress: &dyn Progress) -> BackendResult<ImportResult> {
        let mut log = vec![];
        let mut sources = vec![];
        let mut observations = self.observations.clone();
        for f in &req.files {
            match std::fs::read(&f.path) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    let id = if f.relative_path.is_empty() { f.path.clone() } else { f.relative_path.clone() };
                    let mut s = engine::Source::new(id.clone(), text);
                    if let Some(os) = &f.os_override {
                        s.format = match os.as_str() {
                            "junos" | "junos-set" | "junos_set" => engine::Format::JunosSet,
                            "ios-style" | "ios" | "ios-xe" | "nx-os" | "eos" | "cli" => engine::Format::Cli,
                            _ => engine::Format::Auto,
                        };
                    }
                    // Batfish layer-1 manifests are observations, not configs.
                    if id.ends_with(".json") && (s.text.contains("\"node1\"") || s.text.contains("interfaceName")) {
                        match engine::batfish_layer1(&s) {
                            Ok(obs) => {
                                log.push(LogEntry { level: Severity::Info, source: Some(id.clone()), line: None, message: format!("{} physical observations from Batfish layer1", obs.len()) });
                                observations.extend(obs);
                            }
                            Err(e) => log.push(LogEntry { level: Severity::Error, source: Some(id.clone()), line: None, message: format!("layer1 decode error: {e}") }),
                        }
                        continue;
                    }
                    sources.push(s);
                }
                Err(e) => log.push(LogEntry { level: Severity::Error, source: None, line: None, message: format!("{}: {e}", f.path) }),
            }
        }
        if progress.cancelled() {
            return Err(BackendError::Cancelled);
        }
        let snapshot = engine::reconstruct_with(&sources, &observations, &engine::BuiltinAdapters, |ev| match ev {
            engine::Event::SourceParsed { completed, total } => progress.report(completed as f32 / total.max(1) as f32 * 0.9, &format!("parsed {completed}/{total}")),
            engine::Event::InventoryReady { devices } => progress.report(0.92, &format!("{devices} devices; extracting relationships")),
            engine::Event::Complete { relationships, diagnostics } => progress.report(1.0, &format!("{relationships} relationships, {diagnostics} diagnostics")),
        });
        let mut model = convert(&snapshot, &sources, &req.options);
        for d in &snapshot.diagnostics {
            log.push(LogEntry {
                level: severity_of(&d.code),
                source: d.references.first().map(|r| r.source.clone()),
                line: d.references.first().and_then(|r| r.line).map(|l| l as u32),
                message: format!("{}: {}", d.code, d.detail),
            });
        }
        model.snapshot.producer = "topology-mapper-engine 0.1.0".into();
        Ok(ImportResult { model, log })
    }
}

pub fn severity_of(code: &str) -> Severity {
    match code {
        "unsupported_format" | "duplicate_source" | "invalid_address" | "conflicting_observations" | "empty_inventory" => Severity::Error,
        "unmodeled_syntax" | "ambiguous_prefix" | "missing_local_as" | "unresolved_observation" | "multiple_addresses_in_prefix" | "physical_self_link" | "filename_identity" | "prefix_may_be_indirect" => Severity::Warn,
        _ => Severity::Info,
    }
}

fn evidence(refs: &[engine::SourceRef], rule: &str, fact: &str) -> Vec<Evidence> {
    refs.iter()
        .map(|r| Evidence {
            source: r.source.clone(),
            line_start: r.line.unwrap_or(0) as u32,
            line_end: r.line.unwrap_or(0) as u32,
            rule: rule.to_string(),
            fact: if let Some(p) = &r.pointer { format!("{fact} ({p})") } else { fact.to_string() },
        })
        .collect()
}

fn status_meta(s: Status) -> (Origin, Confidence) {
    match s {
        Status::Observed | Status::Configured => (Origin::Parsed, Confidence::High),
        Status::Inferred | Status::Candidate => (Origin::Parsed, Confidence::Medium),
        Status::Ambiguous | Status::Unresolved => (Origin::Inferred, Confidence::Low),
    }
}

/// Presentation heuristic only — the engine does not classify roles.
pub fn guess_role(name: &str, has_bgp: bool, has_vlan_ifs: bool) -> Role {
    let n = name.to_ascii_lowercase();
    let has = |s: &str| n.contains(s);
    if has("spine") {
        Role::Spine
    } else if has("leaf") || has("tor") {
        Role::Leaf
    } else if has("core") {
        Role::Core
    } else if has("dist") || has("agg") {
        Role::Distribution
    } else if has("fw") || has("firewall") || has("asa") || has("srx") || has("palo") || has("forti") {
        Role::Firewall
    } else if has("wlc") {
        Role::WirelessController
    } else if has("wan") {
        Role::WanEdge
    } else if has("inet") || has("border") || has("edge") || has("isp") {
        Role::InternetEdge
    } else if n.starts_with("pe") || has("-pe") || has("_pe") {
        Role::ProviderEdge
    } else if has("acc") || has("-sw") || has("switch") {
        Role::Access
    } else if has("rtr") || has("router") || has("-r") || has("ce") {
        Role::Router
    } else if has_bgp {
        Role::Router
    } else if has_vlan_ifs {
        Role::Switch
    } else {
        Role::Router
    }
}

fn os_of(platform: &str) -> (&'static str, Vendor) {
    match platform {
        "junos_set" => ("junos", Vendor::Juniper),
        "ios_style" => ("ios-style", Vendor::Unknown),
        _ => ("", Vendor::Unknown),
    }
}

/// Converts an engine snapshot into the frontend display model.
pub fn convert(s: &engine::Snapshot, sources: &[engine::Source], opt: &ImportOptions) -> NetworkModel {
    let mut m = NetworkModel { schema_version: SCHEMA_VERSION.into(), ..Default::default() };
    m.snapshot.network_name = if opt.network_name.is_empty() { "imported-network".into() } else { opt.network_name.clone() };
    m.snapshot.label = opt.snapshot_label.clone();
    // display name for an interface key
    let ifname = |dev: &str, key: &str| -> String {
        s.devices.get(dev).and_then(|d| d.interfaces.get(key)).map(|i| i.name.clone()).unwrap_or_else(|| key.to_string())
    };
    // sites from scopes
    let mut scopes = BTreeSet::new();
    for (key, d) in &s.devices {
        if !d.scope.is_empty() {
            scopes.insert(d.scope.clone());
        }
        let (os, vendor) = os_of(&d.platform);
        let has_vlan = d.interfaces.keys().any(|k| k.starts_with("vlan"));
        let mut attributes = BTreeMap::new();
        attributes.insert("platform".into(), d.platform.clone());
        attributes.insert("role".into(), "heuristic (hostname)".into());
        let mut vrfs: BTreeSet<String> = d.interfaces.values().map(|i| i.vrf.clone()).filter(|v| !v.is_empty()).collect();
        vrfs.extend(d.peers.iter().map(|p| p.vrf.clone()).filter(|v| !v.is_empty()));
        let interfaces = d
            .interfaces
            .values()
            .map(|i| Interface {
                name: i.name.clone(),
                kind: kind_of(&i.name),
                admin_up: !i.disabled,
                oper_up: None,
                addresses: i.addresses.iter().map(|a| format!("{}/{}", a.ip, a.prefix_len)).collect(),
                vrf: if i.vrf.is_empty() { None } else { Some(i.vrf.clone()) },
                description: i.attributes.get("description").map(|f| f.value.clone()).unwrap_or_default(),
                mtu: i.attributes.get("mtu").and_then(|f| f.value.parse().ok()),
                evidence: evidence(std::slice::from_ref(&i.reference), "engine.interface", "interface"),
                ..Default::default()
            })
            .collect();
        let loopbacks = d
            .interfaces
            .iter()
            .filter(|(k, _)| k.starts_with("loopback") || k.starts_with("lo"))
            .flat_map(|(_, i)| i.addresses.iter().map(|a| a.ip.to_string()))
            .collect();
        m.devices.push(Device {
            id: key.clone(),
            hostname: d.name.clone(),
            site: if d.scope.is_empty() { None } else { Some(d.scope.clone()) },
            role: guess_role(&d.name, !d.peers.is_empty(), has_vlan),
            vendor,
            os: os.into(),
            asn: d.peers.first().map(|p| p.local_as),
            vrfs: vrfs.into_iter().collect(),
            interfaces,
            loopbacks,
            origin: Origin::Parsed,
            confidence: Confidence::High,
            sources: vec![key.clone()],
            evidence: evidence(std::slice::from_ref(&d.reference), "engine.device", "device"),
            attributes,
            ..Default::default()
        });
    }
    m.sites = scopes.into_iter().map(|sc| Site { id: sc.clone(), name: sc.clone(), description: String::new(), kind: SiteKind::Generic }).collect();
    // sources (embedded for the evidence viewer)
    let mut device_of_source: HashMap<String, String> = HashMap::new();
    for (k, _) in &s.devices {
        device_of_source.insert(k.clone(), k.clone());
    }
    m.sources = sources
        .iter()
        .map(|src| SourceFile {
            id: src.name.clone(),
            path: src.name.clone(),
            sha256: String::new(),
            vendor: Vendor::Unknown,
            kind: SourceKind::RunningConfig,
            text: if opt.embed_sources { Some(src.text.clone()) } else { None },
            redacted_lines: vec![],
        })
        .collect();
    // relationships
    let mut extra_nodes: BTreeMap<String, Device> = BTreeMap::new();
    let mut infer = |id: String, label: String, role: Role, site: Option<String>| -> String {
        extra_nodes.entry(id.clone()).or_insert_with(|| Device {
            id: id.clone(),
            hostname: label,
            role,
            site,
            origin: Origin::Inferred,
            confidence: Confidence::Low,
            ..Default::default()
        });
        id
    };
    // count prefix segment members
    let mut seg_members: HashMap<String, usize> = HashMap::new();
    for r in s.relationships.iter().filter(|r| r.kind == K::PrefixMembership) {
        for e in [&r.a, &r.b] {
            if let Endpoint::PrefixSegment { vrf, prefix, scope, .. } = e {
                *seg_members.entry(format!("{scope}|{vrf}|{prefix}")).or_default() += 1;
            }
        }
    }
    let mut seq = 0usize;
    let mut next = |p: &str| {
        seq += 1;
        format!("{p}-{seq:04}")
    };
    let resolve = |e: &Endpoint, infer: &mut dyn FnMut(String, String, Role, Option<String>) -> String| -> Option<InterfaceRef> {
        match e {
            Endpoint::Interface { device, interface } => Some(InterfaceRef { device: device.clone(), interface: ifname(device, interface) }),
            Endpoint::RoutingInstance { device, .. } => Some(InterfaceRef { device: device.clone(), interface: String::new() }),
            Endpoint::UnresolvedInterface { name, interface } => {
                let id = infer(format!("unresolved:{name}"), format!("{name} ?"), Role::Unknown, None);
                Some(InterfaceRef { device: id, interface: interface.clone() })
            }
            Endpoint::UnresolvedAddress { vrf, address, .. } => {
                let id = infer(format!("addr:{vrf}:{address}"), format!("? {address}"), Role::Unknown, None);
                Some(InterfaceRef { device: id, interface: String::new() })
            }
            Endpoint::PrefixSegment { scope, vrf, prefix, .. } => {
                let id = infer(format!("segment:{scope}|{vrf}|{prefix}"), format!("{prefix}"), Role::Switch, if scope.is_empty() { None } else { Some(scope.clone()) });
                Some(InterfaceRef { device: id, interface: String::new() })
            }
            Endpoint::RouteTarget { .. } => None,
        }
    };
    let mut vrf_rt: BTreeMap<String, Vrf> = BTreeMap::new();
    for r in &s.relationships {
        let (origin, confidence) = status_meta(r.status);
        let fact = format!("{:?} · {:?}", r.kind, r.status).to_lowercase();
        let ev = evidence(&r.references, &r.rule, &fact);
        match r.kind {
            K::RouteTargetImport | K::RouteTargetExport => {
                let (inst, rt) = match (&r.a, &r.b) {
                    (Endpoint::RoutingInstance { device, vrf }, Endpoint::RouteTarget { value }) | (Endpoint::RouteTarget { value }, Endpoint::RoutingInstance { device, vrf }) => ((device.clone(), vrf.clone()), value.clone()),
                    _ => continue,
                };
                let v = vrf_rt.entry(inst.1.clone()).or_insert_with(|| Vrf { name: inst.1.clone(), ..Default::default() });
                if !v.devices.contains(&inst.0) {
                    v.devices.push(inst.0.clone());
                }
                let list = if r.kind == K::RouteTargetImport { &mut v.import_targets } else { &mut v.export_targets };
                if !list.contains(&rt) {
                    list.push(rt);
                }
                continue;
            }
            K::TunnelSource => continue,
            K::PrefixMembership => {
                let seg_key = [&r.a, &r.b].iter().find_map(|e| match e {
                    Endpoint::PrefixSegment { scope, vrf, prefix, .. } => Some(format!("{scope}|{vrf}|{prefix}")),
                    _ => None,
                });
                let Some(seg_key) = seg_key else { continue };
                let parts: Vec<&str> = seg_key.splitn(3, '|').collect();
                let sid = format!("subnet:{seg_key}");
                if !m.subnets.iter().any(|x| x.id == sid) {
                    m.subnets.push(Subnet { id: sid.clone(), prefix: parts[2].into(), vrf: if parts[1].is_empty() { None } else { Some(parts[1].into()) }, ..Default::default() });
                }
                let member = [&r.a, &r.b].iter().find_map(|e| match e {
                    Endpoint::Interface { device, interface } => Some(InterfaceRef { device: device.clone(), interface: ifname(device, interface) }),
                    _ => None,
                });
                if let Some(mm) = member.clone() {
                    if let Some(sn) = m.subnets.iter_mut().find(|x| x.id == sid) {
                        sn.members.push(mm);
                    }
                }
                // shared multi-access segment: draw an implied segment node
                if seg_members.get(&seg_key).copied().unwrap_or(0) >= 3 {
                    let (Some(a), Some(b)) = (resolve(&r.a, &mut infer), resolve(&r.b, &mut infer)) else { continue };
                    m.links.push(Link { id: next("seg"), a, b, layer: Layer::L3, origin: Origin::Parsed, confidence, discovered_by: vec![Discovery::SharedSubnet], evidence: ev, ..Default::default() });
                }
                continue;
            }
            _ => {}
        }
        let (Some(a), Some(b)) = (resolve(&r.a, &mut infer), resolve(&r.b, &mut infer)) else { continue };
        match r.kind {
            K::Physical => m.links.push(Link { id: next("phy"), a, b, layer: Layer::Physical, origin, confidence, discovered_by: vec![Discovery::Lldp], evidence: ev, ..Default::default() }),
            K::RoutedAdjacency => {
                let prefix = r.attributes.get("prefix").cloned();
                m.links.push(Link { id: next("l3"), a, b, layer: Layer::L3, origin, confidence, discovered_by: vec![Discovery::P2pSubnet], evidence: ev, label: prefix, ..Default::default() })
            }
            K::L2AccessContinuity => m.links.push(Link { id: next("l2"), a, b, layer: Layer::L2, origin, confidence, evidence: ev, ..Default::default() }),
            K::MplsCapableLink => {
                if let Some(l) = m.links.iter_mut().find(|l| l.layer == Layer::L3 && ((l.a == a && l.b == b) || (l.a == b && l.b == a))) {
                    l.label = Some(format!("{} · MPLS", l.label.clone().unwrap_or_default()).trim_start_matches(" · ").to_string());
                }
            }
            K::OspfAdjacency | K::BgpSession | K::BgpPeerReference => {
                let protocol = if r.kind == K::OspfAdjacency { Protocol::Ospf } else { Protocol::Bgp };
                let unresolved = r.kind == K::BgpPeerReference;
                let peer_info = |dev: &str| s.devices.get(dev).and_then(|d| d.peers.first()).map(|p| p.local_as);
                let (asa, asb) = (peer_info(&a.device), peer_info(&b.device));
                let kind = match (protocol, asa, asb) {
                    (Protocol::Bgp, Some(x), Some(y)) if x == y => "iBGP",
                    (Protocol::Bgp, _, _) if unresolved => "BGP ?",
                    (Protocol::Bgp, _, _) => "eBGP",
                    _ => "OSPF",
                };
                if unresolved {
                    m.unresolved.push(Unresolved {
                        id: next("U"),
                        device: Some(a.device.clone()),
                        object: Some(ObjectRef::Device(b.device.clone())),
                        message: format!("BGP neighbor {} has no matching device in the snapshot ({:?}).", b.device.trim_start_matches("addr:"), r.status),
                        actions: vec!["Attach config…".into()],
                        evidence: ev.clone(),
                    });
                }
                m.sessions.push(RoutingSession {
                    id: next("sess"),
                    protocol,
                    a: SessionEnd { device: a.device.clone(), interface: Some(a.interface.clone()).filter(|s| !s.is_empty()), asn: asa, ..Default::default() },
                    b: SessionEnd { device: b.device.clone(), interface: Some(b.interface.clone()).filter(|s| !s.is_empty()), asn: asb, ..Default::default() },
                    kind: kind.into(),
                    confidence,
                    evidence: ev,
                    ..Default::default()
                });
            }
            K::Tunnel | K::TunnelDestinationReference => m.tunnels.push(Tunnel {
                id: next("tun"),
                kind: TunnelKind::Gre,
                a: a.clone(),
                b: b.clone(),
                count: 1,
                confidence,
                evidence: ev,
                ..Default::default()
            }),
            _ => {}
        }
    }
    m.vrfs = vrf_rt.into_values().collect();
    m.devices.extend(extra_nodes.into_values());
    // diagnostics → findings
    for (i, d) in s.diagnostics.iter().enumerate() {
        let objects: Vec<ObjectRef> = d.references.iter().filter_map(|r| device_of_source.get(&r.source)).map(|id| ObjectRef::Device(id.clone())).collect::<BTreeSet<_>>().into_iter().collect();
        m.findings.push(Finding {
            id: format!("D-{:04}", i + 1),
            severity: severity_of(&d.code),
            category: d.code.replace('_', " "),
            object_label: d.references.first().map(|r| r.source.clone()).unwrap_or_default(),
            objects,
            message: d.detail.clone(),
            evidence_label: d.references.first().map(|r| r.line.map(|l| format!("L{l}")).or(r.pointer.clone()).unwrap_or_default()).unwrap_or_default(),
            evidence: evidence(&d.references, &d.code, &d.code),
            state: FindingState::Open,
            check: format!("engine.{}", d.code),
        });
    }
    let total: usize = sources.iter().map(|s| s.text.lines().count()).sum();
    let unmodeled = s.diagnostics.iter().filter(|d| d.code == "unmodeled_syntax").map(|d| d.references.len().max(1)).sum::<usize>();
    m.snapshot.parse_coverage = if total == 0 { 0.0 } else { 1.0 - unmodeled as f32 / total as f32 };
    m
}

fn kind_of(name: &str) -> InterfaceKind {
    let n = name.to_ascii_lowercase();
    if n.starts_with("lo") {
        InterfaceKind::Loopback
    } else if n.starts_with("vlan") || n.starts_with("irb") {
        InterfaceKind::Vlan
    } else if n.starts_with("tun") || n.starts_with("gr-") || n.starts_with("st0") {
        InterfaceKind::Tunnel
    } else if n.starts_with("port-channel") || n.starts_with("po") || n.starts_with("ae") {
        InterfaceKind::Lag
    } else if n.contains('.') {
        InterfaceKind::Subinterface
    } else if n.starts_with("mgmt") || n.starts_with("em") || n.starts_with("fxp") {
        InterfaceKind::Management
    } else {
        InterfaceKind::Physical
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engine_snapshot_converts_to_model() {
        let sources = [
            engine::Source::new("edge-a.cfg", "hostname edge-a\ninterface Ethernet1\n ip address 192.0.2.0/31\nrouter bgp 64496\n neighbor 192.0.2.1 remote-as 64497\n neighbor 198.51.100.7 remote-as 64510"),
            engine::Source::new("edge-b.cfg", "hostname edge-b\ninterface Ethernet1\n ip address 192.0.2.1/31\nrouter bgp 64497\n neighbor 192.0.2.0 remote-as 64496"),
        ];
        let snap = engine::reconstruct(&sources, &[]);
        let m = convert(&snap, &sources, &ImportOptions::default());
        assert_eq!(m.devices.iter().filter(|d| d.origin == Origin::Parsed).count(), 2);
        assert!(m.links.iter().any(|l| l.layer == Layer::L3), "routed adjacency becomes an L3 link: {:#?}", snap.relationships);
        // round-trips as JSON
        let j = serde_json::to_string(&m).unwrap();
        let _: NetworkModel = serde_json::from_str(&j).unwrap();
    }
}
