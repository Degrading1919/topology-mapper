# Address ownership and tunnel proximity

Use `topology_mapper_engine::attribute_addresses(&snapshot)` on the same worker as reconstruction. This optional, deterministic query calls WAN analysis in process and returns an owned, serializable `AddressAttribution` with `schema_version = 1`. Cache the report for the lifetime of the snapshot. The engine makes no layout decisions.

~~~powershell
.\Launch.ps1 .\test-networks\overlapping-wan\configs --address-attribution
~~~

## Identity

Each entry in `addresses` represents a configured address from the normalized inventory. Key it by `(owner.device, owner.interface, routing_instance, ip, prefix_len)`. Use stable source IDs such as relative paths, including directories when basenames repeat. Device names are display labels. The engine retains the declaring `reference` and the interface's own `disabled` flag. A disabled declaration still has an owner.

`lan` is an optional scoped prefix endpoint from [WAN analysis](wan-analysis.md). It can be absent for transport, loopback, disabled or overlay addresses. Compare full endpoints. Two addresses in the same prefix can belong to different LANs. Adding wire evidence can change a LAN's representative ID. Recompute derived associations on import.

## Interpreting proximity

Each element of `affinities` includes a local `gateway` endpoint, `basis`, `status` and evidence `references`. Keep all supported associations. The order is deterministic and carries no ranking. Use categorical evidence because configurations alone cannot measure distance or estimate the probability of a working connection.

| Basis | Meaning |
| --- | --- |
| `tunnel_address` | Address configured directly on the tunnel end. |
| `transport_source` | Exact local source for the indicated tunnel. A tunnel can itself carry another tunnel. |
| `translated_lan_selector` | A local selector matches a static translation of an address in this LAN. |
| `lan_selector` | A local policy selector overlaps this LAN. |
| `routing_context` | The LAN shares a local routing instance with a tunnel lacking explicit selectors. This is weak evidence. |
| `shared_lan` | Another device hosts the gateway. LAN continuity evidence links the owner to the gateway's LAN. |

Direct address and transport bindings are configured. The remaining bases describe LAN-level candidates. They say nothing about whether a particular host is translated or permitted. Multiple matching domains with the same prefix on one gateway are ambiguous. Preserve the alternatives. An empty list means no supported association. Use the owner as the primary grouping key even when a hint points to another device.

Snapshot schema 1 and events are unchanged. Configured `TunnelSource` edges now include `attributes["source_ip"]` and can exist with a dynamic or missing peer. Older snapshots fall back to source references only when they distinguish one address. Re-import for complete results. Consult `analyze_wan` separately for pairing, modeled viability and actual reachability.

## Checked examples

The [mixed WAN fixture](../test-networks/overlapping-wan) yields 12 address records. All four copies of `10.10.10.1/24` have distinct owners and LAN IDs. Both copies of `172.18.1.1` stay on their respective MikroTik and FortiGate tunnel ends. The [generated mesh](../tests/overlapping_vpn.rs) checks all 36 local transport bindings across six pairs and three levels of encapsulation. Additional cases cover wired LAN continuity, static translation, ambiguous VRFs, dynamic peers and multiple addresses sharing a source line.

The report is limited to normalized interface addresses. Virtual redundancy addresses, leases, address objects, unresolved names and individual NAT hosts are outside its ownership model. No association proves actual packet delivery.
