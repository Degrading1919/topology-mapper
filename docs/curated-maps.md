# Reading professional network maps

**Start with two drawings of the same enterprise.** Open Jaakko Rautanen's [switching and cabling drawing](https://packetpushers.net/wp-content/uploads/2012/12/Example-network2.jpg) beside his [IP and redundancy drawing](https://packetpushers.net/wp-content/uploads/2012/12/Example-network8-1.jpg). Follow the three switches at the bottom. Each has two uplinks on the first sheet. Each has just one management attachment on the second. Both are correct.

That change of question is central to Topology Mapper. A network engineer tracing a cable needs the individual ports. Someone troubleshooting a default gateway needs the subnet, the real interface addresses and the shared virtual IP. Generating the second drawing by hiding a few cables from the first would lose the most important information.

This review covers 13 drawings from ten publications. I inspected the actual images and PDF pages, including their legends. The examples include operator documentation, technical team reports, a vendor design, an authored case study and a lab. They have different purposes and levels of authority. Publication by an operator does not establish how every object was placed or whether every connection is live. All linked material stays with its publishers. The engine and build never fetch it.

## What the drawings do

### Campus and enterprise

**[Packet Pushers case study and configuration excerpts](https://packetpushers.net/blog/how-to-draw-clear-l3-logical-network-diagrams/)** · Two drawings. Matching left and right columns carry the eye from the two providers through paired switches and firewalls to the core. Both members of each horizontal bundle have distinct labels at both ends. The diagonal access links cross without creating junctions. On the IP sheet horizontal bars carry the network prefix once. Small host suffixes sit by the attachments. The virtual address spans its two participants. Transit networks sit between tiers and server networks sit to the sides. The layout makes the repeated pairs useful landmarks even when the membership changes.

**[IETF 84 NOC, page 2](https://iaoc.ietf.org/documents/NOC-Report-IETF84.pdf#page=2)** · The main distribution frame and three intermediate frames occupy four unequal rectangles. Orthogonal fiber runs leave those rectangles, with connector details near each end and medium along the run. Room lists live inside the appropriate frame. A parts tally lives outside. Multiple switches share a model label. A model string cannot serve as identity, and a room served by a switch is not another switch.

**[RIPE 61 technical team, slide 6](https://ripe61.ripe.net/presentations/296-ripe61_techteam_pdf.pdf#page=6)** · Four routers in a two-by-two arrangement make dual attachment visible. The venue boundary cuts between rows. Three large service blocks below describe distinct audiences. There are no invented links from each service label to each router. This is a useful overview even though it would be insufficient for patching.

### Data centers and failure analysis

**Wikimedia Eqiad** · Compare the [baseline](https://upload.wikimedia.org/wikipedia/labs/e/ee/WMF_Eqiad_EF_Test_Topo.drawio.png), [switch failure](https://upload.wikimedia.org/wikipedia/labs/0/09/Eqiad_Spine_Failure_Topo.png) and [uplink failure](https://upload.wikimedia.org/wikipedia/labs/7/73/Eqiad_Spine_CR_Link_Failure.png). The topology stays in place. The failure marker moves from a box to a specific line. One leaf with a test server gets full detail. Five peers remain small but each retains both uplinks. Red links already mean server access here. Color alone cannot distinguish a failure. The [test notes](https://wikitech.wikimedia.org/wiki/VXLAN-EVPN_Network_Testing_-_Eqiad_Expansion#Test_Topology) explain why two leaf devices temporarily performed aggregation too. Imposing a textbook Clos would introduce devices that were absent.

### ISP, exchange and backbone

| Drawing | What to look at | Consequence for reconstruction |
| --- | --- | --- |
| [Andrews & Arnold, London, March 2024](https://www.aa.net.uk/media/images/AA-Customer-Network.width-1280.png) · [operator notes](https://www.aa.net.uk/broadband/our-network/) | Read left to right from wholesale carriers through two vertically aligned London sites to transit and exchange providers. Router stacks fade out. Multiple paths terminate at the same external organization. | Distinguish a role, an organization, a facility and a device. Counting silhouettes will miscount routers. Preserve asymmetric upstream choices. |
| [AMS-IX Amsterdam platform](https://cms-new.ams-ix.net/images/_contentBlockGraphicLarge/AMS-IX-topology_amsterdam-platform_2026_06.png) · [operator notes](https://www.ams-ix.net/ams/documentation/ams-ix-topology) | Two P routers sit over a long row of PE locations. A repeated vertical customer handoff makes exceptions with no PXC symbol visible. Many diagonals cross between tiers. | Consistent ordering lets readers check dual attachment. Hiding a second upstream to reduce crossings would destroy the answer. A missing symbol alone does not prove absent hardware. |
| [Internet2 engineering map, 29 March 2010](https://docs.globalnoc.iu.edu/uploads/6b/2f/6b2f0d12ae752787b80862d95211259a/Internet2-IP-map.pdf) | A small geographic backbone remains visible behind regional participant tables. The legend distinguishes participant categories and marks multihoming. | Membership in a regional list is different from a direct session to the core. A participant can occur in several lists. Preserve one identity when evidence warrants it. |
| [GÉANT IP topology, slide 4](https://indico.cern.ch/event/725706/contributions/3122038/attachments/1744181/2823125/2018-10-30_ECapone_GEANT-Updates.pdf#page=4) | Hub labels occupy the centers of fans of external AS clouds. The legend distinguishes PoP roles, capacities and logical connections. London has two distinct PoPs. | Keep link capacity, aggregation, relationship kind and evidence status independent. A city name does not identify one router or even one PoP. |

### WAN overlays

**[Cisco IWAN, figure 20, printed page 38](https://www.cisco.com/c/dam/en/us/td/docs/solutions/CVD/Mar2017/CVD-IWANDesign-MAR2017.pdf#page=42)** · Thin transport lines converge on the Internet. Two sets of wide tunnels lead to different hubs. Only one shortcut between spokes is highlighted. A common transport does not establish overlay membership. Shared hub configuration alone cannot establish a dynamic spoke session.

**[Mixed Cisco and Juniper lab](https://github.com/Mountfestus/secure-enterprise-mpls-ipsec/blob/8fc52bbbb494fe6f50a5bff29540f3a4ecec14d7/LAB_TOPOLOGY.png)** · Two site boxes flank the provider. The Internet is abstracted, while the MPLS cloud contains an explicit PE–P–PE chain. A separate tunnel ends at the firewall near the provider edge. Extending that tunnel to the remote LAN or customer edge would misplace the endpoint. See the [independent configuration check](wan-analysis.md#ground-truth-and-remaining-work).

## Implications for the engine and Opus

These are criteria for reviewing a future rendering. They impose no layout algorithm, stencil set or canvas implementation.

| Question a reader should be able to answer | Data to keep available | A result to reject |
| --- | --- | --- |
| Which cable can be unplugged? | Two port IDs per observed link, member-to-bundle declarations, evidence for each end | Converting a bundle into an additional physical cable or erasing the second member |
| Which address is the gateway? | Scoped LAN, interface IP and mask, local virtual IP declaration, separate operational state | Assigning the VIP to an elected owner from configuration alone |
| Which LAN with this same prefix? | Source and interface identity, local routing context, corroborated continuity, explicit overlay candidates | A single global subnet bar for every occurrence of the prefix |
| Where does this VPN actually terminate? | Transport endpoint, configured peer, parent carrier, remote LAN associations, independent viability and flow state | A line to the farthest reachable-looking device, or a made-up ISP router |
| What changed between two captures? | Stable device and port keys, scope, capture time and evidence for each change | Disappearing inventory interpreted as a failure or moving unrelated nodes on every comparison |

For a first review, trace one redundant access switch, one virtual gateway and one spoke across the relevant drawings. Check whether both endpoints are readable, parallel links remain individually identifiable, labels clear unrelated lines, every omission has a reason, and an unchanged endpoint keeps its place across failure scenarios. Measure these separately from reconstruction accuracy. No frontend layout was evaluated here.

## Measured comparison against the enterprise example

The [optional Rust check](../tests/curated_maps.rs) reads the nine original case-study text files locally. The drawings supply expected facts only. The comparison uses source, interface and full address with mask, source/interface/virtual IP, or source/physical port/local bundle. It expands abbreviated addresses using the subnet printed on the drawing.

| Selected facts visible on the drawings | Before at `fdc572d` | After |
| --- | ---: | ---: |
| Access and core switch SVI address tuples | 0/15 | 15/15 |
| Core switch virtual gateway declarations, two per subnet | 0/12 | 12/12 |
| Physical port membership in local port-channels | 0/8 | 8/8 |

The old parser retained nine of the fifteen address values but lost their numbered SVI identities. It also missed all six addresses from one unindented core excerpt. The corrected result has zero extra tuples in the scored set. The two outside switches have management addresses in the excerpts that the logical drawing omits. Those addresses are deliberately outside the comparison.

This is an inspected regression case. The score does not measure cable discovery, shared subnet recovery, drawing similarity, production accuracy or live state. There are eleven device symbols on the cabling sheet. The original review read seven switches. The [ScreenOS adapter](vendor-import.md) now also reads both NetScreen firewall excerpts and tests separate interface and management addresses. The two ISP configurations remain absent. No physical observations were supplied and no cables were emitted. A future test should supply the cabling sheet separately as evidence and score tagged continuity against the logical sheet, including denial cases and duplicate LANs at disconnected sites.

To repeat, save the nine linked excerpts from the case study under their original names in a separate directory. No third-party excerpts or image assets are redistributed. From a Rust development shell with the vendored sources configured, run

~~~powershell
$env:TOPOLOGY_MAP_CASE = (Resolve-Path ..\packet-pushers-case).Path
cargo test --frozen --test curated_maps -- --include-ignored
~~~

Two self-contained regression tests run in the ordinary offline suite without these files.
