//! Offline tests against pinned, third-party MIT-licensed configuration sets.
//! Ground truth is read separately and never passed to reconstruction.
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};
use topology_mapper_engine::*;

fn lab(name: &str, platform: &str) -> (Snapshot, Value) {
    let root = Path::new("test-networks").join(name);
    let sources = fs::read_dir(root.join("configs"))
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            Source::new(
                e.file_name().to_str().unwrap(),
                fs::read_to_string(e.path()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let s = reconstruct(&sources, &[]);
    assert_eq!(s.devices.len(), sources.len());
    assert!(s.devices.values().all(|dev| dev.platform == platform));
    assert!(s.diagnostics.is_empty(), "{:?}", s.diagnostics);
    assert!(
        !s.relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Physical)
    );
    (
        s,
        serde_json::from_str(&fs::read_to_string(root.join("ground-truth.json")).unwrap()).unwrap(),
    )
}
fn links(s: &Snapshot, kind: RelationshipKind) -> BTreeSet<[String; 2]> {
    let end = |e: &Endpoint| {
        let Endpoint::Interface { device, interface } = e else {
            panic!("wrong endpoint")
        };
        format!("{}:{interface}", s.devices[device].name)
    };
    s.relationships
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| {
            assert_eq!(r.status, Status::Candidate);
            let mut ends = [end(&r.a), end(&r.b)];
            ends.sort();
            ends
        })
        .collect()
}

#[test]
fn routeros_point_to_point_links_and_unidentifiable_edges() {
    let (s, t) = lab("routeros-ospf", "routeros");
    assert_eq!(s.devices.len(), 16);
    let routed = links(&s, RelationshipKind::RoutedAdjacency);
    assert_eq!(json!(routed), t["router_links"]);
    assert_eq!(links(&s, RelationshipKind::OspfAdjacency), routed);
    assert_eq!(t["other_links"].as_array().unwrap().len(), 9);
    for i in 1..=9 {
        let dev = &s.devices[&format!("rt{i}-config.rsc")];
        assert_eq!(
            dev.interfaces[&interface_key("Lo0")].addresses[0].prefix_len,
            32
        );
    }
    for i in 1..=6 {
        let client = &s.devices[&format!("pc{i}-config.rsc")].interfaces["ether2"];
        assert!(client.addresses.is_empty());
        assert_eq!(client.attributes["dhcp_role"].value, "client");
    }
}

#[test]
fn vrp_wide_links_require_reciprocal_next_hops() {
    let (s, t) = lab("vrp-routing", "huawei_vrp");
    assert_eq!(
        json!(links(&s, RelationshipKind::RoutedAdjacency)),
        t["router_links"]
    );
    assert_eq!(
        s.devices["R1.txt"]
            .interfaces
            .values()
            .filter(|p| p.attributes.contains_key("route_next"))
            .count(),
        2
    );
    // Reciprocal defaults alone are insufficient. The /32 must be owned
    // uniquely by the actual peer, and must survive route withdrawals.
    let a = Source::new(
        "x",
        "sysname a\ninterface GE0/1\n ip address 192.0.2.1 24\nip route-static 0.0.0.0 0 192.0.2.2",
    );
    let b = Source::new(
        "y",
        "sysname b\ninterface GE0/1\n ip address 192.0.2.2 24\ninterface LoopBack0\n ip address 10.1.1.1 32\nip route-static 0.0.0.0 0 192.0.2.1",
    );
    for extra in [
        "",
        "\nip route-static 10.1.1.2 32 192.0.2.2",
        "\nip route-static 10.1.1.1 32 192.0.2.2\nundo ip route-static 10.1.1.1 32 192.0.2.2",
    ] {
        let mut x = a.clone();
        x.text.push_str(extra);
        assert!(
            links(
                &reconstruct(&[x, b.clone()], &[]),
                RelationshipKind::RoutedAdjacency
            )
            .is_empty()
        );
    }
}

#[test]
fn vrp_member_and_range_commands_recover_local_bundles() {
    let (s, t) = lab("vrp-bundles", "huawei_vrp");
    assert_eq!(s.devices.len(), 2);
    for dev in s.devices.values() {
        let members = dev
            .interfaces
            .iter()
            .filter(|(_, p)| {
                p.attributes
                    .get("eth_trunk")
                    .is_some_and(|v| v.value == "1")
            })
            .map(|(name, p)| {
                assert!(!p.disabled);
                name
            })
            .collect::<Vec<_>>();
        assert_eq!(json!(members), t["members"][&dev.name]);
        assert_eq!(
            dev.interfaces["eth-trunk1"].attributes["bundle_mode"].value,
            "lacp-static"
        );
    }
}
