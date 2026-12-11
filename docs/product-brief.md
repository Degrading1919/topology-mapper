# Topology Mapper — Product Brief

*Working title. Concept and creative direction for the engineering agent. Dated 2026-12-11.*
*Companion files: `ui-mockup.png` (3840×2400 render of the target UI) and `ui-mockup-source.html` (the HTML/SVG the image was rendered from; useful for exact colours, sizes and glyph shapes).*

---

## 1. One-line pitch

A local, offline desktop application that does everything Draw.io does for network diagrams, plus one thing no diagram tool does: it **understands the network**. You can draw by hand, or drop in a folder of device configurations and get a correct, editable, multi-layer topology with every inferred link backed by the config lines that prove it.

## 2. Who it is for

- **Network engineers and architects** who document, design and change enterprise, data-centre and ISP networks.
- **Consultants, auditors and M&A/incident teams** who get handed a zip of configs and no access to the network. This is the core wedge. They need a trustworthy map in an hour, without plugging into production.
- **NOC/ops leads** who keep "golden" diagrams and want to see how far reality has drifted from them.

## 3. What exists today, and the gap

| Tool | What it does well | Where it falls short for engineers |
|---|---|---|
| draw.io / diagrams.net | Fast, free, offline editor with a large stencil set (Apache-2.0) | Shapes are pictures. A "router" has no interfaces, addresses or routing. No import from configs. Layout is basic. Diagrams drift from reality the day they are saved. |
| Visio + vendor stencils | Industry habit; good print output | Same as above, plus paid and Windows-only. |
| yEd | Best automatic layouts (hierarchic, organic, orthogonal) | No network model at all. Closed source. |
| Cytoscape / Gephi | Graph analytics at scale | Built for science networks, not engineering drawings. No ports, no interface-level links, weak hand editing. |
| Batfish | Strong multi-vendor config parsing; infers L3 adjacency and answers reachability questions | No diagram, no editor. Runs as a server. Accurate L1 topology needs a separate hand-written file. |
| NetBrain, SolarWinds NTM, Auvik | Live discovery (SNMP/CLI/LLDP) and auto-maps | Need live access to the network, a server, and usually a licence. Maps are generated rather than curated, and get messy at scale. They say little about why a link exists or how sure they are. |
| NetBox | Source of truth, cable traces | Inventory, not a drawing tool. |

**The opening:** nobody combines (a) a first-class hand-drawing canvas, (b) offline config-based reconstruction, (c) several views (physical, L3, routing, overlay) over one shared model, and (d) honest handling of uncertainty, meaning inferred devices, confidence levels and the evidence behind each link.

## 4. Product principles

1. **One model, many views.** Devices, interfaces, links, subnets, VRFs and sessions live in one model. Each canvas tab is a view that holds its own positions, styles and visible layers. Moving a node in the BGP view does not wreck the physical view.
2. **Evidence or it didn't happen.** Every derived fact (link, neighbour, VRF membership, inferred device) records where it came from: file, line range, and the parser rule. Clicking any object shows its proof.
3. **Never hide uncertainty.** Inferred and unresolved objects are drawn differently (dashed amber), carry a confidence level, and go in the Findings list. The tool never quietly "fixes" contradictory input.
4. **The human always wins.** Manual edits are layered on top of imported data and survive re-import. Pinned nodes are never moved by layout. A hand-drawn link can be marked "asserted" and is kept even if configs disagree.
5. **Density over decoration.** This is a professional instrument, not a SaaS dashboard. Use a dark neutral UI, small but legible type, monospace for anything an engineer would type, no cards with big padding, no gradients, no illustrations.
6. **Offline and local by default.** No account, no telemetry, no AI and no network access needed. Files are plain and readable with diff tools.

## 5. Workspace layout (see mockup)

```
┌ Menu bar ── project file · autosave state ─────────────────────────────────────────┐
├ Toolbar ── tools (V H N L T G B) · Layout ▾ · Link routing ▾ · Overlay routing ▾ ·  │
│            align/distribute/lock/collapse · Path trace · What-if · query bar · Import/Export │
├──────────────┬───────────────────────────────────────────────┬─────────────────────┤
│ LEFT         │ View tabs (saved views) · snapshot · compare  │ RIGHT               │
│ Model tree   ├───────────────────────────────────────────────┤ Inspector           │
│ Layers       │                                               │  identity + facts   │
│ VRF context  │            INFINITE CANVAS                    │  interfaces table   │
│ Saved views  │                                               │  routing neighbours │
│ Navigator    │                                               │  evidence (config)  │
│ (minimap)    ├───────────────────────────────┬───────────────┤  unresolved items   │
│              │ Findings · Unresolved · Address│ Path trace ·  │  change vs snapshot │
│              │ plan · Import log · Diff · Console│ What-if    │ (Style/Arrange/Notes│
├──────────────┴───────────────────────────────┴───────────────┴─────────────────────┤
│ Status: offline · counts · vendors · parse coverage · selection · xy · grid/snap · zoom │
└────────────────────────────────────────────────────────────────────────────────────┘
```

- **Left panel (≈250 px):** *Model* tab holds the Explorer tree (sites → groups → devices, with vendor badges and issue dots), *Layers* (eye/lock toggles, a line-style sample and a count for each layer), *VRF/routing context* chips that filter L3 views, *Saved views*, and the *Navigator* minimap. A *Library* tab holds icons, stencils and templates. An *Imports* tab lists each source file with its parse status.
- **Canvas:** infinite, with a dot grid (minor 16 px, major 80 px). It shows site boundaries as tinted, labelled regions; collapsed groups as stacked tiles with a count; free text boxes and sticky notes; a floating quick-action bar near the selection; and rich hover cards.
- **Right panel (≈400 px):** context-sensitive *Inspector* with stacked, collapsible sections, plus *Style*, *Arrange* and *Notes* tabs. For a link it shows both endpoints, addressing, speed, LAG members, how the link was discovered and its confidence.
- **Bottom panel (≈210 px, collapsible):** *Findings*, *Unresolved*, *Address plan* (IPAM-style subnet tree with overlap flags), *Import log*, *Snapshot diff*, *Console* (on the left), and *Path trace / What-if / Reachability* (on the right).
- Every panel can be docked, undocked, resized and hidden. `F11` / `⌘.` gives a canvas-only presentation mode.

## 6. Core functionality

### 6.1 Canvas and manual diagramming
- Infinite pan/zoom canvas that stays smooth at 5,000 nodes and 20,000 links. Rendering must be GPU-accelerated or canvas-based, not one DOM element per object.
- Objects: **device nodes**, **links** (between nodes, or between named interfaces on nodes), **text boxes** (rich text, markdown-lite), **groups** (logical, can be collapsed into one node), **boundaries** (site, zone, AS, VRF or security-zone regions that can be nested; drawn as tinted regions that never get auto-collapsed), **images**, and an **auto-legend** object that reflects the layers visible in the view.
- Editing: multi-select, marquee, lasso, copy/paste with interface remapping, duplicate-with-increment (`leaf-01` → `leaf-02`, IPs +1), smart guides, snap to grid/objects/ports, align and distribute, z-order, **lock** (position), **pin** (excluded from auto-layout), undo/redo with a visible history list.
- Collapsible subnetworks: any group can collapse into a stack tile showing a member count. Links to members are bundled into one edge with a count (e.g. `×31`). Expanding restores the stored internal layout.
- Node labels are editable in place and template-driven (e.g. `{hostname}` / `{model} · {mgmt_ip}`), set per view.

### 6.2 Layout algorithms (interchangeable, apply to view or selection)
- **Hierarchical / layered**: tiers by role (edge → firewall → spine → leaf → access), direction configurable.
- **Force-directed**: organic, for exploring unknown networks.
- **Radial**: centred on a chosen node or AS, good for BGP views.
- **Orthogonal grid**: rack-and-row style with port-aware placement.
- **Group-aware**: lay out inside each boundary first, then arrange the boundaries.
- Always respect pins, locks and boundaries. Layout runs are undoable, and the user previews the result before accepting it. Candidate libraries for research: ELK (`elkjs`, layered and others), libavoid (orthogonal connector routing), cola/WebCola (constraint-based force layout), d3-force.

### 6.3 Link routing (set per link, per layer, or per view)
- Straight, Bézier curve, elbow/orthogonal (obstacle-avoiding), and manual (user waypoints that are kept).
- Parallel links fan out automatically. A LAG renders as one thick double-stroke with a `2×100G` pill and expands to its member links on demand.
- In the default style, physical links are orthogonal and overlay links (tunnels, BGP sessions) are Bézier curves, so the two read as different things at a glance.
- Port labels sit at the link ends, offset past the node's text. Middle labels carry speed, protocol or a count.

### 6.4 Import and automated reconstruction
- **Input:** drag in files, folders or archives of running/startup configs. Also accept optional `show` outputs (LLDP/CDP neighbours, ARP, MAC tables, `show interfaces`, `show ip bgp summary`, routing tables), CSV/YAML inventories, and NetBox exports. Device identity, vendor and OS are auto-detected per file, and the user can override them.
- **Vendor coverage target (v1):** Cisco IOS/IOS-XE, NX-OS, IOS-XR; Juniper Junos (curly and `set` formats); Arista EOS; Palo Alto PAN-OS (XML/set); Fortinet FortiOS. **v2:** Nokia SR OS, Huawei VRP, MikroTik, Cumulus/SONiC, Check Point, VyOS. Parsers are plug-ins behind one vendor-neutral intermediate model, so adding a vendor never touches the UI.
- **Secrets are redacted on import by default** (passwords, keys, SNMP communities, PSKs). Redaction is shown in the evidence viewer and recorded in the project.
- **Relationship extraction, from strongest to weakest evidence:**
  1. LLDP/CDP neighbour tables, both ends agreeing.
  2. Point-to-point subnets (/30, /31, /127) with exactly two members in the same VRF.
  3. Routing adjacencies (OSPF/IS-IS network + area, BGP neighbour ↔ local address, matching ASNs).
  4. Shared multi-access subnets (one L2 segment, with an implied switch if no switch is modelled).
  5. Tunnel endpoints (GRE/IPsec/DMVPN peers, VXLAN VTEPs and VNIs, EVPN route-targets).
  6. Interface descriptions (a weak hint only; flagged when it contradicts stronger evidence).
- **Missing infrastructure:** when a neighbour address resolves to no known device, create an **inferred node** (e.g. carrier PEs synthesised from eBGP peers in one AS, or an "unmanaged L2" switch when several MACs or LLDP neighbours appear on one port). Inferred nodes are dashed amber with a `?`, and can be promoted to real nodes when a config arrives.
- **Overlapping address spaces:** all address logic is VRF-scoped. A duplicate inside one VRF is an error. An overlap across VRFs is informational, unless route-target import/export lets the two meet, which is a warning (see the `192.168.10.0/24` finding in the mockup).
- **Re-import is idempotent:** a new snapshot is matched to existing objects by hostname, serial and interface. Manual positions and edits are kept, and the changes appear in *Snapshot diff*.
- **Confidence** (High / Medium / Low / Asserted) is stored for every link and inferred object, together with the evidence list.

### 6.5 Independent relationship layers
Physical · LAG · L2/VLAN domains · L3 subnets · OSPF/IS-IS · BGP sessions · Overlay IPsec/GRE/DMVPN · Overlay VXLAN/EVPN · Inferred · Path trace · Annotations. Each layer can be toggled and locked, and each has its own default link routing. A view is a saved combination of layers, a filter (query and VRF), a layout and positions. Ship default views for Physical, L3 per VRF, BGP (radial by AS) and Overlay.

### 6.6 Inspection
- **Device:** identity, vendor/OS/model, loopbacks, management address, ASN, VRFs, source files and hashes, parse coverage, confidence, and an interfaces table (state, address, VRF, resolved peer and how it was learned). It also lists routing neighbours with policies, the **evidence viewer** (config excerpt with derived facts highlighted and tagged in the margin), unresolved items with one-click actions (*Attach config…*, *Resolve…*, *Accept*), and changes since the compared snapshot.
- **Link:** both endpoints and interfaces, addressing, VRF, speed and MTU on each side (with mismatches flagged), LAG members, evidence and confidence.
- **Subnet / VRF / AS:** members, gateways, overlaps, route-target relationships.

### 6.7 Files, import, export
- **Native project `.tmap`:** a zip-compatible bundle containing `model.json` (canonical model), `views/*.json` (layout and style per view), `sources/` (redacted originals plus hashes), `icons/` (custom icons) and `snapshots/`. It is deterministic, pretty-printed and stably ordered, so Git diffs stay meaningful. An "unpacked directory" mode supports Git workflows.
- **Export:** PNG and JPEG (choice of scale and DPI, transparent background option), SVG (real text, not outlines, with layers as `<g>` groups), and PDF (vector, multi-page with page tiling and a title block). Export scope can be the current view, the selection, or every view in one PDF. CSV/XLSX export for interface tables, cabling list, IP plan and findings. Also GraphML, draw.io XML and Visio-compatible VSDX for hand-off. A sanitised export removes addresses and hostnames for sharing outside the organisation.
- **Fonts:** any font installed on the OS can be used for labels and text boxes, with a font picker that lists system families. Embed fonts in PDF/SVG where licensing allows, otherwise fall back. The UI itself uses Inter and JetBrains Mono, bundled because both are OFL-licensed.

## 7. Interaction model

- **Keyboard first.** Tools: `V` select, `H` pan (or hold Space), `N` device, `L` link, `T` text, `G` group, `B` boundary. `⌘K` command palette (every action, view and device). `⌘F` query bar. `⌘G` / `⌘⇧G` group / ungroup. `⌘L` lock, `P` pin, `C` collapse/expand, `⌥1–4` focus a panel, `[` `]` cycle views, `F` zoom to selection, `⇧1` zoom to fit.
- **Query bar** with a small filter language that drives selection, highlighting and view filters: `role:spine vendor:arista`, `site:dc1 has:unresolved`, `vrf:CORP subnet:10.40.0.0/16`, `link.speed>=100g`, `confidence<high`. Matches can be dimmed, isolated, selected or saved as a view.
- **Direct manipulation:** drag from a node's port ring to make a link; the link snaps to a free interface (or asks for one). Double-click to edit a label. Alt-drag duplicates. Pressing `Tab` on a selected node walks its neighbours.
- **Floating quick bar** above or next to the selection: Trace from here, Group, Lock, Layout selection.
- **Hover cards** show the most useful facts for an object (see the inferred link in the mockup). They are never modal.
- **Cross-highlighting:** selecting a finding, trace hop, table row or tree item highlights and frames it on the canvas, and the reverse also works.
- **Non-destructive analysis:** path trace and what-if results draw on their own layer and never change the model.

## 8. Visual language

- **Theme:** dark neutral graphite by default (`#0f1217` canvas, `#151a21` panels, `#2b3440` hairlines). A light theme is required for printing and exports. The *export* theme is chosen independently of the UI theme.
- **Colour encodes meaning, never vendor:**
  - Physical: grey `#8a96a8`. Width scales with speed (1G 1.1 px, 10G 1.5, 40G 2.0, 100G+ 2.6). LAG is a double-stroke.
  - BGP: orange dotted `#f08a3a`. OSPF/IS-IS: green `#4fbf7a`. L3 subnets: blue `#6aa7ff`.
  - IPsec/GRE: violet dash-dot `#a77cf2`. VXLAN/EVPN: teal dashed `#2fb8a6`.
  - Inferred: amber dashed `#b77a3c`, with dashed tile outline and `?`. External/unmanaged: grey dashed.
  - Path trace: electric cyan `#36d7ff` with a soft glow, and SRC/DST tags.
  - Severity: error `#f0524f`, warn `#e8b23a`, info `#6aa7ff`, shown as small badges on the top-left corner of a node.
  - VRFs get user-assignable colours, used in chips, tables and L3 views.
- **Nodes:** 36 px rounded tile carrying a monochrome role glyph, a tiny two-letter vendor/OS badge (`JN`, `AR`, `NX`, `XE`, `PA`, `FG`), an issue badge, and a lock badge. Under the tile go the hostname (Inter 10.5/600, with a halo against the canvas) and a sub-label (JetBrains Mono 8.6, muted). The role is the shape; the vendor is metadata.
- **Boundaries:** 4–5% tinted fill, a 1 px border at 50% opacity, an uppercase tracked title plus a muted metadata line, and dashed when external or opaque (carrier cloud, Internet).
- **Typography:** Inter for UI, JetBrains Mono for addresses, interfaces, config and anything copy-pasteable. Tabular numerals everywhere.
- **Density targets:** 19–20 px table rows, 24 px section headers, 11 px base UI text. At 1920×1200 a useful view holds about 60 labelled nodes with readable port labels (the mockup shows 48 on a 97% zoom).

## 9. Icon library decision

- **Bundle the draw.io / jgraph network stencils** (the `mxgraph.networks` and "Network 2" sets in the `jgraph/drawio` repository, Apache-2.0). They are vendor-neutral, widely recognised, broad (routers, L2/L3 switches, firewalls, load balancers, wireless, servers, storage, cloud, users), and their licence allows redistribution. Convert them to clean SVG symbols at build time, keep the licence file, and record the source. *Engineering agent: confirm the licence on the exact files you take before shipping.*
- **Also ship a compact "role glyph" set as the default canvas style** (what the mockup uses): about 30 original monochrome line glyphs drawn on a 32 px grid, following the long-standing industry conventions (router = disc with arrows, switch = box with opposing arrows, firewall = brick wall). These must be drawn fresh for this project, not traced from any vendor's set. They stay legible at 24–36 px and recolour through `currentColor`. Users can switch per view between *Glyph* (dense) and *Detailed* (draw.io stencils).
- **Custom icons:** import PNG/SVG one at a time or as a folder into a project-local or user-global library, then map icons to devices by rule (e.g. `model:PA-*` → icon). Official vendor icon sets, such as Cisco's, are free to download but not openly licensed, so they are supported as user imports, not bundled.

## 10. Extra features engineers will value

1. **Path trace (offline):** VRF-aware hop-by-hop forwarding from the parsed RIB/FIB approximation, ACL/zone policy, NAT and PBR where parsable. Shows ECMP branches and marks opaque segments (carrier clouds) honestly.
2. **What-if failure:** fail a node, link or site and see the re-converged paths, isolated segments and single points of failure.
3. **Findings engine:** a set of offline checks, each with evidence. Examples: duplicate IPs, VRF overlaps that can leak, MTU/speed/duplex mismatches, one-sided LAG, OSPF area or timer mismatch, BGP peers without a far end, description vs. LLDP contradictions, unused interfaces, single-homed sites, missing FHRP, and lines that could not be parsed. Findings can be accepted, snoozed or marked open.
4. **Snapshot diff:** compare two imports. Shows added, removed and changed devices, links, routes and config stanzas, highlighted on the canvas. Supports change-window documentation (e.g. the "CHG-4471 cut-over" view).
5. **Address plan view:** VRF-scoped subnet tree, utilisation, overlaps, gaps and next free prefix.
6. **Cabling and BOM reports:** cable list (A-end/B-end/speed/optic) and device inventory, exportable to CSV/XLSX.
7. **Drift against design:** mark a view as the "intended design" and flag where imported reality differs.
8. **Annotations as first-class objects:** sticky notes tied to devices or links, and change tickets linked from notes.
9. **Sanitised sharing:** export with hostnames and addresses replaced by stable aliases.
10. **Plug-in SDK:** parsers, findings checks and exporters as sandboxed plug-ins with a published intermediate model schema.

## 11. Non-goals (v1)

Live polling or monitoring, SNMP discovery, pushing configs, multi-user real-time collaboration, cloud sync, and any required AI features. The architecture should still leave room for optional live discovery and collaboration later.

## 12. Technical direction (for the engineering agent to validate)

- Cross-platform desktop app (Windows, macOS, Linux) that runs fully offline. Tauri (Rust core plus web UI) or Electron are both reasonable; prefer a Rust or other compiled core for parsing and analysis speed.
- Render the canvas with WebGL or Canvas2D using a scene graph and spatial index. Use SVG only for export.
- Parsing: line- and stanza-aware parsers per vendor that output a typed vendor-neutral model, with every fact carrying `{file, line_start, line_end, rule_id}`. Study Batfish's data model and published lessons, but do not depend on a server.
- Layout: ELK (layered), libavoid (orthogonal routing), a constraint-based force engine, all run in a worker so the UI never blocks. Check licences (ELK is EPL-2.0, libavoid is LGPL).
- Testing: a corpus of synthetic multi-vendor configs that includes deliberately broken cases (missing devices, contradictory descriptions, overlapping VRFs). Golden-file tests for parsers. Visual regression tests for rendering and exports.

## 13. Suggested delivery phases

1. **Editor core:** canvas, objects, groups and boundaries, layouts, link routing, `.tmap` save/open, exports, icon libraries, text and fonts.
2. **Model and import:** intermediate model, IOS-XE/NX-OS/Junos/EOS parsers, link extraction tiers 1–4, inspector, evidence viewer, layers and views.
3. **Reconstruction depth:** PAN-OS/FortiOS/IOS-XR parsers, inferred nodes, VRF-scoped overlaps, tunnels and overlays, confidence levels, findings engine, re-import merge.
4. **Analysis:** path trace, what-if, snapshot diff, address plan, reports, sanitised export, plug-in SDK.

**Acceptance bar for the mockup's scenario:** importing about 60 mixed-vendor configs (two data-centre fabrics, a campus, 41 branches, a carrier L3VPN, IPsec to a cloud VPC) should produce, without manual input, the topology in `ui-mockup.png`: three inferred PEs, the inferred unmanaged switch, and the findings listed in the mockup. It should do this in under 10 seconds on a mid-range laptop.

## 14. Mockup walkthrough (what each part of `ui-mockup.png` demonstrates)

- **Fictional network "Kestrel Logistics":** DC1 Reston (Juniper MX edge, Palo Alto HA pair, Arista EVPN fabric), DC2 Phoenix (Cisco ASR, FortiGate pair, Nexus fabric), HQ campus (Catalyst 9500 SVL core, collapsed access stacks, WLC, Juniper lab switch), three expanded branches plus a collapsed `+38`, an opaque carrier L3VPN, and an IPsec-attached cloud VPC. All AS numbers and public addresses come from documentation ranges.
- **Selection:** `dc1-wan-r1` (pinned). The inspector shows its interfaces, its BGP peers resolving to an inferred `PE-A ?`, the Junos lines that prove the VRF CORP link (highlighted and tagged), two unresolved items, and its config changes since the compared snapshot.
- **Hover card** on an inferred branch→PE link with its evidence and Medium confidence.
- **Path trace** in cyan from an HQ user VLAN to a DC2 server, crossing the opaque carrier segment. The hop table sits at bottom right.
- **Layers** show physical, LAG, BGP, IPsec and inferred turned on, with L2, L3, OSPF and VXLAN turned off. Overlay routing is Bézier while physical routing is orthogonal.
- **Findings** include a duplicate IP, an inferred unmanaged L2 segment, a cross-VRF overlap with route-target leak, a description-vs-LLDP contradiction, an MTU risk, a single-homed edge, an SD-WAN health-check gap and parse coverage, each with its evidence pointer.
- **Free text box:** a change-window sticky note, showing annotation as a first-class canvas object.

---

*Research references:* Batfish topology docs (batfish.readthedocs.io), "Lessons from the evolution of the Batfish configuration analysis tool" (SIGCOMM '23), ELK Layered and the ELK libavoid integration (eclipse.dev/elk), jgraph/drawio (github.com/jgraph/drawio), and network-mapping tool round-ups from Auvik, Domotz and TrustRadius (NetBrain vs. SolarWinds NTM).
