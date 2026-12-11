# Handover prompt: finish the Topology Mapper native frontend

You are taking over an in-progress implementation. Read this whole document
before touching code. Everything here was true at commit time on
2026-12-11; check anything that might have changed (especially Sol's engine
branch) before relying on it.

---

## 1. The assignment (from the product owner, Collin; verbatim intent)

> Implement the actual frontend and interactive diagramming workspace within
> the existing branch of the topology-mapper repository. Sol is independently
> developing the reconstruction and analysis backend. We are favoring a native
> Rust architecture with lightweight visualization suitable for budget Windows
> laptops. Investigate egui/eframe and other appropriate native Rust frameworks
> before selecting your implementation approach. Avoid Electron, browser
> runtimes, servers and unnecessary dependencies. The entire repository must
> be self-contained, with vendored dependencies and legally redistributable
> build tooling, allowing offline compilation and execution on Windows after
> transferring the repository via flash drive. Implement the frontend
> faithfully to the product brief and mockup, including fully functional
> manual diagramming capabilities. Use representative fixture data for
> backend-dependent functionality, clearly distinguishing temporary fixtures
> from implemented capabilities. Coordinate the integration contract around a
> shared network data model. Provide documented, typed connection points,
> example inputs and outputs, and an integration handover explaining precisely
> how Sol should connect the backend without rewriting the frontend.
> Prioritize visual fidelity, responsiveness, memory efficiency, usability and
> modularity. Ensure smaller topology maps perform well on low-end hardware.
> Commit and push your work to your existing branch without merging into main.

Hard rules that follow from this:

* Repository: `degrading1919/topology-mapper`. Work **only** on branch
  `claude/project-thread-jf32xg`. Never merge to `main`. Push with
  `git push -u origin claude/project-thread-jf32xg`.
* A draft PR from that branch may already exist; update it rather than
  opening a second one.
* Do not modify Sol's engine code (`src/*.rs` at the repo root, package
  `topology-mapper-engine`) except where the integration genuinely needs it,
  and say so explicitly in the PR if you do. Sol works in parallel on branch
  `codex/reconstruction-engine` (already merged into this branch at 475ebae).
* No Electron / webview / local server / browser runtime. No new network
  dependency at runtime. No AI/external service in normal use.

## 2. Reference material (all in the repo)

| What | Where |
|---|---|
| Product brief (source of truth for features) | `docs/product-brief.md` |
| Approved UI mockup (3840×2400) | `docs/images/ui-mockup.png` |
| Current app screenshot (Xvfb, 1920×1160, demo project) | `docs/images/frontend-2026-12-11.png` |
| Sol's integration notes for us | `docs/rust-integration.md` |
| Sol's architecture / validation docs | `docs/architecture.md`, `docs/validation.md` |
| Sol's offline Windows build | `Build.ps1`, `tools/Test-Portable.ps1`, `vendor/toolchain/*`, `.github/workflows/windows-offline.yml` |

The mockup HTML source is also in the project files
(`/mnt/project-files/topology-mapper-concept/ui-mockup-source.html`) if you
have access; it is useful to read exact colours and spacings.

## 3. Decisions already made (do not relitigate)

* **Framework: egui/eframe 0.35 with the glow (OpenGL) renderer**, immediate
  mode, custom-painted canvas. Reasons: single small native binary, no
  runtime, works on old Intel iGPUs with GL 3.3 / ANGLE-free, immediate mode
  makes a canvas with thousands of shapes trivial, MIT/Apache licensed.
  Considered and rejected: iced (retained model makes a custom canvas
  heavier, wgpu needs DX12/Vulkan), Slint (GPL/commercial licensing friction
  for redistribution), gpui / Xilem (immature on Windows), fltk-rs (C++
  toolchain dependency). **Write this up as an ADR** (`docs/adr/0001-ui-framework.md`) — not done yet.
* **Toolchain is pinned by Sol: Rust 1.92.0, target
  `x86_64-pc-windows-gnu`**, vendored in `vendor/toolchain` and assembled by
  `Build.ps1`. Consequence: **eframe/egui must stay at 0.35** (0.36+ needs
  Rust 1.95). resvg/usvg 0.45 + svg2pdf 0.13 (svg2pdf pins usvg 0.45),
  image 0.25 (png, jpeg features only), rfd 0.15 as a Windows-only
  dependency (native file dialogs via Win32, no GTK on Linux).
* One model, many views. Positions, routing, boundaries, text boxes, groups,
  layer visibility, overlays, VRF filter and camera are **per view**.
* Every derived fact can carry `Evidence { source, line_start, line_end, rule, fact }`.
* `Origin` = Parsed / Inferred / External / Manual; `Confidence` =
  Low / Medium / High / Asserted. Inferred objects are drawn dashed amber.
* Colour encodes **layer**, never vendor. Dark graphite UI, Inter +
  JetBrains Mono (both SIL OFL, bundled in `assets/fonts`).
* Icons: original role-glyph set (`tm-diagram/src/glyph.rs`) + 27 Material
  Design Icons (Apache-2.0, `assets/icons/mdi`). **Deviation from the brief:**
  the brief named the draw.io network stencils; the session's GitHub access
  was scoped to this repo only, so they were not fetched. If you can obtain
  them legally (Apache-2.0, jgraph/drawio `src/main/webapp/stencils`), they
  can be added as another `library.rs` category; otherwise keep MDI and
  record the deviation in the README.
* The frontend talks to backends only through the `tm_model::api::Backend`
  trait (in-process) or the NDJSON wire protocol `tm_model::wire`
  (out-of-process). The integration point is **one function**:
  `crates/tm-app/src/backend.rs::create_backends`.
* Everything produced by fixtures is labelled **FIXTURE** in the UI (canvas
  badge, status bar, inspector, findings header, path-trace/what-if/diff
  result headers, About box, menu lines). Keep it that way.

## 4. Workspace layout (what exists)

Root `Cargo.toml` keeps Sol's `[package] topology-mapper-engine` and adds a
workspace (`resolver = "3"`), members `.`, `crates/tm-model`,
`crates/tm-diagram`, `crates/tm-fixtures`, `crates/tm-engine-adapter`,
`crates/tm-app`; `default-members = [".", "crates/tm-app"]`. Shared deps are
in `[workspace.dependencies]`. Release profile: opt 3, codegen-units 16,
strip, panic = abort. Dev profile opt-level 1, deps opt-level 2.

`Cargo.lock` was regenerated with Rust 1.92; Sol's pinned versions are
preserved (only extra versions were added).

| Crate | Purpose | Status |
|---|---|---|
| `crates/tm-model` | **Shared contract.** `net.rs` = `NetworkModel` and all entities (Site, Device, Interface, Link, Subnet, Vrf, RoutingSession, Tunnel, Finding, Unresolved, SourceFile, Evidence, ObjectRef …). `api.rs` = `Backend` trait + request/response types (Import, Analyze, PathTrace, WhatIf, Diff), `BackendInfo`/`Capabilities`, `Progress`, `BackendError`. `wire.rs` = NDJSON protocol (`Request{id, method, params}`, `Response` progress/ok/error) + `serve_stdio`. `SCHEMA_VERSION = "1.0"`. | Done, compiles, serde-stable. Needs doc examples (see §6). |
| `crates/tm-diagram` | Headless diagram engine: `doc.rs` (`.tmap` Document, views, nodes/edges, boundaries, text boxes, groups, camera), `scene.rs` (resolves a view into drawable geometry: collapsed groups, layer filtering, parallel-edge offsets, routing straight/Bézier/orthogonal/manual), `layout.rs` (hierarchical, force-directed, radial, grid; pinned/locked nodes stay fixed), `style.rs` (dark + light themes, edge styles), `glyph.rs` (role glyphs), `library.rs` (MDI icons), `build.rs` (model → document, preserves manual edits/positions on re-import), `export.rs` (SVG/PNG/JPEG/PDF through resvg/svg2pdf with bundled + system fonts). | Done, tested. |
| `crates/tm-fixtures` | **TEMPORARY.** `kestrel_model()` (the mockup's fictional "Kestrel Logistics" network, ~47 devices, findings, unresolved, 3 embedded fictional configs in `src/configs/`), `kestrel_document()` (mockup positions, 11 boundaries, sticky note, 4 views), `FixtureBackend` (import returns the fixture model; path trace = hop-count BFS; what-if = connectivity only; diff = canned). `examples/export_demo.rs`. | Done, tested. |
| `crates/tm-engine-adapter` | `EngineBackend`: real import through Sol's `topology_mapper_engine::reconstruct_with` (+ Batfish layer-1 JSON detection), `convert()` maps Sol's `Snapshot` → `NetworkModel`. Role is guessed from hostname (marked "heuristic" in attributes). | Done, 1 test against the real engine. |
| `crates/tm-app` | The desktop app, binary `topology-mapper-app`. | **Compiles and runs; renders the demo very close to the mockup (see screenshot). Interactions are written but have not been exercised by tests.** |

`tm-app/src` modules:

* `main.rs` — CLI (`[FILE.tmap]`, `--empty`, `--backend <exe>` / `TM_BACKEND`, `--export <in.tmap|demo> <out.png|jpg|svg|pdf>` headless, `--screenshot <png>` render-once-and-exit, `--size WxH`, `--select-demo`), `windows_subsystem = "windows"` in release, NativeOptions (no MSAA/depth/stencil).
* `app.rs` — `App` state and **all document commands** (every mutation calls `checkpoint()` first → undo/redo of everything except the model, 80 levels). Commands: new/open/save, import (async via backend worker), trace, what-if, poll_backend, delete, select all, copy/paste/duplicate (with hostname and IPv4 increment), add node/edge/text/boundary, snap, group/ungroup/collapse, lock, pin, align/distribute, animated auto-layout (whole view or selection), add/close/switch view, custom icon import (embedded base64 in .tmap), apply icon, query, export, font loading from OS, focus/select model objects. Screenshot capture at the end of `ui()`.
* `backend.rs` — `create_backends` (INTEGRATION POINT), worker thread + channels (`BackendHandle::submit/info/busy/cancel`), `ProcessBackend` for an external exe speaking `tm_model::wire`.
* `canvas.rs` — world↔screen transform, culling, level of detail (simple tiles below 32 % zoom, labels hidden below 42 %), quantised font sizes (keeps the glyph atlas small), grid, boundaries, expanded-group hulls, edges with dash patterns, LAG cores, path-trace glow, SRC/DST tags, what-if dead links, query/VRF dimming, pills, port labels (all when overlay on, or for selected nodes), warn markers, nodes (glyph / library / custom icons, OS badge, count stack, issue dot, lock/pin markers, label + sublabel with halo), text boxes (plain/sticky/box, OS fonts), FIXTURE badge. Tools: select / marquee / move with grid snap + smart guides / containers move their contents (Alt = not) / pan (middle, right, Space, Pan tool, Shift+wheel) / zoom at pointer / Link tool and Alt+drag link creation / boundary create + resize handles / edge handles (manual waypoints insert/move/remove, orthogonal middle segment, Bézier controls) / inline label editing for nodes, edges and boundary titles / multi-line text editing / double-click empty canvas to drop a device / hover card for links / floating quick bar (Trace · Group · Lock · Layout) / context menu.
* `chrome.rs` — `Cmd` enum (single source for menus, shortcuts, palette), menu bar, toolbar, view tabs (rename by double-click, close, +), status bar (counts, vendors, parse coverage, FIXTURE, progress + cancel, selection, cursor, grid/snap, zoom slider, frame time), export dialog, in-app path prompt (non-Windows), command palette (Ctrl+K), help, about. File dialogs: rfd on Windows.
* `panels.rs` — left: Model tab (explorer tree by site with badges/issues/locks + filter, layers with eye/lock/sample line/count, pseudo-layers, VRF chips filter, saved views, navigator minimap with click/drag), Library tab (glyphs, MDI, custom icons, import), Imports tab (sources → evidence viewer). Right: Inspector (device: header chips, key/values, interfaces table, BGP neighbours, unresolved with actions, change vs previous snapshot; manual node editor with free properties; group; edge editor incl. ports/layer/kind/speed/LAG/warn + model link + routing; text editor incl. OS font picker; boundary editor; document overview with backend table) + evidence viewer with highlighted lines and fact annotations; Style; Arrange; Notes. Bottom: Findings (severity filter, row click selects + frames + opens evidence, right-click to open/snooze/accept), Unresolved, Address plan, Import log, Snapshot diff, Console; right side Path trace (form + hops table), What-if, Reachability (graph-only, labelled FIXTURE).
* `shortcuts.rs` — all keyboard shortcuts, nudging with arrows.
* `query.rs` — query language (`role: site: vendor: os: vrf: ip: origin: has:`, `-` negation, AND); has a unit test.
* `icons.rs` — texture cache for library/custom icons, base64 encode/decode (+ test).
* `theme.rs` — colours, fonts, dense dark style.

## 5. Verified state at handover

* `cargo +1.92.0 build -p tm-app` compiles (2 dead-code warnings:
  `App::vrf_dim`, `panels::Cell::Bars`).
* `cargo +1.92.0 test -p tm-app -p tm-fixtures -p tm-diagram -p tm-engine-adapter` → all pass
  (query, b64, layout ×2, engine adapter, fixtures ×4 including every export format).
* Running under Xvfb with `--screenshot` produces
  `docs/images/frontend-2026-12-11.png`; compare it with
  `docs/images/ui-mockup.png`. Needs `libxkbcommon-x11-0` on Linux and
  `LIBGL_ALWAYS_SOFTWARE=1`:
  `LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s "-screen 0 1920x1200x24" ./target/debug/topology-mapper-app --size 1920x1160 --screenshot /tmp/shot.png`
* **NOT verified:** any mouse/keyboard interaction, Windows build, offline
  build, release-mode performance.

### IMPORTANT: the offline build is currently broken on purpose-unknown terms

Sol's `.cargo/config.toml` sets `net.offline = true` and replaces crates-io
with `vendor/crates`. The new UI dependencies (eframe, egui, resvg, svg2pdf,
image, rfd, winit, glow, …) are **not vendored yet**, so with that file in
place every build fails ("location searched: directory source vendor/crates").
During development the file was moved away temporarily; it has been restored
unchanged in this commit. To build online until vendoring is done:

```sh
mv .cargo/config.toml /tmp/cargo-config.toml   # build/test …
mv /tmp/cargo-config.toml .cargo/config.toml   # ALWAYS restore before committing
```

This also means Sol's CI (`windows-offline.yml`, runs on pull_request) will
fail on this branch's PR until step 6.1 below is done.

## 6. Remaining work, in order, with acceptance criteria

### 6.1 Vendor dependencies and restore the fully offline build (highest priority)

1. With `.cargo/config.toml` moved away, run `cargo +1.92.0 vendor --versioned-dirs vendor/crates-new`
   (or vendor straight into `vendor/crates` if Sol's existing crates are a
   subset). Keep Sol's existing vendored crates byte-identical: compare
   `vendor/crates/*/.cargo-checksum.json` before/after.
2. Trim platforms: the target is `x86_64-pc-windows-gnu` (plus Linux for
   development). `cargo vendor` vendors everything for all targets (windows
   `-msvc` import libs in `windows_x86_64_msvc`, `windows_aarch64_*`,
   `windows_i686_*` are huge). Options: `cargo-vendor-filterer`
   (`--platform x86_64-pc-windows-gnu --platform x86_64-unknown-linux-gnu`),
   or keep the full set if repository size is acceptable. Record the
   resulting size in the PR. `windows_x86_64_gnu` must stay.
3. `Build.ps1` requires a LICENSE file in every `vendor/crates/*`. Check each
   new crate; for crates without a licence file in the package, add the
   licence text from the crate's declared SPDX licence (keep a note in
   `vendor/LICENSES-ADDED.md`). All new deps are MIT/Apache-2.0/Zlib/BSD/ISC
   /OFL/Unicode — verify with `cargo metadata` and reject anything copyleft.
4. Restore `.cargo/config.toml` (unchanged) and verify:
   `cargo +1.92.0 build --frozen --offline -p tm-app` and
   `cargo +1.92.0 test --frozen --offline --workspace`.
5. Cross-check the Windows target from Linux:
   `cargo +1.92.0 build --frozen --release --target x86_64-pc-windows-gnu -p tm-app`
   (mingw-w64 installed via apt). Fix any Windows-only compile errors (rfd
   code paths in `chrome.rs::file_action` are `#[cfg(windows)]` and have never
   been compiled).
6. Acceptance: offline build and tests pass with the restored config; the
   Windows release exe is produced; `git status` shows no stray changes.

### 6.2 Extend Sol's build minimally

* `Build.ps1`: also build/copy `topology-mapper-app.exe`, copy
  `assets/fonts/LICENSE-*.txt` and `assets/icons/mdi/LICENSE` into the
  distribution's licence folder. Do not restructure Sol's script; add steps.
* Consider raising the CI timeout in `.github/workflows/windows-offline.yml`
  (15 min) — egui + resvg in release add several minutes on a cold runner.
  Coordinate with Sol in the PR description rather than silently changing
  their workflow if possible; if you change it, call it out.
* `Launch.ps1` (Sol's) may need an option to start the GUI.

### 6.3 Fix the visual defects visible in the screenshot

Compare `docs/images/frontend-2026-12-11.png` with `docs/images/ui-mockup.png`.

1. **Toolbar icons render as empty boxes ("tofu")**: `⬚ ⛶ ⫷ ⫼ ⏛ ⇹ 〰 ✦ ⊟ ▣`
   are not in Inter/JetBrains Mono or egui's default emoji font. Replace the
   unicode labels in `chrome.rs::toolbar` (and `⊡` in the explorer, `⌄` on
   boundaries, `▸` in the view-tab "compare" link, `⊹ ⟲ ○` in the quick bar)
   with small painted vector icons (write an `icons::paint_tool_icon(painter,
   rect, kind)` helper using line primitives like `glyph.rs`), or with
   characters you have verified exist in the bundled fonts
   (`ctx.fonts(|f| f.has_glyph(...))`).
2. The canvas "FIXTURE DATA" badge overlaps the OOB/MGMT boundary title at
   the top-left; move it to the canvas bottom-left (above the status bar) or
   into the view-tab row.
3. Grid dots are slightly stronger than the mockup; check `Theme::dark().grid_minor`.
4. Mockup shows small hop numbers and an animated glow on the path; ours is
   static (intentionally: no continuous repaint on low-end laptops). Keep static.
5. Inspector should default to showing `dc1-wan-r1` in the demo like the
   mockup? No — only with `--select-demo`. Leave.
6. Light UI theme is not implemented (exports support light). Optional.

### 6.4 Exercise and fix every interaction (no tests exist yet)

Use egui's `egui_kittest`? It is not available for 0.35 without new deps —
prefer **unit tests on `App` commands** (construct `App` without a window is
hard because `App::new` needs `CreationContext`; refactor: split
`App::new` into `App::with_backend(backend: BackendHandle, ctx)` or make a
`#[cfg(test)] App::headless()` that uses `egui::Context::default()`), then
drive commands directly, and do manual checks under Xvfb with `xdotool`
(apt install) for drag/click flows. Checklist, each must work and be
undoable with Ctrl+Z:

* select, Shift-click toggle, marquee (Shift adds), Ctrl+A, Esc
* move nodes (snap 8, smart guides magenta, Alt disables snap), move a
  boundary carrying contents, resize boundary from 4 corners
* Link tool drag node→node; Alt+drag from a node; edge appears with
  Physical 10G default
* double-click node → inline rename (Enter/click-away commits, Esc cancels);
  edge label; boundary title; text box editing (Ctrl+Enter)
* double-click empty canvas → new device with current icon and rename box
* edge handles: drag "+" insert handle → manual waypoint; drag waypoint;
  double-click waypoint removes; orthogonal middle handle; Bézier controls
  (note: `cubic_ctrl` in canvas.rs contains a leftover unused computation —
  clean it up and verify the seeded control points match the drawn curve)
* copy/paste (Ctrl+C/V — egui-winit converts these to `Event::Copy/Paste`;
  paste only fires if the OS clipboard is non-empty, which is why copy also
  writes labels to the system clipboard; verify on Windows), duplicate
  (labels increment `leaf-01`→`leaf-02`, mgmt_ip increments)
* delete: model-bound nodes are removed from the view only, manual nodes
  from the document
* group (Ctrl+G), collapse (C) → tile with ×N and bundled edges (×k label),
  double-click tile expands, move a collapsed tile (writes `collapsed_pos`)
* lock (Ctrl+L) prevents moving; pin (P) excludes from auto-layout
* align/distribute; all 4 layouts on view and on selection, with animation
* views: add, rename (double-click tab), close, switch; per-view positions
* layers eye/lock (locked layer edges are not selectable), overlays, VRF chip
  filter, label mode
* query box live filtering; findings row click selects and frames objects
  and opens evidence; finding state changes update issue dots
* path trace form and quick-bar "Trace"; what-if from context menu and
  panel (dead links red dashed, isolated devices red outline)
* save → open roundtrip (`.tmap`), import a folder of configs (real engine:
  use Sol's test corpus under `tests/` or `validation/`), re-import keeps
  manual nodes and positions, import progress and Cancel
* export PNG/JPEG/SVG/PDF, dark/light, selection only, transparent; custom
  PNG/SVG icon import and use; OS font in a text box (font list loads in a
  background thread; using a family before `ctx.add_font` has applied panics
  in egui — the canvas only uses a family that `ctx.fonts(|f| f.families())`
  already reports; keep that invariant)
* command palette, help (F1), about

### 6.5 Performance on low-end hardware

* Build release and measure `frame_ms` (status bar) on the demo and on a
  synthetic 500-node / 1,500-edge document (write a generator in
  `tm-fixtures/examples/`). Targets: demo < 4 ms/frame on a dual-core laptop
  iGPU; idle CPU ≈ 0 (egui only repaints on input; `request_repaint` is called
  only during layout animation, backend jobs and auto-scroll — keep it so).
* `App::ensure_scene` rebuilds the scene whenever `rev` changes; during
  drags that is every frame. Fine up to ~1–2k edges; if slower, rebuild only
  edges touching moved nodes.
* The navigator and explorer iterate everything every frame; fine for small
  maps, cache if needed.
* Memory: check RSS of the release build on the demo (expect < 120 MB).

### 6.6 Integration handover for Sol (required deliverable, not started)

Write `docs/INTEGRATION.md`:

1. The contract: `tm_model` types (link to `net.rs`/`api.rs`), schema
   version policy (`SCHEMA_VERSION`, `NetworkModel::is_compatible`).
2. **Mapping table** from Sol's `Snapshot` to `NetworkModel` as implemented
   in `tm-engine-adapter/src/lib.rs::convert` (Physical → Physical link,
   RoutedAdjacency → L3 link with prefix label, L2AccessContinuity → L2,
   MplsCapableLink → "MPLS" label, OSPF/BGP/BgpPeerReference → sessions (+
   Unresolved for peer references), Tunnel/TunnelDestinationReference →
   tunnels, RouteTarget import/export → Vrf targets, PrefixMembership →
   subnets (+ implied segment node at ≥3 members), unresolved endpoints →
   Inferred devices, diagnostics → findings with `severity_of(code)`).
   List what is lossy (role guessed from hostname; no vendor/model/OS
   version from the engine yet; evidence pointers use `SourceRef.line`).
3. **Exactly how Sol plugs in** without touching the UI:
   * In-process: implement `tm_model::api::Backend` for a new type (or extend
     `EngineBackend`), set `capabilities` truthfully in `info()`, then change
     only `crates/tm-app/src/backend.rs::create_backends` to route a
     capability to it. The UI shows FIXTURE automatically based on
     `BackendInfo::is_fixture`.
   * Out-of-process: build an exe that calls `tm_model::wire::serve_stdio(backend)`,
     run the app with `--backend path\to.exe` or `TM_BACKEND`.
4. Capability matrix: real today = import (engine); fixture = analyze, path
   trace, what-if, diff, reachability (frontend graph BFS). For each, the
   request/response type and what the UI does with each field.
5. `contract/examples/*.json`: one request + response per method, generated
   by a test from real types (so they can't drift) — e.g. a test in
   `tm-model` or `tm-fixtures` that serialises fixture requests/results and
   compares with the files (`UPDATE_EXAMPLES=1` to rewrite). Include an NDJSON
   transcript example for the wire protocol, including a progress message and
   an error.
6. Coordinate with `docs/rust-integration.md` (Sol's note): reconcile names,
   and answer anything it asks of the frontend.

### 6.7 Docs and housekeeping

* `docs/adr/0001-ui-framework.md` (decision + alternatives, see §3).
* README: how to build/run the GUI (online dev vs offline `Build.ps1`),
  CLI flags, a **fixture vs real capability table**, licences of bundled
  assets, the draw.io → MDI deviation, and that `.tmap` is currently plain
  pretty JSON (the brief proposed a zip bundle; JSON was chosen for clean Git
  diffs — confirm or implement the bundle; custom icons are base64 inside).
* Brief features not yet built (decide, implement if cheap, otherwise list
  as follow-ups in the PR): autosave (mockup header says "autosaved"),
  drag-and-drop files onto the window to import (`ctx.input(|i| i.raw.dropped_files)`),
  "compare" snapshot picker, hop numbers on the trace path, explorer
  categories for every model object type.
* Fix the two warnings; run `cargo clippy` if available offline.
* Update the PR description: what is real vs fixture, screenshots, how to
  test, open questions for Sol.

## 7. Gotchas learned the hard way

* egui 0.35 API: panels are `egui::Panel::left/right/top/bottom(id).show(ui, …)`
  inside `eframe::App::ui(&mut self, ui, frame)`; `TextEdit::frame` takes a
  `Frame` (`egui::Frame::NONE`), not a bool; `ctx.global_style()` /
  `set_global_style`; `ui.close()` closes menus; `Modal`/`Window` take `ctx`.
  Look at `~/.cargo/registry/src/*/egui-0.35.0/src` (0.38 sources are also
  in the registry — don't read the wrong version).
* `NativeOptions` in 0.35 has no `vsync` field.
* The scene builder and the SVG exporter share code; when changing how
  something looks, change `export.rs::node_svg/to_svg` and `canvas.rs` together
  so exports stay consistent with the screen.
* Raw strings with `"#` inside must be `r##"…"##`.
* Fixture module imports: `Role::Unknown` and `Vendor::Unknown` clash under
  glob imports; see the constants at the top of `tm-fixtures/src/lib.rs`.
* Orthogonal routing uses `EdgeView.vertical_first`; fixture ortho edges set
  `Some(true)`.
* Linux GUI runs need `libxkbcommon-x11-0`; headless runs need Xvfb and
  `LIBGL_ALWAYS_SOFTWARE=1`.
* `target/` is ~4.5 GB in dev; it is git-ignored. Don't vendor or commit it.

## 8. Definition of done

1. Offline `--frozen` build + tests pass with Sol's `.cargo/config.toml`;
   Windows exe builds via `Build.ps1` path (and Sol's CI goes green on the PR).
2. Every item in §6.4 works and is undoable.
3. Screenshot matches the mockup closely (no tofu glyphs).
4. `docs/INTEGRATION.md`, `contract/examples/`, ADR and README updated.
5. Everything committed and pushed to `claude/project-thread-jf32xg`; the
   draft PR describes real vs fixture capabilities; nothing merged to main.
