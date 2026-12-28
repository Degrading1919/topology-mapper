use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path, process::Command};
use topology_mapper_engine::*;

fn load(case: &str) -> (Vec<Source>, Value) {
    let root = Path::new("test-networks").join(case);
    let mut sources = fs::read_dir(root.join("configs"))
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            Source::new(
                e.file_name().to_str().unwrap(),
                fs::read_to_string(e.path()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(root.join("ground-truth.json")).unwrap()).unwrap();
    let snapshot = reconstruct(&sources, &[]);
    let detected = snapshot
        .devices
        .iter()
        .map(|(id, dev)| (id.clone(), Value::from(dev.platform.clone())))
        .collect::<serde_json::Map<_, _>>();
    assert_eq!(manifest["platforms"], Value::Object(detected));
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert!(
        !snapshot
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Physical)
    );
    sources.reverse();
    assert_eq!(json!(snapshot), json!(reconstruct(&sources, &[])));
    let output = Command::new(env!("CARGO_BIN_EXE_topology-mapper"))
        .arg(root.join("configs"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!(snapshot)
    );
    (sources, manifest)
}

fn endpoint(e: &Endpoint) -> String {
    let Endpoint::Interface { device, interface } = e else {
        panic!("{e:?}")
    };
    format!("{device}:{interface}")
}

fn partition(s: &Snapshot, prefix: &Value) -> Vec<Vec<String>> {
    let mut groups = analyze_wan(s)
        .lans
        .into_iter()
        .filter(|lan| prefix == &lan.prefix)
        .map(|lan| {
            let mut labels = lan.attachments.iter().map(endpoint).collect::<Vec<_>>();
            labels.sort();
            labels
        })
        .collect::<Vec<_>>();
    groups.sort();
    groups
}

#[test]
fn overlapping_addresses_have_local_evidence_and_stable_cli_output() {
    let (mut sources, t) = load("overlapping-wan");
    let report = attribute_addresses(&reconstruct(&sources, &[]));
    sources.reverse();
    assert_eq!(report, attribute_addresses(&reconstruct(&sources, &[])));
    assert_eq!(report.addresses.len(), 12);
    let mut lans = BTreeSet::new();
    let mut owners = vec![];
    for a in &report.addresses {
        assert_eq!(a.reference.source, a.owner.device);
        assert!(!a.affinities.is_empty());
        for h in &a.affinities {
            assert!(endpoint(&h.gateway).starts_with(&format!("{}:", a.owner.device)));
            assert!(!h.references.is_empty());
        }
        match a.ip.to_string().as_str() {
            "10.10.10.1" => {
                owners.push(format!("{}:{}", a.owner.device, a.owner.interface));
                lans.insert(a.lan.clone().unwrap());
                assert!(a.affinities.iter().all(|h| h.status == Status::Candidate));
            }
            "172.18.1.1" | "172.18.1.2" => {
                assert_eq!(a.affinities.len(), 1);
                assert_eq!(a.affinities[0].basis, AffinityBasis::TunnelAddress);
            }
            _ => assert!(
                a.affinities
                    .iter()
                    .all(|h| h.basis == AffinityBasis::TransportSource)
            ),
        }
    }
    assert_eq!(lans.len(), 4);
    assert_eq!(json!(owners), t["separate_gateways"]);
    let out = Command::new(env!("CARGO_BIN_EXE_topology-mapper"))
        .args([
            "test-networks/overlapping-wan/configs",
            "--address-attribution",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!(report)
    );
}

#[test]
fn multi_vendor_overlapping_wan_from_disk() {
    let (mut sources, t) = load("overlapping-wan");
    let snapshot = reconstruct(&sources, &[]);
    let wan = analyze_wan(&snapshot);
    let groups = partition(&snapshot, &t["lan_prefix"]);
    assert_eq!(wan.lans.len(), 4);
    assert!(groups.iter().all(|g| g.len() == 1));
    assert_eq!(
        json!(groups.into_iter().flatten().collect::<Vec<_>>()),
        t["separate_gateways"]
    );
    let mut pairs = vec![];
    for link in wan.tunnels {
        assert_eq!(link.configuration, Status::Candidate);
        assert_eq!(link.modeled_viability, TunnelViability::Unverified);
        assert_eq!(json!(link.actual_inter_lan_reachability), t["reachability"]);
        assert_eq!((link.local_lans.len(), link.remote_lans.len()), (1, 1));
        assert_ne!(link.local_lans[0].domain, link.remote_lans[0].domain);
        let name = |e: &Endpoint| endpoint(e).split_once(':').unwrap().0.to_string();
        pairs.push([link.protocol, name(&link.a), name(link.b.as_ref().unwrap())]);
    }
    pairs.sort();
    assert_eq!(json!(pairs), t["configured_peers"]);
    sources.retain(|s| s.name != "charlie.conf");
    let missing = analyze_wan(&reconstruct(&sources, &[]));
    assert_eq!(
        missing
            .tunnels
            .iter()
            .filter(|t| t.configuration == Status::Unresolved)
            .count(),
        2
    );
    assert_eq!(
        missing
            .tunnels
            .iter()
            .filter(|t| t.configuration == Status::Candidate)
            .count(),
        1
    );
}

#[test]
fn provider_bgp_and_access_continuity_require_different_evidence() {
    let (sources, t) = load("provider-edge");
    let snapshot = reconstruct(&sources, &[]);
    let sessions = snapshot
        .relationships
        .iter()
        .filter(|r| r.kind == RelationshipKind::BgpSession)
        .map(|r| [endpoint(&r.a), endpoint(&r.b)])
        .collect::<BTreeSet<_>>();
    assert_eq!(json!(sessions), t["bgp"]);
    assert_eq!(
        json!(partition(&snapshot, &t["lan_prefix"])),
        t["before_wire"]
    );
    let cable = Source::new(
        "layer1.json",
        include_str!("../test-networks/provider-edge/layer1.json"),
    );
    let wired = reconstruct(&sources, &batfish_layer1(&cable).unwrap());
    assert_eq!(json!(partition(&wired, &t["lan_prefix"])), t["after_wire"]);
    assert!(
        wired
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::L2AccessContinuity
                && r.references.iter().any(|f| f.source == "layer1.json"))
    );
}

#[test]
fn routeros_partial_disabled_and_dynamic_exports() {
    let s = Source::new(
        "opaque",
        "\u{feff}/system identity set name=\"My Site\"\n/interface ethernet\nset [ find default-name=ether1 ] name=\"wan uplink\"\n/ip address\nadd address=192.0.2.1/24 interface=\"wan uplink\"\nadd address=192.0.2.2/24 interface=\"wan uplink\" disabled=yes\n/ip vrf\nadd name=blue interfaces=\"wan uplink\"\n/ip ipsec peer\nadd name=mobile address=0.0.0.0/0 passive=yes\n/ip ipsec identity\nadd peer=mobile secret=TEST_SENTINEL\n/system script\nadd name=run source=\"/ip address add address=203.0.113.2/24 interface=bad\"",
    );
    let result = reconstruct(&[s], &[]);
    let dev = &result.devices["opaque"];
    assert_eq!(dev.name, "My Site");
    let wan = &dev.interfaces["wan uplink"];
    assert_eq!(wan.vrf, "blue");
    assert_eq!(wan.addresses.len(), 1);
    assert_eq!(wan.addresses[0].reference.line, Some(5));
    assert!(!dev.interfaces.contains_key("bad"));
    assert!(!json!(result).to_string().contains("TEST_SENTINEL"));
    assert_eq!(
        analyze_wan(&result).tunnels[0].configuration,
        Status::Unresolved
    );
}

#[test]
fn panos_set_and_xml_agree_on_scoped_endpoints() {
    let xml = include_str!("../test-networks/overlapping-wan/configs/delta.xml");
    let set = "set deviceconfig system hostname edge
set network interface ethernet ethernet1/1 layer3 ip 192.0.2.40/24
set network interface ethernet ethernet1/2 layer3 units ethernet1/2.10 tag 10
set network interface ethernet ethernet1/2 layer3 units ethernet1/2.10 ip 10.10.10.1/24
set network interface tunnel units tunnel.1 ip 172.18.1.2/30
set network virtual-router default interface [ ethernet1/1 ethernet1/2.10 tunnel.1 ]
set network ike gateway gw local-address interface ethernet1/1
set network ike gateway gw peer-address ip 192.0.2.30
set network tunnel ipsec transport auto-key ike-gateway gw
set network tunnel ipsec transport tunnel-interface tunnel.1";
    let facts = |text: &str| {
        let s = reconstruct(&[Source::new("opaque", text)], &[]);
        let dev = &s.devices["opaque"];
        let p = &dev.interfaces["tunnel.1"];
        assert_eq!(p.attributes["tunnel_destination"].value, "192.0.2.30");
        assert_eq!(p.attributes["tunnel_vrf"].value, "default");
        assert_eq!(
            dev.interfaces["ethernet1/2.10"].attributes["dot1q"].value,
            "10"
        );
        dev.interfaces
            .iter()
            .map(|(id, p)| {
                (
                    id.clone(),
                    p.vrf.clone(),
                    p.addresses
                        .iter()
                        .map(|a| (a.ip, a.prefix_len))
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(facts(xml), facts(set));
}

#[test]
fn xml_rejects_malformed_dtd_and_multiple_devices() {
    for input in [
        "<config><broken>",
        "<?xml version=\"1.0\"?><!DOCTYPE config><config/>",
        "<config><devices><entry name=\"a\"/><entry name=\"b\"/></devices></config>",
    ] {
        let s = reconstruct(&[Source::new("a", input)], &[]);
        assert!(s.devices.is_empty() && !s.diagnostics.is_empty());
    }
}

#[test]
fn fortios_nested_fields_do_not_cross_blocks() {
    let src = Source::new(
        "opaque",
        r#"config system interface
 edit "port1"
  set vdom "tenant"
  set vrf 4
  set ip 192.0.2.1 255.255.255.0
  set secondary-IP enable
  config secondaryip
   edit 1
    set ip 198.51.100.1 255.255.255.0
   next
  end
  config ipv6
   set ip6-address 2001:db8::1/64
  end
 next
 edit "port2"
  set status down
 next
end
config vpn ipsec phase1-interface
 edit "dynamic"
  set interface "port1"
  set type dynamic
  set psksecret ENC NEVER_EMIT
 next
end"#,
    );
    let s = reconstruct(&[src], &[]);
    let ports = &s.devices["opaque"].interfaces;
    assert_eq!(ports["port1"].addresses.len(), 3);
    assert!(ports["port2"].disabled && ports["port2"].addresses.is_empty());
    assert_eq!(
        ports["dynamic"].attributes["tunnel_vrf"].value,
        "vdom/tenant/vrf/4"
    );
    assert!(!json!(s).to_string().contains("NEVER_EMIT"));
    assert_eq!(analyze_wan(&s).tunnels[0].configuration, Status::Unresolved);
}

#[test]
fn source_index_keeps_unknown_fields_locatable_without_copying_values() {
    let src = Source::new(
        "router",
        "/system identity\r\nset name=\"Bränch One\"\r\n/ip service\r\nset ssh port=2222\r\n/system script\r\nadd name=UNPRINTED source={\r\n/ip address\r\nadd address=10.2.3.4/24 interface=bad\r\n}\r\n",
    );
    let snap = reconstruct(std::slice::from_ref(&src), &[]);
    assert!(snap.devices["router"].interfaces.is_empty());
    let index = index_config(&src, &snap);
    assert_eq!(index.records[3].parent, Some(2));
    assert_eq!(&src.text[index.records[3].fields[2].clone()], "port=2222");
    assert_eq!(
        &src.text[index.records[1].fields[1].clone()],
        "name=\"Bränch One\""
    );
    assert!(index.records[1].referenced_line && !index.records[3].referenced_line);
    assert!(!json!(index).to_string().contains("UNPRINTED"));
    assert_eq!(
        index
            .records
            .iter()
            .map(|e| &src.text[e.bytes.clone()])
            .collect::<String>(),
        src.text
    );
    let xml = Source::new(
        "firewall",
        "<config><devices><entry name=\"localhost.localdomain\"><deviceconfig><system><hostname>fw</hostname><future>UNPRINTED</future></system></deviceconfig></entry></devices></config>",
    );
    let snap = reconstruct(std::slice::from_ref(&xml), &[]);
    let index = index_config(&xml, &snap);
    assert!(!json!(index).to_string().contains("UNPRINTED"));
    let last = index.records.last().unwrap();
    assert_eq!(&xml.text[last.fields[0].clone()], "UNPRINTED");
    assert!(xml.text[index.records[last.parent.unwrap()].bytes.clone()].starts_with("<system>"));
}

#[test]
fn huawei_vrf_and_disabled_ports_keep_their_context() {
    let config = "sysname edge\n#\nip vpn-instance tenant\n ipv4-family\n  vpn-target 64510:12 export-extcommunity\n#\ninterface GigabitEthernet0/0/0.7\n ip binding vpn-instance tenant\n dot1q termination vid 7\n ip address 172.16.0.1 255.255.255.0\n shutdown\n#\nip route-static vpn-instance tenant 0.0.0.0 0 NULL0\n";
    let s = reconstruct(&[Source::new("unknown", config)], &[]);
    let dev = &s.devices["unknown"];
    let iface = &dev.interfaces["gigabitethernet0/0/0.7"];
    assert_eq!(iface.vrf, "tenant");
    assert_eq!(iface.attributes["dot1q"].value, "7");
    assert!(iface.disabled);
    assert_eq!(dev.route_targets.len(), 1);
    assert_eq!(dev.route_targets[0].value, "64510:12");
    assert!(dev.route_targets[0].export && !dev.route_targets[0].import);
    assert!(dev.interfaces.values().any(|p| {
        p.vrf == "tenant"
            && p.attributes
                .get("route_next")
                .is_some_and(|v| v.value == "NULL0")
    }));
}
