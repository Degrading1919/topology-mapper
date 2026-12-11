//! Visual language: the single source of truth for colours, stroke widths,
//! dash patterns and sizes. Used by the interactive canvas and by every
//! exporter, so screen and export always match.

use crate::doc::*;
use tm_model::{Layer, Origin, Severity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub kind: ThemeKind,
    pub canvas: Color,
    pub grid_minor: Color,
    pub grid_major: Color,
    pub tile_fill: Color,
    pub tile_stroke: Color,
    pub tile_fill_inferred: Color,
    pub tile_fill_external: Color,
    pub glyph: Color,
    pub glyph_inferred: Color,
    pub glyph_external: Color,
    pub label: Color,
    pub label_inferred: Color,
    pub label_external: Color,
    pub sublabel: Color,
    pub halo: Color,
    pub badge_fill: Color,
    pub badge_text: Color,
    pub pill_fill: Color,
    pub pill_stroke: Color,
    pub pill_text: Color,
    pub port_text: Color,
    pub physical: Color,
    pub physical_warn: Color,
    pub ha: Color,
    pub inferred: Color,
    pub external: Color,
    pub bgp: Color,
    pub igp: Color,
    pub l3: Color,
    pub l2: Color,
    pub ipsec: Color,
    pub vxlan: Color,
    pub mgmt: Color,
    pub path: Color,
    pub select: Color,
    pub err: Color,
    pub warn: Color,
    pub info: Color,
    pub sticky_fill: Color,
    pub sticky_stroke: Color,
    pub sticky_bar: Color,
    pub sticky_text: Color,
    pub lock: Color,
    pub count_fill: Color,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            kind: ThemeKind::Dark,
            canvas: Color::hex(0x0f1217),
            grid_minor: Color::hex(0x232b36),
            grid_major: Color::hex(0x2e3846),
            tile_fill: Color::hex(0x222a35),
            tile_stroke: Color::hex(0x3b4758),
            tile_fill_inferred: Color::hex(0x1e1a15),
            tile_fill_external: Color::hex(0x171b21),
            glyph: Color::hex(0xd0dbe8),
            glyph_inferred: Color::hex(0xe0a060),
            glyph_external: Color::hex(0x8792a1),
            label: Color::hex(0xe7ecf3),
            label_inferred: Color::hex(0xe9b27a),
            label_external: Color::hex(0xa6b0bd),
            sublabel: Color::hex(0x7f8b9b),
            halo: Color::hex(0x0f1217),
            badge_fill: Color::hex(0x2e3847),
            badge_text: Color::hex(0xaebdd0),
            pill_fill: Color::hex(0x141920),
            pill_stroke: Color::hex(0x2b3440),
            pill_text: Color::hex(0xa9b4c3),
            port_text: Color::hex(0xb9c6d6),
            physical: Color::hex(0x7d899b),
            physical_warn: Color::hex(0xc9a24a),
            ha: Color::hex(0x6b7686),
            inferred: Color::hex(0xb77a3c),
            external: Color::hex(0x5c6675),
            bgp: Color::hex(0xf08a3a),
            igp: Color::hex(0x4fbf7a),
            l3: Color::hex(0x6aa7ff),
            l2: Color::hex(0xc9b458),
            ipsec: Color::hex(0xa77cf2),
            vxlan: Color::hex(0x2fb8a6),
            mgmt: Color::hex(0x6fc7b9),
            path: Color::hex(0x36d7ff),
            select: Color::hex(0x3d8bfd),
            err: Color::hex(0xf0524f),
            warn: Color::hex(0xe8b23a),
            info: Color::hex(0x6aa7ff),
            sticky_fill: Color::hex(0x2a2617),
            sticky_stroke: Color::hex(0x5c5226),
            sticky_bar: Color::hex(0xe8c66a),
            sticky_text: Color::hex(0xd8cfa8),
            lock: Color::hex(0xe8c66a),
            count_fill: Color::hex(0x3d8bfd),
        }
    }

    /// Print / export friendly light theme.
    pub fn light() -> Self {
        Self {
            kind: ThemeKind::Light,
            canvas: Color::hex(0xffffff),
            grid_minor: Color::hex(0xe9edf2),
            grid_major: Color::hex(0xd6dde6),
            tile_fill: Color::hex(0xf3f6fa),
            tile_stroke: Color::hex(0x8a99ad),
            tile_fill_inferred: Color::hex(0xfff6ea),
            tile_fill_external: Color::hex(0xf6f7f9),
            glyph: Color::hex(0x24364d),
            glyph_inferred: Color::hex(0xb5651d),
            glyph_external: Color::hex(0x7a8594),
            label: Color::hex(0x111821),
            label_inferred: Color::hex(0xa0561a),
            label_external: Color::hex(0x5b6573),
            sublabel: Color::hex(0x5d6a7b),
            halo: Color::hex(0xffffff),
            badge_fill: Color::hex(0xdfe5ee),
            badge_text: Color::hex(0x2b3a4f),
            pill_fill: Color::hex(0xffffff),
            pill_stroke: Color::hex(0xc5cfdb),
            pill_text: Color::hex(0x3b4756),
            port_text: Color::hex(0x2b3a4f),
            physical: Color::hex(0x5d6878),
            physical_warn: Color::hex(0xb7861c),
            ha: Color::hex(0x8a94a3),
            inferred: Color::hex(0xc0742a),
            external: Color::hex(0x9aa3af),
            bgp: Color::hex(0xd8661c),
            igp: Color::hex(0x2f9a5b),
            l3: Color::hex(0x2f6fd6),
            l2: Color::hex(0x9c8a1f),
            ipsec: Color::hex(0x7d4fd6),
            vxlan: Color::hex(0x168f80),
            mgmt: Color::hex(0x2f9184),
            path: Color::hex(0x0096c7),
            select: Color::hex(0x2a6fdb),
            err: Color::hex(0xd93a37),
            warn: Color::hex(0xc8920f),
            info: Color::hex(0x2f6fd6),
            sticky_fill: Color::hex(0xfff6d6),
            sticky_stroke: Color::hex(0xe0cf8a),
            sticky_bar: Color::hex(0xd9a913),
            sticky_text: Color::hex(0x4d4325),
            lock: Color::hex(0xb7861c),
            count_fill: Color::hex(0x2a6fdb),
        }
    }

    pub fn of(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Light => Self::light(),
        }
    }

    pub fn severity(&self, s: Severity) -> Color {
        match s {
            Severity::Error => self.err,
            Severity::Warn => self.warn,
            Severity::Info => self.info,
        }
    }

    pub fn layer_color(&self, l: Layer) -> Color {
        match l {
            Layer::Physical | Layer::Lag => self.physical,
            Layer::L2 => self.l2,
            Layer::L3 => self.l3,
            Layer::Igp => self.igp,
            Layer::Bgp => self.bgp,
            Layer::OverlayIpsec => self.ipsec,
            Layer::OverlayVxlan => self.vxlan,
            Layer::Management => self.mgmt,
        }
    }
}

/// Node tile size in world units.
pub const NODE_SIZE: f32 = 36.0;
pub const LABEL_SIZE: f32 = 10.5;
pub const SUBLABEL_SIZE: f32 = 8.6;
pub const PORT_SIZE: f32 = 8.5;
pub const GROUP_TITLE_SIZE: f32 = 9.5;

/// Resolved stroke style for an edge.
#[derive(Clone, Debug)]
pub struct EdgeStyle {
    pub color: Color,
    pub width: f32,
    /// Dash pattern in world units (on, off, on, off...). Empty = solid.
    pub dash: Vec<f32>,
    /// Draw as a LAG (thick stroke with a canvas-coloured core line).
    pub lag: bool,
    pub round_cap: bool,
}

pub fn speed_width(mbps: Option<u64>) -> f32 {
    match mbps.unwrap_or(1000) {
        s if s >= 100_000 => 2.6,
        s if s >= 40_000 => 2.0,
        s if s >= 10_000 => 1.5,
        _ => 1.1,
    }
}

pub fn edge_style(t: &Theme, e: &EdgeDef, external: bool) -> EdgeStyle {
    let w = e.width;
    let mut s = match (e.kind, e.layer) {
        (EdgeKind::Ha, _) => EdgeStyle { color: t.ha, width: 1.0, dash: vec![2.0, 3.0], lag: false, round_cap: false },
        (_, Layer::Bgp) => EdgeStyle { color: t.bgp, width: 1.2, dash: vec![1.5, 3.0], lag: false, round_cap: true },
        (_, Layer::Igp) => EdgeStyle { color: t.igp, width: 1.3, dash: vec![4.0, 3.0], lag: false, round_cap: false },
        (_, Layer::OverlayIpsec) => EdgeStyle { color: t.ipsec, width: 1.4, dash: vec![7.0, 3.0, 1.5, 3.0], lag: false, round_cap: false },
        (_, Layer::OverlayVxlan) => EdgeStyle { color: t.vxlan, width: 1.4, dash: vec![5.0, 3.0], lag: false, round_cap: false },
        (_, Layer::L2) => EdgeStyle { color: t.l2, width: 1.3, dash: vec![4.0, 2.0], lag: false, round_cap: false },
        (_, Layer::L3) => EdgeStyle { color: t.l3, width: 1.3, dash: vec![], lag: false, round_cap: false },
        (_, Layer::Management) => EdgeStyle { color: t.mgmt, width: 1.0, dash: vec![2.0, 2.0], lag: false, round_cap: false },
        (_, Layer::Lag) => EdgeStyle { color: t.physical, width: speed_width(e.speed_mbps) + 2.4, dash: vec![], lag: true, round_cap: false },
        (_, Layer::Physical) => EdgeStyle {
            color: if e.warn { t.physical_warn } else { t.physical },
            width: speed_width(e.speed_mbps),
            dash: vec![],
            lag: e.members > 1,
            round_cap: false,
        },
    };
    if s.lag && e.layer == Layer::Physical {
        s.width += 2.4;
    }
    if e.origin == Origin::Inferred && matches!(e.kind, EdgeKind::Link) {
        s.color = t.inferred;
        s.dash = vec![6.0, 4.0];
        s.lag = false;
        s.width = s.width.max(1.1);
    }
    if external && matches!(e.kind, EdgeKind::Link) && e.origin != Origin::Inferred {
        s.color = t.external;
        s.dash = vec![3.0, 3.0];
        s.width = 1.2;
    }
    if let Some(w) = w {
        s.width = w;
    }
    s
}

/// Is the edge drawn as an overlay (curved by default)?
pub fn is_overlay(e: &EdgeDef) -> bool {
    matches!(e.kind, EdgeKind::Session | EdgeKind::Tunnel)
        || matches!(e.layer, Layer::Bgp | Layer::Igp | Layer::OverlayIpsec | Layer::OverlayVxlan)
}

pub fn origin_colors(t: &Theme, o: Origin) -> (Color, Color, Color, Color) {
    // (tile fill, tile stroke, glyph, label)
    match o {
        Origin::Inferred => (t.tile_fill_inferred, t.inferred, t.glyph_inferred, t.label_inferred),
        Origin::External => (t.tile_fill_external, t.external, t.glyph_external, t.label_external),
        _ => (t.tile_fill, t.tile_stroke, t.glyph, t.label),
    }
}
