"""Configuration adapters. Keep source locations through normalization."""

from __future__ import annotations

from dataclasses import dataclass
from ipaddress import IPv4Address, ip_address, ip_interface, ip_network
from pathlib import PurePosixPath
import re
import shlex
from typing import Protocol

from .model import Device, Diagnostic, Fact, Interface, Peer, Ref, Source, address_value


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
