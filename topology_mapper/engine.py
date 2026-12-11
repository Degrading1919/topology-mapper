"""Deterministic reconstruction rules over normalized configuration facts."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import asdict, dataclass, replace
from ipaddress import ip_address, ip_interface
from itertools import product

from .model import Device, Diagnostic, Fact, Graph, Interface, Observation, Peer, Ref, Source, interface_key, ref_key
from .parsers import ADAPTERS, Adapter, detect


@dataclass(frozen=True)
class Endpoint:
    device: str
    port: str


def reconstruct(sources: list[Source], observations: list[Observation] | None = None,
                *, adapters: dict[str, Adapter] | None = None,
                builder_type: type[Reconstruction] | None = None) -> Graph:
    """Build an evidence graph. Each input name identifies one immutable text artifact."""
    graph = Graph()
    devices: dict[str, Device] = {}
    by_source: dict[str, list[Source]] = defaultdict(list)
    registry = {**ADAPTERS, **(adapters or {})}
    for source in sources:
        by_source[source.name].append(source)
    for name, copies in sorted(by_source.items()):
        graph.sources.extend(source.manifest() for source in copies)
        if len(copies) != 1:
            graph.diagnostics.append(Diagnostic("duplicate-source", "Source identifiers must be unique.", (Ref(name),)))
            continue
        source = copies[0]
        platform = detect(source)
        adapter = registry.get(platform)
        if adapter is None:
            graph.diagnostics.append(Diagnostic("unsupported-format", f"No adapter for format {platform}.", (Ref(name),)))
            continue
        device, diagnostics = adapter.parse(replace(source, format=platform))
        graph.diagnostics.extend(diagnostics)
        if device:
            devices[name] = device
    builder = (builder_type or Reconstruction)(graph, devices)
    builder.inventory()
    builder.observe(observations or [])
    builder.bgp()
    builder.connected()
    builder.tunnels()
    builder.services()
    return graph


def _as(value: str) -> int | None:
    parts = value.split(".")
    if not all(part.isascii() and part.isdecimal() and len(part) <= 10 for part in parts):
        return None
    numbers = [int(part) for part in parts]
    if len(numbers) == 1 and numbers[0] < 2**32:
        return numbers[0]
    if len(numbers) == 2 and max(numbers) < 65536:
        return numbers[0] * 65536 + numbers[1]
    return None


def _scope_tag(port: Interface) -> str:
    if port.last("tunnel-destination"):
        return "overlay"
    tag = port.last("dot1q").split()
    if tag and "native" not in tag:
        return f"tag:{tag[0]}"
    return "untagged-or-unspecified"


def _refset(refs) -> tuple[Ref, ...]:
    return tuple(sorted(set(refs), key=ref_key))


class Reconstruction:
    def __init__(self, graph: Graph, devices: dict[str, Device]):
        self.graph, self.devices = graph, devices
        self.identities: dict[str, str] = {}
        self.names: dict[str, list[str]] = defaultdict(list)
        self.ports: dict[Endpoint, str] = {}
        self.owners: dict[str, list[tuple[Endpoint, Fact]]] = defaultdict(list)
        self.physical: dict[frozenset[Endpoint], list[Ref]] = defaultdict(list)
        self.children: dict[Endpoint, list[Endpoint]] = defaultdict(list)
        self.peer_pairs: dict[frozenset[Endpoint], tuple[Ref, ...]] = {}
        self.local_addresses: dict[tuple[str, str, str], list[tuple[Endpoint, Fact]]] = defaultdict(list)
        self.vrfs: dict[tuple[str, str], str] = {}

    def inventory(self) -> None:
        for key, device in self.devices.items():
            self.names[device.name.casefold()].append(key)
        for key, device in self.devices.items():
            identity = (device.site, device.name.casefold())
            if sum(self.devices[k].site == device.site for k in self.names[identity[1]]) > 1:
                identity = (*identity, key)
                self._diag("duplicate-hostname", "Multiple configurations declare this name in the same site.", device.ref)
            self.identities[key] = self.graph.node(
                "device", *identity, label=device.name, platform=device.platform, site=device.site,
                ref=asdict(device.ref), facts=[asdict(f) for f in device.facts],
                bgp_peers=[asdict(peer) for peer in device.peers],
            )
            for fact in device.facts:
                if fact.kind == "vrf":
                    self._vrf(key, fact.value, fact.ref)
            for name, port in device.interfaces.items():
                endpoint = Endpoint(key, name)
                self._port(endpoint, port.name, port)
                for address in port.addresses:
                    if self._enabled(endpoint) and self._address_inference_allowed(address.value):
                        ip = str(ip_interface(address.value).ip)
                        self.owners[ip].append((endpoint, address))
                        self.local_addresses[(key, port.vrf, ip)].append((endpoint, address))
            for name, port in device.interfaces.items():
                endpoint = Endpoint(key, name)
                parent = port.last("parent") or (port.name.rsplit(".", 1)[0] if "." in name else "")
                lag = port.last("lag-port") or (f"Port-channel{port.last('lag')}" if port.last("lag") else "")
                if parent:
                    self.children[Endpoint(key, interface_key(parent))].append(endpoint)
                for target, kind in ((parent, "subinterface-of"), (lag, "member-of-aggregate")):
                    if target:
                        other = Endpoint(key, interface_key(target))
                        node = self._port(other, target, device.interfaces.get(other.port))
                        self.graph.link(kind, self.ports[endpoint], node, "configured", "interface-hierarchy",
                                        port.refs("parent", "lag", "lag-port"), directed=True)
                for vlan, ref in self._vlans(port):
                    segment = self.graph.node("local-vlan", self.identities[key], vlan, label=f"VLAN {vlan}")
                    self.graph.link("vlan-membership", self.ports[endpoint], segment, "configured",
                                    "interface-vlan", (ref,))

    def _vrf(self, device: str, name: str, ref: Ref) -> str:
        key = (device, name)
        if key not in self.vrfs:
            node = self.graph.node("routing-instance", self.identities[device], name, label=name or "default")
            self.vrfs[key] = node
            self.graph.link("contains", self.identities[device], node, "configured", "routing-context", (ref,),
                            directed=True)
        return self.vrfs[key]

    def _port(self, endpoint: Endpoint, name: str, port: Interface | None) -> str:
        if endpoint not in self.ports:
            device_node = self.identities[endpoint.device]
            node = self.graph.node(
                "interface", device_node, endpoint.port, label=name, device=device_node,
                canonical_name=endpoint.port, vrf=port.vrf if port else None, configured=port is not None,
                ref=asdict(port.ref) if port else None, facts=[asdict(f) for f in port.facts] if port else [],
            )
            self.ports[endpoint] = node
            if port:
                vrf = self._vrf(endpoint.device, port.vrf, port.ref)
                self.graph.link("contains", vrf, node, "configured", "interface-context", port.refs("vrf"), directed=True)
        return self.ports[endpoint]

    def _interface(self, endpoint: Endpoint) -> Interface:
        return self.devices[endpoint.device].interfaces[endpoint.port]

    def _enabled(self, endpoint: Endpoint) -> bool:
        port = self._interface(endpoint)
        parent = port.last("parent") or port.name.rpartition(".")[0]
        base = self.devices[endpoint.device].interfaces.get(interface_key(parent))
        return port.enabled and (base is None or base.enabled)

    @staticmethod
    def _address_inference_allowed(value: str) -> bool:
        address = ip_interface(value).ip
        return not (address.is_link_local or address.is_unspecified or address.is_multicast or address.is_loopback)

    def _diag(self, code: str, detail: str, *refs: Ref) -> None:
        self.graph.diagnostics.append(Diagnostic(code, detail, _refset(refs)))

    @staticmethod
    def _vlans(port: Interface):
        facts = {f.kind: f for f in port.facts}
        mode = port.last("switchport-mode")
        if port.last("switchport") != "off":
            if mode in {"access", ""} and "switchport-access" in facts:
                fact = facts["switchport-access"]
                yield fact.value, fact.ref
            for fact in port.facts:
                if fact.kind == "junos-vlan-member":
                    yield fact.value, fact.ref
        if "dot1q" in facts:
            fact = facts["dot1q"]
            yield fact.value.split()[0], fact.ref

    def observe(self, observations: list[Observation]) -> None:
        claims: dict[tuple[str, str, str], list[Ref]] = defaultdict(list)
        for observation in sorted(observations, key=lambda item: (ref_key(item.ref), item.a, item.b, item.method)):
            nodes = []
            endpoints = []
            for supplied in (observation.a, observation.b):
                candidates = self.names[supplied.device.casefold()]
                if len(candidates) == 1:
                    key = candidates[0]
                    endpoint = Endpoint(key, interface_key(supplied.interface))
                    nodes.append(self._port(endpoint, supplied.interface, self.devices[key].interfaces.get(endpoint.port)))
                    endpoints.append(endpoint)
                else:
                    missing = self.graph.node("unresolved-device", supplied.device.casefold(), label=supplied.device)
                    nodes.append(self.graph.node(
                        "unresolved-interface", missing, interface_key(supplied.interface),
                        label=supplied.interface, device=missing,
                    ))
                    self._diag("observation-unresolved-device", f"Could not uniquely resolve {supplied.device}.", observation.ref)
            if nodes[0] == nodes[1]:
                self._diag("invalid-physical-self-link", "Observation names the same interface twice.", observation.ref)
                continue
            a, b = sorted(nodes)
            claims[(a, b, observation.method)].append(observation.ref)
            if len(endpoints) == 2:
                self.physical[frozenset(endpoints)].append(observation.ref)
        for (a, b, method), refs in claims.items():
            self.graph.link("physical", a, b, "observed", method, tuple(refs))

    def connected(self) -> None:
        groups: dict[tuple[str, str, str, str], dict[Endpoint, Fact]] = defaultdict(dict)
        by_port: dict[Endpoint, dict[str, Fact]] = defaultdict(dict)
        for key, device in self.devices.items():
            for name, port in device.interfaces.items():
                endpoint = Endpoint(key, name)
                if not self._enabled(endpoint) or name.startswith(("loopback", "null", "discard", "lo0.")):
                    continue
                for fact in port.addresses:
                    address = ip_interface(fact.value)
                    if address.network.num_addresses < 2 or not self._address_inference_allowed(fact.value):
                        continue
                    prefix = str(address.network)
                    previous = by_port[endpoint].get(prefix)
                    if previous and previous.value != fact.value:
                        self._diag("multiple-addresses-in-prefix", "Interface has multiple addresses in one prefix.",
                                   previous.ref, fact.ref)
                    by_port[endpoint][prefix] = fact
                    groups[(device.site, port.vrf, _scope_tag(port), prefix)][endpoint] = fact
        emitted = set()
        observed_neighbors: dict[Endpoint, set[Endpoint]] = defaultdict(set)
        for endpoints in self.physical:
            a, b = sorted(endpoints, key=lambda e: (e.device, e.port))
            observed_neighbors[a].add(b)
            observed_neighbors[b].add(a)
        for endpoints, refs in self.physical.items():
            a, b = sorted(endpoints, key=lambda e: (e.device, e.port))
            if len(observed_neighbors[a]) != 1 or len(observed_neighbors[b]) != 1:
                self._diag("conflicting-physical-observations", "Interface has multiple supplied physical peers.", *refs)
                continue
            self._observed_vlan(a, b, refs)
            for left, right in product(self._wire_ports(a), self._wire_ports(b)):
                if _scope_tag(self._interface(left)) != _scope_tag(self._interface(right)):
                    continue
                for prefix in sorted(by_port[left].keys() & by_port[right].keys()):
                    fa, fb = by_port[left][prefix], by_port[right][prefix]
                    if fa.value != fb.value and left.device != right.device:
                        self._adjacency(left, right, prefix, fa, fb, tuple(refs))
                        emitted.add((frozenset((left, right)), prefix))
        constrained = {
            child: parent for parent in observed_neighbors for child in self._wire_ports(parent)
        }
        for (site, vrf, tag, prefix), members in groups.items():
            if len(members) < 2 or len({e.device for e in members}) < 2:
                continue
            refs = tuple(f.ref for f in members.values())
            addresses = {f.value for f in members.values()}
            sample = ip_interface(next(iter(addresses)))
            point_to_point = sample.network.num_addresses == (2 if sample.version == 6 else 4) or (
                sample.version == 4 and sample.network.num_addresses == 2)
            endpoints = tuple(members)
            if len(addresses) != len(members) or (point_to_point and len(members) > 2):
                self._diag("ambiguous-connected-prefix", f"{prefix} has duplicate addresses or too many endpoints.", *refs)
                segment_status = "ambiguous"
            elif len(members) == 2 and (point_to_point or frozenset(endpoints) in self.peer_pairs):
                a, b = endpoints
                if (frozenset(endpoints), prefix) not in emitted:
                    if a in constrained and b in constrained and constrained[b] not in observed_neighbors[constrained[a]]:
                        self._diag("connected-prefix-indirect", f"{prefix} may have an intervening device or reused addressing.", *refs)
                    else:
                        protocol_refs = self.peer_pairs.get(frozenset(endpoints), ()) if not point_to_point else ()
                        self._adjacency(a, b, prefix, members[a], members[b], (), protocol_refs)
                    continue
                continue
            else:
                segment_status = "candidate"
            segment = self.graph.node("prefix-segment", site, vrf, tag, prefix, label=prefix, site=site, vrf=vrf,
                                      scope=tag, uncertainty=segment_status)
            for endpoint, fact in members.items():
                self.graph.link("prefix-membership", self.ports[endpoint], segment, segment_status,
                                "shared-connected-prefix", (fact.ref,), prefix=prefix)

    def _wire_ports(self, endpoint: Endpoint) -> list[Endpoint]:
        device = self.devices[endpoint.device]
        port = device.interfaces.get(endpoint.port)
        if port is None or not self._enabled(endpoint):
            return []
        return [endpoint, *(child for child in self.children[endpoint] if self._enabled(child))]

    def _observed_vlan(self, a: Endpoint, b: Endpoint, refs: list[Ref]) -> None:
        if not self._wire_ports(a) or not self._wire_ports(b):
            return
        left, right = self._interface(a), self._interface(b)
        if left.last("switchport") == "off" or right.last("switchport") == "off":
            return
        modes = (left.last("switchport-mode"), right.last("switchport-mode"))
        va, vb = left.last("switchport-access"), right.last("switchport-access")
        if modes == ("access", "access") and va and vb:
            self.graph.link("l2-access-continuity", self.ports[a], self.ports[b], "inferred",
                            "observed-wire-and-untagged-access-config",
                            (*refs, *left.refs("switchport-access", "switchport-mode"),
                             *right.refs("switchport-access", "switchport-mode")),
                            local_vlans={self.ports[a]: va, self.ports[b]: vb})
        if modes == ("trunk", "trunk"):
            left_tags, right_tags = self._explicit_trunk_tags(left), self._explicit_trunk_tags(right)
            tags = left_tags & right_tags
            if tags:
                self.graph.link("l2-trunk-continuity", self.ports[a], self.ports[b], "candidate",
                                "observed-wire-and-explicit-common-trunk-tags",
                                (*refs, *left.refs("trunk-allowed", "switchport-mode", "switchport-trunk"),
                                 *right.refs("trunk-allowed", "switchport-mode", "switchport-trunk")),
                                vlans=sorted(tags))

    @staticmethod
    def _explicit_trunk_tags(port: Interface) -> set[int]:
        tags: set[int] = set()
        for fact in port.facts:
            if fact.kind != "trunk-allowed":
                continue
            action, separator, tail = fact.value.lower().partition(" ")
            if not separator:
                action, tail = "replace", action
            values = set()
            for item in tail.split(","):
                first, sep, last = item.strip().partition("-")
                last = last if sep else first
                if not all(x.isascii() and x.isdecimal() and len(x) <= 4 for x in (first, last)):
                    return set()
                lo, hi = int(first), int(last)
                if not 1 <= lo <= hi <= 4094:
                    return set()
                values.update(range(lo, hi + 1))
            if action == "replace":
                tags = values
            elif action == "add":
                tags |= values
            elif action == "remove":
                tags -= values
            else:
                return set()
        native = port.last("switchport-trunk", "1")
        return {vlan for vlan in tags if str(vlan) != native}

    def _adjacency(self, a: Endpoint, b: Endpoint, prefix: str, fa: Fact, fb: Fact,
                   physical_refs: tuple[Ref, ...], protocol_refs: tuple[Ref, ...] = ()) -> None:
        rule = "wire-and-connected-prefix" if physical_refs else "point-to-point-prefix"
        if protocol_refs:
            rule = "reciprocal-bgp-and-connected-prefix"
        status = "inferred" if physical_refs else "candidate"
        self.graph.link("routed-adjacency", self.ports[a], self.ports[b], status, rule,
                        (fa.ref, fb.ref, *physical_refs, *protocol_refs), prefix=prefix)
        left, right = self._interface(a), self._interface(b)
        for kind in ("ospf-area", "ospf3-area", "mpls"):
            if (kind == "ospf-area" and ":" in prefix) or (kind == "ospf3-area" and ":" not in prefix):
                continue
            x, y = left.last(kind), right.last(kind)
            if kind.startswith("ospf") and x and y:
                try:
                    x = str(ip_address(x)) if "." in x else str(int(x))
                    y = str(ip_address(y)) if "." in y else str(int(y))
                    x = str(int(ip_address(x))) if "." in x else x
                    y = str(int(ip_address(y))) if "." in y else y
                except ValueError:
                    continue
            if x and x == y and not (left.last(kind + "-passive") or right.last(kind + "-passive")):
                self.graph.link("mpls-capable-link" if kind == "mpls" else kind.replace("-area", "-adjacency"),
                                self.ports[a], self.ports[b], "candidate", "matching-interface-configuration",
                                (fa.ref, fb.ref, *physical_refs, *left.refs(kind), *right.refs(kind)), value=x)

    def _peer_source(self, key: str, peer: Peer, endpoint: Endpoint, address: str) -> bool:
        if endpoint.device != key or self._interface(endpoint).vrf != peer.vrf:
            return False
        if not peer.local_source:
            return True
        try:
            return str(ip_address(peer.local_source)) == address
        except ValueError:
            return interface_key(peer.local_source) == endpoint.port

    def bgp(self) -> None:
        indexed: dict[tuple[str, str], list[tuple[int, Peer]]] = defaultdict(list)
        for key, device in self.devices.items():
            for i, peer in enumerate(device.peers):
                if peer.enabled:
                    indexed[(key, peer.vrf)].append((i, peer))
        matches: dict[tuple[str, int], set[tuple[str, int, Endpoint, Endpoint]]] = defaultdict(set)
        evidence: dict[tuple[str, int, Endpoint, Endpoint], set[Ref]] = defaultdict(set)
        for (local_key, _), entries in indexed.items():
            for i, local in entries:
                for remote_endpoint, remote_fact in self.owners.get(local.address, []):
                    remote_key = remote_endpoint.device
                    if remote_key == local_key:
                        continue
                    remote_vrf = self._interface(remote_endpoint).vrf
                    for j, remote in indexed.get((remote_key, remote_vrf), []):
                        ases = (_as(local.local_as), _as(local.remote_as),
                                _as(remote.local_as), _as(remote.remote_as))
                        if None in ases or ases[:2] != ases[2:][::-1]:
                            continue
                        if not self._peer_source(remote_key, remote, remote_endpoint, local.address):
                            continue
                        for local_endpoint, local_fact in self.local_addresses[(local_key, local.vrf, remote.address)]:
                            if self._peer_source(local_key, local, local_endpoint, remote.address):
                                match = (remote_key, j, local_endpoint, remote_endpoint)
                                matches[(local_key, i)].add(match)
                                evidence[(local_key, i, local_endpoint, remote_endpoint)].update(
                                    (local_fact.ref, remote_fact.ref, local.ref, remote.ref, *local.refs, *remote.refs))
        for (key, _), entries in indexed.items():
            for i, peer in entries:
                identity = (key, i)
                candidates = matches[identity]
                if len(candidates) == 1:
                    other_key, j, a, b = next(iter(candidates))
                    reverse = (key, i, b, a)
                    if matches[(other_key, j)] == {reverse}:
                        if identity < (other_key, j):
                            refs = tuple(evidence[(key, i, a, b)])
                            self.peer_pairs[frozenset((a, b))] = refs
                            self.graph.link("bgp-session", self.ports[a], self.ports[b], "candidate",
                                            "reciprocal-bgp-and-address-ownership", refs,
                                            transport="configured-peer", ases={self.ports[a]: peer.local_as,
                                                self.ports[b]: self.devices[other_key].peers[j].local_as})
                        continue
                self._reference("bgp-peer-reference", key, peer.vrf, peer.address,
                                (peer.ref, *peer.refs), bool(candidates))

    def _reference(self, kind: str, key: str, vrf: str, address: str, refs: tuple[Ref, ...],
                   ambiguous: bool, origin: str | None = None) -> None:
        instance = self._vrf(key, vrf, refs[0])
        target = self.graph.node("unresolved-address", instance, address, label=address, routing_instance=instance)
        self.graph.link(kind, origin or instance, target, "ambiguous" if ambiguous else "unresolved",
                        "configured-address-reference", refs, directed=True)

    def tunnels(self) -> None:
        tunnels: dict[tuple[str, str], list[tuple[Endpoint, str, tuple[Ref, ...]]]] = defaultdict(list)
        for key, device in self.devices.items():
            for name, port in device.interfaces.items():
                endpoint = Endpoint(key, name)
                destination = port.last("tunnel-destination")
                if not destination or not self._enabled(endpoint):
                    continue
                refs = port.refs("tunnel-source", "tunnel-destination", "tunnel-mode", "transport-vrf", "ipsec")
                transport = port.last("transport-vrf")
                source = port.last("tunnel-source")
                try:
                    destination = str(ip_address(destination))
                except ValueError:
                    self._diag("unmodeled-tunnel-destination", "Tunnel destination is not an IP address.", *refs)
                    continue
                try:
                    local = str(ip_address(source))
                    choices = [(e, f) for e, f in self.owners.get(local, []) if e.device == key]
                except ValueError:
                    source_port = Endpoint(key, interface_key(source))
                    interface = device.interfaces.get(source_port.port)
                    choices = [(source_port, f) for f in interface.addresses] if interface and self._enabled(source_port) else []
                choices = [(e, f) for e, f in choices
                           if e != endpoint and self._interface(e).vrf == transport
                           and ip_interface(f.value).version == ip_address(destination).version]
                unique = {(e, str(ip_interface(f.value).ip)) for e, f in choices}
                if len(unique) != 1:
                    self._reference("tunnel-destination-reference", key, transport, destination, refs, len(unique) > 1,
                                    self.ports[endpoint])
                    continue
                underlay, local = next(iter(unique))
                refs = (*refs, *(f.ref for _, f in choices))
                self.graph.link("tunnel-source-dependency", self.ports[endpoint], self.ports[underlay], "configured",
                                "resolved-local-tunnel-source", refs, directed=True)
                tunnels[(local, destination)].append((endpoint, port.last("tunnel-mode"), refs))
        for (local, destination), entries in tunnels.items():
            opposite = tunnels.get((destination, local), [])
            for a, mode, refs in entries:
                if (len(entries) == len(opposite) == 1 and
                        a.device != opposite[0][0].device and (not mode or not opposite[0][1] or mode == opposite[0][1])):
                    b, _, remote_refs = opposite[0]
                    if local < destination:
                        self.graph.link("tunnel", self.ports[a], self.ports[b], "candidate",
                                        "reciprocal-tunnel-endpoints", (*refs, *remote_refs), mode=mode or opposite[0][1])
                    continue
                self._reference("tunnel-destination-reference", a.device,
                                self._interface(a).last("transport-vrf"), destination, refs,
                                len(opposite) > 0, self.ports[a])

    def services(self) -> None:
        for key, device in self.devices.items():
            for fact in device.facts:
                if fact.kind == "route-target":
                    vrf, direction, value = fact.value.split()
                    value = value.removeprefix("target:")
                    if direction not in {"import", "export", "both"}:
                        self._diag("unmodeled-route-target", "Unknown route-target direction.", fact.ref)
                        continue
                    node = self._vrf(key, vrf, fact.ref)
                    target = self.graph.node("route-target", value, label=value)
                    if direction in {"import", "both"}:
                        self.graph.link("route-target-import", target, node, "configured", "configured-route-target",
                                        (fact.ref,), directed=True)
                    if direction in {"export", "both"}:
                        self.graph.link("route-target-export", node, target, "configured", "configured-route-target",
                                        (fact.ref,), directed=True)
                elif fact.kind == "vlan-vni":
                    vlan, vni = fact.value.split()
                    domain = self.graph.node("local-vlan", self.identities[key], vlan, label=f"VLAN {vlan}")
                    local_vni = self.graph.node("local-vni", self.identities[key], vni, label=f"VNI {vni}")
                    self.graph.link("vlan-vni-binding", domain, local_vni, "configured", "configured-vlan-vni",
                                    (fact.ref,))
