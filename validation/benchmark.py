"""Score generated ground truth and pinned Batfish lab-validation snapshots."""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import subprocess
from time import perf_counter

from topology_mapper import Graph, Source, batfish_layer1, reconstruct
from topology_mapper.model import interface_key
from .generated import Link, enterprise, generate


REVISION = "2c2f43024f643cf8ec4ffd661baf21c319272afd"
DEVELOPMENT_CASES = (
    "cisco_xr_ios_vpnv4", "eos_bgp_agg_mixed_prefixlen", "eos_evpn_l3_design_guide",
    "frr_bgp_graceful_shutdown", "ios_add_path", "junos_bgp_socket_buffers", "junos_ospf_overload",
    "nxos_isis", "nxos_l3_vlan_no_active_member", "sros_isis",
    "aoscx_static", "eos_ceos_bgp_unnumbered",
)
HOLDOUT_CASES = (
    "cumulusfrr_ospf_unnumbered", "eos_bgp_agg_vrf", "eos_ibgp_local_preference",
    "frr_bgp_remove_private_as_replace_as", "frr_ospf_max_metric_stub_links",
    "iosxe_csr_ebgp", "junos_bgp_disable_linklocal_addr", "junos_ospf_topology_metric",
    "junos_bgp_med_best_path", "nxos_bgp_med_best_path", "nxos_ospf_max_metric_router_lsa",
    "sros_bgp_policy",
)
SEEDS = (91, 193, 307, 409, 521, 631, 743, 857)


@dataclass
class Counts:
    tp: int = 0
    fp: int = 0
    fn: int = 0

    def add(self, predictions: set[Link], truth: set[Link]) -> None:
        self.tp += len(predictions & truth)
        self.fp += len(predictions - truth)
        self.fn += len(truth - predictions)

    def result(self) -> dict:
        return {
            **asdict(self),
            "precision": self.tp / (self.tp + self.fp) if self.tp + self.fp else None,
            "recall": self.tp / (self.tp + self.fn) if self.tp + self.fn else None,
            "f1": (2 * self.tp / (2 * self.tp + self.fp + self.fn)
                   if self.tp + self.fp + self.fn else None),
        }


def endpoints(graph: Graph, kind: str, *, wire_projection: bool = False) -> set[Link]:
    links = set()
    for edge in graph.edges:
        if edge.kind != kind:
            continue
        ends = []
        for node_id in (edge.a, edge.b):
            node = graph.nodes[node_id]
            device = graph.nodes[node.data["device"]]
            port = node.data.get("canonical_name", interface_key(node.label))
            if wire_projection:
                if port.startswith(("vlan", "irb", "bdi", "bvi", "port-channel", "bundle-ether", "ae",
                                    "vxlan", "nve", "tunnel", "gre", "gr-", "ip-", "st0", "loopback")):
                    break
                port = _wire(port)
            ends.append((device.label.casefold(), port))
        if len(ends) == 2:
            links.add(frozenset(ends))
    return links


def _wire(port: str) -> str:
    return port.rpartition(".")[0] if port.rpartition(".")[2].isdecimal() else port


def generated() -> dict:
    reports = {}
    for label, missing, reuse in (("clean", 0, False), ("reused-and-missing", 4, True)):
        routed, bgp = Counts(), Counts()
        elapsed = 0.0
        for seed in SEEDS:
            scenario = generate(seed, missing=missing, reuse=reuse)
            begin = perf_counter()
            graph = reconstruct(scenario.sources)
            elapsed += perf_counter() - begin
            for count, kind, truth in ((routed, "routed-adjacency", scenario.routed),
                                       (bgp, "bgp-session", scenario.bgp)):
                count.add(endpoints(graph, kind), {
                    frozenset((device, interface_key(port)) for device, port in link) for link in truth
                })
        reports[label] = {"routed": routed.result(), "bgp": bgp.result(), "reconstruction_seconds": round(elapsed, 4)}
    scores = {}
    for seed in SEEDS:
        scenario = enterprise(seed)
        graph = reconstruct(scenario.sources, scenario.observations)
        for kind, truth in scenario.truth.items():
            scores.setdefault(kind, Counts()).add(endpoints(graph, kind), _canonical(truth))
    reports["enterprise-with-wire-evidence"] = {kind: score.result() for kind, score in scores.items()}
    return reports


def _canonical(links: set[Link]) -> set[Link]:
    return {frozenset((device, interface_key(port)) for device, port in link) for link in links}


def scale() -> dict:
    scenario = generate(1301, devices=1000, reuse=False)
    begin = perf_counter()
    graph = reconstruct(scenario.sources)
    elapsed = perf_counter() - begin
    counts = Counts()
    counts.add(endpoints(graph, "routed-adjacency"), _canonical(scenario.routed))
    return {"devices": len(scenario.sources), "node_count": len(graph.nodes), "edge_count": len(graph.edges),
            "reconstruction_seconds": round(elapsed, 4), "routed": counts.result()}


def _git(repo: Path, *args: str) -> str:
    return subprocess.check_output(["git", "-C", str(repo), *args]).decode("utf-8-sig")


def public(repo: Path, cases: tuple[str, ...]) -> dict:
    rows = {}
    total = Counts()
    total_inventory = 0
    for case in cases:
        path = f"snapshots/{case}"
        # Read from Git objects because some capture paths contain "|" on Unix.
        names = _git(repo, "ls-tree", "-r", "--name-only", REVISION, f"{path}/configs").splitlines()
        configs = [Source(name.split("/configs/", 1)[1], _git(repo, "show", f"{REVISION}:{name}")) for name in names]
        evidence = Source("held-out-layer1.json", _git(repo, "show", f"{REVISION}:{path}/batfish/layer1_topology.json"))
        observed = batfish_layer1(evidence)
        truth = {frozenset(((o.a.device.casefold(), _wire(interface_key(o.a.interface))),
                            (o.b.device.casefold(), _wire(interface_key(o.b.interface))))) for o in observed}
        graph = reconstruct(configs)
        predictions = endpoints(graph, "routed-adjacency", wire_projection=True)
        inventory = {
            (graph.nodes[n.data["device"]].label.casefold(), _wire(n.data["canonical_name"]))
            for n in graph.nodes.values() if n.kind == "interface" and n.data["configured"]
        }
        covered = sum(link.issubset(inventory) for link in truth)
        counts = Counts()
        counts.add(predictions, truth)
        total.add(predictions, truth)
        total_inventory += covered
        rows[case] = {"configs": len(configs), "devices": sum(n.kind == "device" for n in graph.nodes.values()),
                      "truth_links_with_both_ports_in_inventory": covered, **counts.result()}
    return {"revision": REVISION, "cases": rows, "micro": total.result(),
            "truth_links_with_both_ports_in_inventory": total_inventory}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public-repo", type=Path, help="Local lab-validation Git repository")
    parser.add_argument("--split", choices=("development", "holdout"), default="holdout")
    parser.add_argument("--scale", action="store_true", help="Include a generated 1,000-device reconstruction")
    args = parser.parse_args()
    result = {"generated": generated()}
    if args.scale:
        result["scale"] = scale()
    if args.public_repo:
        cases = HOLDOUT_CASES if args.split == "holdout" else DEVELOPMENT_CASES
        result["public_wire_projection"] = public(args.public_repo, cases)
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
