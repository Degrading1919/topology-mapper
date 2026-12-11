"""Conservative WAN relationships for the portable evidence graph."""

from collections import defaultdict
from dataclasses import replace
from ipaddress import ip_address, ip_interface

from topology_mapper.engine import Endpoint, Reconstruction, reconstruct, _scope_tag
from topology_mapper.model import interface_key, ref_key
from topology_mapper.parsers import ADAPTERS, CliAdapter, JunosAdapter, _junos_statements


class PortableCliAdapter(CliAdapter):
    @staticmethod
    def _interface(port, tokens, words, ref, diags):
        if words[:2] == ["tunnel", "key"] and len(tokens) == 3:
            port.put("tunnel-key", tokens[2], ref)
            return True
        return CliAdapter._interface(port, tokens, words, ref, diags)


class PortableJunosAdapter(JunosAdapter):
    def parse(self, source):
        device, diagnostics = super().parse(source)
        if not device:
            return device, diagnostics
        gateway, vpn = defaultdict(dict), defaultdict(dict)
        for words, ref in _junos_statements(source, []):
            if len(words) != 6 or words[0] != "security":
                continue
            if words[1:3] == ["ike", "gateway"]:
                gateway[words[3]][words[4]] = (words[5], ref)
            elif words[1:3] == ["ipsec", "vpn"] and words[4] == "bind-interface":
                vpn[words[3]]["interface"] = (words[5], ref)
        for words, ref in _junos_statements(source, []):
            if len(words) == 7 and words[:3] == ["security", "ipsec", "vpn"] and words[4:6] == ["ike", "gateway"]:
                vpn[words[3]]["gateway"] = words[6]
        for binding in vpn.values():
            if "interface" not in binding or "gateway" not in binding:
                continue
            name, ref = binding["interface"]
            target = gateway[binding["gateway"]]
            if "address" not in target or "external-interface" not in target:
                continue
            port = device.interface(name, ref)
            address, address_ref = target["address"]
            interface, interface_ref = target["external-interface"]
            physical = device.interfaces.get(interface_key(interface))
            if physical is None and interface_key(interface + ".0") in device.interfaces:
                interface += ".0"
                physical = device.interfaces[interface_key(interface)]
            if "local-address" in target:
                local, local_ref = target["local-address"]
                port.put("tunnel-source", local, local_ref)
            else:
                port.put("tunnel-source", interface, interface_ref)
            port.put("tunnel-destination", address, address_ref)
            port.put("tunnel-mode", "ipsec", ref)
            if physical and physical.vrf:
                port.put("transport-vrf", physical.vrf, interface_ref)
        return device, diagnostics


class PortableReconstruction(Reconstruction):
    def _adjacency(self, a, b, prefix, fa, fb, physical_refs, protocol_refs=()):
        if any(_scope_tag(self._interface(endpoint)) == "overlay" for endpoint in (a, b)):
            self.overlay_adjacencies.append((a, b, prefix, fa, fb, physical_refs, protocol_refs))
            return
        super()._adjacency(a, b, prefix, fa, fb, physical_refs, protocol_refs)

    def connected(self):
        self.overlay_adjacencies = []
        super().connected()
        graph = self.graph
        shared = {node.id for node in graph.nodes.values() if node.kind == "prefix-segment"}
        graph.edges = [edge for edge in graph.edges if edge.b not in shared and edge.a not in shared]
        for node in shared:
            del graph.nodes[node]
        for key, device in self.devices.items():
            for name, port in device.interfaces.items():
                endpoint = Endpoint(key, name)
                if not self._enabled(endpoint) or name.startswith(("lo", "null", "discard")):
                    continue
                for fact in port.addresses:
                    address = ip_interface(fact.value)
                    if address.network.num_addresses <= 1:
                        continue
                    prefix = str(address.network)
                    attachment = graph.node(
                        "lan-attachment", key, name, port.vrf, prefix, label=prefix,
                        site=device.site, vrf=port.vrf, vlans=[v for v, _ in self._vlans(port)],
                        source=key, interface=name,
                    )
                    graph.link("prefix-membership", self.ports[endpoint], attachment, "configured",
                               "interface-local-prefix", (fact.ref,), directed=True, prefix=prefix)

    def tunnels(self):
        candidates = {}
        index = defaultdict(list)
        for key, device in self.devices.items():
            for name, port in device.interfaces.items():
                endpoint = Endpoint(key, name)
                destination = port.last("tunnel-destination")
                source = port.last("tunnel-source")
                transport = port.last("transport-vrf")
                refs = port.refs("tunnel-source", "tunnel-destination", "tunnel-mode",
                                 "transport-vrf", "ipsec", "tunnel-key")
                if not destination or not self._enabled(endpoint):
                    continue
                try:
                    destination = str(ip_address(destination))
                except ValueError:
                    self._diag("unmodeled-tunnel-destination", "Tunnel endpoint requires an IP address.", *refs)
                    continue
                try:
                    owners = self.owners.get(str(ip_address(source)), ())
                except ValueError:
                    parent = Endpoint(key, interface_key(source))
                    local_port = device.interfaces.get(parent.port)
                    owners = [(parent, fact) for fact in local_port.addresses] if local_port else []
                choices = defaultdict(list)
                for owner, fact in owners:
                    address = ip_interface(fact.value).ip
                    if (owner.device == key and owner != endpoint and self._enabled(owner)
                            and self._interface(owner).vrf == transport
                            and address.version == ip_address(destination).version):
                        choices[(owner, str(address))].append(fact.ref)
                if len(choices) != 1:
                    self._reference("tunnel-destination-reference", key, transport, destination, refs,
                                    len(choices) > 1, self.ports[endpoint])
                    continue
                (owner, local), address_refs = next(iter(choices.items()))
                refs = (*refs, *address_refs)
                parent = owner if self._interface(owner).last("tunnel-destination") else None
                mode = port.last("tunnel-mode") or ("ipsec" if port.last("ipsec") else "gre")
                mode = "ipsec" if "ipsec" in mode else "gre" if "gre" in mode else mode
                candidates[endpoint] = (owner, parent, local, destination, mode, port.last("tunnel-key"), refs)
                index[(local, destination)].append(endpoint)
                self.graph.link("tunnel-source-dependency", self.ports[endpoint], self.ports[owner],
                                "configured", "resolved-local-tunnel-source", refs, directed=True)

        paired = {}
        pending = set(candidates)
        while pending:
            matches = {}
            for a in pending:
                owner, parent, local, remote, mode, gre_key, _ = candidates[a]
                matches[a] = [
                    b for b in index[(remote, local)]
                    if b in pending and a.device != b.device
                    and candidates[b][4:6] == (mode, gre_key)
                    and (candidates[b][1] is None if parent is None
                         else parent in paired and paired[parent] == candidates[b][1])
                ]
                if len(matches[a]) > 1:
                    wired = [b for b in matches[a] if frozenset((owner, candidates[b][0])) in self.physical]
                    if wired:
                        matches[a] = wired
            ready = [(a, bs[0]) for a, bs in matches.items()
                     if len(bs) == 1 and matches.get(bs[0]) == [a]
                     and (a.device, a.port) < (bs[0].device, bs[0].port)]
            if not ready:
                break
            for a, b in sorted(ready, key=lambda pair: (pair[0].device, pair[0].port)):
                paired[a], paired[b] = b, a
                pending.difference_update((a, b))
                owner, parent, _, _, mode, _, refs = candidates[a]
                wire = self.physical.get(frozenset((owner, candidates[b][0])), ())
                self.graph.link("tunnel", self.ports[a], self.ports[b], "candidate",
                                "reciprocal-nested-tunnel" if parent else "reciprocal-tunnel-endpoints",
                                (*refs, *candidates[b][-1], *wire), mode=mode,
                                transport="supplied-wire" if wire else "unverified",
                                actual_inter_lan_reachability="unknown")
        for a, b, prefix, fa, fb, physical_refs, protocol_refs in self.overlay_adjacencies:
            if paired.get(a) == b:
                index = len(self.graph.edges)
                super()._adjacency(a, b, prefix, fa, fb, physical_refs, protocol_refs)
                edge = self.graph.edges[index]
                refs = tuple(sorted(set((*edge.refs, *candidates[a][-1], *candidates[b][-1])),
                                    key=ref_key))
                self.graph.edges[index] = replace(edge, status="candidate",
                                                  rule="reciprocal-tunnel-and-connected-prefix",
                                                  refs=refs)
        for a in sorted(pending, key=lambda e: (e.device, e.port)):
            _, _, local, remote, _, _, refs = candidates[a]
            self._reference("tunnel-destination-reference", a.device,
                            self._interface(a).last("transport-vrf"), remote, refs,
                            any(b.device != a.device for b in index[(remote, local)]), self.ports[a])


def reconstruct_portable(sources, observations=()):
    adapters = {name: PortableCliAdapter() for name, adapter in ADAPTERS.items()
                if isinstance(adapter, CliAdapter)}
    adapters["junos"] = adapters["junos-set"] = PortableJunosAdapter()
    return reconstruct(sources, list(observations), adapters=adapters,
                       builder_type=PortableReconstruction)
