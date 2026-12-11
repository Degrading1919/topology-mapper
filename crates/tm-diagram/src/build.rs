//! Turns a backend [`NetworkModel`] into a diagram [`Document`]: one node per
//! device, one edge per link / session / tunnel, one boundary per site, and an
//! initial group-aware hierarchical layout. When re-importing, positions,
//! annotations and per-view settings from the previous document are kept for
//! every object whose id is unchanged.

use crate::doc::*;
use crate::glyph::os_badge;
use crate::layout::{self, Algorithm, LNode, LayoutInput};
use std::collections::{BTreeMap, HashMap};
use tm_model::*;

pub fn site_color(kind: SiteKind) -> Color {
    match kind {
        SiteKind::DataCenter => Color::hex(0x5d9cff),
        SiteKind::Campus => Color::hex(0x7c8cff),
        SiteKind::Branch => Color::hex(0x4fbf7a),
        SiteKind::Carrier => Color::hex(0xd98b3a),
        SiteKind::Internet => Color::hex(0x9aa5b4),
        SiteKind::Cloud => Color::hex(0xc9b458),
        SiteKind::Management => Color::hex(0x6fc7b9),
        SiteKind::Generic => Color::hex(0x8a96a8),
    }
}

pub fn node_for_device(d: &Device) -> NodeDef {
    NodeDef {
        id: d.id.clone(),
        label: d.hostname.clone(),
        sublabel: None,
        role: d.role,
        badge: os_badge(&d.os).to_string(),
        icon: IconRef::Glyph(d.role),
        device: Some(d.id.clone()),
        origin: d.origin,
        count: None,
        props: BTreeMap::new(),
        notes: String::new(),
    }
}

pub fn edges_for_model(m: &NetworkModel) -> Vec<EdgeDef> {
    let mut out = vec![];
    for l in &m.links {
        out.push(EdgeDef {
            id: l.id.clone(),
            a: l.a.device.clone(),
            b: l.b.device.clone(),
            a_port: l.a.interface.clone(),
            b_port: if l.b.interface.is_empty() && l.origin == Origin::Inferred { "?".into() } else { l.b.interface.clone() },
            kind: if l.label.as_deref().map(|s| s.starts_with("HA")).unwrap_or(false) { EdgeKind::Ha } else { EdgeKind::Link },
            layer: l.layer,
            speed_mbps: l.speed_mbps,
            members: l.members.len() as u32,
            label: l.label.clone().unwrap_or_default(),
            origin: l.origin,
            confidence: l.confidence,
            model_ref: Some(ObjectRef::Link(l.id.clone())),
            warn: false,
            width: None,
            notes: String::new(),
        });
    }
    for s in &m.sessions {
        let layer = match s.protocol {
            Protocol::Bgp => Layer::Bgp,
            Protocol::Static => Layer::L3,
            _ => Layer::Igp,
        };
        let label = match s.protocol {
            Protocol::Bgp if !s.kind.is_empty() => s.kind.clone(),
            Protocol::Bgp => "BGP".into(),
            Protocol::Ospf => format!("OSPF {}", s.area_or_group.clone().unwrap_or_default()).trim().to_string(),
            Protocol::Isis => "IS-IS".into(),
            p => format!("{p:?}"),
        };
        out.push(EdgeDef {
            id: format!("s:{}", s.id),
            a: s.a.device.clone(),
            b: s.b.device.clone(),
            kind: EdgeKind::Session,
            layer,
            label,
            confidence: s.confidence,
            model_ref: Some(ObjectRef::Session(s.id.clone())),
            ..Default::default()
        });
    }
    for t in &m.tunnels {
        let layer = if t.kind == TunnelKind::Vxlan { Layer::OverlayVxlan } else { Layer::OverlayIpsec };
        out.push(EdgeDef {
            id: format!("t:{}", t.id),
            a: t.a.device.clone(),
            b: t.b.device.clone(),
            a_port: String::new(),
            b_port: String::new(),
            kind: EdgeKind::Tunnel,
            layer,
            label: if t.count > 1 { format!("×{}", t.count) } else { String::new() },
            confidence: t.confidence,
            model_ref: Some(ObjectRef::Tunnel(t.id.clone())),
            width: if t.count > 10 { Some(2.6) } else { None },
            ..Default::default()
        });
    }
    out
}

/// Builds the default physical view with site boundaries and layout.
pub fn default_view(doc: &Document, id: &str, name: &str) -> View {
    let m = &doc.model;
    let mut v = View::new(id, name);
    for l in [Layer::L2, Layer::L3, Layer::Igp, Layer::OverlayVxlan, Layer::Management] {
        v.layers.insert(l, LayerState { visible: false, locked: false });
    }
    v.link_routing = Routing::Straight;
    v.overlay_routing = Routing::Curve;
    v.layout_hint = "hierarchical · by site".into();
    // group devices by site
    let mut by_site: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, n) in doc.nodes.iter().enumerate() {
        let site = n.device.as_ref().and_then(|d| m.device(d)).and_then(|d| d.site.clone()).unwrap_or_default();
        by_site.entry(site).or_default().push(i);
    }
    let idx_of: HashMap<&str, usize> = doc.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let (mut cx, mut cy, mut row_h) = (0.0f32, 0.0f32, 0.0f32);
    let max_w = 1400.0;
    for (site, members) in by_site {
        let local: HashMap<usize, usize> = members.iter().enumerate().map(|(k, &i)| (i, k)).collect();
        let nodes: Vec<LNode> = members
            .iter()
            .map(|&i| LNode { id: doc.nodes[i].id.clone(), pos: Pos::default(), tier: doc.nodes[i].role.tier(), fixed: false, key: doc.nodes[i].label.clone() })
            .collect();
        let edges: Vec<(usize, usize)> = doc
            .edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Link)
            .filter_map(|e| Some((*local.get(idx_of.get(e.a.as_str())?)?, *local.get(idx_of.get(e.b.as_str())?)?)))
            .collect();
        let inp = LayoutInput { nodes, edges, origin: Pos::new(0.0, 0.0), spacing: (110.0, 96.0), root: None };
        let pos = layout::run(Algorithm::Hierarchical, &inp);
        let (mut w, mut h) = (0.0f32, 0.0f32);
        for p in pos.values() {
            w = w.max(p.x + 60.0);
            h = h.max(p.y + 50.0);
        }
        let w = w.max(220.0);
        let h = h + 24.0;
        if cx > 0.0 && cx + w > max_w {
            cx = 0.0;
            cy += row_h + 30.0;
            row_h = 0.0;
        }
        for (id, p) in &pos {
            v.nodes.insert(id.clone(), NodeView { pos: Pos::new(cx + p.x, cy + 24.0 + p.y), ..Default::default() });
        }
        if !site.is_empty() {
            let s = m.sites.iter().find(|s| s.id == site);
            v.boundaries.push(Boundary {
                id: format!("b-{site}"),
                title: s.map(|s| s.name.to_uppercase()).unwrap_or_else(|| site.to_uppercase()),
                subtitle: s.map(|s| s.description.clone()).unwrap_or_default(),
                rect: Rect::new(cx - 10.0, cy, w + 20.0, h),
                color: site_color(s.map(|s| s.kind).unwrap_or_default()),
                dashed: matches!(s.map(|s| s.kind), Some(SiteKind::Carrier | SiteKind::Internet)),
                ..Default::default()
            });
        }
        cx += w + 40.0;
        row_h = row_h.max(h);
    }
    v
}

/// Converts a model into a new document, or merges it into `previous`.
pub fn from_model(model: NetworkModel, previous: Option<&Document>) -> Document {
    let mut doc = Document::default();
    doc.meta.title = if model.snapshot.network_name.is_empty() { "Untitled network".into() } else { model.snapshot.network_name.clone() };
    doc.nodes = model.devices.iter().map(node_for_device).collect();
    doc.model = model;
    doc.edges = edges_for_model(&doc.model);
    let fresh = default_view(&doc, "v-physical", "Physical");
    match previous {
        None => {
            doc.views = vec![fresh];
        }
        Some(prev) => {
            // keep manual nodes/edges
            for n in prev.nodes.iter().filter(|n| n.device.is_none()) {
                doc.nodes.push(n.clone());
            }
            for e in prev.edges.iter().filter(|e| e.model_ref.is_none()) {
                doc.edges.push(e.clone());
            }
            // keep label edits / icons on bound nodes
            for n in &mut doc.nodes {
                if let Some(p) = prev.node(&n.id) {
                    n.icon = p.icon.clone();
                    n.notes = p.notes.clone();
                    if p.label != n.label && p.device.is_some() {
                        n.label = p.label.clone();
                    }
                }
            }
            doc.icons = prev.icons.clone();
            doc.meta = prev.meta.clone();
            doc.views = prev.views.clone();
            doc.active_view = prev.active_view;
            doc.next_id = prev.next_id;
            for v in &mut doc.views {
                // drop vanished, add new devices at their fresh position
                let live: std::collections::HashSet<&str> = doc.nodes.iter().map(|n| n.id.as_str()).collect();
                v.nodes.retain(|k, _| live.contains(k.as_str()));
                for (id, nv) in &fresh.nodes {
                    v.nodes.entry(id.clone()).or_insert_with(|| nv.clone());
                }
                let live_e: std::collections::HashSet<&str> = doc.edges.iter().map(|e| e.id.as_str()).collect();
                v.edges.retain(|k, _| live_e.contains(k.as_str()));
            }
        }
    }
    doc
}
