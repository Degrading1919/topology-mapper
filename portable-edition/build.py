"""Generate the one-file deployment by concatenating readable Python modules."""

from argparse import ArgumentParser
from ast import ImportFrom, parse
from pathlib import Path

HERE = Path(__file__).resolve().parent
UPSTREAM = ("model", "parsers", "io", "engine")
LOCAL = ("wan", "document", "ui")
LOCAL_IMPORTS = {"wan", "document", "ui"}


def body(path):
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines(keepends=True)
    for node in reversed(parse(text).body):
        if isinstance(node, ImportFrom) and (node.level or node.module == "__future__"
                or node.module in LOCAL_IMPORTS or (node.module or "").startswith("topology_mapper.")):
            del lines[node.lineno-1:node.end_lineno]
    return "".join(lines).strip()


def main():
    parser = ArgumentParser()
    parser.add_argument("--repository", type=Path, default=HERE.parent)
    args = parser.parse_args()
    modules = [(args.repository / "topology_mapper" / f"{name}.py", name) for name in UPSTREAM]
    modules.extend((HERE / "src" / f"{name}.py", name) for name in LOCAL)
    parts = ['"""Topology Mapper Portable. Run with Python 3.11+ and Tk.\n'
             'Generated from the repository Python engine and portable edition modules.\n"""\n'
             'from __future__ import annotations\n']
    for path, name in modules:
        parts.append(f"# --- {name} ---\n\n" + body(path))
    output = "\n\n\n".join(parts) + "\n"
    parse(output)
    (HERE / "dist" / "topology_mapper_portable.py").write_text(output, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
