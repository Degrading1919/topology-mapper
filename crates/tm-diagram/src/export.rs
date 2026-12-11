//! Export: SVG (hand-written, real text, layers as `<g>`), and PNG / JPEG /
//! PDF produced from that SVG with resvg / svg2pdf (pure Rust, offline).

use crate::doc::*;
use crate::glyph::{self, Prim};
use crate::scene::*;
use crate::style::*;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::Arc;
use tm_model::{Origin, Severity};

pub const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.otf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.otf");
pub const JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ExportFormat {
    Svg,
    Png,
    Jpeg,
    Pdf,
}
impl ExportFormat {
    pub const ALL: [ExportFormat; 4] = [ExportFormat::Png, ExportFormat::Jpeg, ExportFormat::Svg, ExportFormat::Pdf];
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Svg => "svg",
            ExportFormat::Png => "png",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::Pdf => "pdf",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Svg => "SVG (vector)",
            ExportFormat::Png => "PNG",
            ExportFormat::Jpeg => "JPEG",
            ExportFormat::Pdf => "PDF (vector)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub theme: ThemeKind,
    /// Raster scale factor (1 = 1 px per world unit).
    pub scale: f32,
    /// Transparent background (PNG/SVG only).
    pub transparent: bool,
    /// Only these node ids (and edges between them), or everything.
    pub selection: Option<HashSet<String>>,
    pub margin: f32,
    pub grid: bool,
    /// Edge indices (into doc.edges) to highlight as path trace.
    pub path_edges: HashSet<usize>,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self { theme: ThemeKind::Dark, scale: 2.0, transparent: false, selection: None, margin: 24.0, grid: false, path_edges: HashSet::new() }
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn col(c: Color) -> String {
    c.to_hex()
}
fn op(c: Color) -> String {
    if c.0[3] == 255 {
        String::new()
    } else {
        format!(" stroke-opacity=\"{:.3}\"", c.alpha_f())
    }
}
fn fop(c: Color) -> String {
    if c.0[3] == 255 {
        String::new()
    } else {
        format!(" fill-opacity=\"{:.3}\"", c.alpha_f())
    }
}

pub fn geom_d(g: &Geom) -> String {
    match g {
        Geom::Poly(p) => {
            let mut s = String::new();
            for (i, q) in p.iter().enumerate() {
                let _ = write!(s, "{}{:.1},{:.1} ", if i == 0 { "M" } else { "L" }, q.x, q.y);
            }
            s
        }
        Geom::Cubic([a, b, c, d]) => format!("M{:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}", a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y),
    }
}

/// Renders a view as a standalone SVG document.
pub fn to_svg(doc: &Document, view: &View, issues: &HashMap<String, Severity>, opt: &ExportOptions) -> String {
    let theme = Theme::of(opt.theme);
    let mut scene = build_scene(&SceneInput { doc, view, theme: &theme, issues, pos_override: None });
    if let Some(sel) = &opt.selection {
        let keep: HashSet<usize> = scene.nodes.iter().enumerate().filter(|(_, n)| sel.contains(&n.id)).map(|(i, _)| i).collect();
        scene.edges.retain(|e| keep.contains(&e.a) && keep.contains(&e.b));
        let mut remap = HashMap::new();
        let mut nodes = vec![];
        for (i, n) in scene.nodes.into_iter().enumerate() {
            if keep.contains(&i) {
                remap.insert(i, nodes.len());
                nodes.push(n);
            }
        }
        for e in &mut scene.edges {
            e.a = remap[&e.a];
            e.b = remap[&e.b];
        }
        scene.nodes = nodes;
    }
    let mut bounds = scene.nodes.iter().map(|n| n.bounds()).reduce(|a, b| a.union(&b));
    let boundaries: Vec<&Boundary> = view
        .boundaries
        .iter()
        .filter(|b| opt.selection.is_none() || scene.nodes.iter().any(|n| b.rect.contains(n.pos)))
        .collect();
    for b in &boundaries {
        bounds = Some(bounds.map_or(b.rect, |x| x.union(&b.rect)));
    }
    let texts: Vec<&TextBox> = if view.overlay(Overlay::Annotations) && opt.selection.is_none() { view.texts.iter().collect() } else { vec![] };
    for t in &texts {
        let r = text_rect(t);
        bounds = Some(bounds.map_or(r, |x| x.union(&r)));
    }
    let b = bounds.unwrap_or(Rect::new(0.0, 0.0, 200.0, 120.0)).expand(opt.margin);
    let mut s = String::with_capacity(64 * 1024);
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="{:.1} {:.1} {:.1} {:.1}" width="{:.0}" height="{:.0}" font-family="Inter, 'Segoe UI', sans-serif">"#,
        b.x, b.y, b.w, b.h, b.w, b.h
    );
    let _ = writeln!(s, "<title>{}</title>", esc(&format!("{} — {}", doc.meta.title, view.name)));
    if !opt.transparent {
        let _ = writeln!(s, r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{}"/>"#, b.x, b.y, b.w, b.h, col(theme.canvas));
    }
    if opt.grid {
        let _ = writeln!(
            s,
            r#"<defs><pattern id="g" width="16" height="16" patternUnits="userSpaceOnUse"><circle cx="1" cy="1" r=".75" fill="{}"/></pattern></defs><rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="url(#g)"/>"#,
            col(theme.grid_minor), b.x, b.y, b.w, b.h
        );
    }
    // boundaries
    s.push_str("<g id=\"boundaries\">\n");
    for bd in &boundaries {
        let r = bd.rect;
        let _ = writeln!(
            s,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{}" fill="{}" fill-opacity="{}" stroke="{}" stroke-opacity="{}"{}/>"#,
            r.x, r.y, r.w, r.h,
            if bd.nested { 5 } else { 7 },
            col(bd.color),
            if bd.nested { 0.035 } else { 0.045 },
            col(bd.color),
            if bd.nested { 0.35 } else { 0.5 },
            if bd.dashed { " stroke-dasharray=\"5 4\"" } else { "" }
        );
        let fs = if bd.nested { 8.5 } else { GROUP_TITLE_SIZE };
        let _ = write!(
            s,
            r#"<text x="{:.1}" y="{:.1}" font-size="{}" font-weight="600" letter-spacing="0.8" fill="{}">{}"#,
            r.x + 9.0, r.y + if bd.nested { 14.0 } else { 15.0 }, fs, col(bd.color), esc(&bd.title)
        );
        if !bd.subtitle.is_empty() {
            let _ = write!(s, r#"<tspan dx="10" font-size="9" font-weight="400" letter-spacing="0" fill="{}">{}</tspan>"#, col(theme.sublabel), esc(&bd.subtitle));
        }
        s.push_str("</text>\n");
    }
    s.push_str("</g>\n");
    // path glow
    s.push_str("<g id=\"path-trace\">\n");
    for se in scene.edges.iter().filter(|e| opt.path_edges.contains(&e.edge)) {
        let _ = writeln!(s, r#"<path d="{}" fill="none" stroke="{}" stroke-width="9" stroke-opacity="0.22" stroke-linecap="round"/>"#, geom_d(&se.geom), col(theme.path));
    }
    s.push_str("</g>\n");
    // edges by layer
    let mut by_layer: std::collections::BTreeMap<tm_model::Layer, Vec<&SceneEdge>> = Default::default();
    for se in &scene.edges {
        by_layer.entry(doc.edges[se.edge].layer).or_default().push(se);
    }
    for (layer, list) in by_layer {
        let _ = writeln!(s, "<g id=\"layer-{}\">", format!("{layer:?}").to_lowercase());
        for se in list {
            let st = &se.style;
            let d = geom_d(&se.geom);
            let dash = if st.dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{}\"", st.dash.iter().map(|v| format!("{v}")).collect::<Vec<_>>().join(" ")) };
            let w = if se.bundled > 1 { st.width.max(2.6) } else { st.width };
            let _ = writeln!(
                s,
                r#"<path d="{}" fill="none" stroke="{}" stroke-width="{:.2}"{}{}{}/>"#,
                d, col(st.color), w, dash, op(st.color), if st.round_cap { " stroke-linecap=\"round\"" } else { "" }
            );
            if st.lag {
                let _ = writeln!(s, r#"<path d="{}" fill="none" stroke="{}" stroke-width="1.2"/>"#, d, col(theme.canvas));
            }
            if opt.path_edges.contains(&se.edge) {
                let _ = writeln!(s, r#"<path d="{}" fill="none" stroke="{}" stroke-width="2.4"/>"#, d, col(theme.path));
            }
        }
        s.push_str("</g>\n");
    }
    // labels
    s.push_str("<g id=\"edge-labels\" font-family=\"'JetBrains Mono', Consolas, monospace\">\n");
    for se in &scene.edges {
        let e = &doc.edges[se.edge];
        let l = poly_len(&se.flat);
        let mut label = e.label.clone();
        if se.bundled > 1 {
            label = format!("×{}", se.bundled);
        }
        if !label.is_empty() {
            let m = point_at(&se.flat, l / 2.0);
            pill_svg(&mut s, &theme, m, &label, se.style.color);
        }
        if view.overlay(Overlay::PortLabels) {
            if !e.a_port.is_empty() {
                let p = port_label_pos(&se.flat, scene.nodes[se.a].pos, true);
                pill_svg(&mut s, &theme, p, &e.a_port, theme.port_text);
            }
            if !e.b_port.is_empty() {
                let p = port_label_pos(&se.flat, scene.nodes[se.b].pos, false);
                pill_svg(&mut s, &theme, p, &e.b_port, if e.b_port == "?" { theme.inferred } else { theme.port_text });
            }
        }
        if e.warn {
            let m = point_at(&se.flat, l * 0.55);
            let _ = writeln!(s, r#"<circle cx="{:.1}" cy="{:.1}" r="6" fill="{}" stroke="{}"/><text x="{:.1}" y="{:.1}" font-size="8.5" font-weight="700" text-anchor="middle" fill="{}">!</text>"#, m.x, m.y, col(theme.pill_fill), col(theme.warn), m.x, m.y + 3.2, col(theme.warn));
        }
    }
    s.push_str("</g>\n");
    // nodes
    s.push_str("<g id=\"nodes\">\n");
    for n in &scene.nodes {
        node_svg(&mut s, doc, &theme, n);
    }
    s.push_str("</g>\n");
    // text boxes
    if !texts.is_empty() {
        s.push_str("<g id=\"annotations\">\n");
        for t in texts {
            text_svg(&mut s, &theme, t);
        }
        s.push_str("</g>\n");
    }
    s.push_str("</svg>\n");
    s
}

fn pill_svg(s: &mut String, t: &Theme, p: Pos, text: &str, color: Color) {
    let w = text.chars().count() as f32 * PORT_SIZE * 0.62 + 8.0;
    let _ = writeln!(
        s,
        r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="13" rx="2.5" fill="{}" stroke="{}" stroke-width="0.8"/><text x="{:.1}" y="{:.1}" font-size="{}" text-anchor="middle" fill="{}">{}</text>"#,
        p.x - w / 2.0, p.y - 6.5, w, col(t.pill_fill), col(t.pill_stroke), p.x, p.y + 3.0, PORT_SIZE, col(lighten_for_text(t, color)), esc(text)
    );
}

fn lighten_for_text(t: &Theme, c: Color) -> Color {
    if t.kind == ThemeKind::Light {
        return c;
    }
    let f = |v: u8| ((v as f32) * 0.6 + 255.0 * 0.4) as u8;
    Color([f(c.0[0]), f(c.0[1]), f(c.0[2]), 255])
}

pub fn prims_svg(s: &mut String, prims: &[Prim], cx: f32, cy: f32, size: f32, color: Color, width: f32) {
    let k = size / 32.0;
    let tx = |p: (f32, f32)| (cx + (p.0 - 16.0) * k, cy + (p.1 - 16.0) * k);
    for p in prims {
        match p {
            Prim::Poly { pts, closed, dashed } => {
                let mut d = String::new();
                for (i, q) in pts.iter().enumerate() {
                    let (x, y) = tx(*q);
                    let _ = write!(d, "{}{:.2},{:.2} ", if i == 0 { "M" } else { "L" }, x, y);
                }
                if *closed {
                    d.push('Z');
                }
                let _ = writeln!(
                    s,
                    r#"<path d="{}" fill="none" stroke="{}" stroke-width="{:.2}" stroke-linecap="round" stroke-linejoin="round"{}/>"#,
                    d, col(color), width, if *dashed { " stroke-dasharray=\"3 2\"" } else { "" }
                );
            }
            Prim::Dot { c, r } => {
                let (x, y) = tx(*c);
                let _ = writeln!(s, r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{}"/>"#, x, y, r * k, col(color));
            }
        }
    }
}

fn node_svg(s: &mut String, doc: &Document, t: &Theme, n: &SceneNode) {
    let (fill, stroke, glyph_c, label_c) = origin_colors(t, n.origin);
    let (x, y) = (n.pos.x, n.pos.y);
    let _ = writeln!(s, "<g id=\"node-{}\">", esc(&n.id));
    if n.is_cloud() {
        let size = cloud_size(n);
        let c = if n.origin == Origin::Inferred { t.inferred } else { t.external };
        let pts = glyph::cloud_pts();
        prims_svg(s, &[Prim::Poly { pts, closed: true, dashed: false }], x, y - 4.0, size, c, 1.6 * size / 32.0 * 0.55);
        let _ = writeln!(s, r#"<text x="{:.1}" y="{:.1}" font-size="11" font-weight="600" text-anchor="middle" fill="{}">{}</text>"#, x, y + 6.0, col(t.label), esc(&n.label));
        if !n.sublabel.is_empty() {
            let _ = writeln!(s, r#"<text x="{:.1}" y="{:.1}" font-size="9" text-anchor="middle" font-family="'JetBrains Mono', monospace" fill="{}">{}</text>"#, x, y + size * 0.4, col(t.sublabel), esc(&n.sublabel));
        }
        s.push_str("</g>\n");
        return;
    }
    let h = NODE_SIZE / 2.0;
    let dash = if matches!(n.origin, Origin::Inferred | Origin::External) { " stroke-dasharray=\"3.5 2.5\"" } else { "" };
    if n.count.is_some() {
        for (dx, dy) in [(8.0, -8.0), (4.0, -4.0)] {
            let _ = writeln!(s, r#"<rect x="{:.1}" y="{:.1}" width="{}" height="{}" rx="6" fill="{}" stroke="{}"/>"#, x - h + dx, y - h + dy, NODE_SIZE, NODE_SIZE, col(fill), col(stroke));
        }
    }
    let _ = writeln!(
        s,
        r#"<rect x="{:.1}" y="{:.1}" width="{}" height="{}" rx="6" fill="{}" stroke="{}" stroke-width="{}"{}/>"#,
        x - h, y - h, NODE_SIZE, NODE_SIZE, col(fill), col(stroke), if n.origin == Origin::Inferred { 1.2 } else { 1.0 }, dash
    );
    match &n.icon {
        IconRef::Custom(id) => {
            if let Some(ic) = doc.icons.iter().find(|i| &i.id == id) {
                let mime = if ic.format == "svg" { "image/svg+xml" } else { "image/png" };
                let _ = writeln!(s, r#"<image x="{:.1}" y="{:.1}" width="28" height="28" xlink:href="data:{};base64,{}"/>"#, x - 14.0, y - 14.0, mime, ic.data_b64);
            }
        }
        IconRef::Glyph(role) => prims_svg(s, &glyph::glyph(*role), x, y, 28.0, glyph_c, 1.4),
        IconRef::Library(name) => {
            let role = crate::library::role_for(name);
            prims_svg(s, &glyph::glyph(role), x, y, 28.0, glyph_c, 1.4)
        }
    }
    if !n.badge.is_empty() {
        let _ = writeln!(
            s,
            r#"<rect x="{:.1}" y="{:.1}" width="17" height="11" rx="2" fill="{}" stroke="{}" stroke-width="1.5"/><text x="{:.1}" y="{:.1}" font-size="7.2" font-weight="700" text-anchor="middle" font-family="'JetBrains Mono', monospace" fill="{}">{}</text>"#,
            x + h - 12.0, y - h - 5.0, col(t.badge_fill), col(t.canvas), x + h - 3.5, y - h + 3.3, col(t.badge_text), esc(&n.badge)
        );
    }
    if let Some(c) = n.count {
        let _ = writeln!(
            s,
            r##"<rect x="{:.1}" y="{:.1}" width="22" height="13" rx="6.5" fill="{}"/><text x="{:.1}" y="{:.1}" font-size="8.5" font-weight="700" text-anchor="middle" fill="#ffffff">×{}</text>"##,
            x - h - 6.0, y + h - 9.0, col(t.count_fill), x - h + 5.0, y + h + 1.0, c
        );
    }
    if let Some(sev) = n.issue {
        let c = t.severity(sev);
        let _ = writeln!(
            s,
            r##"<circle cx="{:.1}" cy="{:.1}" r="6.2" fill="{}" stroke="{}" stroke-width="1.5"/><text x="{:.1}" y="{:.1}" font-size="8.5" font-weight="700" text-anchor="middle" fill="#111111">!</text>"##,
            x - h, y - h, col(c), col(t.canvas), x - h, y - h + 3.2
        );
    }
    let ly = y + h + 12.0;
    let _ = writeln!(
        s,
        r#"<text x="{:.1}" y="{:.1}" font-size="{}" font-weight="600" text-anchor="middle" fill="{}" stroke="{}" stroke-width="3" paint-order="stroke">{}</text>"#,
        x, ly, LABEL_SIZE, col(label_c), col(t.halo), esc(&n.label)
    );
    if !n.sublabel.is_empty() {
        let _ = writeln!(
            s,
            r#"<text x="{:.1}" y="{:.1}" font-size="{}" text-anchor="middle" font-family="'JetBrains Mono', monospace" fill="{}" stroke="{}" stroke-width="3" paint-order="stroke">{}</text>"#,
            x, ly + 11.5, SUBLABEL_SIZE, col(t.sublabel), col(t.halo), esc(&n.sublabel)
        );
    }
    s.push_str("</g>\n");
}

fn text_svg(s: &mut String, t: &Theme, tb: &TextBox) {
    let r = text_rect(tb);
    let family = tb.font_family.clone().unwrap_or_else(|| "Inter".into());
    let mut color = tb.color;
    match tb.style {
        TextStyle::Sticky => {
            let _ = writeln!(s, r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="3" fill="{}" stroke="{}"/><rect x="{:.1}" y="{:.1}" width="3" height="{:.1}" fill="{}"/>"#, r.x, r.y, r.w, r.h, col(t.sticky_fill), col(t.sticky_stroke), r.x, r.y, r.h, col(t.sticky_bar));
            if t.kind == ThemeKind::Light {
                color = t.sticky_text;
            }
        }
        TextStyle::Box => {
            let _ = writeln!(s, r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="4" fill="{}"{} stroke="{}"/>"#, r.x, r.y, r.w, r.h, col(t.pill_fill), fop(t.pill_fill), col(t.pill_stroke));
        }
        TextStyle::Plain => {
            if t.kind == ThemeKind::Light && tb.color.0[0] > 180 && tb.color.0[1] > 180 {
                color = t.label;
            }
        }
    }
    let pad = if tb.style == TextStyle::Plain { 0.0 } else { 12.0 };
    for (i, line) in tb.text.lines().enumerate() {
        let bold = i == 0 && tb.style == TextStyle::Sticky;
        let _ = writeln!(
            s,
            r#"<text x="{:.1}" y="{:.1}" font-size="{:.1}" font-family="'{}', Inter, sans-serif"{} fill="{}">{}</text>"#,
            r.x + pad,
            r.y + pad * 0.6 + tb.font_size * 1.1 + i as f32 * tb.font_size * 1.45,
            tb.font_size,
            esc(&family),
            if bold { " font-weight=\"600\"" } else { "" },
            col(color),
            esc(line)
        );
    }
}

// ----------------------------------------------------------------- raster

fn fontdb() -> Arc<usvg::fontdb::Database> {
    use std::sync::OnceLock;
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(INTER_REGULAR.to_vec());
        db.load_font_data(INTER_SEMIBOLD.to_vec());
        db.load_font_data(JETBRAINS_MONO.to_vec());
        db.load_system_fonts();
        db.set_sans_serif_family("Inter");
        db.set_monospace_family("JetBrains Mono");
        Arc::new(db)
    })
    .clone()
}

/// Lists font families installed on the OS (plus bundled ones), sorted.
pub fn system_font_families() -> Vec<String> {
    let db = fontdb();
    let mut v: Vec<String> = db.faces().flat_map(|f| f.families.iter().map(|(n, _)| n.clone())).collect();
    v.sort_by_key(|a| a.to_lowercase());
    v.dedup();
    v
}

/// Returns the bytes of the regular face of an OS font family, if found.
pub fn font_bytes(family: &str) -> Option<Vec<u8>> {
    let db = fontdb();
    let q = usvg::fontdb::Query { families: &[usvg::fontdb::Family::Name(family)], ..Default::default() };
    let id = db.query(&q)?;
    db.with_face_data(id, |data, _| data.to_vec())
}

fn parse_tree(svg: &str) -> Result<usvg::Tree, String> {
    let opt = usvg::Options { fontdb: fontdb(), ..Default::default() };
    usvg::Tree::from_str(svg, &opt).map_err(|e| e.to_string())
}

pub fn svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    let pix = rasterize(svg, scale)?;
    pix.encode_png().map_err(|e| e.to_string())
}

fn rasterize(svg: &str, scale: f32) -> Result<resvg::tiny_skia::Pixmap, String> {
    let tree = parse_tree(svg)?;
    let size = tree.size();
    let (w, h) = ((size.width() * scale).ceil() as u32, (size.height() * scale).ceil() as u32);
    if w as u64 * h as u64 > 400_000_000 {
        return Err(format!("image would be {w}×{h} px; reduce the scale"));
    }
    let mut pix = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("could not allocate image")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pix.as_mut());
    Ok(pix)
}

pub fn svg_to_jpeg(svg: &str, scale: f32, quality: u8, bg: Color) -> Result<Vec<u8>, String> {
    let pix = rasterize(svg, scale)?;
    let (w, h) = (pix.width(), pix.height());
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in pix.pixels() {
        let c = p.demultiply();
        let a = c.alpha() as f32 / 255.0;
        let m = |v: u8, b: u8| (v as f32 * a + b as f32 * (1.0 - a)).round() as u8;
        rgb.extend_from_slice(&[m(c.red(), bg.0[0]), m(c.green(), bg.0[1]), m(c.blue(), bg.0[2])]);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    image::ImageEncoder::write_image(enc, &rgb, w, h, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

pub fn svg_to_pdf(svg: &str) -> Result<Vec<u8>, String> {
    let tree = parse_tree(svg)?;
    svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), svg2pdf::PageOptions::default()).map_err(|e| format!("{e:?}"))
}

/// One-call export to bytes.
pub fn export(doc: &Document, view: &View, issues: &HashMap<String, Severity>, fmt: ExportFormat, opt: &ExportOptions) -> Result<Vec<u8>, String> {
    let svg = to_svg(doc, view, issues, opt);
    match fmt {
        ExportFormat::Svg => Ok(svg.into_bytes()),
        ExportFormat::Png => svg_to_png(&svg, opt.scale),
        ExportFormat::Jpeg => svg_to_jpeg(&svg, opt.scale, 92, Theme::of(opt.theme).canvas),
        ExportFormat::Pdf => svg_to_pdf(&svg),
    }
}

/// Rasterises an SVG icon to RGBA at the given pixel size (for custom icons).
pub fn rasterize_icon_svg(data: &[u8], px: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let opt = usvg::Options { fontdb: fontdb(), ..Default::default() };
    let tree = usvg::Tree::from_data(data, &opt).map_err(|e| e.to_string())?;
    let sz = tree.size();
    let k = px as f32 / sz.width().max(sz.height());
    let (w, h) = ((sz.width() * k).ceil() as u32, (sz.height() * k).ceil() as u32);
    let mut pix = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("alloc")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut pix.as_mut());
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for p in pix.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok((w, h, rgba))
}
