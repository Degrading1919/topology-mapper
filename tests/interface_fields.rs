use topology_mapper_engine::*;

#[test]
fn six_scoped_syntaxes_agree_on_tags_and_preserve_provenance() {
    let fixtures = [
        (
            "cisco",
            "hostname x\ninterface Gi1.42\n encapsulation dot1Q 42\n mtu 1400\n",
        ),
        (
            "juniper",
            "set interfaces ge-0/0/0 unit 42 vlan-id 42\nset interfaces ge-0/0/0 unit 42 mtu 1400\n",
        ),
        (
            "huawei",
            "sysname x\ninterface GigabitEthernet0/0/0.42\n dot1q termination vid 42\n mtu 1400\n",
        ),
        (
            "fortigate",
            "config system interface\n edit port4.42\n set vlanid 42\n set mtu 1400\n next\nend\n",
        ),
        (
            "mikrotik",
            "/interface vlan\nadd interface=ether2 name=inside vlan-id=42 mtu=1400\n",
        ),
        (
            "palo",
            "set network interface ethernet ethernet1/1 layer3 units ethernet1/1.42 tag 42\nset network interface ethernet ethernet1/1 layer3 units ethernet1/1.42 mtu 1400\n",
        ),
    ];
    for (name, text) in fixtures {
        let snapshot = reconstruct(&[Source::new(name, text)], &[]);
        let tagged = snapshot.devices[name]
            .interfaces
            .values()
            .filter(|p| p.attributes.contains_key("dot1q"))
            .collect::<Vec<_>>();
        assert_eq!(tagged.len(), 1, "{name}");
        let facts = &tagged[0].attributes;
        assert_eq!(facts["dot1q"].value, "42");
        assert_eq!(facts["dot1q"].reference.source, name);
        assert!(facts["dot1q"].reference.line.is_some());
        assert_eq!(facts["mtu"].value, "1400");
        assert!(!facts.contains_key("access_vlan"));
    }
}

#[test]
fn invalid_tags_cannot_supply_untagged_adjacency() {
    let s = reconstruct(
        &[
            Source::new(
                "bad",
                "hostname x\ninterface Gi0.1\n encapsulation dot1q 4095\n ip address 10.1.1.1/30\n",
            ),
            Source::new(
                "peer",
                "hostname y\ninterface Gi0\n ip address 10.1.1.2/30\n",
            ),
        ],
        &[],
    );
    assert!(s.diagnostics.iter().any(|d| d.code == "invalid_vlan"));
    assert!(
        !s.relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::RoutedAdjacency)
    );
    assert_eq!(attribute_addresses(&s).addresses.len(), 2);
}

#[test]
fn a_dynamic_peer_can_have_an_exact_local_source() {
    let config = "config system interface\n edit wan\n set ip 192.0.2.3 255.255.255.0\n next\nend\nconfig vpn ipsec phase1-interface\n edit dyn\n set interface wan\n set type dynamic\n next\nend\n";
    let s = reconstruct(&[Source::new("x", config)], &[]);
    let report = attribute_addresses(&s);
    assert_eq!(report.addresses.len(), 1);
    let a = &report.addresses[0];
    assert_eq!(a.affinities.len(), 1);
    assert_eq!(a.affinities[0].basis, AffinityBasis::TransportSource);
    assert_eq!(a.affinities[0].status, Status::Configured);
    assert!(analyze_wan(&s).tunnels[0].b.is_none());
    assert!(
        !s.relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Tunnel)
    );
}

#[test]
fn exact_local_source_is_distinct_even_when_both_addresses_share_a_line() {
    let config = "hostname x\ninterface Gi1\n ip address 192.0.2.1/24\n ip address 192.0.2.2/24 secondary\n!\ninterface Tunnel1\n tunnel source 192.0.2.2\n tunnel destination 198.51.100.1\n";
    let mut s = reconstruct(&[Source::new("x", config)], &[]);
    let port = s
        .devices
        .get_mut("x")
        .unwrap()
        .interfaces
        .values_mut()
        .find(|p| p.addresses.len() == 2)
        .unwrap();
    port.addresses[0].reference = port.addresses[1].reference.clone();
    let report = attribute_addresses(&s);
    let transport = |a: &AddressOrigin| {
        a.affinities
            .iter()
            .any(|h| h.basis == AffinityBasis::TransportSource)
    };
    assert!(!transport(&report.addresses[0]));
    assert!(transport(&report.addresses[1]));
    for r in &mut s.relationships {
        r.attributes.remove("source_ip");
    }
    assert!(!attribute_addresses(&s).addresses.iter().any(transport));
    let unresolved = reconstruct(
        &[Source::new(
            "x",
            config.replace("source 192.0.2.2", "source Gi1"),
        )],
        &[],
    );
    assert!(
        !attribute_addresses(&unresolved)
            .addresses
            .iter()
            .any(transport)
    );
}

#[test]
fn policy_on_overlapping_local_vrfs_does_not_pick_a_winner() {
    let config = "hostname x\ninterface Vlan1\n vrf forwarding A\n ip address 10.0.0.1/24\n!\ninterface Vlan2\n vrf forwarding B\n ip address 10.0.0.1/24\n!\ninterface Ethernet1\n ip address 192.0.2.2/31\n crypto map vpn\n!\ncrypto map vpn 10 ipsec-isakmp\n set peer 192.0.2.3\n match address 101\n!\naccess-list 101 permit ip 10.0.0.0 0.0.0.255 10.1.0.0 0.0.0.255\n";
    let report = attribute_addresses(&reconstruct(&[Source::new("x", config)], &[]));
    let copies = report
        .addresses
        .iter()
        .filter(|a| a.ip.to_string() == "10.0.0.1")
        .collect::<Vec<_>>();
    assert_eq!(copies.len(), 2);
    assert_ne!(copies[0].routing_instance, copies[1].routing_instance);
    assert_ne!(copies[0].lan, copies[1].lan);
    for a in copies {
        assert_eq!(a.affinities.len(), 1);
        assert_eq!(a.affinities[0].status, Status::Ambiguous);
    }
}
