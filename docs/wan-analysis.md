# WAN reconstruction with overlapping LANs

## Identity and evidence

Source IDs identify device configurations. Duplicate hostnames remain separate devices. A supplied cable endpoint can name the exact source ID when a hostname would be ambiguous. Source IDs and interface keys are opaque identifiers. No relationship depends on source filename conventions, descriptions, or site assignments. The CLI and Python embedding are not prerequisites for the Rust API.

- A configured LAN attachment is anchored to one device and interface. VLAN, VRF, address, and prefix are recorded as local properties. SVI/IRB, access-mode, NAT-inside, and tunnel payload context help identify attachments. A plain shared wider prefix or ambiguous address assignment leaves separate candidate attachments. Phase-one WAN analysis can union attachments where configured same-device access membership and supplied physical wires support L2 continuity. It does not model switching state, spanning tree, or arbitrary tagged transit.
- Tunnel pairing uses reciprocal source and destination ownership in each endpoint's transport routing context. Compatible encapsulation and configured GRE keys constrain the match. When endpoint addresses overlap, supplied direct transport evidence can resolve a tie. Otherwise the engine records ambiguity. Nested candidates require an identified pair of outer source tunnels, so an identical inner endpoint pair in another VPN does not make it a candidate there.
- IOS/IOS XE route-based IPv4 IPsec and Junos bound IPsec VPNs can pair across vendors. IOS crypto-map bindings preserve fixed peers and simple IPv4 ACL selectors. The analyzer associates a selector with matching local LAN attachments and can correlate a static local-to-translated IPv4 address. An explicit static local alias can corroborate the visible IKE address while leaving path viability unverified.
- IOS multipoint GRE uses explicit NHRP NHS and static overlay-to-underlay mappings to identify configured spoke-to-hub relationships. Runtime registrations, redundancy, DNS peers, and dynamic crypto maps without static endpoint evidence stay unresolved. We do not infer a spoke mesh from a common hub.
- Static EOS-style VXLAN bindings require the same VNI, unique VTEP ownership, and reciprocal configured per-VLAN flood peers to produce an L2 extension candidate. A matching VLAN or VNI ID alone never joins attachments. A VXLAN candidate is exposed separately from the physical LAN partition. BGP EVPN control-plane policy, multisite route-target processing, and operational forwarding are outside this rule.

These distinctions follow the separate scopes of IPsec policy, IKE selector negotiation, and overlay identifiers. [IPsec architecture, RFC 4301](https://www.rfc-editor.org/rfc/rfc4301.html) · [IKEv2, RFC 7296](https://www.rfc-editor.org/rfc/rfc7296.html) · [GRE, RFC 2784](https://www.rfc-editor.org/rfc/rfc2784.html) · [VXLAN, RFC 7348](https://www.rfc-editor.org/rfc/rfc7348.html) · [EVPN overlay namespaces, RFC 8365](https://www.rfc-editor.org/rfc/rfc8365.html) · [Cisco VRF-aware IPsec](https://www.cisco.com/c/en/us/td/docs/routers/ios-xe/security-vpn/security-vpn/m_sec-vrf-aware-ipsec-0.html)

## Rust and JSON contract

Call `analyze_wan(&snapshot)` after ordinary reconstruction. It returns `WanAnalysis` containing `lans`, `tunnels`, `layer2_extensions`, and `static_translations`. Alternatively use the CLI's `--wan-analysis` switch. The serialized report has its own schema version 1.

| Assessment | Semantics |
| --- | --- |
| `configuration` | Candidate reciprocal tunnel, configured hub mapping, or an ambiguous or unresolved declaration. References point to the relevant input lines. |
| `modeled_viability` | `unverified` when no supported transport path is available. `underlay_supported` when a supplied connected wire covers both configured transport endpoints or a nested tunnel can use a corroborated outer path. `configuration_conflict` for a longest-known explicit discard route or disjoint sets of supported reverse traffic selectors. These checks do not verify IKE authentication, SA creation, dynamic routes, security policy, or application traffic. |
| `actual_inter_lan_reachability` | `unknown` for this offline configuration and topology model. A future operational evidence input is needed to assert observed reachability. |
| `local_lans`, `remote_lans` | Source-backed associations. Selector and static NAT matches are distinguished from routing-instance candidates. A policy shared by several attachments retains the alternatives without merging their addressing domains. |

The existing `Snapshot` schema, enums, and function signatures are unchanged. Its former uncorroborated multi-device shared-prefix memberships are now attachment-local. This is an intentional inference change. Policy, NAT, route, and L2-only records use reserved `@vpn/`, `@nat/`, `@route/`, and `@bridge/` interface keys with `record_kind`. Frontends should display them as logical records rather than physical cables. `WanAnalysis` provides the typed view so consumers need not decode those attributes.

## Ground truth and remaining work

- The generated four-site full mesh uses duplicate hostnames, identical private LAN and VLAN/VRF values, and repeated tunnel address pairs. Its manifest predicts six links at each of three encapsulation levels. Three-site partial input checks missing gateway evidence. Additional fixtures cover reused WAN transport addresses with and without cable evidence, mixed IOS/Junos route-based IPsec with an explicit static NAT alias, policy selectors and discard routes, mGRE NHS mappings, and reused VNI values. Configured local access switching plus a wire provides a positive L2 continuity check.
- The public Juniper lab is pinned at `8fc52bbbb494fe6f50a5bff29540f3a4ecec14d7`. Its published diagram independently identifies the single IPsec pair. The Rust check loads the two SRX configurations and verifies the expected endpoints. It also verifies that the equal SVI prefix present in the two files remains two attachments. The diagram does not independently verify the SVI's operational use or tunnel reachability. The GPL-3.0 files stay in a separately obtained local repository. [Published lab topology and source](https://github.com/Mountfestus/secure-enterprise-mpls-ipsec/tree/8fc52bbbb494fe6f50a5bff29540f3a4ecec14d7)

~~~powershell
git clone --no-checkout https://github.com/Mountfestus/secure-enterprise-mpls-ipsec ../mapper-external-ipsec
$env:TOPOLOGY_IPSEC_REPO = (Resolve-Path ../mapper-external-ipsec).Path
cargo test --frozen --test overlapping_vpn
cargo test --frozen --test overlapping_vpn -- --ignored --nocapture
~~~

Complex ACL ordering and object groups, policy-based Junos zone-policy selectors, port translation and NAT exemptions, dynamic IKE/DMVPN signaling, route recursion through intermediate gateways, MPLS/EVPN control plane, and operational reachability need further modeling or independently sourced state. Identical root tunnel IDs and transport IPs with no discriminating evidence remain unresolved. Treat all inferred or configured paths as hypotheses when assessing operational forwarding.
