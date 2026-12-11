"""Run against the generated file, the same one that is transferred."""

import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "dist"))
import topology_mapper_portable as app


def mesh(labels):
    configs = {key: f"""hostname repeated
interface Vlan10
 vrf forwarding CUSTOMER
 ip address 192.168.10.1/24
!
interface Loopback0
 ip address 203.0.113.{index}/32
!
""" for index,key in enumerate(labels,1)}
    for index,a in enumerate(labels,1):
        for j,b in enumerate(labels,1):
            if j <= index:
                continue
            base = index*100+j*10
            for node,local,remote,ip,peer in ((a,index,j,1,2),(b,j,index,2,1)):
                for depth in range(3):
                    parent = f"Tunnel{base+depth-1}" if depth else "Loopback0"
                    target = f"172.{15+depth}.0.{peer}" if depth else f"203.0.113.{remote}"
                    configs[node] += f"""interface Tunnel{base+depth}
 ip address 172.{16+depth}.0.{ip}/30
 tunnel source {parent}
 tunnel destination {target}
!
"""
    return [app.Source(key,value) for key,value in configs.items()]


class PortableTests(unittest.TestCase):
    def test_overlapping_lans_and_nested_mesh(self):
        sources=mesh(["a","b","c","d"])
        for selected, expected in ((sources,18),(sources[:3],9)):
            graph=app.reconstruct_portable(selected)
            self.assertEqual(len([e for e in graph.edges if e.kind=="tunnel"]),expected)
            self.assertEqual(len([n for n in graph.nodes.values() if n.kind=="lan-attachment"
                                  and n.label=="192.168.10.0/24"]),len(selected))
            self.assertFalse(any(e.kind=="routed-adjacency" for e in graph.edges))
            self.assertTrue(all(e.data["actual_inter_lan_reachability"]=="unknown"
                                for e in graph.edges if e.kind=="tunnel"))

    def test_project_export_and_positions(self):
        document=app.new_project()
        graph=app.reconstruct_portable(mesh(["a","b"]))
        app.import_graph(document,graph.to_dict())
        for algo in ("Grid","Hierarchy","Circle"):
            positions=app.layout_positions(document["nodes"],document["edges"].values(),algo)
            self.assertEqual(set(positions),set(document["nodes"]))
        document["views"][0]["positions"]=positions
        self.assertTrue(list(app.scene(document,document["views"][0])))
        with TemporaryDirectory() as folder:
            path=Path(folder)
            app.save_project(path/"project.json",document)
            self.assertEqual(app.read_project(path/"project.json"),json.loads(json.dumps(document)))
            app.export_svg(path/"map.svg",document,document["views"][0],"Segoe UI")
            self.assertTrue(ET.parse(path/"map.svg").getroot().tag.endswith("svg"))
            app.export_csv(path/"edges.csv",document)
            self.assertIn("Evidence",(path/"edges.csv").read_text())

    def test_junos_bound_vpn_without_nat(self):
        a=app.Source("a.cfg","""hostname a
interface Gi1
 ip address 203.0.113.10/27
!
interface Tunnel10
 ip address 10.99.0.1/30
 tunnel source Gi1
 tunnel destination 203.0.113.20
 tunnel mode ipsec ipv4
!
""")
        b=app.Source("b.set","""set system host-name b
set interfaces ge-0/0/0 unit 0 family inet address 203.0.113.20/27
set interfaces st0 unit 22 family inet address 10.99.0.2/30
set security ike gateway x address 203.0.113.10
set security ike gateway x external-interface ge-0/0/0.0
set security ipsec vpn independent-name ike gateway x
set security ipsec vpn independent-name bind-interface st0.22
""")
        edges=[e for e in app.reconstruct_portable([a,b]).edges if e.kind=="tunnel"]
        self.assertEqual(len(edges),1)
        self.assertEqual(edges[0].data["mode"],"ipsec")


if __name__=="__main__":
    unittest.main()
