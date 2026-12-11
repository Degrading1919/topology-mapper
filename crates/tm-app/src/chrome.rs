//! Window chrome: menu bar, toolbar, view tabs, status bar, dialogs and the
//! command palette. All actions are [`Cmd`]s so menus, shortcuts and the
//! palette stay in sync.

use crate::app::{App, ExportDialog, FileAction, FilePrompt, Tool};
use crate::theme::{self, ACC, BG0, BG1, BG2, LINE, TX0, TX1, TX2, TX3};
use eframe::egui::{self, vec2, Color32, RichText, Stroke};
use std::path::PathBuf;
use tm_diagram::doc::*;
use tm_diagram::export::ExportFormat;
use tm_diagram::layout::Algorithm;
use tm_model::Layer;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    ImportConfigs,
    Export,
    ImportIcon,
    LoadDemo,
    Undo,
    Redo,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Group,
    Ungroup,
    Collapse,
    Lock,
    Unlock,
    Pin,
    Align(u8),
    Layout(Algorithm),
    LayoutSelection,
    Fit,
    Zoom100,
    ZoomIn,
    ZoomOut,
    ToggleLeft,
    ToggleRight,
    ToggleBottom,
    ToggleGrid,
    ToggleSnap,
    Tool(Tool),
    PathTrace,
    WhatIf,
    Analyze,
    AddView,
    CloseView,
    Help,
    About,
    Quit,
    FocusSearch,
    Palette,
}

impl Cmd {
    pub fn label(self) -> String {
        match self {
            Cmd::New => "New diagram".into(),
            Cmd::Open => "Open project…".into(),
            Cmd::Save => "Save".into(),
            Cmd::SaveAs => "Save as…".into(),
            Cmd::ImportConfigs => "Import configs…".into(),
            Cmd::Export => "Export image / PDF…".into(),
            Cmd::ImportIcon => "Import custom icon (PNG/SVG)…".into(),
            Cmd::LoadDemo => "Open demo project (fixture data)".into(),
            Cmd::Undo => "Undo".into(),
            Cmd::Redo => "Redo".into(),
            Cmd::Copy => "Copy".into(),
            Cmd::Paste => "Paste".into(),
            Cmd::Duplicate => "Duplicate".into(),
            Cmd::Delete => "Delete".into(),
            Cmd::SelectAll => "Select all".into(),
            Cmd::Group => "Group selection".into(),
            Cmd::Ungroup => "Ungroup".into(),
            Cmd::Collapse => "Collapse / expand group".into(),
            Cmd::Lock => "Lock position".into(),
            Cmd::Unlock => "Unlock position".into(),
            Cmd::Pin => "Pin / unpin (exclude from auto-layout)".into(),
            Cmd::Align(m) => ["Align left", "Align centre", "Align right", "Align top", "Align middle", "Align bottom", "Distribute horizontally", "Distribute vertically"][m as usize % 8].into(),
            Cmd::Layout(a) => format!("Layout: {}", a.label()),
            Cmd::LayoutSelection => "Layout selection only".into(),
            Cmd::Fit => "Fit to window".into(),
            Cmd::Zoom100 => "Zoom 100 %".into(),
            Cmd::ZoomIn => "Zoom in".into(),
            Cmd::ZoomOut => "Zoom out".into(),
            Cmd::ToggleLeft => "Toggle left sidebar".into(),
            Cmd::ToggleRight => "Toggle inspector".into(),
            Cmd::ToggleBottom => "Toggle bottom panel".into(),
            Cmd::ToggleGrid => "Toggle grid".into(),
            Cmd::ToggleSnap => "Toggle snap to grid".into(),
            Cmd::Tool(t) => format!("Tool: {}", tool_label(t)),
            Cmd::PathTrace => "Run path trace".into(),
            Cmd::WhatIf => "What-if: fail selection".into(),
            Cmd::Analyze => "Re-analyze model".into(),
            Cmd::AddView => "New view (copy of current)".into(),
            Cmd::CloseView => "Close view".into(),
            Cmd::Help => "Keyboard shortcuts & help".into(),
            Cmd::About => "About Topology Mapper".into(),
            Cmd::Quit => "Quit".into(),
            Cmd::FocusSearch => "Search / query canvas".into(),
            Cmd::Palette => "Command palette".into(),
        }
    }
    pub fn shortcut(self) -> &'static str {
        match self {
            Cmd::New => "Ctrl+N",
            Cmd::Open => "Ctrl+O",
            Cmd::Save => "Ctrl+S",
            Cmd::SaveAs => "Ctrl+Shift+S",
            Cmd::ImportConfigs => "Ctrl+I",
            Cmd::Export => "Ctrl+E",
            Cmd::Undo => "Ctrl+Z",
            Cmd::Redo => "Ctrl+Y",
            Cmd::Copy => "Ctrl+C",
            Cmd::Paste => "Ctrl+V",
            Cmd::Duplicate => "Ctrl+D",
            Cmd::Delete => "Del",
            Cmd::SelectAll => "Ctrl+A",
            Cmd::Group => "Ctrl+G",
            Cmd::Ungroup => "Ctrl+Shift+G",
            Cmd::Collapse => "C",
            Cmd::Lock => "Ctrl+L",
            Cmd::Unlock => "Ctrl+Shift+L",
            Cmd::Pin => "P",
            Cmd::Fit => "F",
            Cmd::Zoom100 => "1",
            Cmd::ZoomIn => "+",
            Cmd::ZoomOut => "-",
            Cmd::ToggleLeft => "Ctrl+1",
            Cmd::ToggleRight => "Ctrl+2",
            Cmd::ToggleBottom => "Ctrl+3",
            Cmd::Tool(Tool::Select) => "V",
            Cmd::Tool(Tool::Pan) => "H",
            Cmd::Tool(Tool::Device) => "D",
            Cmd::Tool(Tool::Link) => "L",
            Cmd::Tool(Tool::Text) => "T",
            Cmd::Tool(Tool::Boundary) => "B",
            Cmd::PathTrace => "Ctrl+T",
            Cmd::Help => "F1",
            Cmd::FocusSearch => "Ctrl+F",
            Cmd::Palette => "Ctrl+K",
            Cmd::Quit => "Ctrl+Q",
            _ => "",
        }
    }
    pub fn all() -> Vec<Cmd> {
        let mut v = vec![
            Cmd::New, Cmd::Open, Cmd::Save, Cmd::SaveAs, Cmd::ImportConfigs, Cmd::Export, Cmd::ImportIcon, Cmd::LoadDemo, Cmd::Undo, Cmd::Redo, Cmd::Copy, Cmd::Paste,
            Cmd::Duplicate, Cmd::Delete, Cmd::SelectAll, Cmd::Group, Cmd::Ungroup, Cmd::Collapse, Cmd::Lock, Cmd::Unlock, Cmd::Pin,
        ];
        v.extend((0..8).map(Cmd::Align));
        v.extend(Algorithm::ALL.map(Cmd::Layout));
        v.extend([Cmd::LayoutSelection, Cmd::Fit, Cmd::Zoom100, Cmd::ZoomIn, Cmd::ZoomOut, Cmd::ToggleLeft, Cmd::ToggleRight, Cmd::ToggleBottom, Cmd::ToggleGrid, Cmd::ToggleSnap]);
        v.extend([Tool::Select, Tool::Pan, Tool::Device, Tool::Link, Tool::Text, Tool::Boundary].map(Cmd::Tool));
        v.extend([Cmd::PathTrace, Cmd::WhatIf, Cmd::Analyze, Cmd::AddView, Cmd::CloseView, Cmd::Help, Cmd::About, Cmd::Quit]);
        v
    }
}

pub fn tool_label(t: Tool) -> &'static str {
    match t {
        Tool::Select => "Select",
        Tool::Pan => "Pan",
        Tool::Device => "Place device",
        Tool::Link => "Draw link",
        Tool::Text => "Text",
        Tool::Boundary => "Boundary",
    }
}

pub fn zoom_by(app: &mut App, k: f32) {
    let cam = &mut app.doc.view_mut().camera;
    cam.zoom = (cam.zoom * k).clamp(0.05, 6.0);
}

pub fn run(app: &mut App, ctx: &egui::Context, cmd: Cmd) {
    match cmd {
        Cmd::New => app.new_doc(),
        Cmd::Open => file_action(app, FileAction::Open),
        Cmd::Save => match app.path.clone() {
            Some(p) => app.save_to(p),
            None => file_action(app, FileAction::SaveAs),
        },
        Cmd::SaveAs => file_action(app, FileAction::SaveAs),
        Cmd::ImportConfigs => file_action(app, FileAction::Import),
        Cmd::Export => {
            app.export_dialog = Some(ExportDialog { format: ExportFormat::Png, scale: 2.0, light: false, transparent: false, selection_only: false, grid: false, include_trace: true });
        }
        Cmd::ImportIcon => file_action(app, FileAction::ImportIcon),
        Cmd::LoadDemo => app.load_demo(),
        Cmd::Undo => app.do_undo(),
        Cmd::Redo => app.do_redo(),
        Cmd::Copy => app.copy(),
        Cmd::Paste => app.paste(Pos::new(24.0, 24.0)),
        Cmd::Duplicate => app.duplicate(),
        Cmd::Delete => app.delete_selection(),
        Cmd::SelectAll => app.select_all(),
        Cmd::Group => app.group_selection(),
        Cmd::Ungroup => app.ungroup_selection(),
        Cmd::Collapse => app.toggle_collapse(),
        Cmd::Lock => app.set_lock(true),
        Cmd::Unlock => app.set_lock(false),
        Cmd::Pin => app.toggle_pin(),
        Cmd::Align(m) => app.align(m),
        Cmd::Layout(a) => {
            app.layout_alg = a;
            app.apply_layout(a, false);
        }
        Cmd::LayoutSelection => {
            let a = app.layout_alg;
            app.apply_layout(a, true);
        }
        Cmd::Fit => app.canvas.fit_pending = true,
        Cmd::Zoom100 => app.doc.view_mut().camera.zoom = 1.0,
        Cmd::ZoomIn => zoom_by(app, 1.2),
        Cmd::ZoomOut => zoom_by(app, 1.0 / 1.2),
        Cmd::ToggleLeft => app.show_left = !app.show_left,
        Cmd::ToggleRight => app.show_right = !app.show_right,
        Cmd::ToggleBottom => app.show_bottom = !app.show_bottom,
        Cmd::ToggleGrid => {
            let v = app.doc.view_mut();
            v.grid = if v.grid > 0.0 { 0.0 } else { 8.0 };
        }
        Cmd::ToggleSnap => {
            let v = app.doc.view_mut();
            v.snap = !v.snap;
        }
        Cmd::Tool(t) => app.tool = t,
        Cmd::PathTrace => {
            app.run_trace();
            app.show_bottom = true;
            app.analysis_tab = crate::app::AnalysisTab::PathTrace;
        }
        Cmd::WhatIf => {
            app.run_whatif();
            app.show_bottom = true;
        }
        Cmd::Analyze => {
            let m = app.doc.model.clone();
            app.backend.submit(crate::backend::Job::Analyze(m));
        }
        Cmd::AddView => app.add_view(),
        Cmd::CloseView => {
            let i = app.doc.active_view;
            app.close_view(i);
        }
        Cmd::Help => app.show_help = true,
        Cmd::About => app.show_about = true,
        Cmd::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Cmd::FocusSearch => ctx.memory_mut(|m| m.request_focus(egui::Id::new("query-box"))),
        Cmd::Palette => app.palette = Some(String::new()),
    }
}

// ============================================================ file dialogs

/// Native dialogs on Windows (rfd → Win32 common dialogs, no extra runtime);
/// elsewhere a simple in-app path prompt.
pub fn file_action(app: &mut App, action: FileAction) {
    #[cfg(windows)]
    {
        let dir = app.path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf())).or_else(|| std::env::current_dir().ok());
        let mut d = rfd::FileDialog::new();
        if let Some(dir) = dir {
            d = d.set_directory(dir);
        }
        let picked: Option<Vec<PathBuf>> = match action {
            FileAction::Open => d.add_filter("Topology Mapper project", &["tmap"]).pick_file().map(|p| vec![p]),
            FileAction::SaveAs => d.add_filter("Topology Mapper project", &["tmap"]).set_file_name(app.title()).save_file().map(|p| vec![p]),
            FileAction::Import => d.set_title("Select config files (or cancel to pick a folder)").pick_files().or_else(|| rfd::FileDialog::new().set_title("Select a folder of configs").pick_folder().map(|p| vec![p])),
            FileAction::Export => {
                let ext = app.export_dialog.as_ref().map(|e| e.format.ext()).unwrap_or("png");
                d.add_filter(ext.to_uppercase(), &[ext]).set_file_name(format!("{}.{ext}", app.doc.view().name.replace(['/', '\\', ':', '·'], "-").trim())).save_file().map(|p| vec![p])
            }
            FileAction::ImportIcon => d.add_filter("Icon", &["png", "svg"]).pick_file().map(|p| vec![p]),
        };
        if let Some(p) = picked {
            complete_file_action(app, action, p);
        } else if action == FileAction::Export {
            // keep the dialog open
        }
        return;
    }
    #[allow(unreachable_code)]
    {
        let default = match action {
            FileAction::Open => app.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "project.tmap".into()),
            FileAction::SaveAs => app.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| app.title()),
            FileAction::Import => "configs/".into(),
            FileAction::Export => format!("export.{}", app.export_dialog.as_ref().map(|e| e.format.ext()).unwrap_or("png")),
            FileAction::ImportIcon => "icon.svg".into(),
        };
        let title = match action {
            FileAction::Open => "Open project",
            FileAction::SaveAs => "Save project as",
            FileAction::Import => "Import configs (files or folders, separated by ';')",
            FileAction::Export => "Export to",
            FileAction::ImportIcon => "Import icon (PNG or SVG)",
        };
        app.file_prompt = Some(FilePrompt { title: title.into(), path: default, action });
    }
}

pub fn complete_file_action(app: &mut App, action: FileAction, paths: Vec<PathBuf>) {
    let Some(first) = paths.first().cloned() else { return };
    match action {
        FileAction::Open => app.open_path(first),
        FileAction::SaveAs => app.save_to(first),
        FileAction::Import => app.start_import(paths),
        FileAction::Export => app.export_now(first),
        FileAction::ImportIcon => app.import_icon_file(first),
    }
}

// ================================================================ menu bar

fn menu_item(app: &mut App, ui: &mut egui::Ui, cmd: Cmd) {
    let enabled = match cmd {
        Cmd::Undo => !app.undo.is_empty(),
        Cmd::Redo => !app.redo.is_empty(),
        Cmd::Paste => app.clipboard.is_some(),
        Cmd::Copy | Cmd::Duplicate | Cmd::Delete | Cmd::Lock | Cmd::Unlock => !app.sel.is_empty(),
        Cmd::Group | Cmd::LayoutSelection => app.sel.nodes.len() >= 2,
        Cmd::Align(_) => app.sel.nodes.len() >= 2,
        Cmd::CloseView => app.doc.views.len() > 1,
        _ => true,
    };
    if ui.add_enabled(enabled, egui::Button::new(cmd.label()).shortcut_text(cmd.shortcut())).clicked() {
        run(app, &ui.ctx().clone(), cmd);
        ui.close();
    }
}

pub fn menu_bar(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::top("menubar").exact_size(30.0).frame(egui::Frame::new().fill(BG0).inner_margin(egui::Margin::symmetric(10, 0)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            logo(ui);
            ui.label(RichText::new("Topology Mapper").font(theme::bold(12.5)).color(TX0));
            ui.add_space(10.0);
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    for c in [Cmd::New, Cmd::Open, Cmd::Save, Cmd::SaveAs] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    for c in [Cmd::ImportConfigs, Cmd::ImportIcon, Cmd::Export] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    menu_item(app, ui, Cmd::LoadDemo);
                    ui.separator();
                    menu_item(app, ui, Cmd::Quit);
                });
                ui.menu_button("Edit", |ui| {
                    for c in [Cmd::Undo, Cmd::Redo] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    for c in [Cmd::Copy, Cmd::Paste, Cmd::Duplicate, Cmd::Delete, Cmd::SelectAll] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    menu_item(app, ui, Cmd::Palette);
                    menu_item(app, ui, Cmd::FocusSearch);
                });
                ui.menu_button("View", |ui| {
                    for c in [Cmd::Fit, Cmd::Zoom100, Cmd::ZoomIn, Cmd::ZoomOut] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    for c in [Cmd::ToggleLeft, Cmd::ToggleRight, Cmd::ToggleBottom, Cmd::ToggleGrid, Cmd::ToggleSnap] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    ui.menu_button("Labels", |ui| {
                        for (m, l) in [(LabelMode::HostOnly, "Host only"), (LabelMode::HostAndMgmt, "Host + mgmt IP"), (LabelMode::HostAndModel, "Host + model")] {
                            if ui.radio(app.doc.view().label_mode == m, l).clicked() {
                                app.doc.view_mut().label_mode = m;
                                app.touch();
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Overlays", |ui| overlay_toggles(app, ui));
                    ui.separator();
                    menu_item(app, ui, Cmd::AddView);
                    menu_item(app, ui, Cmd::CloseView);
                });
                ui.menu_button("Insert", |ui| {
                    for t in [Tool::Device, Tool::Link, Tool::Text, Tool::Boundary] {
                        menu_item(app, ui, Cmd::Tool(t));
                    }
                    ui.separator();
                    menu_item(app, ui, Cmd::ImportIcon);
                });
                ui.menu_button("Arrange", |ui| {
                    for m in 0..8 {
                        menu_item(app, ui, Cmd::Align(m));
                    }
                    ui.separator();
                    for c in [Cmd::Group, Cmd::Ungroup, Cmd::Collapse, Cmd::Lock, Cmd::Unlock, Cmd::Pin] {
                        menu_item(app, ui, c);
                    }
                    ui.separator();
                    for a in Algorithm::ALL {
                        menu_item(app, ui, Cmd::Layout(a));
                    }
                    menu_item(app, ui, Cmd::LayoutSelection);
                });
                ui.menu_button("Model", |ui| {
                    menu_item(app, ui, Cmd::ImportConfigs);
                    menu_item(app, ui, Cmd::Analyze);
                    ui.separator();
                    ui.label(RichText::new(backend_line(app, "import")).size(10.0).color(TX2));
                    ui.label(RichText::new(backend_line(app, "analyze")).size(10.0).color(TX2));
                });
                ui.menu_button("Analyze", |ui| {
                    menu_item(app, ui, Cmd::PathTrace);
                    menu_item(app, ui, Cmd::WhatIf);
                    ui.separator();
                    ui.label(RichText::new(backend_line(app, "path_trace")).size(10.0).color(TX2));
                    ui.label(RichText::new(backend_line(app, "what_if")).size(10.0).color(TX2));
                    ui.label(RichText::new(backend_line(app, "diff")).size(10.0).color(TX2));
                });
                ui.menu_button("Tools", |ui| {
                    menu_item(app, ui, Cmd::Palette);
                    if ui.button("Clear query highlight").clicked() {
                        app.query.clear();
                        app.query_hits = None;
                        ui.close();
                    }
                    if ui.button("Clear path trace").clicked() {
                        app.trace = None;
                        app.trace_edges.clear();
                        app.trace_nodes.clear();
                        ui.close();
                    }
                    if ui.button("Clear what-if").clicked() {
                        app.whatif = None;
                        app.whatif_dead.clear();
                        ui.close();
                    }
                });
                ui.menu_button("Window", |ui| {
                    for c in [Cmd::ToggleLeft, Cmd::ToggleRight, Cmd::ToggleBottom] {
                        menu_item(app, ui, c);
                    }
                });
                ui.menu_button("Help", |ui| {
                    menu_item(app, ui, Cmd::Help);
                    menu_item(app, ui, Cmd::About);
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dir = app.path.as_ref().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_else(|| "not saved".into());
                ui.label(RichText::new(dir).font(theme::mono(10.0)).color(TX3));
                ui.label(RichText::new("·").color(TX3));
                let state = if app.dirty { "edited" } else { "saved" };
                ui.label(RichText::new(state).size(10.5).color(TX2));
                if app.dirty {
                    ui.label(RichText::new("●").size(8.0).color(TX2));
                }
                ui.label(RichText::new(app.title()).font(theme::bold(11.5)).color(TX0));
            });
        });
    });
}

fn backend_line(app: &App, cap: &str) -> String {
    match app.backend.info(cap) {
        Some(i) => format!("{cap}: {} {}{}", i.name, i.version, if i.is_fixture { "  — FIXTURE" } else { "" }),
        None => format!("{cap}: unavailable"),
    }
}

fn logo(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let pts = [c + vec2(-5.0, -5.0), c + vec2(5.0, -5.0), c + vec2(0.0, 5.5)];
    p.line_segment([pts[0], pts[2]], Stroke::new(1.4, theme::LINK));
    p.line_segment([pts[1], pts[2]], Stroke::new(1.4, theme::LINK));
    p.line_segment([pts[0], pts[1]], Stroke::new(1.4, theme::LINK));
    for q in pts {
        p.circle(q, 2.4, BG0, Stroke::new(1.4, theme::LINK));
    }
}

pub fn overlay_toggles(app: &mut App, ui: &mut egui::Ui) {
    for (o, l) in [(Overlay::Inferred, "Inferred objects"), (Overlay::PathTrace, "Path trace"), (Overlay::Annotations, "Annotations"), (Overlay::PortLabels, "Port labels (all links)")] {
        let mut on = app.doc.view().overlay(o);
        if ui.checkbox(&mut on, l).changed() {
            app.doc.view_mut().overlays.insert(o, on);
            app.touch();
        }
    }
}

// ================================================================= toolbar

fn tool_button(ui: &mut egui::Ui, selected: bool, icon: &str, tip: &str) -> egui::Response {
    let b = egui::Button::new(RichText::new(icon).size(13.5).color(if selected { Color32::from_rgb(0xcf, 0xe2, 0xff) } else { TX1 })).min_size(vec2(26.0, 24.0)).selected(selected).frame(selected);
    ui.add(b).on_hover_text(tip)
}

fn labeled_combo<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, label: &str, current: T, options: &[(T, &str)]) -> Option<T> {
    let mut out = None;
    let cur = options.iter().find(|o| o.0 == current).map(|o| o.1).unwrap_or("");
    egui::Frame::new().fill(BG2).stroke(Stroke::new(1.0, theme::LINE2)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(10.5).color(TX2));
            egui::ComboBox::from_id_salt(id).selected_text(RichText::new(cur).size(10.5).color(TX0)).width(96.0).show_ui(ui, |ui| {
                for (v, l) in options {
                    if ui.selectable_label(*v == current, *l).clicked() {
                        out = Some(*v);
                    }
                }
            });
        });
    });
    out
}

pub fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    egui::Panel::top("toolbar").exact_size(36.0).frame(egui::Frame::new().fill(BG1).inner_margin(egui::Margin::symmetric(8, 0)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (t, icon) in [(Tool::Select, "↖"), (Tool::Pan, "✋"), (Tool::Device, "▣"), (Tool::Link, "⟋"), (Tool::Text, "T"), (Tool::Boundary, "⬚")] {
                if tool_button(ui, app.tool == t, icon, &format!("{} ({})", tool_label(t), Cmd::Tool(t).shortcut())).clicked() {
                    app.tool = t;
                }
            }
            if tool_button(ui, false, "⛶", "Fit to window (F)").clicked() {
                app.canvas.fit_pending = true;
            }
            ui.add_space(6.0);
            let algs: Vec<(Algorithm, &str)> = Algorithm::ALL.iter().map(|a| (*a, a.label())).collect();
            if let Some(a) = labeled_combo(ui, "layout-alg", "Layout", app.layout_alg, &algs) {
                app.layout_alg = a;
                app.apply_layout(a, false);
            }
            if ui.add_enabled(app.sel.nodes.len() >= 2, egui::Button::new(RichText::new("Apply to selection").size(10.5))).on_hover_text("Lay out only the selected nodes").clicked() {
                let a = app.layout_alg;
                app.apply_layout(a, true);
            }
            let routes: Vec<(Routing, &str)> = Routing::ALL.iter().map(|r| (*r, r.label())).collect();
            if let Some(r) = labeled_combo(ui, "link-routing", "Links", app.doc.view().link_routing, &routes) {
                app.checkpoint();
                app.doc.view_mut().link_routing = r;
                app.touch();
            }
            if let Some(r) = labeled_combo(ui, "overlay-routing", "Overlay", app.doc.view().overlay_routing, &routes) {
                app.checkpoint();
                app.doc.view_mut().overlay_routing = r;
                app.touch();
            }
            ui.add_space(6.0);
            ui.separator();
            let multi = app.sel.nodes.len() >= 2;
            for (m, icon, tip) in [(0u8, "⫷", "Align left"), (1, "⫼", "Align centre"), (4, "⏛", "Align middle"), (6, "⇹", "Distribute horizontally")] {
                if ui.add_enabled(multi, egui::Button::new(RichText::new(icon).size(13.0)).frame(false).min_size(vec2(24.0, 24.0))).on_hover_text(tip).clicked() {
                    app.align(m);
                }
            }
            let any = !app.sel.is_empty();
            if ui.add_enabled(any, egui::Button::new(RichText::new("🔒").size(12.0)).frame(false).min_size(vec2(24.0, 24.0))).on_hover_text("Lock / unlock (Ctrl+L)").clicked() {
                let locked = app.sel.nodes.iter().all(|n| app.doc.view().nodes.get(n).map(|v| v.locked).unwrap_or(false));
                app.set_lock(!locked);
            }
            if ui.add_enabled(multi, egui::Button::new(RichText::new("⊟").size(13.0)).frame(false).min_size(vec2(24.0, 24.0))).on_hover_text("Group (Ctrl+G)").clicked() {
                app.group_selection();
            }
            ui.separator();
            let tr_on = app.doc.view().overlay(Overlay::PathTrace) && app.trace.is_some();
            if tool_button(ui, tr_on, "〰", "Show path trace (Ctrl+T runs it)").clicked() {
                if app.trace.is_none() {
                    app.run_trace();
                } else {
                    let v = app.doc.view_mut();
                    let on = !v.overlay(Overlay::PathTrace);
                    v.overlays.insert(Overlay::PathTrace, on);
                }
            }
            let inf_on = app.doc.view().overlay(Overlay::Inferred);
            if tool_button(ui, inf_on, "✦", "Show inferred objects").clicked() {
                app.doc.view_mut().overlays.insert(Overlay::Inferred, !inf_on);
                app.touch();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.menu_button(RichText::new("Export ▾").size(11.0), |ui| {
                    for f in ExportFormat::ALL {
                        if ui.button(format!("{}…", f.label())).clicked() {
                            run(app, &ctx, Cmd::Export);
                            if let Some(d) = &mut app.export_dialog {
                                d.format = f;
                            }
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Save project (.tmap)").clicked() {
                        run(app, &ctx, Cmd::Save);
                        ui.close();
                    }
                });
                let imp = egui::Button::new(RichText::new("⬆ Import configs").size(11.0).color(TX0)).fill(Color32::from_rgb(0x1d, 0x2c, 0x42)).stroke(Stroke::new(1.0, Color32::from_rgb(0x2e, 0x4a, 0x72)));
                if ui.add_enabled(!app.backend.busy, imp).on_hover_text(backend_line(app, "import")).clicked() {
                    run(app, &ctx, Cmd::ImportConfigs);
                }
                // query box
                let w = (ui.available_width() - 20.0).clamp(160.0, 340.0);
                egui::Frame::new().fill(BG0).stroke(Stroke::new(1.0, theme::LINE2)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("⌕").size(13.0).color(TX2));
                        let r = ui.add(egui::TextEdit::singleline(&mut app.query).id(egui::Id::new("query-box")).hint_text("role:wan site:dc1 has:unresolved").desired_width(w - 60.0).font(theme::mono(10.5)).frame(egui::Frame::NONE));
                        if r.changed() {
                            app.run_query();
                        }
                        if !app.query.is_empty() {
                            let n = app.query_hits.as_ref().map(|h| h.len()).unwrap_or(0);
                            if ui.add(egui::Button::new(RichText::new(format!("{n} ✕")).size(9.5).color(TX2)).frame(false)).on_hover_text("Clear").clicked() {
                                app.query.clear();
                                app.query_hits = None;
                            }
                        } else {
                            ui.label(RichText::new("Ctrl+F").size(9.0).color(TX3));
                        }
                    });
                });
            });
        });
    });
}

// =============================================================== view tabs

pub fn view_tabs(app: &mut App, ui: &mut egui::Ui) {
    let h = 30.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BG1);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 2.0;
    let mut activate = None;
    let mut close = None;
    let n = app.doc.views.len();
    for i in 0..n {
        let v = &app.doc.views[i];
        let active = i == app.doc.active_view;
        let marker = view_marker(v);
        let resp = egui::Frame::new()
            .fill(if active { BG0 } else { BG1 })
            .stroke(if active { Stroke::new(1.0, LINE) } else { Stroke::NONE })
            .corner_radius(egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 })
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 8.0), egui::Sense::hover());
                    for (k, c) in marker.iter().enumerate() {
                        let x = r.left() + k as f32 * 6.0;
                        ui.painter().hline(x..=x + 4.0, r.center().y, Stroke::new(2.0, *c));
                    }
                    if let Some((ri, buf)) = &mut app.renaming_view {
                        if *ri == i {
                            let te = ui.add(egui::TextEdit::singleline(buf).desired_width(140.0).font(egui::FontId::proportional(11.0)));
                            te.request_focus();
                            if te.lost_focus() {
                                let name = buf.trim().to_string();
                                app.renaming_view = None;
                                if !name.is_empty() {
                                    app.checkpoint();
                                    app.doc.views[i].name = name;
                                    app.touch();
                                }
                            }
                            return false;
                        }
                    }
                    let name = app.doc.views[i].name.clone();
                    let lr = ui.add(egui::Label::new(RichText::new(&name).size(11.0).color(if active { TX0 } else { TX2 })).sense(egui::Sense::click()));
                    if lr.double_clicked() {
                        app.renaming_view = Some((i, name));
                    } else if lr.clicked() {
                        activate = Some(i);
                    }
                    if n > 1 && ui.add(egui::Button::new(RichText::new("×").size(11.0).color(TX3)).frame(false)).on_hover_text("Close view").clicked() {
                        close = Some(i);
                    }
                    true
                })
            });
        let _ = resp;
    }
    if ui.add(egui::Button::new(RichText::new("+").size(13.0).color(TX2)).frame(false)).on_hover_text("New view (copy of current)").clicked() {
        app.add_view();
    }
    if let Some(i) = activate {
        app.set_active_view(i);
    }
    if let Some(i) = close {
        app.close_view(i);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let lm = app.doc.view().label_mode;
        let label = match lm {
            LabelMode::HostOnly => "host",
            LabelMode::HostAndMgmt => "host + mgmt",
            LabelMode::HostAndModel => "host + model",
        };
        ui.menu_button(RichText::new(label).size(10.5).color(TX0), |ui| {
            for (m, l) in [(LabelMode::HostOnly, "host"), (LabelMode::HostAndMgmt, "host + mgmt"), (LabelMode::HostAndModel, "host + model")] {
                if ui.radio(lm == m, l).clicked() {
                    app.doc.view_mut().label_mode = m;
                    app.touch();
                    ui.close();
                }
            }
        });
        ui.label(RichText::new("Labels:").size(10.5).color(TX2));
        ui.add_space(8.0);
        let snap = &app.doc.model.snapshot;
        if !snap.label.is_empty() {
            if let Some((s, Ok(d))) = &app.diff {
                let t = format!("compare ▸ {} change(s){}", d.added.len() + d.removed.len() + d.changed.len(), if s.fixture { " (fixture)" } else { "" });
                if ui.add(egui::Button::new(RichText::new(t).size(10.5).color(theme::LINK)).frame(false)).clicked() {
                    app.bottom_tab = crate::app::BottomTab::Diff;
                    app.show_bottom = true;
                }
            }
            ui.label(RichText::new(&snap.label).font(theme::mono(10.5)).color(TX0));
            ui.label(RichText::new("Snapshot").size(10.5).color(TX2));
        }
    });
}

fn view_marker(v: &View) -> Vec<Color32> {
    let t = tm_diagram::style::Theme::dark();
    let mut out = vec![];
    for l in [Layer::Physical, Layer::L3, Layer::Bgp, Layer::OverlayIpsec] {
        if v.layer(l).visible {
            out.push(theme::c32(t.layer_color(l)));
        }
    }
    out.truncate(3);
    if out.is_empty() {
        out.push(TX3);
    }
    out
}

// ============================================================== status bar

pub fn status_bar(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::bottom("statusbar").exact_size(22.0).frame(egui::Frame::new().fill(BG0).inner_margin(egui::Margin::symmetric(10, 0)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let small = |s: String, c: Color32| RichText::new(s).size(10.0).color(c);
            ui.label(small("● Local · offline".into(), theme::OK));
            let m = &app.doc.model;
            let inferred = m.devices.iter().filter(|d| d.origin == tm_model::Origin::Inferred).count() + m.links.iter().filter(|l| l.origin == tm_model::Origin::Inferred).count();
            if m.devices.is_empty() {
                ui.label(small(format!("{} nodes · {} edges (manual diagram)", app.doc.nodes.len(), app.doc.edges.len()), TX1));
            } else {
                ui.label(small(format!("{} devices · {} links · {} inferred", m.devices.len(), m.links.len(), inferred), TX1));
                let vendors = m.vendor_list();
                if !vendors.is_empty() {
                    ui.label(small(format!("Vendors {}", vendors.join(" · ")), TX2));
                }
                ui.label(small(format!("Parse coverage {:.1}%", m.snapshot.parse_coverage * 100.0), TX2));
            }
            if m.snapshot.is_fixture {
                ui.label(small("FIXTURE".into(), theme::FIXTURE)).on_hover_text("This model comes from the built-in fixture, not from a real import.");
            }
            if let Some((f, msg)) = &app.progress {
                ui.add(egui::ProgressBar::new(*f).desired_width(90.0).desired_height(8.0));
                ui.label(small(msg.clone(), TX1));
                if ui.small_button("Cancel").clicked() {
                    app.backend.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
            let sel = if app.sel.is_empty() {
                "Nothing selected".to_string()
            } else if app.sel.count() == 1 && app.sel.nodes.len() == 1 {
                let id = app.sel.nodes.iter().next().unwrap();
                format!("Selected {}", app.doc.node(id).map(|n| n.label.as_str()).unwrap_or(id))
            } else {
                format!("Selected {}", app.sel.count())
            };
            ui.label(small(sel, TX1));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(small("Ctrl+K commands".into(), TX3));
                let z = app.doc.view().camera.zoom;
                ui.label(small(format!("{:.0}%", z * 100.0), TX0));
                let mut lz = z.ln();
                if ui.add(egui::Slider::new(&mut lz, (0.05f32).ln()..=(6.0f32).ln()).show_value(false)).changed() {
                    app.doc.view_mut().camera.zoom = lz.exp();
                }
                let v = app.doc.view();
                ui.label(small(format!("Grid {} · Snap {} · Guides on", v.grid as i32, if v.snap { "on" } else { "off" }), TX2));
                let c = app.canvas.cursor_world;
                ui.label(small(format!("x {:>5.0}  y {:>5.0}", c.x, c.y), TX2));
                ui.label(small(format!("{:.1} ms", app.frame_ms), TX3)).on_hover_text("UI frame time");
            });
        });
    });
}

// ================================================================= dialogs

pub fn dialogs(app: &mut App, ctx: &egui::Context) {
    // ---- export
    if app.export_dialog.is_some() {
        let mut open = true;
        let mut go = false;
        egui::Window::new("Export").collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            let d = app.export_dialog.as_mut().unwrap();
            egui::Grid::new("export-grid").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                ui.label("Format");
                ui.horizontal(|ui| {
                    for f in ExportFormat::ALL {
                        ui.selectable_value(&mut d.format, f, f.label());
                    }
                });
                ui.end_row();
                ui.label("Theme");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.light, false, "Dark");
                    ui.selectable_value(&mut d.light, true, "Light (print)");
                });
                ui.end_row();
                if matches!(d.format, ExportFormat::Png | ExportFormat::Jpeg) {
                    ui.label("Scale");
                    ui.add(egui::Slider::new(&mut d.scale, 1.0..=4.0).step_by(0.5).suffix("×"));
                    ui.end_row();
                }
                ui.label("Options");
                ui.vertical(|ui| {
                    ui.add_enabled(matches!(d.format, ExportFormat::Png | ExportFormat::Svg), egui::Checkbox::new(&mut d.transparent, "Transparent background"));
                    ui.checkbox(&mut d.selection_only, "Selection only");
                    ui.checkbox(&mut d.grid, "Include grid");
                    ui.checkbox(&mut d.include_trace, "Include path-trace highlight");
                });
                ui.end_row();
            });
            ui.label(RichText::new(format!("View: {}", app.doc.view().name)).size(10.0).color(TX2));
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Export…").color(TX0)).clicked() {
                    go = true;
                }
            });
        });
        if go {
            file_action(app, FileAction::Export);
        }
        if !open {
            app.export_dialog = None;
        }
    }

    // ---- in-app path prompt (non-Windows)
    if let Some(fp) = &mut app.file_prompt {
        let mut done: Option<bool> = None;
        egui::Window::new(fp.title.clone()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -80.0)).show(ctx, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut fp.path).desired_width(460.0).font(theme::mono(11.0)));
            r.request_focus();
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = Some(true);
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(true) => {
                let fp = app.file_prompt.take().unwrap();
                let paths: Vec<PathBuf> = fp.path.split(';').map(|s| PathBuf::from(s.trim())).filter(|p| !p.as_os_str().is_empty()).collect();
                complete_file_action(app, fp.action, paths);
            }
            Some(false) => app.file_prompt = None,
            None => {}
        }
    }

    // ---- command palette
    if let Some(mut q) = app.palette.clone() {
        let mut run_cmd = None;
        let mut close = false;
        egui::Area::new(egui::Id::new("palette")).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 80.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(BG2).stroke(Stroke::new(1.0, theme::LINE2)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                ui.set_width(480.0);
                let r = ui.add(egui::TextEdit::singleline(&mut q).hint_text("Type a command…").desired_width(f32::INFINITY).font(egui::FontId::proportional(13.0)));
                r.request_focus();
                let ql = q.to_lowercase();
                let cmds: Vec<Cmd> = Cmd::all().into_iter().filter(|c| ql.split_whitespace().all(|w| c.label().to_lowercase().contains(w))).take(12).collect();
                ui.add_space(4.0);
                for (i, c) in cmds.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let sel = i == 0;
                        if ui.selectable_label(sel, c.label()).clicked() {
                            run_cmd = Some(*c);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(c.shortcut()).font(theme::mono(9.5)).color(TX3));
                        });
                    });
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    run_cmd = cmds.first().copied();
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
        });
        if let Some(c) = run_cmd {
            app.palette = None;
            run(app, ctx, c);
        } else if close {
            app.palette = None;
        } else {
            app.palette = Some(q);
        }
    }

    // ---- help
    if app.show_help {
        let mut open = true;
        egui::Window::new("Shortcuts & help").open(&mut open).default_width(520.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                ui.label(RichText::new("Canvas").font(theme::bold(12.0)));
                for (k, d) in [
                    ("Wheel / pinch", "Zoom at pointer"),
                    ("Shift+wheel, middle/right drag, Space+drag", "Pan"),
                    ("Drag on empty canvas", "Marquee select (Shift adds)"),
                    ("Alt+drag from a device", "Draw a link"),
                    ("Double-click device / link / boundary", "Rename / edit label"),
                    ("Double-click empty canvas", "Drop a device of the current type"),
                    ("Drag a selected link's handles", "Bend it (waypoints / Bézier controls)"),
                    ("Double-click a waypoint", "Remove it"),
                    ("Alt while dragging", "Disable snapping / move boundary without contents"),
                    ("Arrow keys", "Nudge selection by grid (Shift: 1 unit)"),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized(vec2(250.0, 16.0), egui::Label::new(RichText::new(k).font(theme::mono(10.0)).color(TX1)));
                        ui.label(RichText::new(d).size(10.5).color(TX2));
                    });
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Commands").font(theme::bold(12.0)));
                for c in Cmd::all() {
                    if !c.shortcut().is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_sized(vec2(110.0, 16.0), egui::Label::new(RichText::new(c.shortcut()).font(theme::mono(10.0)).color(TX1)));
                            ui.label(RichText::new(c.label()).size(10.5).color(TX2));
                        });
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Query language").font(theme::bold(12.0)));
                ui.label(RichText::new("role:  site:  vendor:  os:  vrf:  ip:  origin:  has:unresolved|issue|error|warn|notes  — prefix '-' negates; terms are ANDed.").size(10.5).color(TX2));
            });
        });
        app.show_help = open;
    }

    // ---- about
    if app.show_about {
        let mut open = true;
        egui::Window::new("About Topology Mapper").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.label(RichText::new(format!("Topology Mapper {}", env!("CARGO_PKG_VERSION"))).font(theme::bold(13.0)));
            ui.label("Offline network diagramming and reconstruction.");
            ui.add_space(6.0);
            ui.label(RichText::new("Backends").font(theme::bold(11.0)));
            for (cap, i) in &app.backend.infos {
                let c = if i.is_fixture { theme::FIXTURE } else { theme::OK };
                ui.label(RichText::new(format!("{cap:<11} {} {}{}", i.name, i.version, if i.is_fixture { "  FIXTURE" } else { "" })).font(theme::mono(10.0)).color(c));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Fonts: Inter, JetBrains Mono (SIL OFL 1.1). Icons: Material Design Icons (Apache-2.0). See licenses/ next to the executable.").size(10.0).color(TX2));
        });
        app.show_about = open;
    }

    let _ = TX3;
    let _ = ACC;
}
