//! Side and bottom panels: explorer, layers, VRF context, saved views,
//! navigator, icon library, imports, inspector (+ evidence viewer), style,
//! arrange, notes, findings, unresolved, address plan, logs, diff, console,
//! path trace, what-if and reachability.

use crate::app::{AnalysisTab, App, BottomTab, LeftTab, RightTab, Tool};
use crate::backend::Served;
use crate::theme::{self, c32, ACC, BG0, BG1, BG2, BG3, ERR, INF, INFO, LINE, LINE2, OK, SEL_BG, TX0, TX1, TX2, TX3, WARN};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind};
use std::collections::BTreeMap;
use tm_diagram::doc::*;
use tm_diagram::layout::Algorithm;
use tm_diagram::style::Theme;
use tm_model::api::*;
use tm_model::*;

// ================================================================= helpers

fn section(ui: &mut egui::Ui, title: &str, meta: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::bold(9.5)).color(TX2));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(meta).size(9.5).color(TX3));
        });
    });
    ui.add_space(2.0);
}

fn tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, cur: &mut T, items: &[(T, String)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for (v, l) in items {
            let active = *cur == *v;
            let r = ui.add(egui::Label::new(RichText::new(l).size(11.0).color(if active { TX0 } else { TX2 })).sense(Sense::click()));
            if active {
                let y = r.rect.bottom() + 4.0;
                ui.painter().hline(r.rect.x_range(), y, Stroke::new(2.0, ACC));
            }
            if r.clicked() {
                *cur = *v;
            }
        }
    });
    let r = ui.available_rect_before_wrap();
    ui.add_space(5.0);
    ui.painter().hline(r.x_range(), r.top() + 4.0, Stroke::new(1.0, LINE));
}

pub enum Cell {
    T(String, Color32),
    M(String, Color32),
    Dot(String, Color32),
    Pill(String, Color32),
    Bars(Confidence),
}
fn t(s: impl Into<String>) -> Cell {
    Cell::T(s.into(), TX1)
}
fn m(s: impl Into<String>) -> Cell {
    Cell::M(s.into(), TX1)
}

/// Dense table row painted directly (fast, exact column widths, truncation).
fn row(ui: &mut egui::Ui, widths: &[f32], cells: Vec<Cell>, selected: bool, header: bool) -> egui::Response {
    let h = if header { 20.0 } else { 19.0 };
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if header { Sense::hover() } else { Sense::click() });
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 0.0, SEL_BG);
        p.vline(rect.left() + 1.0, rect.y_range(), Stroke::new(2.0, ACC));
    } else if resp.hovered() && !header {
        p.rect_filled(rect, 0.0, BG2);
    }
    if header {
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE));
    }
    let mut x = rect.left() + 6.0;
    let n = cells.len();
    for (i, c) in cells.into_iter().enumerate() {
        let cw = if i + 1 >= n || i >= widths.len() { (rect.right() - x - 4.0).max(10.0) } else { widths[i] };
        let cr = egui::Rect::from_min_size(pos2(x, rect.top()), vec2(cw - 6.0, h));
        let pc = p.with_clip_rect(cr.intersect(rect));
        let y = rect.center().y;
        let txt = |s: &str, f: FontId, c: Color32, x0: f32| {
            let g = pc.layout_no_wrap(s.to_string(), f, c);
            let gw = g.size().x;
            pc.galley(pos2(x0, y - g.size().y / 2.0), g.clone(), c);
            if x0 + gw > cr.right() {
                // fade out overflow with an ellipsis
                let er = egui::Rect::from_min_max(pos2(cr.right() - 12.0, rect.top()), pos2(cr.right(), rect.bottom()));
                pc.rect_filled(er, 0.0, if selected { SEL_BG } else { BG1 });
                pc.text(pos2(cr.right() - 10.0, y), Align2::LEFT_CENTER, "…", FontId::proportional(10.0), TX3);
            }
        };
        match c {
            Cell::T(s, col) => txt(&s, if header { theme::prop(10.0) } else { theme::prop(10.5) }, if header { TX2 } else { col }, x),
            Cell::M(s, col) => txt(&s, theme::mono(10.0), col, x),
            Cell::Dot(s, col) => {
                pc.circle_filled(pos2(x + 4.0, y), 3.5, col);
                txt(&s, theme::prop(10.5), TX1, x + 12.0);
            }
            Cell::Pill(s, col) => {
                let g = pc.layout_no_wrap(s, theme::prop(9.0), col);
                let r = egui::Rect::from_min_size(pos2(x, y - 7.0), vec2(g.size().x + 10.0, 14.0));
                pc.rect(r, 3.0, BG2, Stroke::new(1.0, LINE2), StrokeKind::Inside);
                pc.galley(pos2(x + 5.0, y - g.size().y / 2.0), g, col);
            }
            Cell::Bars(c) => {
                let n = c.bars();
                let col = match n {
                    0 | 1 => ERR,
                    2 => WARN,
                    _ => OK,
                };
                for i in 0..3u8 {
                    let b = egui::Rect::from_min_size(pos2(x + i as f32 * 9.0, y - 2.5), vec2(7.0, 5.0));
                    pc.rect_filled(b, 1.0, if i < n { col } else { LINE2 });
                }
            }
        }
        x += cw;
    }
    resp
}

fn sev_color(s: Severity) -> Color32 {
    match s {
        Severity::Error => ERR,
        Severity::Warn => WARN,
        Severity::Info => INFO,
    }
}
fn sev_label(s: Severity) -> &'static str {
    match s {
        Severity::Error => "Error",
        Severity::Warn => "Warn",
        Severity::Info => "Info",
    }
}

fn served_tag(ui: &mut egui::Ui, s: &Served) {
    if s.fixture {
        ui.label(RichText::new("FIXTURE").font(theme::bold(8.5)).color(theme::FIXTURE)).on_hover_text(format!("Produced by the temporary fixture backend ({}), not by real analysis.", s.by));
    } else {
        ui.label(RichText::new(&s.by).size(9.0).color(TX3));
    }
}

fn kv(ui: &mut egui::Ui, k: &str, v: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(96.0, 16.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, k, theme::prop(10.5), TX2);
        v(ui);
    });
}
fn mono_l(ui: &mut egui::Ui, s: impl Into<String>, c: Color32) {
    ui.label(RichText::new(s.into()).font(theme::mono(10.5)).color(c));
}
fn dim_l(ui: &mut egui::Ui, s: impl Into<String>) {
    ui.label(RichText::new(s.into()).font(theme::mono(9.5)).color(TX3));
}

// ===================================================================== left

pub fn left(app: &mut App, ui: &mut egui::Ui) {
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 0 }).show(ui, |ui| {
        let n_src = app.doc.model.sources.len();
        tabs(ui, &mut app.left_tab, &[(LeftTab::Model, "Model".into()), (LeftTab::Library, "Library".into()), (LeftTab::Imports, format!("Imports  {n_src}"))]);
        match app.left_tab {
            LeftTab::Model => left_model(app, ui),
            LeftTab::Library => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| library(app, ui));
            }
            LeftTab::Imports => imports(app, ui),
        }
    });
}

fn left_model(app: &mut App, ui: &mut egui::Ui) {
    let nav_h = 170.0;
    let avail = ui.available_height() - nav_h - 24.0;
    egui::ScrollArea::vertical().max_height(avail.max(120.0)).auto_shrink(false).show(ui, |ui| {
        explorer(app, ui);
        layers(app, ui);
        vrf_context(app, ui);
        saved_views(app, ui);
    });
    section(ui, "NAVIGATOR", &format!("{:.0}%", app.doc.view().camera.zoom * 100.0));
    navigator(app, ui, nav_h);
}

fn explorer(app: &mut App, ui: &mut egui::Ui) {
    section(ui, "EXPLORER", "");
    ui.add(egui::TextEdit::singleline(&mut app.explorer_filter).hint_text("filter…").desired_width(f32::INFINITY).font(theme::mono(10.0)));
    let filt = app.explorer_filter.to_lowercase();
    let model = &app.doc.model;
    // group nodes by site (manual nodes under "Diagram")
    let mut by_site: BTreeMap<String, Vec<(String, String, String, bool)>> = BTreeMap::new();
    let mut inferred = vec![];
    let mut external = vec![];
    let v = app.doc.view();
    for n in &app.doc.nodes {
        if !filt.is_empty() && !n.label.to_lowercase().contains(&filt) {
            continue;
        }
        let locked = v.nodes.get(&n.id).map(|x| x.locked).unwrap_or(false);
        let entry = (n.id.clone(), n.label.clone(), n.badge.clone(), locked);
        match n.origin {
            Origin::Inferred => inferred.push(entry),
            Origin::External => external.push(entry),
            _ => {
                let site = n.device.as_ref().and_then(|d| model.device(d)).and_then(|d| d.site.clone()).unwrap_or_else(|| "Diagram".into());
                by_site.entry(site).or_default().push(entry);
            }
        }
    }
    let net = if model.snapshot.network_name.is_empty() { app.doc.meta.title.clone() } else { model.snapshot.network_name.clone() };
    let issues = app.issues.clone();
    let mut clicked: Option<String> = None;
    let open_all = !filt.is_empty();
    let total = app.doc.nodes.len();
    egui::CollapsingHeader::new(RichText::new(format!("{net}")).size(11.0).color(TX0)).id_salt("exp-root").default_open(true).show(ui, |ui| {
        for (site, list) in &by_site {
            let name = model.sites.iter().find(|s| &s.id == site).map(|s| s.name.clone()).unwrap_or(site.clone());
            let worst = list.iter().filter_map(|e| issues.get(&e.0)).min().copied();
            let head = RichText::new(format!("{name}")).size(10.5).color(TX1);
            let id = egui::Id::new(("exp-site", site));
            let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, site == "dc1");
            if open_all {
                st.set_open(true);
            }
            st.show_header(ui, |ui| {
                ui.label(head);
                if let Some(s) = worst {
                    ui.label(RichText::new("●").size(8.0).color(sev_color(s)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(list.len().to_string()).size(9.5).color(TX3));
                });
            })
            .body(|ui| {
                for (id, label, badge, locked) in list {
                    if explorer_item(ui, app.sel.nodes.contains(id), label, badge, *locked, issues.get(id).copied()) {
                        clicked = Some(id.clone());
                    }
                }
            });
        }
        for (title, list, col) in [("Inferred", &inferred, INF), ("External / Cloud", &external, TX1)] {
            if list.is_empty() {
                continue;
            }
            let id = egui::Id::new(("exp-cat", title));
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
                .show_header(ui, |ui| {
                    ui.label(RichText::new(title).size(10.5).color(col));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(list.len().to_string()).size(9.5).color(TX3));
                    });
                })
                .body(|ui| {
                    for (id, label, badge, locked) in list.iter() {
                        if explorer_item(ui, app.sel.nodes.contains(id), label, badge, *locked, None) {
                            clicked = Some(id.clone());
                        }
                    }
                });
        }
        let nt = app.doc.view().texts.len();
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(RichText::new("Annotations").size(10.5).color(TX1));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(nt.to_string()).size(9.5).color(TX3));
            });
        });
        let _ = total;
    });
    if let Some(id) = clicked {
        app.sel.clear();
        app.sel.nodes.insert(id.clone());
        if let Some(d) = app.doc.node(&id).and_then(|n| n.device.clone()) {
            app.bottom_focus_device(&d);
        }
        if app.doc.view().nodes.contains_key(&id) {
            app.focus_on(&[id]);
        }
    }
}

fn explorer_item(ui: &mut egui::Ui, selected: bool, label: &str, badge: &str, locked: bool, issue: Option<Severity>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 2.0, SEL_BG);
    } else if resp.hovered() {
        p.rect_filled(rect, 2.0, BG2);
    }
    let x = rect.left() + 6.0;
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, "⊡", theme::prop(10.0), TX3);
    let r = p.text(pos2(x + 14.0, rect.center().y), Align2::LEFT_CENTER, label, theme::mono(10.5), if selected { TX0 } else { TX1 });
    if !badge.is_empty() {
        let br = egui::Rect::from_min_size(pos2(r.right() + 6.0, rect.center().y - 5.5), vec2(17.0, 11.0));
        p.rect_filled(br, 2.0, BG3);
        p.text(br.center(), Align2::CENTER_CENTER, badge, theme::mono(7.5), TX2);
    }
    if let Some(s) = issue {
        p.circle_filled(pos2(rect.right() - 22.0, rect.center().y), 3.0, sev_color(s));
    }
    if locked {
        p.text(pos2(rect.right() - 8.0, rect.center().y), Align2::CENTER_CENTER, "🔒", FontId::proportional(9.0), WARN);
    }
    resp.clicked()
}

fn layer_count(app: &App, l: Layer) -> usize {
    app.doc.edges.iter().filter(|e| e.layer == l).count()
}

fn layers(app: &mut App, ui: &mut egui::Ui) {
    section(ui, "LAYERS", &format!("view: {}", app.doc.view().name));
    let th = Theme::dark();
    let mut changed = false;
    for l in Layer::ALL {
        let st = app.doc.view().layer(l);
        let count = layer_count(app, l);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let p = ui.painter().clone();
        let y = rect.center().y;
        // eye
        let eye = egui::Rect::from_center_size(pos2(rect.left() + 9.0, y), vec2(16.0, 16.0));
        let er = ui.interact(eye, egui::Id::new(("eye", l as u8)), Sense::click());
        p.text(eye.center(), Align2::CENTER_CENTER, if st.visible { "👁" } else { "⊘" }, FontId::proportional(11.0), if st.visible { TX1 } else { TX3 });
        let lock = egui::Rect::from_center_size(pos2(rect.left() + 26.0, y), vec2(14.0, 16.0));
        let lr = ui.interact(lock, egui::Id::new(("lock", l as u8)), Sense::click());
        if st.locked || lr.hovered() {
            p.text(lock.center(), Align2::CENTER_CENTER, "🔒", FontId::proportional(9.0), if st.locked { WARN } else { TX3 });
        }
        // sample line
        let c = c32(th.layer_color(l));
        let x0 = rect.left() + 38.0;
        let sample = [pos2(x0, y), pos2(x0 + 22.0, y)];
        let dash: &[f32] = match l {
            Layer::L2 => &[4.0, 2.0],
            Layer::Igp => &[4.0, 3.0],
            Layer::Bgp => &[1.5, 3.0],
            Layer::OverlayIpsec => &[7.0, 3.0],
            Layer::OverlayVxlan => &[5.0, 3.0],
            Layer::Management => &[2.0, 2.0],
            _ => &[],
        };
        let w = if l == Layer::Lag { 3.5 } else { 1.5 };
        let col = if st.visible { c } else { c.gamma_multiply(0.35) };
        if dash.is_empty() {
            p.line_segment(sample, Stroke::new(w, col));
        } else {
            p.extend(egui::Shape::dashed_line(&sample, Stroke::new(w, col), dash[0], dash[1]));
        }
        p.text(pos2(x0 + 32.0, y), Align2::LEFT_CENTER, l.label(), theme::prop(10.5), if st.visible { TX1 } else { TX3 });
        p.text(pos2(rect.right() - 4.0, y), Align2::RIGHT_CENTER, count.to_string(), theme::prop(9.5), TX3);
        if er.clicked() {
            app.doc.view_mut().layers.insert(l, LayerState { visible: !st.visible, locked: st.locked });
            changed = true;
        }
        if lr.clicked() {
            app.doc.view_mut().layers.insert(l, LayerState { visible: st.visible, locked: !st.locked });
            changed = true;
        }
    }
    // pseudo layers
    for (o, label, col) in [(Overlay::Inferred, "Inferred objects", INF), (Overlay::PathTrace, "Path trace", c32(th.path)), (Overlay::Annotations, "Annotations", TX1)] {
        let on = app.doc.view().overlay(o);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
        let p = ui.painter();
        let y = rect.center().y;
        p.text(pos2(rect.left() + 9.0, y), Align2::CENTER_CENTER, if on { "👁" } else { "⊘" }, FontId::proportional(11.0), if on { TX1 } else { TX3 });
        let x0 = rect.left() + 38.0;
        p.extend(egui::Shape::dashed_line(&[pos2(x0, y), pos2(x0 + 22.0, y)], Stroke::new(1.5, if on { col } else { col.gamma_multiply(0.35) }), 4.0, 3.0));
        p.text(pos2(x0 + 32.0, y), Align2::LEFT_CENTER, label, theme::prop(10.5), if on { TX1 } else { TX3 });
        if resp.clicked() {
            app.doc.view_mut().overlays.insert(o, !on);
            changed = true;
        }
    }
    if changed {
        app.touch();
    }
}

fn vrf_context(app: &mut App, ui: &mut egui::Ui) {
    let vrfs: Vec<String> = app.doc.model.vrfs.iter().map(|v| v.name.clone()).collect();
    if vrfs.is_empty() {
        return;
    }
    section(ui, "VRF / ROUTING CONTEXT", if app.doc.view().vrf_filter.is_empty() { "all" } else { "filtered" });
    let palette = [Color32::from_rgb(0x3d, 0x8b, 0xfd), Color32::from_rgb(0xd2, 0x6a, 0xd8), TX2, WARN, OK, INF];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (i, v) in vrfs.iter().enumerate() {
            let on = app.doc.view().vrf_filter.contains(v);
            let c = palette[i % palette.len()];
            let txt = RichText::new(format!("● {v}")).size(10.0).color(if on { TX0 } else { TX1 });
            let b = egui::Button::new(txt).corner_radius(9).fill(if on { c.gamma_multiply(0.25) } else { BG2 }).stroke(Stroke::new(1.0, if on { c } else { LINE2 }));
            if ui.add(b).on_hover_text("Filter L3 / routing edges to this VRF (click again to clear)").clicked() {
                let f = &mut app.doc.view_mut().vrf_filter;
                if on {
                    f.retain(|x| x != v);
                } else {
                    f.push(v.clone());
                }
                app.touch();
            }
        }
    });
}

fn saved_views(app: &mut App, ui: &mut egui::Ui) {
    section(ui, "SAVED VIEWS", &app.doc.views.len().to_string());
    let mut act = None;
    for (i, v) in app.doc.views.iter().enumerate() {
        let active = i == app.doc.active_view;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 19.0), Sense::click());
        let p = ui.painter();
        if active {
            p.rect_filled(rect, 2.0, SEL_BG);
        } else if resp.hovered() {
            p.rect_filled(rect, 2.0, BG2);
        }
        p.rect_stroke(egui::Rect::from_center_size(pos2(rect.left() + 9.0, rect.center().y), vec2(8.0, 8.0)), 1.0, Stroke::new(1.0, if active { ACC } else { TX3 }), StrokeKind::Inside);
        p.text(pos2(rect.left() + 20.0, rect.center().y), Align2::LEFT_CENTER, &v.name, theme::prop(10.5), if active { TX0 } else { TX1 });
        p.text(pos2(rect.right() - 4.0, rect.center().y), Align2::RIGHT_CENTER, &v.layout_hint, theme::prop(9.5), TX3);
        if resp.clicked() {
            act = Some(i);
        }
    }
    if let Some(i) = act {
        app.set_active_view(i);
    }
}

fn navigator(app: &mut App, ui: &mut egui::Ui, h: f32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect(rect, 3.0, BG0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    app.ensure_scene();
    let Some(b) = app.scene.bounds(app.doc.view()) else { return };
    let b = b.expand(20.0);
    let k = (rect.width() / b.w).min(rect.height() / b.h);
    let off = rect.center() - vec2(b.center().x * k, b.center().y * k);
    let tx = |q: Pos| pos2(off.x + q.x * k, off.y + q.y * k);
    for bd in &app.doc.view().boundaries {
        let r = egui::Rect::from_min_max(tx(Pos::new(bd.rect.x, bd.rect.y)), tx(bd.rect.max()));
        p.rect(r, 1.0, c32(bd.color).gamma_multiply(0.06), Stroke::new(0.7, c32(bd.color).gamma_multiply(0.5)), StrokeKind::Inside);
    }
    for se in &app.scene.edges {
        let a = tx(app.scene.nodes[se.a].pos);
        let bb = tx(app.scene.nodes[se.b].pos);
        p.line_segment([a, bb], Stroke::new(0.6, c32(se.style.color).gamma_multiply(0.6)));
    }
    for n in &app.scene.nodes {
        let c = if app.sel.nodes.contains(&n.id) { ACC } else { TX2 };
        p.rect_filled(egui::Rect::from_center_size(tx(n.pos), vec2(3.0, 3.0)), 0.5, c);
    }
    // viewport
    let xf = crate::canvas::Xf::new(app.canvas.screen, app.doc.view().camera);
    let wv = xf.world_view(app.canvas.screen);
    let vr = egui::Rect::from_min_max(tx(Pos::new(wv.x, wv.y)), tx(wv.max()));
    p.rect(vr, 1.0, Color32::from_rgba_unmultiplied(0x3d, 0x8b, 0xfd, 18), Stroke::new(1.0, ACC), StrokeKind::Middle);
    if resp.clicked() || resp.dragged() {
        if let Some(pp) = resp.interact_pointer_pos() {
            let w = Pos::new((pp.x - off.x) / k, (pp.y - off.y) / k);
            app.doc.view_mut().camera.center = w;
        }
    }
}

// ---------------------------------------------------------------- library

pub fn icon_picker(app: &mut App, ui: &mut egui::Ui, apply_to_selection: bool) {
    let roles = [
        Role::Router, Role::WanEdge, Role::Core, Role::Spine, Role::Leaf, Role::Switch, Role::Access, Role::Firewall, Role::LoadBalancer, Role::WirelessController,
        Role::AccessPoint, Role::Server, Role::Host, Role::TerminalServer, Role::Internet, Role::CloudGateway, Role::ProviderEdge,
    ];
    let mut picked: Option<IconRef> = None;
    ui.label(RichText::new("Role glyphs (dense)").font(theme::bold(9.5)).color(TX2));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for r in roles {
            if icon_tile(app, ui, &IconRef::Glyph(r), r.label()).clicked() {
                picked = Some(IconRef::Glyph(r));
            }
        }
    });
    let mut cat = "";
    for ic in tm_diagram::library::ICONS {
        if ic.category != cat {
            cat = ic.category;
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Detailed · {cat}")).font(theme::bold(9.5)).color(TX2));
        }
    }
    let cats: Vec<&str> = {
        let mut v: Vec<&str> = tm_diagram::library::ICONS.iter().map(|i| i.category).collect();
        v.dedup();
        v.sort();
        v.dedup();
        v
    };
    let _ = cats;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for ic in tm_diagram::library::ICONS {
            let r = IconRef::Library(ic.name.to_string());
            if icon_tile(app, ui, &r, ic.name.trim_start_matches("mdi/")).clicked() {
                picked = Some(r);
            }
        }
    });
    let customs: Vec<(String, String)> = app.doc.icons.iter().map(|i| (i.id.clone(), i.name.clone())).collect();
    ui.add_space(4.0);
    ui.label(RichText::new(format!("Custom icons ({})", customs.len())).font(theme::bold(9.5)).color(TX2));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (id, name) in customs {
            let r = IconRef::Custom(id);
            if icon_tile(app, ui, &r, &name).clicked() {
                picked = Some(r);
            }
        }
        if ui.add(egui::Button::new(RichText::new("+ PNG/SVG").size(10.0)).min_size(vec2(64.0, 40.0))).on_hover_text("Import a custom icon; it is embedded in the .tmap").clicked() {
            crate::chrome::file_action(app, crate::app::FileAction::ImportIcon);
        }
    });
    if let Some(r) = picked {
        if apply_to_selection && !app.sel.nodes.is_empty() {
            app.apply_icon_to_selection(r.clone());
            ui.close();
        } else {
            app.place_icon = r;
            app.tool = Tool::Device;
        }
    }
}

fn icon_tile(app: &mut App, ui: &mut egui::Ui, icon: &IconRef, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
    let p = ui.painter().clone();
    let sel = app.place_icon == *icon && app.tool == Tool::Device;
    p.rect(rect, 4.0, if resp.hovered() { BG3 } else { BG2 }, Stroke::new(1.0, if sel { ACC } else { LINE2 }), StrokeKind::Inside);
    let c = rect.center();
    let col = Color32::from_rgb(0xd0, 0xdb, 0xe8);
    match icon {
        IconRef::Glyph(r) => {
            for pr in tm_diagram::glyph::glyph(*r) {
                match pr {
                    tm_diagram::glyph::Prim::Poly { pts, closed, .. } => {
                        let mut v: Vec<egui::Pos2> = pts.iter().map(|(x, y)| pos2(c.x + (x - 16.0) * 0.8, c.y + (y - 16.0) * 0.8)).collect();
                        if closed && !v.is_empty() {
                            v.push(v[0]);
                        }
                        p.add(egui::Shape::line(v, Stroke::new(1.2, col)));
                    }
                    tm_diagram::glyph::Prim::Dot { c: (x, y), r } => {
                        p.circle_filled(pos2(c.x + (x - 16.0) * 0.8, c.y + (y - 16.0) * 0.8), r * 0.8, col);
                    }
                }
            }
        }
        other => {
            let ppp = ui.ctx().pixels_per_point();
            if let Some(tex) = app.icons.get(ui.ctx(), &app.doc, other, Color([0xd0, 0xdb, 0xe8, 255]), (24.0 * ppp) as u32) {
                let s = tex.size_vec2();
                let k = 24.0 / s.x.max(s.y);
                p.image(tex.id(), egui::Rect::from_center_size(c, s * k), egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
    }
    resp.on_hover_text(tip)
}

fn library(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.label(RichText::new("Click an icon, then click the canvas to place a device. With devices selected, “Apply” changes their icon.").size(10.0).color(TX2));
    let n = app.sel.nodes.len();
    if ui.add_enabled(n > 0, egui::Button::new(format!("Apply current icon to {n} selected"))).clicked() {
        let i = app.place_icon.clone();
        app.apply_icon_to_selection(i);
    }
    ui.add_space(4.0);
    icon_picker(app, ui, false);
    ui.add_space(8.0);
    ui.label(RichText::new("Detailed icons: Material Design Icons (Apache-2.0). Glyphs: original Topology Mapper set.").size(9.0).color(TX3));
}

fn imports(app: &mut App, ui: &mut egui::Ui) {
    section(ui, "SOURCES", if app.doc.model.snapshot.is_fixture { "FIXTURE" } else { "" });
    if ui.button("⬆ Import configs…").clicked() {
        crate::chrome::file_action(app, crate::app::FileAction::Import);
    }
    if let Some(s) = &app.import_served {
        ui.horizontal(|ui| {
            ui.label(RichText::new("last import by").size(9.5).color(TX3));
            served_tag(ui, s);
            ui.label(RichText::new(&s.by).size(9.5).color(TX2));
        });
    }
    ui.add_space(4.0);
    let mut pick = None;
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for s in &app.doc.model.sources {
            let sel = app.evidence.as_ref().map(|e| e.0 == s.id).unwrap_or(false);
            let r = row(ui, &[150.0, 60.0], vec![m(s.path.clone()), Cell::T(format!("{:?}", s.kind).to_lowercase(), TX3), Cell::T(s.vendor.label().into(), TX2)], sel, false);
            if r.clicked() {
                pick = Some(s.id.clone());
            }
        }
    });
    if let Some(id) = pick {
        app.evidence = Some((id, 1, 1));
        app.right_tab = RightTab::Inspector;
    }
}

// ==================================================================== right

pub fn right(app: &mut App, ui: &mut egui::Ui) {
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 0 }).show(ui, |ui| {
        tabs(ui, &mut app.right_tab, &[(RightTab::Inspector, "Inspector".into()), (RightTab::Style, "Style".into()), (RightTab::Arrange, "Arrange".into()), (RightTab::Notes, "Notes".into())]);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match app.right_tab {
            RightTab::Inspector => inspector(app, ui),
            RightTab::Style => style_tab(app, ui),
            RightTab::Arrange => arrange_tab(app, ui),
            RightTab::Notes => notes_tab(app, ui),
        });
    });
}

fn inspector(app: &mut App, ui: &mut egui::Ui) {
    let sel = app.sel.clone();
    if sel.nodes.len() == 1 && sel.count() == 1 {
        let id = sel.nodes.iter().next().unwrap().clone();
        if let Some(dev) = app.doc.node(&id).and_then(|n| n.device.clone()).and_then(|d| app.doc.model.device(&d).cloned()) {
            device_inspector(app, ui, &id, &dev);
        } else if id.starts_with("group:") {
            group_inspector(app, ui, &id);
        } else {
            manual_node_inspector(app, ui, &id);
        }
    } else if sel.edges.len() == 1 && sel.count() == 1 {
        let id = sel.edges.iter().next().unwrap().clone();
        edge_inspector(app, ui, &id);
    } else if sel.texts.len() == 1 && sel.count() == 1 {
        let id = sel.texts.iter().next().unwrap().clone();
        text_inspector(app, ui, &id);
    } else if sel.boundaries.len() == 1 && sel.count() == 1 {
        let id = sel.boundaries.iter().next().unwrap().clone();
        boundary_inspector(app, ui, &id);
    } else if !sel.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{} objects selected", sel.count())).font(theme::bold(13.0)).color(TX0));
        ui.label(RichText::new(format!("{} devices · {} links · {} texts · {} boundaries", sel.nodes.len(), sel.edges.len(), sel.texts.len(), sel.boundaries.len())).size(10.5).color(TX2));
        ui.add_space(6.0);
        ui.label(RichText::new("Use Arrange to align, distribute or lay out the selection.").size(10.5).color(TX2));
    } else {
        document_inspector(app, ui);
    }
    if let Some((src, a, b)) = app.evidence.clone() {
        evidence_viewer(app, ui, &src, a, b);
    }
}

fn header_tile(ui: &mut egui::Ui, role: Role, title: &str, sub: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        let p = ui.painter();
        p.rect(r, 6.0, Color32::from_rgb(0x1e, 0x26, 0x31), Stroke::new(1.0, LINE2), StrokeKind::Inside);
        let c = r.center();
        for pr in tm_diagram::glyph::glyph(role) {
            match pr {
                tm_diagram::glyph::Prim::Poly { pts, closed, .. } => {
                    let mut v: Vec<egui::Pos2> = pts.iter().map(|(x, y)| pos2(c.x + (x - 16.0) * 0.95, c.y + (y - 16.0) * 0.95)).collect();
                    if closed && !v.is_empty() {
                        v.push(v[0]);
                    }
                    p.add(egui::Shape::line(v, Stroke::new(1.4, Color32::from_rgb(0xd0, 0xdb, 0xe8))));
                }
                tm_diagram::glyph::Prim::Dot { c: (x, y), r } => {
                    p.circle_filled(pos2(c.x + (x - 16.0) * 0.95, c.y + (y - 16.0) * 0.95), r, Color32::from_rgb(0xd0, 0xdb, 0xe8));
                }
            }
        }
        ui.vertical(|ui| {
            ui.label(RichText::new(title).font(theme::bold(15.0)).color(TX0));
            ui.label(RichText::new(sub).size(10.5).color(TX2));
        });
    });
}

fn chip(ui: &mut egui::Ui, s: &str, fg: Color32, bg: Color32) {
    egui::Frame::new().fill(bg).corner_radius(3).inner_margin(egui::Margin::symmetric(5, 1)).show(ui, |ui| {
        ui.label(RichText::new(s).size(9.5).color(fg));
    });
}

fn device_inspector(app: &mut App, ui: &mut egui::Ui, node_id: &str, d: &Device) {
    let vendor = d.vendor.label();
    header_tile(ui, d.role, &d.hostname, &format!("{vendor} {} · {} {}", d.model, os_name(&d.os), d.os_version));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        chip(ui, &d.role.label().to_uppercase(), Color32::from_rgb(0xcf, 0xe2, 0xff), Color32::from_rgb(0x1f, 0x33, 0x52));
        if let Some(s) = &d.site {
            let name = app.doc.model.sites.iter().find(|x| &x.id == s).map(|x| x.name.clone()).unwrap_or(s.clone());
            chip(ui, &name, TX1, BG3);
        }
        if d.parse.lines_total > 0 {
            chip(ui, &format!("parsed {}/{}", d.parse.lines_parsed, d.parse.lines_total), OK, Color32::from_rgb(0x17, 0x2e, 0x22));
        }
        match d.origin {
            Origin::Inferred => chip(ui, "inferred", INF, Color32::from_rgb(0x33, 0x26, 0x14)),
            Origin::External => chip(ui, "external", TX1, BG3),
            _ => {}
        }
        if app.doc.view().nodes.get(node_id).map(|v| v.pinned).unwrap_or(false) {
            chip(ui, "📌 pinned", WARN, Color32::from_rgb(0x33, 0x2a, 0x14));
        }
        if app.doc.view().nodes.get(node_id).map(|v| v.locked).unwrap_or(false) {
            chip(ui, "🔒 locked", WARN, Color32::from_rgb(0x33, 0x2a, 0x14));
        }
    });
    ui.add_space(6.0);
    if !d.loopbacks.is_empty() || d.router_id.is_some() {
        kv(ui, "Loopback / RID", |ui| mono_l(ui, d.loopbacks.first().cloned().or(d.router_id.clone()).unwrap_or_default(), TX0));
    }
    if let Some(mg) = &d.mgmt_ip {
        let mvrf = d.interfaces.iter().find(|i| i.kind == InterfaceKind::Management).and_then(|i| i.vrf.clone());
        kv(ui, "Mgmt", |ui| {
            mono_l(ui, mg, TX0);
            if let Some(v) = mvrf {
                dim_l(ui, format!("vrf {v}"));
            }
        });
    }
    if let Some(asn) = d.asn {
        let groups = app.doc.model.sessions.iter().filter(|s| s.a.device == d.id || s.b.device == d.id).filter(|s| s.protocol == Protocol::Bgp).count();
        kv(ui, "Local AS", |ui| {
            mono_l(ui, asn.to_string(), TX0);
            dim_l(ui, format!("· {} VRFs · {} BGP sessions", d.vrfs.len(), groups));
        });
    }
    if let Some(s) = d.sources.first() {
        let path = app.doc.model.source(s).map(|x| x.path.clone()).unwrap_or(s.clone());
        let sha = app.doc.model.source(s).map(|x| x.sha256.chars().take(6).collect::<String>()).unwrap_or_default();
        kv(ui, "Source", |ui| {
            if ui.add(egui::Label::new(RichText::new(&path).font(theme::mono(10.5)).color(theme::LINK)).sense(Sense::click())).clicked() {
                app.evidence = Some((s.clone(), 1, 1));
            }
            if !sha.is_empty() {
                dim_l(ui, format!("sha {sha}"));
            }
        });
        if d.sources.len() > 1 {
            kv(ui, "Also from", |ui| mono_l(ui, d.sources[1..].iter().map(|s| app.doc.model.source(s).map(|x| x.path.clone()).unwrap_or(s.clone())).collect::<Vec<_>>().join(" · "), TX1));
        }
    }
    kv(ui, "Confidence", |ui| {
        crate::canvas::confidence_bars(ui, d.confidence);
        ui.label(RichText::new(d.confidence.label()).size(10.5).color(TX0));
        let inf = app.doc.model.links.iter().filter(|l| (l.a.device == d.id || l.b.device == d.id) && l.origin == Origin::Inferred).count();
        if inf > 0 {
            dim_l(ui, format!("· {inf} links inferred"));
        }
    });
    for (k, v) in d.attributes.iter().take(6) {
        kv(ui, k, |ui| mono_l(ui, v, TX1));
    }

    // interfaces
    let used: Vec<&Interface> = d.interfaces.iter().collect();
    section(ui, "INTERFACES", &format!("{} of {}", used.len().min(40), d.interfaces.len()));
    let w = [92.0, 104.0, 64.0];
    row(ui, &w, vec![t("Interface"), t("Address"), t("VRF"), t("Peer")], false, true);
    let sel_edges: Vec<String> = app.sel.edges.iter().cloned().collect();
    let _ = sel_edges;
    for i in used.iter().take(40) {
        let up = i.admin_up && i.oper_up.unwrap_or(true);
        let col = if !i.admin_up { ERR } else if up { OK } else { WARN };
        let peer = i.peer.as_ref().map(|p| format!("{} {}", p.device, p.interface)).unwrap_or_else(|| if i.description.is_empty() { "—".into() } else { i.description.clone() });
        let pcol = if i.peer_via.is_empty() && i.peer.is_some() { INF } else { TX1 };
        let vrf = i.vrf.clone().unwrap_or("default".into());
        let r = row(
            ui,
            &w,
            vec![Cell::M(i.name.clone(), TX0), Cell::Dot(i.addresses.first().cloned().unwrap_or("—".into()), col), Cell::T(vrf, if i.vrf.is_some() { theme::LINK } else { TX2 }), Cell::M(peer, pcol)],
            false,
            false,
        );
        if r.clicked() {
            if let Some(e) = i.evidence.first() {
                app.evidence = Some((e.source.clone(), e.line_start, e.line_end));
            }
        }
    }

    // BGP neighbours
    let sessions: Vec<&RoutingSession> = app.doc.model.sessions.iter().filter(|s| s.protocol == Protocol::Bgp && (s.a.device == d.id || s.b.device == d.id)).collect();
    if !sessions.is_empty() {
        section(ui, "BGP NEIGHBORS", &format!("{} configured", sessions.len()));
        let w = [92.0, 48.0, 56.0, 92.0];
        row(ui, &w, vec![t("Neighbor"), t("AS"), t("VRF"), t("Resolves to"), t("Policy")], false, true);
        for s in sessions {
            let (me, other) = if s.a.device == d.id { (&s.a, &s.b) } else { (&s.b, &s.a) };
            let other_dev = app.doc.model.device(&other.device);
            let inferred = other_dev.map(|x| x.origin == Origin::Inferred).unwrap_or(true);
            let r = row(
                ui,
                &w,
                vec![
                    Cell::M(other.address.clone().unwrap_or("?".into()), TX0),
                    m(other.asn.map(|a| a.to_string()).unwrap_or_default()),
                    t(me.vrf.clone().unwrap_or("default".into())),
                    Cell::M(format!("{}{}", other_dev.map(|x| x.hostname.clone()).unwrap_or(other.device.clone()), if inferred { " ?" } else { "" }), if inferred { INF } else { TX1 }),
                    m(me.policies.join(", ")),
                ],
                false,
                false,
            );
            if r.clicked() {
                if let Some(e) = s.evidence.first() {
                    app.evidence = Some((e.source.clone(), e.line_start, e.line_end));
                }
            }
        }
    }

    // unresolved
    let unresolved: Vec<Unresolved> = app.doc.model.unresolved.iter().filter(|u| u.device.as_deref() == Some(d.id.as_str())).cloned().collect();
    if !unresolved.is_empty() {
        section(ui, "UNRESOLVED ON THIS DEVICE", &unresolved.len().to_string());
        for u in unresolved {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("?").font(theme::bold(11.0)).color(WARN));
                ui.label(RichText::new(&u.message).size(10.5).color(TX1));
                for a in &u.actions {
                    if ui.add(egui::Label::new(RichText::new(a).size(10.5).color(theme::LINK)).sense(Sense::click())).clicked() {
                        if a.to_lowercase().contains("attach") {
                            crate::chrome::file_action(app, crate::app::FileAction::Import);
                        } else if let Some(e) = u.evidence.first() {
                            app.evidence = Some((e.source.clone(), e.line_start, e.line_end));
                        }
                    }
                }
            });
        }
    }

    // change vs previous snapshot
    if let Some((s, Ok(diff))) = &app.diff {
        let changes: Vec<&DiffChange> = diff.changed.iter().filter(|c| matches!(&c.object, Some(ObjectRef::Device(x)) if x == &d.id)).collect();
        if !changes.is_empty() {
            let fixture = s.fixture;
            section(ui, "CHANGE VS PREVIOUS SNAPSHOT", if fixture { "FIXTURE" } else { "" });
            for c in changes {
                for l in &c.lines {
                    let col = if l.starts_with('+') { OK } else if l.starts_with('-') { ERR } else { TX2 };
                    mono_l(ui, l, col);
                }
            }
        }
    }
}

fn os_name(os: &str) -> String {
    match os {
        "junos" => "Junos OS".into(),
        "ios-xe" => "IOS-XE".into(),
        "nx-os" => "NX-OS".into(),
        "eos" => "EOS".into(),
        "pan-os" => "PAN-OS".into(),
        "fortios" => "FortiOS".into(),
        x => x.to_string(),
    }
}

fn evidence_viewer(app: &mut App, ui: &mut egui::Ui, src: &str, a: u32, b: u32) {
    let Some(s) = app.doc.model.source(src).cloned() else { return };
    section(ui, "EVIDENCE", if app.doc.model.snapshot.is_fixture { "FIXTURE source" } else { "" });
    ui.horizontal(|ui| {
        mono_l(ui, &s.path, TX1);
        dim_l(ui, if a > 1 { format!("lines {a}–{b}") } else { String::new() });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new("close").size(9.5).color(TX3)).frame(false)).clicked() {
                app.evidence = None;
            }
        });
    });
    let Some(text) = &s.text else {
        dim_l(ui, "source text not embedded by the backend");
        return;
    };
    let lines: Vec<&str> = text.lines().collect();
    let (from, to) = if a > 1 { ((a as usize).saturating_sub(4).max(1), ((b as usize) + 6).min(lines.len())) } else { (1, lines.len().min(30)) };
    // facts on these lines, for the right-hand annotations
    let mut notes: BTreeMap<u32, String> = BTreeMap::new();
    for d in &app.doc.model.devices {
        for e in d.evidence.iter().chain(d.interfaces.iter().flat_map(|i| i.evidence.iter())) {
            if e.source == s.id && !e.fact.is_empty() {
                notes.entry(e.line_start).or_insert(e.fact.clone());
            }
        }
    }
    for se in &app.doc.model.sessions {
        for e in &se.evidence {
            if e.source == s.id && !e.fact.is_empty() {
                notes.entry(e.line_start).or_insert(e.fact.clone());
            }
        }
    }
    egui::Frame::new().fill(BG0).stroke(Stroke::new(1.0, LINE)).corner_radius(3).inner_margin(egui::Margin::symmetric(0, 4)).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("evidence-scroll").max_height(260.0).show(ui, |ui| {
            for n in from..=to.max(from) {
                let Some(l) = lines.get(n - 1) else { break };
                let hl = (n as u32) >= a && (n as u32) <= b && a > 1;
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 15.0), Sense::hover());
                let p = ui.painter();
                if hl {
                    p.rect_filled(rect, 0.0, Color32::from_rgb(0x1a, 0x2a, 0x44));
                    p.vline(rect.left() + 1.0, rect.y_range(), Stroke::new(2.0, ACC));
                }
                p.text(pos2(rect.left() + 30.0, rect.center().y), Align2::RIGHT_CENTER, n.to_string(), theme::mono(9.5), TX3);
                let redacted = s.redacted_lines.contains(&(n as u32));
                let col = if redacted { TX3 } else { syntax_color(l) };
                p.text(pos2(rect.left() + 40.0, rect.center().y), Align2::LEFT_CENTER, *l, theme::mono(10.0), col);
                if let Some(f) = notes.get(&(n as u32)) {
                    p.text(pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, f, theme::mono(9.0), theme::LINK);
                }
            }
        });
    });
}

fn syntax_color(l: &str) -> Color32 {
    let tl = l.trim_start();
    if tl.starts_with('#') || tl.starts_with('!') || tl.starts_with("/*") {
        TX3
    } else if tl.starts_with("interface") || tl.starts_with("router") || tl.starts_with("vrf") || tl.ends_with('{') || tl.starts_with("set ") {
        Color32::from_rgb(0xd2, 0x9b, 0xff)
    } else if tl.contains("neighbor") || tl.contains("peer-as") || tl.contains("remote-as") {
        Color32::from_rgb(0x7f, 0xd1, 0xc3)
    } else {
        TX1
    }
}

fn manual_node_inspector(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let Some(n) = app.doc.node(id).cloned() else { return };
    header_tile(ui, n.role, &n.label, if n.origin == Origin::Manual { "Manual device (not from an import)" } else { "Diagram node" });
    ui.add_space(6.0);
    let mut nn = n.clone();
    let mut changed = false;
    egui::Grid::new("manual-node").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label(RichText::new("Label").size(10.5).color(TX2));
        changed |= ui.add(egui::TextEdit::singleline(&mut nn.label).desired_width(220.0)).lost_focus();
        ui.end_row();
        ui.label(RichText::new("Sublabel").size(10.5).color(TX2));
        let mut sub = nn.sublabel.clone().unwrap_or_default();
        if ui.add(egui::TextEdit::singleline(&mut sub).desired_width(220.0).hint_text("e.g. mgmt IP or model")).lost_focus() {
            nn.sublabel = if sub.is_empty() { None } else { Some(sub) };
            changed = true;
        }
        ui.end_row();
        ui.label(RichText::new("Role").size(10.5).color(TX2));
        egui::ComboBox::from_id_salt("role").selected_text(nn.role.label()).show_ui(ui, |ui| {
            for r in Role::ALL {
                if ui.selectable_label(nn.role == r, r.label()).clicked() {
                    nn.role = r;
                    if let IconRef::Glyph(_) = nn.icon {
                        nn.icon = IconRef::Glyph(r);
                    }
                    changed = true;
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("OS badge").size(10.5).color(TX2));
        let mut b = nn.badge.clone();
        if ui.add(egui::TextEdit::singleline(&mut b).desired_width(40.0).char_limit(2)).changed() {
            nn.badge = b.to_uppercase();
            changed = true;
        }
        ui.end_row();
    });
    section(ui, "PROPERTIES", "free key / value");
    let mut remove = None;
    for (k, v) in nn.props.clone() {
        ui.horizontal(|ui| {
            ui.add_sized(vec2(90.0, 16.0), egui::Label::new(RichText::new(&k).size(10.5).color(TX2)));
            let mut vv = v.clone();
            if ui.add(egui::TextEdit::singleline(&mut vv).desired_width(170.0).font(theme::mono(10.5))).lost_focus() && vv != v {
                nn.props.insert(k.clone(), vv);
                changed = true;
            }
            if ui.small_button("×").clicked() {
                remove = Some(k.clone());
            }
        });
    }
    if let Some(k) = remove {
        nn.props.remove(&k);
        changed = true;
    }
    ui.horizontal(|ui| {
        for k in ["mgmt_ip", "model", "serial", "location"] {
            if !nn.props.contains_key(k) && ui.small_button(format!("+ {k}")).clicked() {
                nn.props.insert(k.into(), String::new());
                changed = true;
            }
        }
    });
    if changed && nn != n {
        app.checkpoint();
        if let Some(x) = app.doc.node_mut(id) {
            *x = nn;
        }
        app.touch();
    }
}

fn group_inspector(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let gid = id.trim_start_matches("group:").to_string();
    let Some(g) = app.doc.view().groups.iter().find(|g| g.id == gid).cloned() else { return };
    header_tile(ui, Role::Group, &g.name, &format!("Collapsed group · {} members", g.members.len()));
    let mut name = g.name.clone();
    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(220.0)).lost_focus() && name != g.name {
        app.checkpoint();
        if let Some(x) = app.doc.view_mut().groups.iter_mut().find(|x| x.id == gid) {
            x.name = name;
        }
        app.touch();
    }
    if ui.button("Expand group (C)").clicked() {
        app.toggle_collapse();
    }
    section(ui, "MEMBERS", "");
    for m in &g.members {
        let l = app.doc.node(m).map(|n| n.label.clone()).unwrap_or(m.clone());
        mono_l(ui, l, TX1);
    }
}

fn edge_inspector(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let Some(e) = app.doc.edge(id).cloned() else { return };
    let na = app.doc.node(&e.a).map(|n| n.label.clone()).unwrap_or_default();
    let nb = app.doc.node(&e.b).map(|n| n.label.clone()).unwrap_or_default();
    ui.add_space(6.0);
    ui.label(RichText::new(format!("{na} ⇄ {nb}")).font(theme::bold(14.0)).color(TX0));
    ui.label(RichText::new(format!("{:?} · {} · {:?}", e.kind, e.layer.label(), e.origin)).size(10.5).color(TX2));
    let mut ne = e.clone();
    let mut changed = false;
    ui.add_space(6.0);
    egui::Grid::new("edge-grid").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label(RichText::new(format!("{na} port")).size(10.5).color(TX2));
        changed |= ui.add(egui::TextEdit::singleline(&mut ne.a_port).desired_width(160.0).font(theme::mono(10.5))).lost_focus();
        ui.end_row();
        ui.label(RichText::new(format!("{nb} port")).size(10.5).color(TX2));
        changed |= ui.add(egui::TextEdit::singleline(&mut ne.b_port).desired_width(160.0).font(theme::mono(10.5))).lost_focus();
        ui.end_row();
        ui.label(RichText::new("Label").size(10.5).color(TX2));
        changed |= ui.add(egui::TextEdit::singleline(&mut ne.label).desired_width(160.0).font(theme::mono(10.5))).lost_focus();
        ui.end_row();
        ui.label(RichText::new("Layer").size(10.5).color(TX2));
        egui::ComboBox::from_id_salt("edge-layer").selected_text(ne.layer.label()).show_ui(ui, |ui| {
            for l in Layer::ALL {
                if ui.selectable_label(ne.layer == l, l.label()).clicked() {
                    ne.layer = l;
                    changed = true;
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("Kind").size(10.5).color(TX2));
        egui::ComboBox::from_id_salt("edge-kind").selected_text(format!("{:?}", ne.kind)).show_ui(ui, |ui| {
            for k in [EdgeKind::Link, EdgeKind::Ha, EdgeKind::Session, EdgeKind::Tunnel] {
                if ui.selectable_label(ne.kind == k, format!("{k:?}")).clicked() {
                    ne.kind = k;
                    changed = true;
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("Speed").size(10.5).color(TX2));
        egui::ComboBox::from_id_salt("edge-speed").selected_text(ne.speed_mbps.map(crate::canvas::speed_label).unwrap_or("—".into())).show_ui(ui, |ui| {
            for s in [None, Some(100), Some(1000), Some(10_000), Some(25_000), Some(40_000), Some(100_000), Some(400_000)] {
                if ui.selectable_label(ne.speed_mbps == s, s.map(crate::canvas::speed_label).unwrap_or("—".into())).clicked() {
                    ne.speed_mbps = s;
                    changed = true;
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("LAG members").size(10.5).color(TX2));
        changed |= ui.add(egui::DragValue::new(&mut ne.members).range(0..=16)).changed();
        ui.end_row();
        ui.label(RichText::new("Confidence").size(10.5).color(TX2));
        ui.horizontal(|ui| {
            crate::canvas::confidence_bars(ui, e.confidence);
            ui.label(RichText::new(e.confidence.label()).size(10.5));
        });
        ui.end_row();
        ui.label(RichText::new("Warning").size(10.5).color(TX2));
        changed |= ui.checkbox(&mut ne.warn, "mark link").changed();
        ui.end_row();
    });
    if changed && ne != e {
        app.checkpoint();
        if let Some(x) = app.doc.edge_mut(id) {
            *x = ne;
        }
        app.touch();
    }
    if let Some(ObjectRef::Link(l)) = &e.model_ref {
        if let Some(link) = app.doc.model.link(l).cloned() {
            section(ui, "MODEL LINK", &format!("{:?}", link.origin).to_lowercase());
            kv(ui, "A side", |ui| mono_l(ui, format!("{} {} {}", link.a.device, link.a.interface, link.a_address.clone().unwrap_or_default()), TX0));
            kv(ui, "B side", |ui| mono_l(ui, format!("{} {} {}", link.b.device, link.b.interface, link.b_address.clone().unwrap_or_default()), TX0));
            if let Some(v) = &link.vrf {
                kv(ui, "VRF", |ui| mono_l(ui, v, TX1));
            }
            if link.mtu.0.is_some() || link.mtu.1.is_some() {
                let mm = link.mtu.0 != link.mtu.1;
                kv(ui, "MTU", |ui| mono_l(ui, format!("{} / {}", link.mtu.0.map(|x| x.to_string()).unwrap_or("?".into()), link.mtu.1.map(|x| x.to_string()).unwrap_or("?".into())), if mm { WARN } else { TX1 }));
            }
            kv(ui, "Discovered by", |ui| mono_l(ui, link.discovered_by.iter().map(|d| format!("{d:?}")).collect::<Vec<_>>().join(", "), TX1));
            for ev in &link.evidence {
                if ui.add(egui::Label::new(RichText::new(format!("{}:{}  {}", ev.source, ev.line_start, ev.fact)).font(theme::mono(10.0)).color(theme::LINK)).sense(Sense::click())).clicked() {
                    app.evidence = Some((ev.source.clone(), ev.line_start, ev.line_end));
                }
            }
        }
    }
    let ev = app.doc.view().edges.get(id).cloned().unwrap_or_default();
    section(ui, "ROUTING", "this view");
    ui.horizontal(|ui| {
        for r in Routing::ALL {
            if ui.selectable_label(ev.routing == Some(r), r.label()).clicked() {
                app.checkpoint();
                let x = app.doc.view_mut().edges.entry(id.to_string()).or_default();
                x.routing = Some(r);
                if r != Routing::Manual {
                    x.waypoints.clear();
                }
                app.touch();
            }
        }
        if ui.selectable_label(ev.routing.is_none(), "Default").clicked() {
            app.checkpoint();
            app.doc.view_mut().edges.remove(id);
            app.touch();
        }
    });
    ui.label(RichText::new("Drag the handles on the canvas to bend the link; double-click a waypoint to remove it.").size(9.5).color(TX3));
}

fn text_inspector(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let Some(t) = app.doc.view().texts.iter().find(|x| x.id == id).cloned() else { return };
    ui.add_space(6.0);
    ui.label(RichText::new("Text box").font(theme::bold(14.0)).color(TX0));
    let mut nt = t.clone();
    let mut changed = false;
    changed |= ui.add(egui::TextEdit::multiline(&mut nt.text).desired_width(f32::INFINITY).desired_rows(4)).lost_focus();
    egui::Grid::new("text-grid").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label(RichText::new("Style").size(10.5).color(TX2));
        ui.horizontal(|ui| {
            for (s, l) in [(TextStyle::Plain, "Plain"), (TextStyle::Sticky, "Sticky note"), (TextStyle::Box, "Box")] {
                if ui.selectable_label(nt.style == s, l).clicked() {
                    nt.style = s;
                    changed = true;
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("Font").size(10.5).color(TX2));
        let cur = nt.font_family.clone().unwrap_or("Inter (default)".into());
        let fams = app.font_list().cloned();
        egui::ComboBox::from_id_salt("font-family").selected_text(cur).height(320.0).show_ui(ui, |ui| {
            if ui.selectable_label(nt.font_family.is_none(), "Inter (default)").clicked() {
                nt.font_family = None;
                changed = true;
            }
            match &fams {
                Some(list) => {
                    for f in list {
                        if ui.selectable_label(nt.font_family.as_deref() == Some(f.as_str()), f).clicked() {
                            nt.font_family = Some(f.clone());
                            changed = true;
                        }
                    }
                }
                None => {
                    ui.label("loading system fonts…");
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("Size").size(10.5).color(TX2));
        changed |= ui.add(egui::Slider::new(&mut nt.font_size, 7.0..=48.0).step_by(0.5)).changed();
        ui.end_row();
        ui.label(RichText::new("Wrap width").size(10.5).color(TX2));
        changed |= ui.add(egui::Slider::new(&mut nt.width, 0.0..=800.0).step_by(8.0)).changed();
        ui.end_row();
        ui.label(RichText::new("Colour").size(10.5).color(TX2));
        let mut rgba = [nt.color.0[0], nt.color.0[1], nt.color.0[2]];
        if ui.color_edit_button_srgb(&mut rgba).changed() {
            nt.color = Color([rgba[0], rgba[1], rgba[2], 255]);
            changed = true;
        }
        ui.end_row();
    });
    if changed && nt != t {
        if let Some(f) = &nt.font_family {
            let ctx = ui.ctx().clone();
            app.request_font(&ctx, f);
        }
        app.checkpoint();
        if let Some(x) = app.doc.view_mut().texts.iter_mut().find(|x| x.id == id) {
            *x = nt;
        }
        app.touch();
    }
}

fn boundary_inspector(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let Some(b) = app.doc.view().boundaries.iter().find(|x| x.id == id).cloned() else { return };
    ui.add_space(6.0);
    ui.label(RichText::new(&b.title).font(theme::bold(14.0)).color(c32(b.color)));
    let inside = app.scene.nodes.iter().filter(|n| b.rect.contains(n.pos)).count();
    ui.label(RichText::new(format!("Boundary · {inside} devices inside")).size(10.5).color(TX2));
    let mut nb = b.clone();
    let mut changed = false;
    egui::Grid::new("b-grid").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label(RichText::new("Title").size(10.5).color(TX2));
        changed |= ui.add(egui::TextEdit::singleline(&mut nb.title).desired_width(200.0)).lost_focus();
        ui.end_row();
        ui.label(RichText::new("Subtitle").size(10.5).color(TX2));
        changed |= ui.add(egui::TextEdit::singleline(&mut nb.subtitle).desired_width(200.0)).lost_focus();
        ui.end_row();
        ui.label(RichText::new("Colour").size(10.5).color(TX2));
        ui.horizontal(|ui| {
            for c in [0x5d9cff, 0x4fbf7a, 0xc9b458, 0x7c8cff, 0xd98b3a, 0x6fc7b9, 0x8592a3, 0xf0524f] {
                let col = Color::hex(c);
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                ui.painter().rect(r, 3.0, c32(col), Stroke::new(if nb.color == col { 2.0 } else { 0.0 }, TX0), StrokeKind::Outside);
                if resp.clicked() {
                    nb.color = col;
                    changed = true;
                }
            }
        });
        ui.end_row();
        ui.label(RichText::new("Line").size(10.5).color(TX2));
        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut nb.dashed, "dashed").changed();
            changed |= ui.checkbox(&mut nb.nested, "nested").changed();
            changed |= ui.checkbox(&mut nb.locked, "locked").changed();
        });
        ui.end_row();
    });
    if changed && nb != b {
        app.checkpoint();
        if let Some(x) = app.doc.view_mut().boundaries.iter_mut().find(|x| x.id == id) {
            *x = nb;
        }
        app.touch();
    }
}

fn document_inspector(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let mut title = app.doc.meta.title.clone();
    ui.label(RichText::new("Project").font(theme::bold(9.5)).color(TX2));
    if ui.add(egui::TextEdit::singleline(&mut title).font(theme::bold(14.0)).desired_width(f32::INFINITY)).lost_focus() && title != app.doc.meta.title {
        app.checkpoint();
        app.doc.meta.title = title;
        app.touch();
    }
    let m = &app.doc.model;
    ui.label(RichText::new(format!("{} nodes · {} edges · {} views", app.doc.nodes.len(), app.doc.edges.len(), app.doc.views.len())).size(10.5).color(TX2));
    if !m.devices.is_empty() {
        section(ui, "MODEL", if m.snapshot.is_fixture { "FIXTURE" } else { "" });
        kv(ui, "Producer", |ui| mono_l(ui, &m.snapshot.producer, if m.snapshot.is_fixture { theme::FIXTURE } else { TX0 }));
        kv(ui, "Snapshot", |ui| mono_l(ui, &m.snapshot.label, TX0));
        kv(ui, "Schema", |ui| mono_l(ui, &m.schema_version, TX1));
        kv(ui, "Devices", |ui| mono_l(ui, m.devices.len().to_string(), TX1));
        kv(ui, "Links", |ui| mono_l(ui, m.links.len().to_string(), TX1));
        kv(ui, "Sessions", |ui| mono_l(ui, m.sessions.len().to_string(), TX1));
        kv(ui, "Findings", |ui| mono_l(ui, m.findings.len().to_string(), TX1));
    }
    section(ui, "BACKEND", "per capability");
    for (cap, i) in app.backend.infos.clone() {
        ui.horizontal(|ui| {
            ui.add_sized(vec2(80.0, 14.0), egui::Label::new(RichText::new(&cap).font(theme::mono(10.0)).color(TX2)));
            ui.label(RichText::new(format!("{} {}", i.name, i.version)).font(theme::mono(10.0)).color(TX1));
            if i.is_fixture {
                ui.label(RichText::new("FIXTURE").font(theme::bold(8.5)).color(theme::FIXTURE));
            }
        });
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Select a device, link, text or boundary to inspect it. Double-click the canvas to add a device; Alt+drag between devices to link them.").size(10.0).color(TX3));
}

fn style_tab(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    if !app.sel.nodes.is_empty() {
        section(ui, "ICON", &format!("{} selected", app.sel.nodes.len()));
        icon_picker(app, ui, true);
    } else {
        section(ui, "ICON FOR NEW DEVICES", "");
        icon_picker(app, ui, false);
    }
    section(ui, "VIEW", &app.doc.view().name.clone());
    let mut v = app.doc.view().clone();
    let mut changed = false;
    egui::Grid::new("view-style").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label(RichText::new("Link routing").size(10.5).color(TX2));
        egui::ComboBox::from_id_salt("st-lr").selected_text(v.link_routing.label()).show_ui(ui, |ui| {
            for r in Routing::ALL {
                changed |= ui.selectable_value(&mut v.link_routing, r, r.label()).changed();
            }
        });
        ui.end_row();
        ui.label(RichText::new("Overlay routing").size(10.5).color(TX2));
        egui::ComboBox::from_id_salt("st-or").selected_text(v.overlay_routing.label()).show_ui(ui, |ui| {
            for r in Routing::ALL {
                changed |= ui.selectable_value(&mut v.overlay_routing, r, r.label()).changed();
            }
        });
        ui.end_row();
        ui.label(RichText::new("Grid").size(10.5).color(TX2));
        changed |= ui.add(egui::Slider::new(&mut v.grid, 0.0..=32.0).step_by(4.0)).changed();
        ui.end_row();
        ui.label(RichText::new("Snap").size(10.5).color(TX2));
        changed |= ui.checkbox(&mut v.snap, "snap to grid").changed();
        ui.end_row();
    });
    if changed {
        app.checkpoint();
        *app.doc.view_mut() = v;
        app.touch();
    }
    section(ui, "OVERLAYS", "");
    crate::chrome::overlay_toggles(app, ui);
}

fn arrange_tab(app: &mut App, ui: &mut egui::Ui) {
    let n = app.sel.nodes.len();
    section(ui, "ALIGN & DISTRIBUTE", &format!("{n} selected"));
    ui.horizontal_wrapped(|ui| {
        for (m, l) in [(0u8, "Left"), (1, "Centre"), (2, "Right"), (3, "Top"), (4, "Middle"), (5, "Bottom"), (6, "Distribute ↔"), (7, "Distribute ↕")] {
            if ui.add_enabled(n >= 2, egui::Button::new(l)).clicked() {
                app.align(m);
            }
        }
    });
    section(ui, "AUTO LAYOUT", "pinned / locked devices stay put");
    ui.horizontal_wrapped(|ui| {
        for a in Algorithm::ALL {
            if ui.selectable_label(app.layout_alg == a, a.label()).clicked() {
                app.layout_alg = a;
            }
        }
    });
    ui.horizontal(|ui| {
        let a = app.layout_alg;
        if ui.button("Lay out whole view").clicked() {
            app.apply_layout(a, false);
        }
        if ui.add_enabled(n >= 2, egui::Button::new("Selection only")).clicked() {
            app.apply_layout(a, true);
        }
    });
    section(ui, "GROUP & LOCK", "");
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(n >= 2, egui::Button::new("Group")).clicked() {
            app.group_selection();
        }
        if ui.add_enabled(n >= 1, egui::Button::new("Ungroup")).clicked() {
            app.ungroup_selection();
        }
        if ui.add_enabled(n >= 1, egui::Button::new("Collapse / expand")).clicked() {
            app.toggle_collapse();
        }
        if ui.add_enabled(!app.sel.is_empty(), egui::Button::new("Lock")).clicked() {
            app.set_lock(true);
        }
        if ui.add_enabled(!app.sel.is_empty(), egui::Button::new("Unlock")).clicked() {
            app.set_lock(false);
        }
        if ui.add_enabled(n >= 1, egui::Button::new("Pin / unpin")).clicked() {
            app.toggle_pin();
        }
    });
    let groups: Vec<(String, String, usize, bool)> = app.doc.view().groups.iter().map(|g| (g.id.clone(), g.name.clone(), g.members.len(), g.collapsed)).collect();
    if !groups.is_empty() {
        section(ui, "GROUPS IN VIEW", &groups.len().to_string());
        for (id, name, cnt, collapsed) in groups {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{name} ({cnt})")).size(10.5).color(TX1));
                if ui.small_button(if collapsed { "expand" } else { "collapse" }).clicked() {
                    app.checkpoint();
                    if let Some(g) = app.doc.view_mut().groups.iter_mut().find(|g| g.id == id) {
                        g.collapsed = !g.collapsed;
                    }
                    app.sel.clear();
                    app.touch();
                }
            });
        }
    }
}

fn notes_tab(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    if app.sel.nodes.len() == 1 && !app.sel.nodes.iter().next().unwrap().starts_with("group:") {
        let id = app.sel.nodes.iter().next().unwrap().clone();
        let mut notes = app.doc.node(&id).map(|n| n.notes.clone()).unwrap_or_default();
        ui.label(RichText::new(format!("Notes for {}", app.doc.node(&id).map(|n| n.label.clone()).unwrap_or_default())).font(theme::bold(11.0)).color(TX0));
        if ui.add(egui::TextEdit::multiline(&mut notes).desired_width(f32::INFINITY).desired_rows(14)).lost_focus() {
            app.checkpoint();
            if let Some(n) = app.doc.node_mut(&id) {
                n.notes = notes;
            }
            app.touch();
        }
    } else if app.sel.edges.len() == 1 {
        let id = app.sel.edges.iter().next().unwrap().clone();
        let mut notes = app.doc.edge(&id).map(|n| n.notes.clone()).unwrap_or_default();
        ui.label(RichText::new("Notes for link").font(theme::bold(11.0)).color(TX0));
        if ui.add(egui::TextEdit::multiline(&mut notes).desired_width(f32::INFINITY).desired_rows(14)).lost_focus() {
            app.checkpoint();
            if let Some(n) = app.doc.edge_mut(&id) {
                n.notes = notes;
            }
            app.touch();
        }
    } else {
        let mut notes = app.doc.meta.notes.clone();
        ui.label(RichText::new("Project notes").font(theme::bold(11.0)).color(TX0));
        if ui.add(egui::TextEdit::multiline(&mut notes).desired_width(f32::INFINITY).desired_rows(14)).lost_focus() && notes != app.doc.meta.notes {
            app.checkpoint();
            app.doc.meta.notes = notes;
            app.touch();
        }
    }
}

// =================================================================== bottom

pub fn bottom(app: &mut App, ui: &mut egui::Ui) {
    let full = ui.available_rect_before_wrap();
    let right_w = (full.width() * 0.36).clamp(340.0, 520.0);
    let left_rect = egui::Rect::from_min_max(full.min, pos2(full.right() - right_w, full.bottom()));
    let right_rect = egui::Rect::from_min_max(pos2(full.right() - right_w, full.top()), full.max);
    ui.painter().vline(right_rect.left(), full.y_range(), Stroke::new(1.0, LINE));
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect.shrink2(vec2(8.0, 4.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    bottom_left(app, &mut lui);
    let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect.shrink2(vec2(8.0, 4.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    analysis(app, &mut rui);
    ui.allocate_rect(full, Sense::hover());
}

fn bottom_left(app: &mut App, ui: &mut egui::Ui) {
    let m = &app.doc.model;
    let nf = m.findings.len();
    let nu = m.unresolved.len();
    let diff_lbl = match &app.diff {
        Some((_, Ok(d))) => format!("Snapshot diff  +{} −{}", d.added.len() + d.changed.len(), d.removed.len()),
        _ => "Snapshot diff".into(),
    };
    ui.horizontal(|ui| {
        let items = [
            (BottomTab::Findings, format!("Findings  {nf}")),
            (BottomTab::Unresolved, format!("Unresolved  {nu}")),
            (BottomTab::AddressPlan, "Address plan".into()),
            (BottomTab::ImportLog, "Import log".into()),
            (BottomTab::Diff, diff_lbl),
            (BottomTab::Console, "Console".into()),
        ];
        let mut cur = app.bottom_tab;
        ui.scope(|ui| tabs(ui, &mut cur, &items));
        app.bottom_tab = cur;
    });
    if app.bottom_tab == BottomTab::Findings {
        ui.horizontal(|ui| {
            for (i, s) in [Severity::Error, Severity::Warn, Severity::Info].iter().enumerate() {
                let n = app.doc.model.findings.iter().filter(|f| f.severity == *s).count();
                let on = app.sev_filter[i];
                if ui.add(egui::Button::new(RichText::new(format!("● {n}")).size(10.0).color(if on { sev_color(*s) } else { TX3 })).frame(false)).on_hover_text(format!("Show {}", sev_label(*s))).clicked() {
                    app.sev_filter[i] = !on;
                }
            }
            if app.doc.model.snapshot.is_fixture {
                ui.label(RichText::new("findings from FIXTURE analysis").size(9.5).color(theme::FIXTURE));
            }
        });
    }
    egui::ScrollArea::vertical().id_salt(("bottom-left", app.bottom_tab as u8)).auto_shrink(false).show(ui, |ui| match app.bottom_tab {
        BottomTab::Findings => findings(app, ui),
        BottomTab::Unresolved => unresolved(app, ui),
        BottomTab::AddressPlan => address_plan(app, ui),
        BottomTab::ImportLog => import_log(app, ui),
        BottomTab::Diff => diff(app, ui),
        BottomTab::Console => {
            for l in app.console.iter().rev().take(300) {
                let c = if l.contains("ERROR") || l.contains("FAILED") { ERR } else if l.contains("FIXTURE") { theme::FIXTURE } else { TX1 };
                mono_l(ui, l, c);
            }
        }
    });
}

fn findings(app: &mut App, ui: &mut egui::Ui) {
    let w = [64.0, 96.0, 150.0, 0.0, 128.0];
    let avail = ui.available_width();
    let fixed: f32 = w.iter().sum::<f32>() + 70.0;
    let w = [64.0, 96.0, 150.0, (avail - fixed).max(160.0), 128.0];
    row(ui, &w, vec![t("Sev"), t("Category"), t("Object"), t("Finding"), t("Evidence"), t("State")], false, true);
    let mut pick = None;
    let mut set_state = None;
    for (i, f) in app.doc.model.findings.iter().enumerate() {
        let si = match f.severity {
            Severity::Error => 0,
            Severity::Warn => 1,
            Severity::Info => 2,
        };
        if !app.sev_filter[si] {
            continue;
        }
        let selected = !f.objects.is_empty()
            && f.objects.iter().all(|o| match o {
                ObjectRef::Device(d) => app.doc.nodes.iter().any(|n| n.device.as_deref() == Some(d) && app.sel.nodes.contains(&n.id)),
                _ => false,
            });
        let state = match f.state {
            FindingState::Open => ("open", TX1),
            FindingState::Accepted => ("accepted", TX3),
            FindingState::Snoozed => ("snoozed", TX3),
        };
        let r = row(
            ui,
            &w,
            vec![Cell::Dot(sev_label(f.severity).into(), sev_color(f.severity)), Cell::Pill(f.category.clone(), TX2), Cell::M(f.object_label.clone(), TX0), t(f.message.clone()), Cell::M(f.evidence_label.clone(), TX2), Cell::T(state.0.into(), state.1)],
            selected,
            false,
        );
        if r.clicked() {
            pick = Some(i);
        }
        r.context_menu(|ui| {
            for (st, l) in [(FindingState::Open, "Open"), (FindingState::Snoozed, "Snooze"), (FindingState::Accepted, "Accept (hide marker)")] {
                if ui.button(l).clicked() {
                    set_state = Some((i, st));
                    ui.close();
                }
            }
        });
    }
    if let Some(i) = pick {
        let f = app.doc.model.findings[i].clone();
        app.select_objects(&f.objects);
        if let Some(e) = f.evidence.first() {
            app.evidence = Some((e.source.clone(), e.line_start, e.line_end));
            app.right_tab = RightTab::Inspector;
        }
    }
    if let Some((i, st)) = set_state {
        app.checkpoint();
        app.doc.model.findings[i].state = st;
        app.recompute_issues();
        app.touch();
    }
}

fn unresolved(app: &mut App, ui: &mut egui::Ui) {
    let avail = ui.available_width();
    let w = [140.0, (avail - 300.0).max(200.0)];
    row(ui, &w, vec![t("Device"), t("Issue"), t("Actions")], false, true);
    let mut pick = None;
    for u in &app.doc.model.unresolved {
        let r = row(ui, &w, vec![Cell::M(u.device.clone().unwrap_or("—".into()), TX0), t(u.message.clone()), Cell::T(u.actions.join(" · "), theme::LINK)], false, false);
        if r.clicked() {
            pick = Some(u.clone());
        }
    }
    if let Some(u) = pick {
        let mut objs = vec![];
        if let Some(d) = &u.device {
            objs.push(ObjectRef::Device(d.clone()));
        }
        if let Some(o) = &u.object {
            objs.push(o.clone());
        }
        app.select_objects(&objs);
        if let Some(e) = u.evidence.first() {
            app.evidence = Some((e.source.clone(), e.line_start, e.line_end));
        }
    }
}

fn address_plan(app: &mut App, ui: &mut egui::Ui) {
    let w = [130.0, 80.0, 60.0, 260.0];
    row(ui, &w, vec![t("Prefix"), t("VRF"), t("VLAN"), t("Members"), t("Description")], false, true);
    let mut pick = None;
    for s in &app.doc.model.subnets {
        let overl = !s.overlaps.is_empty();
        let r = row(
            ui,
            &w,
            vec![
                Cell::M(s.prefix.clone(), if overl { WARN } else { TX0 }),
                t(s.vrf.clone().unwrap_or("default".into())),
                m(s.vlan.map(|v| v.to_string()).unwrap_or_default()),
                m(s.members.iter().map(|x| format!("{} {}", x.device, x.interface)).collect::<Vec<_>>().join(", ")),
                Cell::T(if overl { format!("overlaps {} · {}", s.overlaps.join(", "), s.description) } else { s.description.clone() }, if overl { WARN } else { TX2 }),
            ],
            false,
            false,
        );
        if r.clicked() {
            pick = Some(s.members.iter().map(|x| ObjectRef::Device(x.device.clone())).collect::<Vec<_>>());
        }
    }
    if let Some(o) = pick {
        app.select_objects(&o);
    }
    if app.doc.model.subnets.is_empty() {
        dim_l(ui, "No subnets in the model yet. Import configs to build the address plan.");
    }
}

fn import_log(app: &mut App, ui: &mut egui::Ui) {
    if app.import_log.is_empty() {
        dim_l(ui, "No import in this session yet. File → Import configs… (Ctrl+I).");
        return;
    }
    if let Some(s) = &app.import_served {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Imported by {}", s.by)).size(10.0).color(TX2));
            served_tag(ui, s);
        });
    }
    let w = [56.0, 220.0, 50.0];
    row(ui, &w, vec![t("Level"), t("Source"), t("Line"), t("Message")], false, true);
    let mut pick = None;
    for l in &app.import_log {
        let c = sev_color(l.level);
        let r = row(ui, &w, vec![Cell::T(sev_label(l.level).into(), c), m(l.source.clone().unwrap_or_default()), m(l.line.map(|x| x.to_string()).unwrap_or_default()), t(l.message.clone())], false, false);
        if r.clicked() {
            if let Some(s) = &l.source {
                pick = Some((s.clone(), l.line.unwrap_or(1)));
            }
        }
    }
    if let Some((s, line)) = pick {
        app.evidence = Some((s, line, line));
        app.right_tab = RightTab::Inspector;
    }
}

fn diff(app: &mut App, ui: &mut egui::Ui) {
    match &app.diff {
        None => dim_l(ui, "No comparison loaded."),
        Some((s, Err(e))) => {
            ui.horizontal(|ui| {
                served_tag(ui, s);
                mono_l(ui, e.to_string(), ERR);
            });
        }
        Some((s, Ok(d))) => {
            ui.horizontal(|ui| {
                served_tag(ui, s);
                ui.label(RichText::new(format!("{} added · {} removed · {} changed", d.added.len(), d.removed.len(), d.changed.len())).size(10.0).color(TX2));
            });
            for a in &d.added {
                mono_l(ui, format!("+ {}", obj_label(a)), OK);
            }
            for r in &d.removed {
                mono_l(ui, format!("− {}", obj_label(r)), ERR);
            }
            for c in &d.changed {
                mono_l(ui, format!("~ {}", c.summary), WARN);
                for l in &c.lines {
                    let col = if l.starts_with('+') { OK } else if l.starts_with('-') { ERR } else { TX2 };
                    mono_l(ui, format!("    {l}"), col);
                }
            }
        }
    }
}

fn obj_label(o: &ObjectRef) -> String {
    match o {
        ObjectRef::Device(x) => format!("device {x}"),
        ObjectRef::Interface(i) => format!("interface {} {}", i.device, i.interface),
        ObjectRef::Link(x) => format!("link {x}"),
        ObjectRef::Subnet(x) => format!("subnet {x}"),
        ObjectRef::Session(x) => format!("session {x}"),
        ObjectRef::Tunnel(x) => format!("tunnel {x}"),
        ObjectRef::Site(x) => format!("site {x}"),
    }
}

// ------------------------------------------------------------- analysis

fn analysis(app: &mut App, ui: &mut egui::Ui) {
    let mut cur = app.analysis_tab;
    tabs(ui, &mut cur, &[(AnalysisTab::PathTrace, "Path trace".into()), (AnalysisTab::WhatIf, "What-if".into()), (AnalysisTab::Reachability, "Reachability".into())]);
    app.analysis_tab = cur;
    egui::ScrollArea::vertical().id_salt("analysis").auto_shrink(false).show(ui, |ui| match app.analysis_tab {
        AnalysisTab::PathTrace => path_trace(app, ui),
        AnalysisTab::WhatIf => what_if(app, ui),
        AnalysisTab::Reachability => reachability(app, ui),
    });
}

fn path_trace(app: &mut App, ui: &mut egui::Ui) {
    let mut go = false;
    ui.horizontal(|ui| {
        let f = &mut app.trace_form;
        go |= ui.add(egui::TextEdit::singleline(&mut f.src).desired_width(84.0).font(theme::mono(10.5))).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.label(RichText::new("→").color(TX2));
        go |= ui.add(egui::TextEdit::singleline(&mut f.dst).desired_width(84.0).font(theme::mono(10.5))).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add(egui::TextEdit::singleline(&mut f.proto).desired_width(52.0).font(theme::mono(10.5)));
        ui.label(RichText::new("VRF").size(10.0).color(TX2));
        ui.add(egui::TextEdit::singleline(&mut f.vrf).desired_width(48.0).font(theme::mono(10.5)));
        if ui.add_enabled(!app.backend.busy, egui::Button::new("Trace")).clicked() {
            go = true;
        }
    });
    if go {
        app.run_trace();
    }
    match &app.trace {
        None => dim_l(ui, "Enter source and destination, then Trace (Ctrl+T)."),
        Some((s, Err(e))) => {
            ui.horizontal(|ui| {
                served_tag(ui, s);
                mono_l(ui, e.to_string(), ERR);
            });
        }
        Some((s, Ok(r))) => {
            let s = s.clone();
            let r = r.clone();
            ui.horizontal_wrapped(|ui| {
                let (txt, c) = match r.disposition {
                    Disposition::Delivered => ("● reachable", OK),
                    Disposition::Denied => ("● denied", ERR),
                    Disposition::NoRoute => ("● no route", ERR),
                    Disposition::Loop => ("● loop", ERR),
                    Disposition::ExitsNetwork => ("● exits network", WARN),
                    Disposition::Unknown => ("● unknown", TX2),
                };
                ui.label(RichText::new(txt).size(10.5).color(c));
                ui.label(RichText::new(&r.summary).size(10.0).color(TX1));
                served_tag(ui, &s);
            });
            let w = [22.0, 110.0, 76.0, 76.0];
            row(ui, &w, vec![t("#"), t("Device"), t("In"), t("Out"), t("Decision")], false, true);
            let mut pick = None;
            if let Some(p) = r.paths.first() {
                for (i, h) in p.hops.iter().enumerate() {
                    let sel = app.doc.nodes.iter().any(|n| n.device.as_deref() == Some(h.device.as_str()) && app.sel.nodes.contains(&n.id));
                    let dc = if h.opaque { INF } else { TX1 };
                    let rr = row(
                        ui,
                        &w,
                        vec![m((i + 1).to_string()), Cell::M(h.device.clone(), TX0), m(h.ingress.clone().unwrap_or("?".into())), m(h.egress.clone().unwrap_or("?".into())), Cell::T(h.decision.clone(), dc)],
                        sel,
                        false,
                    );
                    if rr.clicked() {
                        pick = Some(h.clone());
                    }
                }
            }
            if let Some(h) = pick {
                app.select_objects(&[ObjectRef::Device(h.device.clone())]);
                if let Some(e) = h.evidence.first() {
                    app.evidence = Some((e.source.clone(), e.line_start, e.line_end));
                }
            }
            if r.paths.len() > 1 {
                dim_l(ui, format!("{} equal-cost paths; showing the first", r.paths.len()));
            }
        }
    }
}

fn what_if(app: &mut App, ui: &mut egui::Ui) {
    ui.label(RichText::new("Fail the selected devices or links and see what loses connectivity.").size(10.5).color(TX2));
    ui.horizontal(|ui| {
        let n = app.sel.nodes.len() + app.sel.edges.len();
        if ui.add_enabled(n > 0 && !app.backend.busy, egui::Button::new(format!("Fail selection ({n})"))).clicked() {
            app.run_whatif();
        }
        if app.whatif.is_some() && ui.button("Clear").clicked() {
            app.whatif = None;
            app.whatif_dead.clear();
        }
    });
    match &app.whatif {
        None => {}
        Some((s, Err(e))) => {
            ui.horizontal(|ui| {
                served_tag(ui, s);
                mono_l(ui, e.to_string(), ERR);
            });
        }
        Some((s, Ok(r))) => {
            ui.horizontal(|ui| {
                served_tag(ui, s);
                ui.label(RichText::new(&r.summary).size(10.5).color(TX0));
            });
            section(ui, "ISOLATED DEVICES", &r.isolated_devices.len().to_string());
            for d in &r.isolated_devices {
                mono_l(ui, d, ERR);
            }
            section(ui, "LINKS WITHOUT TRAFFIC", &r.dead_links.len().to_string());
            for l in r.dead_links.iter().take(40) {
                mono_l(ui, l, WARN);
            }
            if !r.sessions_down.is_empty() {
                section(ui, "SESSIONS DOWN", &r.sessions_down.len().to_string());
                for l in &r.sessions_down {
                    mono_l(ui, l, WARN);
                }
            }
        }
    }
}

/// Site-to-site connectivity from the link graph. This is computed in the
/// frontend from topology only (no forwarding / ACL evaluation) and is
/// labelled as such; a real backend capability would replace it.
fn reachability(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Site connectivity (link graph only)").size(10.5).color(TX1));
        ui.label(RichText::new("FIXTURE").font(theme::bold(8.5)).color(theme::FIXTURE)).on_hover_text("Graph connectivity only: no routing, ACL or NAT evaluation. Replace with a backend reachability capability.");
    });
    let m = &app.doc.model;
    if m.sites.is_empty() {
        dim_l(ui, "No sites in the model.");
        return;
    }
    let dev_site: std::collections::HashMap<&str, &str> = m.devices.iter().filter_map(|d| d.site.as_deref().map(|s| (d.id.as_str(), s))).collect();
    let mut adj: std::collections::HashMap<&str, Vec<&str>> = Default::default();
    for l in &m.links {
        adj.entry(l.a.device.as_str()).or_default().push(l.b.device.as_str());
        adj.entry(l.b.device.as_str()).or_default().push(l.a.device.as_str());
    }
    let dead: std::collections::HashSet<&str> = app.whatif_dead.iter().map(|s| s.as_str()).collect();
    let sites: Vec<&Site> = m.sites.iter().take(8).collect();
    let reach = |from: &str| -> std::collections::HashSet<&str> {
        let mut seen = std::collections::HashSet::new();
        let mut q: Vec<&str> = m.devices.iter().filter(|d| d.site.as_deref() == Some(from) && !dead.contains(d.id.as_str())).map(|d| d.id.as_str()).collect();
        while let Some(x) = q.pop() {
            if !seen.insert(x) {
                continue;
            }
            for y in adj.get(x).into_iter().flatten() {
                if !dead.contains(y) && !seen.contains(y) {
                    q.push(y);
                }
            }
        }
        seen.iter().filter_map(|d| dev_site.get(d).copied()).collect()
    };
    egui::Grid::new("reach").spacing(vec2(6.0, 3.0)).show(ui, |ui| {
        ui.label("");
        for s in &sites {
            ui.label(RichText::new(&s.id).font(theme::mono(9.0)).color(TX2));
        }
        ui.end_row();
        for a in &sites {
            ui.label(RichText::new(&a.name).size(10.0).color(TX1));
            let r = reach(&a.id);
            for b in &sites {
                let ok = r.contains(b.id.as_str());
                ui.label(RichText::new(if ok { "●" } else { "○" }).size(10.0).color(if ok { OK } else { ERR }));
            }
            ui.end_row();
        }
    });
    let _ = (BG0, BG1);
}
