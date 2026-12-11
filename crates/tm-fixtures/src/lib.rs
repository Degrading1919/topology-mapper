//! # tm-fixtures — TEMPORARY fixture data and fixture backend
//!
//! **Nothing in this crate is real reconstruction.** It exists so the
//! frontend can be developed, demonstrated and tested before the real
//! backend lands. Everything it produces is marked:
//! * `SnapshotMeta::is_fixture = true` and `producer = "fixture"`,
//! * `BackendInfo::is_fixture = true` (the status bar shows "FIXTURE BACKEND").
//!
//! The demo network ("Kestrel Logistics") is the one shown in the product
//! mockup: two data centres, an HQ campus, branches, an opaque carrier L3VPN
//! and an IPsec-attached cloud VPC, across six vendor OSes. All names, ASNs
//! and public addresses are fictional / documentation ranges.
//!
//! Remove this crate from `tm-app` once the real backend is wired in (see
//! `docs/INTEGRATION.md`).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use tm_diagram::doc::*;
use tm_model::api::*;
use tm_model::*;

pub const DC1_WAN_R1: &str = include_str!("configs/dc1-wan-r1.conf");
pub const BR_CHI_01_R1: &str = include_str!("configs/br-chi-01-r1.cfg");
pub const DC2_SPINE_2: &str = include_str!("configs/dc2-spine-2.cfg");

// --------------------------------------------------------------- model

struct Dev<'a> {
    id: &'a str,
    site: &'a str,
    role: Role,
    vendor: Vendor,
    os: &'a str,
    model: &'a str,
    lo: &'a str,
    origin: Origin,
}

#[allow(clippy::too_many_arguments)]
fn d<'a>(id: &'a str, site: &'a str, role: Role, vendor: Vendor, os: &'a str, model: &'a str, lo: &'a str, origin: Origin) -> Dev<'a> {
    Dev { id, site, role, vendor, os, model, lo, origin }
}

/// Line number (1-based) of the first line containing `needle`.
fn line_of(text: &str, needle: &str) -> u32 {
    text.lines().position(|l| l.contains(needle)).map(|i| i as u32 + 1).unwrap_or(1)
}
fn ev(src: &str, text: &str, needle: &str, rule: &str, fact: &str) -> Evidence {
    let l = line_of(text, needle);
    Evidence { source: src.into(), line_start: l, line_end: l, rule: rule.into(), fact: fact.into() }
}

/// Builds the fixture network model.
pub fn kestrel_model() -> NetworkModel {
    use Origin::*;
    use Role::*;
    use Vendor::{Arista, Cisco, Cloud, Fortinet, Juniper, Linux, Other, PaloAlto};
    #[allow(non_upper_case_globals)]
    const Unknown: Role = Role::Unknown;
    const UV: Vendor = Vendor::Unknown;
    let sites = vec![
        Site { id: "oob".into(), name: "OOB / MGMT".into(), description: "3 devices · vrf mgmt".into(), kind: SiteKind::Management },
        Site { id: "internet".into(), name: "External · Internet".into(), description: "not in snapshot".into(), kind: SiteKind::Internet },
        Site { id: "cloud".into(), name: "Cloud · vpc-prod-east".into(), description: "aws-like VGW".into(), kind: SiteKind::Cloud },
        Site { id: "dc1".into(), name: "DC1 · Reston".into(), description: "AS64496 · 13 devices · EVPN fabric".into(), kind: SiteKind::DataCenter },
        Site { id: "carrier".into(), name: "Carrier L3VPN · AS64510".into(), description: "opaque · 3 PEs inferred".into(), kind: SiteKind::Carrier },
        Site { id: "dc2".into(), name: "DC2 · Phoenix".into(), description: "AS64496 · 12 devices · VXLAN flood-learn".into(), kind: SiteKind::DataCenter },
        Site { id: "hq".into(), name: "HQ Campus · Reston".into(), description: "27 devices · 2 collapsed".into(), kind: SiteKind::Campus },
        Site { id: "branches".into(), name: "Branches".into(), description: "41 sites · 3 expanded".into(), kind: SiteKind::Branch },
    ];
    let devs = vec![
        d("oob-sw-01", "oob", Switch, Juniper, "junos", "EX3400", "10.0.1.2", Parsed),
        d("nms-01", "oob", Server, Linux, "", "", "10.0.1.50", Parsed),
        d("oob-ts-01", "oob", TerminalServer, Other, "", "OpenGear", "10.0.1.5", Parsed),
        d("inet", "internet", Internet, UV, "", "", "", External),
        d("isp-a", "internet", Router, UV, "", "", "198.51.100.1", External),
        d("isp-b", "internet", Router, UV, "", "", "203.0.113.9", External),
        d("vgw-prod-east", "cloud", CloudGateway, Cloud, "", "", "", Parsed),
        d("app-subnets", "cloud", Group, Cloud, "", "", "", Parsed),
        d("dc1-edge-r1", "dc1", InternetEdge, Juniper, "junos", "MX204", "10.255.0.11", Parsed),
        d("dc1-edge-r2", "dc1", InternetEdge, Juniper, "junos", "MX204", "10.255.0.12", Parsed),
        d("dc1-wan-r1", "dc1", WanEdge, Juniper, "junos", "MX204", "10.255.0.21", Parsed),
        d("dc1-fw-a", "dc1", Firewall, PaloAlto, "pan-os", "PA-5450", "", Parsed),
        d("dc1-fw-b", "dc1", Firewall, PaloAlto, "pan-os", "PA-5450", "", Parsed),
        d("dc1-spine-1", "dc1", Spine, Arista, "eos", "7280R3", "10.255.1.1", Parsed),
        d("dc1-spine-2", "dc1", Spine, Arista, "eos", "7280R3", "10.255.1.2", Parsed),
        d("dc1-leaf-01", "dc1", Leaf, Arista, "eos", "7050SX3", "", Parsed),
        d("dc1-leaf-02", "dc1", Leaf, Arista, "eos", "7050SX3", "", Parsed),
        d("dc1-leaf-03", "dc1", Leaf, Arista, "eos", "7050SX3", "", Parsed),
        d("dc1-leaf-04", "dc1", Leaf, Arista, "eos", "7050SX3", "", Parsed),
        d("mpls", "carrier", Internet, UV, "", "", "", Inferred),
        d("PE-A", "carrier", ProviderEdge, UV, "", "", "172.31.12.1", Inferred),
        d("PE-B", "carrier", ProviderEdge, UV, "", "", "172.31.22.1", Inferred),
        d("PE-C", "carrier", ProviderEdge, UV, "", "", "172.31.40.0/22", Inferred),
        d("dc2-wan-r1", "dc2", WanEdge, Cisco, "ios-xe", "ASR1002-HX", "10.255.0.31", Parsed),
        d("dc2-inet-r1", "dc2", InternetEdge, Cisco, "ios-xe", "ASR1001-X", "10.255.0.32", Parsed),
        d("dc2-fw-a", "dc2", Firewall, Fortinet, "fortios", "FG-1800F", "", Parsed),
        d("dc2-fw-b", "dc2", Firewall, Fortinet, "fortios", "FG-1800F", "", Parsed),
        d("dc2-spine-1", "dc2", Spine, Cisco, "nx-os", "N9K-C9364C", "10.255.2.1", Parsed),
        d("dc2-spine-2", "dc2", Spine, Cisco, "nx-os", "N9K-C9364C", "10.255.2.2", Parsed),
        d("dc2-leaf-01", "dc2", Leaf, Cisco, "nx-os", "N9K-C93180YC", "", Parsed),
        d("dc2-leaf-02", "dc2", Leaf, Cisco, "nx-os", "N9K-C93180YC", "", Parsed),
        d("dc2-leaf-03", "dc2", Leaf, Cisco, "nx-os", "N9K-C93180YC", "", Parsed),
        d("dc2-leaf-04", "dc2", Leaf, Cisco, "nx-os", "N9K-C93180YC", "", Parsed),
        d("unmanaged?", "dc2", Unknown, UV, "", "", "", Inferred),
        d("hq-core-1", "hq", Core, Cisco, "ios-xe", "C9500-48Y4C", "10.20.0.1", Parsed),
        d("hq-core-2", "hq", Core, Cisco, "ios-xe", "C9500-48Y4C", "10.20.0.2", Parsed),
        d("bldg-A access", "hq", Access, Cisco, "ios-xe", "C9300", "", Parsed),
        d("bldg-B access", "hq", Access, Cisco, "ios-xe", "C9300", "", Parsed),
        d("hq-lab-sw", "hq", Switch, Juniper, "junos", "EX4400", "", Parsed),
        d("hq-wlc-1", "hq", WirelessController, Cisco, "ios-xe", "C9800-40", "", Parsed),
        d("br-chi-01-r1", "branches", Router, Cisco, "ios-xe", "ISR4451", "10.64.1.1", Parsed),
        d("br-chi-01-sw", "branches", Access, Cisco, "ios-xe", "C9200L-48P", "", Parsed),
        d("br-den-02-fw", "branches", Firewall, Juniper, "junos", "SRX340", "10.64.2.1", Parsed),
        d("br-den-02-sw", "branches", Access, Juniper, "junos", "EX2300-24P", "", Parsed),
        d("br-sea-04-fw", "branches", Firewall, Fortinet, "fortios", "FG-100F", "10.64.4.1", Parsed),
        d("br-sea-04-sw", "branches", Access, Fortinet, "fortios", "FS-148F", "", Parsed),
        d("+38 branches", "branches", Group, Other, "", "", "", Parsed),
    ];
    let mut devices: Vec<Device> = devs
        .iter()
        .map(|x| {
            let src = if x.origin == Parsed && !x.os.is_empty() { vec![format!("src-{}", x.id)] } else { vec![] };
            Device {
                id: x.id.into(),
                hostname: x.id.into(),
                site: Some(x.site.into()),
                role: x.role,
                vendor: x.vendor,
                os: x.os.into(),
                model: x.model.into(),
                loopbacks: if x.lo.is_empty() { vec![] } else { vec![x.lo.into()] },
                router_id: if x.lo.starts_with("10.255") { Some(x.lo.into()) } else { None },
                asn: match x.origin {
                    Inferred if x.role == ProviderEdge => Some(64510),
                    External if x.id == "isp-a" => Some(64500),
                    External if x.id == "isp-b" => Some(64501),
                    Parsed if !x.os.is_empty() => Some(64496),
                    _ => None,
                },
                origin: x.origin,
                confidence: if x.origin == Inferred { Confidence::Medium } else { Confidence::High },
                sources: src,
                parse: if x.origin == Parsed && !x.os.is_empty() { ParseStats { lines_total: 600, lines_parsed: 596, lines_unrecognized: 4 } } else { ParseStats::default() },
                ..Default::default()
            }
        })
        .collect();
    // richer detail for dc1-wan-r1 (selected in the mockup)
    let src = "src-dc1-wan-r1";
    let t = DC1_WAN_R1;
    {
        let w = devices.iter_mut().find(|x| x.id == "dc1-wan-r1").unwrap();
        w.os_version = "23.4R2-S2.1".into();
        w.mgmt_ip = Some("10.0.1.21/24".into());
        w.vrfs = vec!["CORP".into(), "PCI".into(), "mgmt_junos".into(), "default".into()];
        w.parse = ParseStats { lines_total: t.lines().count() as u32, lines_parsed: t.lines().count() as u32 - 3, lines_unrecognized: 3 };
        w.attributes.insert("Also from".into(), "show lldp neighbors · show arp".into());
        let iface = |name: &str, addr: &str, vrf: Option<&str>, up: bool, desc: &str, kind: InterfaceKind, mtu: Option<u32>| Interface {
            name: name.into(),
            description: desc.into(),
            kind,
            admin_up: up,
            oper_up: Some(up),
            addresses: if addr.is_empty() { vec![] } else { vec![addr.into()] },
            vrf: vrf.map(|s| s.into()),
            mtu,
            speed_mbps: if name.starts_with("xe-") { Some(10_000) } else { None },
            evidence: vec![ev(src, t, &format!("{} {{", name.split('.').next().unwrap()), "junos.interface", "interface")],
            ..Default::default()
        };
        w.interfaces = vec![
            iface("xe-0/1/0", "10.1.0.1/31", None, true, "TO-DC1-SPINE-1 Et49/1", InterfaceKind::Physical, Some(9192)),
            iface("xe-0/1/1", "10.1.0.3/31", None, true, "TO-DC1-SPINE-2 Et49/1", InterfaceKind::Physical, Some(9192)),
            iface("xe-0/1/2.0", "172.31.12.2/30", Some("CORP"), true, "CARRIER-L3VPN CKT 7781-CORP", InterfaceKind::Subinterface, Some(9192)),
            iface("xe-0/1/3.0", "172.31.12.6/30", Some("PCI"), true, "CARRIER-L3VPN CKT 7782-PCI", InterfaceKind::Subinterface, None),
            iface("xe-0/1/4", "10.1.0.9/31", None, true, "TO-DC1-EDGE-R1 xe-0/1/4", InterfaceKind::Physical, None),
            iface("xe-0/1/5.0", "10.1.8.1/30", Some("MGMT-WAN"), true, "", InterfaceKind::Subinterface, None),
            iface("xe-0/1/6", "", None, false, "spare", InterfaceKind::Physical, None),
            iface("lo0.0", "10.255.0.21/32", None, true, "", InterfaceKind::Loopback, None),
            iface("lo0.100", "10.255.100.21/32", Some("CORP"), true, "", InterfaceKind::Loopback, None),
            iface("em0", "10.0.1.21/24", Some("mgmt_junos"), true, "", InterfaceKind::Management, None),
        ];
    }
    // links: (id, a, a_if, b, b_if, layer, speed, members, origin, label)
    #[allow(clippy::type_complexity)]
    let lk: Vec<(&str, &str, &str, &str, &str, Layer, u64, usize, Origin, &str)> = vec![
        ("l-oob-1", "oob-sw-01", "ge-0/0/1", "nms-01", "eth0", Layer::Physical, 1_000, 0, Parsed, ""),
        ("l-oob-2", "oob-sw-01", "ge-0/0/2", "oob-ts-01", "eth0", Layer::Physical, 1_000, 0, Parsed, ""),
        ("l-ispa-inet", "isp-a", "", "inet", "", Layer::Physical, 10_000, 0, External, ""),
        ("l-ispb-inet", "isp-b", "", "inet", "", Layer::Physical, 10_000, 0, External, ""),
        ("l-dc1e1-ispa", "dc1-edge-r1", "xe-0/1/7", "isp-a", "", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc1e2-ispb", "dc1-edge-r2", "xe-0/1/7", "isp-b", "", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc1e1-e2", "dc1-edge-r1", "xe-0/1/5", "dc1-edge-r2", "xe-0/1/5", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc1e1-fwa", "dc1-edge-r1", "xe-0/1/2", "dc1-fw-a", "ethernet1/1", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc1e2-fwb", "dc1-edge-r2", "xe-0/1/2", "dc1-fw-b", "ethernet1/1", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc1fw-ha", "dc1-fw-a", "hsci", "dc1-fw-b", "hsci", Layer::Physical, 1_000, 0, Parsed, "HA1/HA2"),
        ("l-dc1fwa-s1", "dc1-fw-a", "ethernet1/5", "dc1-spine-1", "Et47/1", Layer::Physical, 40_000, 0, Parsed, ""),
        ("l-dc1fwb-s2", "dc1-fw-b", "ethernet1/5", "dc1-spine-2", "Et47/1", Layer::Physical, 40_000, 0, Parsed, ""),
        ("l-dc1w-s1", "dc1-wan-r1", "xe-0/1/0", "dc1-spine-1", "Et49/1", Layer::Physical, 100_000, 0, Parsed, ""),
        ("l-dc1w-s2", "dc1-wan-r1", "xe-0/1/1", "dc1-spine-2", "Et49/1", Layer::Physical, 100_000, 0, Parsed, ""),
        ("l-dc1-peer", "dc1-spine-1", "Po1", "dc1-spine-2", "Po1", Layer::Lag, 100_000, 2, Parsed, "2×100G"),
        ("l-dc1w-pea", "dc1-wan-r1", "xe-0/1/2.0", "PE-A", "", Layer::Physical, 10_000, 0, Inferred, ""),
        ("l-pea-mpls", "PE-A", "", "mpls", "", Layer::Physical, 0, 0, Inferred, ""),
        ("l-peb-mpls", "PE-B", "", "mpls", "", Layer::Physical, 0, 0, Inferred, ""),
        ("l-pec-mpls", "PE-C", "", "mpls", "", Layer::Physical, 0, 0, Inferred, ""),
        ("l-dc2w-peb", "dc2-wan-r1", "Te0/1/0.100", "PE-B", "", Layer::Physical, 10_000, 0, Inferred, ""),
        ("l-dc2i-ispb", "dc2-inet-r1", "Te0/0/0", "isp-b", "", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc2w-s1", "dc2-wan-r1", "Te0/1/2", "dc2-spine-1", "Eth1/51", Layer::Physical, 40_000, 0, Parsed, ""),
        ("l-dc2w-s2", "dc2-wan-r1", "Te0/1/3", "dc2-spine-2", "Eth1/51", Layer::Physical, 40_000, 0, Parsed, ""),
        ("l-dc2i-fwa", "dc2-inet-r1", "Te0/0/1", "dc2-fw-a", "port1", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc2i-fwb", "dc2-inet-r1", "Te0/0/2", "dc2-fw-b", "port1", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-dc2fw-ha", "dc2-fw-a", "ha1", "dc2-fw-b", "ha1", Layer::Physical, 1_000, 0, Parsed, "HA"),
        ("l-dc2fwa-s1", "dc2-fw-a", "port25", "dc2-spine-1", "Eth1/47", Layer::Physical, 40_000, 0, Parsed, ""),
        ("l-dc2fwb-s2", "dc2-fw-b", "port25", "dc2-spine-2", "Eth1/47", Layer::Physical, 40_000, 0, Parsed, ""),
        ("l-dc2-peer", "dc2-spine-1", "Po1", "dc2-spine-2", "Po1", Layer::Lag, 100_000, 2, Parsed, "vPC peer 2×100G"),
        ("l-dc2l4-unk", "dc2-leaf-04", "Eth1/48", "unmanaged?", "", Layer::Physical, 1_000, 0, Inferred, ""),
        ("l-hq1-s1", "hq-core-1", "Hu1/0/49", "dc1-spine-1", "Et51/1", Layer::Physical, 100_000, 0, Parsed, ""),
        ("l-hq2-s2", "hq-core-2", "Hu1/0/49", "dc1-spine-2", "Et50/1", Layer::Physical, 100_000, 0, Parsed, ""),
        ("l-hq-svl", "hq-core-1", "SVL", "hq-core-2", "SVL", Layer::Lag, 100_000, 2, Parsed, "SVL 2×100G"),
        ("l-hq1-a", "hq-core-1", "Po11", "bldg-A access", "Po1", Layer::Lag, 10_000, 2, Parsed, ""),
        ("l-hq2-a", "hq-core-2", "Po11", "bldg-A access", "Po1", Layer::Lag, 10_000, 2, Parsed, ""),
        ("l-hq1-b", "hq-core-1", "Po12", "bldg-B access", "Po1", Layer::Lag, 10_000, 2, Parsed, ""),
        ("l-hq2-b", "hq-core-2", "Po12", "bldg-B access", "Po1", Layer::Lag, 10_000, 2, Parsed, ""),
        ("l-hq2-lab", "hq-core-2", "Te1/0/40", "hq-lab-sw", "xe-0/2/0", Layer::Physical, 10_000, 0, Parsed, ""),
        ("l-hq2-wlc", "hq-core-2", "Po20", "hq-wlc-1", "Po1", Layer::Lag, 10_000, 2, Parsed, ""),
        ("l-chi-pec", "br-chi-01-r1", "Gi0/0/0.200", "PE-C", "", Layer::Physical, 1_000, 0, Inferred, ""),
        ("l-den-pec", "br-den-02-fw", "ge-0/0/0.0", "PE-C", "", Layer::Physical, 1_000, 0, Inferred, ""),
        ("l-38-pec", "+38 branches", "", "PE-C", "", Layer::Physical, 1_000, 0, Inferred, "×31"),
        ("l-chi-sw", "br-chi-01-r1", "Gi0/0/1", "br-chi-01-sw", "Gi1/0/48", Layer::Physical, 1_000, 0, Parsed, ""),
        ("l-den-sw", "br-den-02-fw", "ge-0/0/1", "br-den-02-sw", "ge-0/0/23", Layer::Physical, 1_000, 0, Parsed, ""),
        ("l-sea-sw", "br-sea-04-fw", "port1", "br-sea-04-sw", "port48", Layer::Physical, 1_000, 0, Parsed, ""),
    ];
    let mut links: Vec<Link> = lk
        .iter()
        .map(|&(id, a, ai, b, bi, layer, spd, mem, origin, label)| Link {
            id: id.into(),
            a: InterfaceRef { device: a.into(), interface: ai.into() },
            b: InterfaceRef { device: b.into(), interface: bi.into() },
            layer,
            speed_mbps: if spd > 0 { Some(spd) } else { None },
            members: (0..mem).map(|i| (format!("member{}", i + 1), format!("member{}", i + 1))).collect(),
            origin,
            confidence: match origin {
                Inferred => Confidence::Medium,
                _ => Confidence::High,
            },
            discovered_by: match origin {
                Inferred => vec![Discovery::RoutingAdjacency],
                External => vec![Discovery::RoutingAdjacency],
                _ => vec![Discovery::Lldp, Discovery::P2pSubnet],
            },
            label: if label.is_empty() { None } else { Some(label.into()) },
            ..Default::default()
        })
        .collect();
    // spine-leaf fabrics
    for (dc, spines, leaves, sp_if) in [
        ("dc1", ["dc1-spine-1", "dc1-spine-2"], ["dc1-leaf-01", "dc1-leaf-02", "dc1-leaf-03", "dc1-leaf-04"], "Et"),
        ("dc2", ["dc2-spine-1", "dc2-spine-2"], ["dc2-leaf-01", "dc2-leaf-02", "dc2-leaf-03", "dc2-leaf-04"], "Eth1/"),
    ] {
        for (si, s) in spines.iter().enumerate() {
            for (li, l) in leaves.iter().enumerate() {
                links.push(Link {
                    id: format!("l-{dc}-s{}-l{}", si + 1, li + 1),
                    a: InterfaceRef { device: (*s).into(), interface: format!("{sp_if}{}", li + 1) },
                    b: InterfaceRef { device: (*l).into(), interface: format!("{sp_if}{}", 49 + si) },
                    layer: Layer::Physical,
                    speed_mbps: Some(100_000),
                    discovered_by: vec![Discovery::Lldp, Discovery::P2pSubnet],
                    ..Default::default()
                });
            }
        }
    }
    // evidence on the inferred PE-A link
    if let Some(l) = links.iter_mut().find(|l| l.id == "l-dc1w-pea") {
        l.a_address = Some("172.31.12.2/30".into());
        l.b_address = Some("172.31.12.1/30".into());
        l.vrf = Some("CORP".into());
        l.mtu = (Some(9192), None);
        l.evidence = vec![
            ev(src, t, "interface xe-0/1/2.0;", "junos.vrf.interface", "vrf member"),
            ev(src, t, "peer-as 64510;", "junos.bgp.peer_as", "peer AS"),
            ev(src, t, "neighbor 172.31.12.1;", "junos.bgp.neighbor", "→ PE-A ?"),
        ];
    }
    if let Some(l) = links.iter_mut().find(|l| l.id == "l-chi-pec") {
        let s = "src-br-chi-01-r1";
        l.a_address = Some("172.31.40.2/30".into());
        l.b_address = Some("172.31.40.1/30".into());
        l.vrf = Some("CORP".into());
        l.evidence = vec![
            ev(s, BR_CHI_01_R1, "neighbor 172.31.40.1 remote-as 64510", "iosxe.bgp.neighbor", "neighbor 172.31.40.1 remote-as 64510"),
            ev(s, BR_CHI_01_R1, " vrf forwarding CORP\n", "iosxe.vrf.forwarding", "ip vrf fwd"),
        ];
        l.evidence[1].line_start = line_of(BR_CHI_01_R1, "ip address 172.31.40.2") - 1;
        l.evidence[1].line_end = l.evidence[1].line_start;
    }
    // interfaces for every device from links (except dc1-wan-r1, already detailed)
    let mut ifmap: HashMap<String, Vec<Interface>> = HashMap::new();
    for l in &links {
        for (me, peer) in [(&l.a, &l.b), (&l.b, &l.a)] {
            if me.interface.is_empty() {
                continue;
            }
            ifmap.entry(me.device.clone()).or_default().push(Interface {
                name: me.interface.clone(),
                kind: if l.layer == Layer::Lag { InterfaceKind::Lag } else { InterfaceKind::Physical },
                admin_up: true,
                oper_up: Some(true),
                speed_mbps: l.speed_mbps,
                peer: Some(peer.clone()),
                peer_via: l.discovered_by.clone(),
                ..Default::default()
            });
        }
    }
    for dv in &mut devices {
        if dv.interfaces.is_empty() {
            if let Some(mut v) = ifmap.remove(&dv.id) {
                v.sort_by(|a, b| a.name.cmp(&b.name));
                v.dedup_by(|a, b| a.name == b.name);
                dv.interfaces = v;
            }
        } else {
            for i in &mut dv.interfaces {
                if let Some(l) = links.iter().find(|l| (l.a.device == dv.id && l.a.interface == i.name) || (l.b.device == dv.id && l.b.interface == i.name)) {
                    let peer = if l.a.device == dv.id { &l.b } else { &l.a };
                    i.peer = Some(peer.clone());
                    i.peer_via = l.discovered_by.clone();
                }
            }
            if let Some(i) = dv.interfaces.iter_mut().find(|i| i.name == "em0") {
                i.peer = Some(InterfaceRef { device: "oob-sw-01".into(), interface: "ge-0/0/17".into() });
                i.peer_via = vec![Discovery::LldpOneSided];
            }
        }
    }
    // sessions
    let sess = |id: &str, a: &str, aa: Option<&str>, b: &str, ba: Option<&str>, kind: &str, vrf: Option<&str>, asn_b: Option<u32>| RoutingSession {
        id: id.into(),
        protocol: Protocol::Bgp,
        a: SessionEnd { device: a.into(), address: aa.map(Into::into), asn: Some(64496), vrf: vrf.map(Into::into), ..Default::default() },
        b: SessionEnd { device: b.into(), address: ba.map(Into::into), asn: asn_b, vrf: vrf.map(Into::into), ..Default::default() },
        kind: kind.into(),
        confidence: Confidence::High,
        ..Default::default()
    };
    let mut sessions = vec![
        sess("bgp-dc1e1-ispa", "dc1-edge-r1", None, "isp-a", Some("198.51.100.1"), "eBGP", None, Some(64500)),
        sess("bgp-dc2i-ispb", "dc2-inet-r1", None, "isp-b", Some("203.0.113.9"), "eBGP", None, Some(64501)),
        sess("bgp-dc1w-pea", "dc1-wan-r1", Some("172.31.12.2"), "PE-A", Some("172.31.12.1"), "eBGP ×2 · CORP PCI", Some("CORP"), Some(64510)),
        sess("bgp-dc2w-peb", "dc2-wan-r1", Some("172.31.22.2"), "PE-B", Some("172.31.22.1"), "eBGP", Some("CORP"), Some(64510)),
        sess("bgp-dc1e1-w", "dc1-edge-r1", Some("10.255.0.11"), "dc1-wan-r1", Some("10.255.0.21"), "iBGP", None, Some(64496)),
    ];
    sessions[2].a.policies = vec!["CORP-OUT".into(), "CORP-IN".into()];
    sessions[2].evidence = links.iter().find(|l| l.id == "l-dc1w-pea").unwrap().evidence.clone();
    // tunnels
    let tun = |id: &str, a: &str, b: &str, count: u32| Tunnel {
        id: id.into(),
        kind: TunnelKind::Ipsec,
        a: InterfaceRef { device: a.into(), interface: String::new() },
        b: InterfaceRef { device: b.into(), interface: String::new() },
        count,
        confidence: Confidence::High,
        ..Default::default()
    };
    let tunnels = vec![
        tun("ipsec-vgw-dc2", "vgw-prod-east", "dc2-fw-a", 1),
        tun("ipsec-vgw-dc1", "vgw-prod-east", "dc1-fw-a", 1),
        tun("ipsec-sea-dc2", "br-sea-04-fw", "dc2-fw-a", 1),
        tun("ipsec-den-dc2", "br-den-02-fw", "dc2-fw-b", 1),
        tun("ipsec-38-dc2", "+38 branches", "dc2-fw-a", 74),
    ];
    let f = |id: &str, sev: Severity, cat: &str, obj: &str, objs: Vec<ObjectRef>, msg: &str, evl: &str, st: FindingState| Finding {
        id: id.into(),
        severity: sev,
        category: cat.into(),
        object_label: obj.into(),
        objects: objs,
        message: msg.into(),
        evidence_label: evl.into(),
        state: st,
        check: format!("fixture.{cat}"),
        ..Default::default()
    };
    use ObjectRef::Device as Dv;
    let mut findings = vec![
        f("F-001", Severity::Error, "Addressing", "dc2-spine-1/-2 Vlan408", vec![Dv("dc2-spine-1".into()), Dv("dc2-spine-2".into())], "Duplicate IP 10.40.8.1/24 on both spines; no HSRP/VRRP/anycast-gw configured", "nxos L412 · L398", FindingState::Open),
        f("F-002", Severity::Error, "Topology", "dc2-leaf-04 Eth1/48", vec![Dv("dc2-leaf-04".into()), Dv("unmanaged?".into())], "Unmanaged L2 segment inferred: 4 MACs and 2 LLDP neighbors learned on one port", "mac table · lldp", FindingState::Open),
        f("F-003", Severity::Warn, "Overlap", "192.168.10.0/24", vec![Dv("br-den-02-fw".into()), Dv("br-sea-04-fw".into())], "Present at br-den-02 and br-sea-04 in vrf GUEST; RT 64496:300 imported at dc2-fw-a → leak", "2 cfgs · 3 lines", FindingState::Open),
        f("F-004", Severity::Warn, "Consistency", "dc1-spine-2 Et50/1", vec![Dv("dc1-spine-2".into()), ObjectRef::Link("l-hq2-s2".into())], "Description \"TO-DC2-CORE-1\" contradicts LLDP neighbor hq-core-2 Hu1/0/49", "desc vs lldp", FindingState::Snoozed),
        f("F-005", Severity::Warn, "MTU", "dc1-wan-r1 xe-0/1/2.0", vec![Dv("dc1-wan-r1".into()), ObjectRef::Link("l-dc1w-pea".into())], "Interface MTU 9192 vs PE-facing /30 expected 1500 (carrier default); fragmentation risk", "junos L33", FindingState::Open),
        f("F-006", Severity::Warn, "Redundancy", "dc2-inet-r1", vec![Dv("dc2-inet-r1".into())], "Single Internet edge and single eBGP session at DC2 — SPOF for vpc + 38 branch tunnels", "what-if", FindingState::Open),
        f("F-007", Severity::Warn, "Routing", "br-sea-04-fw", vec![Dv("br-sea-04-fw".into())], "Default route via SD-WAN zone has no health-check bound (config system sdwan)", "fortios L611", FindingState::Open),
        f("F-008", Severity::Info, "Inference", "PE-A, PE-B, PE-C", vec![Dv("PE-A".into()), Dv("PE-B".into()), Dv("PE-C".into())], "3 provider PEs synthesized from eBGP neighbors in AS64510 across 41 CE configs", "bgp neighbors", FindingState::Accepted),
        f("F-009", Severity::Info, "Parse", "br-sea-04-fw", vec![Dv("br-sea-04-fw".into())], "14 FortiOS lines unrecognized (system sdwan › health-check); kept as raw evidence", "import log", FindingState::Open),
    ];
    findings[0].evidence = vec![ev("src-dc2-spine-2", DC2_SPINE_2, "ip address 10.40.8.1/24", "nxos.svi.address", "duplicate address")];
    findings[4].evidence = vec![ev(src, t, "CARRIER-L3VPN CKT 7781-CORP", "junos.interface.mtu", "mtu 9192")];
    findings[4].evidence[0].line_start += 1;
    findings[4].evidence[0].line_end = findings[4].evidence[0].line_start;
    let unresolved = vec![
        Unresolved {
            id: "U-001".into(),
            device: Some("dc1-wan-r1".into()),
            object: Some(ObjectRef::Device("PE-A".into())),
            message: "172.31.12.1 peer AS64510 has no config in snapshot → modeled as PE-A (inferred).".into(),
            actions: vec!["Attach config…".into()],
            evidence: vec![ev(src, t, "neighbor 172.31.12.1;", "junos.bgp.neighbor", "neighbor")],
        },
        Unresolved {
            id: "U-002".into(),
            device: Some("dc1-wan-r1".into()),
            object: Some(ObjectRef::Interface(InterfaceRef { device: "dc1-wan-r1".into(), interface: "em0".into() })),
            message: "em0 LLDP neighbor oob-sw-01 ge-0/0/17 but oob-sw-01 reports port ge-0/0/19.".into(),
            actions: vec!["Resolve…".into()],
            evidence: vec![],
        },
        Unresolved {
            id: "U-003".into(),
            device: Some("br-chi-01-r1".into()),
            object: Some(ObjectRef::Device("PE-C".into())),
            message: "172.31.40.1 peer AS64510 has no config in snapshot → modeled as PE-C (inferred).".into(),
            actions: vec!["Attach config…".into()],
            evidence: vec![],
        },
    ];
    let mut sources: Vec<SourceFile> = devices
        .iter()
        .filter(|d| !d.sources.is_empty())
        .map(|d| SourceFile {
            id: format!("src-{}", d.id),
            path: format!("{}/{}.{}", d.site.clone().unwrap_or_default(), d.id, if d.os == "junos" { "conf" } else { "cfg" }),
            sha256: format!("{:016x}", fxhash(&d.id)),
            vendor: d.vendor,
            kind: SourceKind::RunningConfig,
            text: None,
            redacted_lines: vec![],
        })
        .collect();
    for (id, txt) in [("src-dc1-wan-r1", DC1_WAN_R1), ("src-br-chi-01-r1", BR_CHI_01_R1), ("src-dc2-spine-2", DC2_SPINE_2)] {
        if let Some(s) = sources.iter_mut().find(|s| s.id == id) {
            s.text = Some(txt.to_string());
            s.redacted_lines = txt.lines().enumerate().filter(|(_, l)| l.contains("<redacted>")).map(|(i, _)| i as u32 + 1).collect();
        }
    }
    let subnets = vec![
        Subnet { id: "sn-1".into(), prefix: "10.20.4.0/22".into(), vrf: Some("CORP".into()), gateway: Some("10.20.4.1".into()), vlan: Some(110), description: "HQ users".into(), ..Default::default() },
        Subnet { id: "sn-2".into(), prefix: "10.40.8.0/24".into(), vrf: Some("CORP".into()), gateway: Some("10.40.8.1".into()), vlan: Some(408), description: "DC2 app (duplicate gw!)".into(), ..Default::default() },
        Subnet { id: "sn-3".into(), prefix: "10.40.12.0/22".into(), vrf: Some("CORP".into()), gateway: Some("anycast".into()), vlan: Some(412), description: "DC2 app tier".into(), ..Default::default() },
        Subnet { id: "sn-4".into(), prefix: "192.168.10.0/24".into(), vrf: Some("GUEST".into()), description: "br-den-02 guest".into(), overlaps: vec!["sn-5".into()], ..Default::default() },
        Subnet { id: "sn-5".into(), prefix: "192.168.10.0/24".into(), vrf: Some("GUEST".into()), description: "br-sea-04 guest".into(), overlaps: vec!["sn-4".into()], ..Default::default() },
        Subnet { id: "sn-6".into(), prefix: "172.31.12.0/30".into(), vrf: Some("CORP".into()), description: "dc1-wan-r1 ↔ PE-A".into(), ..Default::default() },
        Subnet { id: "sn-7".into(), prefix: "10.80.0.0/16".into(), vrf: Some("CORP".into()), description: "vpc-prod-east".into(), ..Default::default() },
        Subnet { id: "sn-8".into(), prefix: "10.64.10.0/24".into(), vrf: Some("CORP".into()), gateway: Some("10.64.10.1".into()), vlan: Some(110), description: "br-chi-01 users".into(), ..Default::default() },
    ];
    let vrfs = vec![
        Vrf { name: "CORP".into(), route_distinguishers: vec!["64496:100".into()], import_targets: vec!["64496:100".into()], export_targets: vec!["64496:100".into()], devices: vec![] },
        Vrf { name: "PCI".into(), route_distinguishers: vec!["64496:200".into()], ..Default::default() },
        Vrf { name: "GUEST".into(), route_distinguishers: vec!["64496:300".into()], ..Default::default() },
        Vrf { name: "mgmt".into(), ..Default::default() },
        Vrf { name: "global".into(), ..Default::default() },
    ];
    NetworkModel {
        schema_version: SCHEMA_VERSION.into(),
        snapshot: SnapshotMeta {
            network_name: "kestrel-global-wan".into(),
            label: "2026-12-09 14:20".into(),
            producer: "fixture".into(),
            is_fixture: true,
            parse_coverage: 0.987,
        },
        sites,
        devices,
        links,
        subnets,
        vrfs,
        sessions,
        tunnels,
        findings,
        unresolved,
        sources,
    }
}

fn fxhash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

// ------------------------------------------------------------ document

/// Hand-tuned positions (the mockup layout).
const POS: &[(&str, f32, f32)] = &[
    ("oob-sw-01", 120., 62.), ("nms-01", 255., 62.), ("oob-ts-01", 390., 62.),
    ("inet", 660., 58.), ("isp-a", 548., 86.), ("isp-b", 772., 86.),
    ("vgw-prod-east", 1120., 62.), ("app-subnets", 1240., 62.),
    ("dc1-edge-r1", 110., 206.), ("dc1-edge-r2", 255., 206.), ("dc1-wan-r1", 400., 206.),
    ("dc1-fw-a", 110., 300.), ("dc1-fw-b", 255., 300.), ("dc1-spine-1", 150., 396.), ("dc1-spine-2", 330., 396.),
    ("dc1-leaf-01", 62., 492.), ("dc1-leaf-02", 160., 492.), ("dc1-leaf-03", 282., 492.), ("dc1-leaf-04", 395., 492.),
    ("mpls", 660., 350.), ("PE-A", 556., 222.), ("PE-B", 768., 222.), ("PE-C", 660., 486.),
    ("dc2-wan-r1", 900., 206.), ("dc2-inet-r1", 1060., 206.), ("dc2-fw-a", 1060., 300.), ("dc2-fw-b", 1210., 300.),
    ("dc2-spine-1", 980., 396.), ("dc2-spine-2", 1150., 396.),
    ("dc2-leaf-01", 892., 492.), ("dc2-leaf-02", 982., 492.), ("dc2-leaf-03", 1072., 492.), ("dc2-leaf-04", 1162., 492.),
    ("unmanaged?", 1255., 492.),
    ("hq-core-1", 140., 626.), ("hq-core-2", 320., 626.), ("bldg-A access", 80., 770.), ("bldg-B access", 220., 770.),
    ("hq-lab-sw", 350., 770.), ("hq-wlc-1", 420., 700.),
    ("br-chi-01-r1", 917., 660.), ("br-chi-01-sw", 917., 770.), ("br-den-02-fw", 1037., 660.), ("br-den-02-sw", 1037., 770.),
    ("br-sea-04-fw", 1157., 660.), ("br-sea-04-sw", 1157., 770.), ("+38 branches", 1258., 700.),
];

const SUBLABELS: &[(&str, &str)] = &[
    ("oob-sw-01", "EX3400 · 10.0.1.2"), ("nms-01", "10.0.1.50 · syslog/snmp"), ("oob-ts-01", "OpenGear · 10.0.1.5"),
    ("isp-a", "AS64500 · 198.51.100.1"), ("isp-b", "AS64501 · 203.0.113.9"), ("vgw-prod-east", "10.80.0.0/16 · IPsec ×2"),
    ("app-subnets", "6 subnets"), ("dc1-fw-a", "PA-5450 · active"), ("dc1-fw-b", "PA-5450 · passive"),
    ("dc1-leaf-01", "48 hosts"), ("dc1-leaf-02", "48 hosts"), ("dc1-leaf-03", "36 hosts"), ("dc1-leaf-04", "border · 12"),
    ("mpls", "L3VPN · AS64510"), ("PE-A", "172.31.12.1"), ("PE-B", "172.31.22.1"), ("PE-C", "172.31.40.0/22"),
    ("dc2-fw-a", "FG-1800F · primary"), ("dc2-fw-b", "FG-1800F · secondary"), ("dc2-spine-1", "N9K-C9364C · .2.1"), ("dc2-spine-2", "N9K-C9364C · .2.2"),
    ("dc2-leaf-01", "40 hosts"), ("dc2-leaf-02", "40 hosts"), ("dc2-leaf-03", "24 hosts"), ("dc2-leaf-04", "storage"),
    ("unmanaged?", "4 MACs on Eth1/48"), ("hq-core-1", "C9500-48Y4C · SVL"), ("hq-core-2", "C9500-48Y4C · SVL"),
    ("bldg-A access", "12 stacks · C9300"), ("bldg-B access", "9 stacks · C9300"), ("hq-lab-sw", "EX4400 · lab"), ("hq-wlc-1", "C9800-40 · 312 APs"),
    ("br-chi-01-r1", "ISR4451 · 10.64.1.1"), ("br-chi-01-sw", "C9200L-48P"), ("br-den-02-fw", "SRX340 · 10.64.2.1"), ("br-den-02-sw", "EX2300-24P"),
    ("br-sea-04-fw", "FG-100F · SD-WAN"), ("br-sea-04-sw", "FS-148F"), ("+38 branches", "collapsed group"),
];

const LABELS: &[(&str, &str)] = &[("inet", "Internet"), ("isp-a", "ISP-A edge"), ("isp-b", "ISP-B edge"), ("mpls", "Carrier MPLS"), ("PE-A", "PE-A ?"), ("PE-B", "PE-B ?"), ("PE-C", "PE-C ?")];

/// The full demo project: model + mockup layout + extra auto-laid-out views.
pub fn kestrel_document() -> Document {
    let model = kestrel_model();
    let mut doc = tm_diagram::build::from_model(model, None);
    doc.meta.title = "kestrel-global-wan".into();
    doc.meta.notes = "FIXTURE demo project. Generated by tm-fixtures; not a real network.".into();
    for (id, s) in SUBLABELS {
        if let Some(n) = doc.node_mut(id) {
            n.sublabel = Some((*s).into());
        }
    }
    for (id, s) in LABELS {
        if let Some(n) = doc.node_mut(id) {
            n.label = (*s).into();
        }
    }
    for (id, c) in [("bldg-A access", 12), ("bldg-B access", 9), ("+38 branches", 38), ("app-subnets", 6)] {
        if let Some(n) = doc.node_mut(id) {
            n.count = Some(c);
            n.icon = IconRef::Glyph(Role::Group);
        }
    }
    for e in &mut doc.edges {
        if e.id == "l-hq2-s2" {
            e.warn = true;
        }
    }
    // main view = mockup
    let mut v = View::new("v-physical", "Global WAN · physical");
    for l in [Layer::L2, Layer::L3, Layer::Igp, Layer::OverlayVxlan, Layer::Management] {
        v.layers.insert(l, LayerState { visible: false, locked: false });
    }
    v.layout_hint = "auto-layout off".into();
    v.overlays.insert(Overlay::PortLabels, false);
    for (id, x, y) in POS {
        v.nodes.insert((*id).into(), NodeView { pos: Pos::new(*x, *y), locked: false, pinned: false });
    }
    if let Some(n) = v.nodes.get_mut("dc1-wan-r1") {
        n.locked = true;
        n.pinned = true;
    }
    let ortho = |ym: f32| EdgeView { routing: Some(Routing::Orthogonal), waypoints: vec![Pos::new(0.0, ym)], vertical_first: Some(true) };
    let curve = |a: (f32, f32), b: (f32, f32)| EdgeView { routing: Some(Routing::Curve), waypoints: vec![Pos::new(a.0, a.1), Pos::new(b.0, b.1)], vertical_first: None };
    let ev_list: Vec<(&str, EdgeView)> = vec![
        ("l-oob-2", EdgeView { routing: Some(Routing::Manual), waypoints: vec![Pos::new(255.0, 40.0)], vertical_first: None }),
        ("l-dc1e1-ispa", ortho(146.0)),
        ("l-dc1fwa-s1", ortho(348.0)),
        ("l-dc1fwb-s2", ortho(348.0)),
        ("l-dc1w-s1", ortho(350.0)),
        ("l-dc1w-s2", ortho(340.0)),
        ("l-dc2i-ispb", ortho(146.0)),
        ("l-dc2w-s1", ortho(340.0)),
        ("l-dc2w-s2", ortho(330.0)),
        ("l-dc2i-fwb", ortho(253.0)),
        ("l-dc2fwa-s1", ortho(348.0)),
        ("l-dc2fwb-s2", ortho(348.0)),
        ("l-hq2-wlc", ortho(663.0)),
        ("l-38-pec", curve((1240.0, 560.0), (800.0, 540.0))),
        ("t:ipsec-vgw-dc2", curve((1120.0, 170.0), (1080.0, 230.0))),
        ("t:ipsec-vgw-dc1", curve((900.0, 138.0), (300.0, 118.0))),
        ("t:ipsec-sea-dc2", curve((1290.0, 580.0), (1290.0, 330.0))),
        ("t:ipsec-den-dc2", curve((1100.0, 600.0), (1250.0, 420.0))),
        ("t:ipsec-38-dc2", curve((1300.0, 640.0), (1310.0, 280.0))),
        ("s:bgp-dc1e1-ispa", curve((110.0, 140.0), (470.0, 110.0))),
        ("s:bgp-dc2i-ispb", curve((1000.0, 120.0), (840.0, 70.0))),
        ("s:bgp-dc1w-pea", curve((450.0, 170.0), (520.0, 170.0))),
        ("s:bgp-dc2w-peb", curve((860.0, 170.0), (800.0, 170.0))),
        ("s:bgp-dc1e1-w", curve((180.0, 165.0), (330.0, 165.0))),
    ];
    for (id, e) in ev_list {
        v.edges.insert(id.into(), e);
    }
    let bnd = |id: &str, x: f32, y: f32, w: f32, h: f32, t: &str, sub: &str, c: u32, dashed: bool, nested: bool| Boundary {
        id: id.into(),
        title: t.into(),
        subtitle: sub.into(),
        rect: Rect::new(x, y, w, h),
        color: Color::hex(c),
        dashed,
        locked: false,
        nested,
    };
    v.boundaries = vec![
        bnd("b-oob", 20., 14., 446., 116., "OOB / MGMT", "3 devices · vrf mgmt", 0x6fc7b9, false, false),
        bnd("b-internet", 480., 14., 362., 116., "EXTERNAL · INTERNET", "not in snapshot", 0x9aa5b4, true, false),
        bnd("b-cloud", 1056., 14., 246., 116., "CLOUD · vpc-prod-east", "aws-like VGW", 0xc9b458, false, false),
        bnd("b-dc1", 20., 150., 446., 400., "DC1 · RESTON", "AS64496 · 13 devices · EVPN fabric", 0x5d9cff, false, false),
        bnd("b-carrier", 480., 150., 362., 400., "CARRIER L3VPN · AS64510", "opaque · 3 PEs inferred", 0xd98b3a, true, false),
        bnd("b-dc2", 856., 150., 446., 400., "DC2 · PHOENIX", "AS64496 · 12 devices · VXLAN flood-learn", 0x5d9cff, false, false),
        bnd("b-hq", 20., 572., 446., 300., "HQ CAMPUS · RESTON", "27 devices · 2 collapsed", 0x7c8cff, false, false),
        bnd("b-branches", 856., 572., 446., 300., "BRANCHES", "41 sites · 3 expanded", 0x4fbf7a, false, false),
        bnd("b-chi", 866., 604., 104., 212., "BR-CHI-01", "", 0x4fbf7a, false, true),
        bnd("b-den", 986., 604., 104., 212., "BR-DEN-02", "", 0x4fbf7a, false, true),
        bnd("b-sea", 1106., 604., 104., 212., "BR-SEA-04", "", 0x4fbf7a, false, true),
    ];
    v.texts = vec![TextBox {
        id: "t-chg4471".into(),
        pos: Pos::new(500.0, 770.0),
        width: 322.0,
        text: "CHG-4471 · HQ core migration\nC9500 SVL pair replaces legacy 6807-VSS. Cut-over\nwindow 2027-01-16 02:00–06:00 ET. Move Hu1/0/49\nuplinks first; validate EVPN Type-5 to DC2 after.".into(),
        font_family: None,
        font_size: 10.5,
        color: Color::hex(0xd8cfa8),
        style: TextStyle::Sticky,
        locked: false,
    }];
    v.camera = Camera { center: Pos::new(660.0, 440.0), zoom: 0.97 };
    doc.next_id = 100;
    // secondary views, auto laid out
    let l3 = auto_view(&doc, "v-l3", "L3 · VRF CORP", tm_diagram::layout::Algorithm::Hierarchical, &[Layer::Physical, Layer::Lag, Layer::L3], |n| n.origin != Origin::External);
    let bgp = auto_view(&doc, "v-bgp", "BGP sessions", tm_diagram::layout::Algorithm::Radial, &[Layer::Bgp], |n| {
        doc.model.sessions.iter().any(|s| s.a.device == n.id || s.b.device == n.id)
    });
    let ovl = auto_view(&doc, "v-overlay", "Overlay tunnels", tm_diagram::layout::Algorithm::ForceDirected, &[Layer::OverlayIpsec], |n| {
        doc.model.tunnels.iter().any(|s| s.a.device == n.id || s.b.device == n.id)
    });
    let mut l3 = l3;
    l3.vrf_filter = vec!["CORP".into()];
    doc.views = vec![v, l3, bgp, ovl];
    doc.active_view = 0;
    doc
}

fn auto_view(doc: &Document, id: &str, name: &str, alg: tm_diagram::layout::Algorithm, layers: &[Layer], keep: impl Fn(&NodeDef) -> bool) -> View {
    use tm_diagram::layout::*;
    let mut v = View::new(id, name);
    for l in Layer::ALL {
        v.layers.insert(l, LayerState { visible: layers.contains(&l), locked: false });
    }
    v.layout_hint = alg.label().to_lowercase();
    let nodes: Vec<&NodeDef> = doc.nodes.iter().filter(|n| keep(n)).collect();
    let idx: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let edges: Vec<(usize, usize)> = doc
        .edges
        .iter()
        .filter(|e| layers.contains(&e.layer))
        .filter_map(|e| Some((*idx.get(e.a.as_str())?, *idx.get(e.b.as_str())?)))
        .collect();
    let inp = LayoutInput {
        nodes: nodes.iter().map(|n| LNode { id: n.id.clone(), pos: Pos::default(), tier: n.role.tier(), fixed: false, key: n.label.clone() }).collect(),
        edges,
        origin: Pos::new(0.0, 0.0),
        spacing: (104.0, 100.0),
        root: None,
    };
    for (id, p) in run(alg, &inp) {
        v.nodes.insert(id, NodeView { pos: p, ..Default::default() });
    }
    v.overlay_routing = Routing::Curve;
    v.link_routing = Routing::Straight;
    v
}

// ------------------------------------------------------------- backend

/// TEMPORARY backend that returns fixture data. See crate docs.
#[derive(Default)]
pub struct FixtureBackend;

impl Backend for FixtureBackend {
    fn info(&self) -> BackendInfo {
        BackendInfo {
            name: "fixture".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            is_fixture: true,
            capabilities: Capabilities { import: true, path_trace: true, what_if: true, diff: true, analyze: true },
            supported_os: vec![],
        }
    }

    /// FIXTURE: ignores file contents and returns the Kestrel model.
    fn import(&mut self, req: &ImportRequest, progress: &dyn Progress) -> BackendResult<ImportResult> {
        let mut log = vec![];
        for (i, f) in req.files.iter().enumerate() {
            if progress.cancelled() {
                return Err(BackendError::Cancelled);
            }
            progress.report(i as f32 / req.files.len().max(1) as f32, &format!("fixture: skipping {}", f.relative_path));
            log.push(api::LogEntry { level: Severity::Warn, source: None, line: None, message: format!("FIXTURE backend: {} was not parsed", f.relative_path) });
        }
        log.push(api::LogEntry { level: Severity::Info, source: None, line: None, message: "FIXTURE backend: returned the built-in Kestrel demo model".into() });
        let mut model = kestrel_model();
        if !req.options.network_name.is_empty() {
            model.snapshot.network_name = req.options.network_name.clone();
        }
        progress.report(1.0, "fixture import done");
        Ok(ImportResult { model, log })
    }

    fn analyze(&mut self, model: &NetworkModel, _p: &dyn Progress) -> BackendResult<Vec<Finding>> {
        Ok(model.findings.clone())
    }

    /// FIXTURE: shortest path by hop count over physical links. Not a
    /// forwarding simulation.
    fn path_trace(&mut self, model: &NetworkModel, req: &PathTraceRequest) -> BackendResult<PathTraceResult> {
        let locate = |ip: &str| -> Option<String> {
            let known = [("10.20.4.", "bldg-A access"), ("10.40.12.", "dc2-leaf-02"), ("10.40.8.", "dc2-leaf-01"), ("10.64.10.", "br-chi-01-sw"), ("10.80.", "vgw-prod-east")];
            if let Some((_, d)) = known.iter().find(|(p, _)| ip.starts_with(p)) {
                return Some((*d).into());
            }
            model.devices.iter().find(|d| d.interfaces.iter().any(|i| i.addresses.iter().any(|a| a.split('/').next() == Some(ip))) || d.loopbacks.iter().any(|l| l.split('/').next() == Some(ip))).map(|d| d.id.clone())
        };
        let src = req.ingress_device.clone().or_else(|| locate(&req.src_ip)).ok_or_else(|| BackendError::InvalidRequest(format!("source {} not found", req.src_ip)))?;
        let dst = locate(&req.dst_ip).ok_or_else(|| BackendError::InvalidRequest(format!("destination {} not found", req.dst_ip)))?;
        let mut adj: HashMap<&str, Vec<(&str, &Link)>> = HashMap::new();
        for l in model.links.iter().filter(|l| matches!(l.layer, Layer::Physical | Layer::Lag) && !l.id.contains("ha")) {
            adj.entry(&l.a.device).or_default().push((&l.b.device, l));
            adj.entry(&l.b.device).or_default().push((&l.a.device, l));
        }
        let mut prev: HashMap<&str, (&str, &Link)> = HashMap::new();
        let mut seen: HashSet<&str> = HashSet::from([src.as_str()]);
        let mut q = VecDeque::from([src.as_str()]);
        // avoid transiting firewalls / internet for this fixture
        let blocked = |id: &str| id.contains("-fw-") || id == "inet" || id.starts_with("isp");
        while let Some(u) = q.pop_front() {
            if u == dst {
                break;
            }
            let mut ns = adj.get(u).cloned().unwrap_or_default();
            ns.sort_by(|a, b| a.0.cmp(b.0));
            for (v, l) in ns {
                if seen.contains(v) || (blocked(v) && v != dst) {
                    continue;
                }
                seen.insert(v);
                prev.insert(v, (u, l));
                q.push_back(v);
            }
        }
        if !seen.contains(dst.as_str()) {
            return Ok(PathTraceResult { disposition: Disposition::NoRoute, paths: vec![], summary: "no path (fixture BFS)".into() });
        }
        let mut chain = vec![];
        let mut cur = dst.as_str();
        while let Some((p, l)) = prev.get(cur) {
            chain.push((*p, *l));
            cur = p;
        }
        chain.reverse();
        let mut hops: Vec<TraceHop> = vec![];
        let mut ingress: Option<String> = None;
        for (dev, link) in &chain {
            let (out_if, next_in) = if link.a.device == *dev { (&link.a.interface, &link.b.interface) } else { (&link.b.interface, &link.a.interface) };
            let d = model.device(dev);
            let opaque = d.map(|d| d.origin == Origin::Inferred).unwrap_or(false);
            hops.push(TraceHop {
                device: dev.to_string(),
                ingress: ingress.clone(),
                egress: if out_if.is_empty() { None } else { Some(out_if.clone()) },
                egress_link: Some(link.id.clone()),
                vrf: req.vrf.clone(),
                decision: if opaque { "opaque carrier L3VPN".into() } else { format!("{} · fixture", req.vrf.clone().unwrap_or("default".into())) },
                opaque,
                evidence: vec![],
            });
            ingress = if next_in.is_empty() { None } else { Some(next_in.clone()) };
        }
        hops.push(TraceHop { device: dst.clone(), ingress, egress: None, decision: format!("delivered {}", req.dst_ip), ..Default::default() });
        let opaque = hops.iter().filter(|h| h.opaque).count();
        Ok(PathTraceResult {
            disposition: Disposition::Delivered,
            summary: format!("reachable · {} hops · {} opaque (FIXTURE: hop-count BFS)", hops.len(), opaque),
            paths: vec![TracePath { hops }],
        })
    }

    /// FIXTURE: graph connectivity only.
    fn what_if(&mut self, model: &NetworkModel, req: &WhatIfRequest) -> BackendResult<WhatIfResult> {
        let failed: HashSet<&str> = req.fail_devices.iter().map(|s| s.as_str()).collect();
        let failed_l: HashSet<&str> = req.fail_links.iter().map(|s| s.as_str()).collect();
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for l in model.links.iter().filter(|l| !failed_l.contains(l.id.as_str())) {
            if failed.contains(l.a.device.as_str()) || failed.contains(l.b.device.as_str()) {
                continue;
            }
            adj.entry(&l.a.device).or_default().push(&l.b.device);
            adj.entry(&l.b.device).or_default().push(&l.a.device);
        }
        // largest component = "the network"
        let mut comp: HashMap<&str, usize> = HashMap::new();
        let mut sizes = vec![];
        for d in model.devices.iter().filter(|d| !failed.contains(d.id.as_str())) {
            if comp.contains_key(d.id.as_str()) {
                continue;
            }
            let c = sizes.len();
            let mut n = 0;
            let mut q = VecDeque::from([d.id.as_str()]);
            comp.insert(&d.id, c);
            while let Some(u) = q.pop_front() {
                n += 1;
                for v in adj.get(u).cloned().unwrap_or_default() {
                    if let std::collections::hash_map::Entry::Vacant(e) = comp.entry(v) {
                        e.insert(c);
                        q.push_back(v);
                    }
                }
            }
            sizes.push(n);
        }
        let main = sizes.iter().enumerate().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(0);
        let isolated: Vec<String> = model.devices.iter().filter(|d| !failed.contains(d.id.as_str()) && comp.get(d.id.as_str()) != Some(&main)).map(|d| d.id.clone()).collect();
        let dead: Vec<String> = model
            .links
            .iter()
            .filter(|l| failed_l.contains(l.id.as_str()) || failed.contains(l.a.device.as_str()) || failed.contains(l.b.device.as_str()))
            .map(|l| l.id.clone())
            .collect();
        let down: Vec<String> = model
            .sessions
            .iter()
            .filter(|s| failed.contains(s.a.device.as_str()) || failed.contains(s.b.device.as_str()) || isolated.contains(&s.a.device) || isolated.contains(&s.b.device))
            .map(|s| s.id.clone())
            .collect();
        Ok(WhatIfResult {
            summary: format!("{} device(s) isolated, {} link(s) down, {} session(s) down (FIXTURE: connectivity only)", isolated.len(), dead.len(), down.len()),
            isolated_devices: isolated,
            dead_links: dead,
            sessions_down: down,
        })
    }

    fn diff(&mut self, _req: &DiffRequest) -> BackendResult<SnapshotDiff> {
        Ok(SnapshotDiff {
            added: vec![ObjectRef::Link("l-dc1w-pea".into()), ObjectRef::Device("PE-C".into()), ObjectRef::Device("unmanaged?".into())],
            removed: vec![ObjectRef::Device("hq-core-6807".into())],
            changed: vec![
                DiffChange { object: Some(ObjectRef::Device("dc1-wan-r1".into())), summary: "policy-statement CORP-OUT term 30 · exports 10.40.12.0/22".into(), lines: vec!["+ term 30 { from { route-filter 10.40.12.0/22 exact; } then accept; }".into()] },
                DiffChange { object: Some(ObjectRef::Device("dc1-wan-r1".into())), summary: "xe-0/1/3.0 added to VRF PCI (new link to PE-A)".into(), lines: vec!["+ interface xe-0/1/3.0;".into()] },
                DiffChange { object: Some(ObjectRef::Device("dc1-wan-r1".into())), summary: "xe-0/1/6 removed from ae1 bundle".into(), lines: vec!["- gigether-options { 802.3ad ae1; }".into()] },
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_is_consistent() {
        let m = kestrel_model();
        let ids: HashSet<&str> = m.devices.iter().map(|d| d.id.as_str()).collect();
        for l in &m.links {
            assert!(ids.contains(l.a.device.as_str()) && ids.contains(l.b.device.as_str()), "{}", l.id);
        }
        assert!(m.snapshot.is_fixture);
        let json = serde_json::to_string(&m).unwrap();
        let back: NetworkModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }
    #[test]
    fn document_roundtrips_and_has_views() {
        let d = kestrel_document();
        assert_eq!(d.views.len(), 4);
        let s = d.to_json();
        let back = Document::from_json(&s).unwrap();
        assert_eq!(back, d);
    }
    #[test]
    fn fixture_path_trace_reaches_dc2() {
        let m = kestrel_model();
        let r = FixtureBackend.path_trace(&m, &PathTraceRequest { src_ip: "10.20.4.15".into(), dst_ip: "10.40.12.7".into(), ..Default::default() }).unwrap();
        let hops: Vec<&str> = r.paths[0].hops.iter().map(|h| h.device.as_str()).collect();
        assert_eq!(hops.first(), Some(&"bldg-A access"));
        assert_eq!(hops.last(), Some(&"dc2-leaf-02"));
        assert!(hops.contains(&"mpls"));
    }
    #[test]
    fn exports_all_formats() {
        let d = kestrel_document();
        let issues = HashMap::new();
        for f in tm_diagram::export::ExportFormat::ALL {
            let opt = tm_diagram::export::ExportOptions { scale: 1.0, ..Default::default() };
            let bytes = tm_diagram::export::export(&d, d.view(), &issues, f, &opt).unwrap();
            assert!(bytes.len() > 1000, "{f:?}");
        }
    }
}
