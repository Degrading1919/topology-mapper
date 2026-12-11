"""Topology Mapper Portable. Run with Python 3.11+ and Tk.
Generated from the repository Python engine and portable edition modules.
"""
from __future__ import annotations



# --- model ---

"""Vendor-neutral input, normalized facts, and versioned graph output."""


from dataclasses import asdict, dataclass, field
from hashlib import sha256
from ipaddress import ip_interface
import json
import re


@dataclass(frozen=True, order=True)
class Ref:
    source: str
    line: int | None = None
    pointer: str = ""


@dataclass(frozen=True)
class Source:
    name: str
    text: str
    format: str = "auto"
    site: str = ""
    input_digest: str = ""

    def manifest(self) -> dict:
        manifest = {
            "name": self.name,
            "format": self.format,
            "site": self.site,
        }
        if self.format != "undecodable":
            manifest["sha256_text_utf8"] = sha256(self.text.encode("utf-8")).hexdigest()
        if self.input_digest:
            manifest["sha256_input_bytes"] = self.input_digest
        return manifest


@dataclass(frozen=True, order=True)
class Port:
    device: str
    interface: str


@dataclass(frozen=True)
class Observation:
    a: Port
    b: Port
    ref: Ref
    method: str = "supplied-physical"


@dataclass(frozen=True)
class Fact:
    kind: str
    value: str
    ref: Ref


@dataclass
class Interface:
    name: str
    ref: Ref
    facts: list[Fact] = field(default_factory=list)

    def put(self, kind: str, value: str, ref: Ref) -> None:
        self.facts.append(Fact(kind, value, ref))

    def last(self, kind: str, default: str = "") -> str:
        return next((f.value for f in reversed(self.facts) if f.kind == kind), default)

    def refs(self, *kinds: str) -> tuple[Ref, ...]:
        return (self.ref, *(f.ref for f in self.facts if f.kind in kinds))

    @property
    def vrf(self) -> str:
        return self.last("vrf")

    @property
    def enabled(self) -> bool:
        return self.last("admin") != "down"

    @property
    def addresses(self) -> tuple[Fact, ...]:
        return tuple(f for f in self.facts if f.kind == "address")


@dataclass
class Peer:
    vrf: str
    address: str
    local_as: str
    ref: Ref
    remote_as: str = ""
    local_source: str = ""
    enabled: bool = True
    refs: list[Ref] = field(default_factory=list)


@dataclass
class Device:
    name: str
    platform: str
    ref: Ref
    site: str = ""
    interfaces: dict[str, Interface] = field(default_factory=dict)
    peers: list[Peer] = field(default_factory=list)
    facts: list[Fact] = field(default_factory=list)

    def interface(self, name: str, ref: Ref) -> Interface:
        key = interface_key(name)
        return self.interfaces.setdefault(key, Interface(name, ref))


@dataclass(frozen=True)
class Diagnostic:
    code: str
    detail: str
    refs: tuple[Ref, ...]


@dataclass(frozen=True)
class Node:
    id: str
    kind: str
    label: str
    data: dict


@dataclass(frozen=True)
class Edge:
    kind: str
    a: str
    b: str
    status: str
    rule: str
    refs: tuple[Ref, ...]
    data: dict
    directed: bool = False


@dataclass
class Graph:
    sources: list[dict] = field(default_factory=list)
    nodes: dict[str, Node] = field(default_factory=dict)
    edges: list[Edge] = field(default_factory=list)
    diagnostics: list[Diagnostic] = field(default_factory=list)

    def node(self, kind: str, *identity: str, label: str, **data: object) -> str:
        key = json.dumps([kind, *identity], ensure_ascii=False, separators=(",", ":"))
        self.nodes.setdefault(key, Node(key, kind, label, data))
        return key

    def link(self, kind: str, a: str, b: str, status: str, rule: str,
             refs: tuple[Ref, ...], *, directed: bool = False, **data: object) -> None:
        if not directed:
            a, b = sorted((a, b))
        self.edges.append(Edge(kind, a, b, status, rule,
                               tuple(sorted(set(refs), key=ref_key)), data, directed))

    def to_dict(self) -> dict:
        return {
            "schema_version": 1,
            "sources": sorted(self.sources, key=stable_json),
            "nodes": [asdict(self.nodes[key]) for key in sorted(self.nodes)],
            "edges": sorted((asdict(e) for e in self.edges), key=stable_json),
            "diagnostics": sorted((asdict(d) for d in self.diagnostics), key=stable_json),
        }

    def to_json(self) -> str:
        return json.dumps(self.to_dict(), sort_keys=True, ensure_ascii=False, indent=2)


def stable_json(value: object) -> str:
    return json.dumps(value, sort_keys=True, ensure_ascii=False)


def ref_key(ref: Ref) -> tuple[str, int, str]:
    return ref.source, ref.line or 0, ref.pointer


_INTERFACE_ALIASES = {
    "gi": "gigabitethernet", "te": "tengigabitethernet", "fa": "fastethernet",
    "eth": "ethernet", "et": "ethernet", "lo": "loopback",
    "po": "port-channel", "tu": "tunnel", "twe": "twentyfivegige",
    "hu": "hundredgige", "fo": "fortygigabitethernet",
}


def interface_key(name: str) -> str:
    name = name.strip().casefold()
    match = re.fullmatch(r"([a-z]+)([0-9].*)", name)
    if match:
        prefix, number = match.groups()
        return _INTERFACE_ALIASES.get(prefix, prefix) + number
    return name


def address_value(address: str, mask: str = "") -> str:
    value = f"{address}/{mask}" if mask else address
    if "/" not in value:
        raise ValueError("interface prefix length absent")
    return str(ip_interface(value))


# --- parsers ---

"""Configuration adapters. Keep source locations through normalization."""


from dataclasses import dataclass
from ipaddress import IPv4Address, ip_address, ip_interface, ip_network
from pathlib import PurePosixPath
import re
import shlex
from typing import Protocol



class Adapter(Protocol):
    def parse(self, source: Source) -> tuple[Device | None, list[Diagnostic]]: ...


_FEATURE = re.compile(
    r"\b(?:bgp|ospf[36]?|is-is|isis|eigrp|rip|vrrp|hsrp|mpls|ldp|rsvp|"
    r"segment-routing|l2vpn|l3vpn|evpn|vxlan|vni|nat|ipsec|ike|tunnel|"
    r"vrf|vlan|switchport|address|routing-instances|bridge-domains|l2circuit|"
    r"apply-groups(?:-except)?|channel-group|route-target|vrf-target)\b", re.I
)


def _fallback(source: Source) -> str:
    path = PurePosixPath(source.name.replace("\\", "/"))
    return path.parent.name if path.stem.startswith("show_") and path.parent.name else path.stem


def _notice(diags: list[Diagnostic], code: str, detail: str, ref: Ref) -> None:
    diags.append(Diagnostic(code, detail, (ref,)))


def _unknown(diags: list[Diagnostic], line: str, ref: Ref) -> None:
    match = _FEATURE.search(line)
    if match:
        _notice(diags, "unmodeled-topology-syntax", f"Keyword: {match[0].lower()}", ref)


def _ip(value: str) -> str:
    return str(ip_address(value))


def _address(port: Interface, value: str, mask: str, ref: Ref,
             diags: list[Diagnostic], remove: bool = False) -> None:
    try:
        value = address_value(value, mask)
    except ValueError:
        _notice(diags, "invalid-or-dynamic-address", "Could not normalize an interface prefix.", ref)
        return
    if remove:
        port.facts[:] = [f for f in port.facts if (f.kind, f.value) != ("address", value)]
    else:
        port.put("address", value, ref)


_IOS_MARKER = re.compile(
    r"^(?:hostname\s+\S+|interface\s+\S+|router\s+(?:bgp|ospf|isis)\s+\S+|"
    r"frr version\s+\S+|vrf (?:context|definition)\s+\S+)\s*$", re.M | re.I
)
_FOREIGN = re.compile(r"(?im)^(?:config system global|set deviceconfig system |"
                      r"A:.*#|configure system name |config-version=|!\s+device:\s+.*SONiC)")


def detect(source: Source) -> str:
    text = source.text
    if source.format != "auto":
        return source.format
    if re.search(r"(?m)^\s*set (?:system host-name|interfaces|routing-instances|routing-options|protocols) ", text):
        return "junos-set"
    if re.search(r"(?m)^\s*(?:system|interfaces|routing-instances|routing-options|protocols)\s*\{", text):
        return "junos"
    if _FOREIGN.search(text) or not _IOS_MARKER.search(text):
        return "unsupported"
    for pattern, platform in (
        (r"(?im)^frr (?:version|defaults) ", "frr"),
        (r"(?im)^(?:!.*\b(?:EOS|Arista|vEOS|cEOS)\b|vrf instance )", "eos"),
        (r"(?im)^(?:!.*(?:NXOS|NX-OS|Nexus)|vrf context |feature [a-z])", "nxos"),
        (r"(?im)^(?:!!.*IOS XR|!!.*XR Configuration|!!.*IOS-XR)", "ios-xr"),
    ):
        if re.search(pattern, text):
            return platform
    return "ios-like"


@dataclass
class BgpContext:
    local_as: str
    vrf: str = ""
    neighbor: str = ""
    base_vrf: str = ""


class CliAdapter:
    def parse(self, source: Source) -> tuple[Device | None, list[Diagnostic]]:
        diags: list[Diagnostic] = []
        device = Device(_fallback(source), source.format, Ref(source.name), source.site)
        port: Interface | None = None
        bgp: BgpContext | None = None
        vrf = ""
        ospf = False
        vlan = ""
        peers: dict[tuple[str, str], Peer] = {}
        host_seen = False
        has_config = False
        banner_delimiter: str | None = None
        for number, raw in enumerate(source.text.splitlines(), 1):
            ref = Ref(source.name, number)
            line = raw.strip()
            if banner_delimiter:
                if banner_delimiter in line:
                    banner_delimiter = None
                continue
            if not line or line.startswith(("#", "!!")):
                continue
            tokens = line.split()
            words = line.lower().split()
            if words[0] == "banner" and len(tokens) > 2:
                marker = tokens[2][:2] if tokens[2].startswith("^") and len(tokens[2]) > 1 else tokens[2][0]
                if line.split(None, 2)[2].count(marker) < 2:
                    banner_delimiter = marker
                continue
            if not raw[0].isspace() and (line.startswith("!") or words[0] not in {"exit", "exit-address-family"}):
                port, bgp, vrf, ospf, vlan = None, None, "", False, ""
            if line.startswith("!"):
                if bgp and not raw.startswith("  "):
                    bgp.neighbor = ""
                    if device.platform == "ios-xr":
                        bgp.vrf = ""
                continue
            if words[0] in {"exit", "exit-address-family"}:
                if bgp:
                    bgp.vrf = bgp.base_vrf
                    bgp.neighbor = ""
                continue
            if words[0] == "hostname" and len(tokens) == 2:
                device.name, device.ref = tokens[1], ref
                host_seen = has_config = True
                continue
            if words[0] == "interface" and len(tokens) >= 2:
                has_config = True
                port = device.interface(tokens[1], ref)
                if words[2:3] == ["vrf"] and len(tokens) == 4:
                    port.put("vrf", tokens[3], ref)
                continue
            if words[:2] == ["router", "bgp"] and len(tokens) >= 3:
                has_config = True
                vrf_name = tokens[4] if words[3:4] == ["vrf"] and len(tokens) > 4 else ""
                bgp = BgpContext(tokens[2], vrf_name, base_vrf=vrf_name)
                device.facts.append(Fact("bgp-process", " ".join(tokens[2:]), ref))
                continue
            if words[:2] == ["router", "ospf"]:
                ospf = True
                device.facts.append(Fact("ospf-process", " ".join(tokens[2:]), ref))
                continue
            if words[:2] in (["ip", "vrf"], ["vrf", "context"], ["vrf", "instance"], ["vrf", "definition"]):
                vrf = tokens[2] if len(tokens) > 2 else ""
                if vrf:
                    device.facts.append(Fact("vrf", vrf, ref))
                continue
            if words[0] == "vrf" and len(tokens) == 2 and not bgp and not port:
                vrf = tokens[1]
                device.facts.append(Fact("vrf", vrf, ref))
                continue
            if words[0] == "vlan" and len(tokens) == 2 and not port:
                vlan = tokens[1]
                device.facts.append(Fact("vlan", vlan, ref))
                continue
            if port and self._interface(port, tokens, words, ref, diags):
                continue
            if bgp and self._bgp(peers, bgp, tokens, words, ref, diags):
                continue
            if vrf and self._vrf(device, vrf, tokens, words, ref):
                continue
            if vlan and words[:1] == ["vn-segment"] and len(tokens) == 2:
                device.facts.append(Fact("vlan-vni", f"{vlan} {tokens[1]}", ref))
                continue
            if ospf and words[0] in {"network", "passive-interface", "no"}:
                if words[0] != "no" or words[1:2] == ["passive-interface"]:
                    device.facts.append(Fact("ospf-selector", line, ref))
                    continue
            if words[:2] in (["ip", "route"], ["ipv6", "route"], ["mpls", "ldp"],
                              ["router", "isis"], ["router", "eigrp"], ["router", "rip"]):
                device.facts.append(Fact("-".join(words[:2]), " ".join(tokens[2:]), ref))
                continue
            if words[:2] == ["ip", "nat"]:
                device.facts.append(Fact("nat-statement", " ".join(words[2:4]), ref))
                continue
            _unknown(diags, line, ref)
        if not has_config:
            _notice(diags, "no-device-facts", "No supported device identity or interface declarations.", device.ref)
            return None, diags
        if not host_seen:
            _notice(diags, "filename-identity", "Device name derived from source path.", device.ref)
        device.peers.extend(peers.values())
        self._ospf(device, diags)
        return device, diags

    @staticmethod
    def _ospf(device: Device, diags: list[Diagnostic]) -> None:
        processes = [f for f in device.facts if f.kind == "ospf-process"]
        if len(processes) != 1 or len(processes[0].value.split()) > 1:
            return
        selectors = []
        passive = {}
        for fact in device.facts:
            if fact.kind != "ospf-selector":
                continue
            words = fact.value.split()
            if len(words) in {2, 3} and "passive-interface" in words:
                passive[words[-1].casefold()] = (words[0] != "no", fact.ref)
            elif words[0] == "network" and len(words) in {4, 5} and words[-2] == "area":
                try:
                    if len(words) == 4:
                        network = ip_network(words[1], strict=False)
                        if network.version != 4:
                            continue
                        base, mask = int(network.network_address), int(network.netmask)
                    else:
                        base = int(IPv4Address(words[1]))
                        mask = int(IPv4Address(words[2])) ^ 0xffffffff
                except ValueError:
                    _notice(diags, "invalid-ospf-network", "Could not normalize OSPF network selector.", fact.ref)
                    continue
                selectors.append((base & mask, mask, words[-1], fact.ref))
        for port in device.interfaces.values():
            if port.vrf:
                continue
            matched = [(area, ref) for base, mask, area, ref in selectors for fact in port.addresses
                       if ":" not in fact.value and int(ip_interface(fact.value).ip) & mask == base]
            if not port.last("ospf-area") and len({area for area, _ in matched}) == 1:
                for area, ref in dict.fromkeys(matched):
                    port.put("ospf-area", area, ref)
            policy = passive.get(port.name.casefold(), passive.get("default"))
            if policy and policy[0]:
                port.put("ospf-area-passive", "true", policy[1])

    @staticmethod
    def _interface(port: Interface, tokens: list[str], words: list[str], ref: Ref,
                   diags: list[Diagnostic]) -> bool:
        if words[0] == "description":
            port.put("description-present", "true", ref)
        elif words in (["shutdown"], ["no", "shutdown"]):
            port.put("admin", "down" if words[0] == "shutdown" else "up", ref)
        elif words[:2] in (["ip", "address"], ["ipv4", "address"], ["ipv6", "address"]) and len(tokens) >= 3:
            mask = tokens[3] if "/" not in tokens[2] and len(tokens) > 3 else ""
            _address(port, tokens[2], mask, ref, diags)
        elif words in (["no", "ip", "address"], ["no", "ipv4", "address"], ["no", "ipv6", "address"]):
            family = 6 if words[1] == "ipv6" else 4
            port.facts[:] = [f for f in port.facts
                             if f.kind != "address" or (":" in f.value) != (family == 6)]
        elif words[:3] in (["no", "ip", "address"], ["no", "ipv4", "address"], ["no", "ipv6", "address"]) and len(tokens) >= 4:
            mask = tokens[4] if "/" not in tokens[3] and len(tokens) > 4 else ""
            _address(port, tokens[3], mask, ref, diags, remove=True)
        elif ((words[:3] == ["ip", "vrf", "forwarding"] and len(tokens) == 4)
              or (words[:2] in (["vrf", "member"], ["vrf", "forwarding"]) and len(tokens) == 3)):
            port.put("vrf", tokens[-1], ref)
        elif words[:1] == ["vrf"] and len(tokens) == 2:
            port.put("vrf", tokens[1], ref)
        elif words in (["no", "vrf", "forwarding"], ["no", "ip", "vrf", "forwarding"], ["no", "vrf", "member"]):
            port.put("vrf", "", ref)
        elif words[:2] == ["tunnel", "vrf"] and len(tokens) == 3:
            port.put("transport-vrf", tokens[2], ref)
        elif words[:2] in (["tunnel", "source"], ["tunnel", "destination"], ["tunnel", "mode"]) and len(tokens) >= 3:
            port.put("tunnel-" + words[1], " ".join(tokens[2:]), ref)
        elif words[:3] == ["tunnel", "protection", "ipsec"]:
            port.put("ipsec", "configured", ref)
        elif words[:2] == ["mpls", "ip"]:
            port.put("mpls", "enabled", ref)
        elif words[:3] == ["no", "mpls", "ip"]:
            port.put("mpls", "", ref)
        elif words[:2] == ["ip", "nat"] and words[2:] in (["inside"], ["outside"]):
            port.put("nat-role", words[2], ref)
        elif words[:2] == ["encapsulation", "dot1q"] and len(tokens) >= 3:
            port.put("dot1q", " ".join(tokens[2:]), ref)
        elif words[:3] in (["switchport", "access", "vlan"], ["switchport", "voice", "vlan"],
                           ["switchport", "trunk", "native"]) and len(tokens) >= 4:
            port.put("switchport-" + words[1], tokens[-1], ref)
        elif words[:4] == ["switchport", "trunk", "allowed", "vlan"] and len(tokens) >= 5:
            port.put("trunk-allowed", " ".join(tokens[4:]), ref)
        elif words[:2] == ["switchport", "mode"] and len(tokens) == 3:
            port.put("switchport-mode", words[2], ref)
        elif words in (["switchport"], ["no", "switchport"]):
            port.put("switchport", "off" if words[0] == "no" else "on", ref)
        elif words[0] == "channel-group" and len(tokens) > 1:
            port.put("lag", tokens[1], ref)
        elif words[:2] == ["ip", "ospf"] and "area" in words and words.index("area") + 1 < len(tokens):
            port.put("ospf-area", tokens[words.index("area") + 1], ref)
        elif words[:2] == ["ip", "router"] and words[2:3] == ["ospf"] and "area" in words and len(tokens) > 4:
            port.put("ospf-area", tokens[-1], ref)
        elif words[:2] == ["ip", "unnumbered"] and len(tokens) == 3:
            port.put("unnumbered", tokens[2], ref)
        else:
            return False
        return True


    @staticmethod
    def _bgp(peers: dict[tuple[str, str], Peer], bgp: BgpContext, tokens: list[str],
             words: list[str], ref: Ref, diags: list[Diagnostic]) -> bool:
        if words[0] in {"vrf", "address-family"}:
            if words[0] == "vrf" and len(tokens) == 2:
                bgp.vrf, bgp.neighbor = tokens[1], ""
            if words[0] == "address-family" and "vrf" in words and words.index("vrf") + 1 < len(tokens):
                bgp.vrf, bgp.neighbor = tokens[words.index("vrf") + 1], ""
            return True
        remove = words[:2] == ["no", "neighbor"]
        if remove:
            tokens, words = tokens[1:], words[1:]
        address, args = bgp.neighbor, tokens
        if words[0] == "neighbor" and len(tokens) >= 2:
            try:
                address = _ip(tokens[1])
            except ValueError:
                bgp.neighbor = ""
                _notice(diags, "unmodeled-bgp-neighbor", "Non-address neighbor or peer-group.", ref)
                return True
            bgp.neighbor = address
            args = tokens[2:]
        elif words[0] not in {"remote-as", "local-as", "update-source", "shutdown"}:
            return False
        if not address:
            return False
        peer = peers.setdefault((bgp.vrf, address), Peer(bgp.vrf, address, bgp.local_as, ref))
        peer.refs.append(ref)
        if not args:
            peer.enabled = not remove
        elif args[0].lower() == "shutdown":
            peer.enabled = remove
        elif args[0].lower() in {"remote-as", "local-as", "update-source"} and len(args) > 1:
            attr = {"remote-as": "remote_as", "local-as": "local_as", "update-source": "local_source"}
            setattr(peer, attr[args[0].lower()], args[1])
        return True

    @staticmethod
    def _vrf(device: Device, vrf: str, tokens: list[str], words: list[str], ref: Ref) -> bool:
        if words[0] == "rd" and len(tokens) == 2:
            device.facts.append(Fact("rd", f"{vrf} {tokens[1]}", ref))
        elif words[0] == "route-target" and len(tokens) >= 3:
            directions = {"import", "export", "both"}
            if words[1] in directions:
                direction, target = words[1], tokens[2]
            elif words[2] in directions:
                target, direction = tokens[1], words[2]
            else:
                return False
            device.facts.append(Fact("route-target", f"{vrf} {direction} {target}", ref))
        elif words[0] == "address-family":
            pass
        else:
            return False
        return True


_JUNOS_TOKEN = re.compile(r'"(?:\\.|[^"\\])*"|/\*[\s\S]*?\*/|\#[^\r\n]*|[{};\[\]]|[^\s{};\[\]"]+')


def _junos_statements(source: Source, diags: list[Diagnostic]):
    if source.format == "junos-set":
        for line, raw in enumerate(source.text.splitlines(), 1):
            raw = raw.strip()
            if raw.startswith(("deactivate ", "delete ", "activate ", "insert ", "rename ")):
                _notice(diags, "junos-edit-script", "Requires an applied configuration snapshot.", Ref(source.name, line))
                continue
            if not raw.startswith("set "):
                continue
            try:
                yield shlex.split(raw)[1:], Ref(source.name, line)
            except ValueError:
                _notice(diags, "invalid-junos-statement", "Could not tokenize statement.", Ref(source.name, line))
        return
    stack: list[list[str]] = []
    current: list[str] = []
    start = line = 1
    offset = 0
    for match in _JUNOS_TOKEN.finditer(source.text):
        line += source.text.count("\n", offset, match.start())
        token = match[0]
        if not current:
            start = line
        if token == "{":
            stack.append(current)
            current = []
        elif token == "}":
            if stack:
                stack.pop()
            else:
                _notice(diags, "invalid-junos-statement", "Unexpected closing brace.", Ref(source.name, line))
            current = []
        elif token == ";":
            parts = [word for part in (*stack, current) for word in part]
            if parts and "inactive:" not in parts:
                yield parts, Ref(source.name, start)
            current = []
        elif not token.startswith(("#", "/*")) and token not in {"[", "]"}:
            current.append(token[1:-1] if token.startswith('"') else token)
        line += token.count("\n")
        offset = match.end()
    if stack or current:
        _notice(diags, "invalid-junos-statement", "Unterminated configuration block or statement.", Ref(source.name, line))


class JunosAdapter:
    def parse(self, source: Source) -> tuple[Device | None, list[Diagnostic]]:
        diags: list[Diagnostic] = []
        device = Device(_fallback(source), source.format, Ref(source.name), source.site)
        groups: dict[tuple[str, str], list[tuple[list[str], Ref]]] = {}
        bindings: list[tuple[str, str, Ref]] = []
        ases: dict[str, str] = {}
        host_seen = False
        for words, ref in _junos_statements(source, diags):
            if not words:
                continue
            if words[:2] == ["system", "host-name"] and len(words) == 3:
                device.name, device.ref = words[2], ref
                host_seen = True
                continue
            vrf, path = "", words
            if words[0] == "routing-instances" and len(words) > 2:
                vrf, path = words[1], words[2:]
                if path[0] == "instance-type" and len(path) == 2:
                    device.facts.append(Fact("vrf", vrf, ref))
                    device.facts.append(Fact("vrf-type", f"{vrf} {path[1]}", ref))
                    continue
                if path[0] == "interface" and len(path) == 2:
                    bindings.append((path[1], vrf, ref))
                    continue
                if path[0] == "route-distinguisher" and len(path) == 2:
                    device.facts.append(Fact("rd", f"{vrf} {path[1]}", ref))
                    continue
                if path[0] == "vrf-target" and len(path) in {2, 3}:
                    direction = "both" if len(path) == 2 else path[1]
                    device.facts.append(Fact("route-target", f"{vrf} {direction} {path[-1]}", ref))
                    continue
            if path[0] == "interfaces" and len(path) >= 3 and not vrf:
                if self._interface(device, path[1:], ref, diags):
                    continue
            if path[:2] == ["routing-options", "autonomous-system"] and len(path) >= 3:
                ases[vrf] = path[2]
                continue
            if path[:3] == ["protocols", "bgp", "group"] and len(path) >= 5:
                groups.setdefault((vrf, path[3]), []).append((path[4:], ref))
                continue
            if path[:2] in (["protocols", "ospf"], ["protocols", "ospf3"]):
                if len(path) >= 6 and path[2] == "area" and path[4] == "interface" and path[5] != "all":
                    port = device.interface(path[5], ref)
                    kind = "ospf-area" if path[1] == "ospf" else "ospf3-area"
                    port.put(kind, path[3], ref)
                    if path[6:] in (["passive"], ["disable"]):
                        port.put(kind + "-passive", "true", ref)
                    continue
            if path[:2] in (["protocols", "mpls"], ["protocols", "ldp"], ["protocols", "isis"],
                            ["protocols", "rsvp"], ["routing-options", "static"]):
                device.facts.append(Fact("-".join(path[:2]), vrf, ref))
                if path[:3] == ["protocols", "mpls", "interface"] and len(path) >= 4 and path[3] != "all":
                    device.interface(path[3], ref).put("mpls", "enabled", ref)
                continue
            _unknown(diags, " ".join(words), ref)
        for name, vrf, ref in bindings:
            device.interface(name, ref).put("vrf", vrf, ref)
        for (vrf, _), statements in groups.items():
            self._bgp(device, vrf, ases, statements, diags)
        if not host_seen:
            _notice(diags, "filename-identity", "Device name derived from source path.", device.ref)
        if not (host_seen or device.interfaces or device.peers):
            _notice(diags, "no-device-facts", "No supported device identity or interface declarations.", device.ref)
            return None, diags
        return device, diags

    @staticmethod
    def _interface(device: Device, path: list[str], ref: Ref,
                   diags: list[Diagnostic]) -> bool:
        name, tail = path[0], path[1:]
        parent = device.interface(name, ref)
        if tail[:1] == ["unit"] and len(tail) > 2:
            port = device.interface(f"{name}.{tail[1]}", ref)
            port.put("parent", name, ref)
            tail = tail[2:]
        else:
            port = parent
        if tail[:1] == ["description"]:
            port.put("description-present", "true", ref)
        elif tail == ["disable"]:
            port.put("admin", "down", ref)
        elif tail[:1] == ["vlan-id"] and len(tail) == 2:
            port.put("dot1q", tail[1], ref)
        elif len(tail) >= 4 and tail[:2] in (["family", "inet"], ["family", "inet6"]) and tail[2] == "address":
            if len(tail) == 4 or tail[4] in {"primary", "preferred"}:
                _address(port, tail[3], "", ref, diags)
            else:
                return False
        elif tail[:2] in (["gigether-options", "802.3ad"], ["ether-options", "802.3ad"]) and len(tail) == 3:
            port.put("lag-port", tail[2], ref)
        elif tail[:2] == ["family", "ethernet-switching"]:
            if tail[2:3] in (["interface-mode"], ["port-mode"]) and len(tail) == 4:
                port.put("switchport-mode", tail[3], ref)
            elif tail[2:4] == ["vlan", "members"]:
                for member in tail[4:]:
                    port.put("junos-vlan-member", member, ref)
            else:
                return False
        elif tail[:1] == ["tunnel"] and len(tail) >= 3 and tail[1] in {"source", "destination"}:
            port.put("tunnel-" + tail[1], tail[2], ref)
        else:
            return False
        return True

    @staticmethod
    def _bgp(device: Device, vrf: str, ases: dict[str, str],
             statements: list[tuple[list[str], Ref]], diags: list[Diagnostic]) -> None:
        attrs: dict[str, tuple[str, Ref]] = {}
        neighbors: dict[str, list[tuple[list[str], Ref]]] = {}
        for tail, ref in statements:
            if tail[0] == "neighbor" and len(tail) >= 2:
                try:
                    address = _ip(tail[1])
                except ValueError:
                    _notice(diags, "unmodeled-bgp-neighbor", "Non-address neighbor.", ref)
                    continue
                neighbors.setdefault(address, []).append((tail[2:], ref))
            elif tail[0] in {"local-address", "peer-as", "local-as", "type", "shutdown"}:
                attrs[tail[0]] = (tail[1] if len(tail) > 1 else "true", ref)
            else:
                _unknown(diags, " ".join(tail), ref)
        for address, entries in neighbors.items():
            effective = dict(attrs)
            for tail, ref in entries:
                if tail and tail[0] in {"local-address", "peer-as", "local-as", "shutdown"}:
                    effective[tail[0]] = (tail[1] if len(tail) > 1 else "true", ref)
            local_as = effective.get("local-as", (ases.get(vrf, ases.get("", "")), None))[0]
            remote_as = effective.get("peer-as", ("", None))[0]
            if not remote_as and effective.get("type", ("", None))[0] == "internal":
                remote_as = local_as
            device.peers.append(Peer(
                vrf, address, local_as, entries[0][1], remote_as,
                effective.get("local-address", ("", None))[0], "shutdown" not in effective,
                [ref for _, ref in entries] + [ref for _, ref in effective.values()],
            ))


_CLI = CliAdapter()
_JUNOS = JunosAdapter()
ADAPTERS: dict[str, Adapter] = {
    "ios-like": _CLI, "ios": _CLI, "ios-xe": _CLI, "ios-xr": _CLI,
    "nxos": _CLI, "eos": _CLI, "frr": _CLI, "junos": _JUNOS, "junos-set": _JUNOS,
}


# --- io ---

"""Local file ingestion and Batfish Layer-1 evidence interchange."""


import json
from hashlib import sha256
from pathlib import Path



_CONFIG_EXTENSIONS = {".cfg", ".conf", ".txt", ".config", ".ios", ".junos", ".set", ".frr"}


def read_sources(root: Path, *, forced_format: str = "auto", site: str = "") -> list[Source]:
    if root.is_file():
        paths, base = [root], root.parent
    elif root.is_dir():
        candidates = list(root.rglob("*"))
        paths = sorted(p for p in candidates if p.is_file() and not p.is_symlink() and
                       (p.suffix.lower() in _CONFIG_EXTENSIONS or not p.suffix) and
                       all(not part.startswith(".") for part in p.relative_to(root).parts))
        base = root
    else:
        raise ValueError(f"Input does not exist: {root}")
    if not paths:
        raise ValueError(f"No configuration files found: {root}")
    sources = []
    for path in paths:
        name = path.relative_to(base).as_posix()
        try:
            sources.append(Source(name, _read_text(path), forced_format, site))
        except UnicodeError:
            sources.append(Source(name, "", "undecodable", site, sha256(path.read_bytes()).hexdigest()))
    return sources


def _read_text(path: Path) -> str:
    data = path.read_bytes()
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        return data.decode("utf-16")
    return data.decode("utf-8-sig")


def batfish_layer1(source: Source) -> list[Observation]:
    """Read the Batfish topology envelope or its legacy bare edge array."""
    data = json.loads(source.text)
    rows = data.get("edges") if isinstance(data, dict) else data
    if not isinstance(rows, list):
        raise ValueError("Expected a Batfish Layer-1 edge array.")
    observations = []
    for index, row in enumerate(rows):
        try:
            ports = [Port(row[side]["hostname"], row[side]["interfaceName"]) for side in ("node1", "node2")]
            if not all(isinstance(value, str) and value.strip()
                       for port in ports for value in (port.device, port.interface)):
                raise ValueError
        except (KeyError, TypeError, ValueError) as error:
            raise ValueError(f"Invalid Batfish Layer-1 edge at index {index}.") from error
        pointer = f"/edges/{index}" if isinstance(data, dict) else f"/{index}"
        observations.append(Observation(*ports, Ref(source.name, pointer=pointer), "batfish-layer1-input"))
    return observations


def openconfig_lldp(source: Source, local_device: str) -> list[Observation]:
    """Read a local device's RFC 7951 OpenConfig LLDP state export."""
    data = json.loads(source.text)
    if not isinstance(data, dict) or not local_device.strip():
        raise ValueError("Expected an OpenConfig LLDP object and a local device name.")
    for key in ("openconfig-lldp:lldp", "lldp"):
        if key in data:
            return _lldp_interfaces(data[key], source.name, local_device, f"/{key}")
    return _lldp_interfaces(data, source.name, local_device, "")


def _lldp_interfaces(data: dict, name: str, device: str, root: str) -> list[Observation]:
    observations = []
    try:
        for i, interface in enumerate(data["interfaces"]["interface"]):
            local_port = interface["name"]
            for j, neighbor in enumerate(interface.get("neighbors", {}).get("neighbor", [])):
                state = neighbor["state"]
                remote = state.get("system-name")
                remote_port = state.get("port-id")
                # A MAC address or arbitrary local ID cannot identify a named port.
                subtype = state.get("port-id-type", "").split(":")[-1]
                if subtype != "INTERFACE_NAME":
                    continue
                if not all(isinstance(value, str) and value.strip() for value in (local_port, remote, remote_port)):
                    continue
                pointer = f"{root}/interfaces/interface/{i}/neighbors/neighbor/{j}/state"
                observations.append(Observation(Port(device, local_port), Port(remote, remote_port),
                                                Ref(name, pointer=pointer), "openconfig-lldp"))
    except (AttributeError, KeyError, TypeError) as error:
        raise ValueError("Malformed OpenConfig LLDP interface or neighbor data.") from error
    return observations


# --- engine ---

"""Deterministic reconstruction rules over normalized configuration facts."""


from collections import defaultdict
from dataclasses import asdict, dataclass, replace
from ipaddress import ip_address, ip_interface
from itertools import product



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


# --- wan ---

"""Conservative WAN relationships for the portable evidence graph."""

from collections import defaultdict
from dataclasses import replace
from ipaddress import ip_address, ip_interface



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


# --- document ---

"""Serializable diagram data, reconstruction projection, layout, and exports."""

from collections import defaultdict, deque
from hashlib import sha256
from html import escape
from math import ceil, cos, isfinite, sin, sqrt, tau
from pathlib import Path
from uuid import uuid4
import csv
import json
import os
import tempfile

FORMAT = "topology-mapper-portable/1"
COLORS = {"physical": "#8a96a8", "bgp": "#f08a3a", "ospf": "#4fbf7a",
          "l3": "#6aa7ff", "tunnel": "#a77cf2", "vlan": "#2fb8a6",
          "manual": "#c5cdd8", "other": "#8794a8"}
GLYPHS = {
    "Router": [[[7, 18], [29, 18]], [[18, 7], [18, 29]],
               [[24, 13], [29, 18], [24, 23]], [[13, 24], [18, 29], [23, 24]]],
    "Switch": [[[7, 13], [29, 13], [24, 8]], [[29, 23], [7, 23], [12, 28]]],
    "Firewall": [[[6, 10], [30, 10], [30, 26], [6, 26], [6, 10]],
                 [[6, 18], [30, 18]], [[14, 10], [14, 18]], [[22, 18], [22, 26]]],
    "Host": [[[7, 8], [29, 8], [29, 23], [7, 23], [7, 8]], [[18, 23], [18, 28]],
             [[12, 28], [24, 28]]],
}


def new_view(name):
    return {"name":name, "positions":{}, "hidden":[], "pinned":[], "route":"Orthogonal"}


def new_project():
    return {"format":FORMAT, "nodes":{}, "edges":{}, "views":[new_view("Topology")],
            "glyphs":{}, "sources":[], "observations":[], "diagnostics":[]}


def entity_id():
    return uuid4().hex


def atomic_text(path, writer):
    path = Path(path)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", newline="", delete=False,
                                     dir=path.parent) as stream:
        staging = Path(stream.name)
        try:
            writer(stream)
            stream.close()
            os.replace(staging, path)
        finally:
            staging.unlink(missing_ok=True)


def save_project(path, project):
    atomic_text(path, lambda out: json.dump(project, out, ensure_ascii=False, indent=2, allow_nan=False))


def read_project(path):
    with Path(path).open(encoding="utf-8-sig") as stream:
        data = json.load(stream)
    if not isinstance(data, dict) or data.get("format") != FORMAT:
        raise ValueError("This file is not a portable project. Use Import Graph for graph JSON.")
    if not all(isinstance(data.get(key), kind) for key, kind in
               (("nodes", dict), ("edges", dict), ("views", list), ("glyphs", dict),
                ("sources", list), ("observations", list), ("diagnostics", list))) or not data["views"]:
        raise ValueError("Missing project collections.")
    for view in data["views"]:
        if not isinstance(view, dict) or not isinstance(view.get("positions"), dict):
            raise ValueError("Invalid project view.")
        for point in view["positions"].values():
            if not valid_point(point):
                raise ValueError("Invalid drawing coordinate.")
    if any(not isinstance(e, dict) or e.get("a") not in data["nodes"] or e.get("b") not in data["nodes"]
           for e in data["edges"].values()) or any(not isinstance(n, dict) for n in data["nodes"].values()):
        raise ValueError("Invalid diagram object or missing link endpoint.")
    for name, strokes in data["glyphs"].items():
        validate_glyph(name, strokes)
    return data


def valid_point(point):
    return (isinstance(point, (list, tuple)) and len(point) == 2
            and all(type(v) in {int, float} and abs(v) <= 1e8 and isfinite(v) for v in point))


def validate_glyph(name, strokes):
    if (not isinstance(name, str) or not name or name in GLYPHS or not isinstance(strokes, list)
            or not 1 <= len(strokes) <= 128 or any(not isinstance(line, list) or not 2 <= len(line) <= 256
            or any(not valid_point(p) or any(not 0 <= v <= 36 for v in p) for p in line) for line in strokes)):
        raise ValueError("Icon requires a unique name and line strokes using coordinates from 0 through 36.")


def layer(kind):
    return next((name for name in ("bgp", "ospf", "tunnel", "vlan")
                 if name in kind), "physical" if kind == "physical" else
                "l3" if "prefix" in kind or kind == "routed-adjacency" else "other")


def import_graph(project, graph):
    nodes = {node["id"]:node for node in graph["nodes"]}
    identities = {key: "source:" + node["data"]["ref"]["source"]
                  for key,node in nodes.items() if node["kind"] == "device"
                  and node.get("data", {}).get("ref", {}).get("source")}
    def visible(key):
        node = nodes[key]
        device = node.get("data", {}).get("device")
        return identities.get(device or key, device or key)
    for key, node in nodes.items():
        target = visible(key)
        if key in identities or target == key:
            existing = project["nodes"].get(target, {})
            project["nodes"][target] = {**existing, "label":existing.get("label", node["label"]),
                                        "kind":"device", "icon":existing.get("icon", "Router"),
                                        "origin":"import", "facts":node}
    for key, node in nodes.items():
        target = visible(key)
        if target in project["nodes"] and key != target and key not in identities:
            project["nodes"][target].setdefault("ports", {})[key] = node
    for edge in graph["edges"]:
        a, b = visible(edge["a"]), visible(edge["b"])
        if a == b or a not in project["nodes"] or b not in project["nodes"]:
            continue
        token = json.dumps([edge["kind"], edge["a"], edge["b"], edge["rule"]])
        key = "evidence:" + sha256(token.encode()).hexdigest()[:24]
        existing = project["edges"].get(key, {})
        project["edges"][key] = {**edge, **{k:v for k,v in existing.items()
                                          if k in {"label", "route", "waypoints"}},
                                 "a":a, "b":b, "layer":layer(edge["kind"]), "origin":"import"}
    project["diagnostics"] = graph["diagnostics"]


def layout_positions(nodes, edges, algorithm):
    nodes = sorted(nodes)
    columns = max(1, ceil(sqrt(len(nodes))))
    if algorithm == "Circle":
        radius = max(100, len(nodes) * 24)
        return {key:(radius + radius*cos(tau*i/len(nodes)), radius + radius*sin(tau*i/len(nodes)))
                for i,key in enumerate(nodes)}
    if algorithm == "Hierarchy":
        neighbours = defaultdict(set)
        for e in edges:
            neighbours[e["a"]].add(e["b"])
            neighbours[e["b"]].add(e["a"])
        groups = defaultdict(list)
        visited = set()
        for seed in sorted(nodes, key=lambda key:(-len(neighbours[key]), key)):
            if seed in visited:
                continue
            queue = deque([(seed, 0)])
            visited.add(seed)
            while queue:
                key, depth = queue.popleft()
                groups[depth].append(key)
                for child in sorted(neighbours[key] - visited):
                    visited.add(child)
                    queue.append((child, depth+1))
        return {key:(i*150, depth*105) for depth, keys in groups.items() for i,key in enumerate(keys)}
    return {key:((i%columns)*150, (i//columns)*105) for i,key in enumerate(nodes)}


def route_points(a, b, mode, waypoints=(), offset=0):
    x, y = a
    u, v = b
    if waypoints:
        return [a, *waypoints, b], False
    if mode == "Curve":
        return [a, ((x+u)/2+offset, y), ((x+u)/2+offset, v), b], True
    if mode == "Orthogonal":
        mid = (x+u)/2+offset
        if abs(y-v) < 1:
            return [a, (x, y+30+offset), (u, v+30+offset), b], False
        if abs(x-u) < 1:
            return [a, (x+30+offset,y), (u+30+offset,v), b], False
        return [a, (mid,y), (mid,v), b], False
    if offset:
        return [a, ((x+u)/2+offset, (y+v)/2+offset), b], False
    return [a, b], False


def scene(project, view):
    pos = view["positions"]
    bundles = defaultdict(list)
    for key,e in project["edges"].items():
        if e["a"] in pos and e["b"] in pos and e["layer"] not in view["hidden"]:
            bundles[tuple(sorted((e["a"],e["b"])))].append((key,e))
    for items in bundles.values():
        for index, (key,e) in enumerate(items):
            offset = (index-(len(items)-1)/2)*13
            yield key, e, *route_points(pos[e["a"]], pos[e["b"]], e.get("route") or view["route"],
                                         e.get("waypoints", ()), offset)


def export_csv(path, project):
    def rows(stream):
        writer = csv.writer(stream)
        writer.writerow(("Layer","From","To","Status","Rule","Evidence"))
        for e in project["edges"].values():
            fields = [e["layer"],project["nodes"][e["a"]]["label"],project["nodes"][e["b"]]["label"],
                      e["status"], e.get("rule",""),json.dumps(e.get("refs", []),ensure_ascii=False)]
            writer.writerow("'" + x if x.startswith(("=", "+", "-", "@", "\t", "\r")) else x for x in fields)
    atomic_text(path, rows)


def export_svg(path, project, view, font):
    pos = view["positions"]
    xs, ys = zip(*pos.values()) if pos else ([0],[0])
    x,y=min(xs)-70,min(ys)-65
    width,height=max(xs)-x+160,max(ys)-y+100
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x} {y} {width} {height}" width="{width}" height="{height}">',
           f'<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="#fff"/>']
    for _,e,points,smooth in scene(project,view):
        coords = " ".join(f"{x},{y}" for x,y in points)
        dash = ' stroke-dasharray="6 4"' if e["status"] in {"candidate","ambiguous","unresolved"} else ""
        if smooth:
            svg.append(f'<path d="M {points[0][0]},{points[0][1]} C {" ".join(coords.split()[1:])}" fill="none" stroke="{COLORS[e["layer"]]}"{dash}/>')
        else:
            svg.append(f'<polyline points="{coords}" fill="none" stroke="{COLORS[e["layer"]]}"{dash}/>')
    glyphs = {**GLYPHS, **project["glyphs"]}
    for key,(x,y) in pos.items():
        n=project["nodes"].get(key)
        if not n:
            continue
        if n.get("kind") in {"boundary","group"}:
            width,height=n.get("size",[200,130])
            svg.append(f'<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="none" stroke="#64738a" stroke-dasharray="6 4"/>')
        if n.get("kind") == "device":
            svg.append(f'<rect x="{x-18}" y="{y-18}" width="36" height="36" rx="5" fill="#e8edf3" stroke="#66768b"/>')
            for line in glyphs.get(n.get("icon"), GLYPHS["Router"]):
                points = " ".join(f"{x+u-18},{y+v-18}" for u,v in line)
                svg.append(f'<polyline points="{points}" fill="none" stroke="#26354a" stroke-width="2"/>')
        svg.append(f'<text x="{x}" y="{y+34}" text-anchor="middle" font-family="{escape(font, quote=True)}" font-size="12">{escape(n["label"])}</text>')
    svg.append("</svg>")
    atomic_text(path, lambda stream: stream.write("\n".join(svg)+"\n"))


# --- ui ---

"""Native offline diagram editor."""

from copy import deepcopy
from dataclasses import asdict, replace
from pathlib import Path
from queue import SimpleQueue, Empty
from threading import Thread
import argparse
import json
import tkinter as tk
from tkinter import filedialog, font, messagebox, simpledialog, ttk


BG, PANEL, BORDER, FG = "#0f1217", "#151a21", "#2b3440", "#dce4ee"


def decode_observation(item):
    return Observation(Port(**item["a"]), Port(**item["b"]), Ref(**item["ref"]), item["method"])


class Editor:
    def __init__(self, root):
        self.root = root
        self.project = new_project()
        self.index, self.path = 0, None
        self.offset, self.zoom = (220,150), 1.0
        self.selected = self.drag = self.link_start = None
        self.pan = None
        self.undo, self.redo = [], []
        self.dirty = self.busy = False
        self.results = SimpleQueue()
        self.tool = tk.StringVar(value="Select")
        self.algorithm = tk.StringVar(value="Grid")
        self.status = tk.StringVar()
        self.view_name = tk.StringVar()
        self.family = tk.StringVar(value=font.nametofont("TkDefaultFont").actual("family"))
        self.visibility = {key:tk.BooleanVar(value=True) for key in COLORS}
        self.outline_rows = []
        root.title("Topology Mapper · Portable")
        root.geometry("1280x760")
        root.minsize(840,520)
        style = ttk.Style(root)
        style.theme_use("clam")
        style.configure(".", background=PANEL, foreground=FG, fieldbackground=BG)
        style.configure("TButton", padding=(5,4))
        style.map("TButton", background=[("active", BORDER)])
        root.configure(bg=PANEL)
        menubar = tk.Menu(root)
        root.configure(menu=menubar)
        for title, actions in (
            ("File", [("New",self.new),("Open project…",self.open),("Save",self.save),
                      ("Save as…",lambda:self.save(True)),("Import configurations…",self.configs),
                      ("Import configuration folder…",lambda:self.configs(True)),
                      ("Import Batfish Layer 1…",lambda:self.evidence(False)),
                      ("Import OpenConfig LLDP…",lambda:self.evidence(True)),
                      ("Import graph JSON…",self.graph),("Export SVG…",lambda:self.export("svg")),
                      ("Export link CSV…",lambda:self.export("csv")),("Export graph JSON…",lambda:self.export("json"))]),
            ("Edit", [("Undo",self.do_undo),("Redo",lambda:self.do_undo(True)),("Edit selection…",self.edit),
                      ("Pin or unpin",self.pin),("Duplicate",self.duplicate),("Delete",self.delete),
                      ("Import vector icon…",self.icon)]),
            ("View", [("New view…",self.add_view),("Fit diagram",self.fit),("Findings",self.findings)])):
            menu = tk.Menu(menubar, tearoff=False)
            for label, action in actions:
                menu.add_command(label=label, command=lambda a=action:self.safe(a))
            menubar.add_cascade(label=title, menu=menu)
        bar = ttk.Frame(root, padding=5)
        bar.pack(fill="x")
        for label in ("Select","Pan","Device","Link","Note","Boundary","Group"):
            ttk.Radiobutton(bar,text=label,variable=self.tool,value=label).pack(side="left",padx=4)
        ttk.Combobox(bar,textvariable=self.algorithm,values=("Grid","Hierarchy","Circle"),
                     width=10,state="readonly").pack(side="left",padx=(14,3))
        ttk.Button(bar,text="Layout",command=self.layout).pack(side="left")
        ttk.Button(bar,text="Fit",command=self.fit).pack(side="left",padx=4)
        self.views = ttk.Combobox(bar,textvariable=self.view_name,state="readonly",width=15)
        self.views.pack(side="right")
        self.views.bind("<<ComboboxSelected>>",self.switch_view)
        pane=ttk.Panedwindow(root,orient="horizontal")
        pane.pack(fill="both",expand=True)
        left,right=ttk.Frame(pane,padding=7),ttk.Frame(pane,padding=7)
        self.canvas=tk.Canvas(pane,bg=BG,highlightthickness=0)
        pane.add(left,weight=0)
        pane.add(self.canvas,weight=4)
        pane.add(right,weight=0)
        ttk.Label(left,text="MODEL").pack(anchor="w")
        self.query=tk.StringVar()
        ttk.Entry(left,textvariable=self.query,width=19).pack(fill="x",pady=5)
        self.query.trace_add("write",lambda *_:self.refresh_outline())
        self.outline=tk.Listbox(left,width=19,height=15,bg=BG,fg=FG,highlightthickness=0,
                                selectbackground="#344259",exportselection=False)
        self.outline.pack(fill="both",expand=True)
        self.outline.bind("<<ListboxSelect>>",self.outline_pick)
        ttk.Label(left,text="LAYERS").pack(anchor="w",pady=(10,3))
        for name,var in self.visibility.items():
            ttk.Checkbutton(left,text=name.upper(),variable=var,command=self.toggle_layer).pack(anchor="w")
        ttk.Label(right,text="INSPECTOR").pack(anchor="w")
        self.inspector=tk.Text(right,bg=BG,fg=FG,width=34,wrap="word",relief="flat",
                               font="TkFixedFont",state="disabled")
        self.inspector.pack(fill="both",expand=True,pady=5)
        ttk.Button(right,text="Edit selection",command=lambda:self.safe(self.edit)).pack(fill="x")
        self.routing=ttk.Combobox(right,values=("Orthogonal","Direct","Curve"),state="readonly")
        self.routing.pack(fill="x",pady=4)
        self.routing.bind("<<ComboboxSelected>>",self.change_route)
        self.fonts=ttk.Combobox(right,textvariable=self.family,state="readonly",
                                values=sorted(set(font.families(root))))
        self.fonts.pack(fill="x")
        self.fonts.bind("<<ComboboxSelected>>",lambda _:self.render())
        ttk.Button(right,text="Findings",command=self.findings).pack(fill="x",pady=4)
        ttk.Label(root,textvariable=self.status,padding=(7,3)).pack(fill="x")
        for event, action in (("<Button-1>",self.press),("<B1-Motion>",self.motion),
                              ("<ButtonRelease-1>",self.release),("<Double-Button-1>",lambda _:self.safe(self.edit)),
                              ("<MouseWheel>",self.wheel),("<Button-4>",self.wheel),("<Button-5>",self.wheel),
                              ("<Configure>",lambda _:self.render())):
            self.canvas.bind(event,action)
        for event, action in (("<Control-s>",self.save),("<Control-o>",self.open),("<Control-z>",self.do_undo),
                              ("<Control-y>",lambda:self.do_undo(True)),("<Control-d>",self.duplicate)):
            root.bind(event,lambda _,a=action:self.safe(a))
        self.canvas.bind("<Delete>",lambda _:self.delete())
        root.protocol("WM_DELETE_WINDOW",self.close)
        root.after(75,self.poll)
        self.refresh()

    @property
    def view(self):
        return self.project["views"][self.index]

    def safe(self, action):
        try:
            return action()
        except (OSError, ValueError, KeyError, TypeError, tk.TclError) as error:
            messagebox.showerror("Topology Mapper",str(error),parent=self.root)
            return False

    def checkpoint(self):
        self.undo.append(deepcopy(self.project))
        del self.undo[:-12]
        self.redo.clear()
        self.dirty=True

    def do_undo(self, redo=False):
        source,dest=(self.redo,self.undo) if redo else (self.undo,self.redo)
        if source:
            dest.append(self.project)
            self.project=source.pop()
            self.index=min(self.index,len(self.project["views"])-1)
            self.selected=None
            self.dirty=True
            self.refresh()

    def refresh_outline(self):
        query=self.query.get().casefold()
        self.outline_rows=[key for key,n in sorted(self.project["nodes"].items(),
                                                  key=lambda item:item[1]["label"].casefold())
                           if query in n["label"].casefold()]
        self.outline.delete(0,"end")
        for key in self.outline_rows:
            self.outline.insert("end",self.project["nodes"][key]["label"])

    def refresh(self):
        self.views.configure(values=[view["name"] for view in self.project["views"]])
        self.views.current(self.index)
        for key,var in self.visibility.items():
            var.set(key not in self.view["hidden"])
        self.refresh_outline()
        self.inspect()
        self.render()

    def inspect(self):
        item=self.project["nodes"].get(self.selected) or self.project["edges"].get(self.selected)
        content="Select an object to inspect its facts and evidence."
        if item:
            content=json.dumps(item,ensure_ascii=False,indent=2)
            snippets=[]
            lines={s["name"]:s["text"].splitlines() for s in self.project["sources"]}
            for ref in item.get("refs",()):
                row=ref.get("line")
                source=ref.get("source")
                if isinstance(row,int) and 0 < row <= len(lines.get(source,())):
                    snippets.append(f'{source}:{row}\n{lines[source][row-1]}')
            if snippets:
                content += "\n\n" + "\n\n".join(snippets)
        self.inspector.configure(state="normal")
        self.inspector.delete("1.0","end")
        self.inspector.insert("1.0",content)
        self.inspector.configure(state="disabled")
        self.routing.set(item.get("route") or self.view["route"] if item else self.view["route"])

    def outline_pick(self,_):
        if self.outline.curselection():
            self.selected=self.outline_rows[self.outline.curselection()[0]]
            self.inspect()
            self.render()

    def screen(self,point):
        x,y=point
        return x*self.zoom+self.offset[0],y*self.zoom+self.offset[1]

    def world(self,x,y):
        return (x-self.offset[0])/self.zoom,(y-self.offset[1])/self.zoom

    def render(self):
        c=self.canvas
        c.delete("all")
        width,height=c.winfo_width(),c.winfo_height()
        step=max(24,int(32*self.zoom))
        for x in range(int(self.offset[0])%step,width,step):
            for y in range(int(self.offset[1])%step,height,step):
                c.create_line(x,y,x+1,y,fill=BORDER)
        nodes,pos=self.project["nodes"],self.view["positions"]
        face=(self.family.get(),max(7,min(23,round(10*self.zoom))))
        for key,(x,y) in pos.items():
            n=nodes.get(key)
            if not n or n["kind"] not in {"group","boundary"}:
                continue
            w,h=n.get("size",[200,130])
            a,b=self.screen((x,y)),self.screen((x+w,y+h))
            c.create_rectangle(*a,*b,fill="#17202b",outline="#6aa7ff" if key==self.selected else BORDER,
                               dash=(6,3),tags=(key,))
            c.create_text(a[0]+9,a[1]+13,text=n["label"],fill="#a6b4c6",anchor="w",font=face,tags=(key,))
        for key,e,points,smooth in scene(self.project,self.view):
            points=[self.screen(point) for point in points]
            c.create_line(*[v for point in points for v in point],fill=COLORS[e["layer"]],
                          width=3 if key==self.selected else 2, smooth="raw" if smooth else False,
                          dash=(6,4) if e["status"] in {"candidate","ambiguous","unresolved"} else (),
                          arrow="last" if e.get("directed") else "none",tags=(key,))
            if e.get("label"):
                x,y=points[len(points)//2]
                c.create_text(x+7,y-12,text=e["label"],fill=FG,font=face,tags=(key,))
        for key,point in pos.items():
            n=nodes.get(key)
            if not n or n["kind"] in {"group","boundary"}:
                continue
            x,y=self.screen(point)
            if not (-140<=x<=width+140 and -70<=y<=height+70):
                continue
            radius=18*self.zoom
            border="#6aa7ff" if key in (self.selected,self.link_start) else BORDER
            if n["kind"]=="device":
                c.create_rectangle(x-radius,y-radius,x+radius,y+radius,fill="#253244",
                                   outline=border,width=2,tags=(key,))
                icon=n.get("icon")
                glyph=self.project["glyphs"].get(icon) or GLYPHS.get(icon,GLYPHS["Router"])
                for line in glyph:
                    c.create_line(*[coord for u,v in line for coord in
                                     (x+(u-18)*self.zoom,y+(v-18)*self.zoom)],fill=FG,width=1.5,tags=(key,))
            c.create_text(x,y+(radius+12 if n["kind"]=="device" else 0),text=n["label"],
                          fill="#e8b23a" if n["kind"]=="note" else FG,font=face,tags=(key,))
        self.status.set(f'Offline   |   {len(nodes)} objects   {len(self.project["edges"])} links   '
                        f'{len(self.project["diagnostics"])} findings   |   {self.zoom:.0%}'
                        + ("   |   Importing…" if self.busy else "   |   Unsaved" if self.dirty else ""))

    def pick(self,x,y):
        for canvas_id in reversed(self.canvas.find_overlapping(x-4,y-4,x+4,y+4)):
            tags=self.canvas.gettags(canvas_id)
            if tags:
                return tags[0]
        return None

    def press(self,event):
        self.canvas.focus_set()
        key=self.pick(event.x,event.y)
        tool=self.tool.get()
        if tool=="Pan":
            self.pan=(event.x,event.y,*self.offset)
            return
        if tool in {"Device","Note","Boundary","Group"}:
            label=simpledialog.askstring(tool,"Name or annotation",parent=self.root)
            if label:
                self.checkpoint()
                key=entity_id()
                self.project["nodes"][key]={"label":label,"kind":tool.lower(),"origin":"manual","icon":"Router"}
                self.view["positions"][key]=self.world(event.x,event.y)
                self.selected=key
                self.refresh()
            return
        if tool=="Link":
            if key in self.project["nodes"] and key != self.link_start:
                if self.link_start in self.project["nodes"]:
                    a,b=self.link_start,key
                    self.checkpoint()
                    edge=entity_id()
                    self.project["edges"][edge]={"a":a,"b":b,"layer":"manual","status":"asserted","origin":"manual"}
                    self.selected=edge
                    self.link_start=None
                    self.refresh()
                else:
                    self.link_start=key
                    self.render()
            return
        self.selected=key
        if key in self.view["positions"] and key not in self.view["pinned"]:
            x,y=self.world(event.x,event.y)
            u,v=self.view["positions"][key]
            self.drag=(key,x-u,y-v,False)
        self.inspect()
        self.render()

    def motion(self,event):
        if self.pan:
            x,y,u,v=self.pan
            self.offset=(u+event.x-x,v+event.y-y)
            self.render()
        elif self.drag:
            key,dx,dy,moved=self.drag
            if not moved:
                self.checkpoint()
                self.drag=(key,dx,dy,True)
            x,y=self.world(event.x,event.y)
            self.view["positions"][key]=(x-dx,y-dy)
            self.render()

    def release(self,_):
        self.drag=self.pan=None

    def wheel(self,event):
        x,y=self.world(event.x,event.y)
        up=event.num==4 or event.delta>0
        self.zoom=max(.15,min(3,self.zoom*(1.125 if up else 1/1.125)))
        self.offset=(event.x-x*self.zoom,event.y-y*self.zoom)
        self.render()

    def fit(self):
        points=self.view["positions"].values()
        if points:
            xs,ys=zip(*points)
            self.zoom=max(.15,min(1.4,(self.canvas.winfo_width()-100)/max(1,max(xs)-min(xs)),
                                     (self.canvas.winfo_height()-100)/max(1,max(ys)-min(ys))))
            self.offset=(50-min(xs)*self.zoom,50-min(ys)*self.zoom)
        self.render()

    def layout(self):
        self.checkpoint()
        self.place(False)
        self.fit()

    def place(self,missing_only):
        positions=layout_positions(self.project["nodes"],self.project["edges"].values(),self.algorithm.get())
        for key,point in positions.items():
            if key not in self.view["pinned"] and (not missing_only or key not in self.view["positions"]):
                if not missing_only and self.project["nodes"][key]["kind"] in {"boundary","group","note"}:
                    continue
                self.view["positions"][key]=point

    def switch_view(self,_):
        self.index=self.views.current()
        self.selected=self.link_start=None
        self.refresh()
        self.fit()

    def add_view(self):
        label=simpledialog.askstring("View","Name",parent=self.root)
        if label:
            self.checkpoint()
            view=new_view(label)
            view["positions"]=deepcopy(self.view["positions"])
            self.project["views"].append(view)
            self.index=len(self.project["views"])-1
            self.refresh()

    def toggle_layer(self):
        self.checkpoint()
        self.view["hidden"]=[key for key,var in self.visibility.items() if not var.get()]
        self.render()

    def change_route(self,_):
        self.checkpoint()
        selected=self.project["edges"].get(self.selected)
        if selected:
            selected["route"]=self.routing.get()
        else:
            self.view["route"]=self.routing.get()
        self.render()

    def edit(self):
        item=self.project["nodes"].get(self.selected) or self.project["edges"].get(self.selected)
        if not item:
            return
        if self.selected in self.project["nodes"] and item["kind"]=="device":
            prompt="Label and optional icon, separated by |\n"+", ".join([*GLYPHS,*self.project["glyphs"]])
            initial=item["label"]+" | "+item.get("icon","Router")
        elif item.get("kind") in {"boundary","group"}:
            prompt="Label | width | height"
            initial=item["label"]+" | "+" | ".join(map(str,item.get("size",[200,130])))
        else:
            prompt,initial="Label",item.get("label","")
        value=simpledialog.askstring("Edit",prompt,initialvalue=initial,parent=self.root)
        if value is not None:
            parts=[part.strip() for part in value.split("|")]
            size=[float(part) for part in parts[1:]] if item.get("kind") in {"boundary","group"} else []
            if size and (len(size)!=2 or not all(1 <= v <= 100000 for v in size)):
                raise ValueError("Width and height must be between 1 and 100,000.")
            self.checkpoint()
            item["label"]=parts[0]
            if size:
                item["size"]=size
            if len(parts)>1 and item.get("kind")=="device" and parts[1] in (GLYPHS | self.project["glyphs"]):
                item["icon"]=parts[1]
            self.refresh()

    def icon(self):
        path=filedialog.askopenfilename(filetypes=[("Vector icon JSON","*.json")],parent=self.root)
        if path:
            icon=json.loads(Path(path).read_text(encoding="utf-8-sig"))
            validate_glyph(icon["name"],icon["strokes"])
            self.checkpoint()
            self.project["glyphs"][icon["name"]]=icon["strokes"]
            n=self.project["nodes"].get(self.selected)
            if n and n["kind"]=="device":
                n["icon"]=icon["name"]
            self.refresh()

    def pin(self):
        if self.selected in self.view["positions"]:
            self.checkpoint()
            pins=self.view["pinned"]
            if self.selected in pins:
                pins.remove(self.selected)
            else:
                pins.append(self.selected)
            self.render()

    def duplicate(self):
        key=self.selected
        if key in self.project["nodes"] and key in self.view["positions"]:
            self.checkpoint()
            copy=entity_id()
            self.project["nodes"][copy]={**deepcopy(self.project["nodes"][key]),"origin":"manual"}
            x,y=self.view["positions"][key]
            self.view["positions"][copy]=(x+45,y+45)
            self.selected=copy
            self.refresh()

    def delete(self):
        key=self.selected
        if key is None:
            return
        self.checkpoint()
        self.project["nodes"].pop(key,None)
        self.project["edges"]={i:e for i,e in self.project["edges"].items()
                               if i!=key and key not in (e["a"],e["b"])}
        for view in self.project["views"]:
            view["positions"].pop(key,None)
            if key in view["pinned"]:
                view["pinned"].remove(key)
        self.selected=self.link_start=None
        self.refresh()

    def confirm(self):
        if self.busy:
            messagebox.showinfo("Import running","Wait for the active import to finish.",parent=self.root)
            return False
        if self.dirty:
            answer=messagebox.askyesnocancel("Unsaved changes","Save this project before continuing?",parent=self.root)
            return answer is False or (answer is True and self.safe(self.save) is True)
        return True

    def new(self):
        if self.confirm():
            self.reset(new_project(),None)

    def close(self):
        if self.confirm():
            self.root.destroy()

    def reset(self,project,path):
        self.project,self.path=project,path
        self.index,self.selected,self.link_start=0,None,None
        self.undo.clear()
        self.redo.clear()
        self.dirty=False
        self.refresh()
        self.fit()

    def open(self):
        if self.confirm():
            path=filedialog.askopenfilename(filetypes=[("Portable project","*.json")],parent=self.root)
            if path:
                self.reset(read_project(path),path)

    def save(self,as_new=False):
        path=self.path
        if not path or as_new:
            path=filedialog.asksaveasfilename(defaultextension=".json",parent=self.root)
        if not path:
            return False
        save_project(path,self.project)
        self.path,self.dirty=path,False
        self.render()
        return True

    def configs(self,folder=False):
        if self.busy:
            return
        chosen=(filedialog.askdirectory(parent=self.root),) if folder else filedialog.askopenfilenames(parent=self.root)
        paths=[Path(p) for p in chosen if p]
        if paths:
            site=simpledialog.askstring("Routing scope","Site name (optional)",parent=self.root)
            if site is not None:
                self.start_import(paths,site)

    def evidence(self,lldp):
        if self.busy:
            return
        path=filedialog.askopenfilename(filetypes=[("Evidence JSON","*.json")],parent=self.root)
        if path:
            device=simpledialog.askstring("LLDP","Local device hostname",parent=self.root) if lldp else ""
            if device is not None:
                evidence=Source(Path(path).name,_read_text(Path(path)))
                rows=openconfig_lldp(evidence,device) if lldp else batfish_layer1(evidence)
                self.start_import([], "", rows)

    def start_import(self,paths,site,extra=()):
        self.busy=True
        existing=list(self.project["sources"])
        observations=[decode_observation(item) for item in self.project["observations"]]
        self.render()
        def worker():
            try:
                sources={item["name"]:Source(**item) for item in existing}
                for path in paths:
                    for source in read_sources(path,site=site):
                        identifier=f"{path.resolve()}::{source.name}"
                        sources[identifier]=replace(source,name=identifier)
                obs=[*observations,*extra]
                result=reconstruct_portable(list(sources.values()),obs).to_dict()
                self.results.put((result,[asdict(s) for s in sources.values()],[asdict(o) for o in obs]))
            except Exception as error:
                self.results.put(error)
        Thread(target=worker,daemon=True).start()

    def poll(self):
        try:
            result=self.results.get_nowait()
        except Empty:
            pass
        else:
            self.busy=False
            if isinstance(result,Exception):
                messagebox.showerror("Import failed",str(result),parent=self.root)
            else:
                graph,sources,observations=result
                self.checkpoint()
                import_graph(self.project,graph)
                self.project["sources"],self.project["observations"]=sources,observations
                self.place(True)
                self.refresh()
                self.fit()
        self.root.after(75,self.poll)

    def graph(self):
        path=filedialog.askopenfilename(filetypes=[("Evidence graph JSON","*.json")],parent=self.root)
        if path:
            data=json.loads(Path(path).read_text(encoding="utf-8-sig"))
            candidate=deepcopy(self.project)
            if data.get("schema_version")!=1:
                raise ValueError("Expected Python evidence graph schema 1.")
            import_graph(candidate,data)
            self.checkpoint()
            self.project=candidate
            self.place(True)
            self.refresh()
            self.fit()

    def findings(self):
        panel=tk.Toplevel(self.root)
        panel.title("Findings and unresolved evidence")
        panel.geometry("760x430")
        report=tk.Text(panel,bg=BG,fg=FG,wrap="word",font="TkFixedFont")
        report.pack(fill="both",expand=True)
        for item in self.project["diagnostics"]:
            refs=", ".join(f'{r["source"]}:{r.get("line") or r.get("pointer") or "—"}' for r in item["refs"])
            report.insert("end",f'{item["code"]}\n{item["detail"]}\n{refs}\n\n')
        report.configure(state="disabled")

    def export(self,kind):
        path=filedialog.asksaveasfilename(defaultextension="."+kind,parent=self.root)
        if path:
            if kind=="svg":
                export_svg(path,self.project,self.view,self.family.get())
            elif kind=="csv":
                export_csv(path,self.project)
            elif self.project["sources"]:
                graph=reconstruct_portable([Source(**row) for row in self.project["sources"]],
                                           [decode_observation(row) for row in self.project["observations"]])
                atomic_text(path,lambda out:out.write(graph.to_json()))
            else:
                raise ValueError("Import configuration sources to export an evidence graph.")


def main():
    parser=argparse.ArgumentParser(description="Offline Topology Mapper portable edition")
    parser.add_argument("configs",nargs="*",type=Path,help="Configuration files or folders")
    parser.add_argument("--site",default="")
    parser.add_argument("--graph",action="store_true",help="Write an evidence graph without opening Tk")
    parser.add_argument("--output","-o",type=Path)
    parser.add_argument("--batfish-layer1",type=Path)
    parser.add_argument("--lldp",action="append",nargs=2,metavar=("DEVICE","FILE"),default=[])
    args=parser.parse_args()
    if args.graph:
        sources=[Source(f"{path.resolve()}::{source.name}",source.text,source.format,source.site,source.input_digest)
                 for path in args.configs for source in read_sources(path,site=args.site)]
        observations = batfish_layer1(Source(str(args.batfish_layer1),_read_text(args.batfish_layer1))) if args.batfish_layer1 else []
        for device,path in args.lldp:
            observations.extend(openconfig_lldp(Source(path,_read_text(Path(path))),device))
        result=reconstruct_portable(sources,observations).to_json()
        if args.output:
            atomic_text(args.output,lambda out:out.write(result+"\n"))
        else:
            print(result)
        return
    root=tk.Tk()
    editor=Editor(root)
    if args.configs:
        editor.start_import(args.configs,args.site)
    root.mainloop()


if __name__ == "__main__":
    main()
