//! Bus bays (a lay-by cut into the roadside for a bus to stop out of the traffic): the
//! geometry and the road types, without the editor.
//!
//! A bay never changes the road beside it. Only the stretch of the bay itself, the stop and
//! its two tapers, is cut out of the road and given a copy of the road's own type with the
//! footway of the bay's side taken off and the roadway's asphalt carried on outwards by the
//! bay's depth (`stretch`): the same textures at the same scale, the same lanes, the other
//! side as it was. The footway taken off becomes a spline type of its own (`footway`, the kerb
//! at its middle line) that is laid along the new kerb: out along a taper, beside the stop at
//! the bay's depth, back along the second taper, where it meets the road's own footway again.
//! Its ends lie where the road's footway ends, so the walkers' paths go on through it (the
//! game links paths whose ends meet). A bus lane forks off the road's outer lane at the
//! bay's start and joins it again at its end, an invisible path spline of its own.
//!
//! The kerb is laid as OMSI lays any spline, in arcs: a taper is a pair of arcs (a biarc) from
//! the road's kerb to the bay's, beside the stop the road's own pieces offset sideways exactly
//! (an arc keeps its centre).

use glam::{DVec2, DVec3};
use omsi_geometry::SplineCurve;

use crate::roads::Seg;

/// The side of the road a bay is on, seen along the road's way (its splines' direction).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// +1 right, -1 left: the sign of a sideways offset towards it.
    pub fn sign(self) -> f64 {
        match self {
            Side::Right => 1.0,
            Side::Left => -1.0,
        }
    }
}

/// The bay's sizes (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    /// The stretch where a bus stands, at the bay's full depth.
    pub stop: f64,
    /// How far the kerb moves out.
    pub depth: f64,
    /// The tapers into and out of the bay, along the road.
    pub taper_in: f64,
    pub taper_out: f64,
}

impl Sizes {
    pub fn total(&self) -> f64 {
        self.taper_in + self.stop + self.taper_out
    }
}

// ------------------------------------------------------------------ the road types

/// One `[tag]` of a spline type's text and the lines that follow it.
#[derive(Debug, Clone)]
struct Item {
    tag: String,
    lines: Vec<String>,
}

impl Item {
    /// The lines that are a number (index of the line, value).
    fn values(&self) -> Vec<(usize, f32)> {
        self.lines.iter().enumerate().filter_map(|(i, l)| Some((i, l.trim().parse::<f32>().ok()?))).collect()
    }

    fn value(&self, nth: usize) -> Option<f32> {
        self.values().get(nth).map(|v| v.1)
    }

    fn set(&mut self, nth: usize, v: f32) {
        if let Some((i, _)) = self.values().get(nth).copied() {
            self.lines[i] = num(v);
        }
    }

    fn new(tag: &str, values: &[String]) -> Item {
        let mut lines = values.to_vec();
        lines.push(String::new());
        Item { tag: tag.to_string(), lines }
    }
}

fn num(v: f32) -> String {
    let v = if v.abs() < 5e-5 { 0.0 } else { v };
    format!("{v:.4}")
}

fn items_of(text: &str) -> Vec<Item> {
    let mut items = vec![Item { tag: String::new(), lines: Vec::new() }];
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') && t.ends_with(']') {
            items.push(Item { tag: t.to_lowercase(), lines: Vec::new() });
        } else {
            items.last_mut().unwrap().lines.push(l.trim_end_matches('\r').to_string());
        }
    }
    items
}

fn text_of(items: &[Item]) -> String {
    let mut out = String::new();
    for i in items {
        if !i.tag.is_empty() {
            out.push_str(&i.tag);
            out.push('\n');
        }
        for l in &i.lines {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

/// A street lane of the road type, as its `[path]` gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    pub x: f32,
    /// Its height on the road.
    pub y: f32,
    pub width: f32,
    /// 0 with the spline's way, 1 against it, 2 both.
    pub direction: i32,
}

/// What a road type is across, on the side a bay is made (in the type's own frame: x right of
/// its middle line as it is drawn unmirrored).
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The roadway's edge on that side, where the kerb is.
    pub edge: f32,
    /// The roadway's height.
    pub road_h: f32,
    /// The middle of the roadway (a road with one footway is not drawn round its roadway).
    pub centre: f32,
    /// How far the footway reaches beyond the kerb (0: none), and how high it is.
    pub footway: f32,
    pub top: f32,
    /// The street lane nearest the kerb, which the bay's bus lane leaves and joins.
    pub lane: Option<Lane>,
    /// The `[path]`s of the road type the footway took with it (their numbers): the stretch
    /// has the others, in the same order.
    pub gone_paths: Vec<usize>,
}

/// The road type's roadway: its two edges and its height, from its lowest height profiles.
pub fn roadway(text: &str) -> Option<(f32, f32, f32)> {
    let items = items_of(text);
    let heights: Vec<(f32, f32, f32)> = items.iter().filter(|i| i.tag == "[heightprofile]").filter_map(|i| {
        let v = i.values();
        (v.len() >= 3).then(|| (v[0].1.min(v[1].1), v[0].1.max(v[1].1), v[2].1.min(v.get(3).map(|x| x.1).unwrap_or(v[2].1))))
    }).collect();
    let road_h = heights.iter().map(|h| h.2).fold(f32::MAX, f32::min);
    let low: Vec<&(f32, f32, f32)> = heights.iter().filter(|h| (h.2 - road_h).abs() < 0.02).collect();
    if low.is_empty() {
        return None;
    }
    let lo = low.iter().map(|h| h.0).fold(f32::MAX, f32::min);
    let hi = low.iter().map(|h| h.1).fold(f32::MIN, f32::max);
    (hi - lo > 0.5 && lo.abs() < 60.0 && hi.abs() < 60.0).then_some((lo, hi, road_h))
}

/// The road types of a bay on the type `text` on its side `pside` (+1 right, -1 left of its
/// own middle line), `depth` m deep.
#[derive(Debug, Clone)]
pub struct Texts {
    /// The road over the bay's stretch: the footway off, the roadway carried out by the depth.
    pub stretch: String,
    /// The footway alone, its kerb at its middle line (x = 0), reaching out on `pside`.
    pub footway: String,
    pub section: Section,
}

const EPS: f32 = 0.01;

/// A profile point: x across, height, u, v per metre.
type Point = (f32, f32, f32, f32);

/// The road types of a bay (see [`Texts`]); None where the type has no roadway, or nothing
/// beyond its kerb on that side (there is no kerb to move out).
pub fn bay_texts(text: &str, pside: f64, depth: f64) -> Option<Texts> {
    let items = items_of(text);
    let (lo, hi, road_h) = roadway(text)?;
    let s = if pside >= 0.0 { 1.0f32 } else { -1.0 };
    let edge = if s > 0.0 { hi } else { lo };
    let depth = depth as f32;
    // (across from the kerb, outwards positive)
    let out = |x: f32| (x - edge) * s;
    let beyond = |x: f32| out(x) > EPS;
    let at_edge = |x: f32| out(x).abs() <= EPS;
    // the profiles with their points
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (ix, i) in items.iter().enumerate() {
        match i.tag.as_str() {
            "[profile]" => groups.push((ix, Vec::new())),
            "[profilepnt]" => {
                if let Some(g) = groups.last_mut()
                    && g.1.last().map(|l| *l + 1 == ix).unwrap_or(ix == g.0 + 1)
                {
                    g.1.push(ix);
                }
            }
            _ => {}
        }
    }
    let point = |ix: usize| -> Option<(f32, f32, f32, f32)> {
        let v = items[ix].values();
        (v.len() >= 4).then(|| (v[0].1, v[1].1, v[2].1, v[3].1))
    };
    // what of each profile the stretch keeps and what the footway takes
    let mut drop_stretch: Vec<usize> = Vec::new();
    let mut drop_foot: Vec<usize> = Vec::new();
    let (mut footway, mut top) = (0.0f32, road_h);
    // the roadway's profile at the kerb: its texture, the kerb's point, u along x, its x range
    let mut asphalt: Option<(String, Point, f32, (f32, f32))> = None;
    for (pix, pts) in &groups {
        let p: Vec<(usize, (f32, f32, f32, f32))> = pts.iter().filter_map(|i| point(*i).map(|q| (*i, q))).collect();
        let keep: Vec<bool> = p.iter().map(|(_, q)| !beyond(q.0) && !(at_edge(q.0) && q.1 > road_h + 0.03)).collect();
        let take: Vec<bool> = p.iter().map(|(_, q)| beyond(q.0) || at_edge(q.0)).collect();
        if keep.iter().filter(|k| **k).count() < 2 {
            drop_stretch.push(*pix);
            drop_stretch.extend(pts.iter().copied());
        } else {
            drop_stretch.extend(p.iter().zip(&keep).filter(|(_, k)| !**k).map(|((i, _), _)| *i));
            // (the asphalt that ends at the kerb goes on into the bay)
            if asphalt.is_none() {
                let kept: Vec<(f32, f32, f32, f32)> = p.iter().zip(&keep).filter(|(_, k)| **k).map(|((_, q), _)| *q).collect();
                if let Some(at) = kept.iter().find(|q| at_edge(q.0) && (q.1 - road_h).abs() < 0.03) {
                    let inner = kept.iter().filter(|q| !at_edge(q.0)).min_by(|a, b| (a.0 - edge).abs().total_cmp(&(b.0 - edge).abs()).reverse());
                    if let Some(inner) = inner {
                        let du_dx = (at.2 - inner.2) / (at.0 - inner.0);
                        let tex = items[*pix].values().first().map(|v| items[*pix].lines[v.0].trim().to_string()).unwrap_or_else(|| "0".into());
                        asphalt = Some((tex, *at, du_dx, (inner.0.min(at.0), inner.0.max(at.0))));
                    }
                }
            }
        }
        // (the kerb's face stands at the kerb itself: its points are all at it, one above another)
        let taken: Vec<(f32, f32, f32, f32)> = p.iter().zip(&take).filter(|(_, t)| **t).map(|((_, q), _)| *q).collect();
        let face = taken.iter().map(|q| q.1).fold(f32::MIN, f32::max) - taken.iter().map(|q| q.1).fold(f32::MAX, f32::min) > 0.02;
        if taken.len() < 2 || !(taken.iter().any(|q| beyond(q.0)) || face) {
            drop_foot.push(*pix);
            drop_foot.extend(pts.iter().copied());
        } else {
            drop_foot.extend(p.iter().zip(&take).filter(|(_, k)| !**k).map(|((i, _), _)| *i));
            footway = taken.iter().map(|q| out(q.0)).fold(footway, f32::max);
            top = taken.iter().map(|q| q.1).fold(top, f32::max);
        }
    }
    if footway < 0.2 {
        return None;
    }
    let (tex, at, du_dx, (x_lo, x_hi)) = asphalt?;
    // the lanes: those beyond the kerb are the footway's
    let mut lanes: Vec<Lane> = Vec::new();
    let mut gone_paths: Vec<usize> = Vec::new();
    for (path_no, i) in items.iter().filter(|i| i.tag == "[path]").enumerate() {
        let v = i.values();
        if v.len() >= 5 {
            if beyond(v[1].1) {
                gone_paths.push(path_no);
            } else if v[0].1 as i32 == 0 {
                lanes.push(Lane { x: v[1].1, y: v[2].1, width: v[3].1, direction: v[4].1 as i32 });
            }
        }
    }
    let lane = lanes.iter().copied().max_by(|a, b| (a.x * s).total_cmp(&(b.x * s)));
    let centre = (lo + hi) / 2.0;

    // ---- the stretch
    let mut st: Vec<Item> = Vec::new();
    let mut path_no = 0;
    for (ix, i) in items.iter().enumerate() {
        if drop_stretch.contains(&ix) {
            continue;
        }
        let mut i = i.clone();
        match i.tag.as_str() {
            "[heightprofile]" => {
                let (Some(a), Some(b)) = (i.value(0), i.value(1)) else {
                    st.push(i);
                    continue;
                };
                match (beyond(a) || at_edge(a), beyond(b) || at_edge(b)) {
                    (true, true) => continue,
                    (true, false) => i.set(0, edge),
                    (false, true) => i.set(1, edge),
                    _ => {}
                }
            }
            "[path]" => {
                let gone = gone_paths.contains(&path_no);
                path_no += 1;
                if gone {
                    continue;
                }
            }
            "[friendlyname]" => {
                if let Some(l) = i.lines.iter_mut().find(|l| !l.trim().is_empty()) {
                    *l = format!("{} bay {:.1} m", l.trim(), depth);
                }
            }
            _ => {}
        }
        st.push(i);
    }
    // the bay's asphalt: the roadway's own texture at the roadway's scale (u per metre as
    // across the roadway), taken from round the middle of the lane next to it, where no line
    // is painted, in bands of at most 0.6 lane mirrored to and fro (the band's edges meet:
    // no seam, and never a column of the picture smeared across the bay)
    let lane_w = lane.map(|l| (l.width / 0.9).clamp(2.0, 5.0)).unwrap_or(3.5);
    let lane_x = lane.map(|l| l.x).unwrap_or(edge - s * lane_w / 2.0).clamp(x_lo, x_hi);
    let u_c = at.2 + du_dx * (lane_x - at.0);
    let bands = (depth / (0.6 * lane_w)).ceil().max(1.0);
    let band = depth / bands;
    let half_u = (band * du_dx).abs() / 2.0;
    let mut add: Vec<Item> = Vec::new();
    for k in 0..bands as usize {
        let (xa, xb) = (edge + s * band * k as f32, edge + s * band * (k + 1) as f32);
        let (ua, ub) = if k % 2 == 0 { (u_c - half_u, u_c + half_u) } else { (u_c + half_u, u_c - half_u) };
        // (points left to right, as the roadway's: the face looks up)
        let (p, q) = if s > 0.0 { ((xa, ua), (xb, ub)) } else { ((xb, ub), (xa, ua)) };
        add.push(Item::new("[profile]", std::slice::from_ref(&tex)));
        add.push(Item::new("[profilepnt]", &[num(p.0), num(at.1), num(p.1), num(at.3)]));
        add.push(Item::new("[profilepnt]", &[num(q.0), num(at.1), num(q.1), num(at.3)]));
    }
    let (ha, hb) = if s > 0.0 { (edge, edge + depth) } else { (edge - depth, edge) };
    let height = Item::new("[heightprofile]", &[num(ha), num(hb), num(road_h), num(road_h)]);
    // (the profiles after the last profile, the height after the last height profile)
    let last_profile = st.iter().rposition(|i| i.tag == "[profilepnt]" || i.tag == "[profile]").unwrap_or(st.len() - 1);
    for (k, it) in add.into_iter().enumerate() {
        st.insert(last_profile + 1 + k, it);
    }
    match st.iter().rposition(|i| i.tag == "[heightprofile]") {
        Some(h) => st.insert(h + 1, height),
        None => st.push(height),
    }

    // ---- the footway: what lay beyond the kerb, the kerb at x 0
    let mut ft: Vec<Item> = Vec::new();
    let mut path_no = 0;
    for (ix, i) in items.iter().enumerate() {
        if drop_foot.contains(&ix) {
            continue;
        }
        let mut i = i.clone();
        match i.tag.as_str() {
            "[profilepnt]" => {
                if let Some(x) = i.value(0) {
                    i.set(0, x - edge);
                }
            }
            "[heightprofile]" => {
                let (Some(a), Some(b)) = (i.value(0), i.value(1)) else { continue };
                let (fa, fb) = (beyond(a) || at_edge(a), beyond(b) || at_edge(b));
                if !fa && !fb {
                    continue;
                }
                let (na, nb) = (if fa { a } else { edge }, if fb { b } else { edge });
                if (na - nb).abs() < EPS {
                    continue;
                }
                i.set(0, na - edge);
                i.set(1, nb - edge);
            }
            "[path]" => {
                let gone = gone_paths.contains(&path_no);
                path_no += 1;
                if !gone {
                    continue;
                }
                if let Some(x) = i.value(1) {
                    i.set(1, x - edge);
                }
            }
            "[friendlyname]" => {
                if let Some(l) = i.lines.iter_mut().find(|l| !l.trim().is_empty()) {
                    *l = format!("{} footway", l.trim());
                }
            }
            // (its cant reaches as the road's did, from the road's middle: none of it here)
            "[halfcantwidth]" => continue,
            _ => {}
        }
        ft.push(i);
    }
    Some(Texts { stretch: text_of(&st), footway: text_of(&ft), section: Section { edge, road_h, centre, footway, top, lane, gone_paths } })
}

/// The invisible path spline of the bay's bus lane: one street lane on its middle line, the
/// spline's way, at height `y`, `width` wide.
pub fn lane_text(y: f32, width: f32) -> String {
    format!("File created with openMapper\n\n[friendlyname]\nBus bay lane\n\n[onlyeditor]\n\n[path]\n0\n0\n{}\n{}\n0\n", num(y), num(width))
}

/// A road's path rules (by the number of their path) on the stretch, which lost the paths
/// `gone`: those of a lost path go, the others are numbered as the stretch has them.
pub fn renumber_rules(rules: &[omsi_map::MapRule], gone: &[usize]) -> Vec<omsi_map::MapRule> {
    rules
        .iter()
        .filter(|r| r.path_index < 0 || !gone.contains(&(r.path_index as usize)))
        .map(|r| {
            let mut r = r.clone();
            if r.path_index >= 0 {
                r.path_index -= gone.iter().filter(|g| **g < r.path_index as usize).count() as i32;
            }
            r
        })
        .collect()
}

// ------------------------------------------------------------------ the geometry

/// Right of a heading (OMSI's: 0 north, clockwise).
fn right(h: f64) -> DVec2 {
    let d = SplineCurve::dir(h);
    DVec2::new(d.y, -d.x)
}

/// Turn from heading `a` to `b`, -180..180 (clockwise positive).
fn turn(a: f64, b: f64) -> f64 {
    (b - a + 540.0).rem_euclid(360.0) - 180.0
}

/// A road chain's middle line, its pieces each with where it begins along the chain.
#[derive(Debug, Clone)]
pub struct RoadLine {
    pub pieces: Vec<(f64, SplineCurve)>,
}

impl RoadLine {
    /// Where along the chain the line starts and ends.
    pub fn start(&self) -> f64 {
        self.pieces.first().map(|p| p.0).unwrap_or(0.0)
    }

    pub fn total(&self) -> f64 {
        self.pieces.last().map(|(at, c)| at + c.length).unwrap_or(0.0)
    }

    /// The part of the line round `from..to`, `reach` m on either side (whole pieces, their
    /// places along the chain kept): what a bay there is measured against.
    pub fn around(&self, from: f64, to: f64, reach: f64) -> RoadLine {
        RoadLine { pieces: self.pieces.iter().filter(|(at, c)| at + c.length >= from - reach && *at <= to + reach).cloned().collect() }
    }

    /// The piece at `s` and the distance along it.
    fn at(&self, s: f64) -> (&SplineCurve, f64) {
        let i = self.pieces.iter().rposition(|(at, _)| *at <= s + 1e-9).unwrap_or(0);
        let (at, c) = &self.pieces[i];
        (c, (s - at).clamp(0.0, c.length))
    }

    pub fn point(&self, s: f64) -> DVec3 {
        let (c, l) = self.at(s);
        c.point_at(l)
    }

    pub fn heading(&self, s: f64) -> f64 {
        let (c, l) = self.at(s);
        c.heading_at(l)
    }

    pub fn slope(&self, s: f64) -> f64 {
        let (c, l) = self.at(s);
        c.slope_at(l)
    }

    /// The point `lat` m right (negative: left) of the middle line at `s`.
    pub fn offset(&self, s: f64, lat: f64) -> DVec2 {
        self.point(s).truncate() + right(self.heading(s)) * lat
    }

    /// Where `p` lies: the distance along the line of its nearest point and how far right of
    /// the line it is (negative: left).
    pub fn project(&self, p: DVec2) -> (f64, f64) {
        let (start, total) = (self.start(), self.total());
        let n = ((total - start) / 0.5).ceil().max(2.0) as usize;
        let step = (total - start) / n as f64;
        let d = |s: f64| (self.point(s).truncate() - p).length_squared();
        let mut best = (start, f64::MAX);
        for i in 0..=n {
            let s = start + step * i as f64;
            let v = d(s);
            if v < best.1 {
                best = (s, v);
            }
        }
        // (golden section round the nearest sample)
        let (mut a, mut b) = ((best.0 - step).max(start), (best.0 + step).min(total));
        for _ in 0..40 {
            let (m1, m2) = (a + (b - a) * 0.382, a + (b - a) * 0.618);
            if d(m1) < d(m2) { b = m2 } else { a = m1 }
        }
        let s = (a + b) / 2.0;
        (s, (p - self.point(s).truncate()).dot(right(self.heading(s))))
    }

    /// The line between `s0` and `s1`, `lat` m to its right, in the arcs OMSI lays: each
    /// piece's part offset exactly (an arc keeps its centre and its angle). None where a bend
    /// is too tight for that offset on its inner side.
    pub fn parallel(&self, s0: f64, s1: f64, lat: f64) -> Option<Vec<Seg>> {
        let mut out = Vec::new();
        for (at, c) in &self.pieces {
            let (l0, l1) = ((s0 - at).max(0.0), (s1 - at).min(c.length));
            if l1 - l0 < 0.02 {
                continue;
            }
            let start = c.point_at(l0).truncate() + right(c.heading_at(l0)) * lat;
            let (radius, length) = if c.radius == 0.0 {
                (0.0, l1 - l0)
            } else {
                let r = c.radius - lat;
                if r.abs() < 1.0 || r.signum() != c.radius.signum() {
                    return None;
                }
                (r, (l1 - l0) * r / c.radius)
            };
            out.push(Seg { start, heading: c.heading_at(l0).rem_euclid(360.0), length, radius });
        }
        Some(out)
    }
}

/// A segment's point and heading at `t` m along it.
pub fn seg_at(g: &Seg, t: f64) -> (DVec2, f64) {
    let c = g.curve();
    (c.point_at(t).truncate(), c.heading_at(t))
}

pub fn seg_end(g: &Seg) -> (DVec2, f64) {
    seg_at(g, g.length)
}

/// The one arc from `a` leaving with heading `h` that ends at `b`.
fn arc_to(a: DVec2, h: f64, b: DVec2) -> Seg {
    let t = SplineCurve::dir(h);
    let c = b - a;
    let len = c.length();
    // (the angle from the heading to the chord, clockwise positive: the arc turns twice it)
    let theta = -(t.x * c.y - t.y * c.x).atan2(t.dot(c));
    if theta.abs() < 1e-7 {
        return Seg { start: a, heading: h.rem_euclid(360.0), length: len, radius: 0.0 };
    }
    let radius = len / (2.0 * theta.sin());
    Seg { start: a, heading: h.rem_euclid(360.0), length: (radius * 2.0 * theta).abs(), radius }
}

/// Two arcs from `p0` leaving with heading `h0` to `p1` arriving with heading `h1`, meeting
/// where they turn alike (the biarc with equal tangents). None where there is none forward.
pub fn biarc(p0: DVec2, h0: f64, p1: DVec2, h1: f64) -> Option<[Seg; 2]> {
    let (t0, t1) = (SplineCurve::dir(h0), SplineCurve::dir(h1));
    let v = p1 - p0;
    let t = t0 + t1;
    let a = 2.0 * (t0.dot(t1) - 1.0);
    let b = -2.0 * v.dot(t);
    let c = v.dot(v);
    let d = if a.abs() < 1e-12 {
        if v.dot(t) <= 1e-9 {
            return None;
        }
        c / (2.0 * v.dot(t))
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc < 0.0 {
            return None;
        }
        (-b - disc.sqrt()) / (2.0 * a)
    };
    if d.is_nan() || d <= 0.0 || !d.is_finite() {
        return None;
    }
    let j = (p0 + t0 * d + p1 - t1 * d) / 2.0;
    let first = arc_to(p0, h0, j);
    let (_, hj) = seg_end(&first);
    let second = arc_to(j, hj, p1);
    // (both forward and arriving the way asked)
    if turn(seg_end(&second).1, h1).abs() > 0.05 || first.length > v.length() * 3.0 || second.length > v.length() * 3.0 {
        return None;
    }
    Some([first, second])
}

/// The line from `lat0` m right of the road at `a` out to `lat1` over `taper_in`, along at
/// `lat1` and back to `lat0` over `taper_out`, ending at `b` (`b - a`: the whole bay).
pub fn bay_line(road: &RoadLine, a: f64, b: f64, taper_in: f64, taper_out: f64, lat0: f64, lat1: f64) -> Option<Vec<Seg>> {
    let (m0, m1) = (a + taper_in, b - taper_out);
    if m1 < m0 - 1e-6 || a < road.start() - 1e-6 || b > road.total() + 1e-6 {
        return None;
    }
    let mut out = Vec::new();
    out.extend(biarc(road.offset(a, lat0), road.heading(a), road.offset(m0, lat1), road.heading(m0))?);
    out.extend(road.parallel(m0, m1, lat1)?);
    out.extend(biarc(road.offset(m1, lat1), road.heading(m1), road.offset(b, lat0), road.heading(b))?);
    Some(out)
}

/// The segments run the other way (from the last one's end back to the first's start).
pub fn reversed(segs: &[Seg]) -> Vec<Seg> {
    segs.iter().rev().map(|g| {
        let (p, h) = seg_end(g);
        Seg { start: p, heading: (h + 180.0).rem_euclid(360.0), length: g.length, radius: -g.radius }
    }).collect()
}

/// Points along the segments, about every `step` m.
pub fn samples(segs: &[Seg], step: f64) -> Vec<DVec2> {
    let mut out = Vec::new();
    for g in segs {
        let n = (g.length / step).ceil().max(1.0) as usize;
        for i in 0..=n {
            out.push(seg_at(g, g.length * i as f64 / n as f64).0);
        }
    }
    out
}

/// Whether the line keeps between `lat0` and `lat1` m beside the road (all of it outward of
/// the road's kerb, none of it past the bay's): a bay never turns in under the roadway.
pub fn keeps_out(road: &RoadLine, segs: &[Seg], lat0: f64, lat1: f64) -> bool {
    let (lo, hi) = (lat0.min(lat1) - 0.05, lat0.max(lat1) + 0.05);
    samples(segs, 0.5).into_iter().all(|p| {
        let (_, l) = road.project(p);
        l >= lo && l <= hi
    })
}

/// The side of the road the cursor is on: right or left of the roadway's middle, `centre` m
/// right of the road's line (`centre` as the road is drawn, mirrored or not).
pub fn side_of(road: &RoadLine, cursor: DVec2, centre: f64) -> (Side, f64) {
    let (s, lat) = road.project(cursor);
    (if lat >= centre { Side::Right } else { Side::Left }, s)
}

/// Where the bay goes along a road `total` m long, its stop centred on `at`: its start and
/// end. A start or an end within 0.6 m of a joint between the road's pieces goes to the
/// joint (the road is not cut into a sliver there). With `fit` a bay too near an end of the
/// road is slid along to where it fits, else None; None too where the road is too short.
pub fn place(at: f64, total: f64, sizes: &Sizes, joints: &[f64], fit: bool) -> Option<(f64, f64)> {
    let len = sizes.total();
    let margin = 1.0;
    let (lo, hi) = (margin, total - margin - len);
    if hi < lo {
        return None;
    }
    let mut a = at - sizes.stop / 2.0 - sizes.taper_in;
    if a < lo || a > hi {
        if !fit {
            return None;
        }
        a = a.clamp(lo, hi);
    }
    let snap = |p: f64| joints.iter().copied().filter(|j| (j - p).abs() < 0.6).min_by(|x, y| (x - p).abs().total_cmp(&(y - p).abs())).unwrap_or(p);
    Some((snap(a), snap(a + len)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(len: f64, heading: f64) -> RoadLine {
        let c = SplineCurve::from_map(&omsi_map::MapSpline { heading, length: len, ..Default::default() }, DVec2::ZERO);
        RoadLine { pieces: vec![(0.0, c)] }
    }

    /// A road of pieces: a straight, an arc of `radius` (right positive), a straight.
    fn bent(radius: f64) -> RoadLine {
        let mut pieces = Vec::new();
        let (mut p, mut h, mut at) = (DVec2::ZERO, 30.0, 0.0);
        for (len, r) in [(40.0, 0.0), (70.0, radius), (40.0, 0.0)] {
            let s = omsi_map::MapSpline { pos: [p.x, p.y, 0.0], heading: h, length: len, radius: r, ..Default::default() };
            let c = SplineCurve::from_map(&s, DVec2::ZERO);
            p = c.end_point().truncate();
            h = c.heading_at(len);
            pieces.push((at, c));
            at += len;
        }
        RoadLine { pieces }
    }

    fn joined(segs: &[Seg]) {
        for w in segs.windows(2) {
            let (p, h) = seg_end(&w[0]);
            assert!((p - w[1].start).length() < 1e-6, "a gap of {}", (p - w[1].start).length());
            assert!(turn(h, w[1].heading).abs() < 1e-4, "a kink of {}°", turn(h, w[1].heading));
        }
    }

    #[test]
    fn a_biarc_meets_both_ends_and_both_headings() {
        for (p1, h1) in [(DVec2::new(3.0, 15.0), 0.0), (DVec2::new(-3.0, 15.0), 0.0), (DVec2::new(8.0, 18.0), 35.0), (DVec2::new(0.0, 20.0), 0.0)] {
            let [a, b] = biarc(DVec2::ZERO, 0.0, p1, h1).unwrap();
            joined(&[a, b]);
            let (end, h) = seg_end(&b);
            assert!((end - p1).length() < 1e-6, "{end} for {p1}");
            assert!(turn(h, h1).abs() < 1e-4);
        }
        // the classic reverse curve: two arcs of (L² + D²) / 4D, turning opposite ways
        let [a, b] = biarc(DVec2::ZERO, 0.0, DVec2::new(3.0, 15.0), 0.0).unwrap();
        assert!((a.radius - (225.0 + 9.0) / 12.0).abs() < 1e-6, "{}", a.radius);
        assert!((b.radius + a.radius).abs() < 1e-6);
    }

    /// Both sides of a straight road: the kerb goes out by the depth, never in, its tapers as
    /// long as asked along the road, and it ends where it started from, on the road's kerb.
    #[test]
    fn the_kerb_goes_outward_on_both_sides_of_a_straight_road() {
        let road = straight(200.0, 70.0);
        let sz = Sizes { stop: 20.0, depth: 3.0, taper_in: 15.0, taper_out: 12.0 };
        for side in [Side::Right, Side::Left] {
            let (lat0, lat1) = (side.sign() * 4.5, side.sign() * 7.5);
            let segs = bay_line(&road, 60.0, 60.0 + sz.total(), sz.taper_in, sz.taper_out, lat0, lat1).unwrap();
            joined(&segs);
            assert!(keeps_out(&road, &segs, lat0, lat1));
            // the tapers' lengths along the road, and the stop at the full depth
            let (s_in, l_in) = road.project(seg_end(&segs[1]).0);
            assert!((s_in - 75.0).abs() < 1e-6 && (l_in - lat1).abs() < 1e-6, "{s_in} {l_in}");
            let last = segs.len() - 2;
            let (s_out, l_out) = road.project(segs[last].start);
            assert!((s_out - 95.0).abs() < 1e-6 && (l_out - lat1).abs() < 1e-6, "{s_out} {l_out}");
            // its ends on the road's kerb, along the road
            let (s0, l0) = road.project(segs[0].start);
            let (end, h) = seg_end(segs.last().unwrap());
            let (s1, l1) = road.project(end);
            assert!((s0 - 60.0).abs() < 1e-6 && (l0 - lat0).abs() < 1e-6);
            assert!((s1 - 107.0).abs() < 1e-6 && (l1 - lat0).abs() < 1e-6);
            assert!(turn(segs[0].heading, 70.0).abs() < 1e-6 && turn(h, 70.0).abs() < 1e-6);
            // the taper out is monotonic: it only ever goes further out
            let mut was = lat0 * side.sign();
            for p in samples(&segs[..2], 0.25) {
                let l = road.project(p).1 * side.sign();
                assert!(l >= was - 1e-6, "back in: {l} after {was}");
                was = l;
            }
        }
    }

    /// On a bend either way, on its inner and its outer side, the kerb keeps between the
    /// road's kerb and the bay's depth and runs on without a kink.
    #[test]
    fn the_kerb_goes_outward_on_curved_roads() {
        for radius in [60.0, -60.0, 150.0] {
            let road = bent(radius);
            let sz = Sizes { stop: 25.0, depth: 3.0, taper_in: 15.0, taper_out: 15.0 };
            for side in [Side::Right, Side::Left] {
                let (lat0, lat1) = (side.sign() * 5.0, side.sign() * 8.0);
                // (the bay on the bend, the tapers on the straights' ends)
                let segs = bay_line(&road, 30.0, 30.0 + sz.total(), sz.taper_in, sz.taper_out, lat0, lat1).unwrap();
                joined(&segs);
                assert!(keeps_out(&road, &segs, lat0, lat1), "r {radius} {side:?}");
                // beside the stop exactly at the depth
                for p in samples(&road.parallel(45.0, 70.0, lat1).unwrap(), 1.0) {
                    assert!((road.project(p).1 - lat1).abs() < 1e-3);
                }
                for g in &segs[2..segs.len() - 2] {
                    for i in 0..=10 {
                        let (p, _) = seg_at(g, g.length * i as f64 / 10.0);
                        assert!((road.project(p).1 - lat1).abs() < 1e-3, "r {radius} {side:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_side_is_the_one_the_cursor_is_on() {
        // heading east: right is south
        let road = straight(100.0, 90.0);
        assert_eq!(side_of(&road, DVec2::new(40.0, -3.0), 0.0).0, Side::Right);
        assert_eq!(side_of(&road, DVec2::new(40.0, 3.0), 0.0).0, Side::Left);
        // (a roadway drawn 2 m right of the line: 1 m right of the line is still its left half)
        assert_eq!(side_of(&road, DVec2::new(40.0, -1.0), 2.0).0, Side::Left);
        let (_, s) = side_of(&road, DVec2::new(40.0, -3.0), 0.0);
        assert!((s - 40.0).abs() < 1e-6);
    }

    #[test]
    fn the_bay_is_placed_at_the_cursor_and_kept_off_the_ends() {
        let sz = Sizes { stop: 20.0, depth: 3.0, taper_in: 15.0, taper_out: 15.0 };
        assert_eq!(place(100.0, 300.0, &sz, &[], false), Some((75.0, 125.0)));
        assert_eq!(place(10.0, 300.0, &sz, &[], false), None);
        assert_eq!(place(10.0, 300.0, &sz, &[], true), Some((1.0, 51.0)));
        assert_eq!(place(10.0, 40.0, &sz, &[], true), None);
        // (to a joint near by)
        assert_eq!(place(100.0, 300.0, &sz, &[75.4, 200.0], false), Some((75.4, 125.0)));
    }

    /// The bus lane forks off the outer lane where the bay starts and is back on it where it
    /// ends; the footway's walkers' path starts where the road's ended.
    #[test]
    fn the_paths_go_on_through_the_bay() {
        let road = bent(-80.0);
        let sz = Sizes { stop: 20.0, depth: 3.0, taper_in: 15.0, taper_out: 15.0 };
        let (a, b) = (20.0, 20.0 + sz.total());
        let (edge, walk, lane) = (3.5, 5.0, 1.75);
        let kerb = bay_line(&road, a, b, 15.0, 15.0, edge, edge + 3.0).unwrap();
        // the footway's path 1.5 m beyond the kerb: as the road's at the bay's two ends
        let along = |segs: &[Seg], t: f64, off: f64| {
            let mut t = t;
            for g in segs {
                if t <= g.length + 1e-9 {
                    let (p, h) = seg_at(g, t);
                    return p + right(h) * off;
                }
                t -= g.length;
            }
            let (p, h) = seg_end(segs.last().unwrap());
            p + right(h) * off
        };
        let len: f64 = kerb.iter().map(|g| g.length).sum();
        assert!((along(&kerb, 0.0, walk - edge) - road.offset(a, walk)).length() < 1e-6);
        assert!((along(&kerb, len, walk - edge) - road.offset(b, walk)).length() < 1e-6);
        // the bus lane: from the lane, out to the bay's middle, back to the lane
        let bus = bay_line(&road, a, b, 15.0, 15.0, lane, edge + 1.5).unwrap();
        joined(&bus);
        assert!((bus[0].start - road.offset(a, lane)).length() < 1e-6);
        let (end, h) = seg_end(bus.last().unwrap());
        assert!((end - road.offset(b, lane)).length() < 1e-6 && turn(h, road.heading(b)).abs() < 1e-4);
        // run the other way it is the same line backwards
        let back = reversed(&bus);
        joined(&back);
        assert!((back[0].start - end).length() < 1e-6);
        assert!((seg_end(back.last().unwrap()).0 - bus[0].start).length() < 1e-6);
    }

    fn maker_text(footway: f32) -> String {
        let tex = std::env::temp_dir().join("om-bay-text.png");
        crate::road_maker::RoadSpec { name: "T".into(), roadway_tex: tex.clone(), footway_tex: tex, footway, ..Default::default() }.sli()
    }

    fn profile_xs(text: &str) -> Vec<(f32, f32, f32, f32)> {
        items_of(text).iter().filter(|i| i.tag == "[profilepnt]").filter_map(|i| {
            let v = i.values();
            (v.len() >= 4).then(|| (v[0].1, v[1].1, v[2].1, v[3].1))
        }).collect()
    }

    fn profiles(text: &str) -> Vec<Vec<(f32, f32, f32, f32)>> {
        let mut out: Vec<Vec<(f32, f32, f32, f32)>> = Vec::new();
        for i in items_of(text) {
            match i.tag.as_str() {
                "[profile]" => out.push(Vec::new()),
                "[profilepnt]" => {
                    let v = i.values();
                    if let (Some(g), true) = (out.last_mut(), v.len() >= 4) {
                        g.push((v[0].1, v[1].1, v[2].1, v[3].1));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The stretch keeps the roadway, its lanes and the other footway as they were and has
    /// asphalt beyond the kerb at the roadway's scale; the footway takes what lay beyond the
    /// kerb, the kerb at its middle line, with its walkers' path.
    #[test]
    fn the_road_type_splits_at_the_kerb() {
        let text = maker_text(2.5);
        let (lo, hi, road_h) = roadway(&text).unwrap();
        assert!((lo + 3.5).abs() < 1e-4 && (hi - 3.5).abs() < 1e-4 && (road_h - 0.1).abs() < 1e-4);
        for (pside, sign) in [(1.0, 1.0f32), (-1.0, -1.0)] {
            let t = bay_texts(&text, pside, 3.0).unwrap();
            assert!((t.section.edge - 3.5 * sign).abs() < 1e-4);
            assert!((t.section.footway - 2.5).abs() < 1e-3);
            let st = profile_xs(&t.stretch);
            // out to 6.5 on the bay's side, as far as the other footway on the other
            let (mn, mx) = st.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
            if sign > 0.0 {
                assert!((mx - 6.5).abs() < 1e-3 && (mn + 6.0).abs() < 1e-3, "{mn} {mx}");
            } else {
                assert!((mn + 6.5).abs() < 1e-3 && (mx - 6.0).abs() < 1e-3, "{mn} {mx}");
            }
            // nothing raised beyond the kerb: the bay is at the roadway's height
            assert!(st.iter().filter(|p| p.0 * sign > 3.5 + 1e-3).all(|p| (p.1 - 0.1).abs() < 1e-4));
            // the asphalt's u per metre is the roadway's (1 over 7 m), never squeezed or stretched,
            // with the roadway's v scale, and it covers the bay from the kerb out
            let bay: Vec<Vec<(f32, f32, f32, f32)>> = profiles(&t.stretch).into_iter().filter(|g| g.iter().all(|p| p.0 * sign > 3.5 - 1e-3)).collect();
            assert!(!bay.is_empty());
            let mut covered = 0.0;
            for g in &bay {
                let k = ((g[1].2 - g[0].2) / (g[1].0 - g[0].0)).abs();
                assert!((k - 1.0 / 7.0).abs() < 1e-3, "{k}");
                assert!((g[0].3 - st[0].3).abs() < 1e-6, "the same v scale");
                assert!(g[0].0 < g[1].0, "left to right");
                covered += (g[1].0 - g[0].0).abs();
            }
            assert!((covered - 3.0).abs() < 1e-3);
            // the lanes stay, the footway's path goes with it
            let paths = |t: &str| items_of(t).iter().filter(|i| i.tag == "[path]").map(|i| (i.value(0).unwrap() as i32, i.value(1).unwrap())).collect::<Vec<_>>();
            let (all, st_p, ft_p) = (paths(&text), paths(&t.stretch), paths(&t.footway));
            assert_eq!(st_p.len() + ft_p.len(), all.len());
            assert!(st_p.iter().filter(|p| p.0 == 0).count() == 2);
            assert_eq!(ft_p.len(), 1);
            assert!(ft_p[0].0 == 1 && (ft_p[0].1 - 1.25 * sign).abs() < 1e-3, "{:?}", ft_p);
            assert_eq!(t.section.gone_paths.len(), 1);
            // the footway: kerb at 0, out to its width on the bay's side only
            let ft = profile_xs(&t.footway);
            assert!(ft.iter().all(|p| p.0 * sign > -1e-3 && p.0 * sign < 2.5 + 1e-3), "{ft:?}");
            assert!(ft.iter().any(|p| p.0.abs() < 1e-3 && p.1 > 0.2), "the kerb's top");
            // the lane the bus leaves: the outer one on that side
            let lane = t.section.lane.unwrap();
            assert!((lane.x - 1.75 * sign).abs() < 1e-3);
        }
        // no footway on the side: there is no kerb to move out
        assert!(bay_texts(&maker_text(0.0), 1.0, 3.0).is_none());
    }

    #[test]
    fn rules_follow_their_paths() {
        let rule = |i: i32| omsi_map::MapRule { path_index: i, kind: "x".into(), value: 0.0, extra: 0.0, kill: false };
        let out = renumber_rules(&[rule(0), rule(1), rule(3)], &[1]);
        assert_eq!(out.iter().map(|r| r.path_index).collect::<Vec<_>>(), vec![0, 2]);
    }
}
