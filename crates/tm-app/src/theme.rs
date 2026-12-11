//! UI chrome styling (dark graphite, dense) and font setup.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle};
use std::sync::Arc;
use tm_diagram::doc::Color;

pub const BG0: Color32 = Color32::from_rgb(0x0f, 0x12, 0x17);
pub const BG1: Color32 = Color32::from_rgb(0x15, 0x1a, 0x21);
pub const BG2: Color32 = Color32::from_rgb(0x1b, 0x21, 0x2a);
pub const BG3: Color32 = Color32::from_rgb(0x23, 0x2a, 0x35);
pub const LINE: Color32 = Color32::from_rgb(0x2b, 0x34, 0x40);
pub const LINE2: Color32 = Color32::from_rgb(0x38, 0x43, 0x53);
pub const TX0: Color32 = Color32::from_rgb(0xe7, 0xec, 0xf3);
pub const TX1: Color32 = Color32::from_rgb(0xb8, 0xc2, 0xcf);
pub const TX2: Color32 = Color32::from_rgb(0x85, 0x92, 0xa3);
pub const TX3: Color32 = Color32::from_rgb(0x5f, 0x6b, 0x7b);
pub const ACC: Color32 = Color32::from_rgb(0x3d, 0x8b, 0xfd);
pub const SEL_BG: Color32 = Color32::from_rgb(0x1f, 0x33, 0x52);
pub const ERR: Color32 = Color32::from_rgb(0xf0, 0x52, 0x4f);
pub const WARN: Color32 = Color32::from_rgb(0xe8, 0xb2, 0x3a);
pub const INFO: Color32 = Color32::from_rgb(0x6a, 0xa7, 0xff);
pub const OK: Color32 = Color32::from_rgb(0x4f, 0xbf, 0x7a);
pub const INF: Color32 = Color32::from_rgb(0xe0, 0xa0, 0x60);
pub const LINK: Color32 = Color32::from_rgb(0x7f, 0xb0, 0xff);
pub const FIXTURE: Color32 = Color32::from_rgb(0xd9, 0x8b, 0x3a);

pub fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0[0], c.0[1], c.0[2], c.0[3])
}

pub const SEMIBOLD: &str = "semibold";

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn prop(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(tm_diagram::export::INTER_REGULAR)));
    fonts.font_data.insert("inter-semibold".into(), Arc::new(FontData::from_static(tm_diagram::export::INTER_SEMIBOLD)));
    fonts.font_data.insert("jbmono".into(), Arc::new(FontData::from_static(tm_diagram::export::JETBRAINS_MONO)));
    let prop_fallbacks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut p = vec!["inter".to_string()];
    p.extend(prop_fallbacks.clone());
    fonts.families.insert(FontFamily::Proportional, p);
    let mut b = vec!["inter-semibold".to_string()];
    b.extend(prop_fallbacks.clone());
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), b);
    let mut m = vec!["jbmono".to_string()];
    m.extend(fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Monospace, m);
    ctx.set_fonts(fonts);

    let mut style = (*ctx.global_style()).clone();
    style.text_styles = [
        (TextStyle::Small, prop(9.5)),
        (TextStyle::Body, prop(11.0)),
        (TextStyle::Button, prop(11.0)),
        (TextStyle::Heading, bold(14.0)),
        (TextStyle::Monospace, mono(10.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(6.0, 3.0);
    style.spacing.button_padding = egui::vec2(6.0, 2.0);
    style.spacing.interact_size = egui::vec2(20.0, 20.0);
    style.spacing.menu_margin = Margin::same(4);
    style.spacing.window_margin = Margin::same(8);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;
    style.interaction.tooltip_delay = 0.35;
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG1;
    v.window_fill = BG2;
    v.extreme_bg_color = BG0;
    v.faint_bg_color = BG2;
    v.code_bg_color = BG0;
    v.window_stroke = Stroke::new(1.0, LINE2);
    v.window_corner_radius = CornerRadius::same(5);
    v.menu_corner_radius = CornerRadius::same(4);
    v.selection.bg_fill = Color32::from_rgb(0x24, 0x3a, 0x5e);
    v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(0xcf, 0xe2, 0xff));
    v.hyperlink_color = LINK;
    v.override_text_color = None;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG1;
    w.noninteractive.weak_bg_fill = BG1;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TX1);
    w.noninteractive.corner_radius = CornerRadius::same(4);
    w.inactive.bg_fill = BG2;
    w.inactive.weak_bg_fill = BG2;
    w.inactive.bg_stroke = Stroke::new(1.0, LINE2);
    w.inactive.fg_stroke = Stroke::new(1.0, TX1);
    w.inactive.corner_radius = CornerRadius::same(4);
    w.hovered.bg_fill = BG3;
    w.hovered.weak_bg_fill = BG3;
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x4a, 0x58, 0x6c));
    w.hovered.fg_stroke = Stroke::new(1.0, TX0);
    w.hovered.corner_radius = CornerRadius::same(4);
    w.active.bg_fill = Color32::from_rgb(0x24, 0x32, 0x46);
    w.active.weak_bg_fill = Color32::from_rgb(0x24, 0x32, 0x46);
    w.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x34, 0x50, 0x7a));
    w.active.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xcf, 0xe2, 0xff));
    w.active.corner_radius = CornerRadius::same(4);
    w.open = w.active;
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_global_style(style);
}
