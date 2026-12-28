use std::collections::BTreeSet;
use topology_mapper_engine::*;

const LAN: &str = "192.168.10.0/24";
const IOS_LAN: &str =
    "interface Vlan10\n vrf forwarding CUSTOMER\n ip address 192.168.10.1/24\n ip nat inside\n!\n";

fn source(id: &str, configuration: &str) -> Source {
    Source::new(id, format!("hostname duplicate\n{configuration}"))
}

fn interface_end(endpoint: &Endpoint) -> (&str, &str) {
    let Endpoint::Interface { device, interface } = endpoint else {
        panic!("expected an identified interface")
    };
    (device, interface)
}

fn cable(a: &str, a_port: &str, b: &str, b_port: &str) -> Observation {
    Observation {
        a: Port {
            device: a.into(),
            interface: a_port.into(),
        },
        b: Port {
            device: b.into(),
            interface: b_port.into(),
        },
        reference: SourceRef {
            source: "independent cable record".into(),
            line: Some(1),
            pointer: None,
        },
        method: "cable_manifest".into(),
    }
}

fn same_lan_partition(analysis: &WanAnalysis, expected_devices: &[&str]) {
    let domains: Vec<_> = analysis.lans.iter().filter(|d| d.prefix == LAN).collect();
    assert_eq!(domains.len(), expected_devices.len());
    let observed: BTreeSet<_> = domains
        .into_iter()
        .map(|d| {
            assert_eq!(d.attachments.len(), 1);
            interface_end(&d.attachments[0]).0
        })
        .collect();
    assert_eq!(observed, expected_devices.iter().copied().collect());
}

#[test]
fn full_mesh_keeps_identical_lans_and_three_nested_address_realms_separate() {
    // The topology manifest is defined before rendering any configuration.
    let labels = ["capture-d", "capture-a", "capture-c", "capture-b"];
    let links = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let mut configs = labels
        .iter()
        .enumerate()
        .map(|(n, _)| {
            format!(
                "{IOS_LAN}interface Loopback0\n ip address 203.0.113.{}/32\n!\n",
                n + 1
            )
        })
        .collect::<Vec<_>>();
    let mut expected = BTreeSet::new();
    for (n, &(a, b)) in links.iter().enumerate() {
        let base = (n + 1) * 10;
        for level in 0..3 {
            let mut ids = [labels[a], labels[b]];
            ids.sort();
            expected.insert((ids, format!("tunnel{}", base + level)));
        }
        for (local, remote, address, destination) in [(a, b, 1, 2), (b, a, 2, 1)] {
            let peer_public = remote + 1;
            for level in 0..3 {
                let number = base + level;
                let remote_ip = if level == 0 {
                    format!("203.0.113.{peer_public}")
                } else {
                    format!("172.{}.0.{destination}", 16 + level - 1)
                };
                let transport = if level == 0 {
                    "Loopback0".into()
                } else {
                    format!("Tunnel{}", number - 1)
                };
                configs[local].push_str(&format!(
                    "interface Tunnel{number}\n ip address 172.{}.0.{address}/30\n tunnel source {transport}\n tunnel destination {remote_ip}\n!\n",
                    16 + level
                ));
            }
        }
    }
    let sources: Vec<_> = labels
        .iter()
        .zip(configs)
        .map(|(id, config)| source(id, &config))
        .collect();
    let graph = reconstruct(&sources, &[]);
    let analysis = analyze_wan(&graph);
    same_lan_partition(&analysis, &labels);
    let report = attribute_addresses(&graph);
    let mut roles = BTreeSet::new();
    for addr in &report.addresses {
        for role in &addr.affinities {
            let (gateway, port) = interface_end(&role.gateway);
            assert_eq!(gateway, addr.owner.device);
            if role.basis == AffinityBasis::TransportSource {
                let n = port
                    .strip_prefix("tunnel")
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let expected = if n % 10 == 0 {
                    "loopback0".to_string()
                } else {
                    format!("tunnel{}", n - 1)
                };
                assert_eq!(addr.owner.interface, expected);
                roles.insert((gateway, port));
            }
        }
    }
    assert_eq!(roles.len(), 36);
    let observed: BTreeSet<_> = analysis
        .tunnels
        .iter()
        .map(|vpn| {
            let (a, iface) = interface_end(&vpn.a);
            let (b, other) = interface_end(vpn.b.as_ref().unwrap());
            assert_eq!(iface, other);
            assert_eq!(vpn.configuration, Status::Candidate);
            assert_eq!(vpn.modeled_viability, TunnelViability::Unverified);
            assert_eq!(vpn.actual_inter_lan_reachability, Reachability::Unknown);
            ([a, b], iface.to_owned())
        })
        .collect();
    assert_eq!(observed, expected);
    assert_eq!(analysis.tunnels.len(), 18);
    assert!(
        !graph
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::RoutedAdjacency)
    );

    let incomplete = analyze_wan(&reconstruct(&sources[..3], &[]));
    same_lan_partition(&incomplete, &labels[..3]);
    assert_eq!(
        incomplete
            .tunnels
            .iter()
            .filter(|edge| edge.configuration == Status::Candidate)
            .count(),
        9
    );
    assert_eq!(
        incomplete
            .tunnels
            .iter()
            .filter(|edge| matches!(edge.configuration, Status::Ambiguous | Status::Unresolved))
            .count(),
        9
    );
}

#[test]
fn mixed_vendor_route_based_ipsec_uses_configured_public_alias_without_merging_lans() {
    let ios = source(
        "zz.cfg",
        &format!(
            r#"{IOS_LAN}interface Gi1
 ip address 198.18.0.2/30
!
interface Tunnel10
 vrf forwarding CUSTOMER
 ip address 10.99.0.1/30
 tunnel source Gi1
 tunnel destination 203.0.113.20
 tunnel mode ipsec ipv4
 tunnel protection ipsec profile example
!
ip nat inside source static 198.18.0.2 203.0.113.10
"#
        ),
    );
    let junos = Source::new(
        "aa.set",
        r#"
set system host-name duplicate
set interfaces ge-0/0/0 unit 0 family inet address 203.0.113.20/27
set interfaces irb unit 10 family inet address 192.168.10.1/24
set interfaces st0 unit 22 family inet address 10.99.0.2/30
set routing-instances CUSTOMER interface irb.10
set routing-instances CUSTOMER interface st0.22
set security ike gateway x address 203.0.113.10
set security ike gateway x external-interface ge-0/0/0.0
set security ipsec vpn independent-name ike gateway x
set security ipsec vpn independent-name bind-interface st0.22
"#,
    );
    let graph = reconstruct(&[ios, junos], &[]);
    let assessment = analyze_wan(&graph);
    same_lan_partition(&assessment, &["zz.cfg", "aa.set"]);
    let [link] = assessment.tunnels.as_slice() else {
        panic!("{:?}", assessment.tunnels);
    };
    assert_eq!(
        (
            interface_end(&link.a),
            interface_end(link.b.as_ref().unwrap())
        ),
        (("aa.set", "st0.22"), ("zz.cfg", "tunnel10"))
    );
    assert_eq!(link.protocol, "ipsec");
    assert_eq!(link.modeled_viability, TunnelViability::Unverified);
    assert_eq!(link.actual_inter_lan_reachability, Reachability::Unknown);
    assert_eq!((link.local_lans.len(), link.remote_lans.len()), (1, 1));
    assert_ne!(link.local_lans[0].domain, link.remote_lans[0].domain);
    assert_eq!(assessment.static_translations.len(), 1);
    assert!(
        graph.relationships.iter().any(
            |edge| edge.kind == RelationshipKind::Tunnel && edge.attributes.contains_key("nat")
        )
    );
}

fn policy_gateway(id: &str, public: u8, peer: u8, own: u8, far: u8) -> Source {
    source(
        id,
        &format!(
            r#"{IOS_LAN}interface Ethernet1
 ip address 203.0.113.{public}/31
 ip nat outside
 crypto map reused
!
crypto map reused 10 ipsec-isakmp
 set peer 203.0.113.{peer}
 match address 101
!
access-list 101 permit ip host 172.21.0.{own} host 172.21.0.{far}
ip nat inside source static 192.168.10.9 172.21.0.{own} vrf CUSTOMER
"#
        ),
    )
}

#[test]
fn policy_based_ipsec_checks_reverse_selectors_and_observed_underlay_separately() {
    let configs = [
        policy_gateway("left", 2, 3, 1, 2),
        policy_gateway("right", 3, 2, 2, 1),
    ];
    let wire = cable("left", "Ethernet1", "right", "Ethernet1");
    let snapshot = reconstruct(&configs, std::slice::from_ref(&wire));
    let report = attribute_addresses(&snapshot);
    let translated = report
        .addresses
        .iter()
        .filter(|a| {
            a.affinities.iter().any(|h| {
                h.basis == AffinityBasis::TranslatedLanSelector
                    && interface_end(&h.gateway).0 == a.owner.device
                    && h.status == Status::Candidate
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(translated.len(), 2);
    assert!(
        translated
            .iter()
            .all(|a| a.ip.to_string() == "192.168.10.1")
    );
    let result = analyze_wan(&snapshot);
    same_lan_partition(&result, &["left", "right"]);
    let [vpn] = result.tunnels.as_slice() else {
        panic!("expected configured policy peer pair");
    };
    assert_eq!(vpn.modeled_viability, TunnelViability::UnderlaySupported);
    assert_eq!(vpn.actual_inter_lan_reachability, Reachability::Unknown);
    assert_eq!(vpn.local_lans[0].rule, "configured_selector_and_static_nat");
    assert_eq!(
        vpn.remote_lans[0].rule,
        "configured_selector_and_static_nat"
    );
    let mismatch = [configs[0].clone(), policy_gateway("right", 3, 2, 2, 5)];
    let result = analyze_wan(&reconstruct(&mismatch, &[wire]));
    assert_eq!(result.tunnels[0].configuration, Status::Candidate);
    assert_eq!(
        result.tunnels[0].modeled_viability,
        TunnelViability::ConfigurationConflict
    );
    assert_eq!(
        result.tunnels[0].viability_basis,
        "disjoint_explicit_traffic_selectors"
    );
}

#[test]
fn dm_vpn_hub_mappings_find_spokes_but_leave_missing_registrations_unresolved() {
    let ids = ["hq", "one", "two"];
    let gateways = [1,2,3].map(|i| {
        let mut text = format!("{IOS_LAN}interface Gi1\n ip address 203.0.113.{i}/24\n!\ninterface Tunnel0\n ip address 10.250.0.{i}/24\n tunnel source Gi1\n tunnel mode gre multipoint\n tunnel key 100\n");
        if i != 1 {
            text.push_str(" ip nhrp nhs 10.250.0.1\n ip nhrp map 10.250.0.1 203.0.113.1\n");
        }
        source(ids[i - 1], &text)
    });
    let result = analyze_wan(&reconstruct(&gateways, &[]));
    same_lan_partition(&result, &ids);
    assert_eq!(
        result
            .tunnels
            .iter()
            .map(|t| {
                assert_eq!(t.configuration, Status::Configured);
                (
                    interface_end(&t.a).0,
                    interface_end(t.b.as_ref().unwrap()).0,
                )
            })
            .collect::<Vec<_>>(),
        [("hq", "one"), ("hq", "two")]
    );
    let missing = analyze_wan(&reconstruct(&gateways[1..], &[]));
    assert_eq!(missing.tunnels.len(), 2);
    assert!(
        missing
            .tunnels
            .iter()
            .all(|edge| edge.configuration == Status::Unresolved && edge.b.is_none())
    );
}

#[test]
fn vxlan_requires_unique_reciprocal_vteps_even_when_vlan_vni_and_prefix_match() {
    let ids = ["a", "b", "c"];
    let vxlan = [("a", 1, 2), ("b", 2, 1), ("c", 3, 1)].map(|(id, outer, peer)| source(id, &format!(
        "{IOS_LAN}interface Loopback0\n ip address 203.0.113.{outer}/32\n!\ninterface Vxlan1\n vxlan source-interface Loopback0\n vxlan vlan 10 vni 1010\n vxlan vlan 10 flood vtep 203.0.113.{peer}\n"
    )));
    let result = analyze_wan(&reconstruct(&vxlan, &[]));
    same_lan_partition(&result, &ids);
    let [extension] = result.layer2_extensions.as_slice() else {
        panic!("expected one deliberate extension");
    };
    assert_eq!(
        (interface_end(&extension.a), interface_end(&extension.b)),
        (("a", "vlan10"), ("b", "vlan10"))
    );
    assert_eq!(extension.status, Status::Candidate);
    let mut clone = vxlan[1].clone();
    clone.name = "duplicate-vtep".into();
    let result = analyze_wan(&reconstruct(
        &[vxlan[0].clone(), vxlan[1].clone(), clone],
        &[],
    ));
    assert!(result.layer2_extensions.is_empty());
}

#[test]
fn only_wiring_evidence_propagates_affinity_beyond_owner() {
    let mut switches = ["a", "b", "c"].map(|name| source(name, &format!(
        "{IOS_LAN}interface Ethernet1\n switchport mode access\n switchport access vlan 10\n!\n"
    )));
    switches[0].text.push_str("interface Tunnel1\n vrf forwarding CUSTOMER\n tunnel source Gi2\n tunnel destination 203.0.113.1\n");
    let report = attribute_addresses(&reconstruct(
        &switches,
        &[cable("a", "Ethernet1", "c", "Ethernet1")],
    ));
    assert_eq!(report.addresses.len(), 3);
    let a = &report.addresses[0];
    let b = &report.addresses[1];
    let c = &report.addresses[2];
    assert_eq!(a.lan, c.lan);
    assert_ne!(b.lan, c.lan);
    assert!(b.affinities.is_empty());
    assert_eq!(a.affinities[0].basis, AffinityBasis::RoutingContext);
    assert_eq!(c.affinities[0].basis, AffinityBasis::SharedLan);
    assert_eq!(interface_end(&c.affinities[0].gateway), ("a", "tunnel1"));
    assert!(
        c.affinities[0]
            .references
            .iter()
            .any(|r| r.source == "independent cable record")
    );
}

#[test]
fn access_wiring_can_join_only_the_explicit_remote_lan() {
    let switches = ["a", "b", "c"].map(|name| source(name, &format!(
        "{IOS_LAN}interface Ethernet1\n switchport mode access\n switchport access vlan 10\n"
    )));
    let result = analyze_wan(&reconstruct(
        &switches,
        &[cable("a", "Ethernet1", "c", "Ethernet1")],
    ));
    let mut members: Vec<_> = result
        .lans
        .iter()
        .filter(|d| d.prefix == LAN)
        .map(|d| {
            d.attachments
                .iter()
                .map(|p| interface_end(p).0)
                .collect::<Vec<_>>()
        })
        .collect();
    members.sort();
    assert_eq!(members, [vec!["a", "c"], vec!["b"]]);
}

#[test]
fn duplicated_wan_addresses_require_independent_binding_evidence() {
    let sources = [
        ("w/site.cfg", 0, 1),
        ("x/site.cfg", 1, 0),
        ("y/site.cfg", 0, 1),
        ("z/site.cfg", 1, 0),
    ]
    .map(|(id, local, far)| {
        source(
            id,
            &format!(
                r#"{IOS_LAN}interface Gi1
 ip address 198.51.100.{local}/31
!
interface Tunnel1
 tunnel source Gi1
 tunnel destination 198.51.100.{far}
"#
            ),
        )
    });
    let unknown = analyze_wan(&reconstruct(&sources, &[]));
    assert_eq!(unknown.tunnels.len(), 4);
    assert!(
        unknown
            .tunnels
            .iter()
            .all(|tunnel| tunnel.configuration == Status::Ambiguous)
    );
    let observed = analyze_wan(&reconstruct(
        &sources,
        &[
            cable("w/site.cfg", "Gi1", "z/site.cfg", "Gi1"),
            cable("x/site.cfg", "Gi1", "y/site.cfg", "Gi1"),
        ],
    ));
    same_lan_partition(
        &observed,
        &sources.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
    );
    let peers: BTreeSet<_> = observed
        .tunnels
        .iter()
        .map(|vpn| {
            assert_eq!(vpn.modeled_viability, TunnelViability::UnderlaySupported);
            (
                interface_end(&vpn.a).0,
                interface_end(vpn.b.as_ref().unwrap()).0,
            )
        })
        .collect();
    assert_eq!(
        peers,
        BTreeSet::from([("w/site.cfg", "z/site.cfg"), ("x/site.cfg", "y/site.cfg")])
    );
}

#[test]
fn blocked_underlay_does_not_turn_a_reciprocal_vpn_into_reachability() {
    let devices = [("a", 0, 1), ("b", 1, 0)].map(|(id, local, far)| {
        let discard = if local == 0 {
            "ip route 203.0.113.1/32 Null0\n"
        } else {
            ""
        };
        source(
            id,
            &format!(
                r#"{IOS_LAN}interface Gi1
 ip address 203.0.113.{local}/31
!
interface Tunnel1
 ip address 172.20.0.{local}/31
 tunnel source Gi1
 tunnel destination 203.0.113.{far}
!
interface Tunnel2
 tunnel source Tunnel1
 tunnel destination 172.20.0.{far}
!
{discard}"#
            ),
        )
    });
    let snapshot = reconstruct(&devices, &[cable("a", "Gi1", "b", "Gi1")]);
    let found = analyze_wan(&snapshot);
    let [outer, inner] = found.tunnels.as_slice() else {
        panic!("expected two configured layers");
    };
    assert_eq!(
        outer.modeled_viability,
        TunnelViability::ConfigurationConflict
    );
    assert_eq!(outer.viability_basis, "longest_known_route_discards_peer");
    assert_eq!(inner.modeled_viability, TunnelViability::Unverified);
    assert!(
        found
            .tunnels
            .iter()
            .all(|vpn| vpn.actual_inter_lan_reachability == Reachability::Unknown)
    );
}

#[test]
#[ignore = "requires the pinned external enterprise MPLS/IPsec Git object store"]
fn external_juniper_ipsec_inventory_matches_published_diagram() {
    const REVISION: &str = "8fc52bbbb494fe6f50a5bff29540f3a4ecec14d7";
    let repo = std::env::var_os("TOPOLOGY_IPSEC_REPO").expect("set TOPOLOGY_IPSEC_REPO");
    let sources = ["SRX1", "SRX2"].map(|id| {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args([
                "show",
                &format!("{REVISION}:CONFIGS/juniper_{id}_config.txt"),
            ])
            .output()
            .unwrap();
        assert!(output.status.success());
        Source::new(id, String::from_utf8(output.stdout).unwrap())
    });
    let snapshot = reconstruct(&sources, &[]);
    let analysis = analyze_wan(&snapshot);
    let [vpn] = analysis.tunnels.as_slice() else {
        panic!("expected the one VPN in the published diagram");
    };
    let endpoint_names = |endpoint| {
        let (device, port) = interface_end(endpoint);
        (snapshot.devices[device].name.as_str(), port.to_owned())
    };
    let a = endpoint_names(&vpn.a);
    let b = endpoint_names(vpn.b.as_ref().unwrap());
    assert_eq!(
        [a.0, b.0].into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from(["BARCLAY_US", "NGFW"])
    );
    assert_eq!((a.1.as_str(), b.1.as_str()), ("st0.1", "st0.1"));
    assert_eq!(vpn.configuration, Status::Candidate);
    assert_eq!(vpn.modeled_viability, TunnelViability::Unverified);
    assert_eq!(vpn.actual_inter_lan_reachability, Reachability::Unknown);
    let reused: Vec<_> = analysis
        .lans
        .iter()
        .filter(|domain| domain.prefix == LAN)
        .collect();
    assert_eq!(reused.len(), 2);
    assert!(reused.iter().all(|domain| domain.attachments.len() == 1));
}
