use topology_mapper_engine::*;

fn source(name: &str, text: &str) -> Source {
    Source::new(name, format!("hostname {name}\n{text}"))
}

fn matching(snapshot: &Snapshot, kind: RelationshipKind) -> impl Iterator<Item = &Relationship> {
    snapshot
        .relationships
        .iter()
        .filter(move |edge| edge.kind == kind)
}

#[test]
fn parallel_ipv6_cross_context_sessions_preserve_unique_transport_per_peer() {
    // Independent manifest: three POPs with a PE and CE, two IPv6 transports
    // per handoff. Customer prefixes overlap in every POP.
    let mut expected = std::collections::BTreeSet::new();
    let mut sources = Vec::new();
    for site in 1..=3 {
        let pe = format!("pe-{site}");
        let ce = format!("ce-{site}");
        for (local, remote, own, peer, vrf) in [
            (&pe, &ce, "1", "2", "provider-customer"),
            (&ce, &pe, "2", "1", "customer-edge"),
        ] {
            let asn = if local == &pe { 64510 } else { 64520 };
            let remote_as = if remote == &pe { 64510 } else { 64520 };
            let mut text = String::new();
            for link in 1..=2 {
                text.push_str(&format!(
                    "interface Ethernet{link}\n vrf forwarding {vrf}\n ipv6 address 2001:db8:{site}:{link}::{own}/64\n!\n"
                ));
                expected.insert((
                    format!("pe-{site}"),
                    format!("ce-{site}"),
                    format!("ethernet{link}"),
                ));
            }
            text.push_str(
                "interface Ethernet3\n vrf forwarding tenant-reuse\n ip address 192.0.2.1/30\n!\n",
            );
            text.push_str(&format!(
                "router bgp {asn} vrf {vrf}\n address-family ipv6 unicast\n exit-address-family\n"
            ));
            for link in 1..=2 {
                text.push_str(&format!(
                    " neighbor 2001:db8:{site}:{link}::{peer} remote-as {remote_as}\n"
                ));
            }
            let mut s = source(local, &text);
            s.scope = if local == &pe {
                format!("pop-{site}")
            } else {
                format!("customer-{site}")
            };
            sources.push(s);
        }
    }
    let snapshot = reconstruct(&sources, &[]);
    assert_eq!(matching(&snapshot, RelationshipKind::BgpSession).count(), 6);
    for link in matching(&snapshot, RelationshipKind::RoutedAdjacency) {
        let (
            Endpoint::Interface {
                device: ce,
                interface,
            },
            Endpoint::Interface {
                device: pe,
                interface: remote,
            },
        ) = (&link.a, &link.b)
        else {
            panic!("expected two concrete interfaces")
        };
        assert_eq!(interface, remote);
        assert!(expected.remove(&(pe.clone(), ce.clone(), remote.clone())));
        assert_eq!(link.rule, "reciprocal_bgp_across_local_contexts");
        assert_eq!(link.status, Status::Candidate);
    }
    assert!(expected.is_empty());
    assert_eq!(matching(&snapshot, RelationshipKind::Physical).count(), 0);
}

#[test]
fn equal_on_link_candidates_stay_ambiguous() {
    let mut a = source(
        "a",
        "interface eth1\n ip address 192.0.2.1/30\n!\nrouter bgp 64512\n neighbor 192.0.2.2 remote-as 64513\n",
    );
    let b = source(
        "b",
        "interface eth1\n ip address 192.0.2.2/30\n!\nrouter bgp 64513\n neighbor 192.0.2.1 remote-as 64512\n",
    );
    let mut c = b.clone();
    c.name = "c".into();
    c.text = c.text.replace("hostname b", "hostname c");
    c.scope = "other pop".into();
    a.scope = "first pop".into();
    let result = reconstruct(&[a, b, c], &[]);
    assert_eq!(
        matching(&result, RelationshipKind::RoutedAdjacency).count(),
        0
    );
    assert_eq!(matching(&result, RelationshipKind::BgpSession).count(), 0);
    assert!(
        matching(&result, RelationshipKind::BgpPeerReference)
            .all(|edge| edge.status == Status::Ambiguous)
    );
}

#[test]
fn observed_wire_enables_unnumbered_ospf_without_inventing_an_ip_subnet() {
    let config = "interface Ethernet1\n ip ospf area 0.0.0.0\n ip ospf network point-to-point\n!\n";
    let a = source("a", config);
    let b = source("b", config);
    let capture = Source::new(
        "lldp",
        r#"{"openconfig-lldp:lldp":{"interfaces":{"interface":[
        {"name":"E1","neighbors":{"neighbor":[
          {"state":{"system-name":"b","port-id":"E1","port-id-type":"openconfig-lldp-types:INTERFACE_NAME"}},
          {"state":{"system-name":"other","port-id":"66:55:44:33:22:11","port-id-type":"MAC_ADDRESS"}}
        ]}}
    ]}}}"#,
    );
    let observation = openconfig_lldp(&capture, "a").unwrap();
    assert_eq!(observation.len(), 1);
    assert!(
        observation[0]
            .reference
            .pointer
            .as_ref()
            .unwrap()
            .ends_with("/neighbor/0/state")
    );
    assert_eq!(
        matching(
            &reconstruct(&[a.clone(), b.clone()], &[]),
            RelationshipKind::OspfAdjacency
        )
        .count(),
        0
    );
    let snapshot = reconstruct(&[a.clone(), b], &observation);
    let edge = matching(&snapshot, RelationshipKind::OspfAdjacency)
        .next()
        .unwrap();
    assert_eq!(edge.attributes["transport"], "unnumbered");
    assert_eq!(edge.status, Status::Candidate);
    assert_eq!(
        matching(&snapshot, RelationshipKind::RoutedAdjacency).count(),
        0
    );
    let passive = source(
        "b",
        &format!("{config}router ospf\n passive-interface default\n"),
    );
    assert_eq!(
        matching(
            &reconstruct(&[a, passive], &observation),
            RelationshipKind::OspfAdjacency
        )
        .count(),
        0
    );
}

#[test]
fn sros_brace_and_flat_snapshots_preserve_port_and_vprn_identity() {
    let a = Source::new(
        "startup/a.cfg",
        r#"
configure {
 router "Base" {
   autonomous-system 64512
   interface "core to b" {
     port 1/1/c1/1
     ipv4 {
       primary {
         address 192.0.2.0
         prefix-length 31
       }
     }
   }
   ldp { interface-parameters { interface "core to b" { ipv4 { admin-state enable } } } }
 }
 service { vprn "Customer A" {
   interface "shared label" {
     sap 1/1/c2/1:100
     ipv4 { primary { address 198.51.100.1; prefix-length 24; } }
   }
 } }
 service { vprn "Customer B" {
   interface "shared label" {
     sap 1/1/c2/1:101
     ipv4 { primary { address 198.51.100.1; prefix-length 24; } }
   }
 } }
 system { name "a" }
}
"#,
    );
    let b = Source::new(
        "startup/b.cfg",
        r#"
/configure system name "b"
/configure router "Base" interface "wrong-description" port 1/1/c1/1
/configure router "Base" interface "wrong-description" ipv4 primary address 192.0.2.1
/configure router "Base" interface "wrong-description" ipv4 primary prefix-length 31
/configure router "Base" ldp interface-parameters interface "wrong-description" ipv4 admin-state enable
"#,
    );
    let snapshot = reconstruct(&[a, b], &[]);
    assert_eq!(
        matching(&snapshot, RelationshipKind::RoutedAdjacency).count(),
        1
    );
    assert_eq!(
        matching(&snapshot, RelationshipKind::MplsCapableLink).count(),
        1
    );
    let interfaces = &snapshot.devices["startup/a.cfg"].interfaces;
    assert_eq!(
        interfaces["core to b"].attributes["physical_port"].value,
        "1/1/c1/1"
    );
    assert_eq!(interfaces["core to b"].addresses[0].reference.line, Some(9));
    let tenants: Vec<_> = interfaces
        .values()
        .filter(|port| port.name == "shared label")
        .collect();
    assert_eq!(tenants.len(), 2);
    assert!(tenants.iter().all(|port| port.addresses.len() == 1));
    assert_ne!(tenants[0].vrf, tenants[1].vrf);
}

#[test]
fn sros_disabled_protocols_and_incomplete_prefixes_do_not_create_service_edges() {
    let formats = [(0, "a"), (1, "b")];
    let sources = formats.map(|(host, name)| {
        let ospf = if host == 0 { "enable" } else { "disable" };
        Source::new(
            name,
            format!(
                r#"/configure system name "{name}"
/configure router "Base" interface "core" ipv4 primary address 192.0.2.{host}
/configure router "Base" interface "core" ipv4 primary prefix-length 31
/configure router "Base" interface "partial" ipv4 primary address 198.51.100.1
/configure router "Base" ospf 0 area 0.0.0.0 interface "core" interface-type point-to-point
/configure router "Base" ospf 0 admin-state {ospf}
/configure router "Base" ldp interface-parameters interface "core" ipv4 admin-state enable
/configure router "Base" ldp admin-state {ospf}
"#
            ),
        )
    });
    let result = reconstruct(&sources, &[]);
    assert_eq!(
        matching(&result, RelationshipKind::RoutedAdjacency).count(),
        1
    );
    assert_eq!(
        matching(&result, RelationshipKind::OspfAdjacency).count(),
        0
    );
    assert_eq!(
        matching(&result, RelationshipKind::MplsCapableLink).count(),
        0
    );
    assert_eq!(
        result
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == "incomplete_sros_prefix")
            .count(),
        2
    );
}
