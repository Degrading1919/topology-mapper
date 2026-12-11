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

| Type | Contract |
| --- | --- |
| `Source` | Stable caller-owned ID, decoded text, dialect hint, and a scope for prefix evidence. Retain original artifacts so users can inspect their evidence. |
| `Device` and `Interface` | Normalized device and port inventory. Device keys are source IDs. Interface keys are canonicalized. Display uses the spelling in the source. Addresses keep a typed IP, prefix length, and evidence reference. |
| `Peer` and `RouteTarget` | Numbered BGP intent with autonomous system, VRF, optional source and references. Route-target facts retain import/export direction. |
| `Endpoint` | Tagged enum for interface, unresolved interface, prefix segment, route target, routing instance, and unresolved address. |
| `Relationship` | Kind, typed endpoints, direction, status, rule ID, references and rule attributes. Multiple relationship kinds can share an endpoint pair. |
| `SourceRef` and `Diagnostic` | Source ID plus a configuration line or JSON Pointer, or a source-level reference. Diagnostics pair a code and detail with evidence. |
| `Snapshot` | Owned serializable inventory, sorted relationships and diagnostics. Schema version 1 is the first Rust interchange contract. |

`Observed` identifies an imported physical claim. `Configured` identifies a local declaration or dependency. `Inferred` combines supplied physical evidence with configuration. `Candidate` reflects compatible configuration with unknown operational state. `Ambiguous` and `Unresolved` preserve non-unique or insufficient evidence. Config-only reconstruction never emits physical links. Shared prefixes are scoped by site, exact VRF name, and encapsulation. Interface descriptions play no role in inference.

The library covers subsets of IOS-style CLI and Junos display-set configuration, with selected numbered BGP, OSPF, VRF, MPLS, VLAN access, route targets, and reciprocal or nested tunnels. Hierarchical Junos, OpenConfig LLDP, tagged trunk continuity, and several other Python prototype features still need Rust implementations or upstream adapters. NAT coverage is currently limited to selected local role facts. The engine does not provide a forwarding or reachability proof.

## Commands and events

| In-process command | Expected output |
| --- | --- |
| `reconstruct(sources, observations)` | Complete snapshot including diagnostics. Uses built-in adapters. |
| `reconstruct_with(sources, observations, adapter, callback)` | Same output with an adapter override and synchronous progress events. |
| `batfish_layer1(&source)` | Found physical observations with JSON Pointers, or a decoding/shape error. |
| `components(snapshot, kind, statuses)` | Sorted connected endpoint groups using petgraph. Directed links count as weak connections. |

`SourceParsed { completed, total }` is emitted once per unique source ID in sorted order, including rejected IDs. `InventoryReady { devices }` follows parsing. `Complete { relationships, diagnostics }` precedes the return of the final snapshot. The current API has no incremental mutations or cancellation.

The diagnostic CLI accepts `topology-mapper <CONFIG-FILE-OR-DIRECTORY> [--batfish-layer1 FILE] [-o FILE]`. It reads UTF-8 configurations and outputs JSON to stdout or a new file. Exit code 0 indicates a completed snapshot, including snapshots with diagnostics. Exit code 2 indicates an argument, file, or evidence decoding error. The frontend does not need to run the executable.

## Offline build contract

The portable script uses a pinned local compiler and linker and an empty Cargo home. Dependencies are included as source, along with their licenses. The output packages the applicable notices. The engine uses ipnet, petgraph, and Serde in-process. Future dependencies must build and run offline. Batfish integrations can use suitable embedded components or imported local artifacts.

The Windows workflow checks out the source on a fresh runner, blocks outbound traffic, compiles and tests, then relocates and runs the executable with a known configuration fixture. Run the same checks without firewall changes using `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\Test-Portable.ps1`.
