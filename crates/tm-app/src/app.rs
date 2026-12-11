//! Application state, commands (all document mutations go through here so
//! they are undoable) and the top-level frame layout.

use crate::backend::{BackendHandle, Job, Reply, Served};
use crate::icons::IconCache;
use eframe::egui;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use tm_diagram::doc::*;
use tm_diagram::layout::{self, Algorithm, LNode, LayoutInput};
use tm_diagram::scene::{self, Scene, SceneInput};
use tm_diagram::style::Theme;
use tm_model::api::*;
use tm_model::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Pan,
    Device,
    Link,
    Text,
    Boundary,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub nodes: BTreeSet<String>,
    pub edges: BTreeSet<String>,
    pub texts: BTreeSet<String>,
    pub boundaries: BTreeSet<String>,
}
impl Selection {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty() && self.texts.is_empty() && self.boundaries.is_empty()
    }
    pub fn clear(&mut self) {
        *self = Selection::default();
    }
    pub fn count(&self) -> usize {
        self.nodes.len() + self.edges.len() + self.texts.len() + self.boundaries.len()
    }
}

/// Undo snapshot: everything except the (large, immutable-by-UI) model.
#[derive(Clone)]
pub struct Snap {
    nodes: Vec<NodeDef>,
    edges: Vec<EdgeDef>,
    views: Vec<View>,
    icons: Vec<CustomIcon>,
    active_view: usize,
    meta: DocMeta,
    findings_state: Vec<FindingState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Model,
    Library,
    Imports,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    Inspector,
    Style,
    Arrange,
    Notes,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Findings,
    Unresolved,
    AddressPlan,
    ImportLog,
    Diff,
    Console,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AnalysisTab {
    PathTrace,
    WhatIf,
    Reachability,
}

pub struct TraceForm {
    pub src: String,
    pub dst: String,
    pub proto: String,
    pub vrf: String,
}

pub struct Anim {
    pub from: HashMap<String, Pos>,
    pub to: HashMap<String, Pos>,
    pub start: f64,
    pub dur: f64,
}

#[derive(Clone)]
pub struct ClipData {
    pub nodes: Vec<(NodeDef, NodeView)>,
    pub edges: Vec<EdgeDef>,
    pub texts: Vec<TextBox>,
}

pub struct ExportDialog {
    pub format: tm_diagram::export::ExportFormat,
    pub scale: f32,
    pub light: bool,
    pub transparent: bool,
    pub selection_only: bool,
    pub grid: bool,
    pub include_trace: bool,
}

/// Simple in-app path prompt used where no native dialog is compiled in.
pub struct FilePrompt {
    pub title: String,
    pub path: String,
    pub action: FileAction,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileAction {
    Open,
    SaveAs,
    Import,
    Export,
    ImportIcon,
}

pub struct App {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub undo: Vec<Snap>,
    pub redo: Vec<Snap>,
    pub sel: Selection,
    pub tool: Tool,
    pub place_icon: IconRef,
    pub theme: Theme,
    pub issues: HashMap<String, Severity>,
    pub backend: BackendHandle,
    pub progress: Option<(f32, String)>,
    pub import_log: Vec<LogEntry>,
    pub import_served: Option<Served>,
    pub trace_form: TraceForm,
    pub trace: Option<(Served, BackendResult<PathTraceResult>)>,
    pub trace_edges: HashSet<String>,
    pub trace_nodes: Vec<String>,
    pub whatif: Option<(Served, BackendResult<WhatIfResult>)>,
    pub whatif_dead: HashSet<String>,
    pub diff: Option<(Served, BackendResult<SnapshotDiff>)>,
    pub console: Vec<String>,
    pub query: String,
    pub query_hits: Option<HashSet<String>>,
    pub left_tab: LeftTab,
    pub right_tab: RightTab,
    pub bottom_tab: BottomTab,
    pub analysis_tab: AnalysisTab,
    pub layout_alg: Algorithm,
    pub palette: Option<String>,
    pub export_dialog: Option<ExportDialog>,
    pub file_prompt: Option<FilePrompt>,
    pub editing_label: Option<(String, String)>,
    pub editing_text: Option<(String, String)>,
    pub renaming_view: Option<(usize, String)>,
    pub icons: IconCache,
    pub font_families: Option<Vec<String>>,
    pub font_rx: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    pub fonts_loaded: HashSet<String>,
    pub anim: Option<Anim>,
    pub clipboard: Option<ClipData>,
    pub canvas: crate::canvas::CanvasState,
    pub show_left: bool,
    pub show_right: bool,
    pub show_bottom: bool,
    pub screenshot: Option<(PathBuf, u32)>,
    pub scene: Scene,
    pub scene_rev: u64,
    pub rev: u64,
    pub vrf_dim: bool,
    pub show_help: bool,
    pub show_about: bool,
    pub frame_ms: f32,
    /// Evidence viewer target: (source id, first line, last line).
    pub evidence: Option<(String, u32, u32)>,
    /// Findings severity filter (error, warn, info).
    pub sev_filter: [bool; 3],
    pub explorer_filter: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: crate::Args) -> Self {
        crate::theme::install(&cc.egui_ctx);
        let backend = BackendHandle::start(crate::backend::create_backends(args.backend.clone()), cc.egui_ctx.clone());
        let mut app = Self {
            doc: Document::default(),
            path: None,
            dirty: false,
            undo: vec![],
            redo: vec![],
            sel: Selection::default(),
            tool: Tool::Select,
            place_icon: IconRef::Glyph(Role::Router),
            theme: Theme::dark(),
            issues: HashMap::new(),
            backend,
            progress: None,
            import_log: vec![],
            import_served: None,
            trace_form: TraceForm { src: "10.20.4.15".into(), dst: "10.40.12.7".into(), proto: "tcp/443".into(), vrf: "CORP".into() },
            trace: None,
            trace_edges: HashSet::new(),
            trace_nodes: vec![],
            whatif: None,
            whatif_dead: HashSet::new(),
            diff: None,
            console: vec![],
            query: String::new(),
            query_hits: None,
            left_tab: LeftTab::Model,
            right_tab: RightTab::Inspector,
            bottom_tab: BottomTab::Findings,
            analysis_tab: AnalysisTab::PathTrace,
            layout_alg: Algorithm::Hierarchical,
            palette: None,
            export_dialog: None,
            file_prompt: None,
            editing_label: None,
            editing_text: None,
            renaming_view: None,
            icons: IconCache::default(),
            font_families: None,
            font_rx: None,
            fonts_loaded: HashSet::new(),
            anim: None,
            clipboard: None,
            canvas: Default::default(),
            show_left: true,
            show_right: true,
            show_bottom: true,
            screenshot: args.screenshot.clone().map(|p| (PathBuf::from(p), 0)),
            scene: Scene::default(),
            scene_rev: u64::MAX,
            rev: 1,
            vrf_dim: false,
            show_help: false,
            show_about: false,
            frame_ms: 0.0,
            evidence: None,
            sev_filter: [true; 3],
            explorer_filter: String::new(),
        };
        for (cap, i) in app.backend.infos.clone() {
            app.log(format!("backend for {cap}: {} {}{}", i.name, i.version, if i.is_fixture { " (FIXTURE)" } else { "" }));
        }
        if let Some(p) = &args.open {
            app.open_path(PathBuf::from(p));
        } else if !args.empty {
            app.load_demo();
        }
        if args.select_demo {
            app.sel.nodes.insert("dc1-wan-r1".into());
        }
        app
    }

    pub fn log(&mut self, s: impl Into<String>) {
        let s = s.into();
        self.console.push(s);
        if self.console.len() > 500 {
            self.console.remove(0);
        }
    }

    pub fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
        self.dirty = true;
    }

    pub fn snap(&self) -> Snap {
        Snap {
            nodes: self.doc.nodes.clone(),
            edges: self.doc.edges.clone(),
            views: self.doc.views.clone(),
            icons: self.doc.icons.clone(),
            active_view: self.doc.active_view,
            meta: self.doc.meta.clone(),
            findings_state: self.doc.model.findings.iter().map(|f| f.state).collect(),
        }
    }
    fn restore(&mut self, s: Snap) {
        self.doc.nodes = s.nodes;
        self.doc.edges = s.edges;
        self.doc.views = s.views;
        self.doc.icons = s.icons;
        self.doc.active_view = s.active_view;
        self.doc.meta = s.meta;
        for (f, st) in self.doc.model.findings.iter_mut().zip(s.findings_state) {
            f.state = st;
        }
        self.sel.clear();
        self.recompute_issues();
        self.touch();
    }
    /// Call before any mutation.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.snap());
        if self.undo.len() > 80 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(self.snap());
            self.restore(s);
        }
    }
    pub fn do_redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(self.snap());
            self.restore(s);
        }
    }

    // ------------------------------------------------------------ documents

    pub fn set_doc(&mut self, doc: Document, path: Option<PathBuf>) {
        self.doc = doc;
        self.path = path;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        self.trace = None;
        self.trace_edges.clear();
        self.trace_nodes.clear();
        self.whatif = None;
        self.whatif_dead.clear();
        self.icons.clear();
        self.recompute_issues();
        self.canvas.fit_pending = self.doc.view().camera.zoom <= 0.0;
        self.touch();
        self.dirty = false;
    }

    pub fn load_demo(&mut self) {
        let doc = tm_fixtures::kestrel_document();
        self.set_doc(doc, None);
        self.log("Loaded FIXTURE demo project (Kestrel Logistics)");
        self.run_trace();
        self.backend.submit(Job::Diff(DiffRequest::default()));
    }

    pub fn new_doc(&mut self) {
        let mut d = Document::default();
        d.meta.title = "Untitled".into();
        d.views[0].name = "Diagram".into();
        d.views[0].camera = Camera { center: Pos::new(400.0, 300.0), zoom: 1.0 };
        self.set_doc(d, None);
    }

    pub fn open_path(&mut self, p: PathBuf) {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Document::from_json(&s)) {
            Ok(d) => {
                self.log(format!("Opened {}", p.display()));
                self.set_doc(d, Some(p));
            }
            Err(e) => self.log(format!("ERROR opening {}: {e}", p.display())),
        }
    }

    pub fn save_to(&mut self, p: PathBuf) {
        let mut p = p;
        if p.extension().is_none() {
            p.set_extension("tmap");
        }
        self.doc.meta.modified = now_label();
        match std::fs::write(&p, self.doc.to_json()) {
            Ok(()) => {
                self.log(format!("Saved {}", p.display()));
                self.path = Some(p);
                self.dirty = false;
            }
            Err(e) => self.log(format!("ERROR saving {}: {e}", p.display())),
        }
    }

    pub fn start_import(&mut self, paths: Vec<PathBuf>) {
        let mut files = vec![];
        for p in paths {
            collect_files(&p, &p, &mut files);
        }
        if files.is_empty() {
            self.log("Import: no files selected");
            return;
        }
        self.log(format!("Import: {} file(s)", files.len()));
        let req = ImportRequest {
            files,
            options: ImportOptions { network_name: self.doc.meta.title.clone(), snapshot_label: now_label(), ..Default::default() },
            previous: if self.doc.model.devices.is_empty() { None } else { Some(self.doc.model.clone()) },
        };
        self.progress = Some((0.0, "importing…".into()));
        self.backend.submit(Job::Import(req));
    }

    pub fn run_trace(&mut self) {
        let (proto, port) = match self.trace_form.proto.split_once('/') {
            Some((a, b)) => (a.to_string(), b.parse().ok()),
            None => (self.trace_form.proto.clone(), None),
        };
        let req = PathTraceRequest {
            src_ip: self.trace_form.src.trim().into(),
            dst_ip: self.trace_form.dst.trim().into(),
            protocol: proto,
            dst_port: port,
            vrf: Some(self.trace_form.vrf.clone()).filter(|s| !s.is_empty()),
            ingress_device: None,
        };
        self.backend.submit(Job::PathTrace(self.doc.model.clone(), req));
    }

    pub fn run_whatif(&mut self) {
        let fail_devices: Vec<String> = self.sel.nodes.iter().filter_map(|n| self.doc.node(n).and_then(|d| d.device.clone())).collect();
        let fail_links: Vec<String> = self
            .sel
            .edges
            .iter()
            .filter_map(|e| self.doc.edge(e).and_then(|d| match &d.model_ref {
                Some(ObjectRef::Link(l)) => Some(l.clone()),
                _ => None,
            }))
            .collect();
        if fail_devices.is_empty() && fail_links.is_empty() {
            self.log("What-if: select devices or links to fail first");
            return;
        }
        self.backend.submit(Job::WhatIf(self.doc.model.clone(), WhatIfRequest { fail_devices, fail_links }));
    }

    pub fn poll_backend(&mut self) {
        while let Ok(r) = self.backend.rx.try_recv() {
            match r {
                Reply::Progress(f, m) => self.progress = Some((f, m)),
                Reply::Import(s, res) => {
                    self.backend.busy = false;
                    self.progress = None;
                    match res {
                        Ok(r) => {
                            self.log(format!("Import finished by {}{}: {} devices, {} links, {} sessions", s.by, if s.fixture { " (FIXTURE)" } else { "" }, r.model.devices.len(), r.model.links.len(), r.model.sessions.len()));
                            self.import_log = r.log;
                            self.import_served = Some(s);
                            let prev = if self.doc.model.devices.is_empty() && self.doc.nodes.is_empty() { None } else { Some(self.doc.clone()) };
                            let had_physical = r.model.links.iter().any(|l| l.layer == Layer::Physical);
                            let mut doc = tm_diagram::build::from_model(r.model, prev.as_ref());
                            if !had_physical {
                                // config-only reconstruction has no physical links: show L3
                                for v in &mut doc.views {
                                    v.layers.insert(Layer::L3, LayerState { visible: true, locked: false });
                                    v.layers.insert(Layer::Igp, LayerState { visible: true, locked: false });
                                }
                            }
                            doc.views[doc.active_view].camera.zoom = 0.0;
                            let path = self.path.clone();
                            self.checkpoint();
                            let undo = std::mem::take(&mut self.undo);
                            self.set_doc(doc, path);
                            self.undo = undo;
                            self.dirty = true;
                            self.bottom_tab = BottomTab::ImportLog;
                        }
                        Err(e) => self.log(format!("Import FAILED ({}): {e}", s.by)),
                    }
                }
                Reply::Analyze(s, res) => {
                    self.backend.busy = false;
                    match res {
                        Ok(f) => {
                            self.log(format!("Analysis by {}: {} findings", s.by, f.len()));
                            self.doc.model.findings = f;
                            self.recompute_issues();
                            self.touch();
                        }
                        Err(e) => self.log(format!("Analyze: {e}")),
                    }
                }
                Reply::PathTrace(s, res) => {
                    self.backend.busy = false;
                    self.trace_edges.clear();
                    self.trace_nodes.clear();
                    if let Ok(r) = &res {
                        if let Some(p) = r.paths.first() {
                            for h in &p.hops {
                                self.trace_nodes.push(h.device.clone());
                                if let Some(l) = &h.egress_link {
                                    self.trace_edges.insert(l.clone());
                                }
                            }
                        }
                    }
                    if let Err(e) = &res {
                        self.log(format!("Path trace: {e}"));
                    }
                    self.trace = Some((s, res));
                    self.touch();
                    self.dirty = false;
                }
                Reply::WhatIf(s, res) => {
                    self.backend.busy = false;
                    self.whatif_dead.clear();
                    if let Ok(r) = &res {
                        self.whatif_dead.extend(r.dead_links.iter().cloned());
                        self.whatif_dead.extend(r.isolated_devices.iter().cloned());
                        self.log(format!("What-if: {}", r.summary));
                    }
                    self.whatif = Some((s, res));
                    self.analysis_tab = AnalysisTab::WhatIf;
                    self.touch();
                }
                Reply::Diff(s, res) => {
                    self.backend.busy = false;
                    self.diff = Some((s, res));
                }
            }
        }
    }

    pub fn recompute_issues(&mut self) {
        self.issues.clear();
        let node_of_device: HashMap<&str, &str> = self.doc.nodes.iter().filter_map(|n| n.device.as_deref().map(|d| (d, n.id.as_str()))).collect();
        for f in &self.doc.model.findings {
            if f.state == FindingState::Accepted || f.severity == Severity::Info {
                continue;
            }
            for o in &f.objects {
                if let ObjectRef::Device(d) = o {
                    if let Some(n) = node_of_device.get(d.as_str()) {
                        let e = self.issues.entry(n.to_string()).or_insert(f.severity);
                        *e = (*e).min(f.severity);
                    }
                }
            }
        }
    }

    pub fn ensure_scene(&mut self) {
        let key = self.rev ^ (self.anim.is_some() as u64) << 63;
        if self.scene_rev == key && self.anim.is_none() && self.canvas.drag_override.is_none() {
            return;
        }
        let over = self.anim_positions().or_else(|| self.canvas.drag_override.clone());
        let sc = scene::build_scene(&SceneInput { doc: &self.doc, view: self.doc.view(), theme: &self.theme, issues: &self.issues, pos_override: over.as_ref() });
        self.scene = sc;
        self.scene_rev = key;
    }

    fn anim_positions(&self) -> Option<HashMap<String, Pos>> {
        let a = self.anim.as_ref()?;
        let now = self.canvas.time;
        let t = (((now - a.start) / a.dur).clamp(0.0, 1.0)) as f32;
        let e = 1.0 - (1.0 - t).powi(3);
        Some(a.to.iter().map(|(k, to)| (k.clone(), a.from.get(k).copied().unwrap_or(*to).lerp(*to, e))).collect())
    }

    // ------------------------------------------------------------- commands

    pub fn delete_selection(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        self.checkpoint();
        for e in self.sel.edges.clone() {
            self.doc.remove_edge(&e);
        }
        for n in self.sel.nodes.clone() {
            if let Some(g) = n.strip_prefix("group:") {
                let v = self.doc.view_mut();
                v.groups.retain(|x| x.id != g);
                continue;
            }
            // nodes bound to the model are only removed from this view
            if self.doc.node(&n).map(|d| d.device.is_some()).unwrap_or(false) {
                self.doc.view_mut().nodes.remove(&n);
            } else {
                self.doc.remove_node(&n);
            }
        }
        let v = self.doc.view_mut();
        v.texts.retain(|t| !self.sel.texts.contains(&t.id));
        v.boundaries.retain(|b| !self.sel.boundaries.contains(&b.id));
        self.sel.clear();
        self.touch();
    }

    pub fn select_all(&mut self) {
        let v = self.doc.view();
        self.sel.nodes = self.scene.nodes.iter().map(|n| n.id.clone()).collect();
        self.sel.texts = v.texts.iter().map(|t| t.id.clone()).collect();
        self.sel.boundaries = v.boundaries.iter().map(|b| b.id.clone()).collect();
        self.sel.edges.clear();
    }

    pub fn copy(&mut self) {
        let v = self.doc.view();
        let nodes: Vec<(NodeDef, NodeView)> = self.sel.nodes.iter().filter_map(|id| Some((self.doc.node(id)?.clone(), v.nodes.get(id)?.clone()))).collect();
        let ids: HashSet<&str> = nodes.iter().map(|(n, _)| n.id.as_str()).collect();
        let edges = self.doc.edges.iter().filter(|e| ids.contains(e.a.as_str()) && ids.contains(e.b.as_str()) && e.model_ref.is_none()).cloned().collect();
        let texts = v.texts.iter().filter(|t| self.sel.texts.contains(&t.id)).cloned().collect();
        self.clipboard = Some(ClipData { nodes, edges, texts });
    }

    /// Paste (or duplicate) with hostname / IPv4 increment.
    pub fn paste(&mut self, offset: Pos) {
        let Some(c) = self.clipboard.clone() else { return };
        self.checkpoint();
        let mut map = HashMap::new();
        let mut new_sel = Selection::default();
        for (n, nv) in &c.nodes {
            let id = self.doc.gen_id("n");
            let mut nn = n.clone();
            nn.id = id.clone();
            nn.label = increment_label(&n.label, &self.doc);
            nn.device = None;
            nn.origin = Origin::Manual;
            if let Some(ip) = nn.props.get("mgmt_ip").cloned() {
                nn.props.insert("mgmt_ip".into(), increment_ip(&ip));
            }
            if nn.sublabel.is_none() {
                if let Some(d) = n.device.as_ref().and_then(|d| self.doc.model.device(d)) {
                    nn.props.insert("model".into(), d.model.clone());
                }
            }
            map.insert(n.id.clone(), id.clone());
            self.doc.nodes.push(nn);
            let mut v = nv.clone();
            v.pos = v.pos + offset;
            v.locked = false;
            self.doc.view_mut().nodes.insert(id.clone(), v);
            new_sel.nodes.insert(id);
        }
        for e in &c.edges {
            let id = self.doc.gen_id("e");
            let mut ne = e.clone();
            ne.id = id.clone();
            ne.a = map[&e.a].clone();
            ne.b = map[&e.b].clone();
            self.doc.edges.push(ne);
        }
        for t in &c.texts {
            let mut nt = t.clone();
            nt.id = self.doc.gen_id("t");
            nt.pos = nt.pos + offset;
            new_sel.texts.insert(nt.id.clone());
            self.doc.view_mut().texts.push(nt);
        }
        self.sel = new_sel;
        self.touch();
    }

    pub fn duplicate(&mut self) {
        self.copy();
        self.paste(Pos::new(24.0, 24.0));
    }

    pub fn add_node(&mut self, pos: Pos, icon: IconRef) -> String {
        self.checkpoint();
        let role = match &icon {
            IconRef::Glyph(r) => *r,
            IconRef::Library(n) => tm_diagram::library::role_for(n),
            IconRef::Custom(_) => Role::Unknown,
        };
        let id = self.doc.gen_id("n");
        let base = match role {
            Role::Router | Role::WanEdge | Role::InternetEdge => "rtr",
            Role::Firewall => "fw",
            Role::Spine => "spine",
            Role::Leaf => "leaf",
            Role::Core => "core",
            Role::Server => "srv",
            Role::Internet => "cloud",
            Role::WirelessController => "wlc",
            Role::AccessPoint => "ap",
            Role::LoadBalancer => "lb",
            _ => "sw",
        };
        let label = increment_label(&format!("{base}-00"), &self.doc);
        self.doc.nodes.push(NodeDef { id: id.clone(), label, role, icon, origin: Origin::Manual, ..Default::default() });
        let p = self.snap_pos(pos);
        self.doc.view_mut().nodes.insert(id.clone(), NodeView { pos: p, ..Default::default() });
        self.sel.clear();
        self.sel.nodes.insert(id.clone());
        self.touch();
        id
    }

    pub fn add_edge(&mut self, a: &str, b: &str) {
        if a == b {
            return;
        }
        self.checkpoint();
        let id = self.doc.gen_id("e");
        self.doc.edges.push(EdgeDef {
            id: id.clone(),
            a: a.into(),
            b: b.into(),
            kind: EdgeKind::Link,
            layer: Layer::Physical,
            speed_mbps: Some(10_000),
            origin: Origin::Manual,
            confidence: Confidence::Asserted,
            ..Default::default()
        });
        self.sel.clear();
        self.sel.edges.insert(id);
        self.touch();
    }

    pub fn add_text(&mut self, pos: Pos) {
        self.checkpoint();
        let id = self.doc.gen_id("t");
        let sp = self.snap_pos(pos);
        self.doc.view_mut().texts.push(TextBox { id: id.clone(), pos: sp, text: "Text".into(), ..Default::default() });
        self.sel.clear();
        self.sel.texts.insert(id.clone());
        self.editing_text = Some((id, "Text".into()));
        self.touch();
    }

    pub fn add_boundary(&mut self, r: Rect) {
        self.checkpoint();
        let id = self.doc.gen_id("b");
        let palette = [0x5d9cff, 0x4fbf7a, 0xc9b458, 0x7c8cff, 0xd98b3a, 0x6fc7b9];
        let c = palette[(self.doc.view().boundaries.len()) % palette.len()];
        self.doc.view_mut().boundaries.push(Boundary { id: id.clone(), title: "NEW BOUNDARY".into(), rect: r, color: Color::hex(c), ..Default::default() });
        self.sel.clear();
        self.sel.boundaries.insert(id);
        self.touch();
    }

    pub fn snap_pos(&self, p: Pos) -> Pos {
        let v = self.doc.view();
        if v.snap && v.grid > 0.0 {
            Pos::new((p.x / v.grid).round() * v.grid, (p.y / v.grid).round() * v.grid)
        } else {
            p
        }
    }

    pub fn group_selection(&mut self) {
        let members: Vec<String> = self.sel.nodes.iter().filter(|n| !n.starts_with("group:")).cloned().collect();
        if members.len() < 2 {
            return;
        }
        self.checkpoint();
        let id = self.doc.gen_id("g");
        let v = self.doc.view_mut();
        for g in &mut v.groups {
            g.members.retain(|m| !members.contains(m));
        }
        v.groups.retain(|g| !g.members.is_empty());
        v.groups.push(Group { id: id.clone(), name: format!("Group {}", v.groups.len() + 1), members, collapsed: false, collapsed_pos: None });
        self.log(format!("Grouped {} nodes (press C to collapse)", self.sel.nodes.len()));
        self.touch();
    }

    pub fn ungroup_selection(&mut self) {
        self.checkpoint();
        let sel = self.sel.nodes.clone();
        let v = self.doc.view_mut();
        v.groups.retain(|g| !sel.contains(&format!("group:{}", g.id)) && !g.members.iter().any(|m| sel.contains(m)));
        self.sel.clear();
        self.touch();
    }

    pub fn toggle_collapse(&mut self) {
        self.checkpoint();
        let sel = self.sel.nodes.clone();
        let mut new_sel = BTreeSet::new();
        let v = self.doc.view_mut();
        let mut changed = false;
        for g in &mut v.groups {
            let tile = format!("group:{}", g.id);
            if sel.contains(&tile) {
                g.collapsed = false;
                changed = true;
                new_sel.extend(g.members.iter().cloned());
            } else if g.members.iter().any(|m| sel.contains(m)) {
                g.collapsed = true;
                changed = true;
                new_sel.insert(tile);
            }
        }
        if changed {
            self.sel.nodes = new_sel;
            self.touch();
        } else {
            self.undo.pop();
            self.log("Collapse: select a group member or a collapsed group (create one with Ctrl+G)");
        }
    }

    pub fn set_lock(&mut self, lock: bool) {
        self.checkpoint();
        let sel = self.sel.clone();
        let v = self.doc.view_mut();
        for n in &sel.nodes {
            if let Some(nv) = v.nodes.get_mut(n) {
                nv.locked = lock;
            }
        }
        for t in &mut v.texts {
            if sel.texts.contains(&t.id) {
                t.locked = lock;
            }
        }
        for b in &mut v.boundaries {
            if sel.boundaries.contains(&b.id) {
                b.locked = lock;
            }
        }
        self.touch();
    }

    pub fn toggle_pin(&mut self) {
        self.checkpoint();
        let sel = self.sel.nodes.clone();
        let v = self.doc.view_mut();
        let any_unpinned = sel.iter().any(|n| v.nodes.get(n).map(|x| !x.pinned).unwrap_or(false));
        for n in &sel {
            if let Some(nv) = v.nodes.get_mut(n) {
                nv.pinned = any_unpinned;
            }
        }
        self.touch();
    }

    /// mode: 0 left, 1 h-centre, 2 right, 3 top, 4 v-middle, 5 bottom, 6 distribute h, 7 distribute v
    pub fn align(&mut self, mode: u8) {
        let ids: Vec<String> = self.sel.nodes.iter().filter(|n| self.doc.view().nodes.get(*n).map(|x| !x.locked).unwrap_or(false)).cloned().collect();
        if ids.len() < 2 {
            return;
        }
        self.checkpoint();
        let v = self.doc.view_mut();
        let ps: Vec<Pos> = ids.iter().map(|i| v.nodes[i].pos).collect();
        let (minx, maxx) = ps.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
        let (miny, maxy) = ps.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        let mut order: Vec<usize> = (0..ids.len()).collect();
        if mode == 6 {
            order.sort_by(|a, b| ps[*a].x.partial_cmp(&ps[*b].x).unwrap());
        }
        if mode == 7 {
            order.sort_by(|a, b| ps[*a].y.partial_cmp(&ps[*b].y).unwrap());
        }
        let n = ids.len() as f32 - 1.0;
        for (k, &i) in order.iter().enumerate() {
            let p = &mut v.nodes.get_mut(&ids[i]).unwrap().pos;
            match mode {
                0 => p.x = minx,
                1 => p.x = (minx + maxx) / 2.0,
                2 => p.x = maxx,
                3 => p.y = miny,
                4 => p.y = (miny + maxy) / 2.0,
                5 => p.y = maxy,
                6 => p.x = minx + (maxx - minx) * k as f32 / n,
                7 => p.y = miny + (maxy - miny) * k as f32 / n,
                _ => {}
            }
        }
        self.touch();
    }

    /// Runs a layout on the selection (or the whole view) with animation.
    pub fn apply_layout(&mut self, alg: Algorithm, selection_only: bool) {
        self.ensure_scene();
        let v = self.doc.view();
        let use_sel = selection_only && self.sel.nodes.len() >= 2;
        let ids: Vec<String> = self.scene.nodes.iter().filter(|n| n.group.is_none()).filter(|n| !use_sel || self.sel.nodes.contains(&n.id)).map(|n| n.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let idx: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
        let nodes: Vec<LNode> = ids
            .iter()
            .map(|id| {
                let nd = self.doc.node(id).unwrap();
                let nv = &v.nodes[id];
                let site = nd.device.as_ref().and_then(|d| self.doc.model.device(d)).and_then(|d| d.site.clone()).unwrap_or_default();
                LNode { id: id.clone(), pos: nv.pos, tier: nd.role.tier(), fixed: nv.pinned || nv.locked, key: format!("{site}/{}", nd.label) }
            })
            .collect();
        let edges: Vec<(usize, usize)> = self
            .doc
            .edges
            .iter()
            .filter(|e| v.layer(e.layer).visible)
            .filter_map(|e| Some((*idx.get(e.a.as_str())?, *idx.get(e.b.as_str())?)))
            .collect();
        let bb = nodes.iter().fold((f32::MAX, f32::MAX), |a, n| (a.0.min(n.pos.x), a.1.min(n.pos.y)));
        let root = self.sel.nodes.iter().next().and_then(|s| idx.get(s.as_str()).copied());
        let inp = LayoutInput { nodes, edges, origin: Pos::new(bb.0 - 40.0, bb.1 - 40.0), spacing: (110.0, 100.0), root };
        let res = layout::run(alg, &inp);
        let from: HashMap<String, Pos> = res.keys().map(|k| (k.clone(), v.nodes[k].pos)).collect();
        if res.is_empty() {
            self.log("Layout: nothing to move (all nodes pinned or locked)");
            return;
        }
        self.checkpoint();
        let vm = self.doc.view_mut();
        for (k, p) in &res {
            if let Some(n) = vm.nodes.get_mut(k) {
                n.pos = *p;
            }
        }
        if !use_sel {
            vm.layout_hint = alg.label().to_lowercase();
        }
        self.anim = Some(Anim { from, to: res, start: self.canvas.time, dur: 0.35 });
        self.log(format!("Layout: {}{}", alg.label(), if use_sel { " (selection)" } else { "" }));
        self.touch();
    }

    pub fn add_view(&mut self) {
        self.checkpoint();
        let n = self.doc.views.len() + 1;
        let id = self.doc.gen_id("v");
        let mut v = self.doc.view().clone();
        v.id = id;
        v.name = format!("View {n}");
        self.doc.views.push(v);
        self.doc.active_view = self.doc.views.len() - 1;
        self.sel.clear();
        self.touch();
    }

    pub fn close_view(&mut self, i: usize) {
        if self.doc.views.len() <= 1 {
            return;
        }
        self.checkpoint();
        self.doc.views.remove(i);
        if self.doc.active_view >= self.doc.views.len() {
            self.doc.active_view = self.doc.views.len() - 1;
        }
        self.sel.clear();
        self.touch();
    }

    pub fn set_active_view(&mut self, i: usize) {
        if i < self.doc.views.len() && i != self.doc.active_view {
            self.doc.active_view = i;
            self.sel.clear();
            self.touch();
        }
    }

    pub fn import_icon_file(&mut self, p: PathBuf) {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext != "png" && ext != "svg" {
            self.log("Icon import: only .png and .svg are supported");
            return;
        }
        match std::fs::read(&p) {
            Ok(bytes) => {
                self.checkpoint();
                let id = self.doc.gen_id("icon");
                let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("icon").to_string();
                self.doc.icons.push(CustomIcon { id: id.clone(), name, format: ext, data_b64: crate::icons::b64_encode(&bytes) });
                self.place_icon = IconRef::Custom(id);
                self.log(format!("Imported icon {}", p.display()));
                self.touch();
            }
            Err(e) => self.log(format!("Icon import failed: {e}")),
        }
    }

    pub fn apply_icon_to_selection(&mut self, icon: IconRef) {
        if self.sel.nodes.is_empty() {
            return;
        }
        self.checkpoint();
        for id in self.sel.nodes.clone() {
            if let Some(n) = self.doc.node_mut(&id) {
                n.icon = icon.clone();
            }
        }
        self.touch();
    }

    pub fn run_query(&mut self) {
        let q = self.query.trim().to_string();
        if q.is_empty() {
            self.query_hits = None;
            return;
        }
        let hits = crate::query::eval(&q, &self.doc, &self.issues);
        self.log(format!("Query '{q}': {} match(es)", hits.len()));
        self.query_hits = Some(hits);
    }

    pub fn export_now(&mut self, path: PathBuf) {
        let Some(d) = &self.export_dialog else { return };
        use tm_diagram::export::*;
        let opt = ExportOptions {
            theme: if d.light { tm_diagram::style::ThemeKind::Light } else { tm_diagram::style::ThemeKind::Dark },
            scale: d.scale,
            transparent: d.transparent && matches!(d.format, ExportFormat::Png | ExportFormat::Svg),
            selection: if d.selection_only && !self.sel.nodes.is_empty() { Some(self.sel.nodes.iter().cloned().collect()) } else { None },
            margin: 24.0,
            grid: d.grid,
            path_edges: if d.include_trace { self.doc.edges.iter().enumerate().filter(|(_, e)| self.edge_in_trace(e)).map(|(i, _)| i).collect() } else { HashSet::new() },
        };
        let fmt = d.format;
        let mut p = path;
        if p.extension().is_none() {
            p.set_extension(fmt.ext());
        }
        match export(&self.doc, self.doc.view(), &self.issues, fmt, &opt).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) {
            Ok(()) => self.log(format!("Exported {}", p.display())),
            Err(e) => self.log(format!("Export FAILED: {e}")),
        }
        self.export_dialog = None;
    }

    pub fn edge_in_trace(&self, e: &EdgeDef) -> bool {
        match &e.model_ref {
            Some(ObjectRef::Link(l)) => self.trace_edges.contains(l),
            _ => false,
        }
    }

    pub fn request_font(&mut self, ctx: &egui::Context, family: &str) {
        if self.fonts_loaded.contains(family) || family.is_empty() {
            return;
        }
        self.fonts_loaded.insert(family.to_string());
        if let Some(bytes) = tm_diagram::export::font_bytes(family) {
            ctx.add_font(egui::epaint::text::FontInsert {
                name: format!("os:{family}"),
                data: egui::FontData::from_owned(bytes),
                families: vec![egui::epaint::text::InsertFontFamily { family: egui::FontFamily::Name(family.into()), priority: egui::epaint::text::FontPriority::Highest }],
            });
            // fallbacks for missing glyphs
            ctx.add_font(egui::epaint::text::FontInsert {
                name: format!("fallback:{family}"),
                data: egui::FontData::from_static(tm_diagram::export::INTER_REGULAR),
                families: vec![egui::epaint::text::InsertFontFamily { family: egui::FontFamily::Name(family.into()), priority: egui::epaint::text::FontPriority::Lowest }],
            });
        } else {
            self.log(format!("Font '{family}' not found on this system; using Inter"));
        }
    }

    pub fn font_list(&mut self) -> Option<&Vec<String>> {
        if self.font_families.is_none() && self.font_rx.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(tm_diagram::export::system_font_families());
            });
            self.font_rx = Some(rx);
        }
        if let Some(rx) = &self.font_rx {
            if let Ok(v) = rx.try_recv() {
                self.font_families = Some(v);
                self.font_rx = None;
            }
        }
        self.font_families.as_ref()
    }

    pub fn focus_on(&mut self, ids: &[String]) {
        self.ensure_scene();
        let mut r: Option<Rect> = None;
        for id in ids {
            if let Some(&i) = self.scene.index.get(id) {
                let b = self.scene.nodes[i].bounds();
                r = Some(r.map_or(b, |x| x.union(&b)));
            }
        }
        if let Some(r) = r {
            self.canvas.focus_rect = Some(r.expand(60.0));
        }
    }

    /// A device was picked on the canvas or in a list: show its evidence.
    pub fn bottom_focus_device(&mut self, device: &str) {
        self.right_tab = RightTab::Inspector;
        if let Some(d) = self.doc.model.device(device) {
            if let Some(e) = d.evidence.first() {
                self.evidence = Some((e.source.clone(), e.line_start, e.line_end));
            } else if let Some(s) = d.sources.first() {
                self.evidence = Some((s.clone(), 1, 1));
            }
        }
    }

    /// Selects and frames the canvas nodes for model objects.
    pub fn select_objects(&mut self, objs: &[ObjectRef]) {
        let mut nodes = vec![];
        let mut edges = vec![];
        for o in objs {
            match o {
                ObjectRef::Device(d) | ObjectRef::Interface(InterfaceRef { device: d, .. }) => {
                    nodes.extend(self.doc.nodes.iter().filter(|n| n.device.as_deref() == Some(d.as_str())).map(|n| n.id.clone()));
                }
                ObjectRef::Link(l) | ObjectRef::Session(l) | ObjectRef::Tunnel(l) => {
                    for e in &self.doc.edges {
                        let hit = match (&e.model_ref, o) {
                            (Some(ObjectRef::Link(x)), ObjectRef::Link(_)) | (Some(ObjectRef::Session(x)), ObjectRef::Session(_)) | (Some(ObjectRef::Tunnel(x)), ObjectRef::Tunnel(_)) => x == l,
                            _ => false,
                        };
                        if hit {
                            edges.push(e.id.clone());
                            nodes.push(e.a.clone());
                            nodes.push(e.b.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        if nodes.is_empty() && edges.is_empty() {
            return;
        }
        self.sel.clear();
        if edges.is_empty() {
            self.sel.nodes.extend(nodes.iter().cloned());
        } else {
            self.sel.edges.extend(edges);
        }
        self.focus_on(&nodes);
    }

    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| format!("{}.tmap", if self.doc.meta.title.is_empty() { "untitled" } else { &self.doc.meta.title }));
        name
    }
}

pub fn now_label() -> String {
    // civil time from UNIX seconds (UTC), no external crates
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m) = (rem / 3600, (rem % 3600) / 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02} UTC")
}

fn collect_files(root: &std::path::Path, p: &std::path::Path, out: &mut Vec<ImportFile>) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            for e in entries {
                if e.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with('.')).unwrap_or(false) {
                    continue;
                }
                collect_files(root, &e, out);
            }
        }
    } else if p.is_file() {
        let rel = if root.is_dir() { p.strip_prefix(root).unwrap_or(p) } else { std::path::Path::new(p.file_name().unwrap_or_default()) };
        out.push(ImportFile { path: p.to_string_lossy().into(), relative_path: rel.to_string_lossy().replace('\\', "/"), os_override: None });
    }
}

/// "leaf-01" → next free "leaf-02".
pub fn increment_label(label: &str, doc: &Document) -> String {
    let digits = label.chars().rev().take_while(|c| c.is_ascii_digit()).count();
    let (stem, num) = label.split_at(label.len() - digits);
    let width = num.len().max(2);
    let mut n: u64 = num.parse().unwrap_or(0);
    loop {
        n += 1;
        let cand = format!("{stem}{n:0width$}");
        if !doc.nodes.iter().any(|x| x.label == cand) {
            return cand;
        }
    }
}

pub fn increment_ip(ip: &str) -> String {
    let (addr, suffix) = match ip.split_once('/') {
        Some((a, s)) => (a, format!("/{s}")),
        None => (ip, String::new()),
    };
    match addr.parse::<std::net::Ipv4Addr>() {
        Ok(a) => format!("{}{suffix}", std::net::Ipv4Addr::from(u32::from(a).wrapping_add(1))),
        Err(_) => ip.to_string(),
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t0 = std::time::Instant::now();
        let ctx = ui.ctx().clone();
        self.canvas.time = ctx.input(|i| i.time);
        self.poll_backend();
        if let Some(a) = &self.anim {
            if self.canvas.time - a.start > a.dur {
                self.anim = None;
                self.touch();
            } else {
                ctx.request_repaint();
            }
        }
        crate::shortcuts::handle(self, &ctx);
        crate::chrome::menu_bar(self, ui);
        crate::chrome::toolbar(self, ui);
        crate::chrome::status_bar(self, ui);
        if self.show_left {
            egui::Panel::left("left").resizable(true).default_size(250.0).size_range(200.0..=420.0).frame(egui::Frame::new().fill(crate::theme::BG1)).show(ui, |ui| crate::panels::left(self, ui));
        }
        if self.show_right {
            egui::Panel::right("right").resizable(true).default_size(404.0).size_range(300.0..=620.0).frame(egui::Frame::new().fill(crate::theme::BG1)).show(ui, |ui| crate::panels::right(self, ui));
        }
        if self.show_bottom {
            egui::Panel::bottom("bottom").resizable(true).default_size(214.0).size_range(120.0..=480.0).frame(egui::Frame::new().fill(crate::theme::BG1)).show(ui, |ui| crate::panels::bottom(self, ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(crate::theme::BG0)).show(ui, |ui| {
            crate::chrome::view_tabs(self, ui);
            crate::canvas::ui(self, ui);
        });
        crate::chrome::dialogs(self, &ctx);
        // headless screenshot support (used for docs and visual tests)
        if let Some((path, frames)) = self.screenshot.clone() {
            if frames == 6 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            self.screenshot = Some((path.clone(), frames + 1));
            let shot = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
            if let Some(img) = shot {
                let [w, h] = img.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for p in &img.pixels {
                    rgba.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                }
                let _ = image::save_buffer(&path, &rgba, w as u32, h as u32, image::ExtendedColorType::Rgba8);
                eprintln!("screenshot written to {}", path.display());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint();
            }
        }
        self.frame_ms = self.frame_ms * 0.9 + t0.elapsed().as_secs_f32() * 1000.0 * 0.1;
    }
}
