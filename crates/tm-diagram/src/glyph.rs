//! Built-in role glyph library ("Glyph" style).
//!
//! Original monochrome line glyphs on a 32×32 grid, following long-standing
//! industry conventions (router = disc with arrows, switch = box with opposing
//! arrows, firewall = brick wall). They are defined once as vector primitives
//! and rendered both by the canvas and by the SVG/PDF/PNG exporters.

use tm_model::Role;

#[derive(Clone, Debug)]
pub enum Prim {
    /// Open or closed polyline.
    Poly { pts: Vec<(f32, f32)>, closed: bool, dashed: bool },
    /// Filled dot.
    Dot { c: (f32, f32), r: f32 },
}

fn poly(pts: &[(f32, f32)]) -> Prim {
    Prim::Poly { pts: pts.to_vec(), closed: false, dashed: false }
}
fn closed(pts: Vec<(f32, f32)>) -> Prim {
    Prim::Poly { pts, closed: true, dashed: false }
}
fn rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Prim {
    closed(rounded_rect_pts(x, y, w, h, r))
}
fn circle(cx: f32, cy: f32, r: f32) -> Prim {
    closed(ellipse_pts(cx, cy, r, r, 0.0, std::f32::consts::TAU, 24))
}

pub fn ellipse_pts(cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

pub fn rounded_rect_pts(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    use std::f32::consts::PI;
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut v = vec![];
    let corners = [
        (x + w - r, y + r, -PI / 2.0),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, PI / 2.0),
        (x + r, y + r, PI),
    ];
    for (cx, cy, a0) in corners {
        if r <= 0.01 {
            v.push((cx, cy));
        } else {
            v.extend(ellipse_pts(cx, cy, r, r, a0, a0 + PI / 2.0, 4));
        }
    }
    v
}

/// Cloud outline in a 32×32 box (bumpy top, flat bottom).
pub fn cloud_pts() -> Vec<(f32, f32)> {
    use std::f32::consts::PI;
    let mut v = vec![];
    // bottom-left round
    v.extend(ellipse_pts(9.0, 18.0, 6.0, 6.0, PI / 2.0, 1.5 * PI, 10));
    // top big bump
    v.extend(ellipse_pts(16.5, 13.0, 7.6, 7.2, 1.07 * PI, 1.93 * PI, 12));
    // right bump
    v.extend(ellipse_pts(24.0, 18.5, 5.5, 5.5, -0.62 * PI, 0.5 * PI, 10));
    v
}

pub fn glyph(role: Role) -> Vec<Prim> {
    use Role::*;
    match role {
        Router | WanEdge | InternetEdge | ProviderEdge => router(),
        Spine | Core | Distribution => l3switch(),
        Leaf | Access | Switch => switch(),
        Firewall => firewall(),
        LoadBalancer => load_balancer(),
        WirelessController => wlc(),
        AccessPoint => ap(),
        CloudGateway => vgw(),
        Server => server(),
        Host => host(),
        TerminalServer => terminal(),
        Group => stack(),
        Internet => vec![closed(cloud_pts())],
        Unknown => unknown(),
    }
}

fn router() -> Vec<Prim> {
    use std::f32::consts::PI;
    let mut bottom = vec![(4.0, 13.0), (4.0, 19.0)];
    bottom.extend(ellipse_pts(16.0, 19.0, 12.0, 5.0, PI, 0.0, 16));
    bottom.push((28.0, 13.0));
    vec![
        closed(ellipse_pts(16.0, 13.0, 12.0, 5.0, 0.0, std::f32::consts::TAU, 28)),
        poly(&bottom),
        poly(&[(13.2, 12.8), (10.0, 11.2), (11.4, 9.6)]),
        poly(&[(18.8, 13.2), (22.0, 14.8), (20.6, 16.4)]),
        poly(&[(18.5, 10.3), (21.1, 9.2), (19.2, 9.0)]),
        poly(&[(13.5, 15.7), (10.9, 16.8), (12.8, 17.0)]),
    ]
}

fn l3switch() -> Vec<Prim> {
    vec![
        rect(4.0, 7.0, 24.0, 18.0, 2.0),
        poly(&[(9.0, 12.0), (18.0, 12.0)]),
        poly(&[(15.0, 10.0), (18.0, 12.0), (15.0, 14.0)]),
        poly(&[(23.0, 20.0), (14.0, 20.0)]),
        poly(&[(17.0, 18.0), (14.0, 20.0), (17.0, 22.0)]),
        circle(23.5, 12.0, 1.6),
        circle(8.5, 20.0, 1.6),
    ]
}

fn switch() -> Vec<Prim> {
    vec![
        rect(4.0, 9.0, 24.0, 14.0, 2.0),
        poly(&[(8.0, 14.0), (17.0, 14.0)]),
        poly(&[(14.0, 12.0), (17.0, 14.0), (14.0, 16.0)]),
        poly(&[(24.0, 18.0), (15.0, 18.0)]),
        poly(&[(18.0, 16.0), (15.0, 18.0), (18.0, 20.0)]),
    ]
}

fn firewall() -> Vec<Prim> {
    vec![
        rect(5.0, 6.0, 22.0, 20.0, 1.5),
        poly(&[(5.0, 12.7), (27.0, 12.7)]),
        poly(&[(5.0, 19.3), (27.0, 19.3)]),
        poly(&[(12.0, 6.0), (12.0, 12.7)]),
        poly(&[(20.0, 6.0), (20.0, 12.7)]),
        poly(&[(16.0, 12.7), (16.0, 19.3)]),
        poly(&[(9.0, 12.7), (9.0, 19.3)]),
        poly(&[(23.0, 12.7), (23.0, 19.3)]),
        poly(&[(12.0, 19.3), (12.0, 26.0)]),
        poly(&[(20.0, 19.3), (20.0, 26.0)]),
    ]
}

fn load_balancer() -> Vec<Prim> {
    vec![
        rect(4.0, 8.0, 24.0, 16.0, 2.0),
        poly(&[(8.0, 16.0), (13.0, 16.0)]),
        poly(&[(13.0, 16.0), (22.0, 11.5)]),
        poly(&[(13.0, 16.0), (22.0, 16.0)]),
        poly(&[(13.0, 16.0), (22.0, 20.5)]),
        poly(&[(19.5, 10.8), (22.0, 11.5), (20.6, 13.6)]),
        poly(&[(20.6, 18.4), (22.0, 20.5), (19.5, 21.2)]),
    ]
}

fn wlc() -> Vec<Prim> {
    use std::f32::consts::PI;
    vec![
        rect(5.0, 18.0, 22.0, 8.0, 1.5),
        poly(&ellipse_pts(16.0, 17.9, 7.0, 7.0, 1.2 * PI, 1.8 * PI, 10)),
        poly(&ellipse_pts(16.0, 17.55, 10.5, 10.5, 1.22 * PI, 1.78 * PI, 12)),
        Prim::Dot { c: (16.0, 15.5), r: 1.2 },
        poly(&[(9.0, 22.0), (11.0, 22.0)]),
        poly(&[(13.0, 22.0), (15.0, 22.0)]),
    ]
}

fn ap() -> Vec<Prim> {
    use std::f32::consts::PI;
    vec![
        Prim::Dot { c: (16.0, 21.0), r: 1.8 },
        poly(&ellipse_pts(16.0, 21.0, 6.0, 6.0, 1.2 * PI, 1.8 * PI, 10)),
        poly(&ellipse_pts(16.0, 21.0, 10.5, 10.5, 1.2 * PI, 1.8 * PI, 12)),
        poly(&[(10.0, 26.0), (22.0, 26.0)]),
    ]
}

fn vgw() -> Vec<Prim> {
    vec![
        closed(vec![(16.0, 4.0), (26.4, 10.0), (26.4, 22.0), (16.0, 28.0), (5.6, 22.0), (5.6, 10.0)]),
        poly(&[(11.0, 16.0), (21.0, 16.0)]),
        poly(&[(18.0, 13.0), (21.0, 16.0), (18.0, 19.0)]),
    ]
}

fn server() -> Vec<Prim> {
    vec![
        rect(8.0, 4.0, 16.0, 24.0, 2.0),
        poly(&[(11.0, 9.0), (21.0, 9.0)]),
        poly(&[(11.0, 13.0), (21.0, 13.0)]),
        poly(&[(11.0, 17.0), (17.0, 17.0)]),
        Prim::Dot { c: (20.0, 23.0), r: 1.1 },
    ]
}

fn host() -> Vec<Prim> {
    vec![rect(6.0, 7.0, 20.0, 13.0, 1.5), poly(&[(16.0, 20.0), (16.0, 24.0)]), poly(&[(11.0, 25.0), (21.0, 25.0)])]
}

fn terminal() -> Vec<Prim> {
    vec![
        rect(4.0, 8.0, 24.0, 16.0, 2.0),
        poly(&[(9.0, 14.0), (12.0, 16.0), (9.0, 18.0)]),
        poly(&[(14.0, 19.0), (20.0, 19.0)]),
    ]
}

fn stack() -> Vec<Prim> {
    vec![
        rect(4.0, 17.0, 20.0, 9.0, 1.5),
        poly(&[(7.0, 17.0), (7.0, 13.0), (27.0, 13.0), (27.0, 22.0), (24.0, 22.0)]),
        poly(&[(10.0, 13.0), (10.0, 9.0), (30.0, 9.0), (30.0, 18.0), (27.0, 18.0)]),
    ]
}

fn unknown() -> Vec<Prim> {
    use std::f32::consts::PI;
    let mut q = ellipse_pts(16.0, 13.6, 2.9, 2.9, PI, 2.35 * PI, 10);
    q.push((16.0, 16.4));
    q.push((16.0, 17.6));
    vec![
        Prim::Poly { pts: rounded_rect_pts(4.0, 9.0, 24.0, 14.0, 2.0), closed: true, dashed: true },
        poly(&q),
        Prim::Dot { c: (16.0, 20.0), r: 0.8 },
    ]
}

/// Default two-letter badge for an OS family string.
pub fn os_badge(os: &str) -> &'static str {
    match os.to_ascii_lowercase().as_str() {
        "junos" => "JN",
        "eos" => "AR",
        "nx-os" | "nxos" => "NX",
        "ios-xe" | "iosxe" | "ios" => "XE",
        "ios-xr" | "iosxr" => "XR",
        "pan-os" | "panos" => "PA",
        "fortios" => "FG",
        "sros" | "sr-os" => "SR",
        "vrp" => "HW",
        "routeros" => "MT",
        _ => "",
    }
}
