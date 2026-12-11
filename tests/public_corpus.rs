//! Optional independent lab benchmark. No repository access is used by the library.
use std::{collections::BTreeSet, env, path::Path, process::Command};
use topology_mapper_engine::{
    Endpoint, RelationshipKind, Snapshot, Source, batfish_layer1, physical_port_key, reconstruct,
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
const EXPANSION: &[&str] = &[
    "iosxr_bgp_med_empty_as_path",
    "nxos_n9kv_ebgp",
    "sros_ibgp",
    "sros_isis",
    "sros_ospf_multiarea",
    "sros_static",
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

pub(crate) fn project_endpoint(
    snapshot: &Snapshot,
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
    let device = &snapshot.devices[device];
    let iface = &device.interfaces[interface];
    if let Some(port) = iface.attributes.get("physical_port") {
        return Some((
            device.name.to_ascii_lowercase(),
            physical_port_key(&port.value),
        ));
    }
    if logical.iter().any(|prefix| interface.starts_with(prefix)) {
        return None;
    }
    Some((
        device.name.to_ascii_lowercase(),
        physical_port_key(base_port(interface)),
    ))
}

type Cable = [(String, String); 2];

fn cable(mut pair: Cable) -> Cable {
    pair.sort();
    pair
}

fn predictions(snapshot: &Snapshot) -> BTreeSet<Cable> {
    snapshot
        .relationships
        .iter()
        .filter(|link| link.kind == RelationshipKind::RoutedAdjacency)
        .filter_map(|link| {
            Some(cable([
                project_endpoint(snapshot, &link.a)?,
                project_endpoint(snapshot, &link.b)?,
            ]))
        })
        .collect()
}

fn report(
    name: &str,
    predicted: &BTreeSet<Cable>,
    truth: &BTreeSet<Cable>,
) -> (usize, usize, usize) {
    let missed: Vec<_> = truth.difference(predicted).collect();
    let unmatched: Vec<_> = predicted.difference(truth).collect();
    let counts = (
        predicted.intersection(truth).count(),
        unmatched.len(),
        missed.len(),
    );
    println!(
        "{name}: matched {}, unmatched {}, missed {}",
        counts.0, counts.1, counts.2
    );
    for pair in unmatched {
        println!("  unmatched: {pair:?}");
    }
    for pair in missed {
        println!("  missed:    {pair:?}");
    }
    counts
}

#[test]
#[ignore = "requires an offline local Git object store named by TOPOLOGY_LAB_REPO"]
fn public_cabling_proxy() {
    score_labs(CASES);
}

#[test]
#[ignore = "requires an offline local Git object store named by TOPOLOGY_LAB_REPO"]
fn public_expansion_split() {
    score_labs(EXPANSION);
}

fn score_labs(cases: &[&str]) {
    let root = env::var_os("TOPOLOGY_LAB_REPO").expect("set TOPOLOGY_LAB_REPO");
    let repo = Path::new(&root);
    let (mut tp, mut fp, mut missed) = (0, 0, 0);
    for name in cases {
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
                cable([wire.a, wire.b].map(|port| {
                    (
                        port.device.to_ascii_lowercase(),
                        physical_port_key(base_port(&port.interface)),
                    )
                }))
            })
            .collect();
        let snapshot = reconstruct(&sources, &[]);
        let current = report(name, &predictions(&snapshot), &truth);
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

#[test]
#[ignore = "requires a local Nokia SR OS reference lab Git repository"]
fn nokia_reference_backbone() {
    const NOKIA: &str = "bd0ef5b6ed3965fe239d6b9b253bdd43688a3062";
    let root = env::var_os("TOPOLOGY_NOKIA_REPO").expect("set TOPOLOGY_NOKIA_REPO");
    let repo = Path::new(&root);
    let nodes = ["p1", "p2", "pe1", "pe2", "pe3", "pe4"];
    let sources: Vec<_> = nodes
        .into_iter()
        .map(|name| {
            let file = format!("{NOKIA}:service_config_qrg/configs/{name}-startup.partial.txt");
            Source::new(format!("{name}.cfg"), git(repo, &["show", &file]))
        })
        .collect();
    let manifest = git(
        repo,
        &[
            "show",
            &format!("{NOKIA}:service_config_qrg/sros-services.clab.yml"),
        ],
    );
    // The pinned file uses inline lists. Use them only as evaluator truth.
    let truth: BTreeSet<_> = manifest
        .lines()
        .filter_map(|line| {
            let list = line
                .trim()
                .strip_prefix("- endpoints: [")?
                .strip_suffix(']')?;
            let (a, b) = list.split_once(',')?;
            let (a, a_port) = a.trim().split_once(':')?;
            let (b, b_port) = b.trim().split_once(':')?;
            (nodes.contains(&a) && nodes.contains(&b))
                .then(|| cable([(a.into(), a_port.into()), (b.into(), b_port.into())]))
        })
        .collect();
    assert_eq!(truth.len(), 8);
    let snapshot = reconstruct(&sources, &[]);
    assert_eq!(snapshot.devices.len(), 6);
    let predicted = predictions(&snapshot);
    report("Nokia P/PE backbone", &predicted, &truth);
    assert_eq!(predicted, truth);
}

#[test]
#[ignore = "requires a local lab-validation Git object store"]
fn operational_protocol_cross_checks() {
    let root = env::var_os("TOPOLOGY_LAB_REPO").expect("set TOPOLOGY_LAB_REPO");
    let repo = Path::new(&root);
    let lab = |case: &str, path: &str| {
        git(
            repo,
            &["show", &format!("{REVISION}:snapshots/{case}/{path}")],
        )
    };
    let case = "cumulusfrr_ospf_unnumbered";
    let sources = ["r1", "r2"]
        .map(|name| Source::new(name, lab(case, &format!("configs/{name}/{name}.cfg"))));
    let wire = Source::new("wire.json", lab(case, "batfish/layer1_topology.json"));
    let snapshot = reconstruct(&sources, &batfish_layer1(&wire).unwrap());
    let ospf: Vec<_> = snapshot
        .relationships
        .iter()
        .filter(|r| r.kind == RelationshipKind::OspfAdjacency)
        .collect();
    assert_eq!(ospf.len(), 1);
    let predicted = [&ospf[0].a, &ospf[0].b].map(|end| project_endpoint(&snapshot, end).unwrap());
    let full = ["r1", "r2"].map(|node| {
        let trace: serde_json::Value = serde_json::from_str(&lab(
            case,
            &format!("show/{node}/vtysh_-c_'show_ip_ospf_neighbor_all_json'.txt"),
        ))
        .unwrap();
        let mut full = trace
            .as_object()
            .unwrap()
            .values()
            .flat_map(|neighbors| neighbors.as_array().unwrap())
            .filter(|entry| {
                entry["state"]
                    .as_str()
                    .is_some_and(|state| state.starts_with("Full"))
            });
        let name = full.next().unwrap()["ifaceName"]
            .as_str()
            .unwrap()
            .split(':')
            .next()
            .unwrap();
        assert!(full.next().is_none());
        (node.to_owned(), name.to_owned())
    });
    assert_eq!(cable(predicted), cable(full));

    let case = "sros_vprn_bgp";
    let sources = ["pe1", "pe2"]
        .map(|node| Source::new(node, lab(case, &format!("configs/{node}/{node}.cfg"))));
    let snapshot = reconstruct(&sources, &[]);
    let sessions: Vec<_> = snapshot
        .relationships
        .iter()
        .filter(|r| r.kind == RelationshipKind::BgpSession)
        .collect();
    assert_eq!(sessions.len(), 1);
    for end in [&sessions[0].a, &sessions[0].b] {
        let Endpoint::Interface { device, interface } = end else {
            panic!("expected BGP interface")
        };
        let trace: serde_json::Value = serde_json::from_str(&lab(
            case,
            &format!("show/{device}/info_json_state_router_Base_bgp_neighbor.txt"),
        ))
        .unwrap();
        let stats = &trace["nokia-state:neighbor"][0]["statistics"];
        assert_eq!(stats["session-state"], "Established");
        let ip: std::net::IpAddr = stats["operational-local-address"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            snapshot.devices[device].interfaces[interface]
                .addresses
                .iter()
                .any(|addr| addr.ip == ip)
        );
    }
}
