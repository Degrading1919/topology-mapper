"""Command line entry point for local reconstruction."""

import argparse
from pathlib import Path
import sys

from . import Source, batfish_layer1, openconfig_lldp, reconstruct
from .io import _read_text, read_sources
from .parsers import ADAPTERS


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="Configuration file or directory")
    parser.add_argument("-o", "--output", type=Path, help="Write graph to a new UTF-8 JSON file")
    parser.add_argument("--format", choices=["auto", *ADAPTERS], default="auto")
    parser.add_argument("--site", default="", help="Connected-prefix evidence scope for these inputs")
    parser.add_argument("--batfish-layer1", type=Path, help="Optional Batfish Layer-1 JSON evidence")
    parser.add_argument("--lldp", action="append", nargs=2, default=[], metavar=("DEVICE", "FILE"),
                        help="OpenConfig LLDP JSON for the named local device. Repeat for multiple devices.")
    args = parser.parse_args()
    try:
        sources = read_sources(args.input, forced_format=args.format, site=args.site)
        evidence_sources = []
        observations = []
        if args.batfish_layer1:
            source = Source(f"batfish-layer1:{args.batfish_layer1.name}",
                            _read_text(args.batfish_layer1), "batfish-layer1")
            evidence_sources.append(source)
            observations.extend(batfish_layer1(source))
        for index, (device, filename) in enumerate(args.lldp, 1):
            path = Path(filename)
            source = Source(f"openconfig-lldp:{index}:{path.name}", _read_text(path), "openconfig-lldp")
            evidence_sources.append(source)
            observations.extend(openconfig_lldp(source, device))
        graph = reconstruct(sources, observations)
        graph.sources.extend(source.manifest() for source in evidence_sources)
        result = graph.to_json() + "\n"
        if args.output:
            with args.output.open("x", encoding="utf-8", newline="\n") as output:
                output.write(result)
        else:
            sys.stdout.buffer.write(result.encode("utf-8"))
    except (OSError, ValueError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
