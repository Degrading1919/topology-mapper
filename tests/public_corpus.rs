//! Optional independent lab benchmark. No repository access is used by the library.
use std::{collections::BTreeSet, env, path::Path, process::Command};
use topology_mapper_engine::{
    Endpoint, RelationshipKind, Source, batfish_layer1, interface_key, reconstruct,
};

const REVISION: &str = "2c2f43024f643cf8ec4ffd661baf21c319272afd";
const CASES: &[&str] = &[
    "cumulusfrr_ospf_unnumbered",
    "eos_bgp_agg_vrf",
    "eos_ibgp_local_preference",
    "frr_bgp_remove_private_as_replace_as",
    "frr_ospf_max_metric_stub_links",
    "iosxe_csr_ebgp",
    "junos_bgp_disable_linklocal_addr",
    "junos_ospf_topology_metric",
    "junos_bgp_med_best_path",
    "nxos_bgp_med_best_path",
    "nxos_ospf_max_metric_router_lsa",
    "sros_bgp_policy",
];

fn git(repo: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_start_matches('\u{feff}')
        .to_owned()
}

fn base_port(value: &str) -> &str {
    value
        .rsplit_once('.')
        .filter(|(_, unit)| unit.chars().all(|c| c.is_ascii_digit()))
        .map_or(value, |(base, _)| base)
}

fn project_endpoint(
    snapshot: &topology_mapper_engine::Snapshot,
    endpoint: &Endpoint,
) -> Option<(String, String)> {
    let Endpoint::Interface { device, interface } = endpoint else {
        return None;
    };
    let logical = [
        "vlan",
        "irb",
        "bdi",
        "bvi",
        "port-channel",
        "bundle-ether",
        "ae",
        "vxlan",
        "nve",
        "tunnel",
        "gre",
        "gr-",
        "ip-",
        "st0",
        "loopback",
    ];
    if logical.iter().any(|prefix| interface.starts_with(prefix)) {
        return None;
    }
    Some((
        snapshot.devices[device].name.to_ascii_lowercase(),
        base_port(interface).into(),
    ))
}

#[test]
#[ignore = "requires an offline local Git object store named by TOPOLOGY_LAB_REPO"]
fn public_cabling_proxy() {
    let root = env::var_os("TOPOLOGY_LAB_REPO").expect("set TOPOLOGY_LAB_REPO");
    let repo = Path::new(&root);
    let (mut tp, mut fp, mut missed) = (0, 0, 0);
    for name in CASES {
        let path = format!("snapshots/{name}");
        let names = git(
            repo,
            &[
                "ls-tree",
                "-r",
                "--name-only",
                REVISION,
                &format!("{path}/configs"),
            ],
        );
        let sources: Vec<_> = names
            .lines()
            .map(|file| {
                let id = file.split_once("/configs/").unwrap().1;
                Source::new(id, git(repo, &["show", &format!("{REVISION}:{file}")]))
            })
            .collect();
        let evidence = Source::new(
            "held-out-layer1.json",
            git(
                repo,
                &[
                    "show",
                    &format!("{REVISION}:{path}/batfish/layer1_topology.json"),
                ],
            ),
        );
        let truth: BTreeSet<_> = batfish_layer1(&evidence)
            .unwrap()
            .into_iter()
            .map(|wire| {
                let mut pair = [wire.a, wire.b].map(|port| {
                    (
                        port.device.to_ascii_lowercase(),
                        base_port(&interface_key(&port.interface)).to_owned(),
                    )
                });
                pair.sort();
                pair
            })
            .collect();
        let snapshot = reconstruct(&sources, &[]);
        let predicted: BTreeSet<_> = snapshot
            .relationships
            .iter()
            .filter_map(|link| {
                if link.kind != RelationshipKind::RoutedAdjacency {
                    return None;
                }
                let mut pair = [
                    project_endpoint(&snapshot, &link.a)?,
                    project_endpoint(&snapshot, &link.b)?,
                ];
                pair.sort();
                Some(pair)
            })
            .collect();
        let current = (
            predicted.intersection(&truth).count(),
            predicted.difference(&truth).count(),
            truth.difference(&predicted).count(),
        );
        println!(
            "{name}: matched {}, unmatched {}, missed {}",
            current.0, current.1, current.2
        );
        tp += current.0;
        fp += current.1;
        missed += current.2;
    }
    assert!(
        tp > 0,
        "No wire matches. Check that the benchmark reached the engine."
    );
    println!("Totals: matched {tp}, unmatched {fp}, missed {missed}");
}
