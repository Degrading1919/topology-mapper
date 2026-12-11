//! The diagram document (`.tmap` file).
//!
//! A [`Document`] owns one [`NetworkModel`] (what the backend reconstructed,
//! possibly empty for hand-drawn diagrams) plus the diagram entities and any
//! number of [`View`]s. Positions, routing, boundaries, text boxes, groups and
//! layer visibility live **per view**, so the same device can sit in a
//! different place in the physical view and in the BGP view.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tm_model::{Confidence, Layer, NetworkModel, ObjectRef, Origin, Role};

pub const FORMAT: &str = "topology-mapper/1";

pub type NodeId = String;
pub type EdgeId = String;
pub type ViewId = String;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}
impl Pos {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn dist(self, o: Pos) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
    pub fn lerp(self, o: Pos, t: f32) -> Pos {
        Pos::new(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
}
impl std::ops::Add for Pos {
    type Output = Pos;
    fn add(self, o: Pos) -> Pos {
        Pos::new(self.x + o.x, self.y + o.y)
    }
}
impl std::ops::Sub for Pos {
    type Output = Pos;
    fn sub(self, o: Pos) -> Pos {
        Pos::new(self.x - o.x, self.y - o.y)
    }
}
impl std::ops::Mul<f32> for Pos {
    type Output = Pos;
    fn mul(self, s: f32) -> Pos {
        Pos::new(self.x * s, self.y * s)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn from_points(a: Pos, b: Pos) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }
    pub fn contains(&self, p: Pos) -> bool {
        p.x >= self.x && p.x <= self.x + self.w && p.y >= self.y && p.y <= self.y + self.h
    }
    pub fn max(&self) -> Pos {
        Pos::new(self.x + self.w, self.y + self.h)
    }
    pub fn center(&self) -> Pos {
        Pos::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = (self.x + self.w).max(o.x + o.w);
        let y1 = (self.y + self.h).max(o.y + o.h);
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
    pub fn expand(&self, m: f32) -> Rect {
        Rect::new(self.x - m, self.y - m, self.w + 2.0 * m, self.h + 2.0 * m)
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x <= o.x + o.w && o.x <= self.x + self.w && self.y <= o.y + o.h && o.y <= self.y + self.h
    }
}

/// RGBA colour serialised as `"#rrggbbaa"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color(pub [u8; 4]);
impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }
    pub const fn hex(v: u32) -> Self {
        Self([(v >> 16) as u8, (v >> 8) as u8, v as u8, 255])
    }
    pub fn with_alpha(self, a: u8) -> Self {
        Self([self.0[0], self.0[1], self.0[2], a])
    }
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2])
    }
    pub fn alpha_f(self) -> f32 {
        self.0[3] as f32 / 255.0
    }
}
impl Serialize for Color {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("#{:02x}{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2], self.0[3]))
    }
}
impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        let s = s.trim_start_matches('#');
        let p = |i: usize| u8::from_str_radix(s.get(i..i + 2).unwrap_or("ff"), 16).map_err(serde::de::Error::custom);
        if s.len() != 6 && s.len() != 8 {
            return Err(serde::de::Error::custom("colour must be #rrggbb or #rrggbbaa"));
        }
        Ok(Color([p(0)?, p(2)?, p(4)?, if s.len() == 8 { p(6)? } else { 255 }]))
    }
}

// -------------------------------------------------------------- document

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Document {
    pub format: String,
    pub meta: DocMeta,
    /// Reconstructed network facts (from the backend). Empty for manual docs.
    pub model: NetworkModel,
    pub nodes: Vec<NodeDef>,
    pub edges: Vec<EdgeDef>,
    pub views: Vec<View>,
    /// Custom icons imported by the user (PNG/SVG bytes, base64 in JSON).
    pub icons: Vec<CustomIcon>,
    pub active_view: usize,
    /// Monotonic counter for generated ids.
    pub next_id: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            meta: DocMeta::default(),
            model: NetworkModel { schema_version: tm_model::SCHEMA_VERSION.into(), ..Default::default() },
            nodes: vec![],
            edges: vec![],
            views: vec![View::new("v1", "Untitled view")],
            icons: vec![],
            active_view: 0,
            next_id: 1,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DocMeta {
    pub title: String,
    pub notes: String,
    pub created: String,
    pub modified: String,
}

/// Which icon a node uses.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum IconRef {
    /// Built-in role glyph (dense style).
    Glyph(Role),
    /// Built-in "detailed" library icon by name.
    Library(String),
    /// User-imported icon by [`CustomIcon::id`].
    Custom(String),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NodeDef {
    pub id: NodeId,
    pub label: String,
    /// Second label line; `None` = derived from model / label template.
    pub sublabel: Option<String>,
    pub role: Role,
    /// Two-letter OS badge, e.g. "JN", "XE"; empty = none.
    pub badge: String,
    pub icon: IconRef,
    /// Bound device in [`Document::model`], if any.
    pub device: Option<String>,
    pub origin: Origin,
    /// When collapsed into a stack this shows a count badge (e.g. ×38).
    pub count: Option<u32>,
    /// Manual properties (used when not bound to a device, or as overrides).
    pub props: BTreeMap<String, String>,
    pub notes: String,
}

impl Default for NodeDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            sublabel: None,
            role: Role::Router,
            badge: String::new(),
            icon: IconRef::Glyph(Role::Router),
            device: None,
            origin: Origin::Manual,
            count: None,
            props: BTreeMap::new(),
            notes: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    /// A cable / L1-L3 adjacency.
    #[default]
    Link,
    /// HA / heartbeat link.
    Ha,
    /// Routing session (BGP/OSPF) — drawn as overlay.
    Session,
    /// Tunnel (IPsec/GRE/VXLAN) — drawn as overlay.
    Tunnel,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EdgeDef {
    pub id: EdgeId,
    pub a: NodeId,
    pub b: NodeId,
    pub a_port: String,
    pub b_port: String,
    pub kind: EdgeKind,
    pub layer: Layer,
    pub speed_mbps: Option<u64>,
    /// Number of member links for LAG rendering (0/1 = single).
    pub members: u32,
    /// Middle label ("2×100G", "eBGP", "×74").
    pub label: String,
    pub origin: Origin,
    pub confidence: Confidence,
    /// Bound model object (link, session, tunnel).
    pub model_ref: Option<ObjectRef>,
    /// Visual emphasis for a warning on the link.
    pub warn: bool,
    /// Stroke width override for bundles.
    pub width: Option<f32>,
    pub notes: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CustomIcon {
    pub id: String,
    pub name: String,
    /// "png" or "svg".
    pub format: String,
    /// Base64 of the original file.
    pub data_b64: String,
}

// ------------------------------------------------------------------- view

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Routing {
    #[default]
    Straight,
    Curve,
    Orthogonal,
    Manual,
}
impl Routing {
    pub const ALL: [Routing; 4] = [Routing::Straight, Routing::Curve, Routing::Orthogonal, Routing::Manual];
    pub fn label(self) -> &'static str {
        match self {
            Routing::Straight => "Straight",
            Routing::Curve => "Bézier",
            Routing::Orthogonal => "Orthogonal",
            Routing::Manual => "Manual",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum LabelMode {
    HostOnly,
    #[default]
    HostAndMgmt,
    HostAndModel,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LayerState {
    pub visible: bool,
    pub locked: bool,
}
impl Default for LayerState {
    fn default() -> Self {
        Self { visible: true, locked: false }
    }
}

/// Pseudo-layers that are not network layers but can be toggled.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Overlay {
    Inferred,
    PathTrace,
    Annotations,
    PortLabels,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NodeView {
    pub pos: Pos,
    pub locked: bool,
    /// Excluded from automatic layout.
    pub pinned: bool,
}
impl Default for NodeView {
    fn default() -> Self {
        Self { pos: Pos::default(), locked: false, pinned: false }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EdgeView {
    /// Per-edge override of the view's routing default.
    pub routing: Option<Routing>,
    /// Waypoints for manual routing (or curve control points when Curve).
    /// For Orthogonal: `waypoints[0]` anchors the middle segment.
    pub waypoints: Vec<Pos>,
    /// Orthogonal only: `Some(true)` = vertical-horizontal-vertical,
    /// `Some(false)` = horizontal-vertical-horizontal, `None` = by dominant axis.
    pub vertical_first: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Boundary {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub rect: Rect,
    pub color: Color,
    pub dashed: bool,
    pub locked: bool,
    /// Visually smaller header (nested boundary).
    pub nested: bool,
}
impl Default for Boundary {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: "BOUNDARY".into(),
            subtitle: String::new(),
            rect: Rect::new(0.0, 0.0, 200.0, 140.0),
            color: Color::hex(0x5d9cff),
            dashed: false,
            locked: false,
            nested: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    #[default]
    Plain,
    /// Sticky note: tinted background with accent bar.
    Sticky,
    /// Bordered callout box.
    Box,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TextBox {
    pub id: String,
    pub pos: Pos,
    /// Wrap width; 0 = no wrap.
    pub width: f32,
    pub text: String,
    /// OS font family name; `None` = UI default (Inter).
    pub font_family: Option<String>,
    pub font_size: f32,
    pub color: Color,
    pub style: TextStyle,
    pub locked: bool,
}
impl Default for TextBox {
    fn default() -> Self {
        Self {
            id: String::new(),
            pos: Pos::default(),
            width: 240.0,
            text: "Text".into(),
            font_family: None,
            font_size: 11.0,
            color: Color::hex(0xd8dee8),
            style: TextStyle::Plain,
            locked: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<NodeId>,
    pub collapsed: bool,
    /// Position of the collapsed tile (defaults to members' centroid).
    pub collapsed_pos: Option<Pos>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct View {
    pub id: ViewId,
    pub name: String,
    pub nodes: BTreeMap<NodeId, NodeView>,
    pub edges: BTreeMap<EdgeId, EdgeView>,
    pub boundaries: Vec<Boundary>,
    pub texts: Vec<TextBox>,
    pub groups: Vec<Group>,
    pub layers: BTreeMap<Layer, LayerState>,
    pub overlays: BTreeMap<Overlay, bool>,
    /// Default routing for link layers (physical, LAG, L2, L3, mgmt).
    pub link_routing: Routing,
    /// Default routing for overlay layers (BGP, IGP, tunnels).
    pub overlay_routing: Routing,
    pub label_mode: LabelMode,
    /// VRFs to show in L3 context; empty = all.
    pub vrf_filter: Vec<String>,
    /// Last camera, restored on open.
    pub camera: Camera,
    /// Name of the layout last applied (shown in saved views list).
    pub layout_hint: String,
    pub grid: f32,
    pub snap: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Camera {
    /// World point at the canvas centre.
    pub center: Pos,
    pub zoom: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self { center: Pos::new(400.0, 300.0), zoom: 1.0 }
    }
}

impl View {
    pub fn new(id: &str, name: &str) -> Self {
        let mut layers = BTreeMap::new();
        for l in Layer::ALL {
            layers.insert(l, LayerState::default());
        }
        let mut overlays = BTreeMap::new();
        for o in [Overlay::Inferred, Overlay::PathTrace, Overlay::Annotations, Overlay::PortLabels] {
            overlays.insert(o, true);
        }
        Self {
            id: id.into(),
            name: name.into(),
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
            boundaries: vec![],
            texts: vec![],
            groups: vec![],
            layers,
            overlays,
            link_routing: Routing::Straight,
            overlay_routing: Routing::Curve,
            label_mode: LabelMode::HostAndMgmt,
            vrf_filter: vec![],
            camera: Camera::default(),
            layout_hint: String::new(),
            grid: 8.0,
            snap: true,
        }
    }
}

impl Default for View {
    fn default() -> Self {
        View::new("v", "View")
    }
}

impl View {
    pub fn layer(&self, l: Layer) -> LayerState {
        self.layers.get(&l).copied().unwrap_or_default()
    }
    pub fn overlay(&self, o: Overlay) -> bool {
        self.overlays.get(&o).copied().unwrap_or(true)
    }
    /// Group that currently hides `node` (collapsed), if any.
    pub fn collapsed_group_of(&self, node: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.collapsed && g.members.iter().any(|m| m == node))
    }
    pub fn group_anchor(&self, g: &Group) -> Pos {
        if let Some(p) = g.collapsed_pos {
            return p;
        }
        let pts: Vec<Pos> = g.members.iter().filter_map(|m| self.nodes.get(m)).map(|n| n.pos).collect();
        if pts.is_empty() {
            return Pos::default();
        }
        let s = pts.iter().fold(Pos::default(), |a, b| a + *b);
        s * (1.0 / pts.len() as f32)
    }
}

impl Document {
    pub fn view(&self) -> &View {
        &self.views[self.active_view.min(self.views.len() - 1)]
    }
    pub fn view_mut(&mut self) -> &mut View {
        let i = self.active_view.min(self.views.len() - 1);
        &mut self.views[i]
    }
    pub fn node(&self, id: &str) -> Option<&NodeDef> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: &str) -> Option<&mut NodeDef> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn edge(&self, id: &str) -> Option<&EdgeDef> {
        self.edges.iter().find(|n| n.id == id)
    }
    pub fn edge_mut(&mut self, id: &str) -> Option<&mut EdgeDef> {
        self.edges.iter_mut().find(|n| n.id == id)
    }
    pub fn gen_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id += 1;
        id
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("document serialises")
    }
    pub fn from_json(s: &str) -> Result<Self, String> {
        let d: Document = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if !d.format.starts_with("topology-mapper/") {
            return Err(format!("not a Topology Mapper project (format '{}')", d.format));
        }
        if d.views.is_empty() {
            return Err("project has no views".into());
        }
        Ok(d)
    }

    /// Removes a node and every edge touching it, from all views.
    pub fn remove_node(&mut self, id: &str) {
        self.nodes.retain(|n| n.id != id);
        let dead: Vec<String> = self.edges.iter().filter(|e| e.a == id || e.b == id).map(|e| e.id.clone()).collect();
        self.edges.retain(|e| e.a != id && e.b != id);
        for v in &mut self.views {
            v.nodes.remove(id);
            for e in &dead {
                v.edges.remove(e);
            }
            for g in &mut v.groups {
                g.members.retain(|m| m != id);
            }
            v.groups.retain(|g| !g.members.is_empty());
        }
    }
    pub fn remove_edge(&mut self, id: &str) {
        self.edges.retain(|e| e.id != id);
        for v in &mut self.views {
            v.edges.remove(id);
        }
    }

    /// Effective sub-label for a node in a view.
    pub fn sublabel(&self, n: &NodeDef, mode: LabelMode) -> String {
        if let Some(s) = &n.sublabel {
            return s.clone();
        }
        let dev = n.device.as_ref().and_then(|d| self.model.device(d));
        let model = dev.map(|d| d.model.clone()).filter(|s| !s.is_empty()).or_else(|| n.props.get("model").cloned());
        let mgmt = dev
            .and_then(|d| d.loopbacks.first().cloned().or(d.mgmt_ip.clone()))
            .or_else(|| n.props.get("mgmt_ip").cloned())
            .map(|s| s.split('/').next().unwrap_or("").to_string());
        match mode {
            LabelMode::HostOnly => String::new(),
            LabelMode::HostAndModel => model.unwrap_or_default(),
            LabelMode::HostAndMgmt => match (model, mgmt) {
                (Some(m), Some(ip)) => format!("{m} · {ip}"),
                (Some(m), None) => m,
                (None, Some(ip)) => ip,
                _ => String::new(),
            },
        }
    }
}
