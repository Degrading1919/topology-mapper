# Multi-vendor import

Use an unchanged UTF-8 text export per device. The built-in Rust adapter detects syntax from file contents, independent of file names. The CLI scans [example directories](../test-networks/README.md) recursively. The extension filter limits directory enumeration only. Supplying one file explicitly bypasses that filter. A RouterOS binary backup, encrypted FortiGate backup, compressed archive, or a concatenation of device dumps is outside this contract.

## Supported topology fields

This is a subset of vendor syntax. The source index provides locations for additional fields. An indexed field has no topology semantics until an adapter normalizes it and a rule consumes it.

| Input | Fields normalized in the current implementation | Important limits |
| --- | --- | --- |
| MikroTik RouterOS text export, including `.rsc` | Identity, quoted names, simple Ethernet renames, bridge and port membership, PVID, tagged/untagged lists, VLAN parents, bonding members, IPv4/IPv6 CIDR, host IPv4 with matching network, DHCP role, explicit interface VRF lists, static routes, selected v7 BGP and OSPFv2 templates, GRE, IPsec peer and matching policy selectors | No script execution, dynamic address leases, complete template inheritance, WireGuard peer matching, bridge forwarding simulation or NAT rule evaluation. Unspecified and subnet-valued IPsec peers stay unresolved. |
| Cisco router and switch CLI | Existing IOS-family parsing, SVIs, routed interfaces, access ports, VLAN tags, bundle membership, primary numbered HSRP addresses, BGP, OSPF and selected WAN constructs. Trunk native and ordered allowed-VLAN statements are retained. | IOS-style is a syntax family. The engine does not assert a hardware model. Allowed-list changes are not a computed forwarding state. |
| Juniper Junos set and hierarchical | Existing interface units, VRFs, routing and selected VPN fields, plus named and numeric VLAN membership, explicit access or trunk mode, and global VLAN-to-IRB bindings | No general group expansion, effective policy computation or inferred active switching state. |
| Juniper ScreenOS set | Interface IP, zone, tag, management IP, disabled state and simple named-router static gateways | Management addresses stay separate from interface IPs. HA ownership and security policy are unknown. |
| FortiGate FortiOS text | Nested config/edit blocks, global hostname, VDOM and VRF context, primary/secondary IPv4, IPv6, interface role and parent, tags, aggregate members, static routes, numbered BGP, route and policy IPsec phase 1, explicit paired phase 2 subnets | No full policy, SD-WAN, object address or NAT evaluation. VDOM identity is local to a device. Conflicting interface scopes require review. |
| Palo Alto PAN-OS XML and set | Standalone firewall and wrapped config XML, Ethernet and logical units, aggregates, tags, IPs, zone, virtual routers, static routes, numbered BGP peers, named IKE gateways, IPsec bindings and simple proxy IDs | One device entry. Panorama template inheritance, advanced routing engines, address objects and rulebase behavior are outside this adapter. DTDs and external entity resolution are disabled. |
| Huawei VRP CLI | Hostname, spaced port IDs, interface state, IPv4/IPv6, Vlanif, access/trunk attributes, single and bounded Eth-Trunk ranges, VPN instances, route targets, numbered BGP, interface OSPF, LDP intent, GRE, selected static routes and exact next-hop withdrawals | No complete CLI replay, negotiated LACP state, general wildcard OSPF network expansion, policy or preference simulation. |
| Nokia SR OS MD-CLI | Existing logical-to-physical bindings, VPRN, BGP, OSPF and selected LDP facts | See [integration contract](rust-integration.md). Classic CLI is a separate dialect. |

### Shared field rules

[Interface field tables](../src/parser/fields.rs) map token paths to canonical fields for IOS-style CLI, Junos, Huawei VRP, PAN-OS, RouterOS and FortiOS. Adapters establish scope and pass only interface statements to these tables. For instance, FortiOS `interface` under a VLAN identifies the parent. The same keyword under phase 1 identifies the VPN transport. A global alias would conflate them.

To add a mapping, identify the smallest applicable block, add the path and value type to its table and test both a positive case and a conflicting scope. Keywords in the tables compare without case, while argument spelling survives. The tables reuse address parsing and VLAN validation. A single VLAN ID must be in 1–4094. Invalid dot1q facts produce a diagnostic and prevent treating the interface as untagged for routed inference. MTU is a declared string, including vendor defaults such as `auto`. It does not establish a working path MTU.

Quoted values, XML structure, menu changes, interface renames, withdrawals and cross-record references still require syntax-specific handling. The tables are compiled into the offline library. [Conformance tests](../tests/interface_fields.rs) cover equivalent VLAN and MTU declarations in all six families. See [address attribution](address-attribution.md) for ownership after normalization.

### Evidence and source inspection

`reconstruct(&sources, &observations)` still returns schema 1. `analyze_wan(&snapshot)` separates configured tunnel pairs, transport assessment and actual reachability. The new optional `index_config(&source, &snapshot)` returns a versioned `ConfigIndex` with the source ID, optional detected platform and a list of `ConfigRecord` values. It needs the exact original decoded source used by reconstruction. The diagnostic CLI returns an array of these indexes in source ID order with `--source-index`.

- Each record has a one-based starting line, half-open UTF-8 byte range, optional zero-based parent record index and field ranges in the same source. CLI fields are lexical tokens. RouterOS continuations share a record. XML records cover whole elements with nested child records and separate attribute and direct text spans.
- CLI parent hints are best effort, based on menus, block boundaries or indentation. Several statements on one physical line can share a record. Unsupported plaintext retains offsets even if no adapter recognizes it.
- `referenced_line` means at least one normalized inventory fact points to the starting line. Do not count this as a parse success rate. One XML line may contain many unrelated fields. The index contains no raw field text. Treat original backups and any slices you display or export as sensitive.
- PAN-OS parsing uses [roxmltree 0.21.3](https://docs.rs/roxmltree/0.21.3/roxmltree/) with a two-million-node limit. Its source, MIT and Apache notices are [vendored](../vendor/crates/roxmltree/). Its dependency on memchr uses the already pinned crate.

### Inference changes

A wide prefix containing just two endpoints can support a routed **candidate** when static next hops are reciprocal and a host route via one peer points to another unique address of that peer. Address family, routing context, encapsulation, enabled ownership and supplied wires constrain the match. Two default routes alone do not suffice. The rule makes no claim about forwarding or whether an intermediate switch exists.

A VPN bound to a WAN port cannot supply the address of another VPN on that port merely by being its child. A named overlay interface can still be an explicit carrier. In WAN analysis, a candidate prefix on a resolved tunnel source remains in the snapshot but is excluded from the payload LAN list. Explicitly declared LAN memberships remain available.

## Measured results

[Checked-in tests](../tests/licensed_networks.rs) load all 21 third-party configs without network access. The [two authored networks](../tests/vendor_import.rs) supply eight further files. Tests compare exact endpoint sets, partitions and negative cases. Expected manifests are never engine inputs.

| Check | Result and interpretation |
| --- | --- |
| RouterOS 7.2 OSPF lab | 16/16 exports read. Seven routed candidate pairs match all seven point-to-point router links. Across all 16 documented cables that is 7 matches, 0 extra and 9 missed, or 43.75% recall. Three switched and six DHCP-facing links lack enough evidence for physical pairing. The seven matching OSPF candidates represent configuration intent. |
| Huawei lab 04 | Three of three routed pairs with zero extras. The original run had no candidates on these wider prefixes. |
| Huawei lab 02 | Six local Eth-Trunk member declarations across two switches. The member count cannot prove a remote port map. |
| Authored overlapping WAN | Four identical independent LANs, three configured peer pairs, two unresolved remote declarations after dropping the middle FortiGate. Every flow assessment remains unknown. |
| Authored provider edge | Two cross-vendor BGP pairs. The Cisco and Huawei attachments join only with explicit access-wire evidence. The Junos LAN remains separate. |
| [FortiGate with IOS XE](https://github.com/batfish/lab-validation/tree/2c2f43024f643cf8ec4ffd661baf21c319272afd/snapshots/fortios_first_basic) | Two of two routed port pairs with zero extras on first scoring. External management infrastructure is outside the denominator. |
| [PAN-OS eBGP](https://github.com/batfish/lab-validation/tree/2c2f43024f643cf8ec4ffd661baf21c319272afd/snapshots/panos_ebgp_loop_prevention) | Four of four configured peer pairs with zero extras on first scoring. This measures neither advertised routes nor established state. |

The Huawei and MikroTik sets were inspected during development. The two Batfish diagrams supplied expected results separately. Only the PAN-OS set representation was tested against this external BGP lab. XML equivalence was checked on an authored example. No aggregate vendor accuracy estimate is justified by these cases.

Run the [external checks](../tests/vendor_corpus.rs) with `cargo test --frozen --test vendor_corpus -- --ignored --nocapture` using the pinned local `TOPOLOGY_LAB_REPO` described in [validation](validation.md). The normal portable suite requires no external corpus.

## Technical references

- MikroTik documents [configuration export](https://help.mikrotik.com/docs/spaces/ROS/pages/328155/Configuration%2BManagement), [v7 routing changes](https://manual.mikrotik.com/docs/getting-started/upgrading-to-v7/), [OSPF](https://manual.mikrotik.com/docs/user-guides/routing-and-networking-protocols/unicast/ospf/), [GRE](https://help.mikrotik.com/docs/spaces/ROS/pages/24805531/GRE) and [IPsec](https://help.mikrotik.com/docs/spaces/ROS/pages/11993097/IPsec).
- Fortinet documents [interface properties](https://docs.fortinet.com/document/fortigate/7.0.0/cli-reference/10620/config-system-interface) and [phase 1 interface configuration](https://docs.fortinet.com/document/fortigate/7.4.2/cli-reference/333620/config-vpn-ipsec-phase1-interface).
- Palo Alto Networks documents [XML node selection](https://docs.paloaltonetworks.com/ngfw/api/getting-started/xpath-node-selection) and publishes [network object paths in its SDK](https://pan-os-python.readthedocs.io/en/latest/_modules/panos/network.html). No SDK or Python runtime is needed by the engine.
- Cisco documents [trunk configuration](https://www.cisco.com/c/en/us/td/docs/switches/lan/c9000/lyr2-fwd/vlan/vlan-configuration-guide/configure-vlan-trunks.html). Juniper provides [EX/QFX switching examples](https://www.juniper.net/content/dam/www/assets/additional-resources/jp/ja/junos-switching-training-ex-qfx-course.pdf#page=132). Huawei explains [Eth-Trunk](https://info.support.huawei.com/info-finder/encyclopedia/en/detail?action=queryEntityDetail&keyword=Eth-Trunk). The [licensed lab sources](../test-networks/README.md) provide concrete VRP syntax and independent topology references.
