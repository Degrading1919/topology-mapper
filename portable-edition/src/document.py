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
