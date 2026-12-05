//! The junction's shape worked out from its arms: how far each arm reaches, the kerb round
//! every corner (straight in along one arm, an arc of the corner's radius, straight out along
//! the next) with the footway's outer edge beside it, the roadway's outline, and where the
//! crossings and stop lines lie. Everything in the junction's frame (see `cjunction`).

use glam::DVec2;

use super::{Arm, Junction};
use crate::i18n::tr;
use crate::roads::{self, Seg};

/// Below this deflection (degrees) two kerbs simply run on into each other: no arc.
const STRAIGHT: f64 = 8.0;
/// Room between a corner's end and the crossing, between the crossing and the stop line,
/// and past the stop line to the arm's end (m).
const GAP: f64 = 0.5;
const STOP_W: f64 = 0.3;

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
}

/// Where an arm ends and what lies along it.
#[derive(Debug, Clone, Default)]
pub struct ArmPlan {
    /// From the centre to its end (m), and the least its corners and markings need.
    pub reach: f64,
    pub need: f64,
    /// The zebra crossing (from, to) and the stop line (from, to), out along it.
    pub crosswalk: Option<(f64, f64)>,
    pub stop: Option<(f64, f64)>,
}

/// The junction's shape.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub arms: Vec<ArmPlan>,
    /// Corner `k` runs from arm `k` to arm `k + 1` (round).
    pub corners: Vec<Corner>,
    /// The roadway's outline, clockwise.
    pub roadway: Vec<DVec2>,
    /// What does not fit, said for the person making it.
    pub problems: Vec<String>,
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

/// A path along kerb lines: in along one line to where it meets the next, round an arc of
/// `radius`, out along the other: (in-line point and direction, out-line point and
/// direction). The pieces as (straight in, arc, straight out), each a list of points from
/// `from` to `to`; `None` for the arc where the lines run on into each other.
struct Fillet {
    /// The tangent points' distances along each line from its own base point.
    ta: f64,
    tb: f64,
    arc: Option<Seg>,
}

/// The fillet between line A (base `pa`, running out `da`; travelled inward) and line B (base
/// `pb`, out `db`; travelled outward), radius `r`, the deflection `delta` (degrees, + right).
fn fillet(pa: DVec2, da: DVec2, pb: DVec2, db: DVec2, r: f64, delta: f64) -> Option<Fillet> {
    if delta.abs() < STRAIGHT {
        return None;
    }
    let (a, b) = cross(pa, da, pb, db)?;
    let tau = r * (delta.abs().to_radians() / 2.0).tan();
    let ta = a + tau;
    let tb = b + tau;
    let arc = (r > 0.02).then(|| Seg { start: pa + da * ta, heading: roads::heading_of(-da), length: r * delta.abs().to_radians(), radius: if delta > 0.0 { r } else { -r } });
    Some(Fillet { ta, tb, arc })
}

/// The deflection (degrees, + right) from running in along arm `a` to running out along arm `b`.
fn deflection(a: &Arm, b: &Arm) -> f64 {
    roads::signed_deg(b.heading - a.heading - 180.0)
}

/// Points along a line from `p` to `q`, `n` pieces.
fn line_pts(p: DVec2, q: DVec2, n: usize) -> Vec<DVec2> {
    (0..=n).map(|i| p + (q - p) * (i as f64 / n as f64)).collect()
}

fn arc_pts(s: &Option<Seg>, at: DVec2, n: usize) -> Vec<DVec2> {
    match s {
        Some(s) => (0..=n).map(|i| s.point(s.length * i as f64 / n as f64)).collect(),
        None => vec![at; n + 1],
    }
}

/// The corner between arm `a` (its right kerb) and arm `b` (its left kerb), with what each
/// arm's end is: `ends` the two reaches. Gives the shape and how far along each arm it needs.
fn corner(a: &Arm, b: &Arm, reach: (f64, f64)) -> (Corner, (f64, f64), Option<String>) {
    let delta = deflection(a, b);
    let (wa, wb) = (a.profile.walk_right.max(0.0), b.profile.walk_left.max(0.0));
    let (da, db) = (a.dir(), b.dir());
    // kerb lines and the footways' outer edges, from their points across the centre
    let (ka, kb) = (a.at(0.0, a.profile.right), b.at(0.0, b.profile.left));
    let (oa, ob) = (a.at(0.0, a.profile.right + wa), b.at(0.0, b.profile.left - wb));
    let r = a.corner.max(0.0);
    // (turning left the footway is on the inside of the bend: its radius less by its width)
    let w = (wa + wb) / 2.0;
    let r_out = if delta < 0.0 { (r - w).max(0.0) } else { r + w };
    let kf = fillet(ka, da, kb, db, r, delta);
    let of = fillet(oa, da, ob, db, r_out, delta);
    let mut warn = None;
    let mut need = (0.0f64, 0.0f64);
    let shape = match (kf, of) {
        (Some(kf), Some(of)) if kf.ta.max(of.ta).max(kf.tb).max(of.tb) < 120.0 => {
            need = (kf.ta.max(of.ta).max(0.0), kf.tb.max(of.tb).max(0.0));
            let (ra, rb) = (reach.0.max(need.0), reach.1.max(need.1));
            let n_in = (((ra - kf.ta.min(of.ta)) / 1.5).ceil() as usize).clamp(1, 60);
            let n_out = (((rb - kf.tb.min(of.tb)) / 1.5).ceil() as usize).clamp(1, 60);
            let n_arc = ((delta.abs() / 6.0).ceil() as usize).clamp(2, 40);
            let mut kerb = line_pts(ka + da * ra, ka + da * kf.ta, n_in);
            let mut outer = line_pts(oa + da * ra, oa + da * of.ta, n_in);
            kerb.extend(arc_pts(&kf.arc, ka + da * kf.ta, n_arc).into_iter().skip(1));
            outer.extend(arc_pts(&of.arc, oa + da * of.ta, n_arc).into_iter().skip(1));
            kerb.extend(line_pts(kb + db * kf.tb, kb + db * rb, n_out).into_iter().skip(1));
            outer.extend(line_pts(ob + db * of.tb, ob + db * rb, n_out).into_iter().skip(1));
            (kerb, outer)
        }
        (kf, _) => {
            // the kerbs run on into each other (a straight road past a side road), or the
            // lines meet too far away to round them: along the arms' kerbs, with a short slant
            // where one road is wider than the other, past the centre on the narrower one's side
            // (so it never cuts into either roadway)
            if kf.is_some() {
                warn = Some(tr("Two neighbouring arms are almost parallel: their kerbs are joined straight", "Два соседних въезда почти параллельны: их бордюры соединены прямо").to_string());
            }
            // (how far b's kerb lies inside a's, toward a's roadway)
            let inward = -a.right_v();
            let step = (kb - ka).dot(inward);
            let (ra, rb) = reach;
            if step.abs() < 0.02 {
                let n = ((((ka + da * ra) - (kb + db * rb)).length() / 1.5).ceil() as usize).clamp(1, 80);
                (line_pts(ka + da * ra, kb + db * rb, n), line_pts(oa + da * ra, ob + db * rb, n))
            } else {
                let slant = (step.abs() * 4.0).clamp(1.0, 15.0);
                // (t on a, t on b) where the slant starts and ends
                let (ta0, tb1) = if step > 0.0 {
                    // b narrower: a's kerb runs on past the centre, the slant on b's side
                    let tb1 = 0.5 + slant;
                    need.1 = tb1;
                    ((kb + db * 0.5 - ka).dot(da), tb1)
                } else {
                    let ta0 = 0.5 + slant;
                    need.0 = ta0;
                    (ta0, (ka + da * 0.5 - kb).dot(db))
                };
                let (ra, rb) = (ra.max(need.0), rb.max(need.1));
                let n1 = (((ra - ta0) / 1.5).ceil() as usize).clamp(1, 80);
                let n2 = ((slant / 1.0).ceil() as usize).clamp(1, 20);
                let n3 = (((rb - tb1) / 1.5).ceil() as usize).clamp(1, 80);
                let path = |pa: DVec2, pb: DVec2| {
                    let mut v = line_pts(pa + da * ra, pa + da * ta0, n1);
                    v.extend(line_pts(pa + da * ta0, pb + db * tb1, n2).into_iter().skip(1));
                    v.extend(line_pts(pb + db * tb1, pb + db * rb, n3).into_iter().skip(1));
                    v
                };
                (path(ka, kb), path(oa, ob))
            }
        }
    };
    let (kerb, outer) = shape;
    let mut along = Vec::with_capacity(kerb.len());
    let mut s = 0.0;
    for (i, p) in kerb.iter().enumerate() {
        if i > 0 {
            s += (*p - kerb[i - 1]).length();
        }
        along.push(s);
    }
    let kerb_h = |arm: &Arm, _w: f64| arm.profile.kerb;
    (Corner { kerb, outer, along, walk: (wa, wb), kerb_h: (kerb_h(a, wa), kerb_h(b, wb)) }, need, warn)
}

/// The room an arm needs past its corners for its markings.
fn markings_room(arm: &Arm, crosswalk_w: f64) -> f64 {
    GAP + if arm.crosswalk { crosswalk_w + GAP } else { 0.0 } + if arm.stop_line { STOP_W + GAP } else { 0.0 }
}

impl Junction {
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
        // first what the corners need of each arm, then the corners laid to the arms' ends
        let mut need = vec![0.0f64; n];
        for k in 0..n {
            let (a, b) = (&self.arms[k], &self.arms[(k + 1) % n]);
            let (_, nd, _) = corner(a, b, (0.0, 0.0));
            need[k] = need[k].max(nd.0);
            need[(k + 1) % n] = need[(k + 1) % n].max(nd.1);
        }
        for (i, arm) in self.arms.iter().enumerate() {
            let at_least = need[i] + markings_room(arm, self.crosswalk_width);
            let reach = arm.length.unwrap_or(0.0).max(at_least).max(1.0);
            let mut t = need[i] + GAP;
            let crosswalk = arm.crosswalk.then(|| {
                let c = (t, t + self.crosswalk_width);
                t += self.crosswalk_width + GAP;
                c
            });
            let stop = arm.stop_line.then_some((t, t + STOP_W));
            plan.arms.push(ArmPlan { reach, need: at_least, crosswalk, stop });
        }
        for k in 0..n {
            let j = (k + 1) % n;
            let (c, _, warn) = corner(&self.arms[k], &self.arms[j], (plan.arms[k].reach, plan.arms[j].reach));
            if let Some(w) = warn.filter(|w| !plan.problems.contains(w)) {
                plan.problems.push(w);
            }
            plan.corners.push(c);
        }
        // the roadway: across each arm's end, then its corner round to the next
        for (k, arm) in self.arms.iter().enumerate() {
            let r = plan.arms[k].reach;
            plan.roadway.push(arm.at(r, arm.profile.left));
            let c = &plan.corners[k];
            plan.roadway.extend(c.kerb[..c.kerb.len() - 1].iter().copied());
        }
        dedup_ring(&mut plan.roadway);
        if triangulate(&plan.roadway).is_none() {
            plan.problems.push(tr("The roadway's outline crosses itself: make the corners smaller or the arms longer", "Контур проезжей части пересекает себя: уменьшите радиусы углов или удлините въезды").to_string());
        }
        plan
    }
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
