//! Keyboard shortcuts (see `chrome::Cmd::shortcut` for the user-facing list).

use crate::app::{App, Tool};
use crate::chrome::{run, Cmd};
use eframe::egui::{self, Key, Modifiers};
use tm_diagram::doc::Pos;

pub fn handle(app: &mut App, ctx: &egui::Context) {
    let typing = ctx.egui_wants_keyboard_input() || app.editing_label.is_some() || app.editing_text.is_some() || app.palette.is_some() || app.file_prompt.is_some();
    let mut cmds: Vec<Cmd> = vec![];
    let mut nudge = Pos::default();
    ctx.input_mut(|i| {
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        // global (work even while typing)
        if i.consume_key(c, Key::K) {
            cmds.push(Cmd::Palette);
        }
        if i.consume_key(c, Key::F) {
            cmds.push(Cmd::FocusSearch);
        }
        if i.consume_key(cs, Key::S) {
            cmds.push(Cmd::SaveAs);
        }
        if i.consume_key(c, Key::S) {
            cmds.push(Cmd::Save);
        }
        if i.consume_key(c, Key::O) {
            cmds.push(Cmd::Open);
        }
        if i.consume_key(c, Key::N) {
            cmds.push(Cmd::New);
        }
        if i.consume_key(c, Key::I) {
            cmds.push(Cmd::ImportConfigs);
        }
        if i.consume_key(c, Key::E) {
            cmds.push(Cmd::Export);
        }
        if i.consume_key(c, Key::Q) {
            cmds.push(Cmd::Quit);
        }
        if i.consume_key(Modifiers::NONE, Key::F1) {
            cmds.push(Cmd::Help);
        }
        if typing {
            return;
        }
        if i.consume_key(cs, Key::Z) || i.consume_key(c, Key::Y) {
            cmds.push(Cmd::Redo);
        }
        if i.consume_key(c, Key::Z) {
            cmds.push(Cmd::Undo);
        }
        let mut pasted = false;
        let mut copied = false;
        for e in &i.events {
            match e {
                egui::Event::Copy => copied = true,
                egui::Event::Cut => {
                    copied = true;
                    cmds.push(Cmd::Delete);
                }
                egui::Event::Paste(_) => pasted = true,
                _ => {}
            }
        }
        if i.consume_key(c, Key::C) {
            copied = true;
        }
        if i.consume_key(c, Key::V) {
            pasted = true;
        }
        if copied {
            cmds.insert(0, Cmd::Copy);
        }
        if pasted {
            cmds.push(Cmd::Paste);
        }
        if i.consume_key(c, Key::D) {
            cmds.push(Cmd::Duplicate);
        }
        if i.consume_key(c, Key::A) {
            cmds.push(Cmd::SelectAll);
        }
        if i.consume_key(cs, Key::G) {
            cmds.push(Cmd::Ungroup);
        }
        if i.consume_key(c, Key::G) {
            cmds.push(Cmd::Group);
        }
        if i.consume_key(cs, Key::L) {
            cmds.push(Cmd::Unlock);
        }
        if i.consume_key(c, Key::L) {
            cmds.push(Cmd::Lock);
        }
        if i.consume_key(c, Key::T) {
            cmds.push(Cmd::PathTrace);
        }
        if i.consume_key(c, Key::Num1) {
            cmds.push(Cmd::ToggleLeft);
        }
        if i.consume_key(c, Key::Num2) {
            cmds.push(Cmd::ToggleRight);
        }
        if i.consume_key(c, Key::Num3) {
            cmds.push(Cmd::ToggleBottom);
        }
        if i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace) {
            cmds.push(Cmd::Delete);
        }
        if i.modifiers.command || i.modifiers.alt {
            return;
        }
        for (k, cmd) in [
            (Key::V, Cmd::Tool(Tool::Select)),
            (Key::H, Cmd::Tool(Tool::Pan)),
            (Key::D, Cmd::Tool(Tool::Device)),
            (Key::L, Cmd::Tool(Tool::Link)),
            (Key::T, Cmd::Tool(Tool::Text)),
            (Key::B, Cmd::Tool(Tool::Boundary)),
            (Key::F, Cmd::Fit),
            (Key::Num1, Cmd::Zoom100),
            (Key::C, Cmd::Collapse),
            (Key::P, Cmd::Pin),
            (Key::Plus, Cmd::ZoomIn),
            (Key::Equals, Cmd::ZoomIn),
            (Key::Minus, Cmd::ZoomOut),
        ] {
            if i.consume_key(Modifiers::NONE, k) || i.consume_key(Modifiers::SHIFT, k) && matches!(k, Key::Plus | Key::Equals) {
                cmds.push(cmd);
            }
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            app.sel.clear();
            app.tool = Tool::Select;
            app.query_hits = None;
        }
        let step = |m: Modifiers| if m.shift { 1.0 } else { 8.0 };
        for (k, d) in [(Key::ArrowLeft, (-1.0, 0.0)), (Key::ArrowRight, (1.0, 0.0)), (Key::ArrowUp, (0.0, -1.0)), (Key::ArrowDown, (0.0, 1.0))] {
            for m in [Modifiers::NONE, Modifiers::SHIFT] {
                if i.consume_key(m, k) {
                    let s = step(m);
                    nudge = nudge + Pos::new(d.0 * s, d.1 * s);
                }
            }
        }
    });
    for c in cmds {
        if c == Cmd::Copy {
            app.copy();
            let n = app.clipboard.as_ref().map(|c| c.nodes.iter().map(|n| n.0.label.clone()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
            ctx.copy_text(n);
            continue;
        }
        run(app, ctx, c);
    }
    if nudge != Pos::default() && !app.sel.is_empty() {
        nudge_selection(app, nudge);
    }
}

fn nudge_selection(app: &mut App, d: Pos) {
    app.checkpoint();
    let sel = app.sel.clone();
    let v = app.doc.view_mut();
    for n in &sel.nodes {
        if let Some(nv) = v.nodes.get_mut(n) {
            if !nv.locked {
                nv.pos = nv.pos + d;
            }
        }
    }
    for t in v.texts.iter_mut().filter(|t| sel.texts.contains(&t.id) && !t.locked) {
        t.pos = t.pos + d;
    }
    for b in v.boundaries.iter_mut().filter(|b| sel.boundaries.contains(&b.id) && !b.locked) {
        b.rect.x += d.x;
        b.rect.y += d.y;
    }
    app.touch();
}
