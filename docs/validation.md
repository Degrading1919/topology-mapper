# Reconstruction validation

## Rust WAN and provider validation

[Vendor import validation](vendor-import.md#measured-results) adds five checked-in networks and two external firewall scenarios. The current suite has 30 standard tests and eight optional checks. The in-repository inputs include 21 MIT-licensed lab exports and eight project-authored files. Run the tests in [test-networks](../test-networks/README.md) offline through the normal portable build.

The [curated map comparison](curated-maps.md#measured-comparison-against-the-enterprise-example) scores 35 local switch facts from two published enterprise drawings. That check is separate from the cabling and operational metrics below.

### Original 12-lab audit

Using configuration as the sole input, the Rust cabling proxy improved from 44 matches and one unmatched prediction to **52 matches, zero unmatched predictions, and three missed links**. Precision was 100% and recall was 94.5% on this split. This is a regression audit of an inspected split.

| Finding | Result |
| --- | --- |
| EOS iBGP local preference | An `E1` label and an `Ethernet1` interface described the same port. External port alias normalization fixed the evaluator's one apparent false positive and its corresponding miss. Configured interface IDs were preserved. |
| EOS aggregate VRF | Both cable pairs used different local VRF names. Uniquely reciprocal, on-link BGP peer configuration now corroborates these cases without treating different VRF names as a prefix-only match. |
| Junos BGP link-local lab | Three parallel IPv6 sessions had multiple AS-compatible source permutations. Ranking same-prefix pairs before off-link possibilities resolves those ties. The fourth link also needed cross-VRF corroboration. |
| SR OS BGP policy | The parser previously lacked SR OS MD-CLI. Explicit logical-interface-to-port binding also lets the evaluator compare a routed endpoint with a cable. |
| Cumulus FRR and the two OSPF stub labs | An unnumbered link lacks config-only endpoint identification. Two wider stub subnets have no reciprocal protocol evidence. The engine retains the shared-prefix semantics for those cases. |

### Independent backbone and operational checks

- Six SR OS P/PE configurations in Nokia's BSD-3-Clause services reference lab produced **8 of 8** backbone cable matches, with no unmatched predictions. The independent Containerlab manifest provides expected endpoint pairs. CE containers have no corresponding device configuration in this run and are outside this denominator. [Pinned Nokia SR OS services lab](https://github.com/nokia/sros-docs-lab/tree/bd0ef5b6ed3965fe239d6b9b253bdd43688a3062/service_config_qrg)
- A separate six-lab expansion split covering IOS XR, NX-OS, and four SR OS routing scenarios matched **11 of 11** documented cables, with no unmatched predictions. IS-IS and static labels describe the lab scenarios. The score compares routed-adjacency candidates with cables and does not measure those protocols. [Pinned lab-validation corpus](https://github.com/batfish/lab-validation/tree/2c2f43024f643cf8ec4ffd661baf21c319272afd)
- The Cumulus unnumbered OSPFv2 candidate matched the interfaces of both Full neighbors in saved FRRouting state. The supplied wire was engine input. The saved OSPF neighbor data was used only for scoring. SR OS VPNv4 BGP candidate endpoints matched the operational transport addresses in both Established captures, using only configurations as engine input. [Pinned lab-validation corpus](https://github.com/batfish/lab-validation/tree/2c2f43024f643cf8ec4ffd661baf21c319272afd)
- A generated three-POP scenario checks six intended PE/CE handoffs with parallel IPv6 sessions, different site and VRF names, and reused customer space. Negative cases check ambiguous duplicate peer addresses and passive or uncorroborated OSPF. The earlier mixed-vendor ring tests still exercise 75 expected routed adjacencies.

To reproduce the Rust bench using the local corpus below, run the ignored integration test from a Rust development shell. The normal portable build does not need the corpus or Git.

~~~powershell
$env:TOPOLOGY_LAB_REPO = (Resolve-Path ../topology-mapper-lab-validation).Path
git clone --no-checkout https://github.com/nokia/sros-docs-lab ../topology-mapper-nokia-docs
$env:TOPOLOGY_NOKIA_REPO = (Resolve-Path ../topology-mapper-nokia-docs).Path
cargo test --frozen --test public_corpus -- --ignored --nocapture
~~~

## Python prototype

## Measured results

The public benchmark compares configuration-only routed candidates, projected to wire endpoints, with independent lab cabling annotations. The engine receives only configuration text. The evaluator strips subinterface unit suffixes and drops predictions with recognizable logical-only ports. The denominator includes unnumbered, switched, unsupported, and otherwise unobservable cables. This metric measures agreement with documented lab cabling. Functional routing and forwarding need separate ground truth.

| Public split | Labs | Matches | Unmatched predictions | Missed links | Precision | Recall | F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Development | 12 | 30 | 5 | 38 | 85.7% | 44.1% | 58.3% |
| Holdout | 12 | 44 | 1 | 11 | 97.8% | 80.0% | 88.0% |

The development split exposed two issues. Two-endpoint LAN prefixes sometimes had supporting BGP configuration but produced no routed candidates, and comparing SVI and aggregate predictions with physical port pairs obscured the results. The iteration added a reciprocal BGP rule for wider prefixes and refined the evaluator’s wire projection. Holdout labs were first scored after those changes. The split includes a different mix of topologies. Development includes a larger EVPN fabric and a VPNv4 lab whose annotated PE interface names differ from the names in configuration. Both ports were present in normalized inventory for 44 of 68 development cables and 53 of 55 holdout cables.

| Generated ground truth | Relationship | Matches | Unmatched predictions | Missed | Precision | Recall |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Clean, 8 seeds | Routed adjacency | 276 | 0 | 0 | 100% | 100% |
| Clean, 8 seeds | BGP peer pair | 132 | 0 | 0 | 100% | 100% |
| Reused addresses and 4 of 24 omitted devices per seed | Routed adjacency between available devices | 171 | 0 | 15 | 100% | 91.9% |
| Reused addresses and 4 of 24 omitted devices per seed | BGP peer pair between available devices | 84 | 0 | 0 | 100% | 100% |
| Enterprise pods with supplied wire evidence | Routed adjacency / tunnel / MPLS-capable link / tagged trunk continuity | 72 / 48 / 24 / 24 | 0 | 0 | 100% | 100% |
| 1,000-device scale run | Routed adjacency | 1,498 | 0 | 0 | 100% | 100% |

The generator derives expected relationships from an in-memory topology before rendering configuration. The clean and degraded sets vary topology, address family, vendor dialect, source ordering, and misleading interface descriptions. Enterprise pods include site-scoped address reuse, nested tunnels, MPLS intent, and tagged trunks. BGP truth describes intended sessions. On this Windows host with Python 3.14, the 1,000-device run reconstructed 5,507 nodes and 7,264 edges in roughly 0.39 seconds, excluding file I/O and JSON serialization. The synthetic measurements establish behavior on those generated cases.

## Reproduce the public benchmark

The corpus is [batfish/lab-validation at the pinned revision](https://github.com/batfish/lab-validation/tree/2c2f43024f643cf8ec4ffd661baf21c319272afd), with an [Apache 2.0 repository license](https://github.com/batfish/lab-validation/blob/2c2f43024f643cf8ec4ffd661baf21c319272afd/LICENSE). The runner reads configuration and Layer-1 JSON directly from Git objects. It runs without vendor images and does not copy third-party artifacts into this project. Reading objects also handles capture names that Windows cannot check out.

~~~powershell
git clone --no-checkout https://github.com/batfish/lab-validation ../topology-mapper-lab-validation
git -C ../topology-mapper-lab-validation cat-file -t 2c2f43024f643cf8ec4ffd661baf21c319272afd
python -m validation.benchmark --public-repo ../topology-mapper-lab-validation --split development
python -m validation.benchmark --public-repo ../topology-mapper-lab-validation --split holdout --scale
~~~

After obtaining the corpus, all benchmark steps run offline. The lab lists and seeds live in `validation/benchmark.py`. The runner emits per-lab counts, micro-averaged metrics, and the number of truth links with both endpoints covered by the port inventory. Preserve a new blind split for future tuning now that this report exposes the current holdout outcomes.

## Remaining gaps

| Area | Current coverage and gap |
| --- | --- |
| Physical and switched topology | Imports Batfish Layer-1 and named-port OpenConfig LLDP. Additional evidence needs include alias mapping, LAG-to-member projection, LLDP chassis identity, NTC-based CDP/LLDP, and more detailed reconciliation of declared and observed cables. Configurations alone cannot establish all unnumbered or switched links. |
| Routing | Numbered BGP and basic OSPF candidates. IS-IS, EIGRP, RIP, and static statements are inventory where recognized. Full protocol inheritance, unnumbered BGP, IGP adjacency state, route policy, and RIB/FIB modeling remain open. |
| Enterprise and ISP services | Models VRF membership, route-target intent, VLAN trunk candidates, limited VNI bindings, and simple tunnel dependencies. Full EVPN, L2VPN, MPLS label paths, IPsec, and NAT translations remain open. The current NAT scope covers selected statement types and interface roles. |
| Vendor and identity coverage | Current adapters implement dialect subsets. Nokia SR OS, PAN-OS, FortiOS, and SONiC lack dedicated adapters. Junos groups, IOS peer groups, configuration edits, missing device identities, and interface alias collisions need further coverage. |
| Independent validation | Lab cabling provides independent physical truth. Score operational captures with separately labeled BGP, IGP, VRF, overlay, and forwarding truth. Add vendor-diverse large labs and a separate licensed backbone snapshot before claiming ISP-wide accuracy. |
