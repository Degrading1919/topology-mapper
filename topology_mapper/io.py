"""Local file ingestion and Batfish Layer-1 evidence interchange."""

from __future__ import annotations

import json
from hashlib import sha256
from pathlib import Path

from .model import Observation, Port, Ref, Source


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
