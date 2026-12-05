//! The junction's shape worked out from its arms: each arm's lanes at the stop line and how
//! they widen or narrow into the road's over its taper, how far each arm reaches, the kerb
//! round every corner (round, drawn freely, or round a slip lane's island) with the footway's
//! outer edge beside it, the roadway's outline, the islands (drawn, splitters between the
//! lanes, slip lanes'), where the crossings and stop lines lie, and every way through it from
//! lane to lane. Everything in the junction's frame (see `cjunction`).

use glam::DVec2;

use super::{arrow, Arm, Free, GateLane, Junction, Lane, LaneKind, LinkKey, Way};
use crate::i18n::tr;
use crate::roads::{self, Seg};

/// Below this deflection (degrees) two kerbs simply run on into each other: no arc.
const STRAIGHT: f64 = 8.0;
/// Room between a corner's end and the crossing, between the crossing and the stop line,
/// and past the stop line to the arm's end (m).
pub const GAP: f64 = 0.5;
pub const STOP_W: f64 = 0.3;
/// How long lanes laid out other than the road's hold before they turn into it (m).
const HOLD: f64 = 15.0;
/// Points along kerbs about this far apart (m).
const STEP: f64 = 1.5;
/// An island keeps this far off the lanes beside it (m).
const ISLAND_MARGIN: f64 = 0.3;

/// One corner: the kerb from the end of an arm round to the end of the next arm clockwise,
/// and the footway's outer edge beside it, point for point.
#[derive(Debug, Clone, Default)]
pub struct Corner {
    pub kerb: Vec<DVec2>,
    pub outer: Vec<DVec2>,
    /// How far along the kerb each point is (m).
    pub along: Vec<f64>,
    /// Footway width and kerb height at the corner's start (the first arm's right side) and
    /// end (the next arm's left side).
    pub walk: (f64, f64),
    pub kerb_h: (f64, f64),
    /// Where the kerb leaves the first arm's line and meets the next one's (m out along each).
    pub ta: f64,
    pub tb: f64,
    /// The points of `kerb` that are the bend itself (between the arms' lines), first and last.
    pub bend: (usize, usize),
    /// A free corner's curve (its two ends and two handles); a round one's middle.
    pub ctrl: Option<[DVec2; 4]>,
    pub mid: Option<DVec2>,
}

impl Corner {
    /// The footway's width and the kerb's height `k` points along.
    pub fn at(&self, k: usize) -> (f64, f64) {
        let f = if self.kerb.len() > 1 { k as f64 / (self.kerb.len() - 1) as f64 } else { 0.0 };
        (self.walk.0 + (self.walk.1 - self.walk.0) * f, self.kerb_h.0 + (self.kerb_h.1 - self.kerb_h.0) * f)
    }

    pub fn has_walk(&self) -> bool {
        self.walk.0 > 0.05 || self.walk.1 > 0.05
    }

    /// The bend's points only.
    pub fn bend_pts(&self) -> &[DVec2] {
        &self.kerb[self.bend.0..=self.bend.1.min(self.kerb.len().saturating_sub(1)).max(self.bend.0)]
    }
}

/// Where an arm ends, what lies along it and how its lanes lie.
#[derive(Debug, Clone, Default)]
pub struct ArmPlan {
    /// From the centre to its end (m), and the least its corners and markings need.
    pub reach: f64,
    pub need: f64,
    /// The zebra crossing (from, to) and the stop line (from, to), out along it.
    pub crosswalk: Option<(f64, f64)>,
    pub stop: Option<(f64, f64)>,
    /// The lanes at the stop line, and their arrows as they are (set or given).
    pub gate: Vec<GateLane>,
    pub arrows: Vec<u8>,
    /// The road's own lanes at the arm's end.
    pub mouth: Vec<Lane>,
    /// Which road lane each lane at the stop line comes from or goes on to: (gate, mouth).
    pub pairs: Vec<(usize, usize)>,
    /// The kerbs (left, right) by the stop line and at the arm's end.
    pub gate_kerb: (f64, f64),
    pub mouth_kerb: (f64, f64),
    /// The stop line's layout holds out to `zone`, then turns into the road's over `taper`.
    pub zone: f64,
    pub taper: f64,
    /// Where the ways in end and the ways out begin (at the stop line).
    pub gate_t: f64,
    /// How far out the corners on either side leave the arm (left, right).
    pub corner_t: (f64, f64),
}

impl ArmPlan {
    /// How far the layout has turned into the road's at `t` (0 the stop line's, 1 the road's).
    pub fn blend(&self, t: f64) -> f64 {
        if self.taper < 1e-6 {
            return if t > self.zone { 1.0 } else { 0.0 };
        }
        let u = ((t - self.zone) / self.taper).clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    }

    /// The kerbs (left, right) at `t`.
    pub fn kerb(&self, t: f64) -> (f64, f64) {
        let f = self.blend(t);
        (self.gate_kerb.0 + (self.mouth_kerb.0 - self.gate_kerb.0) * f, self.gate_kerb.1 + (self.mouth_kerb.1 - self.gate_kerb.1) * f)
    }

    /// Where the way from gate lane `g` to road lane `m` lies across at `t`.
    pub fn lane_x(&self, g: usize, m: usize, t: f64) -> f64 {
        let (a, b) = (self.gate[g].x, self.mouth.get(m).map(|l| l.x).unwrap_or(self.gate[g].x));
        a + (b - a) * self.blend(t)
    }

    /// The road lane a gate lane mostly belongs to.
    pub fn mouth_of(&self, g: usize) -> Option<usize> {
        self.pairs.iter().filter(|p| p.0 == g).map(|p| p.1).min_by(|a, b| (self.mouth[*a].x - self.gate[g].x).abs().total_cmp(&(self.mouth[*b].x - self.gate[g].x).abs()))
    }

    /// The `t` values a line along the arm from `from` to `to` is drawn through: every
    /// [`STEP`] or so, and where the taper starts and ends.
    pub fn ts(&self, from: f64, to: f64) -> Vec<f64> {
        let mut breaks = vec![from, to];
        for b in [self.zone, self.zone + self.taper] {
            if (b - from) * (b - to) < 0.0 {
                breaks.push(b);
            }
        }
        breaks.sort_by(|a, b| a.total_cmp(b));
        breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let mut out = Vec::new();
        for w in breaks.windows(2) {
            // (the taper in finer steps)
            let fine = w[0] >= self.zone - 1e-9 && w[1] <= self.zone + self.taper + 1e-9 && self.taper > 0.0;
            let step = if fine { 1.0 } else { STEP };
            let n = (((w[1] - w[0]) / step).ceil() as usize).max(1);
            for k in 0..n {
                out.push(w[0] + (w[1] - w[0]) * k as f64 / n as f64);
            }
        }
        out.push(*breaks.last().unwrap());
        if from > to {
            out.reverse();
        }
        out
    }
}

/// Where an island comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Drawn by the person.
    Drawn(u32),
    /// The splitter between an arm's lanes in and out.
    Splitter(u32),
    /// Round the slip lane of the corner after an arm.
    Slip(u32),
}

#[derive(Debug, Clone)]
pub struct PlanIsland {
    pub pts: Vec<DVec2>,
    pub raised: bool,
    /// A patch of another surface on the road (not raised), and the picture of its top.
    pub area: bool,
    pub surface: Option<String>,
    pub source: Source,
}

/// A way through the junction from a lane coming in to a lane going out.
#[derive(Debug, Clone)]
pub struct PlanLink {
    pub key: LinkKey,
    /// (arm, gate lane) at each end.
    pub from: (usize, usize),
    pub to: (usize, usize),
    /// 0 straight on, 2 left, 3 right (OMSI's blinker).
    pub blinker: i32,
    /// Its curve: start, two handles, end (a slip lane's is drawn along the kerb instead).
    pub ctrl: [DVec2; 4],
    /// Round the slip lane of the corner after this arm (its way out and in split there).
    pub slip: Option<usize>,
    /// Given by the lanes' arrows (not added by the person).
    pub auto: bool,
    /// The way as points, a metre or so apart.
    pub pts: Vec<DVec2>,
    pub width: f64,
}

/// A zebra crossing not across an arm: one the person put, or over a slip lane. From `a` to
/// `b`, where walkers step on and off it.
#[derive(Debug, Clone)]
pub struct PlanCrossing {
    pub a: DVec2,
    pub b: DVec2,
    pub width: f64,
}

/// The junction's shape.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub arms: Vec<ArmPlan>,
    /// Corner `k` runs from arm `k` to arm `k + 1` (round).
    pub corners: Vec<Corner>,
    /// The roadway's outline, clockwise.
    pub roadway: Vec<DVec2>,
    pub islands: Vec<PlanIsland>,
    pub crossings: Vec<PlanCrossing>,
    pub links: Vec<PlanLink>,
    /// What keeps it from being built, said for the person making it.
    pub problems: Vec<String>,
    /// What is worth a look but does not keep it from being built.
    pub warnings: Vec<String>,
}

/// Where the lines `p + a·d` and `q + b·e` cross: (a, b).
fn cross(p: DVec2, d: DVec2, q: DVec2, e: DVec2) -> Option<(f64, f64)> {
    let det = d.perp_dot(e);
    if det.abs() < 1e-9 {
        return None;
    }
    let v = q - p;
    Some((v.perp_dot(e) / det, v.perp_dot(d) / det))
}

/// The fillet between line A (base `pa`, running out `da`; travelled inward) and line B (base
/// `pb`, out `db`; travelled outward), radius `r`, the deflection `delta` (degrees, + right):
/// the tangent points' distances along each line from its own base point, and the arc.
fn fillet(pa: DVec2, da: DVec2, pb: DVec2, db: DVec2, r: f64, delta: f64) -> Option<(f64, f64, Option<Seg>)> {
    if delta.abs() < STRAIGHT {
        return None;
    }
    let (a, b) = cross(pa, da, pb, db)?;
    let tau = r * (delta.abs().to_radians() / 2.0).tan();
    let arc = (r > 0.02).then(|| Seg { start: pa + da * (a + tau), heading: roads::heading_of(-da), length: r * delta.abs().to_radians(), radius: if delta > 0.0 { r } else { -r } });
    Some((a + tau, b + tau, arc))
}

/// The deflection (degrees, + right) from running in along arm `a` to running out along arm `b`.
pub fn deflection(a: &Arm, b: &Arm) -> f64 {
    roads::signed_deg(b.heading - a.heading - 180.0)
}

/// A point of a cubic Bézier.
pub fn bez(p: &[DVec2; 4], s: f64) -> DVec2 {
    let u = 1.0 - s;
    p[0] * (u * u * u) + p[1] * (3.0 * u * u * s) + p[2] * (3.0 * u * s * s) + p[3] * (s * s * s)
}

/// A cubic Bézier as points about `step` apart.
pub fn bez_pts(p: &[DVec2; 4], step: f64) -> Vec<DVec2> {
    let rough = (p[1] - p[0]).length() + (p[2] - p[1]).length() + (p[3] - p[2]).length();
    let n = ((rough / step).ceil() as usize).clamp(2, 400);
    (0..=n).map(|k| bez(p, k as f64 / n as f64)).collect()
}

/// The handles' pull of a smooth turn from `p0` leaving along `d0` to `p3` arriving along `d3`.
pub fn pull(p0: DVec2, d0: DVec2, p3: DVec2, d3: DVec2) -> f64 {
    let c = (p3 - p0).length();
    let th = d0.angle_to(d3).abs();
    if th < 0.02 {
        return c / 3.0;
    }
    if th > 2.9 {
        return c * 0.8 + 3.0;
    }
    let r = c / (2.0 * (th / 2.0).sin());
    (4.0 / 3.0 * (th / 4.0).tan() * r).min(c)
}

/// A polyline moved `w(k)` to the left of the way it runs, point for point; where moving it
/// inward folds it over itself, the fold is cut out (its points all at the crossing).
pub fn offset_left(pts: &[DVec2], w: impl Fn(usize) -> f64) -> Vec<DVec2> {
    let n = pts.len();
    if n < 2 {
        return pts.to_vec();
    }
    let seg_n = |i: usize| {
        let d = (pts[i + 1] - pts[i]).normalize_or_zero();
        DVec2::new(-d.y, d.x)
    };
    let mut out: Vec<DVec2> = (0..n)
        .map(|k| {
            let nrm = if k == 0 { seg_n(0) } else if k == n - 1 { seg_n(n - 2) } else { (seg_n(k - 1) + seg_n(k)).normalize_or(seg_n(k)) };
            pts[k] + nrm * w(k)
        })
        .collect();
    unfold(&mut out);
    out
}

/// Where a polyline crosses itself, the loop between is pulled to the crossing.
fn unfold(v: &mut [DVec2]) {
    let n = v.len();
    let mut i = 0;
    while i + 3 < n {
        let mut hit = None;
        for j in (i + 2..n - 1).rev() {
            if let Some(p) = seg_cross(v[i], v[i + 1], v[j], v[j + 1]) {
                hit = Some((j, p));
                break;
            }
        }
        if let Some((j, p)) = hit {
            for q in &mut v[i + 1..=j] {
                *q = p;
            }
            i = j;
        } else {
            i += 1;
        }
    }
}

/// Where segments a-b and c-d cross, if they do.
pub fn seg_cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<DVec2> {
    let (r, s) = (b - a, d - c);
    let den = r.perp_dot(s);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    ((1e-9..=1.0 - 1e-9).contains(&t) && (1e-9..=1.0 - 1e-9).contains(&u)).then(|| a + r * t)
}

/// A polygon with its corners rounded by `r` (no more than half of either side allows).
pub fn rounded(pts: &[DVec2], r: f64) -> Vec<DVec2> {
    let n = pts.len();
    if n < 3 || r < 0.01 {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    for k in 0..n {
        let (a, p, b) = (pts[(k + n - 1) % n], pts[k], pts[(k + 1) % n]);
        let (la, lb) = ((a - p).length(), (b - p).length());
        if la < 1e-6 || lb < 1e-6 {
            continue;
        }
        let (u, v) = ((a - p) / la, (b - p) / lb);
        let phi = u.angle_to(v).abs();
        if phi < 0.05 || phi > std::f64::consts::PI - 0.05 {
            out.push(p);
            continue;
        }
        let half = (phi / 2.0).tan();
        let d = (r / half).min(la / 2.0).min(lb / 2.0);
        let rr = d * half;
        let c = p + (u + v).normalize() * (rr / (phi / 2.0).sin());
        let (s, e) = (p + u * d, p + v * d);
        let (a0, a1) = ((s - c).y.atan2((s - c).x), (e - c).y.atan2((e - c).x));
        let mut sweep = a1 - a0;
        while sweep > std::f64::consts::PI {
            sweep -= std::f64::consts::TAU;
        }
        while sweep < -std::f64::consts::PI {
            sweep += std::f64::consts::TAU;
        }
        let m = ((sweep.abs() / 0.25).ceil() as usize).clamp(1, 24);
        for q in 0..=m {
            let ang = a0 + sweep * q as f64 / m as f64;
            out.push(c + DVec2::new(ang.cos(), ang.sin()) * rr);
        }
    }
    out
}

/// Whether `p` lies inside the polygon `ring`.
pub fn inside(ring: &[DVec2], p: DVec2) -> bool {
    let mut c = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            c = !c;
        }
    }
    c
}

/// The bend of a corner (between the arms' kerb lines by their stop lines).
struct Bend {
    ta: f64,
    tb: f64,
    /// From the first arm's line to the next one's.
    pts: Vec<DVec2>,
    ctrl: Option<[DVec2; 4]>,
    mid: Option<DVec2>,
    warn: Option<String>,
}

/// The bend between arm `a` (its right kerb `ra`) and arm `b` (its left kerb `lb`).
fn bend(a: &Arm, ra: f64, b: &Arm, lb: f64) -> Bend {
    let delta = deflection(a, b);
    let (da, db) = (a.dir(), b.dir());
    let (ka, kb) = (a.at(0.0, ra), b.at(0.0, lb));
    if let Some(f) = a.corner_free {
        let p0 = a.at(f.ta, ra);
        let p3 = b.at(f.tb, lb);
        let ctrl = [p0, p0 - da * f.la.max(0.0), p3 - db * f.lb.max(0.0), p3];
        return Bend { ta: f.ta, tb: f.tb, pts: bez_pts(&ctrl, 0.75), ctrl: Some(ctrl), mid: None, warn: None };
    }
    let r = a.corner.max(0.0);
    match fillet(ka, da, kb, db, r, delta) {
        Some((ta, tb, arc)) if ta.max(tb) < 150.0 => {
            let pts = match &arc {
                Some(s) => {
                    let n = ((delta.abs() / 6.0).ceil() as usize).clamp(2, 40);
                    (0..=n).map(|i| s.point(s.length * i as f64 / n as f64)).collect()
                }
                None => vec![a.at(ta, ra)],
            };
            let mid = arc.map(|s| s.point(s.length / 2.0));
            Bend { ta, tb, pts, ctrl: None, mid, warn: None }
        }
        f => {
            // the kerbs run on into each other (a straight road past a side road), or the
            // lines meet too far away to round them: along the arms' kerbs, with a short slant
            // where one road is wider than the other, past the centre on the narrower one's side
            // (so it never cuts into either roadway)
            let warn = f.is_some().then(|| tr("Two neighbouring arms are almost parallel: their kerbs are joined straight", "Два соседних въезда почти параллельны: их бордюры соединены прямо").to_string());
            let inward = -a.right_v();
            let step = (kb - ka).dot(inward);
            if step.abs() < 0.02 {
                let ta = (kb - ka).dot(da) / 2.0;
                let p = a.at(ta, ra);
                let tb = (p - kb).dot(db);
                return Bend { ta, tb, pts: vec![p], ctrl: None, mid: None, warn };
            }
            let slant = (step.abs() * 4.0).clamp(1.0, 15.0);
            let (ta, tb) = if step > 0.0 { ((kb + db * 0.5 - ka).dot(da), 0.5 + slant) } else { (0.5 + slant, (ka + da * 0.5 - kb).dot(db)) };
            let (p, q) = (a.at(ta, ra), b.at(tb, lb));
            let m = (((q - p).length() / 1.0).ceil() as usize).max(1);
            Bend { ta, tb, pts: (0..=m).map(|k| p + (q - p) * (k as f64 / m as f64)).collect(), ctrl: None, mid: None, warn }
        }
    }
}

/// The arrows a lane is given by where it lies, where none are set: coming in, the lane by the
/// kerb turns toward it, the one by the middle turns across, those between go straight on;
/// one lane does everything the arms round allow.
fn auto_arrows(gate: &[GateLane], ins: &[usize], kinds: u8, left_hand: bool) -> Vec<u8> {
    let (kerb_turn, across) = if left_hand { (arrow::LEFT, arrow::RIGHT) } else { (arrow::RIGHT, arrow::LEFT) };
    let mut out = vec![0u8; gate.len()];
    // (an arm the traffic only leaves by, a one-way street out or lanes all turned to "out" in
    // the editor, has no lane coming in to give an arrow; 0.3.2 took the first of none and the
    // junction window stopped openMapper)
    if ins.is_empty() {
        return out;
    }
    let n = ins.len();
    let s = arrow::STRAIGHT;
    for (r, &g) in ins.iter().enumerate() {
        let want = match n {
            1 => kinds,
            2 if r == 0 => (s | kerb_turn) & kinds,
            2 => (s | across) & kinds,
            _ if r == 0 => kerb_turn,
            _ if r == n - 1 => across,
            _ => s,
        };
        out[g] = want & kinds;
    }
    // (every way the arms allow is given to a lane: the kerb's turn by the kerb, the turn
    // across by the middle, straight on by every lane between or else both)
    for want in [kerb_turn, across, s] {
        if kinds & want == 0 || ins.iter().any(|g| out[*g] & want != 0) {
            continue;
        }
        if want == kerb_turn {
            out[ins[0]] |= want;
        } else if want == across {
            out[ins[n - 1]] |= want;
        } else {
            for g in ins {
                out[*g] |= want;
            }
        }
    }
    for g in ins {
        if out[*g] == 0 {
            out[*g] = if kinds & s != 0 { s } else { kinds };
        }
    }
    out
}

/// Which arrow a way from arm `i` to arm `j` takes (0: none: it turns back too sharply).
fn turn_kind(j: &Junction, i: usize, k: usize) -> (u8, i32) {
    if i == k {
        return (arrow::BACK, if j.left_hand { 3 } else { 2 });
    }
    let turn = roads::signed_deg(j.arms[k].heading - j.arms[i].heading - 180.0);
    if turn.abs() > 150.0 {
        (0, 0)
    } else if turn > 30.0 {
        (arrow::RIGHT, 3)
    } else if turn < -30.0 {
        (arrow::LEFT, 2)
    } else {
        (arrow::STRAIGHT, 0)
    }
}

impl Junction {
    /// The arms' lanes: by the stop line, at the end, and which go with which.
    fn layout(&self, a: &Arm) -> ArmPlan {
        let gate = a.gate_lanes();
        let mut mouth: Vec<Lane> = a.profile.lanes.iter().filter(|l| l.kind == 0).cloned().collect();
        mouth.sort_by(|p, q| p.x.total_cmp(&q.x));
        // (each lane by the stop line goes on in the nearest road lane its way; a road lane no
        // lane goes on in comes from the nearest)
        let way = |w: Way| move |l: &Lane| l.way == w || l.way == Way::Both;
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (g, gl) in gate.iter().enumerate().filter(|(_, g)| g.kind != LaneKind::Cycle) {
            let near = mouth.iter().enumerate().filter(|(_, m)| way(gl.way)(m)).min_by(|p, q| (p.1.x - gl.x).abs().total_cmp(&(q.1.x - gl.x).abs()));
            if let Some((m, _)) = near {
                pairs.push((g, m));
            }
        }
        for (m, ml) in mouth.iter().enumerate() {
            if pairs.iter().any(|p| p.1 == m) {
                continue;
            }
            let near = gate.iter().enumerate().filter(|(_, g)| g.kind != LaneKind::Cycle && way(g.way)(ml)).min_by(|p, q| (p.1.x - ml.x).abs().total_cmp(&(q.1.x - ml.x).abs()));
            if let Some((g, _)) = near {
                pairs.push((g, m));
            }
        }
        let p = &a.profile;
        let lo = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::INFINITY, f64::min);
        let hi = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::NEG_INFINITY, f64::max);
        let (m_lo, m_hi) = (lo(&mut mouth.iter().map(|l| l.x - l.width / 2.0)), hi(&mut mouth.iter().map(|l| l.x + l.width / 2.0)));
        let (margin_l, margin_r) = if m_lo.is_finite() { ((m_lo - p.left).max(0.0), (p.right - m_hi).max(0.0)) } else { (0.3, 0.3) };
        let (g_lo, g_hi) = (lo(&mut gate.iter().map(|l| l.x - l.width / 2.0)), hi(&mut gate.iter().map(|l| l.x + l.width / 2.0)));
        let gate_kerb = if g_lo.is_finite() && !a.lanes.is_empty() { ((g_lo - margin_l).min(-0.5), (g_hi + margin_r).max(0.5)) } else { (p.left, p.right) };
        let differs = (gate_kerb.0 - p.left).abs() > 0.01 || (gate_kerb.1 - p.right).abs() > 0.01 || pairs.iter().any(|(g, m)| (gate[*g].x - mouth[*m].x).abs() > 0.01) || gate.len() != mouth.len();
        let shift = (gate_kerb.0 - p.left).abs().max((gate_kerb.1 - p.right).abs()).max(pairs.iter().map(|(g, m)| (gate[*g].x - mouth[*m].x).abs()).fold(0.0, f64::max));
        let taper = a.taper.unwrap_or(if differs { (shift * 8.0).clamp(10.0, 40.0) } else { 0.0 }).max(if differs { 3.0 } else { 0.0 });
        ArmPlan { gate, mouth, pairs, gate_kerb, mouth_kerb: (p.left, p.right), taper, ..Default::default() }
    }

    /// The junction's shape. The arms are taken in the order they are in (see `sort`).
    pub fn plan(&self) -> Plan {
        let n = self.arms.len();
        let mut plan = Plan::default();
        if n < 2 {
            plan.problems.push(tr("A junction needs at least two arms", "Перекрёстку нужно хотя бы два въезда").to_string());
            return plan;
        }
        if self.sharpest() < super::MIN_GAP - 1e-6 {
            plan.problems.push(tr("Two arms are too close together: spread them out", "Два въезда слишком близко: разведите их").to_string());
        }
        plan.arms = self.arms.iter().map(|a| self.layout(a)).collect();
        // the bends, by the stop lines' kerbs
        let mut bends: Vec<Bend> = Vec::with_capacity(n);
        for k in 0..n {
            let j = (k + 1) % n;
            let b = bend(&self.arms[k], plan.arms[k].gate_kerb.1, &self.arms[j], plan.arms[j].gate_kerb.0);
            if let Some(w) = b.warn.clone().filter(|w| !plan.warnings.contains(w)) {
                plan.warnings.push(w);
            }
            plan.arms[k].corner_t.1 = b.ta;
            plan.arms[j].corner_t.0 = b.tb;
            bends.push(b);
        }
        // where the markings go: past the corners (a slip lane's: past where its island begins)
        let mark_from: Vec<f64> = (0..n)
            .map(|i| {
                let left = (i + n - 1) % n;
                let side = |k: usize, t: f64, on_a: bool| -> f64 {
                    if self.arms[k].slip.is_some() {
                        let (a, b) = (&self.arms[k], &self.arms[(k + 1) % n]);
                        let (ra, lb) = (plan.arms[k].gate_kerb.1 + ISLAND_MARGIN, plan.arms[(k + 1) % n].gate_kerb.0 - ISLAND_MARGIN);
                        if let Some((ta, tb)) = cross(a.at(0.0, ra), a.dir(), b.at(0.0, lb), b.dir()) {
                            return if on_a { ta } else { tb }.max(0.0) + 1.0;
                        }
                    }
                    t
                };
                side(i, plan.arms[i].corner_t.1, true).max(side(left, plan.arms[i].corner_t.0, false)).max(0.0)
            })
            .collect();
        for (i, arm) in self.arms.iter().enumerate() {
            let ap = &mut plan.arms[i];
            let need = ap.corner_t.0.max(ap.corner_t.1).max(0.0);
            let cw = arm.crosswalk_width(self);
            let mut t = mark_from[i] + GAP;
            ap.crosswalk = arm.crosswalk.then(|| {
                let c0 = arm.crosswalk_at.unwrap_or(t).max(0.0);
                t = t.max(c0 + cw + GAP);
                (c0, c0 + cw)
            });
            ap.stop = arm.stop_line.then(|| {
                let s0 = arm.stop_at.unwrap_or(t).max(0.0);
                (s0, s0 + STOP_W)
            });
            ap.gate_t = match (ap.stop, ap.crosswalk) {
                (Some((s0, s1)), _) => (s0 + s1) / 2.0,
                (None, Some((_, c1))) => c1 + GAP,
                (None, None) => mark_from[i] + GAP,
            };
            let marks = ap.crosswalk.map(|c| c.1).unwrap_or(0.0).max(ap.stop.map(|s| s.1).unwrap_or(0.0)).max(ap.gate_t);
            let differs = ap.taper > 0.0;
            let hold = arm.hold.unwrap_or(if differs { HOLD } else { 0.0 }).max(0.0);
            ap.zone = need.max(marks) + GAP + hold;
            // (a straight stretch past the taper, so the road runs on from it straight)
            ap.need = ap.zone + ap.taper + if ap.taper > 0.0 { 2.0 } else { 0.0 };
            ap.reach = arm.length.unwrap_or(0.0).max(ap.need).max(1.0);
        }
        // the arrows: set, or given by the lanes' places and the arms round
        for (i, ap) in plan.arms.iter_mut().enumerate() {
            let mut kinds = 0u8;
            for k in (0..n).filter(|k| *k != i) {
                kinds |= turn_kind(self, i, k).0;
            }
            let kerb = if self.left_hand { -1.0 } else { 1.0 };
            let mut ins: Vec<usize> = (0..ap.gate.len()).filter(|g| ap.gate[*g].way == Way::In && ap.gate[*g].kind != LaneKind::Cycle).collect();
            ins.sort_by(|a, b| (ap.gate[*a].x * kerb).total_cmp(&(ap.gate[*b].x * kerb)));
            let auto = auto_arrows(&ap.gate, &ins, kinds, self.left_hand);
            ap.arrows = ap.gate.iter().enumerate().map(|(g, l)| if l.way == Way::In && l.kind != LaneKind::Cycle { l.arrows.unwrap_or(auto[g]) } else { 0 }).collect();
        }
        // the corners: down one arm's kerb, round the bend, out along the next one's
        for (k, b) in bends.iter().enumerate() {
            let j = (k + 1) % n;
            let (a, bb) = (&self.arms[k], &self.arms[j]);
            let (pa, pb) = (&plan.arms[k], &plan.arms[j]);
            let mut kerb: Vec<DVec2> = pa.ts(pa.reach, b.ta).into_iter().map(|t| a.at(t, pa.kerb(t).1)).collect();
            let bend_start = kerb.len().saturating_sub(1);
            kerb.extend(b.pts.iter().copied().skip(1));
            let bend_end = kerb.len().saturating_sub(1);
            let last = *kerb.last().unwrap();
            let side_b: Vec<DVec2> = pb.ts(b.tb, pb.reach).into_iter().map(|t| bb.at(t, pb.kerb(t).0)).collect();
            if side_b.first().is_some_and(|p| (*p - last).length() < 1e-6) {
                kerb.extend(side_b.into_iter().skip(1));
            } else {
                kerb.extend(side_b);
            }
            let (wa, wb) = match a.corner_walk {
                Some(w) => (w.max(0.0), w.max(0.0)),
                None => (a.profile.walk_right.max(0.0), bb.profile.walk_left.max(0.0)),
            };
            let m = kerb.len();
            let walk_at = |q: usize| {
                if q <= bend_start {
                    wa
                } else if q >= bend_end {
                    wb
                } else {
                    wa + (wb - wa) * (q - bend_start) as f64 / (bend_end - bend_start).max(1) as f64
                }
            };
            let outer = offset_left(&kerb, walk_at);
            let mut along = Vec::with_capacity(m);
            let mut s = 0.0;
            for (i, p) in kerb.iter().enumerate() {
                if i > 0 {
                    s += (*p - kerb[i - 1]).length();
                }
                along.push(s);
            }
            let kerb_h = a.corner_kerb.map(|h| (h, h)).unwrap_or((a.profile.kerb, bb.profile.kerb));
            plan.corners.push(Corner { kerb, outer, along, walk: (wa, wb), kerb_h, ta: b.ta, tb: b.tb, bend: (bend_start, bend_end), ctrl: b.ctrl, mid: b.mid });
        }
        // the roadway: across each arm's end, then its corner round to the next
        for (k, arm) in self.arms.iter().enumerate() {
            let r = plan.arms[k].reach;
            plan.roadway.push(arm.at(r, plan.arms[k].mouth_kerb.0));
            let c = &plan.corners[k];
            plan.roadway.extend(c.kerb[..c.kerb.len() - 1].iter().copied());
        }
        dedup_ring(&mut plan.roadway);
        if triangulate(&plan.roadway).is_none() {
            plan.problems.push(tr("The roadway's outline crosses itself: make the corners smaller or the arms longer", "Контур проезжей части пересекает себя: уменьшите радиусы углов или удлините въезды").to_string());
        }
        self.plan_islands(&mut plan);
        self.plan_links(&mut plan);
        plan
    }

    /// The islands: drawn ones, splitters between an arm's ways in and out, slip lanes'.
    fn plan_islands(&self, plan: &mut Plan) {
        let n = self.arms.len();
        for isl in &self.islands {
            if isl.pts.len() >= 3 {
                plan.islands.push(PlanIsland { pts: rounded(&isl.pts, isl.round), raised: isl.raised, area: !isl.raised && isl.area, surface: isl.surface.clone(), source: Source::Drawn(isl.id) });
            }
        }
        for c in &self.crossings {
            if (c.b - c.a).length() > 1.0 {
                plan.crossings.push(PlanCrossing { a: c.a, b: c.b, width: c.width.max(1.0) });
            }
        }
        // splitters: where the lanes in and out lie apart
        for (i, a) in self.arms.iter().enumerate() {
            let ap = &plan.arms[i];
            let ins: Vec<usize> = (0..ap.gate.len()).filter(|g| ap.gate[*g].way == Way::In).collect();
            let outs: Vec<usize> = (0..ap.gate.len()).filter(|g| ap.gate[*g].way == Way::Out).collect();
            if ins.is_empty() || outs.is_empty() {
                continue;
            }
            let mean = |v: &[usize]| v.iter().map(|g| ap.gate[*g].x).sum::<f64>() / v.len() as f64;
            let (low, high) = if mean(&ins) < mean(&outs) { (ins, outs) } else { (outs, ins) };
            // (the lanes either side of the gap, and the road lanes they go on in)
            let lg = *low.iter().max_by(|a, b| ap.gate[**a].x.total_cmp(&ap.gate[**b].x)).unwrap();
            let hg = *high.iter().min_by(|a, b| ap.gate[**a].x.total_cmp(&ap.gate[**b].x)).unwrap();
            let (Some(lm), Some(hm)) = (ap.mouth_of(lg), ap.mouth_of(hg)) else { continue };
            let edges = |t: f64| (ap.lane_x(lg, lm, t) + ap.gate[lg].width / 2.0 + ISLAND_MARGIN, ap.lane_x(hg, hm, t) - ap.gate[hg].width / 2.0 - ISLAND_MARGIN);
            let gap = |t: f64| { let (l, h) = edges(t); h - l };
            if gap(ap.gate_t) < 0.6 {
                continue;
            }
            let nose = ap.crosswalk.map(|c| c.0 - 2.0).unwrap_or(ap.gate_t - 2.5).max(ap.corner_t.0.max(ap.corner_t.1)).max(0.5);
            // (out to where the gap closes, or the arm's end)
            let mut end = ap.reach;
            for t in ap.ts(ap.gate_t, ap.reach) {
                if gap(t) < 0.4 {
                    end = t;
                    break;
                }
            }
            let mut pieces = vec![(nose, end)];
            if let Some((c0, c1)) = ap.crosswalk {
                pieces = vec![(nose, c0), (c1, end)];
            }
            for (t0, t1) in pieces {
                if t1 - t0 < 1.0 {
                    continue;
                }
                let ts = ap.ts(t0, t1);
                let mut ring: Vec<DVec2> = ts.iter().map(|t| a.at(*t, edges(*t).0)).collect();
                ring.extend(ts.iter().rev().map(|t| a.at(*t, edges(*t).1)));
                dedup_ring(&mut ring);
                if ring.len() >= 3 {
                    plan.islands.push(PlanIsland { pts: rounded(&ring, 0.4), raised: true, area: false, surface: None, source: Source::Splitter(a.id) });
                }
            }
        }
        // slip lanes: the island between the slip lane and the lanes by the stop lines
        for k in 0..n {
            let Some(w) = self.arms[k].slip else { continue };
            let j = (k + 1) % n;
            let (a, b) = (&self.arms[k], &self.arms[j]);
            let c = &plan.corners[k];
            let bend: Vec<DVec2> = c.bend_pts().to_vec();
            if bend.len() < 3 {
                plan.problems.push(tr("A slip lane needs a round corner: give the corner a radius", "Съезду нужен скруглённый угол: задайте углу радиус").to_string());
                continue;
            }
            // (the island's outer edge: the kerb moved in by the slip lane's width)
            let inner: Vec<DVec2> = offset_left(&bend.iter().rev().copied().collect::<Vec<_>>(), |_| w).into_iter().rev().collect();
            let (ra, lb) = (plan.arms[k].gate_kerb.1 + ISLAND_MARGIN, plan.arms[j].gate_kerb.0 - ISLAND_MARGIN);
            let out_a = |p: DVec2| a.local(p).1 > ra;
            let out_b = |p: DVec2| b.local(p).1 < lb;
            let ok = |p: DVec2| out_a(p) && out_b(p);
            let mut ring: Vec<DVec2> = Vec::new();
            for q in 0..inner.len() {
                let p = inner[q];
                if q > 0 {
                    let pr = inner[q - 1];
                    if ok(p) != ok(pr) {
                        // (where it crosses into or out of the room between the kerb lines)
                        let mut lo = 0.0;
                        let mut hi = 1.0;
                        for _ in 0..40 {
                            let m = (lo + hi) / 2.0;
                            if ok(pr + (p - pr) * m) == ok(pr) {
                                lo = m;
                            } else {
                                hi = m;
                            }
                        }
                        ring.push(pr + (p - pr) * ((lo + hi) / 2.0));
                    }
                }
                if ok(p) {
                    ring.push(p);
                }
            }
            let corner = cross(a.at(0.0, ra), a.dir(), b.at(0.0, lb), b.dir()).map(|(t, _)| a.at(t, ra));
            let small = tr("The slip lane's corner is too small for its island: make the corner's radius bigger or the slip lane narrower", "Угол съезда слишком мал для островка: увеличьте радиус угла или сузьте съезд").to_string();
            match corner {
                Some(x) if ring.len() >= 2 => {
                    ring.push(x);
                    dedup_ring(&mut ring);
                    if ring.len() >= 3 && area2(&ring).abs() / 2.0 > 1.0 {
                        // (a crossing over the slip lane, from the island's far side to the corner)
                        let far = ring.iter().copied().max_by(|p, q| (*p - x).length().total_cmp(&(*q - x).length())).unwrap_or(x);
                        let kerb_pt = bend.iter().copied().min_by(|p, q| (*p - far).length().total_cmp(&(*q - far).length())).unwrap_or(far);
                        if c.has_walk() && (kerb_pt - far).length() > 1.0 {
                            let u = (kerb_pt - far).normalize();
                            plan.crossings.push(PlanCrossing { a: far - u * 1.2, b: kerb_pt + u * 1.0, width: self.crosswalk_width });
                        }
                        plan.islands.push(PlanIsland { pts: rounded(&ring, 0.6), raised: true, area: false, surface: None, source: Source::Slip(a.id) });
                    } else {
                        plan.problems.push(small);
                    }
                }
                _ => plan.problems.push(small),
            }
        }
    }

    /// The ways through: those the lanes' arrows give, less those taken away, and those added.
    fn plan_links(&self, plan: &mut Plan) {
        let n = self.arms.len();
        let kerb = if self.left_hand { -1.0 } else { 1.0 };
        let mut keys: Vec<(LinkKey, bool)> = Vec::new();
        for i in 0..n {
            let ap = &plan.arms[i];
            let mut ins: Vec<usize> = (0..ap.gate.len()).filter(|g| ap.gate[*g].way == Way::In && ap.gate[*g].kind != LaneKind::Cycle).collect();
            ins.sort_by(|a, b| (ap.gate[*a].x * kerb).total_cmp(&(ap.gate[*b].x * kerb)));
            for k in 0..n {
                let (kind, _) = turn_kind(self, i, k);
                if kind == 0 {
                    continue;
                }
                let lanes: Vec<usize> = ins.iter().copied().filter(|g| ap.arrows[*g] & kind != 0).collect();
                let bp = &plan.arms[k];
                // (lanes out, the one by the kerb first: going out, the arm's right is the kerb's side)
                let mut outs: Vec<usize> = (0..bp.gate.len()).filter(|g| bp.gate[*g].way == Way::Out && bp.gate[*g].kind != LaneKind::Cycle).collect();
                outs.sort_by(|a, b| (bp.gate[*b].x * kerb).total_cmp(&(bp.gate[*a].x * kerb)));
                if lanes.is_empty() || outs.is_empty() {
                    continue;
                }
                let kerb_kind = if self.left_hand { arrow::LEFT } else { arrow::RIGHT };
                let pairs: Vec<(usize, usize)> = if kind == arrow::STRAIGHT {
                    (0..lanes.len().max(outs.len())).map(|r| (lanes[r.min(lanes.len() - 1)], outs[r.min(outs.len() - 1)])).collect()
                } else if kind == kerb_kind {
                    (0..lanes.len()).map(|r| (lanes[r], outs[r.min(outs.len() - 1)])).collect()
                } else {
                    // (turning across or back: the lanes by the middle, to the lanes by the middle)
                    let (l, o) = (lanes.len(), outs.len());
                    (0..l).map(|r| (lanes[l - 1 - r], outs[o - 1 - r.min(o - 1)])).collect()
                };
                for (g, o) in pairs {
                    let key = LinkKey { from: (self.arms[i].id, ap.gate[g].id), to: (self.arms[k].id, bp.gate[o].id) };
                    if !keys.iter().any(|x| x.0 == key) {
                        keys.push((key, true));
                    }
                }
            }
        }
        keys.retain(|(k, _)| !self.cut.contains(k));
        for k in &self.added {
            if !keys.iter().any(|x| x.0 == *k) {
                keys.push((*k, false));
            }
        }
        for (key, auto) in keys {
            let find = |(arm, lane): (u32, u32)| -> Option<(usize, usize)> {
                let i = self.arm_at(arm)?;
                let g = plan.arms[i].gate.iter().position(|l| l.id == lane)?;
                Some((i, g))
            };
            let (Some(from), Some(to)) = (find(key.from), find(key.to)) else { continue };
            if plan.arms[from.0].gate[from.1].way != Way::In || plan.arms[to.0].gate[to.1].way != Way::Out || plan.arms[from.0].gate[from.1].kind == LaneKind::Cycle || plan.arms[to.0].gate[to.1].kind == LaneKind::Cycle {
                continue;
            }
            let (a, b) = (&self.arms[from.0], &self.arms[to.0]);
            let (pa, pb) = (&plan.arms[from.0], &plan.arms[to.0]);
            let (la, lb) = (&pa.gate[from.1], &pb.gate[to.1]);
            let blinker = turn_kind(self, from.0, to.0).1;
            // (round a slip lane: the kerb's turn from the lane by the kerb to the lane by the kerb)
            let slip_corner = if self.left_hand { (to.0 == (from.0 + 1) % n).then_some(from.0) } else { (from.0 == (to.0 + 1) % n).then_some(to.0) };
            let slip = slip_corner.filter(|c| self.arms[*c].slip.is_some() && plan.islands.iter().any(|i| i.source == Source::Slip(self.arms[*c].id)));
            let width = la.width.min(lb.width).max(2.5);
            if let Some(c) = slip {
                let corner = &plan.corners[c];
                let bend: Vec<DVec2> = corner.bend_pts().to_vec();
                // (the kerb moved in by each lane's distance from it, from one to the other)
                let (start_arm, end_arm) = (&self.arms[c], &self.arms[(c + 1) % n]);
                let (sp, ep) = (&plan.arms[c], &plan.arms[(c + 1) % n]);
                let (d_a, d_b) = if self.left_hand { (sp.gate_kerb.1 - la.x, lb.x - ep.gate_kerb.0) } else { (sp.gate_kerb.1 - lb.x, la.x - ep.gate_kerb.0) };
                let m = bend.len();
                let rev: Vec<DVec2> = bend.iter().rev().copied().collect();
                let off: Vec<DVec2> = offset_left(&rev, |q| { let f = q as f64 / (m - 1).max(1) as f64; d_b + (d_a - d_b) * f }).into_iter().rev().collect();
                let mut pts: Vec<DVec2> = if self.left_hand { off } else { off.into_iter().rev().collect() };
                // (its ends exactly on the lanes, where the corner leaves each arm's kerb)
                let t_of = |arm: usize| if arm == c { corner.ta } else { corner.tb };
                let m = pts.len();
                pts[0] = a.at(t_of(from.0), la.x);
                pts[m - 1] = b.at(t_of(to.0), lb.x);
                let _ = (start_arm, end_arm);
                let ctrl = [pts[0], pts[0], pts[pts.len() - 1], pts[pts.len() - 1]];
                plan.links.push(PlanLink { key, from, to, blinker, ctrl, slip: Some(c), auto, pts, width });
                continue;
            }
            let p0 = a.at(pa.gate_t, la.x);
            let p3 = b.at(pb.gate_t, lb.x);
            let (d0, d3) = (-a.dir(), b.dir());
            let auto_pull = pull(p0, d0, p3, d3);
            let [s0, s1] = self.bends.iter().find(|(k, _)| *k == key).map(|(_, b)| *b).unwrap_or([auto_pull, auto_pull]);
            let ctrl = [p0, p0 + d0 * s0.max(0.0), p3 - d3 * s1.max(0.0), p3];
            let pts = bez_pts(&ctrl, 1.0);
            plan.links.push(PlanLink { key, from, to, blinker, ctrl, slip: None, auto, pts, width });
        }
        // (a way over a raised island)
        let raised: Vec<&PlanIsland> = plan.islands.iter().filter(|i| i.raised).collect();
        if plan.links.iter().any(|l| l.pts.iter().any(|p| raised.iter().any(|i| inside(&i.pts, *p)))) {
            plan.warnings.push(tr("A way through crosses an island: bend it round, or move the island", "Путь проходит через островок: изогните его в обход или сдвиньте островок").to_string());
        }
        for (i, ap) in plan.arms.iter().enumerate() {
            for (g, l) in ap.gate.iter().enumerate() {
                if l.kind != LaneKind::Cycle && !ap.pairs.iter().any(|p| p.0 == g) {
                    let w = format!("{} {}: {}", tr("Arm", "Въезд"), i + 1, tr("a lane has no lane of the road to come from or go on in", "у полосы нет полосы дороги, откуда она идёт или куда"));
                    if !plan.warnings.contains(&w) {
                        plan.warnings.push(w);
                    }
                }
                let _ = l;
            }
        }
    }
}

/// The free corner a round one is drawn as (to be drawn on from there).
pub fn free_of(c: &Corner, a: &Arm, b: &Arm) -> Free {
    let (p0, p3) = (c.kerb[c.bend.0], c.kerb[c.bend.1]);
    let l = pull(p0, -a.dir(), p3, b.dir());
    Free { ta: c.ta, la: l, tb: c.tb, lb: l }
}

/// Points of a ring closer than a centimetre to the one before go.
fn dedup_ring(ring: &mut Vec<DVec2>) {
    let mut out: Vec<DVec2> = Vec::with_capacity(ring.len());
    for p in ring.drain(..) {
        if out.last().map(|q| (*q - p).length() > 0.01).unwrap_or(true) {
            out.push(p);
        }
    }
    while out.len() > 1 && (out[0] - *out.last().unwrap()).length() <= 0.01 {
        out.pop();
    }
    *ring = out;
}

/// Twice the signed area (counter-clockwise positive).
pub fn area2(ring: &[DVec2]) -> f64 {
    (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum()
}

/// A simple polygon cut into triangles (ear clipping): indices into `ring`, each triangle
/// counter-clockwise. None when the outline crosses itself.
pub fn triangulate(ring: &[DVec2]) -> Option<Vec<[usize; 3]>> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    if self_crosses(ring) {
        return None;
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if area2(ring) < 0.0 {
        idx.reverse();
    }
    let mut out = Vec::with_capacity(n - 2);
    let inside = |p: DVec2, a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(p - a) >= -1e-12 && (c - b).perp_dot(p - b) >= -1e-12 && (a - c).perp_dot(p - c) >= -1e-12;
    let mut guard = 0;
    while idx.len() > 3 {
        guard += 1;
        if guard > n * n + 10 {
            return None;
        }
        let m = idx.len();
        let mut cut = None;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (ring[ia], ring[ib], ring[ic]);
            if (b - a).perp_dot(c - b) <= 1e-12 {
                continue;
            }
            if idx.iter().any(|&k| k != ia && k != ib && k != ic && ring[k] != a && ring[k] != b && ring[k] != c && inside(ring[k], a, b, c)) {
                continue;
            }
            cut = Some((i, [ia, ib, ic]));
            break;
        }
        // (no ear: three points in a line; the middle one goes)
        let (i, t) = match cut {
            Some(c) => c,
            None => {
                let i = (0..m).find(|&i| { let (a, b, c) = (ring[idx[(i + m - 1) % m]], ring[idx[i]], ring[idx[(i + 1) % m]]); (b - a).perp_dot(c - b).abs() <= 1e-9 })?;
                idx.remove(i);
                continue;
            }
        };
        out.push(t);
        idx.remove(i);
    }
    let (a, b, c) = (ring[idx[0]], ring[idx[1]], ring[idx[2]]);
    if (b - a).perp_dot(c - b).abs() > 1e-12 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    Some(out)
}

/// Whether two edges of a ring that are not neighbours cross.
fn self_crosses(ring: &[DVec2]) -> bool {
    let n = ring.len();
    let seg = |a: DVec2, b: DVec2, c: DVec2, d: DVec2| {
        let (d1, d2) = ((b - a).perp_dot(c - a), (b - a).perp_dot(d - a));
        let (d3, d4) = ((d - c).perp_dot(a - c), (d - c).perp_dot(b - c));
        d1 * d2 < -1e-12 && d3 * d4 < -1e-12
    };
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if seg(ring[i], ring[(i + 1) % n], ring[j], ring[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::super::{Arm, Junction, Profile};
    use super::*;

    fn arm(h: f64) -> Arm {
        Arm { heading: h, ..Default::default() }
    }

    fn junction(hs: &[f64]) -> Junction {
        let mut j = Junction { arms: hs.iter().map(|h| arm(*h)).collect(), ..Default::default() };
        j.sort();
        j
    }

    /// Every corner's kerb is tangent to both arms' kerb lines, has the radius asked for, and
    /// starts and ends on the arms' ends.
    fn check_corners(j: &Junction, p: &Plan) {
        let n = j.arms.len();
        for k in 0..n {
            let (a, b) = (&j.arms[k], &j.arms[(k + 1) % n]);
            let c = &p.corners[k];
            assert!((c.kerb[0] - a.at(p.arms[k].reach, a.profile.right)).length() < 1e-6, "corner {k} starts at arm {k}'s end");
            assert!((*c.kerb.last().unwrap() - b.at(p.arms[(k + 1) % n].reach, b.profile.left)).length() < 1e-6, "corner {k} ends at the next arm's end");
            assert_eq!(c.kerb.len(), c.outer.len());
            // the footway's outer edge keeps its width off the straight parts
            let w0 = (c.outer[0] - c.kerb[0]).length();
            assert!((w0 - a.profile.walk_right).abs() < 1e-6, "{w0}");
            // no step anywhere along the kerb: points no more than 1.6 m apart
            for w in c.kerb.windows(2) {
                assert!((w[1] - w[0]).length() < 1.6, "{:?}", w);
            }
            // the kerb never comes nearer either arm's middle than its roadway's half
            for q in &c.kerb {
                for (arm, plan) in [(a, &p.arms[k]), (b, &p.arms[(k + 1) % n])] {
                    let t = (*q - arm.at(0.0, 0.0)).dot(arm.dir());
                    if t > 0.0 && t <= plan.reach {
                        let x = (*q - arm.at(0.0, 0.0)).dot(arm.right_v());
                        assert!(x >= arm.profile.right - 1e-6 || x <= arm.profile.left + 1e-6, "kerb point {q:?} inside arm at {} ({t}, {x})", arm.heading);
                    }
                }
            }
        }
    }

    #[test]
    fn an_arm_only_left_by_has_no_arrows() {
        let mut j = junction(&[0.0, 90.0, 180.0, 270.0]);
        j.arms[1].lanes = vec![
            GateLane { x: -1.75, width: 3.5, way: Way::Out, ..Default::default() },
            GateLane { x: 1.75, width: 3.5, way: Way::Out, ..Default::default() },
        ];
        let p = j.plan();
        assert!(p.arms[1].arrows.iter().all(|a| *a == 0));
        assert!(p.arms[0].arrows.iter().any(|a| *a != 0));
    }

    #[test]
    fn a_square_crossing_has_four_quarter_circle_corners() {
        let j = junction(&[0.0, 90.0, 180.0, 270.0]);
        let p = j.plan();
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        check_corners(&j, &p);
        // the corner between north and east: a quarter circle of 6 m round (9.5, 9.5)
        let c = &p.corners[0];
        let hw = 3.5;
        let centre = DVec2::new(hw + 6.0, hw + 6.0);
        let on_arc: Vec<&DVec2> = c.kerb.iter().filter(|q| q.x < hw + 6.0 - 1e-6 && q.y < hw + 6.0 - 1e-6).collect();
        assert!(on_arc.len() >= 3);
        for q in on_arc {
            assert!(((*q - centre).length() - 6.0).abs() < 1e-6, "{q:?}");
        }
        // each arm reaches past its corner (3.5 + 6) by the crossing and the stop line
        for a in &p.arms {
            assert!((a.reach - (9.5 + 0.5 + 3.0 + 0.5 + 0.3 + 0.5)).abs() < 1e-6, "{}", a.reach);
            let (c0, c1) = a.crosswalk.unwrap();
            assert!((c0 - 10.0).abs() < 1e-9 && (c1 - 13.0).abs() < 1e-9);
            assert!(a.stop.unwrap().0 > c1);
        }
        // the footway at the corner: round (9.5, 9.5) at 6 - 3 = 3 m
        let mid = c.outer[c.outer.len() / 2];
        assert!(((mid - centre).length() - 3.0).abs() < 1e-6, "{mid:?}");
        let tris = triangulate(&p.roadway).unwrap();
        let area: f64 = tris.iter().map(|t| (p.roadway[t[1]] - p.roadway[t[0]]).perp_dot(p.roadway[t[2]] - p.roadway[t[0]]) / 2.0).sum();
        assert!(tris.iter().all(|t| (p.roadway[t[1]] - p.roadway[t[0]]).perp_dot(p.roadway[t[2]] - p.roadway[t[0]]) > 0.0), "counter-clockwise");
        assert!((area - area2(&p.roadway).abs() / 2.0).abs() < 1e-6);
    }

    #[test]
    fn uneven_three_and_five_arm_junctions_close_and_keep_their_kerbs_off_the_roadway() {
        for hs in [vec![10.0, 95.0, 260.0], vec![0.0, 47.0, 133.0, 200.0, 290.0], vec![30.0, 150.0, 270.0], vec![0.0, 90.0, 270.0]] {
            let mut j = junction(&hs);
            // (a wider road, a narrow lane, a big and a small corner)
            j.arms[0].profile = Profile { left: -6.5, right: 6.5, walk_left: 4.0, walk_right: 4.0, ..Profile::default() };
            j.arms[1].corner = 12.0;
            j.arms[2].corner = 2.0;
            j.arms[2].shift = 1.0;
            let p = j.plan();
            assert!(p.problems.is_empty(), "{hs:?}: {:?}", p.problems);
            check_corners(&j, &p);
            assert!(triangulate(&p.roadway).is_some(), "{hs:?}");
            assert!(area2(&p.roadway) < 0.0, "clockwise");
        }
    }

    #[test]
    fn a_t_junctions_straight_side_runs_on_and_arms_too_close_are_said() {
        let j = junction(&[0.0, 90.0, 270.0]);
        let p = j.plan();
        // corner from east round to west: one straight kerb along the main road's south side
        let c = &p.corners[1];
        assert!(c.kerb.iter().all(|q| (q.y + 3.5).abs() < 1e-9), "{:?}", c.kerb);
        let j = junction(&[0.0, 10.0, 180.0]);
        assert!(!j.plan().problems.is_empty());
        assert!(!Junction::default().plan().problems.is_empty());
        // an arm set longer keeps its length; its markings stay by the corner
        let mut j = junction(&[0.0, 120.0, 240.0]);
        j.arms[0].length = Some(40.0);
        let p = j.plan();
        assert_eq!(p.arms[0].reach, 40.0);
        assert!(p.arms[0].crosswalk.unwrap().1 < 20.0);
    }

    #[test]
    fn ear_clipping_cuts_a_notched_outline() {
        let ring = vec![DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(10.0, 10.0), DVec2::new(5.0, 3.0), DVec2::new(0.0, 10.0)];
        let t = triangulate(&ring).unwrap();
        assert_eq!(t.len(), 3);
        let crossing = vec![DVec2::new(0.0, 0.0), DVec2::new(10.0, 10.0), DVec2::new(10.0, 0.0), DVec2::new(0.0, 10.0)];
        assert!(triangulate(&crossing).is_none());
    }
}
