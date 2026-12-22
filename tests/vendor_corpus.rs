//! The two expected topologies were transcribed from the independent
//! lab diagrams. The engine receives config files only.
use std::{collections::BTreeSet, env, process::Command};
use topology_mapper_engine::{Endpoint, RelationshipKind as Kind, Source, reconstruct};

fn score(lab: &str, files: &[(&str, &str)], kind: Kind, expected: &[&str]) {
    let root = env::var_os("TOPOLOGY_LAB_REPO").expect("set TOPOLOGY_LAB_REPO");
    let sources = files
        .iter()
        .map(|(id, f)| {
            let path = format!(
                "2c2f43024f643cf8ec4ffd661baf21c319272afd:snapshots/{lab}/configs/{id}/{f}"
            );
            let result = Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["show", &path])
                .output()
                .unwrap();
            assert!(result.status.success());
            Source::new(*id, String::from_utf8(result.stdout).unwrap())
        })
        .collect::<Vec<_>>();
    let snapshot = reconstruct(&sources, &[]);
    assert_eq!(snapshot.devices.len(), files.len());
    let end = |e: &Endpoint| {
        let Endpoint::Interface { device, interface } = e else {
            panic!("expected interface")
        };
        format!("{device}:{interface}")
    };
    let actual = snapshot
        .relationships
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| {
            let mut pair = [end(&r.a), end(&r.b)];
            pair.sort();
            pair.join(" ")
        })
        .collect::<BTreeSet<_>>();
    let truth = expected
        .iter()
        .map(|s| s.to_string())
        .collect::<BTreeSet<_>>();
    println!(
        "{lab} {kind:?} matched {}, extra {}, missed {}",
        actual.intersection(&truth).count(),
        actual.difference(&truth).count(),
        truth.difference(&actual).count()
    );
    assert_eq!(actual, truth);
}
#[test]
#[ignore = "requires the pinned offline lab-validation corpus"]
fn panos_documented_bgp_peers() {
    score(
        "panos_ebgp_loop_prevention",
        &[
            ("d1", "show.txt"),
            ("d2", "show.txt"),
            ("d3", "show.txt"),
            ("d4", "show.txt"),
            ("d5", "show.txt"),
        ],
        Kind::BgpSession,
        &[
            "d1:ethernet1/1 d2:ethernet1/1",
            "d2:ethernet1/2 d3:ethernet1/1",
            "d2:ethernet1/3 d4:ethernet1/1",
            "d2:ethernet1/4 d5:ethernet1/1",
        ],
    );
}
#[test]
#[ignore = "requires the pinned offline lab-validation corpus"]
fn fortios_iosxe_documented_routed_ports() {
    score(
        "fortios_first_basic",
        &[
            ("d1_inside", "show_running-config.txt"),
            ("d2_fw", "show.txt"),
            ("d3_outside", "show_running-config.txt"),
        ],
        Kind::RoutedAdjacency,
        &[
            "d1_inside:gigabitethernet1 d2_fw:port2",
            "d2_fw:port3 d3_outside:gigabitethernet1",
        ],
    );
}
