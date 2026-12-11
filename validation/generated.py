"""Generate routed networks from an independent topology manifest."""

from dataclasses import dataclass
from ipaddress import IPv4Address, IPv6Address
import random

from topology_mapper import Observation, Port, Ref, Source

Endpoint = tuple[str, str]
Link = frozenset[Endpoint]


@dataclass
class Scenario:
    sources: list[Source]
    routed: set[Link]
    bgp: set[Link]


@dataclass
class EnterpriseScenario:
    sources: list[Source]
    observations: list[Observation]
    truth: dict[str, set[Link]]


def enterprise(seed: int) -> EnterpriseScenario:
    rng = random.Random(seed)
    sources = []
    wires = []
    truth: dict[str, set[Link]] = {kind: set() for kind in
                                  ("routed-adjacency", "tunnel", "mpls-capable-link", "l2-trunk-continuity")}
    for pod in range(3):
        names = (f"pe{pod}a", f"pe{pod}b")
        for kind, interface in (("routed-adjacency", "Ethernet1"), ("l2-trunk-continuity", "Ethernet2"),
                                ("mpls-capable-link", "Ethernet1"), ("tunnel", "Tunnel10"),
                                ("tunnel", "Tunnel20"), ("routed-adjacency", "Tunnel10"),
                                ("routed-adjacency", "Tunnel20")):
            truth[kind].add(frozenset((name, interface) for name in names))
        for interface in ("Ethernet1", "Ethernet2"):
            wires.append(Observation(Port(names[0], interface), Port(names[1], interface),
                                     Ref("generated-wire-manifest", len(wires) + 1)))
        for i, name in enumerate(names):
            local, remote = i + 1, 2 - i
            vlan_id = rng.randrange(100, 500)
            commands = [
                f"hostname {name}", "vrf definition tenant", f" route-target both 64512:{pod + 10}",
                "interface Ethernet1", f" ip address 192.0.2.{local}/30", " mpls ip", "!",
                "interface Ethernet2", " switchport mode trunk",
                f" switchport trunk allowed vlan {vlan_id},20-24", "!",
                "interface Loopback0", f" ip address 10.255.{pod}.{local}/32", "!",
                "interface Tunnel10", f" ip address 10.1.{pod}.{local}/30", " tunnel source Loopback0",
                f" tunnel destination 10.255.{pod}.{remote}", "!",
                "interface Tunnel20", " vrf forwarding tenant", f" ip address 10.2.0.{local}/30",
                " tunnel source Tunnel10", f" tunnel destination 10.1.{pod}.{remote}", "!",
            ]
            sources.append(Source(f"pe-{pod}-{i}.cfg", "\n".join(commands), site=f"pop-{pod}"))
    rng.shuffle(sources)
    rng.shuffle(wires)
    return EnterpriseScenario(sources, wires, truth)


def generate(seed: int, devices: int = 24, missing: int = 0, *, reuse: bool = True) -> Scenario:
    if devices < 4 or not 0 <= missing < devices:
        raise ValueError("Expected at least four devices and fewer missing devices than devices.")
    rng = random.Random(seed)
    names = [f"r{i:04}" for i in range(devices)]
    ring = {tuple(sorted((i, (i + 1) % devices))) for i in range(devices)}
    chords = {tuple(sorted(rng.sample(range(devices), 2))) for _ in range(devices // 2)}
    links = sorted(ring | chords)
    absent = set(rng.sample(range(devices), missing))
    platforms = ["ios", "frr", "junos-set", "eos", "nxos", "ios-xr"]
    interfaces: list[list[tuple[str, str, str]]] = [[] for _ in names]
    peers: list[list[tuple[str, int]]] = [[] for _ in names]
    routed: set[Link] = set()
    bgp: set[Link] = set()
    for i, (a, b) in enumerate(links):
        # Reuse two address blocks inside the same context, where ownership
        # alone cannot distinguish the physical wires.
        number = 0 if reuse and i in {1, 2} else i
        if (number + seed) % 3:
            base = int(IPv4Address("10.0.0.0")) + number * 4
            ips = str(IPv4Address(base + 1)), str(IPv4Address(base + 2))
            length = 30
        else:
            base = int(IPv6Address("2001:db8::")) + number * 2
            ips = str(IPv6Address(base)), str(IPv6Address(base + 1))
            length = 127
        ends = []
        for node, address in zip((a, b), ips):
            interface = _port(node % len(platforms), len(interfaces[node]) + 1)
            ends.append((names[node], interface))
            interfaces[node].append((interface, f"{address}/{length}", rng.choice(names)))
        if a not in absent and b not in absent:
            routed.add(frozenset(ends))
        if i % 2 == 0 and number != 0:
            peers[a].append((ips[1], 64512 + b))
            peers[b].append((ips[0], 64512 + a))
            if a not in absent and b not in absent:
                bgp.add(frozenset(ends))
    sources = []
    for index, name in enumerate(names):
        if index in absent:
            continue
        platform = platforms[index % len(platforms)]
        content = _render(platform, name, 64512 + index, interfaces[index], peers[index])
        # Unrelated or misleading text must have no impact on edge predictions.
        sources.append(Source(f"archive-{seed}/config-{index}.txt", content))
    rng.shuffle(sources)
    return Scenario(sources, routed, bgp)


def _port(platform: int, index: int) -> str:
    return (f"GigabitEthernet0/{index}", f"eth{index}", f"ge-0/0/{index}.0",
            f"Ethernet{index}", f"Ethernet1/{index}", f"GigabitEthernet0/0/0/{index}")[platform]


def _render(platform: str, name: str, asn: int, interfaces: list[tuple[str, str, str]],
            peers: list[tuple[str, int]]) -> str:
    if platform == "junos-set":
        lines = [f"set system host-name {name}", f"set routing-options autonomous-system {asn}"]
        for port, prefix, description in interfaces:
            base, unit = port.split(".")
            family = "inet6" if ":" in prefix else "inet"
            lines.extend((f'set interfaces {base} description "to {description}"',
                          f"set interfaces {base} unit {unit} family {family} address {prefix}"))
        lines.extend(f"set protocols bgp group fabric neighbor {ip} peer-as {remote}" for ip, remote in peers)
        return "\n".join(lines)
    header = {"frr": ["frr version 10.0"], "eos": ["! device: Arista cEOS"],
              "ios-xr": ["!! IOS XR Configuration"], "nxos": ["! NX-OS"]}.get(platform, [])
    lines = [*header, f"hostname {name}", "!"]
    for port, prefix, description in interfaces:
        command = "ipv6" if ":" in prefix else ("ipv4" if platform == "ios-xr" else "ip")
        lines.extend((f"interface {port}", f" description to {description}", f" {command} address {prefix}", "!"))
    lines.append(f"router bgp {asn}")
    lines.extend(f" neighbor {ip} remote-as {remote}" for ip, remote in peers)
    return "\n".join(lines)
