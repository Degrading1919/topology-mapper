import json
import unittest

from topology_mapper import Observation, Port, Ref, Source, batfish_layer1, openconfig_lldp, reconstruct
from validation.benchmark import endpoints, generated
from validation.generated import generate


def cfg(name, *lines, site=""):
    return Source(f"{site}/{name}.cfg", f"hostname {name}\n" + "\n".join(lines), site=site)


def port(name, ip, *options):
    return (f"interface {name}", f" ip address {ip}", *(f" {option}" for option in options), "!")


class EngineTests(unittest.TestCase):
    def test_config_only_never_creates_physical_link(self):
        a = cfg("a", *port("Gi0/0", "10.2.0.1/30", "description to wrong neighbor"))
        b = cfg("b", *port("eth1", "10.2.0.2/30"))
        graph = reconstruct([a, b])
        routed, = (edge for edge in graph.edges if edge.kind == "routed-adjacency")
        self.assertEqual(routed.status, "candidate")
        self.assertEqual({(ref.source, ref.line) for ref in routed.refs}, {(a.name, 3), (b.name, 3)})
        self.assertFalse(any(edge.kind == "physical" for edge in graph.edges))

    def test_reused_prefix_is_ambiguous_and_wire_can_disambiguate(self):
        sources = [cfg(name, *port("Eth1", f"10.2.1.{i % 2 + 1}/30"))
                   for i, name in enumerate("abcd")]
        graph = reconstruct(sources)
        self.assertEqual(sum(e.kind == "routed-adjacency" for e in graph.edges), 0)
        self.assertIn("ambiguous-connected-prefix", {d.code for d in graph.diagnostics})
        wires = [Observation(Port(a, "Ethernet1"), Port(b, "Ethernet1"), Ref("switch-export", i))
                 for i, (a, b) in enumerate(("ab", "cd"), 1)]
        graph = reconstruct(sources[::-1], wires)
        self.assertEqual(sum(e.kind == "routed-adjacency" and e.status == "inferred" for e in graph.edges), 2)
        self.assertEqual(sum(e.kind == "physical" and e.status == "observed" for e in graph.edges), 2)
        self.assertEqual(graph.to_json(), reconstruct(sources, wires[::-1]).to_json())

    def test_scope_isolate_prefixes_and_large_lan_has_members_not_clique(self):
        sources = [cfg("a", *port("eth1", "10.2.0.1/31"), site="A"),
                   cfg("a", *port("eth1", "10.2.0.0/31"), site="B")]
        for i in range(1, 5):
            sources.append(cfg(f"lan{i}", *port("eth1", f"10.3.0.{i}/24")))
        graph = reconstruct(sources)
        self.assertEqual(sum(e.kind == "prefix-membership" for e in graph.edges), 4)
        self.assertFalse(endpoints(graph, "routed-adjacency"))

    def test_observed_wire_can_join_distinct_vrf_names_and_vlan_ids(self):
        sources = [cfg("a", *port("GigabitEthernet1", "10.2.0.1/30", "vrf forwarding BLUE"),
                       "interface Eth2", " switchport mode access", " switchport access vlan 10", "!"),
                   cfg("b", *port("Ethernet1", "10.2.0.2/30", "vrf forwarding CUST"),
                       "interface Eth2", " switchport mode access", " switchport access vlan 20", "!")]
        self.assertFalse(endpoints(reconstruct(sources), "routed-adjacency"))
        observations = [Observation(Port("a", a), Port("b", b), Ref("wire", i)) for i, (a, b) in
                        enumerate((("Gi1", "Eth1"), ("Eth2", "Eth2")), 1)]
        graph = reconstruct(sources, observations)
        self.assertEqual(len(endpoints(graph, "routed-adjacency")), 1)
        self.assertEqual(len(endpoints(graph, "l2-access-continuity")), 1)

    def test_admin_down_and_inactive_junos_and_banner(self):
        a = Source("a.conf", """system { host-name a; }
interfaces {
 ge-0/0/1 { disable; unit 0 { family inet { address 10.3.0.1/30; } } }
 inactive: ge-0/0/2 { unit 0 { family inet { address 192.0.2.1/30; } } }
}""")
        b = cfg("b", "banner motd ^C", "hostname impostor", "^C",
                *port("eth1", "10.3.0.2/30"), *port("eth2", "192.0.2.2/30"))
        graph = reconstruct([a, b])
        self.assertFalse(endpoints(graph, "routed-adjacency"))
        self.assertEqual({n.label for n in graph.nodes.values() if n.kind == "device"}, {"a", "b"})
        self.assertNotIn("ge-0/0/2", {n.label for n in graph.nodes.values()})

    def test_missing_and_ambiguous_bgp(self):
        a = cfg("a", *port("eth1", "10.3.0.1/30"), "router bgp 65001", " neighbor 10.3.0.2 remote-as 65002")
        b = cfg("b", *port("eth1", "10.3.0.2/30"), "router bgp 65002", " neighbor 10.3.0.1 remote-as 65001")
        c = cfg("c", *port("eth1", "10.3.0.2/30"), "router bgp 65002", " neighbor 10.3.0.1 remote-as 65001")
        self.assertEqual(len(endpoints(reconstruct([a, b]), "bgp-session")), 1)
        for sources, status in (([a], "unresolved"), ([a, b, c], "ambiguous")):
            graph = reconstruct(sources)
            self.assertFalse(endpoints(graph, "bgp-session"))
            self.assertIn(status, {e.status for e in graph.edges if e.kind == "bgp-peer-reference"})

    def test_reciprocal_bgp_supports_wide_prefix_candidate_without_wire(self):
        a = cfg("a", *port("eth1", "10.3.0.1/24"), "router bgp 65001", " neighbor 10.3.0.2 remote-as 65002")
        b = cfg("b", *port("eth1", "10.3.0.2/24"), "router bgp 65002", " neighbor 10.3.0.1 remote-as 65001")
        edge, = (e for e in reconstruct([a, b]).edges if e.kind == "routed-adjacency")
        self.assertEqual(edge.rule, "reciprocal-bgp-and-connected-prefix")
        self.assertEqual(edge.status, "candidate")

    def test_nested_tunnel_dependencies_and_route_target_direction(self):
        sources = []
        for name, local, remote in (("a", 1, 2), ("b", 2, 1)):
            sources.append(cfg(name, *port("Loopback0", f"10.0.0.{local}/32"),
                               *port("Tunnel10", f"10.2.0.{local}/30", "tunnel source Loopback0",
                                     f"tunnel destination 10.0.0.{remote}"),
                               *port("Tunnel20", f"10.4.0.{local}/30", "tunnel source Tunnel10",
                                     f"tunnel destination 10.2.0.{remote}"),
                               "vrf definition CUSTOMER", f" route-target {'export' if local == 1 else 'import'} 64512:42"))
        graph = reconstruct(sources)
        self.assertEqual(len(endpoints(graph, "tunnel")), 2)
        self.assertEqual(sum(e.kind == "tunnel-source-dependency" for e in graph.edges), 4)
        imports, = (e for e in graph.edges if e.kind == "route-target-import")
        exports, = (e for e in graph.edges if e.kind == "route-target-export")
        self.assertEqual(imports.a, exports.b)

    def test_ospf_network_selector_honors_passive_interface(self):
        a = cfg("a", *port("Ethernet1", "10.0.0.1/30"), "router ospf 1",
                " network 10.0.0.0 0.0.0.3 area 0", " passive-interface default", " no passive-interface Ethernet1")
        b = cfg("b", *port("Ethernet1", "10.0.0.2/30", "ip ospf 5 area 0.0.0.0"))
        self.assertEqual(len(endpoints(reconstruct([a, b]), "ospf-adjacency")), 1)
        self.assertFalse(endpoints(reconstruct([Source(a.name, a.text.rsplit("\n", 1)[0]), b]), "ospf-adjacency"))

    def test_batfish_evidence_retains_unknown_endpoints_and_pointer(self):
        layer1 = Source("layer1.json", json.dumps({"edges": [{
            "node1": {"hostname": "a", "interfaceName": "Gi1"},
            "node2": {"hostname": "missing", "interfaceName": "Eth1"},
        }]}))
        graph = reconstruct([cfg("a", *port("GigabitEthernet1", "10.3.0.1/30"))], batfish_layer1(layer1))
        edge, = (e for e in graph.edges if e.kind == "physical")
        self.assertEqual(edge.refs, (Ref(layer1.name, pointer="/edges/0"),))
        self.assertIn("unresolved-interface", {n.kind for n in graph.nodes.values()})
        with self.assertRaises(ValueError):
            batfish_layer1(Source("bad.json", '{"edges":[{}]}'))

    def test_openconfig_requires_named_remote_port(self):
        def neighbor(name, port_id, subtype):
            return {"state": {"system-name": name, "port-id": port_id, "port-id-type": subtype}}

        data = {"openconfig-lldp:lldp": {"interfaces": {"interface": [{
            "name": "eth1", "neighbors": {"neighbor": [
                neighbor("b", "Gi1", "openconfig-lldp-types:INTERFACE_NAME"),
                neighbor("c", "11:22:33:44:55:66", "MAC_ADDRESS"),
            ]},
        }]}}}
        evidence, = openconfig_lldp(Source("lldp.json", json.dumps(data)), "a")
        self.assertEqual((evidence.a, evidence.b), (Port("a", "eth1"), Port("b", "Gi1")))
        self.assertEqual(evidence.ref.pointer, "/openconfig-lldp:lldp/interfaces/interface/0/neighbors/neighbor/0/state")

    def test_generated_graph_deterministic_and_references_valid(self):
        scenario = generate(61)
        graph = reconstruct(scenario.sources)
        self.assertEqual(graph.to_json(), reconstruct(scenario.sources[::-1]).to_json())
        for edge in graph.edges:
            self.assertIn(edge.a, graph.nodes)
            self.assertIn(edge.b, graph.nodes)
            self.assertTrue(edge.refs)

    def test_generated_accuracy_regression(self):
        results = generated()
        for kind in ("routed", "bgp"):
            self.assertEqual(results["clean"][kind]["f1"], 1.0)
        noisy = results["reused-and-missing"]["routed"]
        self.assertEqual(noisy["fp"], 0)
        self.assertGreaterEqual(noisy["recall"], 0.91)
        for count in results["enterprise-with-wire-evidence"].values():
            self.assertEqual(count["f1"], 1.0)


if __name__ == "__main__":
    unittest.main()
