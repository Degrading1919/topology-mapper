# Rust engine integration

Integrate `topology-mapper-engine` as a Cargo path dependency. When building from a larger frontend workspace, configure Cargo at its root to use the repository's vendored crate directory and its shared lockfile. Run reconstruction on a frontend-managed worker and return owned typed data through the frontend's normal event mechanism. The engine is synchronous and performs no file I/O or networking.

~~~rust
use topology_mapper_engine::{BuiltinAdapters, Source, reconstruct_with};

let sources = [
    Source::new("edge-a.cfg", "hostname edge-a\ninterface Ethernet1\n ip address 192.0.2.0/31"),
    Source::new("edge-b.cfg", "hostname edge-b\ninterface Ethernet1\n ip address 192.0.2.1/31"),
];
let snapshot = reconstruct_with(&sources, &[], &BuiltinAdapters, |event| {
    // Forward progress through the frontend's existing event handler.
    let _ = event;
});
assert_eq!(snapshot.schema_version, 1);
~~~

## Canonical network model

The [vendor import guide](vendor-import.md) documents the additional automatic RouterOS, PAN-OS XML and set, FortiOS, Huawei VRP and ScreenOS adapters. Use the default `Format::Auto`. Existing explicit format hints are unchanged. The adapters extend schema 1 using interface facts and reserved logical records. Use [source indexing](vendor-import.md#evidence-and-source-inspection) to locate additional fields without exporting raw configuration values.

| Type | Contract |
| --- | --- |
| `Source` | Stable caller-owned ID, decoded text, dialect hint, and a scope for prefix evidence. Retain original artifacts so users can inspect their evidence. |
| `Device` and `Interface` | Normalized device and port inventory. Device keys are source IDs. Interface keys are canonicalized. Display uses the spelling in the source. Addresses keep a typed IP, prefix length, and evidence reference. |
| `Peer` and `RouteTarget` | Numbered BGP intent with autonomous system, VRF, optional source and references. Route-target facts retain import/export direction. |
| `Endpoint` | Tagged enum for interface, unresolved interface, prefix segment, route target, routing instance, and unresolved address. |
| `Relationship` | Kind, typed endpoints, direction, status, rule ID, references and rule attributes. Multiple relationship kinds can share an endpoint pair. |
| `SourceRef` and `Diagnostic` | Source ID plus a configuration line or JSON Pointer, or a source-level reference. Diagnostics pair a code and detail with evidence. |
| `Snapshot` | Owned serializable inventory, sorted relationships and diagnostics. Schema version 1 is the first Rust interchange contract. |

`Observed` identifies an imported physical claim. `Configured` identifies a local declaration or dependency. `Inferred` combines supplied physical evidence with configuration. `Candidate` reflects compatible configuration with unknown operational state. `Ambiguous` and `Unresolved` preserve non-unique or insufficient evidence. Config-only reconstruction never emits physical links. Prefix comparisons use routing and encapsulation context. LAN attachments carry a device-and-interface-scoped segment ID, and equal prefixes across gateways do not imply LAN continuity. Interface descriptions play no role in inference.

The library covers subsets of IOS-style CLI, Junos display-set and hierarchical configuration, and Nokia SR OS MD-CLI snapshots. It models selected numbered BGP, OSPFv2, VRF and VPRN, IPv4 LDP interface intent, VLAN access, route targets, and reciprocal or nested tunnels. WAN analysis adds selected IKE and IPsec policy facts, configured NHRP hub mappings, static IPv4 source NAT, and reciprocal static VXLAN bindings. [WAN analysis and validation](wan-analysis.md) specifies coverage and the distinction between configuration, modeled transport, and observed reachability.

Parallel BGP peers now prefer compatible address ownership on a shared connected prefix. A uniquely reciprocal, on-link peer pair can support a routed candidate across different local VRF or site names when each local context has one endpoint. In the absence of that evidence, site and VRF boundaries still scope prefix inference. OSPFv2 unnumbered candidates require a supplied wire and compatible explicit point-to-point configuration.

The schema version, existing Rust enum variants, public types, and callback sequence are unchanged. SR OS logical ports remain separate from physical ports. The additive `physical_port`, `sap` and `prefix_length:<address>` attributes preserve bindings and line references. SR OS logical ports with named routing instances use opaque VRF-qualified IDs as device interface map keys. Use `Interface.name` for display. The `physical_port_key` helper normalizes wire-label aliases for external evidence without renaming configured interface IDs.

## Switch labels and redundancy

The [curated map review](curated-maps.md) identified a correction to IOS-style inventory IDs. Spaced headers such as `interface VLAN 200` and `interface Port-channel 7` now use the same keys as `Vlan200` and `Po7`. Reconstruct old imports from their sources if a previous snapshot collapsed multiple numbered interfaces into one bare key. Display the interface name and use the canonical key for references. A limited set of interface commands also survives exports with stripped indentation.

On the declaring interface, `attributes["channel_group"]` and `attributes["channel_mode"]` carry the local number and mode from simple [channel-group statements](https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/interface/command/ir-cr-book.pdf#page=185). Resolve the corresponding port-channel in the same device if present. Keep each observed port pair. These facts do not establish a remote member, negotiated bundling or operational bandwidth.

Each explicit numbered primary [HSRP](https://www.cisco.com/c/en/us/td/docs/routers/ios-xe/network-services/network-services/m_fhp-hsrp-0.html) declaration `standby <group> ip <IPv4>` adds a line-backed `hsrp_ipv4:<group>` fact with the virtual address as its value. The virtual IP stays out of ordinary address ownership. Group matching alone cannot join sites or determine active state. Secondary addresses, elections and platform-specific group validity are outside this subset. These are additive attributes on schema 1. Commands, callbacks and relationship enums are unchanged.

## Commands and events

| In-process command | Expected output |
| --- | --- |
| `reconstruct(sources, observations)` | Complete snapshot including diagnostics. Uses built-in adapters. |
| `index_config(&source, &snapshot)` | Versioned record and field spans for one original source. The caller retains the unchanged decoded text. |
| `reconstruct_with(sources, observations, adapter, callback)` | Same output with an adapter override and synchronous progress events. |
| `batfish_layer1(&source)` | Found physical observations with JSON Pointers, or a decoding/shape error. |
| `openconfig_lldp(&source, local_device)` | Named-port observations from an offline OpenConfig LLDP state export. Records without a remote system name and an interface-name port ID are skipped. |
| `components(snapshot, kind, statuses)` | Sorted connected endpoint groups using petgraph. Directed links count as weak connections. |
| `analyze_wan(&snapshot)` | Versioned LAN partition, tunnel assessments, static NAT statements, and candidate L2 extensions. The original Snapshot schema and callbacks remain available. |
| `attribute_addresses(&snapshot)` | [Address attribution](address-attribution.md) with one owner per configured interface address, an optional LAN ID and evidence-backed local tunnel associations. |

`SourceParsed { completed, total }` is emitted once per unique source ID in sorted order, including rejected IDs. `InventoryReady { devices }` follows parsing. `Complete { relationships, diagnostics }` precedes the return of the final snapshot. The current API has no incremental mutations or cancellation.

The diagnostic CLI accepts `topology-mapper <CONFIG-FILE-OR-DIRECTORY> [--batfish-layer1 FILE] [--wan-analysis | --source-index | --address-attribution] [-o FILE]`. It reads UTF-8 configurations and outputs JSON to stdout or a new file. Select one optional report or omit all report switches for the snapshot. Exit code 0 indicates a completed snapshot, including snapshots with diagnostics. Exit code 2 indicates an argument, file, or evidence decoding error. The frontend does not need to run the executable.

## Offline build contract

The portable script uses a pinned local compiler and linker and an empty Cargo home. Dependencies are included as source, along with their licenses. The output packages the applicable notices. The engine uses ipnet, petgraph, and Serde in-process. Future dependencies must build and run offline. Batfish integrations can use suitable embedded components or imported local artifacts.

The Windows workflow checks out the source on a fresh runner, blocks outbound traffic, compiles and tests, then relocates and runs the executable with a known configuration fixture. Run the same checks without firewall changes using `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\Test-Portable.ps1`.
