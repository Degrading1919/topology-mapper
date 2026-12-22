//! Diagram-to-configuration checks. See docs/curated-maps.md for the scope
//! of the two drawings and the separately obtained case study.
use std::{collections::BTreeSet, env, fs, path::PathBuf};
use topology_mapper_engine::{RelationshipKind, Source, analyze_wan, interface_key, reconstruct};

#[test]
fn reused_virtual_gateways_and_bundles_do_not_connect_sites() {
    let config = "hostname gw
interface VLAN 317
ip address 10.1.1.2/24
standby 10 ip 10.1.1.1
!
interface Vlan401
 ip address 10.1.2.2/24
 standby 10 ip 10.1.2.1
!
interface Gi1/0
channel-group 7 mode passive
interface Port-channel 7
switchport mode trunk";
    let snapshot = reconstruct(&[Source::new("a", config), Source::new("b", config)], &[]);
    assert_eq!(analyze_wan(&snapshot).lans.len(), 4);
    assert!(
        snapshot
            .relationships
            .iter()
            .all(|r| r.kind == RelationshipKind::PrefixMembership)
    );
    for device in snapshot.devices.values() {
        let ports = &device.interfaces;
        let svi = &ports["vlan317"];
        assert_eq!(svi.name, "VLAN 317");
        assert_eq!(svi.addresses.len(), 1);
        assert_eq!(svi.addresses[0].ip.to_string(), "10.1.1.2");
        let vip = &svi.attributes["hsrp_ipv4:10"];
        assert_eq!(vip.value, "10.1.1.1");
        assert_eq!(vip.reference.line, Some(4));
        assert_eq!(
            ports["vlan401"].attributes["hsrp_ipv4:10"].value,
            "10.1.2.1"
        );
        let member = &ports[&interface_key("Gi1/0")].attributes;
        assert_eq!(member["channel_group"].value, "7");
        assert_eq!(member["channel_mode"].value, "passive");
        assert_eq!(member["channel_group"].reference.line, Some(11));
        assert_eq!(ports[&interface_key("Po7")].name, "Port-channel 7");
    }
}

#[test]
fn flat_commands_end_at_boundaries_and_withdrawals_remove_local_facts() {
    let config = "interface Vlan 88
standby 2 ip 192.0.2.1
no standby 2 ip 192.0.2.1
exit
ip address 192.0.2.2/24
interface Ethernet4
channel-group 8 mode active
no channel-group 8
!
channel-group 9 mode on
interface Vlan 99
ip route 0.0.0.0 0.0.0.0 192.0.2.1
ip address 192.0.2.3/24";
    let snapshot = reconstruct(&[Source::new("s", config)], &[]);
    for id in ["vlan88", "ethernet4", "vlan99"] {
        let port = &snapshot.devices["s"].interfaces[id];
        assert!(port.addresses.is_empty());
        assert!(port.attributes.is_empty());
    }
}

#[test]
#[ignore = "requires local Packet Pushers case study excerpts"]
fn published_switch_labels_match_both_drawings() {
    let root = PathBuf::from(env::var_os("TOPOLOGY_MAP_CASE").expect("set TOPOLOGY_MAP_CASE"));
    let sources = [
        "asw1", "asw2", "asw3", "csw1", "csw2", "outsw1", "outsw2", "fw1", "fw2",
    ]
    .map(|id| {
        Source::new(
            id,
            fs::read_to_string(root.join(format!("{id}.txt"))).unwrap(),
        )
    });
    let snapshot = reconstruct(&sources, &[]);
    assert_eq!(snapshot.devices.len(), 9);
    for i in 1..=2 {
        let firewall = &snapshot.devices[&format!("fw{i}")];
        assert_eq!(firewall.platform, "screenos");
        let outside = &firewall.interfaces["ethernet0/1"];
        assert_eq!(outside.addresses.len(), 1);
        assert_eq!(outside.addresses[0].ip.to_string(), "10.0.0.1");
        assert_eq!(
            outside.attributes["manage_ip"].value,
            format!("10.0.0.{}", i + 1)
        );
        assert_eq!(
            firewall.interfaces["ethernet0/1.101"].attributes["dot1q"].value,
            "101"
        );
        assert_eq!(
            firewall.interfaces["ethernet0/2"].attributes["manage_ip"].value,
            format!("10.0.0.{}", i + 17)
        );
    }
    // Compare exact endpoint tuples, not just the number of addresses.
    let mut actual = BTreeSet::new();
    for (id, device) in &snapshot.devices {
        for (key, port) in &device.interfaces {
            if key.starts_with("vlan") && !id.starts_with("outsw") {
                for addr in &port.addresses {
                    actual.insert(format!("{id} {key} {}/{}", addr.ip, addr.prefix_len));
                }
                for (name, fact) in &port.attributes {
                    if name.starts_with("hsrp_ipv4:") {
                        actual.insert(format!("{id} {key} VIP {}", fact.value));
                    }
                }
            }
            if let Some(group) = port.attributes.get("channel_group") {
                actual.insert(format!("{id} {key} Po{}", group.value));
            }
        }
    }
    let mut expected = BTreeSet::new();
    for i in 1..=3 {
        expected.insert(format!("asw{i} vlan250 192.168.10.1{i}/25"));
    }
    for i in 1..=2 {
        for (vlan, base, first, prefix, vip) in [
            (200, "10.0.0", 29, 28, 28),
            (210, "192.168.0", 2, 25, 1),
            (220, "192.168.0", 130, 25, 129),
            (230, "192.168.1", 2, 25, 1),
            (240, "192.168.1", 130, 25, 129),
            (250, "192.168.10", 2, 25, 1),
        ] {
            expected.insert(format!(
                "csw{i} vlan{vlan} {base}.{}/{prefix}",
                first + i - 1
            ));
            expected.insert(format!("csw{i} vlan{vlan} VIP {base}.{vip}"));
        }
        for j in 0..2 {
            expected.insert(format!("csw{i} gigabitethernet0/{} Po1", 2 + j));
            expected.insert(format!("outsw{i} gigabitethernet1/{} Po1", 3 + j));
        }
    }
    assert_eq!(expected.len(), 35);
    assert_eq!(actual, expected);
    assert!(
        !snapshot
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Physical)
    );
}
