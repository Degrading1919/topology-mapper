# Topology Mapper

## Native Windows build

Copy or extract the complete repository onto an x64 Windows computer. Build and test with Windows PowerShell from the copied directory. Windows 10 version 1803 or later, or Windows 11, supplies PowerShell and tar.

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Build.ps1 -Test
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Launch.ps1 .\configs -o .\reconstruction.json
~~~

You can run `dist\TopologyMapper\topology-mapper.exe` directly or copy the whole output folder onto another x64 Windows computer. The build uses the compiler, linker and dependency sources checked into the repository. It requires no separate installation, elevation, Internet connection, or server. See the [Rust integration contract](docs/rust-integration.md) for the current engine and its frontend API.

Try the [five offline test networks](test-networks/README.md) with 29 importable files. The [vendor coverage guide](docs/vendor-import.md) describes automatic syntax detection, supported fields, source inspection and measured limitations.

See the [professional network map review](docs/curated-maps.md) for 13 published drawings, the evidence behind their labels and a reproducible comparison with the Rust engine.

## Python reference prototype

The following commands and validation report apply to the earlier Python implementation. Python is unnecessary for building or using the Rust engine.

Topology Mapper reconstructs an evidence graph from local network device configurations. It runs offline on Python 3.11+ with the standard library and has no AI or UI dependency.

## Reconstruct a snapshot

Run from the workspace root. Pass a single file or a directory containing one current configuration per device. The CLI writes UTF-8 JSON to standard output or creates a new file with the output option.

~~~powershell
python -m topology_mapper ./configs -o ./reconstruction.json
python -m topology_mapper ./configs --batfish-layer1 ./layer1_topology.json --lldp edge01 ./edge01-lldp.json
~~~

The adapters recognize subsets of IOS, IOS XE, IOS XR, Arista EOS, NX-OS, FRRouting, and Junos hierarchical and display-set configurations. Use `--format` for a known dialect when auto-detection is uncertain. For mixed sites in one snapshot, pass a site on each source through the Python API.

~~~python
from topology_mapper import Source, reconstruct

graph = reconstruct([
    Source("a.cfg", "hostname a\ninterface Ethernet1\n ip address 192.0.2.0/31"),
    Source("b.cfg", "hostname b\ninterface Ethernet1\n ip address 192.0.2.1/31"),
])
project_data = graph.to_dict()
~~~

The export includes network names, addresses, and normalized configuration facts. Store it with the source snapshot. See the [architecture and research notes](docs/architecture.md) for the integration contract and the [validation report](docs/validation.md) for measured accuracy and gaps.

## Run validation

~~~powershell
python -m unittest discover -s tests -v
python -m validation.benchmark --scale
~~~

To run the independent benchmark, [obtain the pinned public lab corpus](docs/validation.md#reproduce-the-public-benchmark).
