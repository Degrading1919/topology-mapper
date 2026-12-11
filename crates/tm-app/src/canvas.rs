//! The interactive diagram canvas: drawing (with culling and level of detail)
//! and all direct-manipulation tools. Every mutation goes through `App`
//! commands or is bracketed by `App::checkpoint`, so it is undoable.
//!
//! The canvas draws from the same [`Scene`] as the exporters, so what you see
//! is what gets exported.

use crate::app::{App, Tool};
use crate::theme::{self, c32, ACC};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect as ERect, Sense, Shape, Stroke, StrokeKind};
use std::collections::{HashMap, HashSet};
use tm_diagram::doc::*;
use tm_diagram::glyph::{self, Prim};
use tm_diagram::scene::*;
use tm_diagram::style::*;
use tm_model::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandleKind {
    /// Existing manual waypoint.
    Waypoint(usize),
    /// Virtual handle in the middle of a segment: dragging inserts a waypoint.
    Insert(usize),
    /// Orthogonal middle segment.
    Ortho,
    /// Bézier control point 0/1.
    Ctrl(usize),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Hit {
    #[default]
    None,
    Node(String),
    Edge(String),
    Text(String),
    Boundary(String),
    /// Boundary resize handle: 0 tl, 1 tr, 2 br, 3 bl.
    BoundaryHandle(String, u8),
    Handle(String, HandleKind),
}

enum Drag {
    Move { anchor: Pos, start: Pos, guide_node: bool, nodes: Vec<(String, Pos)>, texts: Vec<(String, Pos)>, bounds: Vec<(String, Rect)>, moved: bool },
    Marquee { start: Pos, add: bool },
    Pan,
    Link { from: String },
    Resize { id: String, corner: u8, orig: Rect },
    NewBoundary { start: Pos },
    EdgeHandle { edge: String, kind: HandleKind, base: Vec<Pos>, moved: bool },
}

pub struct CanvasState {
    pub time: f64,
    pub fit_pending: bool,
    pub drag_override: Option<HashMap<String, Pos>>,
    pub focus_rect: Option<Rect>,
    /// Last on-screen canvas rectangle.
    pub screen: ERect,
    pub hover: Hit,
    pub cursor_world: Pos,
    drag: Option<Drag>,
    guides: Vec<(Pos, Pos)>,
    marquee: Option<Rect>,
    new_boundary: Option<Rect>,
    focus_editor: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            time: 0.0,
            fit_pending: true,
            drag_override: None,
            focus_rect: None,
            screen: ERect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            hover: Hit::None,
            cursor_world: Pos::default(),
            drag: None,
            guides: vec![],
            marquee: None,
            new_boundary: None,
            focus_editor: false,
        }
    }
}

/// World ↔ screen transform for one frame.
#[derive(Clone, Copy)]
pub struct Xf {
    pub center: Pos2,
    pub cam: Pos,
    pub zoom: f32,
}
impl Xf {
    pub fn new(screen: ERect, cam: Camera) -> Self {
        Self { center: screen.center(), cam: cam.center, zoom: cam.zoom.max(0.02) }
    }
    pub fn s(&self, p: Pos) -> Pos2 {
        pos2(self.center.x + (p.x - self.cam.x) * self.zoom, self.center.y + (p.y - self.cam.y) * self.zoom)
    }
    pub fn w(&self, p: Pos2) -> Pos {
        Pos::new(self.cam.x + (p.x - self.center.x) / self.zoom, self.cam.y + (p.y - self.center.y) / self.zoom)
    }
    pub fn r(&self, r: Rect) -> ERect {
        ERect::from_min_max(self.s(Pos::new(r.x, r.y)), self.s(r.max()))
    }
    pub fn world_view(&self, screen: ERect) -> Rect {
        let a = self.w(screen.min);
        let b = self.w(screen.max);
        Rect::from_points(a, b)
    }
}

/// Font size quantised to ~7 % steps so continuous zooming does not fill the
/// glyph atlas with hundreds of sizes (memory on low-end GPUs).
pub fn qsize(px: f32) -> f32 {
    let px = px.clamp(3.0, 96.0);
    let k = 1.07f32.ln();
    ((px.ln() / k).round() * k).exp()
}
fn font(size: f32, z: f32, fam: &FontFamily) -> FontId {
    FontId::new(qsize(size * z), fam.clone())
}
fn semibold() -> FontFamily {
    FontFamily::Name(theme::SEMIBOLD.into())
}

pub fn fit_camera(bounds: Rect, screen: ERect) -> Camera {
    let z = (screen.width() / bounds.w.max(10.0)).min(screen.height() / bounds.h.max(10.0)).clamp(0.05, 4.0);
    Camera { center: bounds.center(), zoom: z }
}

fn fade(c: Color32, a: f32) -> Color32 {
    if a >= 0.999 {
        c
    } else {
        c.gamma_multiply(a)
    }
}

// =================================================================== entry

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let screen = resp.rect;
    app.canvas.screen = screen;
    app.ensure_scene();

    // camera: fit / focus requests
    if app.canvas.fit_pending || app.doc.view().camera.zoom <= 0.0 {
        app.canvas.fit_pending = false;
        let b = app.scene.bounds(app.doc.view()).unwrap_or(Rect::new(0.0, 0.0, 800.0, 600.0)).expand(30.0);
        app.doc.view_mut().camera = fit_camera(b, screen.shrink(8.0));
    }
    if let Some(r) = app.canvas.focus_rect.take() {
        let mut c = fit_camera(r, screen.shrink(40.0));
        c.zoom = c.zoom.min(1.6);
        app.doc.view_mut().camera = c;
    }

    handle_input(app, ui, &resp);
    app.ensure_scene();
    let xf = Xf::new(screen, app.doc.view().camera);
    let painter = painter.with_clip_rect(screen);
    draw(app, ui, &painter, &xf);
    overlays(app, ui, &xf, &resp);
}

// =================================================================== input

fn handle_input(app: &mut App, ui: &mut egui::Ui, resp: &egui::Response) {
    let screen = resp.rect;
    let ctx = ui.ctx().clone();
    let (hover_pos, mods, scroll, zoom_d, space, middle_down, secondary_down) = ui.input(|i| {
        (i.pointer.hover_pos(), i.modifiers, i.smooth_scroll_delta, i.zoom_delta(), i.key_down(egui::Key::Space), i.pointer.middle_down(), i.pointer.secondary_down())
    });
    let mut xf = Xf::new(screen, app.doc.view().camera);

    // ---- zoom & scroll
    if resp.hovered() {
        let mut z = zoom_d;
        let mut pan = egui::Vec2::ZERO;
        if mods.shift {
            pan = vec2(scroll.y + scroll.x, 0.0);
        } else if scroll.y.abs() > 0.0 && !mods.command {
            z *= (scroll.y * 0.0016).exp();
            pan.x = scroll.x;
        }
        if (z - 1.0).abs() > 1e-4 {
            if let Some(p) = hover_pos {
                let before = xf.w(p);
                let cam = &mut app.doc.view_mut().camera;
                cam.zoom = (cam.zoom * z).clamp(0.05, 6.0);
                let x2 = Xf::new(screen, *cam);
                let after = x2.w(p);
                cam.center = cam.center + (before - after);
            }
        }
        if pan != egui::Vec2::ZERO {
            let cam = &mut app.doc.view_mut().camera;
            cam.center = cam.center - Pos::new(pan.x, pan.y) * (1.0 / cam.zoom);
        }
        xf = Xf::new(screen, app.doc.view().camera);
    }

    let Some(pp) = resp.interact_pointer_pos().or(hover_pos) else {
        app.canvas.hover = Hit::None;
        return;
    };
    let wp = xf.w(pp);
    app.canvas.cursor_world = wp;
    let editing = app.editing_label.is_some() || app.editing_text.is_some();

    if app.canvas.drag.is_none() {
        app.canvas.hover = if resp.hovered() { hit_test(app, wp, xf.zoom) } else { Hit::None };
    }

    // cursor
    let cursor = match (&app.canvas.drag, &app.canvas.hover, app.tool) {
        (Some(Drag::Pan), _, _) => egui::CursorIcon::Grabbing,
        (Some(Drag::Move { .. }), _, _) => egui::CursorIcon::Grabbing,
        (Some(Drag::Link { .. }), _, _) | (None, _, Tool::Link) => egui::CursorIcon::Crosshair,
        (None, _, Tool::Pan) => egui::CursorIcon::Grab,
        (None, _, Tool::Device | Tool::Boundary) => egui::CursorIcon::Crosshair,
        (None, _, Tool::Text) => egui::CursorIcon::Text,
        (_, Hit::BoundaryHandle(_, c), _) => {
            if c % 2 == 0 {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::ResizeNeSw
            }
        }
        (_, Hit::Handle(..), _) => egui::CursorIcon::Move,
        (_, Hit::Node(_) | Hit::Text(_) | Hit::Boundary(_), _) => egui::CursorIcon::PointingHand,
        (_, Hit::Edge(_), _) => egui::CursorIcon::PointingHand,
        _ => egui::CursorIcon::Default,
    };
    if resp.hovered() || app.canvas.drag.is_some() {
        ctx.set_cursor_icon(cursor);
    }

    // ---- clicks
    if resp.clicked() && !editing {
        click(app, wp, mods);
    }
    if resp.double_clicked() {
        double_click(app, wp);
    }
    if resp.secondary_clicked() {
        let h = hit_test(app, wp, xf.zoom);
        if !hit_selected(app, &h) {
            app.sel.clear();
            select_hit(app, &h, false);
        }
    }

    // ---- drags
    if resp.drag_started() {
        let pan = middle_down || secondary_down || space || app.tool == Tool::Pan;
        let h = hit_test(app, ui.input(|i| i.pointer.press_origin()).map(|p| xf.w(p)).unwrap_or(wp), xf.zoom);
        let start = ui.input(|i| i.pointer.press_origin()).map(|p| xf.w(p)).unwrap_or(wp);
        app.canvas.drag = Some(if pan {
            Drag::Pan
        } else {
            begin_drag(app, h, start, mods)
        });
    }
    if resp.dragged() {
        let delta = resp.drag_delta();
        match app.canvas.drag.as_mut() {
            Some(Drag::Pan) => {
                let cam = &mut app.doc.view_mut().camera;
                cam.center = cam.center - Pos::new(delta.x, delta.y) * (1.0 / cam.zoom);
            }
            Some(_) => drag_update(app, wp, mods, xf.zoom),
            None => {}
        }
        if let Some(edge) = auto_scroll(screen, pp) {
            let cam = &mut app.doc.view_mut().camera;
            cam.center = cam.center + Pos::new(edge.x, edge.y) * (1.0 / cam.zoom);
            ctx.request_repaint();
        }
    }
    if resp.drag_stopped() {
        drag_end(app, wp, xf.zoom);
    }
}

fn auto_scroll(screen: ERect, p: Pos2) -> Option<egui::Vec2> {
    let m = 18.0;
    let mut v = egui::Vec2::ZERO;
    if p.x < screen.left() + m {
        v.x = -8.0;
    } else if p.x > screen.right() - m {
        v.x = 8.0;
    }
    if p.y < screen.top() + m {
        v.y = -8.0;
    } else if p.y > screen.bottom() - m {
        v.y = 8.0;
    }
    (v != egui::Vec2::ZERO).then_some(v)
}

fn hit_selected(app: &App, h: &Hit) -> bool {
    match h {
        Hit::Node(n) => app.sel.nodes.contains(n),
        Hit::Edge(e) => app.sel.edges.contains(e),
        Hit::Text(t) => app.sel.texts.contains(t),
        Hit::Boundary(b) => app.sel.boundaries.contains(b),
        _ => false,
    }
}

fn select_hit(app: &mut App, h: &Hit, toggle: bool) {
    fn tog(set: &mut std::collections::BTreeSet<String>, id: &str, toggle: bool) {
        if toggle && set.contains(id) {
            set.remove(id);
        } else {
            set.insert(id.to_string());
        }
    }
    match h {
        Hit::Node(n) => tog(&mut app.sel.nodes, n, toggle),
        Hit::Edge(e) => tog(&mut app.sel.edges, e, toggle),
        Hit::Text(t) => tog(&mut app.sel.texts, t, toggle),
        Hit::Boundary(b) | Hit::BoundaryHandle(b, _) => tog(&mut app.sel.boundaries, b, toggle),
        _ => {}
    }
}

fn click(app: &mut App, wp: Pos, mods: egui::Modifiers) {
    let zoom = app.doc.view().camera.zoom;
    match app.tool {
        Tool::Device => {
            let icon = app.place_icon.clone();
            app.add_node(wp, icon);
            if !mods.shift {
                app.tool = Tool::Select;
            }
        }
        Tool::Text => {
            app.add_text(wp);
            app.tool = Tool::Select;
            app.canvas.focus_editor = true;
        }
        Tool::Select | Tool::Link | Tool::Pan | Tool::Boundary => {
            let h = hit_test(app, wp, zoom);
            let toggle = mods.shift || mods.command;
            if !toggle {
                app.sel.clear();
            }
            select_hit(app, &h, toggle);
            if let Hit::Node(n) = &h {
                if let Some(d) = app.doc.node(n).and_then(|n| n.device.clone()) {
                    app.bottom_focus_device(&d);
                }
            }
        }
    }
}

fn double_click(app: &mut App, wp: Pos) {
    let zoom = app.doc.view().camera.zoom;
    match hit_test(app, wp, zoom) {
        Hit::Node(n) => {
            if let Some(gi) = n.strip_prefix("group:") {
                // expand a collapsed group
                let gi = gi.to_string();
                app.checkpoint();
                if let Some(g) = app.doc.view_mut().groups.iter_mut().find(|g| g.id == gi) {
                    g.collapsed = false;
                }
                app.sel.clear();
                app.touch();
            } else if let Some(nd) = app.doc.node(&n) {
                app.editing_label = Some((n.clone(), nd.label.clone()));
                app.canvas.focus_editor = true;
            }
        }
        Hit::Text(t) => {
            if let Some(tb) = app.doc.view().texts.iter().find(|x| x.id == t) {
                app.editing_text = Some((t.clone(), tb.text.clone()));
                app.canvas.focus_editor = true;
            }
        }
        Hit::Boundary(b) => {
            if let Some(bd) = app.doc.view().boundaries.iter().find(|x| x.id == b) {
                app.editing_label = Some((format!("boundary:{b}"), bd.title.clone()));
                app.canvas.focus_editor = true;
            }
        }
        Hit::Handle(e, HandleKind::Waypoint(i)) => {
            app.checkpoint();
            if let Some(ev) = app.doc.view_mut().edges.get_mut(&e) {
                if i < ev.waypoints.len() {
                    ev.waypoints.remove(i);
                }
                if ev.waypoints.is_empty() {
                    ev.routing = Some(Routing::Straight);
                }
            }
            app.touch();
        }
        Hit::Edge(e) => {
            if let Some(ed) = app.doc.edge(&e) {
                app.editing_label = Some((format!("edge:{e}"), ed.label.clone()));
                app.canvas.focus_editor = true;
            }
        }
        _ => {
            if app.tool == Tool::Select {
                // double-click on empty canvas drops the current device type
                let icon = app.place_icon.clone();
                let id = app.add_node(wp, icon);
                if let Some(nd) = app.doc.node(&id) {
                    app.editing_label = Some((id.clone(), nd.label.clone()));
                    app.canvas.focus_editor = true;
                }
            }
        }
    }
}

fn node_pos(app: &App, id: &str) -> Option<Pos> {
    app.scene.index.get(id).map(|&i| app.scene.nodes[i].pos)
}

fn begin_drag(app: &mut App, h: Hit, start: Pos, mods: egui::Modifiers) -> Drag {
    // link creation: Link tool, or Alt+drag from a node
    if let Hit::Node(n) = &h {
        if app.tool == Tool::Link || mods.alt {
            return Drag::Link { from: n.clone() };
        }
    }
    if app.tool == Tool::Boundary {
        return Drag::NewBoundary { start: app.snap_pos(start) };
    }
    match h {
        Hit::Handle(edge, kind) => {
            let base = app.scene.edges.iter().find(|se| app.doc.edges[se.edge].id == edge).map(|se| se.flat.clone()).unwrap_or_default();
            app.checkpoint();
            Drag::EdgeHandle { edge, kind, base, moved: false }
        }
        Hit::BoundaryHandle(id, corner) => {
            let orig = app.doc.view().boundaries.iter().find(|b| b.id == id).map(|b| b.rect).unwrap_or_default();
            app.checkpoint();
            Drag::Resize { id, corner, orig }
        }
        Hit::Node(_) | Hit::Text(_) | Hit::Boundary(_) => {
            if !hit_selected(app, &h) {
                if !(mods.shift || mods.command) {
                    app.sel.clear();
                }
                select_hit(app, &h, false);
            }
            let v = app.doc.view();
            let mut nodes: Vec<(String, Pos)> = vec![];
            let mut texts: Vec<(String, Pos)> = vec![];
            let mut bounds: Vec<(String, Rect)> = vec![];
            let mut seen = HashSet::new();
            for n in &app.sel.nodes {
                let locked = v.nodes.get(n).map(|x| x.locked).unwrap_or(false);
                if locked {
                    continue;
                }
                if let Some(p) = node_pos(app, n) {
                    seen.insert(n.clone());
                    nodes.push((n.clone(), p));
                }
            }
            for t in &v.texts {
                if app.sel.texts.contains(&t.id) && !t.locked {
                    texts.push((t.id.clone(), t.pos));
                }
            }
            for b in &v.boundaries {
                if app.sel.boundaries.contains(&b.id) && !b.locked {
                    bounds.push((b.id.clone(), b.rect));
                    if !mods.alt {
                        // containers carry their contents
                        for sn in &app.scene.nodes {
                            if b.rect.contains(sn.pos) && !seen.contains(&sn.id) && !sn.locked {
                                seen.insert(sn.id.clone());
                                nodes.push((sn.id.clone(), sn.pos));
                            }
                        }
                        for t in &v.texts {
                            if b.rect.contains(t.pos) && !texts.iter().any(|x| x.0 == t.id) && !t.locked {
                                texts.push((t.id.clone(), t.pos));
                            }
                        }
                        for b2 in &v.boundaries {
                            if b2.id != b.id && b.rect.contains(Pos::new(b2.rect.x, b2.rect.y)) && b.rect.contains(b2.rect.max()) && !bounds.iter().any(|x| x.0 == b2.id) {
                                bounds.push((b2.id.clone(), b2.rect));
                            }
                        }
                    }
                }
            }
            let (anchor, guide_node) = match &h {
                Hit::Node(n) => (node_pos(app, n).unwrap_or(start), true),
                Hit::Text(t) => (v.texts.iter().find(|x| &x.id == t).map(|x| x.pos).unwrap_or(start), false),
                Hit::Boundary(b) => (v.boundaries.iter().find(|x| &x.id == b).map(|x| Pos::new(x.rect.x, x.rect.y)).unwrap_or(start), false),
                _ => (start, false),
            };
            app.checkpoint();
            Drag::Move { anchor, start, guide_node, nodes, texts, bounds, moved: false }
        }
        _ => {
            if app.tool == Tool::Link {
                return Drag::Pan;
            }
            Drag::Marquee { start, add: mods.shift || mods.command }
        }
    }
}

fn drag_update(app: &mut App, wp: Pos, mods: egui::Modifiers, zoom: f32) {
    let Some(mut drag) = app.canvas.drag.take() else { return };
    app.canvas.guides.clear();
    match &mut drag {
        Drag::Move { anchor, start, guide_node, nodes, texts, bounds, moved } => {
            let mut target = *anchor + (wp - *start);
            let snap_on = app.doc.view().snap && !mods.alt;
            if snap_on {
                target = app.snap_pos(target);
            }
            if *guide_node && snap_on {
                let moving: HashSet<&str> = nodes.iter().map(|n| n.0.as_str()).collect();
                let th = 6.0 / zoom;
                let (mut bx, mut by) = (th, th);
                let (mut gx, mut gy) = (None, None);
                for sn in &app.scene.nodes {
                    if moving.contains(sn.id.as_str()) {
                        continue;
                    }
                    let dx = (sn.pos.x - target.x).abs();
                    if dx < bx {
                        bx = dx;
                        gx = Some(sn.pos);
                    }
                    let dy = (sn.pos.y - target.y).abs();
                    if dy < by {
                        by = dy;
                        gy = Some(sn.pos);
                    }
                }
                if let Some(p) = gx {
                    target.x = p.x;
                }
                if let Some(p) = gy {
                    target.y = p.y;
                }
                if let Some(p) = gx {
                    app.canvas.guides.push((p, target));
                }
                if let Some(p) = gy {
                    app.canvas.guides.push((p, target));
                }
            }
            let d = target - *anchor;
            if d.x.abs() > 0.0 || d.y.abs() > 0.0 {
                *moved = true;
            }
            let v = app.doc.view_mut();
            for (id, p0) in nodes.iter() {
                let np = *p0 + d;
                if let Some(gid) = id.strip_prefix("group:") {
                    if let Some(g) = v.groups.iter_mut().find(|g| g.id == gid) {
                        g.collapsed_pos = Some(np);
                    }
                } else if let Some(nv) = v.nodes.get_mut(id) {
                    nv.pos = np;
                }
            }
            for (id, p0) in texts.iter() {
                if let Some(t) = v.texts.iter_mut().find(|t| &t.id == id) {
                    t.pos = *p0 + d;
                }
            }
            for (id, r0) in bounds.iter() {
                if let Some(b) = v.boundaries.iter_mut().find(|b| &b.id == id) {
                    b.rect = Rect::new(r0.x + d.x, r0.y + d.y, r0.w, r0.h);
                }
            }
            app.touch();
        }
        Drag::Marquee { start, .. } => {
            app.canvas.marquee = Some(Rect::from_points(*start, wp));
        }
        Drag::NewBoundary { start } => {
            app.canvas.new_boundary = Some(Rect::from_points(*start, app.snap_pos(wp)));
        }
        Drag::Resize { id, corner, orig } => {
            let p = if app.doc.view().snap { app.snap_pos(wp) } else { wp };
            let (mut x0, mut y0, mut x1, mut y1) = (orig.x, orig.y, orig.x + orig.w, orig.y + orig.h);
            match corner {
                0 => (x0, y0) = (p.x, p.y),
                1 => (x1, y0) = (p.x, p.y),
                2 => (x1, y1) = (p.x, p.y),
                _ => (x0, y1) = (p.x, p.y),
            }
            let r = Rect::new(x0.min(x1 - 60.0), y0.min(y1 - 40.0), (x1 - x0).abs().max(60.0), (y1 - y0).abs().max(40.0));
            if let Some(b) = app.doc.view_mut().boundaries.iter_mut().find(|b| &b.id == id) {
                b.rect = r;
            }
            app.touch();
        }
        Drag::EdgeHandle { edge, kind, base, moved } => {
            *moved = true;
            let p = if app.doc.view().snap && !mods.alt { app.snap_pos(wp) } else { wp };
            let ev = app.doc.view_mut().edges.entry(edge.clone()).or_default();
            match *kind {
                HandleKind::Waypoint(i) => {
                    if let Some(w) = ev.waypoints.get_mut(i) {
                        *w = p;
                    }
                }
                HandleKind::Insert(i) => {
                    // convert to manual with the current interior points + new one
                    let mut wps: Vec<Pos> = if ev.routing == Some(Routing::Manual) { ev.waypoints.clone() } else { base[1..base.len().saturating_sub(1)].to_vec() };
                    let at = i.min(wps.len());
                    wps.insert(at, p);
                    ev.routing = Some(Routing::Manual);
                    ev.waypoints = wps;
                    *kind = HandleKind::Waypoint(at);
                }
                HandleKind::Ortho => {
                    ev.routing = Some(Routing::Orthogonal);
                    ev.waypoints = vec![p];
                }
                HandleKind::Ctrl(i) => {
                    if ev.waypoints.len() < 2 || ev.routing != Some(Routing::Curve) {
                        // seed from the current curve
                        let c = cubic_ctrl(base);
                        ev.waypoints = vec![c.0, c.1];
                    }
                    ev.routing = Some(Routing::Curve);
                    ev.waypoints[i.min(1)] = p;
                }
            }
            app.touch();
        }
        Drag::Link { .. } | Drag::Pan => {}
    }
    app.canvas.drag = Some(drag);
}

/// Recovers approximate Bézier control points from a flattened cubic.
fn cubic_ctrl(flat: &[Pos]) -> (Pos, Pos) {
    if flat.len() < 4 {
        let a = flat.first().copied().unwrap_or_default();
        let b = flat.last().copied().unwrap_or_default();
        return (a.lerp(b, 1.0 / 3.0), a.lerp(b, 2.0 / 3.0));
    }
    let n = flat.len() - 1;
    let p0 = flat[0];
    let p3 = flat[n];
    let q1 = flat[n / 3];
    let q2 = flat[2 * n / 3];
    // solve for control points through q1 (t=1/3) and q2 (t=2/3)
    let c1 = (q1 * 3.0 - p0 * (8.0 / 9.0) * 3.0 - p3 * (1.0 / 27.0) * 3.0) * (1.0 / 1.0);
    let _ = c1;
    let a = q1 - p0 * (8.0 / 27.0) - p3 * (1.0 / 27.0);
    let b = q2 - p0 * (1.0 / 27.0) - p3 * (8.0 / 27.0);
    // a = 4/9 c1 + 2/9 c2 ; b = 2/9 c1 + 4/9 c2
    let c1 = a * 3.0 - b * 1.5;
    let c2 = b * 3.0 - a * 1.5;
    (c1, c2)
}

fn drag_end(app: &mut App, wp: Pos, zoom: f32) {
    let Some(drag) = app.canvas.drag.take() else { return };
    app.canvas.guides.clear();
    match drag {
        Drag::Move { moved, .. } => {
            if !moved {
                app.undo.pop();
            }
        }
        Drag::Marquee { add, .. } => {
            if let Some(r) = app.canvas.marquee.take() {
                if !add {
                    app.sel.clear();
                }
                for n in &app.scene.nodes {
                    if r.contains(n.pos) {
                        app.sel.nodes.insert(n.id.clone());
                    }
                }
                let v = app.doc.view();
                for t in &v.texts {
                    if r.contains(t.pos) {
                        app.sel.texts.insert(t.id.clone());
                    }
                }
                for b in &v.boundaries {
                    if r.contains(Pos::new(b.rect.x, b.rect.y)) && r.contains(b.rect.max()) {
                        app.sel.boundaries.insert(b.id.clone());
                    }
                }
                // edges fully inside
                for se in &app.scene.edges {
                    if r.contains(app.scene.nodes[se.a].pos) && r.contains(app.scene.nodes[se.b].pos) && app.sel.nodes.is_empty() {
                        app.sel.edges.insert(app.doc.edges[se.edge].id.clone());
                    }
                }
            }
        }
        Drag::NewBoundary { .. } => {
            if let Some(r) = app.canvas.new_boundary.take() {
                if r.w > 30.0 && r.h > 30.0 {
                    app.add_boundary(r);
                    app.tool = Tool::Select;
                    let id = app.sel.boundaries.iter().next().cloned().unwrap_or_default();
                    app.editing_label = Some((format!("boundary:{id}"), "NEW BOUNDARY".into()));
                    app.canvas.focus_editor = true;
                }
            }
        }
        Drag::Link { from } => {
            if let Hit::Node(to) = hit_test(app, wp, zoom) {
                if to != from && !to.starts_with("group:") && !from.starts_with("group:") {
                    app.add_edge(&from, &to);
                }
            }
        }
        Drag::Resize { .. } => {}
        Drag::EdgeHandle { moved, .. } => {
            if !moved {
                app.undo.pop();
            }
        }
        Drag::Pan => {}
    }
}

// ============================================================ hit testing

pub fn edge_handles(app: &App, edge_id: &str) -> Vec<(HandleKind, Pos)> {
    let Some(se) = app.scene.edges.iter().find(|se| app.doc.edges[se.edge].id == edge_id) else { return vec![] };
    let mut out = vec![];
    match se.routing {
        Routing::Straight | Routing::Manual => {
            let wps: Vec<Pos> = if se.routing == Routing::Manual { app.doc.view().edges.get(edge_id).map(|v| v.waypoints.clone()).unwrap_or_default() } else { vec![] };
            for (i, w) in wps.iter().enumerate() {
                out.push((HandleKind::Waypoint(i), *w));
            }
            if let Geom::Poly(p) = &se.geom {
                for (i, w) in p.windows(2).enumerate() {
                    if w[0].dist(w[1]) > 24.0 {
                        out.push((HandleKind::Insert(i), w[0].lerp(w[1], 0.5)));
                    }
                }
            }
        }
        Routing::Orthogonal => {
            let l = poly_len(&se.flat);
            out.push((HandleKind::Ortho, point_at(&se.flat, l / 2.0)));
        }
        Routing::Curve => {
            if let Geom::Cubic([_, c1, c2, _]) = se.geom {
                out.push((HandleKind::Ctrl(0), c1));
                out.push((HandleKind::Ctrl(1), c2));
            }
        }
    }
    out
}

pub fn hit_test(app: &App, p: Pos, zoom: f32) -> Hit {
    let v = app.doc.view();
    let tol = 5.0 / zoom;
    // handles of the single selected edge
    if app.sel.edges.len() == 1 && app.sel.nodes.is_empty() {
        let e = app.sel.edges.iter().next().unwrap();
        for (k, hp) in edge_handles(app, e) {
            if hp.dist(p) <= tol + 1.0 / zoom {
                return Hit::Handle(e.clone(), k);
            }
        }
    }
    for b in v.boundaries.iter().rev() {
        if app.sel.boundaries.contains(&b.id) && !b.locked {
            let r = b.rect;
            let cs = [Pos::new(r.x, r.y), Pos::new(r.x + r.w, r.y), r.max(), Pos::new(r.x, r.y + r.h)];
            for (i, c) in cs.iter().enumerate() {
                if c.dist(p) <= tol + 2.0 / zoom {
                    return Hit::BoundaryHandle(b.id.clone(), i as u8);
                }
            }
        }
    }
    if v.overlay(Overlay::Annotations) {
        for t in v.texts.iter().rev() {
            if text_rect(t).contains(p) {
                return Hit::Text(t.id.clone());
            }
        }
    }
    for n in app.scene.nodes.iter().rev() {
        if n.tile_rect().expand(3.0).contains(p) {
            return Hit::Node(n.id.clone());
        }
    }
    for n in app.scene.nodes.iter().rev() {
        if !n.is_cloud() && n.bounds().contains(p) {
            return Hit::Node(n.id.clone());
        }
    }
    let mut best: Option<(f32, usize)> = None;
    for (i, se) in app.scene.edges.iter().enumerate() {
        let e = &app.doc.edges[se.edge];
        if v.layer(e.layer).locked {
            continue;
        }
        let d = dist_to_poly(&se.flat, p);
        let lim = tol.max(se.style.width / 2.0 + 2.0 / zoom);
        if d <= lim && best.map(|b| d < b.0).unwrap_or(true) {
            best = Some((d, i));
        }
    }
    if let Some((_, i)) = best {
        return Hit::Edge(app.doc.edges[app.scene.edges[i].edge].id.clone());
    }
    for b in v.boundaries.iter().rev() {
        let r = b.rect;
        let header = Rect::new(r.x, r.y, r.w, 22.0);
        let near_border = r.expand(tol).contains(p) && !r.expand(-tol).contains(p);
        if header.contains(p) || near_border {
            return Hit::Boundary(b.id.clone());
        }
    }
    Hit::None
}

// ================================================================ drawing

struct Ctx<'a> {
    p: &'a Painter,
    xf: Xf,
    t: &'a Theme,
    z: f32,
}

impl Ctx<'_> {
    fn s(&self, p: Pos) -> Pos2 {
        self.xf.s(p)
    }
    fn stroke_path(&self, pts: &[Pos2], color: Color32, width: f32, dash: &[f32], round: bool) {
        if pts.len() < 2 {
            return;
        }
        if dash.is_empty() {
            self.p.add(Shape::line(pts.to_vec(), Stroke::new(width, color)));
        } else if round && dash.len() == 2 && dash[0] <= 2.0 {
            let spacing = (dash[0] + dash[1]) * self.z;
            if spacing < 2.5 {
                self.p.add(Shape::line(pts.to_vec(), Stroke::new(width, color.gamma_multiply(0.6))));
            } else {
                self.p.extend(Shape::dotted_line(pts, color, spacing, (width * 0.55).max(0.6)));
            }
        } else {
            let on: Vec<f32> = dash.iter().step_by(2).map(|d| (d * self.z).max(1.0)).collect();
            let off: Vec<f32> = dash.iter().skip(1).step_by(2).map(|d| (d * self.z).max(1.0)).collect();
            if on.iter().chain(off.iter()).sum::<f32>() < 3.0 {
                self.p.add(Shape::line(pts.to_vec(), Stroke::new(width, color.gamma_multiply(0.6))));
            } else {
                self.p.extend(Shape::dashed_line_with_offset(pts, Stroke::new(width, color), &on, &off, 0.0));
            }
        }
    }
    fn pill(&self, at: Pos, text: &str, color: Color32, alpha: f32) {
        let f = font(PORT_SIZE, self.z, &FontFamily::Monospace);
        let g = self.p.layout_no_wrap(text.to_string(), f, fade(color, alpha));
        let c = self.s(at);
        let r = ERect::from_center_size(c, vec2(g.size().x + 8.0 * self.z, 13.0 * self.z));
        self.p.rect(r, CornerRadius::same((2.5 * self.z) as u8), fade(c32(self.t.pill_fill), alpha), Stroke::new(0.8, fade(c32(self.t.pill_stroke), alpha)), StrokeKind::Inside);
        self.p.galley(pos2(c.x - g.size().x / 2.0, c.y - g.size().y / 2.0), g, Color32::WHITE);
    }
}

fn lighten(c: Color32) -> Color32 {
    let f = |v: u8| ((v as f32) * 0.6 + 255.0 * 0.4) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

fn draw(app: &mut App, ui: &egui::Ui, painter: &Painter, xf: &Xf) {
    let theme = app.theme.clone();
    let c = Ctx { p: painter, xf: *xf, t: &theme, z: xf.zoom };
    let z = xf.zoom;
    let screen = app.canvas.screen;
    let wview = xf.world_view(screen).expand(40.0);
    painter.rect_filled(screen, 0.0, c32(theme.canvas));
    let v = app.doc.view().clone();

    // ---- grid
    if v.grid > 0.0 {
        let mut step = 16.0f32;
        while step * z < 12.0 {
            step *= 5.0;
        }
        let col = c32(theme.grid_minor);
        let x0 = (wview.x / step).floor() * step;
        let y0 = (wview.y / step).floor() * step;
        let r = (0.9 * z.clamp(0.8, 1.4)).max(0.8);
        let mut y = y0;
        let mut shapes = Vec::new();
        while y < wview.y + wview.h {
            let mut x = x0;
            while x < wview.x + wview.w {
                let s = xf.s(Pos::new(x, y));
                shapes.push(Shape::rect_filled(ERect::from_center_size(s, vec2(r * 1.4, r * 1.4)), 0.0, col));
                x += step;
            }
            y += step;
        }
        painter.extend(shapes);
    }

    // ---- boundaries
    for b in &v.boundaries {
        if !b.rect.intersects(&wview) {
            continue;
        }
        let r = xf.r(b.rect);
        let col = c32(b.color);
        let rad = CornerRadius::same(((if b.nested { 5.0 } else { 7.0 }) * z).min(20.0) as u8);
        painter.rect_filled(r, rad, col.gamma_multiply(if b.nested { 0.035 } else { 0.045 }));
        let sc = col.gamma_multiply(if b.nested { 0.35 } else { 0.5 });
        if b.dashed {
            let pts: Vec<Pos2> = glyph::rounded_rect_pts(b.rect.x, b.rect.y, b.rect.w, b.rect.h, 7.0).into_iter().map(|(x, y)| xf.s(Pos::new(x, y))).chain(std::iter::once(xf.s(Pos::new(b.rect.x + 7.0, b.rect.y)))).collect();
            c.stroke_path(&pts, sc, 1.0, &[5.0, 4.0], false);
        } else {
            painter.rect_stroke(r, rad, Stroke::new(1.0, sc), StrokeKind::Middle);
        }
        if z > 0.3 {
            let fs = if b.nested { 8.5 } else { GROUP_TITLE_SIZE };
            let tp = xf.s(Pos::new(b.rect.x + 9.0, b.rect.y + if b.nested { 7.5 } else { 8.0 }));
            let title = spaced(&b.title);
            let tr = painter.text(tp, Align2::LEFT_TOP, &title, font(fs, z, &semibold()), col);
            if !b.subtitle.is_empty() {
                painter.text(pos2(tr.right() + 10.0 * z, tr.center().y), Align2::LEFT_CENTER, &b.subtitle, font(9.0, z, &FontFamily::Proportional), c32(theme.sublabel));
            }
            // chevron like the mockup
            painter.text(xf.s(Pos::new(b.rect.x + b.rect.w - 12.0, b.rect.y + 9.0)), Align2::CENTER_CENTER, "⌄", font(9.0, z, &FontFamily::Proportional), c32(theme.sublabel));
        }
        if app.sel.boundaries.contains(&b.id) {
            painter.rect_stroke(r.expand(1.5), rad, Stroke::new(1.5, ACC), StrokeKind::Outside);
            for p in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] {
                painter.rect(ERect::from_center_size(p, vec2(7.0, 7.0)), 1.0, Color32::WHITE, Stroke::new(1.0, ACC), StrokeKind::Middle);
            }
        }
        if b.locked && z > 0.4 {
            painter.text(pos2(r.right() - 26.0 * z, r.top() + 9.0 * z), Align2::CENTER_CENTER, "🔒", FontId::proportional(qsize(9.0 * z)), c32(theme.lock));
        }
    }

    // ---- expanded groups (dashed hull)
    for g in v.groups.iter().filter(|g| !g.collapsed) {
        let mut r: Option<Rect> = None;
        for m in &g.members {
            if let Some(&i) = app.scene.index.get(m) {
                let b = app.scene.nodes[i].bounds();
                r = Some(r.map_or(b, |x| x.union(&b)));
            }
        }
        if let Some(r) = r {
            let r = r.expand(8.0);
            let pts: Vec<Pos2> = glyph::rounded_rect_pts(r.x, r.y, r.w, r.h, 8.0).into_iter().map(|(x, y)| xf.s(Pos::new(x, y))).chain(std::iter::once(xf.s(Pos::new(r.x + 8.0, r.y)))).collect();
            c.stroke_path(&pts, theme::LINE2, 1.0, &[3.0, 3.0], false);
            if z > 0.45 {
                painter.text(xf.s(Pos::new(r.x + 6.0, r.y - 2.0)), Align2::LEFT_BOTTOM, &g.name, font(8.5, z, &FontFamily::Proportional), theme::TX3);
            }
        }
    }

    // ---- dim sets (query, VRF filter, what-if)
    let hits = app.query_hits.clone();
    let node_alpha = |id: &str| -> f32 {
        match &hits {
            Some(h) if !h.contains(id) => 0.22,
            _ => 1.0,
        }
    };
    let vrf_filter: HashSet<&str> = v.vrf_filter.iter().map(|s| s.as_str()).collect();
    let model = &app.doc.model;
    let link_index: HashMap<&str, &Link> = model.links.iter().map(|l| (l.id.as_str(), l)).collect();

    // ---- path-trace glow (under edges)
    let show_trace = v.overlay(Overlay::PathTrace) && !app.trace_edges.is_empty();
    let path_col = c32(theme.path);
    if show_trace {
        for se in &app.scene.edges {
            let e = &app.doc.edges[se.edge];
            if app.edge_in_trace(e) {
                let pts: Vec<Pos2> = se.flat.iter().map(|p| xf.s(*p)).collect();
                painter.add(Shape::line(pts.clone(), Stroke::new((9.0 * z).max(4.0), path_col.gamma_multiply(0.22))));
                painter.add(Shape::line(pts, Stroke::new((5.0 * z).max(2.5), path_col.gamma_multiply(0.25))));
            }
        }
    }

    // ---- edges
    let show_ports_all = v.overlay(Overlay::PortLabels) && z >= 0.75;
    let sel_nodes = app.sel.nodes.clone();
    let sel_nodes = &sel_nodes;
    let mut labels: Vec<(Pos, String, Color32, f32)> = vec![];
    let mut warns: Vec<Pos> = vec![];
    for se in &app.scene.edges {
        let e = &app.doc.edges[se.edge];
        let (na, nb) = (&app.scene.nodes[se.a], &app.scene.nodes[se.b]);
        // cull
        let bb = Rect::from_points(na.pos, nb.pos).expand(60.0);
        if !bb.intersects(&wview) {
            continue;
        }
        let mut alpha = node_alpha(&na.id).max(node_alpha(&nb.id)).min(if hits.is_some() { node_alpha(&na.id).min(node_alpha(&nb.id)).max(0.22) } else { 1.0 });
        if hits.is_some() && (node_alpha(&na.id) < 1.0 || node_alpha(&nb.id) < 1.0) {
            alpha = 0.22;
        }
        if !vrf_filter.is_empty() && matches!(e.layer, Layer::L3 | Layer::Bgp | Layer::Igp) {
            let vrf = match &e.model_ref {
                Some(ObjectRef::Link(l)) => link_index.get(l.as_str()).and_then(|l| l.vrf.clone()),
                _ => None,
            };
            if !vrf.map(|x| vrf_filter.contains(x.as_str())).unwrap_or(false) {
                alpha = alpha.min(0.18);
            }
        }
        let pts: Vec<Pos2> = se.flat.iter().map(|p| xf.s(*p)).collect();
        let st = &se.style;
        let mut col = fade(c32(st.color), alpha);
        let mut w = if se.bundled > 1 { st.width.max(2.6) } else { st.width } * z.clamp(0.6, 2.5);
        w = w.max(0.8);
        let dead = match &e.model_ref {
            Some(ObjectRef::Link(l)) => app.whatif_dead.contains(l),
            _ => false,
        };
        if dead {
            col = theme::ERR.gamma_multiply(0.8 * alpha);
        }
        let selected = app.sel.edges.contains(&e.id);
        let hovered = app.canvas.hover == Hit::Edge(e.id.clone());
        if selected || hovered {
            painter.add(Shape::line(pts.clone(), Stroke::new(w + 5.0, ACC.gamma_multiply(if selected { 0.45 } else { 0.2 }))));
        }
        let dash: Vec<f32> = if dead { vec![4.0, 3.0] } else { st.dash.clone() };
        c.stroke_path(&pts, col, w, &dash, st.round_cap);
        if st.lag && !dead {
            painter.add(Shape::line(pts.clone(), Stroke::new((1.2 * z).max(0.6), fade(c32(theme.canvas), alpha))));
        }
        if show_trace && app.edge_in_trace(e) {
            painter.add(Shape::line(pts.clone(), Stroke::new((2.4 * z).max(1.6), path_col)));
        }
        if z >= 0.5 {
            let l = poly_len(&se.flat);
            let label = if se.bundled > 1 { format!("×{}", se.bundled) } else { e.label.clone() };
            if !label.is_empty() {
                labels.push((point_at(&se.flat, l / 2.0), label, lighten(c32(st.color)), alpha));
            }
            let ports = show_ports_all || (z >= 0.55 && (sel_nodes.contains(&na.id) || sel_nodes.contains(&nb.id) || selected));
            if ports {
                if !e.a_port.is_empty() {
                    labels.push((port_label_pos(&se.flat, na.pos, true), e.a_port.clone(), c32(theme.port_text), alpha));
                }
                if !e.b_port.is_empty() {
                    let pc = if e.b_port == "?" { c32(theme.inferred) } else { c32(theme.port_text) };
                    labels.push((port_label_pos(&se.flat, nb.pos, false), e.b_port.clone(), pc, alpha));
                }
            }
            if e.warn {
                warns.push(point_at(&se.flat, l * 0.55));
            }
        }
    }
    for (p, s, col, a) in &labels {
        c.pill(*p, s, *col, *a);
    }
    for p in warns {
        let s = xf.s(p);
        painter.circle(s, 6.0 * z, c32(theme.pill_fill), Stroke::new(1.0, c32(theme.warn)));
        painter.text(s, Align2::CENTER_CENTER, "!", font(8.5, z, &semibold()), c32(theme.warn));
    }

    // ---- nodes
    let lod_simple = z < 0.32;
    let show_labels = z >= 0.42;
    let ppp = ui.ctx().pixels_per_point();
    let isolated: HashSet<String> = app.whatif_dead.clone();
    let nodes = std::mem::take(&mut app.scene.nodes);
    for n in &nodes {
        if !n.bounds().expand(20.0).intersects(&wview) {
            continue;
        }
        let a = node_alpha(&n.id);
        let selected = sel_nodes.contains(&n.id);
        let dev_id = app.doc.node(&n.id).and_then(|d| d.device.clone());
        let iso = dev_id.as_deref().map(|d| isolated.contains(d)).unwrap_or(false);
        draw_node(app, &c, n, a, selected, iso, lod_simple, show_labels, ppp);
    }
    app.scene.nodes = nodes;

    // ---- SRC / DST tags for path trace
    if show_trace {
        let first = app.trace_nodes.first().cloned();
        let last = app.trace_nodes.last().cloned();
        for (dev, tag) in [(first, "SRC"), (last, "DST")] {
            let Some(dev) = dev else { continue };
            let Some(nid) = app.doc.nodes.iter().find(|n| n.device.as_deref() == Some(dev.as_str())).map(|n| n.id.clone()) else { continue };
            if let Some(&i) = app.scene.index.get(&nid) {
                let p = app.scene.nodes[i].pos;
                let s = xf.s(Pos::new(p.x - 12.0, p.y - NODE_SIZE / 2.0 - 2.0));
                let g = painter.layout_no_wrap(tag.into(), font(7.5, z, &semibold()), Color32::from_rgb(0x08, 0x1a, 0x24));
                let r = ERect::from_center_size(s, g.size() + vec2(8.0 * z, 3.0 * z));
                painter.rect_filled(r, CornerRadius::same((3.0 * z) as u8), path_col);
                painter.galley(r.center() - g.size() / 2.0, g, Color32::BLACK);
            }
        }
    }

    // ---- annotations
    if v.overlay(Overlay::Annotations) {
        let families: HashSet<String> = ui.ctx().fonts(|f| f.families()).into_iter().filter_map(|f| if let FontFamily::Name(n) = f { Some(n.to_string()) } else { None }).collect();
        for t in &v.texts {
            if let Some(f) = &t.font_family {
                if !families.contains(f) {
                    app.request_font(ui.ctx(), f);
                }
            }
            if app.editing_text.as_ref().map(|e| e.0 == t.id).unwrap_or(false) {
                continue;
            }
            draw_text(&c, t, &families, app.sel.texts.contains(&t.id));
        }
    }

    // ---- interaction feedback
    for (a, b) in &app.canvas.guides {
        let (sa, sb) = (xf.s(*a), xf.s(*b));
        c.stroke_path(&[sa, sb], Color32::from_rgb(0xff, 0x5c, 0xc8), 1.0, &[3.0, 3.0], false);
    }
    if let Some(r) = app.canvas.marquee {
        let r = xf.r(r);
        painter.rect(r, 0.0, ACC.gamma_multiply(0.08), Stroke::new(1.0, ACC), StrokeKind::Middle);
    }
    if let Some(r) = app.canvas.new_boundary {
        let r = xf.r(r);
        painter.rect(r, 6.0, ACC.gamma_multiply(0.05), Stroke::new(1.0, ACC), StrokeKind::Middle);
    }
    if let Some(Drag::Link { from }) = &app.canvas.drag {
        if let Some(p) = node_pos(app, from) {
            let to = app.canvas.cursor_world;
            c.stroke_path(&[xf.s(p), xf.s(to)], ACC, 1.6, &[5.0, 3.0], false);
            if let Hit::Node(n) = hit_test(app, to, z) {
                if &n != from {
                    if let Some(&i) = app.scene.index.get(&n) {
                        painter.rect_stroke(xf.r(app.scene.nodes[i].tile_rect().expand(4.0)), 7.0, Stroke::new(2.0, theme::OK), StrokeKind::Outside);
                    }
                }
            }
        }
    }
    // edge handles
    if app.sel.edges.len() == 1 && app.sel.nodes.is_empty() {
        let e = app.sel.edges.iter().next().unwrap().clone();
        for (k, p) in edge_handles(app, &e) {
            let s = xf.s(p);
            match k {
                HandleKind::Insert(_) => {
                    painter.circle(s, 3.5, theme::BG0, Stroke::new(1.0, ACC));
                }
                HandleKind::Ctrl(i) => {
                    if let Some(se) = app.scene.edges.iter().find(|se| app.doc.edges[se.edge].id == e) {
                        let end = if i == 0 { se.flat[0] } else { *se.flat.last().unwrap() };
                        painter.line_segment([xf.s(end), s], Stroke::new(1.0, ACC.gamma_multiply(0.5)));
                    }
                    painter.circle(s, 4.5, Color32::WHITE, Stroke::new(1.5, ACC));
                }
                _ => {
                    painter.rect(ERect::from_center_size(s, vec2(8.0, 8.0)), 1.5, Color32::WHITE, Stroke::new(1.5, ACC), StrokeKind::Middle);
                }
            }
        }
    }

    // FIXTURE badge: never let fixture data pass for real data
    if app.doc.model.snapshot.is_fixture {
        let r = ERect::from_min_size(screen.left_top() + vec2(10.0, 10.0), vec2(0.0, 0.0));
        let g = painter.layout_no_wrap("FIXTURE DATA · not from a real import".into(), theme::bold(9.5), theme::FIXTURE);
        let br = ERect::from_min_size(r.min, g.size() + vec2(14.0, 6.0));
        painter.rect(br, 3.0, theme::FIXTURE.gamma_multiply(0.12), Stroke::new(1.0, theme::FIXTURE.gamma_multiply(0.6)), StrokeKind::Inside);
        painter.galley(br.min + vec2(7.0, 3.0), g, theme::FIXTURE);
    }
}

/// "DC1 · Reston" → "DC1 · RESTON" with the mockup's letter-spacing feel.
fn spaced(s: &str) -> String {
    s.to_uppercase()
}

#[allow(clippy::too_many_arguments)]
fn draw_node(app: &mut App, c: &Ctx, n: &SceneNode, a: f32, selected: bool, isolated: bool, lod_simple: bool, show_labels: bool, ppp: f32) {
    let t = c.t;
    let z = c.z;
    let p = c.p;
    let (fill, stroke, glyph_c, label_c) = origin_colors(t, n.origin);
    let (fill, stroke, glyph_c, label_c) = (fade(c32(fill), a), fade(c32(stroke), a), fade(c32(glyph_c), a), fade(c32(label_c), a));
    let ctr = c.s(n.pos);
    let h = NODE_SIZE / 2.0;

    if n.is_cloud() {
        let size = cloud_size(n);
        let col = fade(c32(if n.origin == Origin::Inferred { t.inferred } else { t.external }), a);
        let cc = c.s(Pos::new(n.pos.x, n.pos.y - 4.0));
        let k = size / 32.0 * z;
        let pts: Vec<Pos2> = glyph::cloud_pts().into_iter().map(|(x, y)| pos2(cc.x + (x - 16.0) * k, cc.y + (y - 16.0) * k)).collect();
        // fan-fill (the outline is star-shaped around its centre)
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(cc, fade(c32(t.canvas), a));
        for q in &pts {
            mesh.colored_vertex(*q, fade(c32(t.canvas), a));
        }
        let m = pts.len() as u32;
        for i in 0..m {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % m);
        }
        p.add(Shape::mesh(mesh));
        let mut closed = pts.clone();
        closed.push(pts[0]);
        let w = (1.6 * size / 32.0 * 0.55 * z).max(1.0);
        p.add(Shape::line(closed, Stroke::new(w, col)));
        if selected {
            p.rect_stroke(c.xf.r(n.tile_rect()).expand(4.0), 6.0, Stroke::new(1.5, ACC), StrokeKind::Outside);
        }
        if show_labels {
            p.text(c.s(Pos::new(n.pos.x, n.pos.y + 2.0)), Align2::CENTER_CENTER, &n.label, font(11.0, z, &semibold()), fade(c32(t.label), a));
            if !n.sublabel.is_empty() {
                p.text(c.s(Pos::new(n.pos.x, n.pos.y + size * 0.4)), Align2::CENTER_CENTER, &n.sublabel, font(9.0, z, &FontFamily::Monospace), fade(c32(t.sublabel), a));
            }
        }
        return;
    }

    let tile = c.xf.r(n.tile_rect());
    let rad = CornerRadius::same((6.0 * z).min(30.0) as u8);
    if lod_simple {
        p.rect(tile, rad, fill, Stroke::new(1.0, if selected { ACC } else { stroke }), StrokeKind::Inside);
        let gc = match n.issue {
            Some(s) => c32(t.severity(s)),
            None => glyph_c,
        };
        p.circle_filled(ctr, (5.0 * z).max(1.5), gc.gamma_multiply(0.8));
        return;
    }
    if n.count.is_some() {
        for (dx, dy) in [(8.0, -8.0), (4.0, -4.0)] {
            let r = tile.translate(vec2(dx * z, dy * z));
            p.rect(r, rad, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
        }
    }
    let dashed = matches!(n.origin, Origin::Inferred | Origin::External);
    p.rect_filled(tile, rad, fill);
    if dashed {
        let r = n.tile_rect();
        let pts: Vec<Pos2> = glyph::rounded_rect_pts(r.x, r.y, r.w, r.h, 6.0).into_iter().map(|(x, y)| c.s(Pos::new(x, y))).chain(std::iter::once(c.s(Pos::new(r.x + 6.0, r.y)))).collect();
        c.stroke_path(&pts, stroke, if n.origin == Origin::Inferred { 1.2 } else { 1.0 }, &[3.5, 2.5], false);
    } else {
        p.rect_stroke(tile, rad, Stroke::new(1.0, stroke), StrokeKind::Inside);
    }
    if isolated {
        p.rect_stroke(tile.expand(2.0), rad, Stroke::new(1.5, theme::ERR), StrokeKind::Outside);
    }

    // icon
    match &n.icon {
        IconRef::Glyph(role) => prims(c, &glyph::glyph(*role), n.pos, 28.0, glyph_c, 1.4),
        other => {
            let px = (28.0 * z * ppp).round() as u32;
            let doc = &app.doc;
            match app.icons.get(c.p.ctx(), doc, other, Color([glyph_c.r(), glyph_c.g(), glyph_c.b(), 255]), px) {
                Some(tex) => {
                    let s = tex.size_vec2();
                    let k = 24.0 * z / s.x.max(s.y);
                    p.image(tex.id(), ERect::from_center_size(ctr, s * k), ERect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(a));
                }
                None => {
                    let role = if let IconRef::Library(nm) = other { tm_diagram::library::role_for(nm) } else { n.role };
                    prims(c, &glyph::glyph(role), n.pos, 28.0, glyph_c, 1.4)
                }
            }
        }
    }

    if selected {
        p.rect_stroke(tile.expand(2.5), rad, Stroke::new(1.5, ACC), StrokeKind::Outside);
        for q in [tile.left_top(), tile.right_top(), tile.right_bottom(), tile.left_bottom()] {
            let q = q + (q - ctr).normalized() * 3.5;
            p.rect(ERect::from_center_size(q, vec2(5.0, 5.0)), 1.0, Color32::WHITE, Stroke::new(1.0, ACC), StrokeKind::Middle);
        }
    }

    if z >= 0.5 {
        if !n.badge.is_empty() {
            let r = ERect::from_min_size(c.s(Pos::new(n.pos.x + h - 12.0, n.pos.y - h - 5.0)), vec2(17.0 * z, 11.0 * z));
            p.rect(r, CornerRadius::same((2.0 * z) as u8), fade(c32(t.badge_fill), a), Stroke::new(1.5 * z.min(1.0), c32(t.canvas)), StrokeKind::Outside);
            p.text(r.center(), Align2::CENTER_CENTER, &n.badge, font(7.2, z, &FontFamily::Monospace), fade(c32(t.badge_text), a));
        }
        if let Some(cn) = n.count {
            let r = ERect::from_min_size(c.s(Pos::new(n.pos.x - h - 6.0, n.pos.y + h - 9.0)), vec2(22.0 * z, 13.0 * z));
            p.rect_filled(r, CornerRadius::same((6.5 * z) as u8), fade(c32(t.count_fill), a));
            p.text(r.center(), Align2::CENTER_CENTER, format!("×{cn}"), font(8.5, z, &semibold()), Color32::WHITE.gamma_multiply(a));
        }
        if let Some(sev) = n.issue {
            let s = c.s(Pos::new(n.pos.x - h, n.pos.y - h));
            p.circle(s, 6.2 * z, fade(c32(t.severity(sev)), a), Stroke::new(1.5 * z.min(1.0), c32(t.canvas)));
            p.text(s, Align2::CENTER_CENTER, "!", font(8.5, z, &semibold()), Color32::from_rgb(0x11, 0x11, 0x11));
        }
        if n.locked {
            p.text(c.s(Pos::new(n.pos.x + h + 1.0, n.pos.y + h - 1.0)), Align2::CENTER_CENTER, "🔒", FontId::proportional(qsize(8.0 * z)), fade(c32(t.lock), a));
        }
        if n.pinned {
            p.text(c.s(Pos::new(n.pos.x - h - 1.0, n.pos.y + h - 1.0)), Align2::CENTER_CENTER, "📌", FontId::proportional(qsize(7.5 * z)), fade(c32(t.lock), a));
        }
    }

    if show_labels {
        let editing = app.editing_label.as_ref().map(|e| e.0 == n.id).unwrap_or(false);
        let halo = c32(t.halo).gamma_multiply(0.72 * a);
        if !editing {
            let g = p.layout_no_wrap(n.label.clone(), font(LABEL_SIZE, z, &semibold()), label_c);
            let top = c.s(Pos::new(n.pos.x, n.pos.y + h + 4.0));
            let r = ERect::from_min_size(pos2(top.x - g.size().x / 2.0, top.y), g.size());
            p.rect_filled(r.expand2(vec2(2.0, 0.0)), 2.0, halo);
            p.galley(r.min, g, label_c);
        }
        if !n.sublabel.is_empty() && z >= 0.6 {
            let g = p.layout_no_wrap(n.sublabel.clone(), font(SUBLABEL_SIZE, z, &FontFamily::Monospace), fade(c32(t.sublabel), a));
            let top = c.s(Pos::new(n.pos.x, n.pos.y + h + 16.5));
            let r = ERect::from_min_size(pos2(top.x - g.size().x / 2.0, top.y), g.size());
            p.rect_filled(r.expand2(vec2(2.0, 0.0)), 2.0, halo);
            p.galley(r.min, g, Color32::WHITE);
        }
    }
}

fn prims(c: &Ctx, prims: &[Prim], center: Pos, size: f32, color: Color32, width: f32) {
    let k = size / 32.0;
    let w = (width * c.z).clamp(0.7, 4.0);
    for pr in prims {
        match pr {
            Prim::Poly { pts, closed, dashed } => {
                let mut v: Vec<Pos2> = pts.iter().map(|(x, y)| c.s(Pos::new(center.x + (x - 16.0) * k, center.y + (y - 16.0) * k))).collect();
                if *closed && !v.is_empty() {
                    v.push(v[0]);
                }
                if *dashed {
                    c.stroke_path(&v, color, w, &[3.0 * k, 2.0 * k], false);
                } else {
                    c.p.add(Shape::line(v, Stroke::new(w, color)));
                }
            }
            Prim::Dot { c: (x, y), r } => {
                c.p.circle_filled(c.s(Pos::new(center.x + (x - 16.0) * k, center.y + (y - 16.0) * k)), r * k * c.z, color);
            }
        }
    }
}

fn text_family(t: &TextBox, families: &HashSet<String>) -> FontFamily {
    match &t.font_family {
        Some(f) if families.contains(f) => FontFamily::Name(f.as_str().into()),
        _ => FontFamily::Proportional,
    }
}

fn draw_text(c: &Ctx, t: &TextBox, families: &HashSet<String>, selected: bool) {
    let p = c.p;
    let z = c.z;
    let r = text_rect(t);
    let sr = c.xf.r(r);
    let pad = if t.style == TextStyle::Plain { 0.0 } else { 12.0 };
    match t.style {
        TextStyle::Sticky => {
            p.rect(sr, 3.0 * z.min(1.0), c32(c.t.sticky_fill), Stroke::new(1.0, c32(c.t.sticky_stroke)), StrokeKind::Inside);
            p.rect_filled(ERect::from_min_size(sr.min, vec2(3.0 * z, sr.height())), 0.0, c32(c.t.sticky_bar));
        }
        TextStyle::Box => {
            p.rect(sr, 4.0 * z.min(1.0), c32(c.t.pill_fill), Stroke::new(1.0, c32(c.t.pill_stroke)), StrokeKind::Inside);
        }
        TextStyle::Plain => {}
    }
    if z < 0.3 {
        return;
    }
    let fam = text_family(t, families);
    for (i, line) in t.text.lines().enumerate() {
        let bold = i == 0 && t.style == TextStyle::Sticky;
        let f = if bold { font(t.font_size, z, &semibold()) } else { font(t.font_size, z, &fam) };
        let base = c.s(Pos::new(r.x + pad, r.y + pad * 0.6 + t.font_size * 1.1 + i as f32 * t.font_size * 1.45));
        p.text(base, Align2::LEFT_BOTTOM, line, f, c32(t.color));
    }
    if selected {
        p.rect_stroke(sr.expand(3.0), 3.0, Stroke::new(1.2, ACC), StrokeKind::Outside);
    }
}

// =============================================================== overlays

fn overlays(app: &mut App, ui: &mut egui::Ui, xf: &Xf, resp: &egui::Response) {
    let ctx = ui.ctx().clone();
    let z = xf.zoom;

    // ---- inline label editor
    if let Some((key, mut buf)) = app.editing_label.clone() {
        let (pos, width) = if let Some(b) = key.strip_prefix("boundary:") {
            match app.doc.view().boundaries.iter().find(|x| x.id == b) {
                Some(bd) => (xf.s(Pos::new(bd.rect.x + 4.0, bd.rect.y + 3.0)), 200.0),
                None => (Pos2::ZERO, 0.0),
            }
        } else if let Some(e) = key.strip_prefix("edge:") {
            match app.scene.edges.iter().find(|se| app.doc.edges[se.edge].id == e) {
                Some(se) => (xf.s(point_at(&se.flat, poly_len(&se.flat) / 2.0)) - vec2(60.0, 10.0), 120.0),
                None => (Pos2::ZERO, 0.0),
            }
        } else {
            match app.scene.index.get(&key) {
                Some(&i) => {
                    let n = &app.scene.nodes[i];
                    (xf.s(Pos::new(n.pos.x, n.pos.y + NODE_SIZE / 2.0 + 3.0)) - vec2(70.0, 0.0), 140.0)
                }
                None => (Pos2::ZERO, 0.0),
            }
        };
        if width == 0.0 {
            app.editing_label = None;
        } else {
            let mut done = None;
            egui::Area::new(egui::Id::new("label-editor")).fixed_pos(pos).order(egui::Order::Foreground).show(&ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut buf).desired_width(width).font(theme::bold(11.0)).horizontal_align(egui::Align::Center));
                if app.canvas.focus_editor {
                    r.request_focus();
                    app.canvas.focus_editor = false;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                } else if r.lost_focus() {
                    done = Some(true);
                }
            });
            match done {
                Some(true) => {
                    app.editing_label = None;
                    commit_label(app, &key, buf.trim().to_string());
                }
                Some(false) => app.editing_label = None,
                None => app.editing_label = Some((key, buf)),
            }
        }
    }

    // ---- text box editor
    if let Some((id, mut buf)) = app.editing_text.clone() {
        if let Some(t) = app.doc.view().texts.iter().find(|t| t.id == id).cloned() {
            let r = xf.r(text_rect(&t));
            let mut done = None;
            egui::Area::new(egui::Id::new("text-editor")).fixed_pos(r.min).order(egui::Order::Foreground).show(&ctx, |ui| {
                egui::Frame::new().fill(theme::BG2).stroke(Stroke::new(1.0, ACC)).inner_margin(4.0).show(ui, |ui| {
                    let te = egui::TextEdit::multiline(&mut buf).desired_width((t.width * z).max(160.0)).desired_rows(t.text.lines().count().max(2)).font(FontId::proportional(qsize(t.font_size * z.max(0.8))));
                    let rr = ui.add(te);
                    if app.canvas.focus_editor {
                        rr.request_focus();
                        app.canvas.focus_editor = false;
                    }
                    ui.label(egui::RichText::new("Ctrl+Enter to finish · Esc to cancel").size(9.0).color(theme::TX3));
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(false);
                    } else if ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command) || rr.lost_focus() {
                        done = Some(true);
                    }
                });
            });
            match done {
                Some(true) => {
                    app.editing_text = None;
                    if buf != t.text {
                        app.checkpoint();
                        if let Some(tm) = app.doc.view_mut().texts.iter_mut().find(|x| x.id == id) {
                            tm.text = buf;
                        }
                        app.touch();
                    }
                }
                Some(false) => app.editing_text = None,
                None => app.editing_text = Some((id, buf)),
            }
        } else {
            app.editing_text = None;
        }
    }

    // ---- hover card for edges (the mockup's "LINK · ONE END INFERRED" card)
    if app.canvas.drag.is_none() && app.editing_label.is_none() {
        if let Hit::Edge(eid) = app.canvas.hover.clone() {
            if let Some(pp) = resp.hover_pos() {
                edge_card(app, &ctx, &eid, pp + vec2(16.0, 16.0));
            }
        }
    }

    // ---- quick bar over the selection
    if app.canvas.drag.is_none() && !app.sel.nodes.is_empty() && app.editing_label.is_none() {
        let mut r: Option<Rect> = None;
        for id in &app.sel.nodes {
            if let Some(&i) = app.scene.index.get(id) {
                let b = app.scene.nodes[i].bounds();
                r = Some(r.map_or(b, |x| x.union(&b)));
            }
        }
        if let Some(r) = r {
            let anchor = xf.s(Pos::new(r.center().x, r.y + r.h));
            if app.canvas.screen.contains(anchor) {
                quick_bar(app, &ctx, anchor + vec2(0.0, 2.0));
            }
        }
    }

    // ---- context menu
    resp.context_menu(|ui| context_menu(app, ui));
}

fn commit_label(app: &mut App, key: &str, text: String) {
    if let Some(b) = key.strip_prefix("boundary:") {
        if app.doc.view().boundaries.iter().any(|x| x.id == b && x.title != text) {
            app.checkpoint();
            if let Some(bd) = app.doc.view_mut().boundaries.iter_mut().find(|x| x.id == b) {
                bd.title = text;
            }
            app.touch();
        }
    } else if let Some(e) = key.strip_prefix("edge:") {
        if app.doc.edge(e).map(|x| x.label != text).unwrap_or(false) {
            app.checkpoint();
            if let Some(ed) = app.doc.edge_mut(e) {
                ed.label = text;
            }
            app.touch();
        }
    } else if !text.is_empty() && app.doc.node(key).map(|x| x.label != text).unwrap_or(false) {
        app.checkpoint();
        if let Some(n) = app.doc.node_mut(key) {
            n.label = text;
        }
        app.touch();
    }
}

fn edge_card(app: &App, ctx: &egui::Context, eid: &str, at: Pos2) {
    let Some(e) = app.doc.edge(eid) else { return };
    let link = match &e.model_ref {
        Some(ObjectRef::Link(l)) => app.doc.model.link(l),
        _ => None,
    };
    let na = app.doc.node(&e.a).map(|n| n.label.clone()).unwrap_or_default();
    let nb = app.doc.node(&e.b).map(|n| n.label.clone()).unwrap_or_default();
    egui::Area::new(egui::Id::new("edge-card")).fixed_pos(at).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
        egui::Frame::new().fill(theme::BG2).stroke(Stroke::new(1.0, theme::LINE2)).corner_radius(4).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_max_width(300.0);
            let kind = match (e.kind, e.layer) {
                (EdgeKind::Session, _) => "SESSION",
                (EdgeKind::Tunnel, _) => "TUNNEL",
                (EdgeKind::Ha, _) => "HA LINK",
                _ => "LINK",
            };
            let origin = match e.origin {
                Origin::Inferred => if e.b_port == "?" || e.a_port == "?" { " · ONE END INFERRED" } else { " · INFERRED" },
                Origin::Manual => " · MANUAL",
                Origin::External => " · EXTERNAL",
                Origin::Parsed => "",
            };
            let head_c = if e.origin == Origin::Inferred { theme::INF } else { theme::TX2 };
            ui.label(egui::RichText::new(format!("{kind} · {}{origin}", e.layer.label().to_uppercase())).font(theme::bold(9.0)).color(head_c));
            let ap = if e.a_port.is_empty() { String::new() } else { format!(" {}", e.a_port) };
            let bp = if e.b_port.is_empty() { String::new() } else { format!(" {}", e.b_port) };
            ui.label(egui::RichText::new(format!("{na}{ap} ⇄ {nb}{bp}")).font(theme::mono(10.5)).color(theme::TX0));
            if let Some(l) = link {
                let mut parts = vec![];
                if let Some(a) = &l.a_address {
                    parts.push(format!("{a} ↔ {}", l.b_address.clone().unwrap_or("?".into())));
                }
                if let Some(v) = &l.vrf {
                    parts.push(format!("vrf {v}"));
                }
                if let Some(s) = l.speed_mbps {
                    parts.push(speed_label(s));
                }
                if !parts.is_empty() {
                    ui.label(egui::RichText::new(parts.join(" · ")).font(theme::mono(9.5)).color(theme::TX1));
                }
                for d in l.discovered_by.iter().take(2) {
                    ui.label(egui::RichText::new(format!("evidence {d:?}")).font(theme::mono(9.5)).color(theme::LINK));
                }
                for ev in l.evidence.iter().take(2) {
                    ui.label(egui::RichText::new(format!("{}:{} {}", ev.source, ev.line_start, ev.fact)).font(theme::mono(9.0)).color(theme::TX3));
                }
            } else if !e.label.is_empty() {
                ui.label(egui::RichText::new(&e.label).font(theme::mono(9.5)).color(theme::TX1));
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Confidence").size(9.5).color(theme::TX2));
                confidence_bars(ui, e.confidence);
                ui.label(egui::RichText::new(e.confidence.label()).size(9.5).color(theme::TX1));
            });
            if e.origin == Origin::Inferred {
                ui.label(egui::RichText::new("Not seen in any config or neighbour table on both ends.").size(9.0).color(theme::TX3));
            }
        });
    });
}

pub fn speed_label(mbps: u64) -> String {
    if mbps >= 1000 {
        format!("{}G", mbps / 1000)
    } else {
        format!("{mbps}M")
    }
}

pub fn confidence_bars(ui: &mut egui::Ui, c: Confidence) {
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 10.0), Sense::hover());
    let n = c.bars();
    let col = match n {
        0 | 1 => theme::ERR,
        2 => theme::WARN,
        _ => theme::OK,
    };
    for i in 0..3u8 {
        let b = ERect::from_min_size(pos2(r.left() + i as f32 * 9.0, r.center().y - 2.5), vec2(7.0, 5.0));
        ui.painter().rect_filled(b, 1.0, if i < n { col } else { theme::LINE2 });
    }
}

fn quick_bar(app: &mut App, ctx: &egui::Context, at: Pos2) {
    egui::Area::new(egui::Id::new("quick-bar")).fixed_pos(at).pivot(Align2::CENTER_TOP).order(egui::Order::Middle).show(ctx, |ui| {
        egui::Frame::new().fill(theme::BG2).stroke(Stroke::new(1.0, theme::LINE2)).corner_radius(4).inner_margin(egui::Margin::symmetric(4, 2)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                let small = |s: &str| egui::Button::new(egui::RichText::new(s).size(10.0).color(theme::TX1)).frame(false);
                let one_dev = app.sel.nodes.iter().next().and_then(|n| app.doc.node(n)).and_then(|n| n.device.clone());
                if ui.add_enabled(one_dev.is_some(), small("⊹ Trace")).on_hover_text("Trace a path from this device's first address").clicked() {
                    if let Some(d) = one_dev.and_then(|d| app.doc.model.device(&d).cloned()) {
                        if let Some(ip) = d.interfaces.iter().flat_map(|i| i.addresses.iter()).next().or(d.mgmt_ip.as_ref()) {
                            app.trace_form.src = ip.split('/').next().unwrap_or(ip).to_string();
                        }
                        app.run_trace();
                        app.analysis_tab = crate::app::AnalysisTab::PathTrace;
                    }
                }
                ui.separator();
                let n = app.sel.nodes.len();
                if ui.add_enabled(n >= 2, small("○ Group")).on_hover_text("Group selection (Ctrl+G)").clicked() {
                    app.group_selection();
                }
                ui.separator();
                let locked = app.sel.nodes.iter().all(|n| app.doc.view().nodes.get(n).map(|v| v.locked).unwrap_or(false));
                if ui.add(small(if locked { "🔓 Unlock" } else { "🔒 Lock" })).on_hover_text("Lock position (Ctrl+L)").clicked() {
                    app.set_lock(!locked);
                }
                ui.separator();
                if ui.add_enabled(n >= 2, small("⟲ Layout")).on_hover_text("Lay out the selection with the current algorithm").clicked() {
                    let alg = app.layout_alg;
                    app.apply_layout(alg, true);
                }
            });
        });
    });
}

fn context_menu(app: &mut App, ui: &mut egui::Ui) {
    ui.set_min_width(190.0);
    let world = app.canvas.cursor_world;
    let has_nodes = !app.sel.nodes.is_empty();
    let has_any = !app.sel.is_empty();
    if has_nodes && app.sel.nodes.len() == 1 {
        let id = app.sel.nodes.iter().next().unwrap().clone();
        if ui.button("Rename…").clicked() {
            if let Some(n) = app.doc.node(&id) {
                app.editing_label = Some((id.clone(), n.label.clone()));
                app.canvas.focus_editor = true;
            }
            ui.close();
        }
    }
    if app.sel.edges.len() == 1 && !has_nodes {
        let e = app.sel.edges.iter().next().unwrap().clone();
        ui.menu_button("Routing", |ui| {
            for r in Routing::ALL {
                if ui.button(r.label()).clicked() {
                    app.checkpoint();
                    let ev = app.doc.view_mut().edges.entry(e.clone()).or_default();
                    ev.routing = Some(r);
                    if r != Routing::Manual {
                        ev.waypoints.clear();
                    }
                    app.touch();
                    ui.close();
                }
            }
            if ui.button("Reset to view default").clicked() {
                app.checkpoint();
                app.doc.view_mut().edges.remove(&e);
                app.touch();
                ui.close();
            }
        });
        if ui.button("Edit label…").clicked() {
            let l = app.doc.edge(&e).map(|x| x.label.clone()).unwrap_or_default();
            app.editing_label = Some((format!("edge:{e}"), l));
            app.canvas.focus_editor = true;
            ui.close();
        }
    }
    if has_any {
        if ui.add(egui::Button::new("Duplicate").shortcut_text("Ctrl+D")).clicked() {
            app.duplicate();
            ui.close();
        }
        if ui.add(egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
            app.copy();
            ui.close();
        }
    }
    if app.clipboard.is_some() && ui.add(egui::Button::new("Paste here").shortcut_text("Ctrl+V")).clicked() {
        let first = app.clipboard.as_ref().and_then(|c| c.nodes.first().map(|n| n.1.pos).or(c.texts.first().map(|t| t.pos))).unwrap_or(world);
        app.paste(world - first);
        ui.close();
    }
    if has_nodes {
        ui.separator();
        if ui.add(egui::Button::new("Group").shortcut_text("Ctrl+G")).clicked() {
            app.group_selection();
            ui.close();
        }
        if ui.add(egui::Button::new("Ungroup").shortcut_text("Ctrl+Shift+G")).clicked() {
            app.ungroup_selection();
            ui.close();
        }
        if ui.add(egui::Button::new("Collapse / expand group").shortcut_text("C")).clicked() {
            app.toggle_collapse();
            ui.close();
        }
        if ui.add(egui::Button::new("Lock / unlock").shortcut_text("Ctrl+L")).clicked() {
            let locked = app.sel.nodes.iter().all(|n| app.doc.view().nodes.get(n).map(|v| v.locked).unwrap_or(false));
            app.set_lock(!locked);
            ui.close();
        }
        if ui.add(egui::Button::new("Pin (exclude from layout)").shortcut_text("P")).clicked() {
            app.toggle_pin();
            ui.close();
        }
        ui.menu_button("Layout selection", |ui| {
            for alg in tm_diagram::layout::Algorithm::ALL {
                if ui.button(alg.label()).clicked() {
                    app.apply_layout(alg, true);
                    ui.close();
                }
            }
        });
        ui.menu_button("Change icon", |ui| crate::panels::icon_picker(app, ui, true));
        ui.separator();
        if ui.button("What-if: fail selection").clicked() {
            app.run_whatif();
            app.show_bottom = true;
            ui.close();
        }
    }
    if app.sel.edges.iter().any(|e| app.doc.edge(e).map(|x| matches!(x.model_ref, Some(ObjectRef::Link(_)))).unwrap_or(false)) && !has_nodes && ui.button("What-if: fail link").clicked() {
        app.run_whatif();
        ui.close();
    }
    if has_any {
        ui.separator();
        if ui.add(egui::Button::new("Delete").shortcut_text("Del")).clicked() {
            app.delete_selection();
            ui.close();
        }
    } else {
        if ui.button("Add device here").clicked() {
            let icon = app.place_icon.clone();
            app.add_node(world, icon);
            ui.close();
        }
        if ui.button("Add text here").clicked() {
            app.add_text(world);
            app.canvas.focus_editor = true;
            ui.close();
        }
        if ui.button("Add boundary here").clicked() {
            app.add_boundary(Rect::new(world.x, world.y, 320.0, 200.0));
            ui.close();
        }
        ui.separator();
        if ui.add(egui::Button::new("Select all").shortcut_text("Ctrl+A")).clicked() {
            app.select_all();
            ui.close();
        }
        if ui.add(egui::Button::new("Fit to window").shortcut_text("F")).clicked() {
            app.canvas.fit_pending = true;
            ui.close();
        }
    }
}
