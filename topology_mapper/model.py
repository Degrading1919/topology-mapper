"""Vendor-neutral input, normalized facts, and versioned graph output."""

from __future__ import annotations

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
