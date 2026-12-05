//! The ways through the junction, as OMSI's AI and pedestrians follow them: every lane coming
//! in joined to the lanes going out of the other arms (turns toward the kerb from the lane by
//! the kerb, turns across from the lane by the middle, straight on lane by lane), footways
//! round every corner from one arm's footway to the next, and across each zebra crossing.
//! A path's ends lie exactly on the lanes of the roads at the arms' ends, which is how OMSI
//! links them.

use std::fmt::Write as _;

use glam::{DVec2, DVec3};

use super::geom::Plan;
use super::{Arm, Junction, Lane, Way};
use crate::roads::{self, Seg};

/// One `[path]` of the junction object (its frame: the centre the origin, heights over the
/// roadway's surface at the centre).
#[derive(Debug, Clone)]
pub struct PathRec {
    pub seg: Seg,
    pub z0: f64,
    pub z1: f64,
    /// 0 cars, 1 pedestrians.
    pub kind: i32,
    pub width: f64,
    /// 0 along it, 2 both ways.
    pub direction: i32,
    /// 2 left, 3 right (OMSI's blinker).
    pub blinker: i32,
}

#[cfg(test)]
impl PathRec {
    pub fn start(&self) -> DVec3 {
        self.seg.start.extend(self.z0)
    }

    pub fn end(&self) -> DVec3 {
        self.seg.end().extend(self.z1)
    }
}

impl Junction {
    /// The roadway's height (over its surface at the centre) at `p`.
    pub fn rise(&self, p: DVec2) -> f64 {
        self.slope[0] * p.x + self.slope[1] * p.y
    }

    /// Where a lane of arm `i` ends (its height over the surface at the centre).
    pub fn lane_end(&self, plan: &Plan, i: usize, lane: &Lane) -> DVec3 {
        let a = &self.arms[i];
        let p = a.at(plan.arms[i].reach, lane.x);
        p.extend(self.rise(p) + lane.z - a.profile.road_z)
    }

    /// Every path of the junction.
    pub fn paths(&self, plan: &Plan) -> Vec<PathRec> {
        let mut out = self.car_paths(plan);
        out.extend(self.walk_paths(plan));
        out
    }

    fn car_paths(&self, plan: &Plan) -> Vec<PathRec> {
        let n = self.arms.len();
        let mut out = Vec::new();
        if plan.arms.len() != n {
            return out;
        }
        // (the kerb is on the right where traffic keeps right)
        let kerb = if self.left_hand { -1.0 } else { 1.0 };
        for i in 0..n {
            // lanes coming in, the one by the kerb first (coming in, the arm's left is the
            // driver's right)
            let mut ins: Vec<&Lane> = self.arms[i].profile.cars(Way::In).collect();
            ins.sort_by(|a, b| (a.x * kerb).total_cmp(&(b.x * kerb)));
            for j in (0..n).filter(|j| *j != i) {
                let mut outs: Vec<&Lane> = self.arms[j].profile.cars(Way::Out).collect();
                outs.sort_by(|a, b| (b.x * kerb).total_cmp(&(a.x * kerb)));
                if ins.is_empty() || outs.is_empty() {
                    continue;
                }
                let turn = roads::signed_deg(self.arms[j].heading - self.arms[i].heading - 180.0);
                if turn.abs() > 150.0 {
                    continue;
                }
                let blinker = if turn > 30.0 { 3 } else if turn < -30.0 { 2 } else { 0 };
                let towards_kerb = blinker != 0 && (turn > 0.0) == (kerb > 0.0);
                let pairs: Vec<(&Lane, &Lane)> = if blinker == 0 {
                    (0..ins.len().max(outs.len())).map(|k| (ins[k.min(ins.len() - 1)], outs[k.min(outs.len() - 1)])).collect()
                } else if towards_kerb {
                    vec![(ins[0], outs[0])]
                } else {
                    vec![(ins[ins.len() - 1], outs[outs.len() - 1])]
                };
                for (a, b) in pairs {
                    let (pa, pb) = (self.lane_end(plan, i, a), self.lane_end(plan, j, b));
                    out.extend(way(pa, roads::norm_deg(self.arms[i].heading + 180.0), pb, self.arms[j].heading, a.width.min(b.width).max(2.5), blinker));
                }
            }
        }
        out
    }

    /// Where an arm's footway lane runs, as a share of its footway's width from the kerb, and
    /// its height over the road's line; None without a footway.
    fn walk_at(arm: &Arm, right: bool) -> Option<(f64, f64)> {
        let p = &arm.profile;
        let (edge, w) = if right { (p.right, p.walk_right) } else { (p.left, p.walk_left) };
        if w < 0.3 {
            return None;
        }
        match p.walk_lane(right) {
            Some(l) => Some((((l.x - edge).abs() / w).clamp(0.05, 0.95), l.z)),
            None => Some((0.5, p.road_z + p.kerb)),
        }
    }

    fn walk_paths(&self, plan: &Plan) -> Vec<PathRec> {
        let n = self.arms.len();
        let mut out = Vec::new();
        if plan.arms.len() != n || plan.corners.len() != n {
            return out;
        }
        // each corner's footway as points, and where it is met by the crossings at its ends
        let mut nodes: Vec<[Option<DVec3>; 2]> = vec![[None, None]; n];
        for k in 0..n {
            let j = (k + 1) % n;
            let (a, b) = (&self.arms[k], &self.arms[j]);
            let c = &plan.corners[k];
            let (Some((fa, za)), Some((fb, zb))) = (Self::walk_at(a, true), Self::walk_at(b, false)) else { continue };
            let m = c.kerb.len();
            let base = |arm: &Arm, z: f64| z - arm.profile.road_z;
            let pts: Vec<DVec3> = (0..m)
                .map(|q| {
                    let f = q as f64 / (m - 1).max(1) as f64;
                    let p = c.kerb[q] + (c.outer[q] - c.kerb[q]) * (fa + (fb - fa) * f);
                    p.extend(self.rise(p) + base(a, za) + (base(b, zb) - base(a, za)) * f)
                })
                .collect();
            // (cut where the crossings meet it)
            let mut cuts: Vec<(usize, DVec3)> = Vec::new();
            if let Some((q, p)) = plan.arms[k].crosswalk.and_then(|(c0, c1)| point_at(&pts, a, (c0 + c1) / 2.0, false)) {
                cuts.push((q, p));
                nodes[k][1] = Some(p);
            }
            if let Some((q, p)) = plan.arms[j].crosswalk.and_then(|(c0, c1)| point_at(&pts, b, (c0 + c1) / 2.0, true)) {
                cuts.push((q, p));
                nodes[j][0] = Some(p);
            }
            cuts.sort_by_key(|c| c.0);
            // the pieces between the cuts
            let mut piece = vec![pts[0]];
            let mut next = 1;
            for (q, p) in cuts {
                while next < q {
                    piece.push(pts[next]);
                    next += 1;
                }
                piece.push(p);
                out.extend(footpath(&piece));
                piece = vec![p];
            }
            piece.extend(pts[next..].iter().copied());
            out.extend(footpath(&piece));
        }
        // the crossings: from the footway on the arm's left to the one on its right, down
        // over the kerb and up again
        for (i, arm) in self.arms.iter().enumerate() {
            let Some((c0, c1)) = plan.arms[i].crosswalk else { continue };
            // (only between footways: a crossing to nowhere would leave its walkers in the road)
            if nodes[i][0].is_none() || nodes[i][1].is_none() {
                continue;
            }
            let t = (c0 + c1) / 2.0;
            let p = &arm.profile;
            let road = |x: f64| { let q = arm.at(t, x); q.extend(self.rise(q)) };
            let mut way = Vec::new();
            way.extend(nodes[i][0]);
            way.push(road(p.left + 0.3));
            way.push(road(p.right - 0.3));
            way.extend(nodes[i][1]);
            out.extend(footpath(&way));
        }
        out
    }

    /// The `[path]` records of the object.
    pub fn path_lines(paths: &[PathRec]) -> String {
        let mut s = String::new();
        for p in paths {
            let g = &p.seg;
            let grad = if g.length > 0.01 { (p.z1 - p.z0) / g.length } else { 0.0 };
            let _ = write!(s, "[path]\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n\n", num(g.start.x), num(g.start.y), num(p.z0), num(g.heading), num(g.radius), num(g.length), num(grad), num(grad), p.kind, num(p.width), p.direction, p.blinker);
        }
        s
    }
}

pub fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".to_string() } else { s.to_string() }
}

/// The point of a footway (its points `pts`) that lies `t` out along `arm`, searched from its
/// start (or end, `from_end`) while it runs along that arm: (the index of the point after it,
/// the point).
fn point_at(pts: &[DVec3], arm: &Arm, t: f64, from_end: bool) -> Option<(usize, DVec3)> {
    let along = |p: DVec3| (p.truncate() - arm.at(0.0, 0.0)).dot(arm.dir());
    let m = pts.len();
    for s in 0..m - 1 {
        let (i0, i1) = if from_end { (m - 1 - s, m - 2 - s) } else { (s, s + 1) };
        let (a, b) = (along(pts[i0]), along(pts[i1]));
        if (a - t) * (b - t) <= 0.0 && (a - b).abs() > 1e-9 {
            let f = (t - a) / (b - a);
            let p = pts[i0] + (pts[i1] - pts[i0]) * f;
            return Some((i0.max(i1), p));
        }
    }
    None
}

/// The pieces of one way from `a` (heading `ha`) to `b` (heading `hb`): a biarc, its height
/// evened out between its ends.
fn way(a: DVec3, ha: f64, b: DVec3, hb: f64, width: f64, blinker: i32) -> Vec<PathRec> {
    let Some(segs) = roads::biarc(a.truncate(), ha, b.truncate(), hb).or_else(|| roads::straight(a.truncate(), b.truncate()).map(|s| vec![s])) else { return Vec::new() };
    let total: f64 = segs.iter().map(|s| s.length).sum::<f64>().max(0.01);
    let mut acc = 0.0;
    segs.into_iter()
        .filter(|s| s.length > 0.001)
        .map(|s| {
            let z0 = a.z + (b.z - a.z) * acc / total;
            acc += s.length;
            PathRec { seg: s, z0, z1: a.z + (b.z - a.z) * acc / total, kind: 0, width, direction: 0, blinker }
        })
        .collect()
}

/// A footway through `points`, in straight pieces about a metre long (both ways): its ends stay
/// where they were asked to be, so the paths they meet link up.
fn footpath(points: &[DVec3]) -> Vec<PathRec> {
    let mut line: Vec<DVec3> = Vec::new();
    for p in points {
        if line.last().map(|q| (p.truncate() - q.truncate()).length() > 1e-3).unwrap_or(true) {
            line.push(*p);
        }
    }
    let total: f64 = line.windows(2).map(|w| (w[1].truncate() - w[0].truncate()).length()).sum();
    if line.len() < 2 || total < 0.6 {
        return Vec::new();
    }
    // (evenly about a metre apart along it, the corners kept within a few centimetres)
    let pieces = (total / 1.0).round().max(1.0) as usize;
    let step = total / pieces as f64;
    let mut keep = vec![line[0]];
    let mut s = 0.0;
    let mut next = step;
    for w in line.windows(2) {
        let l = (w[1].truncate() - w[0].truncate()).length();
        while next < s + l - 1e-9 && keep.len() < pieces {
            keep.push(w[0] + (w[1] - w[0]) * ((next - s) / l));
            next += step;
        }
        s += l;
    }
    keep.push(*line.last().unwrap());
    keep.windows(2)
        .filter_map(|w| {
            let d = w[1].truncate() - w[0].truncate();
            (d.length() > 1e-3).then(|| PathRec { seg: Seg { start: w[0].truncate(), heading: roads::heading_of(d), length: d.length(), radius: 0.0 }, z0: w[0].z, z1: w[1].z, kind: 1, width: 1.5, direction: 2, blinker: 0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{Arm, Junction};
    use super::*;

    fn junction(hs: &[f64]) -> Junction {
        let mut j = Junction { arms: hs.iter().map(|h| Arm { heading: *h, ..Default::default() }).collect(), ..Default::default() };
        j.sort();
        j
    }

    fn near(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-3
    }

    /// Every way joins: each car path starts at a lane coming in or at another path's end,
    /// and ends at a lane going out or at another path's start; pieces of a way are tangent.
    fn check_joined(j: &Junction, plan: &Plan, paths: &[PathRec]) {
        let mut ins = Vec::new();
        let mut outs = Vec::new();
        let mut walks = Vec::new();
        for (i, a) in j.arms.iter().enumerate() {
            for l in &a.profile.lanes {
                let e = j.lane_end(plan, i, l);
                match (l.kind, l.way) {
                    (0, Way::In) => ins.push((e, roads::norm_deg(a.heading + 180.0))),
                    (0, Way::Out) => outs.push((e, a.heading)),
                    (1, _) => walks.push(e),
                    _ => {}
                }
            }
        }
        for p in paths.iter().filter(|p| p.kind == 0) {
            let s_ok = ins.iter().any(|(e, h)| near(*e, p.start()) && (roads::signed_deg(p.seg.heading - h)).abs() < 1e-3) || paths.iter().any(|q| q.kind == 0 && near(q.end(), p.start()) && roads::signed_deg(q.seg.end_heading() - p.seg.heading).abs() < 1e-3);
            let e_ok = outs.iter().any(|(e, h)| near(*e, p.end()) && (roads::signed_deg(p.seg.end_heading() - h)).abs() < 1e-3) || paths.iter().any(|q| q.kind == 0 && near(q.start(), p.end()));
            assert!(s_ok && e_ok, "a loose car path {:?}", p.seg);
        }
        // every lane coming in leads somewhere, and every lane going out is reached
        for (e, _) in &ins {
            assert!(paths.iter().any(|p| p.kind == 0 && near(p.start(), *e)), "lane in at {e:?} goes nowhere");
        }
        for (e, _) in &outs {
            assert!(paths.iter().any(|p| p.kind == 0 && near(p.end(), *e)), "lane out at {e:?} is never reached");
        }
        // footways: every end meets a road's footway lane or another footway path
        let ends: Vec<DVec3> = paths.iter().filter(|p| p.kind == 1).flat_map(|p| [p.start(), p.end()]).collect();
        for e in &ends {
            let meets = walks.iter().any(|w| near(*w, *e)) || ends.iter().filter(|f| near(**f, *e)).count() >= 2;
            assert!(meets, "a footway ends in nothing at {e:?}");
        }
        for w in &walks {
            assert!(ends.iter().any(|e| near(*e, *w)), "the road's footway at {w:?} is not met");
        }
    }

    #[test]
    fn every_lane_is_joined_at_uneven_three_four_and_five_arm_junctions() {
        for hs in [vec![10.0, 95.0, 260.0], vec![0.0, 90.0, 180.0, 270.0], vec![0.0, 47.0, 133.0, 200.0, 290.0], vec![0.0, 90.0, 270.0]] {
            let mut j = junction(&hs);
            j.slope = [0.02, -0.01];
            j.arms[1].crosswalk = false;
            let plan = j.plan();
            let paths = j.paths(&plan);
            check_joined(&j, &plan, &paths);
        }
    }

    #[test]
    fn turns_toward_the_kerb_leave_from_the_lane_by_it() {
        // two lanes each way: the right turn from the outer lane, the left from the inner one
        let mut j = junction(&[0.0, 90.0, 180.0, 270.0]);
        for a in &mut j.arms {
            a.profile.lanes = vec![
                Lane { x: -5.25, z: 0.1, width: 3.0, kind: 0, way: Way::In },
                Lane { x: -1.75, z: 0.1, width: 3.0, kind: 0, way: Way::In },
                Lane { x: 1.75, z: 0.1, width: 3.0, kind: 0, way: Way::Out },
                Lane { x: 5.25, z: 0.1, width: 3.0, kind: 0, way: Way::Out },
            ];
            a.profile.left = -7.0;
            a.profile.right = 7.0;
        }
        let plan = j.plan();
        let paths = j.paths(&plan);
        let starts_at = |x: f64, blinker: i32| paths.iter().filter(|p| p.blinker == blinker && near(p.start(), j.lane_end(&plan, 2, &Lane { x, z: 0.1, width: 3.0, kind: 0, way: Way::In }))).count();
        // from the south arm (heading 180): its kerb lane coming in lies at x = -5.25
        assert_eq!(starts_at(-5.25, 3), 1, "right turn from the kerb lane");
        assert_eq!(starts_at(-1.75, 3), 0);
        assert_eq!(starts_at(-1.75, 2), 1, "left turn from the middle lane");
        assert_eq!(starts_at(-5.25, 2), 0);
        // left-hand traffic the other way round
        j.left_hand = true;
        let paths = j.paths(&plan);
        let starts_at = |x: f64, blinker: i32| paths.iter().filter(|p| p.blinker == blinker && near(p.start(), j.lane_end(&plan, 2, &Lane { x, z: 0.1, width: 3.0, kind: 0, way: Way::In }))).count();
        // (the kerb lane is now the one nearer the arm's right: the left turn leaves from it)
        assert_eq!(starts_at(-1.75, 2), 1);
        assert_eq!(starts_at(-5.25, 3), 1);
        let text = Junction::path_lines(&paths);
        assert_eq!(text.matches("[path]").count(), paths.len());
    }
}
