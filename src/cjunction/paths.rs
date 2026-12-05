//! The ways through the junction, as OMSI's AI and pedestrians follow them: from each road
//! lane at an arm's end in to its lanes at the stop line (widening into turn lanes over the
//! taper), from there along every way through (as the lanes' arrows give them, less those
//! taken away, and those added; bent as drawn) to the lanes going out, and out to the roads'
//! lanes again; round a slip lane from where it leaves to where it joins. Footways run round
//! every corner from one arm's footway to the next, over every zebra crossing, and across
//! the islands crossings land on. A path's ends lie exactly on the lanes of the roads at the
//! arms' ends, which is how OMSI links them.

use std::fmt::Write as _;

use glam::{DVec2, DVec3};

use super::geom::{bez_pts, inside, Plan, PlanLink};
use super::{Arm, Junction, Lane, Way};
use crate::i18n::tr;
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
    /// The paths (their places in the list) it blocks while a vehicle or a walker is on it.
    pub blocks: Vec<usize>,
    /// The traffic light (its place among the object's) a vehicle waits at before it.
    pub light: Option<usize>,
    /// The way through it is part of (its place in the plan's), and whether it is its first.
    pub link: Option<(usize, bool)>,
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

/// A place on a lane by the stop line: (arm, gate lane, how far out).
type LaneAt = (usize, usize, f64);

/// Two arcs from `p` (heading `hp`) to `q` arriving with heading `hq`, however tight.
fn biarc_any(p: DVec2, hp: f64, q: DVec2, hq: f64) -> Option<Vec<Seg>> {
    let (t1, t2) = (roads::dir(hp), roads::dir(hq));
    let v = q - p;
    if v.length() < 0.05 {
        return None;
    }
    let t = t1 + t2;
    let denom = 2.0 * (1.0 - t1.dot(t2));
    let vt = v.dot(t);
    let d = if denom.abs() < 1e-9 {
        let k = v.dot(t2);
        if k.abs() < 1e-9 {
            return None;
        }
        v.dot(v) / (4.0 * k)
    } else {
        (-vt + (vt * vt + denom * v.dot(v)).sqrt()) / denom
    };
    if d.is_nan() || d <= 0.0 || !d.is_finite() {
        return None;
    }
    let joint = (p + t1 * d + q - t2 * d) * 0.5;
    let a = arc(p, hp, joint)?;
    let b = arc(joint, a.end_heading(), q)?;
    (roads::signed_deg(b.end_heading() - hq).abs() < 2.0).then_some(vec![a, b])
}

/// The arc from `p` heading `h` to `q` (a straight when `q` lies ahead).
fn arc(p: DVec2, h: f64, q: DVec2) -> Option<Seg> {
    let d = q - p;
    let (fwd, side) = (d.dot(roads::dir(h)), d.dot(roads::right(h)));
    if d.length() < 0.02 {
        return None;
    }
    if side.abs() < 1e-5 * d.length() {
        return (fwd > 0.0).then_some(Seg { start: p, heading: h, length: fwd, radius: 0.0 });
    }
    let r = (fwd * fwd + side * side) / (2.0 * side);
    let length = r * 2.0 * side.atan2(fwd);
    (r.is_finite() && length.is_finite() && length > 0.0).then_some(Seg { start: p, heading: h, length, radius: r })
}

/// A smooth way through `pts`, leaving heading `h0` and arriving heading `h1`, as arcs: each
/// from where the last one ended to a point about every 2.5 m, the last two landing on the end
/// with its heading.
pub fn smooth(pts: &[DVec2], h0: f64, h1: f64) -> Vec<Seg> {
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else { return Vec::new() };
    let mut keep = vec![first];
    let mut acc = 0.0;
    for w in pts.windows(2) {
        acc += (w[1] - w[0]).length();
        if acc >= 2.5 {
            keep.push(w[1]);
            acc = 0.0;
        }
    }
    if (*keep.last().unwrap() - last).length() < 1.2 && keep.len() > 1 {
        keep.pop();
    }
    keep.push(last);
    let mut out: Vec<Seg> = Vec::new();
    let mut h = h0;
    for k in 1..keep.len() {
        let (p, q) = (out.last().map(|s| s.end()).unwrap_or(keep[0]), keep[k]);
        if k == keep.len() - 1 {
            match biarc_any(p, h, q, h1) {
                Some(v) => out.extend(v),
                None => out.extend(arc(p, h, q)),
            }
        } else if let Some(s) = arc(p, h, q) {
            h = s.end_heading();
            out.push(s);
        }
    }
    out.retain(|s| s.length > 0.001);
    out
}

/// Car paths along `segs`, heights from `z0` to `z1` evenly by length.
fn car(segs: Vec<Seg>, z0: f64, z1: f64, width: f64, blinker: i32) -> Vec<PathRec> {
    let total: f64 = segs.iter().map(|s| s.length).sum::<f64>().max(1e-6);
    let mut acc = 0.0;
    segs.into_iter()
        .map(|s| {
            let a = z0 + (z1 - z0) * acc / total;
            acc += s.length;
            PathRec { seg: s, z0: a, z1: z0 + (z1 - z0) * acc / total, kind: 0, width, direction: 0, blinker, blocks: Vec::new(), light: None, link: None }
        })
        .collect()
}

impl Junction {
    /// The roadway's height (over its surface at the centre) at `p`.
    pub fn rise(&self, p: DVec2) -> f64 {
        let plane = self.slope[0] * p.x + self.slope[1] * p.y;
        if self.arms.iter().all(|a| a.grade == 0.0) {
            return plane;
        }
        // (each arm climbs at its grade from the centre out; between arms the heights blend by
        // how near each arm's line is, so on an arm's roadway its own grade is all there is)
        let (mut num, mut den) = (0.0, 0.0);
        for a in &self.arms {
            let (t, x) = a.local(p);
            let d = if t > 0.0 { x.abs() } else { (p - a.at(0.0, 0.0)).length() };
            let w = 1.0 / (d.powi(4) + 0.01);
            num += w * a.grade * t.max(0.0);
            den += w;
        }
        plane + if den > 0.0 { num / den } else { 0.0 }
    }

    /// Where a lane of arm `i` ends (its height over the surface at the centre).
    #[cfg(test)]
    pub fn lane_end(&self, plan: &super::geom::Plan, i: usize, lane: &Lane) -> DVec3 {
        let a = &self.arms[i];
        let p = a.at(plan.arms[i].reach, lane.x);
        p.extend(self.rise(p) + lane.z - a.profile.road_z)
    }

    /// Every path of the junction.
    pub fn paths(&self, plan: &Plan) -> Vec<PathRec> {
        let mut out = self.car_paths(plan);
        out.extend(self.walk_paths(plan));
        out.extend(self.tram_paths(plan));
        self.rule(plan, &mut out);
        out
    }

    /// The tram's ways: from each track coming in to the tracks going out of the other arms
    /// (straight on only, unless trams turn), as rails: OMSI's paths of kind 2.
    pub fn tram_ways(&self, plan: &Plan) -> Vec<TramWay> {
        let n = self.arms.len();
        let mut out = Vec::new();
        if plan.arms.len() != n {
            return out;
        }
        let tracks = |i: usize, w: Way| -> Vec<&Lane> {
            let mut v: Vec<&Lane> = self.arms[i].profile.lanes.iter().filter(|l| l.kind == 2 && (l.way == w || l.way == Way::Both)).collect();
            v.sort_by(|a, b| a.x.total_cmp(&b.x));
            v
        };
        for i in 0..n {
            for k in (0..n).filter(|k| *k != i) {
                let turn = roads::signed_deg(self.arms[k].heading - self.arms[i].heading - 180.0);
                if turn.abs() > 150.0 || (!self.tram_turns && turn.abs() > 30.0) {
                    continue;
                }
                let (ins, outs) = (tracks(i, Way::In), tracks(k, Way::Out));
                for (r, a) in ins.iter().enumerate() {
                    let Some(b) = outs.get(r.min(outs.len().saturating_sub(1))) else { continue };
                    // (a single track both ways is laid once)
                    let both = a.way == Way::Both && b.way == Way::Both;
                    if both && k < i {
                        continue;
                    }
                    let (pa, pb) = (&plan.arms[i], &plan.arms[k]);
                    let (aa, bb) = (&self.arms[i], &self.arms[k]);
                    let p0 = aa.at(pa.reach, a.x);
                    let p3 = bb.at(pb.reach, b.x);
                    let (d0, d3) = (-aa.dir(), bb.dir());
                    let l = super::geom::pull(p0, d0, p3, d3);
                    let ctrl = [p0, p0 + d0 * l, p3 - d3 * l, p3];
                    let blinker = if turn > 30.0 { 3 } else if turn < -30.0 { 2 } else { 0 };
                    out.push(TramWay { ctrl, pts: bez_pts(&ctrl, 0.5), from: i, to: k, both, blinker, z: (a.z - aa.profile.road_z, b.z - bb.profile.road_z) });
                }
            }
        }
        out
    }

    fn tram_paths(&self, plan: &Plan) -> Vec<PathRec> {
        let mut out = Vec::new();
        for w in self.tram_ways(plan) {
            let (h0, h1) = (roads::norm_deg(self.arms[w.from].heading + 180.0), self.arms[w.to].heading);
            let (p0, p1) = (w.ctrl[0], w.ctrl[3]);
            let mut recs = car(smooth(&w.pts, h0, h1), self.rise(p0) + w.z.0, self.rise(p1) + w.z.1, 2.5, w.blinker);
            for r in &mut recs {
                r.kind = 2;
                r.direction = if w.both { 2 } else { 0 };
            }
            out.extend(recs);
        }
        out
    }

    /// The arms whose lanes in have a light, in the lights' order (with [`Control::Lights`]).
    pub fn light_arms(&self, plan: &Plan) -> Vec<usize> {
        if self.control != super::Control::Lights {
            return Vec::new();
        }
        (0..self.arms.len()).filter(|i| plan.arms.get(*i).is_some_and(|ap| ap.gate.iter().any(|g| g.way == Way::In && g.kind != super::LaneKind::Cycle))).collect()
    }

    /// The light program's stages as they run: the person's, else opposite arms together and
    /// every other arm alone, twenty seconds each.
    pub fn stages_now(&self) -> Vec<super::Stage> {
        if !self.stages.is_empty() {
            return self.stages.clone();
        }
        let n = self.arms.len();
        let mut done = vec![false; n];
        let mut out = Vec::new();
        for i in 0..n {
            if done[i] {
                continue;
            }
            done[i] = true;
            let mut arms = vec![self.arms[i].id];
            if let Some(k) = (i + 1..n).find(|k| !done[*k] && roads::signed_deg(self.arms[*k].heading - self.arms[i].heading - 180.0).abs() < 35.0) {
                done[k] = true;
                arms.push(self.arms[k].id);
            }
            out.push(super::Stage { arms, secs: 20.0 });
        }
        out
    }

    /// Each light's phases over the cycle, as OMSI runs them: (state, seconds), the states the
    /// crossing editor's (0 red, 3 red and yellow, 6 green, 9 yellow).
    pub fn light_phases(&self, plan: &Plan) -> Vec<Vec<(i32, f64)>> {
        let stages = self.stages_now();
        let m = stages.len();
        let (yellow, all_red) = (self.yellow.max(0.0), self.all_red.max(0.0));
        let red_yellow = all_red.min(1.0);
        self.light_arms(plan)
            .into_iter()
            .map(|i| {
                let id = self.arms[i].id;
                let on = |s: usize| stages[s % m.max(1)].arms.contains(&id);
                let mut v: Vec<(i32, f64)> = Vec::new();
                let mut push = |st: i32, secs: f64| {
                    if secs <= 1e-6 {
                        return;
                    }
                    match v.last_mut() {
                        Some(last) if last.0 == st => last.1 += secs,
                        _ => v.push((st, secs)),
                    }
                };
                for (s, st) in stages.iter().enumerate() {
                    let (now, next) = (on(s), on(s + 1));
                    push(if now { 6 } else { 0 }, st.secs.max(1.0));
                    match (now, next) {
                        (true, true) => push(6, yellow + all_red),
                        (true, false) => {
                            push(9, yellow);
                            push(0, all_red);
                        }
                        (false, true) => {
                            push(0, yellow + all_red - red_yellow);
                            push(3, red_yellow);
                        }
                        (false, false) => push(0, yellow + all_red),
                    }
                }
                v
            })
            .collect()
    }

    /// Who gives way to whom, and which light each way waits at: the ways through that cross
    /// or run into the same lane block each other (the one that goes first blocks the one that
    /// gives way; equals block each other), walkers on a zebra block the cars that cross it.
    fn rule(&self, plan: &Plan, out: &mut [PathRec]) {
        use super::Control;
        let lights = self.light_arms(plan);
        let stages = self.stages_now();
        let kerb_blinker = if self.left_hand { 2 } else { 3 };
        // (each way's paths, and its first)
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); plan.links.len()];
        for (k, r) in out.iter().enumerate() {
            if let Some((l, _)) = r.link {
                of[l].push(k);
            }
        }
        for (l, link) in plan.links.iter().enumerate() {
            if let (Some(&first), Some(li)) = (of[l].first(), lights.iter().position(|a| *a == link.from.0)) {
                out[first].light = Some(li);
            }
        }
        let rank = |l: &super::geom::PlanLink| -> i32 {
            let across = l.blinker != 0 && l.blinker != kerb_blinker;
            match self.control {
                Control::Open => 0,
                Control::Lights => i32::from(!across),
                Control::Priority => (if self.major.contains(&self.arms[l.from.0].id) { 2 } else { 0 }) + i32::from(!across),
            }
        };
        let green_together = |a: usize, b: usize| -> bool {
            if self.control != Control::Lights {
                return true;
            }
            let (ia, ib) = (self.arms[a].id, self.arms[b].id);
            stages.iter().any(|s| s.arms.contains(&ia) && s.arms.contains(&ib))
        };
        let n = plan.links.len();
        for a in 0..n {
            for b in a + 1..n {
                let (la, lb) = (&plan.links[a], &plan.links[b]);
                if la.from == lb.from || !green_together(la.from.0, lb.from.0) {
                    continue;
                }
                let merge = la.to == lb.to;
                if !merge && !crosses(&la.pts, &lb.pts) {
                    continue;
                }
                let (ra, rb) = (rank(la), rank(lb));
                let mut block = |hi: usize, lo: usize| {
                    if let Some(&first) = of[lo].first() {
                        for &k in &of[hi] {
                            if !out[k].blocks.contains(&first) {
                                out[k].blocks.push(first);
                            }
                        }
                    }
                };
                if ra >= rb {
                    block(a, b);
                }
                if rb >= ra {
                    block(b, a);
                }
            }
        }
        // (walkers on the road part of a zebra block the cars' paths that cross it)
        let walks: Vec<usize> = (0..out.len()).filter(|k| out[*k].kind == 1 && (out[*k].z0 - self.rise(out[*k].seg.start)).abs() < 0.03).collect();
        for w in walks {
            let wl = [out[w].seg.start, out[w].seg.end()];
            let hit: Vec<usize> = (0..out.len()).filter(|k| out[*k].kind == 0 && crosses(&wl, &seg_pts(&out[*k].seg))).collect();
            for k in hit {
                if !out[w].blocks.contains(&k) {
                    out[w].blocks.push(k);
                }
            }
        }
    }

    /// The `[traffic_lights_group]` and `[traffic_light]`s of the object (with lights).
    pub fn light_lines(&self, plan: &Plan) -> String {
        let phases = self.light_phases(plan);
        if phases.is_empty() {
            return String::new();
        }
        let arms = self.light_arms(plan);
        let lights = phases
            .iter()
            .zip(&arms)
            .map(|(ph, i)| omsi_scenery::TrafficLight {
                name: format!("{} {}", tr("Arm", "Въезд"), i + 1),
                phases: ph.iter().map(|(st, secs)| omsi_scenery::TrafficLightPhase { state: *st, duration: *secs as f32 }).collect(),
                approach_dist: Some(60.0),
            })
            .collect();
        let cycle: f64 = phases[0].iter().map(|p| p.1).sum();
        crate::crossing_edit::Crossing { lights, cycle: Some(cycle as f32), ..Default::default() }.section()
    }

    /// Where a slip lane's way leaves its lane in (arm, gate lane, t) and joins its lane out.
    fn slip_ends(&self, plan: &Plan, l: &PlanLink) -> Option<(LaneAt, LaneAt)> {
        let c = l.slip?;
        let corner = &plan.corners[c];
        // (the corner runs from arm c's kerb to the next one's)
        let t_of = |arm: usize| if arm == c { corner.ta } else { corner.tb };
        Some(((l.from.0, l.from.1, t_of(l.from.0)), (l.to.0, l.to.1, t_of(l.to.0))))
    }

    fn car_paths(&self, plan: &Plan) -> Vec<PathRec> {
        let n = self.arms.len();
        let mut out = Vec::new();
        if plan.arms.len() != n {
            return out;
        }
        let z_of = |a: &Arm, m: Option<&Lane>, p: DVec2| self.rise(p) + m.map(|l| l.z - a.profile.road_z).unwrap_or(0.0);
        // where slip lanes leave and join: (arm, gate lane) → t
        let mut splits: Vec<(usize, usize, f64)> = Vec::new();
        for l in &plan.links {
            if let Some((s, e)) = self.slip_ends(plan, l) {
                splits.push(s);
                splits.push(e);
            }
        }
        for (i, a) in self.arms.iter().enumerate() {
            let ap = &plan.arms[i];
            let (inward, outward) = (roads::norm_deg(a.heading + 180.0), a.heading);
            let far = ap.zone + ap.taper;
            for (m, ml) in ap.mouth.iter().enumerate() {
                let gates: Vec<usize> = ap.pairs.iter().filter(|p| p.1 == m).map(|p| p.0).collect();
                if gates.is_empty() {
                    continue;
                }
                let way_in = ap.gate[gates[0]].way == Way::In;
                let pt = |t: f64, x: f64| a.at(t, x);
                // the road lane's straight part, once
                let (mouth_p, far_p) = (pt(ap.reach, ml.x), pt(far, ml.x));
                let z = |p: DVec2| z_of(a, Some(ml), p);
                if (mouth_p - far_p).length() > 0.02 {
                    let (p, q, h) = if way_in { (mouth_p, far_p, inward) } else { (far_p, mouth_p, outward) };
                    out.extend(car(vec![Seg { start: p, heading: h, length: (q - p).length(), radius: 0.0 }], z(p), z(q), ml.width.max(2.5), 0));
                }
                for g in gates {
                    let gl = &ap.gate[g];
                    let zone_p = pt(ap.zone, gl.x);
                    // over the taper: from the road lane to the stop line's lane
                    if (far_p - zone_p).length() > 0.02 {
                        let segs = if way_in { biarc_any(far_p, inward, zone_p, inward) } else { biarc_any(zone_p, outward, far_p, outward) };
                        let segs = segs.unwrap_or_else(|| if way_in { arc(far_p, inward, zone_p).into_iter().collect() } else { arc(zone_p, outward, far_p).into_iter().collect() });
                        let (p, q) = if way_in { (far_p, zone_p) } else { (zone_p, far_p) };
                        out.extend(car(segs, z(p), z(q), gl.width.max(2.5), 0));
                    }
                    // by the stop line's layout, cut where slip lanes leave or join
                    let has_gate_way = plan.links.iter().any(|l| l.slip.is_none() && if way_in { l.from == (i, g) } else { l.to == (i, g) });
                    let raw: Vec<f64> = splits.iter().filter(|s| s.0 == i && s.1 == g).map(|s| s.2).collect();
                    let stop = if has_gate_way || raw.is_empty() { ap.gate_t } else { raw.iter().copied().fold(ap.zone, f64::min).max(ap.gate_t) };
                    let mut ts: Vec<f64> = raw.into_iter().filter(|t| *t < ap.zone - 0.05 && *t > stop + 0.05).collect();
                    ts.push(ap.zone);
                    ts.push(stop);
                    ts.sort_by(|p, q| q.total_cmp(p));
                    ts.dedup_by(|p, q| (*p - *q).abs() < 0.05);
                    for w in ts.windows(2) {
                        let (p, q) = (pt(w[0], gl.x), pt(w[1], gl.x));
                        if (p - q).length() < 0.02 {
                            continue;
                        }
                        let (p, q, h) = if way_in { (p, q, inward) } else { (q, p, outward) };
                        out.extend(car(vec![Seg { start: p, heading: h, length: (q - p).length(), radius: 0.0 }], z(p), z(q), gl.width.max(2.5), 0));
                    }
                }
            }
        }
        // the ways through
        for l in &plan.links {
            let (a, b) = (&self.arms[l.from.0], &self.arms[l.to.0]);
            let (pa, pb) = (&plan.arms[l.from.0], &plan.arms[l.to.0]);
            let za = pa.mouth_of(l.from.1).map(|m| pa.mouth[m].z - a.profile.road_z).unwrap_or(0.0);
            let zb = pb.mouth_of(l.to.1).map(|m| pb.mouth[m].z - b.profile.road_z).unwrap_or(0.0);
            let (h0, h1) = (roads::norm_deg(a.heading + 180.0), b.heading);
            let mut pts = if l.slip.is_some() { l.pts.clone() } else { bez_pts(&l.ctrl, 0.5) };
            if let Some(((_, ga, ta), (_, gb, tb))) = self.slip_ends(plan, l) {
                // (leaving before the stop line, or joining past it: on along the lane to there)
                let (xa, xb) = (pa.gate[ga].x, pb.gate[gb].x);
                if ta < pa.gate_t - 0.05 {
                    pts.insert(0, a.at(pa.gate_t, xa));
                }
                if tb < pb.gate_t - 0.05 {
                    pts.push(b.at(pb.gate_t, xb));
                }
            }
            let (p0, p1) = (pts[0], *pts.last().unwrap());
            let mut recs = car(smooth(&pts, h0, h1), self.rise(p0) + za, self.rise(p1) + zb, l.width, l.blinker);
            let li = plan.links.iter().position(|x| std::ptr::eq(x, l)).unwrap_or(0);
            for (q, r) in recs.iter_mut().enumerate() {
                r.link = Some((li, q == 0));
            }
            out.extend(recs);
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

    /// How high a raised island stands over the roadway.
    pub fn island_h(&self) -> f64 {
        self.arms.iter().map(|a| a.profile.kerb).fold(0.0, f64::max).max(0.12)
    }

    fn walk_paths(&self, plan: &Plan) -> Vec<PathRec> {
        let n = self.arms.len();
        let mut out = Vec::new();
        if plan.arms.len() != n || plan.corners.len() != n {
            return out;
        }
        // each corner's footway as points
        let mut lines: Vec<Option<Vec<DVec3>>> = Vec::with_capacity(n);
        for k in 0..n {
            let j = (k + 1) % n;
            let (a, b) = (&self.arms[k], &self.arms[j]);
            let c = &plan.corners[k];
            let fa = Self::walk_at(a, true).or_else(|| (c.walk.0 > 0.3).then_some((0.5, a.profile.road_z + a.profile.kerb)));
            let fb = Self::walk_at(b, false).or_else(|| (c.walk.1 > 0.3).then_some((0.5, b.profile.road_z + b.profile.kerb)));
            let (Some((fa, za)), Some((fb, zb))) = (fa, fb) else {
                lines.push(None);
                continue;
            };
            if !c.has_walk() {
                lines.push(None);
                continue;
            }
            let m = c.kerb.len();
            let base = |arm: &Arm, z: f64| z - arm.profile.road_z;
            lines.push(Some(
                (0..m)
                    .map(|q| {
                        let f = q as f64 / (m - 1).max(1) as f64;
                        let p = c.kerb[q] + (c.outer[q] - c.kerb[q]) * (fa + (fb - fa) * f);
                        p.extend(self.rise(p) + base(a, za) + (base(b, zb) - base(a, za)) * f)
                    })
                    .collect(),
            ));
        }
        // the cuts in them where crossings meet them: (corner, point index after, point)
        let mut cuts: Vec<(usize, usize, DVec3)> = Vec::new();
        let raised: Vec<&[DVec2]> = plan.islands.iter().filter(|i| i.raised).map(|i| i.pts.as_slice()).collect();
        let top = self.island_h();
        // walkers' ends on islands: (island, point)
        let mut on_islands: Vec<(usize, DVec3)> = Vec::new();
        let island_of = |p: DVec2| raised.iter().position(|r| inside(r, p));
        let mut crossings: Vec<Vec<DVec3>> = Vec::new();
        // the arms' crossings
        for (i, arm) in self.arms.iter().enumerate() {
            let ap = &plan.arms[i];
            let Some((c0, c1)) = ap.crosswalk else { continue };
            let t = (c0 + c1) / 2.0;
            let (lk, rk) = ap.gate_kerb;
            let road = |x: f64| {
                let q = arm.at(t, x);
                q.extend(self.rise(q))
            };
            let mut ends: [Option<DVec3>; 2] = [None, None];
            for (side, corner, kerb_x, from_end) in [(0usize, (i + n - 1) % n, lk - 1.0, true), (1, i, rk + 1.0, false)] {
                let probe = arm.at(t, kerb_x);
                if let Some(isl) = island_of(probe) {
                    let p = probe.extend(self.rise(probe) + top);
                    on_islands.push((isl, p));
                    ends[side] = Some(p);
                } else if let Some(line) = &lines[corner]
                    && let Some((q, p)) = point_at(line, arm, t, from_end)
                {
                    cuts.push((corner, q, p));
                    ends[side] = Some(p);
                }
            }
            // (only between footways: a crossing to nowhere would leave its walkers in the road)
            let (Some(l), Some(r)) = (ends[0], ends[1]) else { continue };
            crossings.push(vec![l, road(lk + 0.3), road(rk - 0.3), r]);
        }
        // crossings put anywhere, and over slip lanes
        let roadway = &plan.roadway;
        for c in &plan.crossings {
            let mut ends: [Option<DVec3>; 2] = [None, None];
            for (side, p) in [(0usize, c.a), (1, c.b)] {
                if let Some(isl) = island_of(p) {
                    let q = p.extend(self.rise(p) + top);
                    on_islands.push((isl, q));
                    ends[side] = Some(q);
                } else if let Some((k, q, at)) = nearest_on(&lines, p, 3.0) {
                    cuts.push((k, q, at));
                    ends[side] = Some(at);
                }
            }
            let (Some(a), Some(b)) = (ends[0], ends[1]) else { continue };
            // (down onto the road where it leaves the kerb, up where it reaches the other)
            let on_road = |p: DVec2| inside(roadway, p) && island_of(p).is_none();
            let steps = (((c.b - c.a).length() / 0.1).ceil() as usize).max(2);
            let along: Vec<f64> = (0..=steps).map(|s| s as f64 / steps as f64).filter(|f| on_road(c.a + (c.b - c.a) * *f)).collect();
            let mut way = vec![a];
            if let (Some(f0), Some(f1)) = (along.first(), along.last()) {
                for f in [f0 + 0.03, f1 - 0.03] {
                    let p = c.a + (c.b - c.a) * f.clamp(0.0, 1.0);
                    way.push(p.extend(self.rise(p)));
                }
            }
            way.push(b);
            crossings.push(way);
        }
        // the corners' footways in pieces between the cuts
        for (k, line) in lines.iter().enumerate() {
            let Some(pts) = line else { continue };
            let mut mine: Vec<(usize, DVec3)> = cuts.iter().filter(|c| c.0 == k).map(|c| (c.1, c.2)).collect();
            mine.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| (a.1.truncate() - pts[a.0.saturating_sub(1)].truncate()).length().total_cmp(&(b.1.truncate() - pts[b.0.saturating_sub(1)].truncate()).length())));
            let mut piece = vec![pts[0]];
            let mut next = 1;
            for (q, p) in mine {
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
        for way in crossings {
            out.extend(footpath(&way));
        }
        // across each island: every walkers' end on it to its middle
        for (isl, ring) in raised.iter().enumerate() {
            let ends: Vec<DVec3> = on_islands.iter().filter(|e| e.0 == isl).map(|e| e.1).collect();
            if ends.len() < 2 {
                continue;
            }
            let mid = middle_of(ring);
            let m = mid.extend(self.rise(mid) + top);
            for e in ends {
                out.extend(footpath(&[e, m]));
            }
        }
        out
    }

    /// The `[path]` records of the object.
    pub fn path_lines(paths: &[PathRec]) -> String {
        let mut s = String::new();
        for p in paths {
            let g = &p.seg;
            let grad = if g.length > 0.01 { (p.z1 - p.z0) / g.length } else { 0.0 };
            let _ = write!(s, "[path]\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n", num(g.start.x), num(g.start.y), num(p.z0), num(g.heading), num(g.radius), num(g.length), num(grad), num(grad), p.kind, num(p.width), p.direction, p.blinker);
            for b in &p.blocks {
                let _ = write!(s, "[blockpath]\n{b}\n0\n");
            }
            if let Some(l) = p.light {
                let _ = write!(s, "[use_traffic_light]\n{l}\n");
            }
            s.push('\n');
        }
        s
    }
}

/// A point well inside a polygon: its centre of area, or (where that falls outside) the
/// middle of its widest cut across.
fn middle_of(ring: &[DVec2]) -> DVec2 {
    let n = ring.len();
    let (mut a, mut c) = (0.0, DVec2::ZERO);
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let k = p.perp_dot(q);
        a += k;
        c += (p + q) * k;
    }
    let centre = if a.abs() > 1e-9 { c / (3.0 * a) } else { ring.iter().copied().sum::<DVec2>() / n.max(1) as f64 };
    if inside(ring, centre) {
        return centre;
    }
    // (a horizontal line through the vertices' mean height: the middle of its longest run inside)
    let y = ring.iter().map(|p| p.y).sum::<f64>() / n.max(1) as f64;
    let mut xs: Vec<f64> = (0..n).filter_map(|i| { let (p, q) = (ring[i], ring[(i + 1) % n]); ((p.y > y) != (q.y > y)).then(|| p.x + (q.x - p.x) * (y - p.y) / (q.y - p.y)) }).collect();
    xs.sort_by(|a, b| a.total_cmp(b));
    xs.chunks(2).filter(|w| w.len() == 2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).map(|w| DVec2::new((w[0] + w[1]) / 2.0, y)).unwrap_or(centre)
}

/// A tram's way through the junction: from arm `from`'s track at its end to arm `to`'s.
#[derive(Debug, Clone)]
pub struct TramWay {
    pub ctrl: [DVec2; 4],
    pub pts: Vec<DVec2>,
    pub from: usize,
    pub to: usize,
    /// One track used both ways.
    pub both: bool,
    pub blinker: i32,
    /// The rails' heights over the road's line at each end.
    pub z: (f64, f64),
}

/// A path's line as points about a metre apart.
fn seg_pts(s: &Seg) -> Vec<DVec2> {
    let n = (s.length.ceil() as usize).clamp(1, 200);
    (0..=n).map(|k| s.point(s.length * k as f64 / n as f64)).collect()
}

/// Whether two lines cross (not at a shared end: ways that leave or reach the same place).
fn crosses(a: &[DVec2], b: &[DVec2]) -> bool {
    let near = |p: DVec2, q: DVec2| (p - q).length() < 0.3;
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let ends = [a[0], a[a.len() - 1], b[0], b[b.len() - 1]];
    for u in a.windows(2) {
        for v in b.windows(2) {
            if let Some(p) = super::geom::seg_cross(u[0], u[1], v[0], v[1])
                && !ends.iter().any(|e| near(*e, p))
            {
                return true;
            }
        }
    }
    false
}

/// The nearest point to `p` on any of the footways `lines`, no further than `max`: (the
/// footway, the index of the point after it, the point).
fn nearest_on(lines: &[Option<Vec<DVec3>>], p: DVec2, max: f64) -> Option<(usize, usize, DVec3)> {
    let mut best: Option<(f64, usize, usize, DVec3)> = None;
    for (k, line) in lines.iter().enumerate() {
        let Some(pts) = line else { continue };
        for q in 1..pts.len() {
            let (a, b) = (pts[q - 1], pts[q]);
            let ab = (b - a).truncate();
            let f = if ab.length_squared() < 1e-12 { 0.0 } else { ((p - a.truncate()).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
            let at = a + (b - a) * f;
            let d = (at.truncate() - p).length();
            if d <= max && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, k, q, at));
            }
        }
    }
    best.map(|b| (b.1, b.2, b.3))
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
    if line.len() < 2 || total < 0.1 {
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
            (d.length() > 1e-3).then(|| PathRec { seg: Seg { start: w[0].truncate(), heading: roads::heading_of(d), length: d.length(), radius: 0.0 }, z0: w[0].z, z1: w[1].z, kind: 1, width: 1.5, direction: 2, blinker: 0, blocks: Vec::new(), light: None, link: None })
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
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
    pub(crate) fn check_joined(j: &Junction, plan: &Plan, paths: &[PathRec]) {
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
        // (a turn leaves the lane at the stop line)
        let gate = |j: &Junction, plan: &Plan, x: f64| { let p = j.arms[2].at(plan.arms[2].gate_t, x); p.extend(j.rise(p)) };
        let plan = j.plan();
        let paths = j.paths(&plan);
        let starts_at = |x: f64, blinker: i32| paths.iter().filter(|p| p.blinker == blinker && near(p.start(), gate(&j, &plan, x))).count();
        // from the south arm (heading 180): its kerb lane coming in lies at x = -5.25
        assert_eq!(starts_at(-5.25, 3), 1, "right turn from the kerb lane");
        assert_eq!(starts_at(-1.75, 3), 0);
        assert_eq!(starts_at(-1.75, 2), 1, "left turn from the middle lane");
        assert_eq!(starts_at(-5.25, 2), 0);
        // left-hand traffic the other way round
        j.left_hand = true;
        let plan = j.plan();
        let paths = j.paths(&plan);
        let starts_at = |x: f64, blinker: i32| paths.iter().filter(|p| p.blinker == blinker && near(p.start(), gate(&j, &plan, x))).count();
        // (the kerb lane is now the one nearer the arm's right: the left turn leaves from it)
        assert_eq!(starts_at(-1.75, 2), 1);
        assert_eq!(starts_at(-5.25, 3), 1);
        let text = Junction::path_lines(&paths);
        assert_eq!(text.matches("[path]").count(), paths.len());
    }
    fn cross4() -> Junction {
        let mut j = junction(&[0.0, 90.0, 180.0, 270.0]);
        for a in &mut j.arms {
            a.crosswalk = false;
        }
        j
    }

    /// The way through from arm `from` to arm `to` (counted round) and its paths.
    fn way(plan: &Plan, paths: &[PathRec], from: usize, to: usize) -> Vec<usize> {
        let l = plan.links.iter().position(|l| l.from.0 == from && l.to.0 == to).expect("the way");
        (0..paths.len()).filter(|k| paths[*k].link.map(|x| x.0) == Some(l)).collect()
    }

    #[test]
    fn the_main_road_goes_first_and_turning_across_gives_way() {
        let mut j = cross4();
        j.control = super::super::Control::Priority;
        j.major = vec![j.arms[0].id, j.arms[2].id];
        let plan = j.plan();
        let paths = j.paths(&plan);
        let blocks = |a: &[usize], b: &[usize]| a.iter().any(|k| paths[*k].blocks.contains(&b[0]));
        // north–south is the main road: straight on from the south (arm 2 to 0) and from the
        // east (arm 1 to 3) cross; the main road blocks the side road, not the other way
        let (main, side) = (way(&plan, &paths, 2, 0), way(&plan, &paths, 1, 3));
        assert!(blocks(&main, &side) && !blocks(&side, &main));
        // on the main road, the left turn from the north (to the east, arm 1) gives way to
        // straight on from the south
        let left = way(&plan, &paths, 0, 1);
        assert!(blocks(&main, &left) && !blocks(&left, &main));
        // nobody first: crossing ways block each other
        j.control = super::super::Control::Open;
        let paths = j.paths(&plan);
        let blocks = |a: &[usize], b: &[usize]| a.iter().any(|k| paths[*k].blocks.contains(&b[0]));
        assert!(blocks(&main, &side) && blocks(&side, &main));
        let text = Junction::path_lines(&paths);
        assert!(text.contains("[blockpath]"));
    }

    #[test]
    fn traffic_lights_run_their_stages_in_one_cycle() {
        let mut j = cross4();
        j.control = super::super::Control::Lights;
        let plan = j.plan();
        let stages = j.stages_now();
        assert_eq!(stages.len(), 2, "opposite arms together: {stages:?}");
        let phases = j.light_phases(&plan);
        assert_eq!(phases.len(), 4);
        let cycle: f64 = phases[0].iter().map(|p| p.1).sum();
        for (i, ph) in phases.iter().enumerate() {
            assert!((ph.iter().map(|p| p.1).sum::<f64>() - cycle).abs() < 1e-9, "light {i}: one cycle");
            let green: f64 = ph.iter().filter(|p| p.0 == 6).map(|p| p.1).sum();
            assert!((green - 20.0).abs() < 1e-9, "light {i}: green as long as its stage ({green})");
            assert!(ph.iter().any(|p| p.0 == 9) && ph.iter().any(|p| p.0 == 3));
        }
        // the arms green together never block each other straight on; a way waits at its arm's light
        let paths = j.paths(&plan);
        let ns = way(&plan, &paths, 0, 2);
        assert_eq!(paths[ns[0]].light, Some(0));
        let ew = way(&plan, &paths, 1, 3);
        assert!(!ns.iter().any(|k| paths[*k].blocks.contains(&ew[0])), "never green together: no blocking");
        assert!(j.light_lines(&plan).matches("[phase]").count() >= 16);
    }

    #[test]
    fn climbing_arms_bus_and_cycle_lanes_and_tram_tracks_still_join() {
        let mut j = junction(&[0.0, 95.0, 180.0, 265.0]);
        j.arms[0].grade = 0.05;
        j.arms[2].grade = -0.03;
        // a tram track each way down the north–south road
        for k in [0, 2] {
            j.arms[k].profile.lanes.push(Lane { x: -1.2, z: 0.1, width: 2.5, kind: 2, way: Way::In });
            j.arms[k].profile.lanes.push(Lane { x: 1.2, z: 0.1, width: 2.5, kind: 2, way: Way::Out });
        }
        // a cycle lane and a bus lane on the east arm
        let east = j.arms[1].id;
        let lanes = j.arms[1].own_lanes();
        let w = lanes[0].width;
        lanes.push(super::super::GateLane { id: 20, x: -3.5 - w, width: 1.8, way: Way::In, kind: super::super::LaneKind::Cycle, ..Default::default() });
        lanes[0].kind = super::super::LaneKind::Bus;
        let _ = east;
        let plan = j.plan();
        assert!(plan.problems.is_empty(), "{:?}", plan.problems);
        let paths = j.paths(&plan);
        check_joined(&j, &plan, &paths);
        assert!(!plan.links.iter().any(|l| plan.arms[l.from.0].gate[l.from.1].id == 20), "no car's way from the cycle lane");
        let tris = j.triangles(&plan);
        assert!(tris.iter().any(|t| t.stuff == super::super::mesh::Stuff::Tint(super::super::mesh::CYCLE_GREEN)));
        assert!(tris.iter().any(|t| t.stuff == super::super::mesh::Stuff::Tint(super::super::mesh::BUS_RED)));
        assert!(tris.iter().any(|t| t.stuff == super::super::mesh::Stuff::Rail));
        // the trams' ways: kind 2, from a track's end to another's, pieces joined
        let trams: Vec<&PathRec> = paths.iter().filter(|p| p.kind == 2).collect();
        assert!(!trams.is_empty());
        let ends: Vec<DVec3> = j.arms.iter().enumerate().flat_map(|(i, a)| a.profile.lanes.iter().filter(|l| l.kind == 2).map(move |l| (i, *l))).map(|(i, l)| j.lane_end(&plan, i, &l)).collect();
        for p in &trams {
            let s_ok = ends.iter().any(|e| near(*e, p.start())) || trams.iter().any(|q| near(q.end(), p.start()));
            let e_ok = ends.iter().any(|e| near(*e, p.end())) || trams.iter().any(|q| near(q.start(), p.end()));
            assert!(s_ok && e_ok, "a loose tram path {:?}", p.seg);
        }
        // the climbing arm's end is as high as its grade takes it, and the surface there with it
        let e = j.arms[0].at(plan.arms[0].reach, 0.0);
        assert!((j.rise(e) - 0.05 * plan.arms[0].reach).abs() < 0.01);
        let top = tris.iter().filter(|t| t.stuff == super::super::mesh::Stuff::Asphalt).flat_map(|t| t.p).filter(|p| (p.truncate() - j.arms[0].at(plan.arms[0].reach, plan.arms[0].mouth_kerb.0)).length() < 1e-6).map(|p| p.z).next().unwrap();
        assert!((top - j.rise(j.arms[0].at(plan.arms[0].reach, plan.arms[0].mouth_kerb.0))).abs() < 1e-9);
    }

    #[test]
    fn kerbs_come_down_where_a_crossing_meets_the_footway() {
        let mut j = junction(&[0.0, 90.0, 180.0, 270.0]);
        j.arms[0].length = Some(40.0);
        let plan = j.plan();
        let tris = j.triangles(&plan);
        let (c0, c1) = plan.arms[0].crosswalk.unwrap();
        // the kerb's top along the north arm's right side, by the crossing and well before it
        let kerb_top = |t: f64| -> f64 {
            let p = j.arms[0].at(t, plan.arms[0].gate_kerb.1);
            tris.iter().filter(|x| matches!(x.stuff, super::super::mesh::Stuff::Walk(_))).flat_map(|x| x.p).filter(|q| (q.truncate() - p).length() < 0.8).map(|q| q.z).fold(f64::NAN, f64::min)
        };
        assert!(kerb_top((c0 + c1) / 2.0) < 0.05, "lowered: {}", kerb_top((c0 + c1) / 2.0));
        assert!(kerb_top(c1 + 4.0) > 0.12, "full height away from it: {}", kerb_top(c1 + 4.0));
        j.dropped_kerbs = false;
        let tris = j.triangles(&plan);
        let p = j.arms[0].at((c0 + c1) / 2.0, plan.arms[0].gate_kerb.1);
        let low = tris.iter().filter(|x| matches!(x.stuff, super::super::mesh::Stuff::Walk(_))).flat_map(|x| x.p).filter(|q| (q.truncate() - p).length() < 0.8).map(|q| q.z).fold(f64::NAN, f64::min);
        assert!(low > 0.12);
    }
}
