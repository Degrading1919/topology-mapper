# Topology Mapper Portable

Transfer just `dist/topology_mapper_portable.py` as a standalone UTF-8 Python source file. PY is conditional under the destination transfer policy. Run `python topology_mapper_portable.py` using Python 3.11 or newer with its optional Tcl/Tk component. `python -m tkinter` checks that component. No package install, browser, server, bundled fonts, external assets, or network connection is needed. Start a blank editor or pass configuration file or directory paths as arguments. Use `--graph` to write the portable evidence graph to stdout, or `--graph -o graph.json` to save it. `--batfish-layer1` and repeated `--lldp DEVICE FILE` add supplied link evidence in graph mode.

The graphite canvas, role glyphs, operational layer colors, model browser, evidence inspector, and findings follow the product brief. Use the toolbar to place devices, notes, and boundary or group rectangles. Choose Link and click two objects. Select to move or edit objects, Pan to navigate, and the mouse wheel to zoom. Pin objects before applying a layout. Grid, breadth-first hierarchy, and circle layouts are interchangeable. Choose orthogonal, direct, or curved routing for the view or selected link. Projects have independent view positions and layer visibility. File supports JSON projects, Python evidence graph import, configuration imports, Batfish Layer 1, OpenConfig LLDP, SVG and cable CSV export. Imported configuration text is stored in its project for evidence inspection. Treat projects as sensitive if the original inputs were sensitive.

Choose a system font in the inspector. Custom icons use a project-local vector stroke definition. Import a standalone JSON file with a unique name and line strokes in a 36 × 36 coordinate grid. For example `{"name":"Core","strokes":[[[4,18],[32,18]],[[18,4],[18,32]]]}`.

## Architecture

The original standard-library Python parser, I/O, and evidence engine remain modular in the repository. An optional builder hook selects the portable WAN model while preserving the default Python behavior. The portable modules add scoped attachments, conservative nested tunnel matching, simple IOS GRE keys and Junos bound IPsec, a document and rendering model, and an offline Tk editor. Imports run on a local worker. Tcl/Tk comes with typical Windows CPython installations. A browser-only HTML/JS edition would require a second parser implementation or a portable Python interpreter with extra assets.

Run `python portable-edition/build.py` from the repository root to regenerate the checked-in single source file. The build joins ordinary Python modules. `python -m unittest discover -s portable-edition/tests -v` tests the shipped file.

## Measured parity

Baseline commit: db04f7e907d167b6ce06d461893bc8365adf61ae. The original Python suite passed 13 of 13, and the consolidated edition passed all three targeted tests. The original generated benchmarks were run against both engines in Linux with Python 3.12.

| Scenario | Original Python | Portable |
|---|---:|---:|
| Clean routed and BGP links | 276/276 and 132/132 | 276/276 and 132/132 |
| Reused scope with missing inputs | 171/186 routed and 84/84 BGP | 171/186 routed and 84/84 BGP |
| Enterprise routed, tunnel, MPLS, VLAN-trunk predictions | 72/72, 48/48, 24/24, 24/24 | 72/72, 48/48, 24/24, 24/24 |
| 1,000-device routed topology | 1,498/1,498 in 0.42 s | 1,498/1,498 in 0.56 s |

There were zero unmatched extra predictions in these runs. Timings cover engine reconstruction only. A Linux Tk smoke test opened the window, placed two devices, connected them, dragged and undid a move, and ran the grid layout. The Rust-derived four-site overlapping-LAN scenario produced 18 of 18 nested tunnel pairs, and a three-site subset produced 9 of 9. LAN attachments remained distinct. A mixed IOS/Junos bound VPN without NAT also passed. Candidate relationships preserve source references and never assert operational reachability.

## Known gaps

This is an initial portable edition. The native Rust application remains the fuller reference. SR OS MD-CLI, policy-based crypto-map selector analysis, static NAT alias correlation, discard-route assessment, mGRE/NHRP, and static VXLAN extension inference have not been ported. The public Rust lab corpora were not rerun. The portable project and evidence graph are separate from native Rust .tmap and snapshot schemas. Boundary and group rectangles are visual objects without native group collapse or membership. The editor does not include port-specific manual links, image/SVG icon import, obstacle routing, force layout, snapshot diff, trace, what-if, PNG/PDF export, native visual parity, or validated Windows GUI and large-canvas performance. CSV and SVG are available as report and diagram exports.

Imported diagrams use device-level drawing endpoints with original interface identities in the stored evidence. Re-import retains manual objects and display edits. Imported entities from earlier graph imports may remain in a merged project. Start a new project for a clean snapshot.
