//! The junction's surfaces: the roadway, the footways and kerbs round its corners, a skirt
//! down into the ground at its outer edges, and its markings (stop lines, zebra crossings).
//! Made once as triangles with what they are made of; written as the object's mesh with the
//! roads' own footway pictures, or drawn in the view as a coloured preview.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{DVec2, DVec3, Vec2, Vec3};

use super::geom::{inside, triangulate, Plan};
use super::{FootTex, Junction, Way};

/// Metres of roadway one repeat of the asphalt picture covers.
const ASPHALT_M: f64 = 6.0;
/// How far the markings lie over the roadway, and the skirt reaches down into the ground (m).
const PAINT_LIFT: f64 = 0.012;
/// How long the ramp either side of a lowered kerb is (m).
const RAMP: f64 = 1.2;
const SKIRT: f64 = 0.4;

#[derive(Debug, Clone, PartialEq)]
pub enum Stuff {
    Asphalt,
    /// A footway or kerb, with the picture of the arm it comes from (None: plain).
    Walk(Option<FootTex>),
    Kerb(Option<FootTex>),
    Skirt,
    Paint,
    /// A lane's coloured surface (a bus lane's red, a cycle lane's green).
    Tint([f32; 4]),
    /// A surface of a picture of the person's (a file), laid by the metre.
    Surface(String),
    /// A tram's rails.
    Rail,
}

/// A bus lane's and a cycle lane's surfaces.
pub const BUS_RED: [f32; 4] = [0.62, 0.22, 0.2, 1.0];
pub const CYCLE_GREEN: [f32; 4] = [0.25, 0.5, 0.3, 1.0];
/// Metres one repeat of a surface of the person's covers.
const SURFACE_M: f64 = 4.0;
/// A tram track's gauge (between the rails' middles) and a rail's width (m).
const GAUGE: f64 = 1.435;
const RAIL_W: f64 = 0.08;

/// A triangle of the junction (its frame), counter-clockwise seen from where it faces.
#[derive(Debug, Clone)]
pub struct Tri {
    pub p: [DVec3; 3],
    pub uv: [DVec2; 3],
    pub stuff: Stuff,
}

impl Stuff {
    /// The colour it is drawn in the preview.
    pub fn colour(&self) -> [f32; 4] {
        match self {
            Stuff::Asphalt => [0.30, 0.31, 0.33, 1.0],
            Stuff::Walk(_) => [0.66, 0.64, 0.60, 1.0],
            Stuff::Kerb(_) => [0.80, 0.80, 0.77, 1.0],
            Stuff::Skirt => [0.45, 0.42, 0.38, 1.0],
            Stuff::Paint => [0.96, 0.96, 0.93, 1.0],
            Stuff::Tint(c) => *c,
            Stuff::Surface(_) => [0.56, 0.5, 0.44, 1.0],
            Stuff::Rail => [0.42, 0.42, 0.45, 1.0],
        }
    }
}

/// The triangle a, b, c turned to face `want`; None when it has no area.
fn facing([a, b, c]: [DVec3; 3], [ua, ub, uc]: [DVec2; 3], want: DVec3, stuff: &Stuff) -> Option<Tri> {
    let n = (b - a).cross(c - a);
    if n.length() < 1e-8 {
        return None;
    }
    Some(if n.dot(want) >= 0.0 { Tri { p: [a, b, c], uv: [ua, ub, uc], stuff: stuff.clone() } } else { Tri { p: [a, c, b], uv: [ua, uc, ub], stuff: stuff.clone() } })
}

/// A quad a b c d (round its edge) as two triangles facing `want`.
fn quad(out: &mut Vec<Tri>, p: [DVec3; 4], uv: [DVec2; 4], want: DVec3, stuff: &Stuff) {
    out.extend(facing([p[0], p[1], p[2]], [uv[0], uv[1], uv[2]], want, stuff));
    out.extend(facing([p[0], p[2], p[3]], [uv[0], uv[2], uv[3]], want, stuff));
}

impl Junction {
    /// Every triangle of the junction.
    pub fn triangles(&self, plan: &Plan) -> Vec<Tri> {
        let mut out = Vec::new();
        let up = DVec3::Z;
        let lift = |p: DVec2, h: f64| p.extend(self.rise(p) + h);
        // the roadway
        // (where the arms climb, cut into pieces no longer than a few metres: the surface
        // follows the heights between the arms, not straight lines from end to end)
        let graded = self.arms.iter().any(|a| a.grade != 0.0);
        if let Some(tris) = triangulate(&plan.roadway) {
            for t in tris {
                let p = t.map(|i| plan.roadway[i]);
                for p in if graded { split(p, 3.0) } else { vec![p] } {
                    out.extend(facing(p.map(|q| lift(q, 0.0)), p.map(|q| q / ASPHALT_M), up, &Stuff::Asphalt));
                }
            }
        }
        // the corners: footway, kerb face, skirt
        let n = self.arms.len();
        for (k, c) in plan.corners.iter().enumerate() {
            let (a, b) = (&self.arms[k], &self.arms[(k + 1) % n.max(1)]);
            let tex = a.profile.foot_tex.clone().or_else(|| b.profile.foot_tex.clone());
            let (walk, kerb) = (Stuff::Walk(tex.clone()), Stuff::Kerb(tex.clone()));
            let (u_k, u_o, u_t, u_f, v_m) = tex.as_ref().map(|t| (t.u_kerb, t.u_outer, t.u_top, t.u_foot, t.v_per_m)).unwrap_or((0.0, 1.0, 0.0, 0.0, 0.5));
            let m = c.kerb.len();
            // (where a crossing meets the footway the kerb is lowered, a ramp either side)
            let j = (k + 1) % n.max(1);
            let dropped = |q: usize| -> f64 {
                if !self.dropped_kerbs {
                    return 0.0;
                }
                let p = c.kerb[q];
                let mut f: f64 = 0.0;
                for (arm, ap, kerb_x) in [(a, &plan.arms[k], plan.arms[k].gate_kerb.1), (b, &plan.arms[j], plan.arms[j].gate_kerb.0)] {
                    let Some((c0, c1)) = ap.crosswalk else { continue };
                    let (t, x) = arm.local(p);
                    if (x - kerb_x).abs() > 0.3 && (x - ap.kerb(t).0).abs() > 0.3 && (x - ap.kerb(t).1).abs() > 0.3 {
                        continue;
                    }
                    let inside = if t < c0 { 1.0 - (c0 - t) / RAMP } else if t > c1 { 1.0 - (t - c1) / RAMP } else { 1.0 };
                    f = f.max(inside.clamp(0.0, 1.0));
                }
                f
            };
            let low = |q: usize| c.at(q).1 * (1.0 - 0.85 * dropped(q));
            for q in 0..m.saturating_sub(1) {
                let (h0, h1) = (c.at(q).1, c.at(q + 1).1);
                let (k0, k1) = (low(q), low(q + 1));
                let (v0, v1) = (c.along[q] * v_m, c.along[q + 1] * v_m);
                // (the roadway's side of the kerb: right of the way the corner runs)
                let d = c.kerb[q + 1] - c.kerb[q];
                let road_side = DVec2::new(d.y, -d.x).normalize_or_zero().extend(0.0);
                if c.has_walk() {
                    quad(&mut out, [lift(c.kerb[q], k0), lift(c.outer[q], h0), lift(c.outer[q + 1], h1), lift(c.kerb[q + 1], k1)], [DVec2::new(u_k, v0), DVec2::new(u_o, v0), DVec2::new(u_o, v1), DVec2::new(u_k, v1)], up, &walk);
                    let od = c.outer[q + 1] - c.outer[q];
                    if od.length() > 1e-6 {
                        let away = -DVec2::new(od.y, -od.x).normalize_or_zero().extend(0.0);
                        quad(&mut out, [lift(c.outer[q], h0), lift(c.outer[q], -SKIRT), lift(c.outer[q + 1], -SKIRT), lift(c.outer[q + 1], h1)], [DVec2::new(u_o, v0), DVec2::new(u_o, v0), DVec2::new(u_o, v1), DVec2::new(u_o, v1)], away, &Stuff::Skirt);
                    }
                } else if d.length() > 1e-6 {
                    quad(&mut out, [lift(c.kerb[q], h0), lift(c.kerb[q], -SKIRT), lift(c.kerb[q + 1], -SKIRT), lift(c.kerb[q + 1], h1)], [DVec2::new(u_k, v0), DVec2::new(u_k, v0), DVec2::new(u_k, v1), DVec2::new(u_k, v1)], -road_side, &Stuff::Skirt);
                }
                if k0 > 0.01 || k1 > 0.01 {
                    quad(&mut out, [lift(c.kerb[q], 0.0), lift(c.kerb[q], k0), lift(c.kerb[q + 1], k1), lift(c.kerb[q + 1], 0.0)], [DVec2::new(u_f, v0), DVec2::new(u_t, v0), DVec2::new(u_t, v1), DVec2::new(u_f, v1)], road_side, &kerb);
                }
            }
        }
        // the islands: a top at the kerb's height with a kerb round it, or hatching
        let top = self.island_h();
        let tex = self.arms.iter().find_map(|a| a.profile.foot_tex.clone());
        let (walk, kerb) = (Stuff::Walk(tex.clone()), Stuff::Kerb(tex.clone()));
        let (u_t, u_f, v_m) = tex.as_ref().map(|t| (t.u_top, t.u_foot, t.v_per_m)).unwrap_or((0.0, 0.0, 0.5));
        for isl in &plan.islands {
            let ring = &isl.pts;
            if !isl.raised && !isl.area {
                hatch(&mut out, ring, &|p| lift(p, PAINT_LIFT));
                continue;
            }
            let own = isl.surface.clone().map(Stuff::Surface);
            if isl.area {
                // (a patch of another surface laid on the road, under the paint)
                if let Some(tris) = triangulate(ring) {
                    let stuff = own.clone().unwrap_or(Stuff::Tint([0.5, 0.46, 0.42, 1.0]));
                    for t in tris {
                        let p = t.map(|i| ring[i]);
                        out.extend(facing(p.map(|q| lift(q, PAINT_LIFT * 0.5)), p.map(|q| q / SURFACE_M), up, &stuff));
                    }
                }
                continue;
            }
            if let Some(tris) = triangulate(ring) {
                for t in tris {
                    let p = t.map(|i| ring[i]);
                    match &own {
                        Some(st) => out.extend(facing(p.map(|q| lift(q, top)), p.map(|q| q / SURFACE_M), up, st)),
                        None => out.extend(facing(p.map(|q| lift(q, top)), p.map(|q| q * v_m), up, &walk)),
                    }
                }
            }
            // (the kerb faces outward: away from the island's inside)
            let ccw = super::geom::area2(ring) > 0.0;
            let m = ring.len();
            let mut v = 0.0;
            for q in 0..m {
                let (a, b) = (ring[q], ring[(q + 1) % m]);
                let d = b - a;
                if d.length() < 1e-6 {
                    continue;
                }
                let away = if ccw { DVec2::new(d.y, -d.x) } else { DVec2::new(-d.y, d.x) }.normalize().extend(0.0);
                let v1 = v + d.length() * v_m;
                quad(&mut out, [lift(a, 0.0), lift(a, top), lift(b, top), lift(b, 0.0)], [DVec2::new(u_f, v), DVec2::new(u_t, v), DVec2::new(u_t, v1), DVec2::new(u_f, v1)], away, &kerb);
                v = v1;
            }
        }
        // the markings
        let paint = Stuff::Paint;
        let raised: Vec<&[DVec2]> = plan.islands.iter().filter(|i| i.raised).map(|i| i.pts.as_slice()).collect();
        let on_island = |p: DVec2| raised.iter().any(|r| inside(r, p));
        let strip = |out: &mut Vec<Tri>, a: &super::Arm, t0: f64, t1: f64, x0: f64, x1: f64| {
            let p = [a.at(t0, x0), a.at(t1, x0), a.at(t1, x1), a.at(t0, x1)];
            quad(out, p.map(|q| lift(q, PAINT_LIFT)), [DVec2::new(0.0, 0.0), DVec2::new(0.0, 1.0), DVec2::new(1.0, 1.0), DVec2::new(1.0, 0.0)], up, &paint);
        };
        for (i, a) in self.arms.iter().enumerate() {
            let Some(ap) = plan.arms.get(i) else { continue };
            let ins: Vec<&super::GateLane> = ap.gate.iter().filter(|l| l.way == Way::In).collect();
            if let Some((t0, t1)) = ap.stop
                && !ins.is_empty()
            {
                let lo = ins.iter().map(|l| l.x - l.width / 2.0).fold(f64::INFINITY, f64::min).max(ap.gate_kerb.0 + 0.2);
                let hi = ins.iter().map(|l| l.x + l.width / 2.0).fold(f64::NEG_INFINITY, f64::max).min(ap.gate_kerb.1 - 0.2);
                if hi > lo {
                    strip(&mut out, a, t0, t1, lo, hi);
                }
            }
            if let Some((t0, t1)) = ap.crosswalk {
                // bars half a metre wide, a metre apart, along the road (not over an island)
                let tm = (t0 + t1) / 2.0;
                let mut x = ap.gate_kerb.0 + 0.3;
                while x + 0.5 <= ap.gate_kerb.1 - 0.3 + 1e-9 {
                    if !on_island(a.at(tm, x + 0.25)) {
                        strip(&mut out, a, t0, t1, x, x + 0.5);
                    }
                    x += 1.0;
                }
            }
            // lines between the lanes: the middle line all along, lines between lanes the same
            // way solid by the stop line and broken past it
            let start = ap.stop.map(|s| s.1).unwrap_or(ap.gate_t);
            let mut gate: Vec<usize> = (0..ap.gate.len()).collect();
            gate.sort_by(|p, q| ap.gate[*p].x.total_cmp(&ap.gate[*q].x));
            for w in gate.windows(2) {
                let (l, r) = (&ap.gate[w[0]], &ap.gate[w[1]]);
                let (Some(ml), Some(mr)) = (ap.mouth_of(w[0]), ap.mouth_of(w[1])) else { continue };
                let middle = l.way != r.way;
                let gap = (r.x - r.width / 2.0) - (l.x + l.width / 2.0);
                if gap > 0.6 {
                    continue;
                }
                let ts = ap.ts(start, ap.reach);
                for wt in ts.windows(2) {
                    let (t0, t1) = (wt[0], wt[1]);
                    let solid = middle || t1 <= ap.zone + 1e-6;
                    // (broken: three metres painted, six not)
                    if !solid && ((t0 - ap.zone).rem_euclid(9.0) > 3.0) {
                        continue;
                    }
                    let xm = |t: f64| (ap.lane_x(w[0], ml, t) + ap.lane_x(w[1], mr, t)) / 2.0;
                    let (x0, x1) = (xm(t0), xm(t1));
                    let p = [a.at(t0, x0 - 0.06), a.at(t1, x1 - 0.06), a.at(t1, x1 + 0.06), a.at(t0, x0 + 0.06)];
                    if p.iter().any(|q| on_island(*q)) {
                        continue;
                    }
                    quad(&mut out, p.map(|q| lift(q, PAINT_LIFT)), [DVec2::ZERO; 4], up, &paint);
                }
            }
            // arrows on lanes coming in, where there are more than one
            if ins.len() >= 2 || ap.gate.iter().any(|l| l.arrows.is_some()) {
                for (g, l) in ap.gate.iter().enumerate() {
                    let bits = ap.arrows.get(g).copied().unwrap_or(0);
                    if l.way != Way::In || bits == 0 {
                        continue;
                    }
                    let base = start + 3.0;
                    if base + 5.5 > ap.zone + ap.taper.max(6.0) {
                        continue;
                    }
                    arrow_marks(&mut out, a, base, l.x, bits, self.left_hand, &|p| lift(p, PAINT_LIFT));
                }
            }
        }
        // bus and cycle lanes: their surfaces coloured from the stop line to where the layout ends
        for (i, a) in self.arms.iter().enumerate() {
            let Some(ap) = plan.arms.get(i) else { continue };
            let start = ap.stop.map(|s| s.1).unwrap_or(ap.gate_t);
            let end = ap.zone.max(start + 6.0).min(ap.reach);
            for (g, l) in ap.gate.iter().enumerate() {
                let tint = match l.kind {
                    super::LaneKind::Bus => BUS_RED,
                    super::LaneKind::Cycle => CYCLE_GREEN,
                    super::LaneKind::General => continue,
                };
                let m = ap.mouth_of(g);
                let x = |t: f64| m.map(|m| ap.lane_x(g, m, t)).unwrap_or(l.x);
                let ts = ap.ts(start, end);
                for w in ts.windows(2) {
                    let (t0, t1) = (w[0], w[1]);
                    let h = l.width / 2.0 - 0.15;
                    let p = [a.at(t0, x(t0) - h), a.at(t1, x(t1) - h), a.at(t1, x(t1) + h), a.at(t0, x(t0) + h)];
                    quad(&mut out, p.map(|q| lift(q, PAINT_LIFT * 0.6)), [DVec2::ZERO; 4], up, &Stuff::Tint(tint));
                }
            }
        }
        // a tram's rails along its ways
        for w in self.tram_ways(plan) {
            for side in [-GAUGE / 2.0, GAUGE / 2.0] {
                for seg in w.pts.windows(2) {
                    let d = (seg[1] - seg[0]).normalize_or_zero();
                    let nrm = DVec2::new(-d.y, d.x);
                    let (o0, o1) = (nrm * (side - RAIL_W / 2.0), nrm * (side + RAIL_W / 2.0));
                    let p = [seg[0] + o0, seg[1] + o0, seg[1] + o1, seg[0] + o1];
                    quad(&mut out, p.map(|q| lift(q, PAINT_LIFT * 1.2)), [DVec2::ZERO; 4], up, &Stuff::Rail);
                }
            }
        }
        // crossings put anywhere, and over slip lanes
        for c in &plan.crossings {
            let u = (c.b - c.a).normalize_or_zero();
            let v = DVec2::new(-u.y, u.x);
            let len = (c.b - c.a).length();
            let mut s = 0.3;
            while s + 0.5 <= len - 0.3 + 1e-9 {
                let mid = c.a + u * (s + 0.25);
                if !on_island(mid) && inside(&plan.roadway, mid) {
                    let p = [c.a + u * s - v * c.width / 2.0, c.a + u * (s + 0.5) - v * c.width / 2.0, c.a + u * (s + 0.5) + v * c.width / 2.0, c.a + u * s + v * c.width / 2.0];
                    quad(&mut out, p.map(|q| lift(q, PAINT_LIFT)), [DVec2::ZERO; 4], up, &paint);
                }
                s += 1.0;
            }
        }
        out
    }

    /// The `[splinehelper]` at each arm's end, where the roads join (the editors snap to them).
    pub fn helper_lines(&self, plan: &Plan) -> String {
        use super::paths::num;
        let mut s = String::new();
        for (i, a) in self.arms.iter().enumerate() {
            let Some(ap) = plan.arms.get(i) else { continue };
            let p = a.at(ap.reach, 0.0);
            let z = self.rise(p) - a.profile.road_z;
            // (OMSI's order: x, height, forward; the heading a road arrives with)
            s.push_str(&format!("[splinehelper]\n{}\n{}\n{}\n{}\n{}\n0.1\n0\n\n", a.road, num(p.x), num(z), num(p.y), num(crate::roads::norm_deg(a.heading + 180.0))));
        }
        s
    }
}

/// A triangle cut in four until no side is longer than `max` metres.
fn split(t: [DVec2; 3], max: f64) -> Vec<[DVec2; 3]> {
    let long = (t[1] - t[0]).length().max((t[2] - t[1]).length()).max((t[0] - t[2]).length());
    if long <= max {
        return vec![t];
    }
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, bc, ca) = ((a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0);
    [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]].into_iter().flat_map(|q| split(q, max)).collect()
}

/// A painted island: its outline and stripes across it.
fn hatch(out: &mut Vec<Tri>, ring: &[DVec2], lift: &dyn Fn(DVec2) -> DVec3) {
    let m = ring.len();
    let up = DVec3::Z;
    let line = |out: &mut Vec<Tri>, a: DVec2, b: DVec2, w: f64| {
        let d = (b - a).normalize_or_zero();
        let n = DVec2::new(-d.y, d.x) * (w / 2.0);
        quad(out, [lift(a - n), lift(b - n), lift(b + n), lift(a + n)], [DVec2::ZERO; 4], up, &Stuff::Paint);
    };
    for q in 0..m {
        line(out, ring[q], ring[(q + 1) % m], 0.15);
    }
    // (stripes at 45°, two metres apart, inside the outline)
    let dir = DVec2::new(1.0, 1.0).normalize();
    let across = DVec2::new(-dir.y, dir.x);
    let (lo, hi) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.dot(across)), h.max(p.dot(across))));
    let mut c = (lo / 2.0).ceil() * 2.0;
    while c < hi {
        // where the line `p·across = c` crosses the outline
        let mut hits: Vec<f64> = Vec::new();
        for q in 0..m {
            let (a, b) = (ring[q], ring[(q + 1) % m]);
            let (da, db) = (a.dot(across) - c, b.dot(across) - c);
            if (da > 0.0) != (db > 0.0) {
                let p = a + (b - a) * (da / (da - db));
                hits.push(p.dot(dir));
            }
        }
        hits.sort_by(|a, b| a.total_cmp(b));
        for w in hits.chunks(2) {
            if let [s0, s1] = w {
                line(out, across * c + dir * *s0, across * c + dir * *s1, 0.3);
            }
        }
        c += 2.0;
    }
}

/// The arrows painted on a lane: their foot `t` out along arm `a`, the lane's middle `x`.
fn arrow_marks(out: &mut Vec<Tri>, a: &super::Arm, t: f64, x: f64, bits: u8, left_hand: bool, lift: &dyn Fn(DVec2) -> DVec3) {
    use super::arrow;
    let up = DVec3::Z;
    // (the arrow's own frame: `f` forward toward the centre, `s` to the driver's right)
    let at = |f: f64, s: f64| a.at(t + 5.0 - f, x - s);
    let bar = |out: &mut Vec<Tri>, p: (f64, f64), q: (f64, f64), w: f64| {
        let (pa, pb) = (at(p.0, p.1), at(q.0, q.1));
        let d = (pb - pa).normalize_or_zero();
        let n = DVec2::new(-d.y, d.x) * (w / 2.0);
        quad(out, [lift(pa - n), lift(pb - n), lift(pb + n), lift(pa + n)], [DVec2::ZERO; 4], up, &Stuff::Paint);
    };
    let head = |out: &mut Vec<Tri>, tip: (f64, f64), back: (f64, f64)| {
        let (pt, pb) = (at(tip.0, tip.1), at(back.0, back.1));
        let d = (pt - pb).normalize_or_zero();
        let n = DVec2::new(-d.y, d.x) * 0.35;
        out.extend(facing([lift(pt), lift(pb + n), lift(pb - n)], [DVec2::ZERO; 3], up, &Stuff::Paint));
    };
    let _ = left_hand;
    bar(out, (0.0, 0.0), (2.6, 0.0), 0.15);
    if bits & arrow::STRAIGHT != 0 {
        bar(out, (2.6, 0.0), (4.2, 0.0), 0.15);
        head(out, (5.0, 0.0), (4.1, 0.0));
    }
    for (bit, side) in [(arrow::RIGHT, 1.0), (arrow::LEFT, -1.0)] {
        if bits & bit != 0 {
            bar(out, (2.0, 0.0), (2.9, side * 0.7), 0.15);
            head(out, (3.3, side * 1.4), (2.85, side * 0.65));
        }
    }
    if bits & arrow::BACK != 0 {
        let side = if left_hand { 1.0 } else { -1.0 };
        bar(out, (2.6, 0.0), (3.2, side * 0.5), 0.15);
        bar(out, (3.2, side * 0.5), (2.6, side * 1.0), 0.15);
        head(out, (1.6, side * 1.0), (2.5, side * 1.0));
    }
}

/// The triangles as an object's model: one mesh, a material for each picture. `asphalt`: the
/// roadway's picture. Gives the model and the pictures to copy beside it (source, name).
pub fn model(tris: &[Tri], asphalt: Option<&Path>) -> (openmapper_mesh::Model, Vec<(PathBuf, String)>) {
    let mut mesh = openmapper_mesh::Mesh::default();
    let mut materials: Vec<openmapper_mesh::Material> = Vec::new();
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let mut by_key: HashMap<String, u32> = HashMap::new();
    let mut material = |key: String, file: Option<PathBuf>, colour: [f32; 4]| -> u32 {
        if let Some(m) = by_key.get(&key) {
            return *m;
        }
        let texture = file.as_ref().and_then(|f| {
            let name = f.file_name()?.to_string_lossy().to_string();
            if !files.iter().any(|(_, n)| n.eq_ignore_ascii_case(&name)) {
                files.push((f.clone(), name.clone()));
            }
            Some(name)
        });
        materials.push(openmapper_mesh::Material { name: key.clone(), color: colour, texture, ..Default::default() });
        let m = materials.len() as u32 - 1;
        by_key.insert(key, m);
        m
    };
    for t in tris {
        let (key, file) = match &t.stuff {
            Stuff::Asphalt => ("asphalt".to_string(), asphalt.map(Path::to_path_buf)),
            Stuff::Walk(f) | Stuff::Kerb(f) => (format!("walk {}", f.as_ref().map(|f| f.file.display().to_string()).unwrap_or_default()), f.as_ref().map(|f| f.file.clone())),
            // (the skirt is under the ground's edge: the footway's colour is enough)
            Stuff::Skirt => ("skirt".to_string(), None),
            Stuff::Paint => ("paint".to_string(), None),
            Stuff::Tint(c) => (format!("tint {:.2} {:.2} {:.2}", c[0], c[1], c[2]), None),
            Stuff::Surface(f) => (format!("surface {f}"), Some(PathBuf::from(f))),
            Stuff::Rail => ("rail".to_string(), None),
        };
        let c = t.stuff.colour();
        let colour = if file.is_some() { [1.0, 1.0, 1.0, 1.0] } else { c };
        let m = material(key, file, colour);
        let v: Vec<u32> = t.p.iter().map(|p| mesh.add_vertex(Vec3::new(p.x as f32, p.y as f32, p.z as f32))).collect();
        mesh.add_face(v, t.uv.iter().map(|u| Vec2::new(u.x as f32, u.y as f32)).collect(), m);
    }
    let model = openmapper_mesh::Model { parts: vec![openmapper_mesh::Part::new("junction", mesh)], materials };
    (model, files)
}

#[cfg(test)]
mod tests {
    use super::super::{Arm, Junction};
    use super::*;

    #[test]
    fn the_surfaces_face_up_and_meet_the_roads_at_the_arms_ends() {
        let mut j = Junction { arms: [12.0, 100.0, 215.0, 300.0].iter().map(|h| Arm { heading: *h, ..Default::default() }).collect(), slope: [0.03, 0.01], ..Default::default() };
        j.sort();
        let plan = j.plan();
        let tris = j.triangles(&plan);
        assert!(tris.iter().any(|t| t.stuff == Stuff::Paint));
        for t in tris.iter().filter(|t| matches!(t.stuff, Stuff::Asphalt | Stuff::Walk(_) | Stuff::Paint)) {
            let n = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]);
            assert!(n.z > 0.0, "{:?} faces down", t.stuff);
        }
        // the roadway covers what its outline encloses
        let area: f64 = tris.iter().filter(|t| t.stuff == Stuff::Asphalt).map(|t| (t.p[1] - t.p[0]).truncate().perp_dot((t.p[2] - t.p[0]).truncate()) / 2.0).sum();
        assert!((area - super::super::geom::area2(&plan.roadway).abs() / 2.0).abs() < 1e-6);
        // at each arm's end the footway stands at the kerb's height over the roadway there
        for (i, a) in j.arms.iter().enumerate() {
            let e = a.at(plan.arms[i].reach, a.profile.right + a.profile.walk_right / 2.0);
            let top = tris.iter().filter(|t| matches!(t.stuff, Stuff::Walk(_))).flat_map(|t| t.p).filter(|p| (p.truncate() - a.at(plan.arms[i].reach, a.profile.right)).length() < 1e-6).map(|p| p.z).next().unwrap();
            assert!((top - (j.rise(a.at(plan.arms[i].reach, a.profile.right)) + a.profile.kerb)).abs() < 1e-9);
            let _ = e;
        }
        let (m, files) = model(&tris, Some(Path::new("/x/asphalt.dds")));
        assert_eq!(files.len(), 1);
        assert!(m.materials.iter().any(|x| x.texture.as_deref() == Some("asphalt.dds")));
        assert_eq!(m.parts[0].mesh.faces.len(), tris.len());
        assert!(j.helper_lines(&plan).matches("[splinehelper]").count() == 4);
    }
}
