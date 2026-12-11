//! Resolves a [`View`] into drawable geometry: which nodes are visible (after
//! collapsing groups and filtering layers), and the routed path of every
//! visible edge. The interactive canvas and all exporters draw from the same
//! [`Scene`], which is what keeps them pixel-consistent.

use crate::doc::*;
use crate::style::*;
use std::collections::HashMap;
use tm_model::{Origin, Role, Severity};

#[derive(Clone, Debug)]
pub struct SceneNode {
    /// Node id, or `group:<group id>` for a collapsed group tile.
    pub id: String,
    pub pos: Pos,
    pub label: String,
    pub sublabel: String,
    pub role: Role,
    pub badge: String,
    pub icon: IconRef,
    pub origin: Origin,
    pub count: Option<u32>,
    pub locked: bool,
    pub pinned: bool,
    pub issue: Option<Severity>,
    /// Index into `view.groups` when this is a collapsed group tile.
    pub group: Option<usize>,
}

impl SceneNode {
    pub fn is_cloud(&self) -> bool {
        self.role == Role::Internet
    }
    /// Approximate world-space bounds including labels (for hit-testing & fit).
    pub fn bounds(&self) -> Rect {
        if self.is_cloud() {
            let s = cloud_size(self);
            return Rect::new(self.pos.x - s / 2.0, self.pos.y - s / 2.0, s, s * 0.75);
        }
        let half = NODE_SIZE / 2.0;
        let lw = (self.label.chars().count().max(self.sublabel.chars().count()) as f32 * 5.6).max(NODE_SIZE);
        Rect::new(self.pos.x - lw / 2.0, self.pos.y - half - 6.0, lw, NODE_SIZE + 6.0 + 30.0)
    }
    pub fn tile_rect(&self) -> Rect {
        if self.is_cloud() {
            let s = cloud_size(self);
            return Rect::new(self.pos.x - s * 0.42, self.pos.y - s * 0.28, s * 0.84, s * 0.5);
        }
        let h = NODE_SIZE / 2.0;
        Rect::new(self.pos.x - h, self.pos.y - h, NODE_SIZE, NODE_SIZE)
    }
}

pub fn cloud_size(n: &SceneNode) -> f32 {
    if n.origin == Origin::Inferred {
        110.0
    } else {
        84.0
    }
}

#[derive(Clone, Debug)]
pub enum Geom {
    Poly(Vec<Pos>),
    Cubic([Pos; 4]),
}

impl Geom {
    pub fn flatten(&self) -> Vec<Pos> {
        match self {
            Geom::Poly(p) => p.clone(),
            Geom::Cubic([p0, p1, p2, p3]) => (0..=32)
                .map(|i| {
                    let t = i as f32 / 32.0;
                    let u = 1.0 - t;
                    *p0 * (u * u * u) + *p1 * (3.0 * u * u * t) + *p2 * (3.0 * u * t * t) + *p3 * (t * t * t)
                })
                .collect(),
        }
    }
}

/// Polyline helpers.
pub fn poly_len(p: &[Pos]) -> f32 {
    p.windows(2).map(|w| w[0].dist(w[1])).sum()
}
pub fn point_at(p: &[Pos], d: f32) -> Pos {
    let mut acc = 0.0;
    for w in p.windows(2) {
        let l = w[0].dist(w[1]);
        if acc + l >= d && l > 0.0 {
            return w[0].lerp(w[1], (d - acc) / l);
        }
        acc += l;
    }
    *p.last().unwrap_or(&Pos::default())
}
pub fn dist_to_poly(p: &[Pos], q: Pos) -> f32 {
    let mut best = f32::MAX;
    for w in p.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = b - a;
        let l2 = ab.x * ab.x + ab.y * ab.y;
        let t = if l2 > 0.0 { (((q - a).x * ab.x + (q - a).y * ab.y) / l2).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min((a + ab * t).dist(q));
    }
    best
}

#[derive(Clone, Debug)]
pub struct SceneEdge {
    /// Index into `doc.edges`.
    pub edge: usize,
    pub a: usize,
    pub b: usize,
    pub geom: Geom,
    pub flat: Vec<Pos>,
    pub style: EdgeStyle,
    pub routing: Routing,
    /// Number of model edges merged into this one (collapsed groups).
    pub bundled: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub nodes: Vec<SceneNode>,
    pub edges: Vec<SceneEdge>,
    pub index: HashMap<String, usize>,
}

impl Scene {
    pub fn bounds(&self, view: &View) -> Option<Rect> {
        let mut r: Option<Rect> = None;
        for n in &self.nodes {
            let b = n.bounds();
            r = Some(r.map_or(b, |x| x.union(&b)));
        }
        for b in &view.boundaries {
            r = Some(r.map_or(b.rect, |x| x.union(&b.rect)));
        }
        if view.overlay(Overlay::Annotations) {
            for t in &view.texts {
                let tb = text_rect(t);
                r = Some(r.map_or(tb, |x| x.union(&tb)));
            }
        }
        r
    }
}

/// Approximate text box bounds (exact in the canvas after layout).
pub fn text_rect(t: &TextBox) -> Rect {
    let lines = t.text.lines().count().max(1) as f32;
    let longest = t.text.lines().map(|l| l.chars().count()).max().unwrap_or(4) as f32;
    let w = if t.width > 0.0 { t.width } else { longest * t.font_size * 0.56 + 16.0 };
    let pad = if t.style == TextStyle::Plain { 0.0 } else { 12.0 };
    Rect::new(t.pos.x, t.pos.y, w, lines * t.font_size * 1.45 + pad * 1.4)
}

pub struct SceneInput<'a> {
    pub doc: &'a Document,
    pub view: &'a View,
    pub theme: &'a Theme,
    /// Highest finding severity per node id (derived from model findings).
    pub issues: &'a HashMap<String, Severity>,
    /// Override positions (used while dragging / animating).
    pub pos_override: Option<&'a HashMap<String, Pos>>,
}

pub fn build_scene(inp: &SceneInput) -> Scene {
    let SceneInput { doc, view, theme, issues, pos_override } = *inp;
    let show_inferred = view.overlay(Overlay::Inferred);
    let mut sc = Scene::default();
    // collapsed groups first
    let mut hidden_by: HashMap<&str, usize> = HashMap::new();
    for (gi, g) in view.groups.iter().enumerate() {
        if !g.collapsed {
            continue;
        }
        for m in &g.members {
            hidden_by.insert(m.as_str(), gi);
        }
        let id = format!("group:{}", g.id);
        let pos = pos_override.and_then(|o| o.get(&id)).copied().unwrap_or_else(|| view.group_anchor(g));
        let worst = g.members.iter().filter_map(|m| issues.get(m)).min().copied();
        sc.index.insert(id.clone(), sc.nodes.len());
        sc.nodes.push(SceneNode {
            id,
            pos,
            label: g.name.clone(),
            sublabel: "collapsed group".into(),
            role: Role::Group,
            badge: String::new(),
            icon: IconRef::Glyph(Role::Group),
            origin: Origin::Parsed,
            count: Some(g.members.len() as u32),
            locked: false,
            pinned: false,
            issue: worst,
            group: Some(gi),
        });
    }
    for n in &doc.nodes {
        let Some(nv) = view.nodes.get(&n.id) else { continue };
        if hidden_by.contains_key(n.id.as_str()) {
            continue;
        }
        if !show_inferred && n.origin == Origin::Inferred {
            continue;
        }
        let pos = pos_override.and_then(|o| o.get(&n.id)).copied().unwrap_or(nv.pos);
        sc.index.insert(n.id.clone(), sc.nodes.len());
        sc.nodes.push(SceneNode {
            id: n.id.clone(),
            pos,
            label: n.label.clone(),
            sublabel: doc.sublabel(n, view.label_mode),
            role: n.role,
            badge: n.badge.clone(),
            icon: n.icon.clone(),
            origin: n.origin,
            count: n.count,
            locked: nv.locked,
            pinned: nv.pinned,
            issue: issues.get(&n.id).copied(),
            group: None,
        });
    }
    // edges
    let mut bundles: HashMap<(usize, usize, u8), usize> = HashMap::new();
    for (ei, e) in doc.edges.iter().enumerate() {
        let ls = view.layer(e.layer);
        if !ls.visible {
            continue;
        }
        if !show_inferred && e.origin == Origin::Inferred && e.kind == EdgeKind::Link {
            // inferred links stay visible only if the overlay is on
            continue;
        }
        let resolve = |id: &str| -> Option<usize> {
            if let Some(gi) = hidden_by.get(id) {
                sc.index.get(&format!("group:{}", view.groups[*gi].id)).copied()
            } else {
                sc.index.get(id).copied()
            }
        };
        let (Some(a), Some(b)) = (resolve(&e.a), resolve(&e.b)) else { continue };
        if a == b {
            continue; // internal to a collapsed group
        }
        let collapsed_end = hidden_by.contains_key(e.a.as_str()) || hidden_by.contains_key(e.b.as_str());
        if collapsed_end {
            let key = (a.min(b), a.max(b), e.layer as u8);
            if let Some(&si) = bundles.get(&key) {
                sc.edges[si].bundled += 1;
                continue;
            }
            bundles.insert(key, sc.edges.len());
        }
        let ev = view.edges.get(&e.id);
        let default = if is_overlay(e) { view.overlay_routing } else { view.link_routing };
        let routing = ev.and_then(|v| v.routing).unwrap_or(default);
        let external = sc.nodes[a].origin == Origin::External || sc.nodes[b].origin == Origin::External;
        sc.edges.push(SceneEdge {
            edge: ei,
            a,
            b,
            geom: Geom::Poly(vec![]),
            flat: vec![],
            style: edge_style(theme, e, external),
            routing,
            bundled: 1,
        });
    }
    // parallel offsets
    let mut pairs: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, se) in sc.edges.iter().enumerate() {
        pairs.entry((se.a.min(se.b), se.a.max(se.b))).or_default().push(i);
    }
    let mut offs = vec![0.0f32; sc.edges.len()];
    for (_, list) in pairs {
        let k = list.len();
        if k < 2 {
            continue;
        }
        for (j, &i) in list.iter().enumerate() {
            offs[i] = (j as f32 - (k as f32 - 1.0) / 2.0) * 7.0;
        }
    }
    for (i, se) in sc.edges.iter_mut().enumerate() {
        let e = &doc.edges[se.edge];
        let evw = view.edges.get(&e.id);
        let wp: &[Pos] = evw.map(|v| v.waypoints.as_slice()).unwrap_or(&[]);
        let vf = evw.and_then(|v| v.vertical_first);
        let pa = sc.nodes[se.a].pos;
        let pb = sc.nodes[se.b].pos;
        se.geom = route(pa, pb, se.routing, wp, offs[i], is_overlay(e), vf);
        se.flat = se.geom.flatten();
    }
    sc
}

/// Computes the path of one edge.
pub fn route(a: Pos, b: Pos, routing: Routing, waypoints: &[Pos], offset: f32, overlay: bool, vertical_first: Option<bool>) -> Geom {
    let d = b - a;
    let len = (d.x * d.x + d.y * d.y).sqrt().max(0.001);
    let nrm = Pos::new(-d.y / len, d.x / len);
    match routing {
        Routing::Straight => {
            let o = nrm * offset;
            Geom::Poly(vec![a + o, b + o])
        }
        Routing::Curve => {
            if waypoints.len() >= 2 {
                return Geom::Cubic([a, waypoints[0], waypoints[1], b]);
            }
            let bulge = if overlay { 0.16 * len + offset * 2.0 } else { offset * 3.0 + 0.08 * len };
            let c1 = a + d * (1.0 / 3.0) + nrm * bulge;
            let c2 = a + d * (2.0 / 3.0) + nrm * bulge;
            Geom::Cubic([a, c1, c2, b])
        }
        Routing::Orthogonal => {
            let r = 6.0f32;
            let mut pts = vec![];
            if d.x.abs() < 1.0 || d.y.abs() < 1.0 {
                let o = nrm * offset;
                return Geom::Poly(vec![a + o, b + o]);
            }
            let vertical = vertical_first.unwrap_or(d.y.abs() >= d.x.abs());
            if vertical {
                let ym = waypoints.first().map(|w| w.y).unwrap_or((a.y + b.y) / 2.0) + offset;
                let (sx, sy1, sy2) = (d.x.signum(), (ym - a.y).signum(), (b.y - ym).signum());
                pts.push(a);
                pts.push(Pos::new(a.x, ym - sy1 * r));
                pts.extend(corner(Pos::new(a.x, ym - sy1 * r), Pos::new(a.x, ym), Pos::new(a.x + sx * r, ym)));
                pts.push(Pos::new(b.x - sx * r, ym));
                pts.extend(corner(Pos::new(b.x - sx * r, ym), Pos::new(b.x, ym), Pos::new(b.x, ym + sy2 * r)));
                pts.push(b);
            } else {
                let xm = waypoints.first().map(|w| w.x).unwrap_or((a.x + b.x) / 2.0) + offset;
                let (sy, sx1, sx2) = (d.y.signum(), (xm - a.x).signum(), (b.x - xm).signum());
                pts.push(a);
                pts.push(Pos::new(xm - sx1 * r, a.y));
                pts.extend(corner(Pos::new(xm - sx1 * r, a.y), Pos::new(xm, a.y), Pos::new(xm, a.y + sy * r)));
                pts.push(Pos::new(xm, b.y - sy * r));
                pts.extend(corner(Pos::new(xm, b.y - sy * r), Pos::new(xm, b.y), Pos::new(xm + sx2 * r, b.y)));
                pts.push(b);
            }
            Geom::Poly(pts)
        }
        Routing::Manual => {
            let mut pts = vec![a];
            pts.extend_from_slice(waypoints);
            pts.push(b);
            if waypoints.is_empty() {
                let o = nrm * offset;
                pts = vec![a + o, b + o];
            }
            Geom::Poly(pts)
        }
    }
}

fn corner(p0: Pos, c: Pos, p1: Pos) -> Vec<Pos> {
    (1..4)
        .map(|i| {
            let t = i as f32 / 4.0;
            let u = 1.0 - t;
            p0 * (u * u) + c * (2.0 * u * t) + p1 * (t * t)
        })
        .collect()
}

/// Where to put the port label at the start (`from_a`) or end of an edge.
pub fn port_label_pos(flat: &[Pos], node: Pos, from_a: bool) -> Pos {
    let l = poly_len(flat);
    let base = 46.0f32.min(l * 0.4);
    let at = |d: f32| if from_a { point_at(flat, d) } else { point_at(flat, l - d) };
    let p = at(base);
    if p.y > node.y + 20.0 && (p.x - node.x).abs() < 30.0 {
        at(60.0f32.min(l * 0.45))
    } else {
        p
    }
}
