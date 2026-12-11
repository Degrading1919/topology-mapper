//! Automatic layout algorithms. All are deterministic (no RNG), respect fixed
//! (pinned/locked) nodes, and return new positions for the movable nodes only.

use crate::doc::Pos;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Algorithm {
    Hierarchical,
    ForceDirected,
    Radial,
    Grid,
}

impl Algorithm {
    pub const ALL: [Algorithm; 4] = [Algorithm::Hierarchical, Algorithm::ForceDirected, Algorithm::Radial, Algorithm::Grid];
    pub fn label(self) -> &'static str {
        match self {
            Algorithm::Hierarchical => "Hierarchical",
            Algorithm::ForceDirected => "Force-directed",
            Algorithm::Radial => "Radial",
            Algorithm::Grid => "Orthogonal grid",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LNode {
    pub id: String,
    pub pos: Pos,
    /// Hierarchy tier (lower = higher on page); from role.
    pub tier: u8,
    pub fixed: bool,
    /// Secondary sort key (site, name).
    pub key: String,
}

#[derive(Clone, Debug)]
pub struct LayoutInput {
    pub nodes: Vec<LNode>,
    /// Edges as index pairs into `nodes`.
    pub edges: Vec<(usize, usize)>,
    /// Top-left of the area to place into.
    pub origin: Pos,
    /// Horizontal / vertical spacing.
    pub spacing: (f32, f32),
    /// Radial root (index), if chosen.
    pub root: Option<usize>,
}

pub fn run(alg: Algorithm, inp: &LayoutInput) -> HashMap<String, Pos> {
    let pos = match alg {
        Algorithm::Hierarchical => hierarchical(inp),
        Algorithm::ForceDirected => force(inp),
        Algorithm::Radial => radial(inp),
        Algorithm::Grid => grid(inp),
    };
    inp.nodes
        .iter()
        .zip(pos)
        .filter(|(n, _)| !n.fixed)
        .map(|(n, p)| (n.id.clone(), snap(p, 8.0)))
        .collect()
}

fn snap(p: Pos, g: f32) -> Pos {
    Pos::new((p.x / g).round() * g, (p.y / g).round() * g)
}

fn adjacency(inp: &LayoutInput) -> Vec<Vec<usize>> {
    let mut adj = vec![vec![]; inp.nodes.len()];
    for &(a, b) in &inp.edges {
        if a != b && a < adj.len() && b < adj.len() {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    for l in &mut adj {
        l.sort_unstable();
        l.dedup();
    }
    adj
}

/// Layered layout: tiers from roles (compressed), barycentre ordering sweeps.
pub fn hierarchical(inp: &LayoutInput) -> Vec<Pos> {
    let n = inp.nodes.len();
    if n == 0 {
        return vec![];
    }
    let adj = adjacency(inp);
    let mut tiers: Vec<u8> = inp.nodes.iter().map(|x| x.tier).collect();
    let distinct = {
        let mut t = tiers.clone();
        t.sort();
        t.dedup();
        t
    };
    if distinct.len() <= 1 {
        // no role information: BFS depth from the highest-degree node per component
        let mut depth = vec![u8::MAX; n];
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(adj[i].len()));
        for &s in &order {
            if depth[s] != u8::MAX {
                continue;
            }
            depth[s] = 0;
            let mut q = VecDeque::from([s]);
            while let Some(u) = q.pop_front() {
                for &v in &adj[u] {
                    if depth[v] == u8::MAX {
                        depth[v] = depth[u].saturating_add(1);
                        q.push_back(v);
                    }
                }
            }
        }
        tiers = depth;
    }
    let mut levels: Vec<u8> = tiers.clone();
    levels.sort();
    levels.dedup();
    let rank: HashMap<u8, usize> = levels.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let mut layers: Vec<Vec<usize>> = vec![vec![]; levels.len()];
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| inp.nodes[a].key.cmp(&inp.nodes[b].key));
    for i in idx {
        layers[rank[&tiers[i]]].push(i);
    }
    // order position map
    let mut order = vec![0.0f32; n];
    let refresh = |layers: &Vec<Vec<usize>>, order: &mut Vec<f32>| {
        for l in layers {
            for (k, &i) in l.iter().enumerate() {
                order[i] = k as f32;
            }
        }
    };
    refresh(&layers, &mut order);
    for sweep in 0..8 {
        let down = sweep % 2 == 0;
        let range: Vec<usize> = if down { (1..layers.len()).collect() } else { (0..layers.len().saturating_sub(1)).rev().collect() };
        for li in range {
            let ref_l = if down { li - 1 } else { li + 1 };
            let ref_set: std::collections::HashSet<usize> = layers[ref_l].iter().copied().collect();
            let mut keyed: Vec<(f32, usize)> = layers[li]
                .iter()
                .map(|&i| {
                    let ns: Vec<f32> = adj[i].iter().filter(|v| ref_set.contains(v)).map(|&v| order[v]).collect();
                    let b = if ns.is_empty() { order[i] } else { ns.iter().sum::<f32>() / ns.len() as f32 };
                    (b, i)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
            layers[li] = keyed.into_iter().map(|x| x.1).collect();
            refresh(&layers, &mut order);
        }
    }
    let widest = layers.iter().map(|l| l.len()).max().unwrap_or(1) as f32;
    let (sx, sy) = inp.spacing;
    let mut out: Vec<Pos> = inp.nodes.iter().map(|x| x.pos).collect();
    for (li, l) in layers.iter().enumerate() {
        let off = (widest - l.len() as f32) * sx / 2.0;
        for (k, &i) in l.iter().enumerate() {
            if !inp.nodes[i].fixed {
                out[i] = Pos::new(inp.origin.x + off + k as f32 * sx + sx / 2.0, inp.origin.y + li as f32 * sy + sy / 2.0);
            }
        }
    }
    out
}

/// Fruchterman–Reingold with deterministic initial placement.
pub fn force(inp: &LayoutInput) -> Vec<Pos> {
    let n = inp.nodes.len();
    if n == 0 {
        return vec![];
    }
    let adj = adjacency(inp);
    let k = inp.spacing.0.max(60.0);
    // start from current positions, spread duplicates on a spiral
    let mut p: Vec<Pos> = inp.nodes.iter().map(|x| x.pos).collect();
    for i in 0..n {
        if !inp.nodes[i].fixed {
            let a = i as f32 * 2.399_963;
            let r = k * 0.5 * (i as f32).sqrt();
            p[i] = p[i] + Pos::new(a.cos() * r * 0.05, a.sin() * r * 0.05);
        }
    }
    let iters = if n > 800 { 120 } else { 300 };
    let mut temp = k * 2.0;
    let cell = k * 3.0;
    for _ in 0..iters {
        let mut disp = vec![Pos::default(); n];
        // spatial hash for repulsion (cutoff 3k)
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, q) in p.iter().enumerate() {
            grid.entry(((q.x / cell).floor() as i32, (q.y / cell).floor() as i32)).or_default().push(i);
        }
        for i in 0..n {
            let ci = ((p[i].x / cell).floor() as i32, (p[i].y / cell).floor() as i32);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(list) = grid.get(&(ci.0 + dx, ci.1 + dy)) {
                        for &j in list {
                            if j == i {
                                continue;
                            }
                            let d = p[i] - p[j];
                            let dist = (d.x * d.x + d.y * d.y).sqrt().max(0.5);
                            let f = k * k / dist;
                            disp[i] = disp[i] + d * (f / dist);
                        }
                    }
                }
            }
        }
        for &(a, b) in &inp.edges {
            if a == b {
                continue;
            }
            let d = p[a] - p[b];
            let dist = (d.x * d.x + d.y * d.y).sqrt().max(0.5);
            let f = dist * dist / k;
            let v = d * (f / dist);
            disp[a] = disp[a] - v;
            disp[b] = disp[b] + v;
        }
        // weak gravity to keep components together
        let c = p.iter().fold(Pos::default(), |s, q| s + *q) * (1.0 / n as f32);
        for i in 0..n {
            if inp.nodes[i].fixed {
                continue;
            }
            let g = (c - p[i]) * 0.02;
            let d = disp[i] + g;
            let l = (d.x * d.x + d.y * d.y).sqrt().max(0.001);
            p[i] = p[i] + d * (l.min(temp) / l);
        }
        temp *= 0.97;
        if temp < 0.5 {
            break;
        }
        let _ = &adj;
    }
    // translate so the bounding box starts at origin (fixed nodes unaffected)
    let movable: Vec<usize> = (0..n).filter(|&i| !inp.nodes[i].fixed).collect();
    if movable.len() == n {
        let minx = p.iter().map(|q| q.x).fold(f32::MAX, f32::min);
        let miny = p.iter().map(|q| q.y).fold(f32::MAX, f32::min);
        for q in &mut p {
            *q = *q - Pos::new(minx, miny) + inp.origin + Pos::new(inp.spacing.0 / 2.0, inp.spacing.1 / 2.0);
        }
    }
    p
}

/// BFS rings around a root; angular span proportional to subtree size.
pub fn radial(inp: &LayoutInput) -> Vec<Pos> {
    let n = inp.nodes.len();
    if n == 0 {
        return vec![];
    }
    let adj = adjacency(inp);
    let root = inp.root.unwrap_or_else(|| (0..n).max_by_key(|&i| (adj[i].len(), std::cmp::Reverse(i))).unwrap());
    let mut parent = vec![usize::MAX; n];
    let mut depth = vec![usize::MAX; n];
    let mut children: Vec<Vec<usize>> = vec![vec![]; n];
    let mut order = vec![];
    let mut roots = vec![root];
    roots.extend((0..n).filter(|&i| i != root));
    for &s in &roots {
        if depth[s] != usize::MAX {
            continue;
        }
        depth[s] = if s == root { 0 } else { 1 };
        if s != root {
            parent[s] = root;
            children[root].push(s);
        }
        let mut q = VecDeque::from([s]);
        while let Some(u) = q.pop_front() {
            order.push(u);
            for &v in &adj[u] {
                if depth[v] == usize::MAX {
                    depth[v] = depth[u] + 1;
                    parent[v] = u;
                    children[u].push(v);
                    q.push_back(v);
                }
            }
        }
    }
    let mut size = vec![1usize; n];
    for &u in order.iter().rev() {
        if parent[u] != usize::MAX {
            size[parent[u]] += size[u];
        }
    }
    let ring = inp.spacing.1.max(90.0) * 1.2;
    let maxd = depth.iter().copied().filter(|d| *d != usize::MAX).max().unwrap_or(0) as f32;
    let center = inp.origin + Pos::new(ring * (maxd + 0.6), ring * (maxd + 0.6));
    let mut out: Vec<Pos> = inp.nodes.iter().map(|x| x.pos).collect();
    let mut span = vec![(0.0f32, std::f32::consts::TAU); n];
    let mut stack = vec![root];
    while let Some(u) = stack.pop() {
        let (a0, a1) = span[u];
        if !inp.nodes[u].fixed {
            if u == root {
                out[u] = center;
            } else {
                let a = (a0 + a1) / 2.0;
                let r = depth[u] as f32 * ring;
                out[u] = center + Pos::new(a.cos() * r, a.sin() * r);
            }
        }
        let total: usize = children[u].iter().map(|&c| size[c]).sum();
        let mut a = a0;
        for &c in &children[u] {
            let w = (a1 - a0) * size[c] as f32 / total.max(1) as f32;
            span[c] = (a, a + w);
            a += w;
            stack.push(c);
        }
    }
    out
}

/// Rows/columns sorted by (tier, key) — rack-and-row style.
pub fn grid(inp: &LayoutInput) -> Vec<Pos> {
    let n = inp.nodes.len();
    let mut idx: Vec<usize> = (0..n).filter(|&i| !inp.nodes[i].fixed).collect();
    idx.sort_by(|&a, &b| inp.nodes[a].tier.cmp(&inp.nodes[b].tier).then(inp.nodes[a].key.cmp(&inp.nodes[b].key)));
    let cols = ((idx.len() as f32 * 1.6).sqrt().ceil() as usize).max(1);
    let mut out: Vec<Pos> = inp.nodes.iter().map(|x| x.pos).collect();
    let (sx, sy) = inp.spacing;
    for (k, &i) in idx.iter().enumerate() {
        let (r, c) = (k / cols, k % cols);
        out[i] = Pos::new(inp.origin.x + c as f32 * sx + sx / 2.0, inp.origin.y + r as f32 * sy + sy / 2.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> LayoutInput {
        let nodes = (0..6)
            .map(|i| LNode { id: format!("n{i}"), pos: Pos::new(0.0, 0.0), tier: (i / 2) as u8, fixed: i == 5, key: format!("{i}") })
            .collect();
        LayoutInput { nodes, edges: vec![(0, 2), (1, 3), (2, 4), (3, 5), (0, 1)], origin: Pos::new(0.0, 0.0), spacing: (100.0, 90.0), root: None }
    }
    #[test]
    fn all_algorithms_place_movable_nodes_and_keep_fixed() {
        for a in Algorithm::ALL {
            let r = run(a, &sample());
            assert_eq!(r.len(), 5, "{a:?}");
            assert!(!r.contains_key("n5"));
            for p in r.values() {
                assert!(p.x.is_finite() && p.y.is_finite());
            }
        }
    }
    #[test]
    fn hierarchical_orders_tiers_top_to_bottom() {
        let r = run(Algorithm::Hierarchical, &sample());
        assert!(r["n0"].y < r["n2"].y && r["n2"].y < r["n4"].y);
    }
}
