use topology_mapper_engine::*;

fn source(name: &str, lines: &str) -> Source {
    Source::new(format!("{name}.cfg"), format!("hostname {name}\n{lines}"))
}

fn relationships(snapshot: &Snapshot, kind: RelationshipKind) -> Vec<&Relationship> {
    snapshot
        .relationships
        .iter()
        .filter(|r| r.kind == kind)
        .collect()
}

#[test]
fn generated_mixed_vendor_ring_matches_ground_truth() {
    for size in [8, 19, 48] {
        let mut configs = Vec::new();
        let mut expected = std::collections::BTreeSet::new();
        for id in 0..size {
            let left = (id + size - 1) % size;
            let right = (id + 1) % size;
            expected.insert(
                [left, id]
                    .map(|id| format!("r{id}.cfg"))
                    .into_iter()
                    .collect::<std::collections::BTreeSet<_>>(),
            );
            let name = format!("r{id}");
            let configuration = if id % 2 == 0 {
                format!(
                    "set system host-name {name}\nset interfaces ge-0/0/0 unit 0 family inet address 10.0.{left}.1/31\nset interfaces ge-0/0/1 unit 0 family inet address 10.0.{id}.0/31\n"
                )
            } else {
                format!(
                    "hostname {name}\ninterface Ethernet1\n description wrong-r{right}\n ip address 10.0.{left}.1 255.255.255.254\n!\ninterface Ethernet2\n ip address 10.0.{id}.0/31\n"
                )
            };
            configs.push(Source::new(format!("{name}.cfg"), configuration));
        }
        let snapshot = reconstruct(&configs, &[]);
        let output = relationships(&snapshot, RelationshipKind::RoutedAdjacency);
        assert_eq!(output.len(), size);
        for link in output {
            let (Endpoint::Interface { device: a, .. }, Endpoint::Interface { device: b, .. }) =
                (&link.a, &link.b)
            else {
                panic!("Expected two inventory interfaces");
            };
            assert!(expected.remove(&[a.clone(), b.clone()].into_iter().collect()));
            assert_eq!(link.status, Status::Candidate);
            assert!(
                link.references
                    .iter()
                    .all(|reference| reference.line.is_some())
            );
        }
        assert!(expected.is_empty());
        assert!(relationships(&snapshot, RelationshipKind::Physical).is_empty());
        assert_eq!(
            components(
                &snapshot,
                RelationshipKind::RoutedAdjacency,
                &[Status::Candidate]
            )
            .len(),
            size
        );
        configs.reverse();
        let reverse = reconstruct(&configs, &[]);
        assert_eq!(
            serde_json::to_vec(&snapshot).unwrap(),
            serde_json::to_vec(&reverse).unwrap()
        );
    }
}

#[test]
fn imported_wire_resolves_overlapping_prefixes_and_has_provenance() {
    let configs = [("a", 1), ("b", 2), ("c", 1), ("d", 2)].map(|(name, ip)| {
        source(
            name,
            &format!("interface Gi1\n ip address 192.0.2.{ip}/30\n"),
        )
    });
    let baseline = reconstruct(&configs, &[]);
    assert!(relationships(&baseline, RelationshipKind::RoutedAdjacency).is_empty());
    assert!(
        baseline
            .diagnostics
            .iter()
            .any(|d| d.code == "ambiguous_prefix")
    );
    let layer1 = Source::new(
        "test-cables.json",
        r#"{"edges":[
        {"node1":{"hostname":"a","interfaceName":"GigabitEthernet1"},"node2":{"hostname":"b","interfaceName":"Gi1"}},
        {"node1":{"hostname":"d","interfaceName":"Gi1"},"node2":{"hostname":"c","interfaceName":"Gi1"}}
    ]}"#,
    );
    let reconstructed = reconstruct(&configs, &batfish_layer1(&layer1).unwrap());
    let routes = relationships(&reconstructed, RelationshipKind::RoutedAdjacency);
    assert_eq!(routes.len(), 2);
    assert!(routes.iter().all(|r| r.status == Status::Inferred
        && r.references.iter().any(|r| {
            r.pointer
                .as_deref()
                .is_some_and(|p| p.starts_with("/edges/"))
        })));
}

#[test]
fn reciprocal_bgp_and_nested_tunnels_keep_configured_and_candidate_status_separate() {
    let configs = [(1, 2), (2, 1)].map(|(local, remote)| {
        source(&format!("r{local}"), &format!(
            "interface Loopback0\n ip address 10.1.0.{local}/32\n!\n\
             interface Tunnel10\n ip address 10.2.0.{local}/30\n tunnel source Loopback0\n tunnel destination 10.1.0.{remote}\n!\n\
             interface Tunnel20\n ip address 10.3.0.{local}/30\n tunnel source Tunnel10\n tunnel destination 10.2.0.{remote}\n!\n\
             router bgp 6500{local}\n neighbor 10.1.0.{remote} remote-as 6500{remote}\n neighbor 10.1.0.{remote} update-source Loopback0\n"
        ))
    });
    let snapshot = reconstruct(&configs, &[]);
    assert_eq!(
        relationships(&snapshot, RelationshipKind::BgpSession).len(),
        1
    );
    assert_eq!(relationships(&snapshot, RelationshipKind::Tunnel).len(), 2);
    assert!(
        relationships(&snapshot, RelationshipKind::Tunnel)
            .iter()
            .all(|e| e.status == Status::Candidate)
    );
    assert_eq!(
        relationships(&snapshot, RelationshipKind::TunnelSource).len(),
        4
    );
    assert!(
        relationships(&snapshot, RelationshipKind::TunnelSource)
            .iter()
            .all(|e| e.status == Status::Configured && e.directed)
    );
    let incomplete = reconstruct(&configs[..1], &[]);
    assert_eq!(
        relationships(&incomplete, RelationshipKind::BgpPeerReference)[0].status,
        Status::Unresolved
    );
}

#[test]
fn progress_callback_is_synchronous_and_contains_counts() {
    let mut events = Vec::new();
    let snapshot = reconstruct_with(
        &[source("a", "interface Eth1\n")],
        &[],
        &BuiltinAdapters,
        |e| events.push(e),
    );
    assert_eq!(snapshot.devices.len(), 1);
    assert_eq!(
        events,
        [
            Event::SourceParsed {
                completed: 1,
                total: 1
            },
            Event::InventoryReady { devices: 1 },
            Event::Complete {
                relationships: 0,
                diagnostics: 0
            },
        ]
    );
}
