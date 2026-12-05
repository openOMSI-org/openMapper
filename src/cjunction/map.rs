//! The complex junction on the map: the arms found from the roads that meet at a place (or
//! read back from a junction the creator made), and the junction built there in one undo
//! step: the roads cut back or carried on to the arms' ends, a short road on every arm that
//! has none, the junction object written and put down, the ground brought to it.

use glam::{DVec2, DVec3};
use omsi_geometry::SplineCurve;
use omsi_map::{MapObject, MapSpline};

use super::{Arm, Junction, Profile};
use crate::assets::Assets;
use crate::doc::{tile_of, tile_origin, Document, Sel, TileKey};
use crate::editor::{conform_disc, Editor};
use crate::i18n::tr;
use crate::install::Roots;
use crate::roads::{self, Seg};

/// The road on the map an arm joins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Link {
    /// A spline's end (`at_end`) or start lies at the arm's end.
    End { key: TileKey, id: i64, at_end: bool },
    /// A road running through: cut `at` metres along that spline, the part after the cut
    /// (`after`) or before it.
    Cut { key: TileKey, id: i64, at: f64, after: bool },
}

/// A junction being made, placed on the map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub junction: Junction,
    /// Its centre on the map, and the height of its roadway's surface there.
    pub centre: DVec2,
    pub z: f64,
    /// The road each arm joins (in the arms' order; None: a new road is laid).
    pub links: Vec<Option<Link>>,
    /// Objects the junction takes the place of (the junction being changed, an automatic one).
    pub replaces: Vec<(TileKey, i64)>,
}

/// How far from the place clicked road ends are taken as the junction's arms (m).
pub const GATHER: f64 = 30.0;
/// How long the road laid on an arm with none is (m).
pub const STUB: f64 = 20.0;
/// The piece that bends a road onto an arm's end needs at least this much room (m).
const CONNECT: f64 = 4.0;

/// A road type one can join a junction to.
pub fn is_road(m: &crate::assets::SplineModel) -> bool {
    m.joinable() && !m.is_track() && !m.is_ai_path()
}

/// The keys of the tiles within `r` of `p` the map has.
fn tiles_near(doc: &Document, p: DVec2, r: f64) -> Vec<TileKey> {
    let (lo, hi) = (tile_of(p - DVec2::splat(r)), tile_of(p + DVec2::splat(r)));
    let mut out = Vec::new();
    for x in lo.0..=hi.0 {
        for y in lo.1..=hi.1 {
            if doc.tiles.contains_key(&(x, y)) {
                out.push((x, y));
            }
        }
    }
    out
}

/// A spline end: where it is, its height, the heading out of the junction along the road,
/// and the end.
fn end_of(doc: &Document, k: TileKey, id: i64, at_end: bool) -> Option<(DVec3, f64)> {
    let s = doc.spline(k, id)?;
    let c = SplineCurve::from_map(s, tile_origin(k));
    Some(if at_end { (c.end_point(), roads::norm_deg(c.heading_at(s.length) + 180.0)) } else { (c.point_at(0.0), roads::norm_deg(c.heading_at(0.0))) })
}

/// The point nearest every line (point, heading) in the least-squares sense; None when they
/// are (nearly) parallel.
fn meeting_point(lines: &[(DVec2, f64)]) -> Option<DVec2> {
    let (mut a, mut b, mut c, mut d, mut e) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, h) in lines {
        let n = roads::right(*h);
        let w = n.dot(*p);
        a += n.x * n.x;
        b += n.x * n.y;
        c += n.y * n.y;
        d += n.x * w;
        e += n.y * w;
    }
    let det = a * c - b * b;
    (det.abs() > 1e-3 * lines.len() as f64).then(|| DVec2::new((d * c - b * e) / det, (a * e - b * d) / det))
}

/// The roadway's slope through the arms' ends (surface heights `pts` round `centre`):
/// least squares, no steeper than 10 %.
fn slope_through(centre: DVec2, pts: &[DVec3]) -> ([f64; 2], f64) {
    let n = pts.len() as f64;
    if pts.is_empty() {
        return ([0.0, 0.0], f64::NAN);
    }
    let (mx, my, mz) = (pts.iter().map(|p| p.x - centre.x).sum::<f64>() / n, pts.iter().map(|p| p.y - centre.y).sum::<f64>() / n, pts.iter().map(|p| p.z).sum::<f64>() / n);
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let (x, y, z) = (p.x - centre.x - mx, p.y - centre.y - my, p.z - mz);
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
        sxz += x * z;
        syz += y * z;
    }
    let det = sxx * syy - sxy * sxy;
    let (gx, gy) = if det.abs() > 1e-6 {
        ((sxz * syy - syz * sxy) / det, (syz * sxx - sxz * sxy) / det)
    } else if sxx + syy > 1e-6 {
        // (ends on one line: the slope along it, level across)
        let u = (pts[pts.len() - 1] - pts[0]).truncate().normalize_or_zero();
        let (mut stt, mut stz) = (0.0, 0.0);
        for p in pts {
            let t = (p.truncate() - centre - DVec2::new(mx, my)).dot(u);
            stt += t * t;
            stz += t * (p.z - mz);
        }
        let g = if stt > 1e-9 { stz / stt } else { 0.0 };
        (u.x * g, u.y * g)
    } else {
        (0.0, 0.0)
    };
    let len = (gx * gx + gy * gy).sqrt();
    let k = if len > 0.1 { 0.1 / len } else { 1.0 };
    let (gx, gy) = (gx * k, gy * k);
    ([gx, gy], mz - gx * mx - gy * my)
}

impl Draft {
    /// The junction a creator-made object holds, opened to be changed: its arms' roads found
    /// again where they end at the arms.
    pub fn open(doc: &Document, roots: &Roots, k: TileKey, id: i64) -> Option<Draft> {
        let o = doc.object(k, id)?;
        let sco = crate::editable::sco_path(roots, &o.file)?;
        let mut junction = Junction::read(&sco)?;
        junction.sort();
        let at = doc.object_world(k, o, true);
        let mut d = Draft { centre: at.truncate(), z: at.z, junction, replaces: vec![(k, id)], ..Default::default() };
        d.relink(doc);
        Some(d)
    }

    /// The roads whose ends lie on the arms' ends, found again.
    pub fn relink(&mut self, doc: &Document) {
        let plan = self.junction.plan();
        self.links = vec![None; self.junction.arms.len()];
        for (i, a) in self.junction.arms.iter().enumerate() {
            let Some(ap) = plan.arms.get(i) else { continue };
            let e = self.centre + a.at(ap.reach, 0.0);
            for k in tiles_near(doc, e, 5.0) {
                for s in &doc.tiles[&k].tile.splines {
                    for at_end in [false, true] {
                        let Some((p, out)) = end_of(doc, k, s.id, at_end) else { continue };
                        let free = if at_end { s.next_id == 0 } else { s.prev_id == 0 };
                        if free && (p.truncate() - e).length() < 0.3 && roads::signed_deg(out - a.heading).abs() < 5.0 {
                            self.links[i] = Some(Link::End { key: k, id: s.id, at_end });
                        }
                    }
                }
            }
        }
    }

    /// A junction where the roads meet near `at`: the free road ends within [`GATHER`] m that
    /// run toward it, a road running past it cut in two, an openMapper junction there taken
    /// over (one the creator made is opened as it was). With no roads there, four arms of
    /// `road`.
    pub fn gather(doc: &Document, roots: Option<&Roots>, assets: &mut Assets, at: DVec2, road: Option<&str>) -> Draft {
        // a junction already there
        let mut replaces = Vec::new();
        let mut centre = None;
        for k in tiles_near(doc, at, 40.0) {
            for o in &doc.tiles[&k].tile.objects {
                let p = doc.object_world(k, o, true);
                if (p.truncate() - at).length() > 25.0 {
                    continue;
                }
                let lower = o.file.to_lowercase();
                if !lower.contains("\\openmapper\\") {
                    continue;
                }
                if let Some(d) = roots.filter(|_| super::is_creator_object(&lower)).and_then(|roots| Draft::open(doc, roots, k, o.id)) {
                    return d;
                }
                let stem = lower.rsplit('\\').next().unwrap_or("");
                if stem.starts_with("junction_") && centre.map(|(_, d): (DVec2, f64)| (p.truncate() - at).length() < d).unwrap_or(true) {
                    replaces = vec![(k, o.id)];
                    centre = Some((p.truncate(), (p.truncate() - at).length()));
                }
            }
        }
        let look = centre.map(|c| c.0).unwrap_or(at);
        // the road ends that run toward the place
        let mut found: Vec<(Link, DVec3, f64, String, bool)> = Vec::new();
        for k in tiles_near(doc, look, GATHER + 10.0) {
            for s in &doc.tiles[&k].tile.splines {
                for at_end in [false, true] {
                    let free = if at_end { s.next_id == 0 } else { s.prev_id == 0 };
                    let Some((p, out)) = end_of(doc, k, s.id, at_end).filter(|_| free) else { continue };
                    let v = p.truncate() - look;
                    if v.length() > GATHER || (v.length() > 1.0 && v.dot(roads::dir(out)) < 0.3 * v.length()) {
                        continue;
                    }
                    found.push((Link::End { key: k, id: s.id, at_end }, p, out, s.file.clone(), s.mirror));
                }
            }
        }
        // a road running past the place clicked (no end there): cut in two
        if found.is_empty() && centre.is_none() {
            let mut best: Option<(f64, TileKey, i64, f64)> = None;
            for k in tiles_near(doc, at, 30.0) {
                for s in &doc.tiles[&k].tile.splines {
                    let c = SplineCurve::from_map(s, tile_origin(k));
                    let n = (s.length / 0.5).ceil().max(2.0) as usize;
                    for q in 0..=n {
                        let d = s.length * q as f64 / n as f64;
                        let dist = (c.point_at(d).truncate() - at).length();
                        if dist < 6.0 && best.map(|b| dist < b.0).unwrap_or(true) {
                            best = Some((dist, k, s.id, d));
                        }
                    }
                }
            }
            if let Some((_, k, id, d)) = best {
                let s = doc.spline(k, id).unwrap();
                if assets.spline_wait(&s.file, 2000).map(|m| is_road(&m)).unwrap_or(false) {
                    let c = SplineCurve::from_map(s, tile_origin(k));
                    let p = c.point_at(d);
                    let h = c.heading_at(d);
                    found.push((Link::Cut { key: k, id, at: d, after: false }, p, roads::norm_deg(h + 180.0), s.file.clone(), s.mirror));
                    found.push((Link::Cut { key: k, id, at: d, after: true }, p, h, s.file.clone(), s.mirror));
                }
            }
        }
        // (only roads: not tracks, paths, fences)
        found.retain(|f| assets.spline_wait(&f.3, 2000).map(|m| is_road(&m)).unwrap_or(false));
        // (two ends facing the same way at the same place are one arm)
        let mut arms_found: Vec<(Link, DVec3, f64, String, bool)> = Vec::new();
        for f in found {
            if !arms_found.iter().any(|g| (g.1 - f.1).truncate().length() < 1.0 && roads::signed_deg(g.2 - f.2).abs() < 10.0) {
                arms_found.push(f);
            }
        }
        let centre = centre.map(|c| c.0).or_else(|| {
            let lines: Vec<(DVec2, f64)> = arms_found.iter().map(|f| (f.1.truncate(), f.2)).collect();
            let through = arms_found.iter().any(|f| matches!(f.0, Link::Cut { .. }));
            if through {
                return arms_found.first().map(|f| f.1.truncate());
            }
            meeting_point(&lines).filter(|p| (*p - at).length() < GATHER)
        });
        let centre = centre.unwrap_or(at);
        let mut d = Draft { centre, replaces, ..Default::default() };
        d.junction.left_hand = doc.global.left_hand_traffic;
        let mut surface = Vec::new();
        for (link, p, out, file, mirror) in arms_found {
            let Some(m) = assets.spline_wait(&file, 2000) else { continue };
            let inward = match link {
                Link::End { at_end, .. } => at_end,
                Link::Cut { after, .. } => !after,
            };
            let profile = Profile::read(&m, inward, mirror);
            let v = p.truncate() - centre;
            let along = v.dot(roads::dir(out));
            let through = matches!(link, Link::Cut { .. });
            surface.push(p.truncate().extend(p.z + profile.road_z));
            d.junction.arms.push(Arm { heading: out, shift: v.dot(roads::right(out)), length: (!through).then_some(along), road: file, profile, ..Default::default() });
            d.links.push(Some(link));
        }
        if d.junction.arms.is_empty() {
            // nothing there: a crossing of the road type being built with
            let road = road.map(str::to_string).unwrap_or_default();
            let profile = assets.spline_wait(&road, 2000).map(|m| Profile::read(&m, false, false)).unwrap_or_default();
            d.junction = Junction { left_hand: doc.global.left_hand_traffic, ..Junction::even(4, 0.0, &road, &profile) };
            d.links = vec![None; 4];
        }
        d.sort();
        let (slope, z0) = slope_through(centre, &surface);
        d.junction.slope = slope;
        d.z = if z0.is_finite() { z0 } else { doc.ground(centre) + d.junction.arms.first().map(|a| a.profile.road_z).unwrap_or(0.1) };
        d
    }

    /// A junction drawn in the editor put down at `at`: each arm joins the free road end that
    /// lies near its end and runs its way (taking that road's way out, place and type, so they
    /// meet), an openMapper junction there is taken the place of, and the roadway's height and
    /// slope come from the roads joined (else the ground). Gives back how many roads it joined.
    pub fn attach(&mut self, doc: &Document, assets: &mut Assets, at: DVec2) -> usize {
        self.centre = at;
        self.links = vec![None; self.junction.arms.len()];
        self.replaces.clear();
        for k in tiles_near(doc, at, 30.0) {
            for o in &doc.tiles[&k].tile.objects {
                let p = doc.object_world(k, o, true);
                let lower = o.file.to_lowercase();
                let stem = lower.rsplit('\\').next().unwrap_or("");
                if (p.truncate() - at).length() < 15.0 && lower.contains("\\openmapper\\") && (stem.starts_with("junction_") || super::is_creator_object(&lower)) {
                    self.replaces.push((k, o.id));
                }
            }
        }
        let plan = self.junction.plan();
        let mut taken: Vec<(TileKey, i64, bool)> = Vec::new();
        let mut surface = Vec::new();
        for i in 0..self.junction.arms.len() {
            // (a free road end on the arm's line, running its way: from the centre out to a
            // little past the arm's end)
            let (heading, shift, reach) = {
                let a = &self.junction.arms[i];
                (a.heading, a.shift, plan.arms.get(i).map(|p| p.reach).unwrap_or(10.0))
            };
            let mut best: Option<(f64, TileKey, i64, bool, DVec3, f64)> = None;
            for k in tiles_near(doc, at + roads::dir(heading) * (reach / 2.0), reach / 2.0 + 20.0) {
                for s in &doc.tiles[&k].tile.splines {
                    for at_end in [false, true] {
                        let free = if at_end { s.next_id == 0 } else { s.prev_id == 0 };
                        let Some((p, out)) = end_of(doc, k, s.id, at_end).filter(|_| free) else { continue };
                        let v = p.truncate() - at;
                        let (t, side) = (v.dot(roads::dir(heading)), v.dot(roads::right(heading)) - shift);
                        if t < 2.0 || t > reach + 15.0 || side.abs() > 8.0 || roads::signed_deg(out - heading).abs() > 35.0 || taken.contains(&(k, s.id, at_end)) {
                            continue;
                        }
                        let score = side.abs() + 0.1 * (t - reach).abs();
                        if best.as_ref().map(|b| score < b.0).unwrap_or(true) {
                            best = Some((score, k, s.id, at_end, p, out));
                        }
                    }
                }
            }
            let Some((_, k, id, at_end, p, out)) = best else { continue };
            let Some(s) = doc.spline(k, id) else { continue };
            let Some(m) = assets.spline_wait(&s.file, 2000).filter(|m| is_road(m)) else { continue };
            taken.push((k, id, at_end));
            let profile = Profile::read(&m, at_end, s.mirror);
            let v = p.truncate() - at;
            surface.push(p.truncate().extend(p.z + profile.road_z));
            let a = &mut self.junction.arms[i];
            a.heading = out;
            a.shift = v.dot(roads::right(out));
            a.length = Some(v.dot(roads::dir(out)));
            if !a.road.eq_ignore_ascii_case(&s.file) {
                a.road = s.file.clone();
                // (lanes laid out for another road go back to this one's)
                if a.profile.lanes != profile.lanes {
                    a.lanes.clear();
                }
            }
            a.profile = profile;
            self.links[i] = Some(Link::End { key: k, id, at_end });
        }
        let joined = surface.len();
        let (slope, z0) = slope_through(at, &surface);
        self.junction.slope = if joined >= 2 { slope } else { [0.0, 0.0] };
        self.z = if z0.is_finite() && joined > 0 { if joined >= 2 { z0 } else { surface[0].z } } else { doc.ground(at) + self.junction.arms.first().map(|a| a.profile.road_z).unwrap_or(0.1) };
        self.junction.left_hand = doc.global.left_hand_traffic;
        self.sort();
        joined
    }

    /// The arms put in order round (their links with them); gives back where each one went.
    pub fn sort(&mut self) -> Vec<usize> {
        self.links.resize(self.junction.arms.len(), None);
        let slots = self.junction.sort();
        let mut links = vec![None; slots.len()];
        for (old, new) in slots.iter().enumerate() {
            links[*new] = self.links[old];
        }
        self.links = links;
        slots
    }

    /// An arm added halfway round the widest gap, of the road type of its neighbour.
    pub fn add_arm(&mut self) -> usize {
        let n = self.junction.arms.len();
        let (heading, like) = if n == 0 {
            (0.0, Arm::default())
        } else {
            let gaps: Vec<(f64, usize)> = (0..n).map(|i| (roads::norm_deg(self.junction.arms[(i + 1) % n].heading - self.junction.arms[i].heading), i)).map(|(g, i)| (if g == 0.0 { 360.0 } else { g }, i)).collect();
            let (g, i) = gaps.into_iter().fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
            (roads::norm_deg(self.junction.arms[i].heading + g / 2.0), self.junction.arms[i].clone())
        };
        self.junction.arms.push(Arm { id: 0, heading, shift: 0.0, length: None, corner_free: None, slip: None, ..like });
        self.links.push(None);
        self.sort();
        self.junction.arms.iter().position(|a| a.heading == heading).unwrap_or(0)
    }

    pub fn remove_arm(&mut self, i: usize) {
        if i < self.junction.arms.len() {
            self.junction.arms.remove(i);
            self.links.remove(i);
        }
    }

    /// The arms' ends on the map (the roads' lines there).
    pub fn ends(&self) -> Vec<DVec3> {
        let plan = self.junction.plan();
        self.junction.arms.iter().zip(&plan.arms).map(|(a, p)| { let e = a.at(p.reach, 0.0); (self.centre + e).extend(self.z + self.junction.rise(e) - a.profile.road_z) }).collect()
    }
}

/// Lay `segs` of road type `file`, heights straight from `z0` to `z1`, linked one to the next:
/// gives the splines made in order. None (and nothing laid) when a tile is not there.
fn lay(doc: &mut Document, file: &str, segs: &[Seg], z0: f64, z1: f64) -> Option<Vec<(TileKey, i64)>> {
    if segs.iter().any(|s| !doc.tiles.contains_key(&tile_of(s.start))) {
        return None;
    }
    let total: f64 = segs.iter().map(|s| s.length).sum::<f64>().max(0.01);
    let grad = (z1 - z0) / total * 100.0;
    let ids: Vec<i64> = segs.iter().map(|_| doc.new_id()).collect();
    let mut made = Vec::new();
    let mut acc = 0.0;
    for (i, s) in segs.iter().enumerate() {
        let k = tile_of(s.start);
        let org = tile_origin(k);
        let t = doc.tiles.get_mut(&k)?;
        t.tile.splines.push(MapSpline {
            file: file.to_string(),
            id: ids[i],
            prev_id: if i > 0 { ids[i - 1] } else { 0 },
            next_id: ids.get(i + 1).copied().unwrap_or(0),
            pos: [s.start.x - org.x, s.start.y - org.y, z0 + (z1 - z0) * acc / total],
            heading: roads::norm_deg(s.heading),
            length: s.length,
            radius: s.radius,
            grad_start: grad,
            grad_end: grad,
            ..Default::default()
        });
        t.touch_content();
        acc += s.length;
        made.push((k, ids[i]));
    }
    Some(made)
}

/// Link spline `a`'s end (or start) to `b`.
fn link(doc: &mut Document, a: (TileKey, i64), at_end: bool, b: i64) {
    if let Some(t) = doc.tiles.get_mut(&a.0) {
        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == a.1) {
            if at_end { s.next_id = b } else { s.prev_id = b }
        }
        t.touch_content();
    }
}

/// Bring a road's end to an arm's end `to` (the road's line height `z` there), arriving with
/// heading `into`: a straight end piece is made longer or shorter; otherwise the road is cut
/// back and a smooth piece of its own type laid onto the arm.
fn snap_end(doc: &mut Document, end: (TileKey, i64, bool), to: DVec2, z: f64, into: f64) -> Result<(), String> {
    let too_short = || tr("A road is too short to reach its arm: make the arm longer or the corner smaller", "Дорога слишком коротка, чтобы дойти до своего въезда: удлините въезд или уменьшите угол").to_string();
    let (k, id, at_end) = end;
    let (p, out) = end_of(doc, k, id, at_end).ok_or_else(too_short)?;
    let s = doc.spline(k, id).ok_or_else(too_short)?.clone();
    let h_in = roads::norm_deg(out + 180.0);
    let lateral = (p.truncate() - to).dot(roads::right(into));
    let along = (to - p.truncate()).dot(roads::dir(into));
    let turned = roads::signed_deg(h_in - into).abs();
    if (p.truncate() - to).length() < 0.02 && turned < 0.3 && (p.z - z).abs() < 0.02 {
        return Ok(());
    }
    // a straight end piece in line with the arm: longer or shorter
    let grad_even = (s.grad_start - s.grad_end).abs() < 1e-6 && s.delta_h.is_none();
    if s.radius == 0.0 && grad_even && lateral.abs() < 0.03 && turned < 0.3 && s.length + along > 1.0 {
        let new_len = s.length + along;
        let g = s.grad_start / 100.0;
        let end_z = if at_end { s.pos[2] + g * new_len } else { s.pos[2] - g * along };
        if (end_z - z).abs() < 0.03 {
            let t = doc.tiles.get_mut(&k).ok_or_else(too_short)?;
            let sp = t.tile.splines.iter_mut().find(|q| q.id == id).ok_or_else(too_short)?;
            if !at_end {
                // (its start moves back along it)
                let start = DVec2::new(sp.pos[0], sp.pos[1]) - roads::dir(sp.heading) * along;
                sp.pos = [start.x, start.y, end_z];
            }
            sp.length = new_len;
            t.touch_content();
            return Ok(());
        }
    }
    // cut back far enough for a smooth piece, then the piece onto the arm
    let back = (-along).max(0.0) + CONNECT;
    if crate::editor::reach_along(doc, k, id, at_end) < back + 1.0 {
        return Err(too_short());
    }
    let cut = doc.trim(k, id, at_end, back).ok_or_else(too_short)?;
    let (q, out_q) = end_of(doc, cut.0, cut.1, cut.2).ok_or_else(too_short)?;
    let file = doc.spline(cut.0, cut.1).map(|s| s.file.clone()).unwrap_or_default();
    let h_q = roads::norm_deg(out_q + 180.0);
    let segs = roads::biarc(q.truncate(), h_q, to, into).or_else(|| roads::straight(q.truncate(), to).map(|s| vec![s])).ok_or_else(too_short)?;
    if cut.2 {
        // the road runs into the junction: the piece runs on from its end
        let made = lay(doc, &file, &segs, q.z, z).ok_or_else(too_short)?;
        link(doc, (cut.0, cut.1), true, made[0].1);
        link(doc, made[0], false, cut.1);
    } else {
        // it runs out of the junction: the piece runs from the arm to its start
        let rev: Vec<Seg> = segs.iter().rev().map(roads::reverse).collect();
        let made = lay(doc, &file, &rev, z, q.z).ok_or_else(too_short)?;
        let last = *made.last().unwrap();
        link(doc, (cut.0, cut.1), false, last.1);
        link(doc, last, true, cut.1);
    }
    Ok(())
}

/// The name the object of a junction is written under: the same junction, the same files.
fn object_rel(doc: &Document, j: &Junction, asphalt: Option<&std::path::Path>) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(j).unwrap_or_default().hash(&mut h);
    asphalt.map(|p| p.display().to_string()).hash(&mut h);
    let name = format!("cj_{:012x}", h.finish() & 0xffff_ffff_ffff);
    let map = crate::editable::safe_name(&doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "map".into()));
    format!("Sceneryobjects\\openMapper\\{map}\\{name}\\{name}.sco")
}

/// Write the junction's object (its mesh, paths, helpers, and what it was made from beside
/// it). Gives its path relative to the content folder.
pub fn write_object(roots: &Roots, doc: &Document, j: &Junction, asphalt: Option<&std::path::Path>) -> anyhow::Result<String> {
    let rel = object_rel(doc, j, asphalt);
    let sco = omsi_cfg::resolve_path(&roots.content, &rel);
    if sco.is_file() && Junction::spec_path(&sco).is_file() {
        return Ok(rel);
    }
    write_at(roots, &rel, j, asphalt)?;
    Ok(rel)
}

/// The folder saved junctions are kept in, under the content folder.
pub const SAVED: &str = "Sceneryobjects\\openMapper\\Junctions";

/// Where a junction saved under `name` is kept (`Sceneryobjects\openMapper\Junctions\<name>\<name>.sco`).
pub fn asset_rel(name: &str) -> String {
    let mut n = crate::editable::safe_name(name);
    // (the old editor's custom junctions are `cj_…`: a saved one is never taken for one)
    if n.to_lowercase().starts_with("cj_") {
        n = format!("j_{n}");
    }
    format!("{SAVED}\\{n}\\{n}.sco")
}

/// The junctions saved so far: (name, path relative to the content folder), by name.
pub fn saved(roots: &Roots) -> Vec<(String, String)> {
    let dir = omsi_cfg::resolve_path(&roots.content, SAVED);
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    let sco = e.path().join(format!("{n}.sco"));
                    Junction::spec_path(&sco).is_file().then(|| {
                        let name = Junction::read(&sco).map(|j| j.name).filter(|x| !x.is_empty()).unwrap_or_else(|| n.clone());
                        (name, format!("{SAVED}\\{n}\\{n}.sco"))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|a| a.0.to_lowercase());
    out
}

/// Save the junction as an object of its own, under its name: one `.sco` with its mesh, its
/// textures beside it, every path, light and spline helper, and what it was made from (so it
/// opens in the editor again). Every copy placed on a map takes the file as it is saved.
/// Gives its path relative to the content folder.
pub fn save_asset(roots: &Roots, j: &Junction, asphalt: Option<&std::path::Path>) -> anyhow::Result<String> {
    anyhow::ensure!(!j.name.trim().is_empty(), "{}", tr("Give the junction a name first", "Сначала дайте перекрёстку имя"));
    let rel = asset_rel(&j.name);
    write_at(roots, &rel, j, asphalt)?;
    Ok(rel)
}

/// The picture of the roadway: the junction's own, else the one given.
fn asphalt_of(roots: &Roots, j: &Junction, asphalt: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    match &j.asphalt {
        Some(f) if std::path::Path::new(f).is_absolute() => Some(std::path::PathBuf::from(f)),
        Some(f) => Some(roots.resolve(f)),
        None => asphalt.map(std::path::Path::to_path_buf),
    }
}

fn write_at(roots: &Roots, rel: &str, j: &Junction, asphalt: Option<&std::path::Path>) -> anyhow::Result<()> {
    let plan = j.plan();
    anyhow::ensure!(super::geom::triangulate(&plan.roadway).is_some(), "{}", plan.problems.first().cloned().unwrap_or_else(|| tr("the junction's shape does not close", "форма перекрёстка не замыкается").to_string()));
    let (dir, _) = crate::editable::folder_of(roots, rel);
    let sco = omsi_cfg::resolve_path(&roots.content, rel);
    let tris = j.triangles(&plan);
    let asphalt = asphalt_of(roots, j, asphalt);
    let (model, files) = super::mesh::model(&tris, asphalt.as_deref());
    std::fs::create_dir_all(dir.join("texture"))?;
    for (src, name) in &files {
        let to = dir.join("texture").join(name);
        let src = if src.is_absolute() { src.clone() } else { roots.resolve(&src.to_string_lossy()) };
        if src != to {
            std::fs::copy(&src, &to)?;
            // (its settings and surface go with it)
            for ext in ["cfg", "surf"] {
                let side = std::path::PathBuf::from(format!("{}.{ext}", src.display()));
                if side.is_file() {
                    let _ = std::fs::copy(&side, dir.join("texture").join(format!("{name}.{ext}")));
                }
            }
        }
    }
    let mut extra = j.helper_lines(&plan);
    extra.push_str(&Junction::path_lines(&j.paths(&plan)));
    extra.push_str(&j.light_lines(&plan));
    let name = if j.name.trim().is_empty() { format!("{} ({})", tr("Junction", "Перекрёсток"), j.arms.len()) } else { j.name.clone() };
    let src = crate::editable::Source { name, model, abs_height: true, extra, ..Default::default() };
    crate::editable::save(roots, rel, &src)?;
    crate::doc::safe::write_atomic(&Junction::spec_path(&sco), serde_json::to_string_pretty(j)?.as_bytes())?;
    Ok(())
}

impl Editor {
    /// The junction built on the map from the draft, in one undo step: the roads brought to
    /// its arms, short roads on arms with none, its object put down and selected.
    pub fn build_complex_junction(&mut self, roots: &Roots, draft: &Draft) -> Result<(TileKey, i64), String> {
        let follow = self.follow_ground;
        let asphalt = self.asphalt.clone();
        let Some(doc) = self.doc.as_mut() else { return Err(tr("Open a map first", "Сначала откройте карту").to_string()) };
        let mut d = draft.clone();
        d.sort();
        let plan = d.junction.plan();
        if d.junction.arms.iter().any(|a| a.road.is_empty()) {
            return Err(tr("Every arm needs a road type", "Каждому въезду нужен тип дороги").to_string());
        }
        if let Some(p) = plan.problems.iter().find(|_| super::geom::triangulate(&plan.roadway).is_none() || d.junction.arms.len() < 2) {
            return Err(p.clone());
        }
        let reach = plan.arms.iter().map(|a| a.reach).fold(0.0, f64::max) + 2.0 * STUB;
        self.history.begin(tr("Complex junction", "Сложный перекрёсток"));
        for k in tiles_near(doc, d.centre, reach + 80.0) {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        let res = (|| -> Result<(TileKey, i64), String> {
            for (k, id) in &d.replaces {
                doc.delete_object(*k, *id);
            }
            // roads running through: cut, each side its own arm
            type Sides = (Option<(TileKey, i64, bool)>, Option<(TileKey, i64, bool)>);
            let mut cuts: Vec<((TileKey, i64, u64), Sides)> = Vec::new();
            for l in d.links.iter_mut() {
                if let Some(Link::Cut { key, id, at, after }) = *l {
                    let tag = (key, id, at.to_bits());
                    let sides = match cuts.iter().find(|c| c.0 == tag) {
                        Some(c) => c.1,
                        None => {
                            let s = doc.cut_at(key, id, at);
                            cuts.push((tag, s));
                            s
                        }
                    };
                    // (the two sides are roads of their own now: the joint between them goes)
                    if let (Some(p), Some(q)) = sides {
                        link(doc, (p.0, p.1), p.2, 0);
                        link(doc, (q.0, q.1), q.2, 0);
                    }
                    let side = if after { sides.1 } else { sides.0 };
                    *l = side.map(|(key, id, at_end)| Link::End { key, id, at_end });
                }
            }
            let j = &d.junction;
            for (i, a) in j.arms.iter().enumerate() {
                let e = a.at(plan.arms[i].reach, 0.0);
                let line_z = d.z + j.rise(e) - a.profile.road_z;
                let to = d.centre + e;
                match d.links[i] {
                    Some(Link::End { key, id, at_end }) => snap_end(doc, (key, id, at_end), to, line_z, roads::norm_deg(a.heading + 180.0))?,
                    _ => {
                        // a short road of its own, on with the junction's slope
                        let seg = Seg { start: to, heading: a.heading, length: STUB, radius: 0.0 };
                        let rise = j.slope[0] * a.dir().x + j.slope[1] * a.dir().y;
                        lay(doc, &a.road, &[seg], line_z, line_z + rise * STUB).ok_or_else(|| tr("The junction reaches past the map: add tiles there first", "Перекрёсток выходит за карту: сначала добавьте тайлы").to_string())?;
                    }
                }
            }
            let rel = write_object(roots, doc, j, asphalt.as_deref()).map_err(|e| e.to_string())?;
            let k = tile_of(d.centre);
            let org = tile_origin(k);
            let id = doc.new_id();
            let t = doc.tiles.get_mut(&k).ok_or_else(|| tr("The junction reaches past the map: add tiles there first", "Перекрёсток выходит за карту: сначала добавьте тайлы").to_string())?;
            t.tile.objects.push(MapObject { file: rel, id, pos: [d.centre.x - org.x, d.centre.y - org.y, d.z], rot: [0.0, 0.0, 0.0], ..Default::default() });
            t.touch_content();
            if follow {
                let ends: Vec<DVec3> = d.ends();
                let r = plan.arms.iter().map(|a| a.reach).fold(0.0, f64::max) + j.arms.iter().map(|a| a.profile.walk_left.max(a.profile.walk_right)).fold(0.0, f64::max) + 1.0;
                conform_disc(doc, d.centre.extend(d.z - j.arms.first().map(|a| a.profile.road_z).unwrap_or(0.1)), r, &ends);
            }
            Ok((k, id))
        })();
        match res {
            Ok((k, id)) => {
                self.history.commit();
                self.set_selection(vec![Sel::Object(k, id)]);
                crate::hot::own_change();
                Ok((k, id))
            }
            Err(e) => {
                if let Some(doc) = self.doc.as_mut() {
                    self.history.rollback(doc);
                }
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_meet_where_they_cross_and_a_slope_is_found_through_heights() {
        let p = meeting_point(&[(DVec2::new(0.0, 10.0), 180.0), (DVec2::new(10.0, 0.0), 270.0), (DVec2::new(-10.0, 0.0), 90.0)]).unwrap();
        assert!(p.length() < 1e-9, "{p:?}");
        assert!(meeting_point(&[(DVec2::new(0.0, 10.0), 0.0), (DVec2::new(3.0, 10.0), 180.0)]).is_none());
        // a plane rising 3 % east and 1 % north through four ends
        let c = DVec2::new(100.0, 200.0);
        let pts: Vec<DVec3> = [(10.0, 0.0), (0.0, 12.0), (-9.0, 0.0), (0.0, -11.0)].iter().map(|(x, y)| DVec3::new(c.x + x, c.y + y, 50.0 + 0.03 * x + 0.01 * y)).collect();
        let (g, z0) = slope_through(c, &pts);
        assert!((g[0] - 0.03).abs() < 1e-9 && (g[1] - 0.01).abs() < 1e-9 && (z0 - 50.0).abs() < 1e-9, "{g:?} {z0}");
        // too steep: held at 10 %
        let steep: Vec<DVec3> = pts.iter().map(|p| DVec3::new(p.x, p.y, (p.x - c.x) * 0.5)).collect();
        let (g, _) = slope_through(c, &steep);
        assert!(((g[0] * g[0] + g[1] * g[1]).sqrt() - 0.1).abs() < 1e-9);
        assert_eq!(slope_through(c, &[]).0, [0.0, 0.0]);
    }

    /// A road type written into a content folder of its own, and the map's tiles there.
    fn fixture(tag: &str) -> (Assets, Roots, String, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("om-cj-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tex = dir.join("asph.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([80, 80, 80, 255])).save(&tex).unwrap();
        let side = dir.join("side.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([150, 150, 150, 255])).save(&side).unwrap();
        let content = dir.join("content");
        let rel = crate::road_maker::RoadSpec { name: "Street".into(), roadway_tex: tex, footway_tex: side, ..Default::default() }.write(&content).unwrap();
        let mut assets = Assets::new(dir.join("omsi"), content.clone());
        assert!(assets.spline_wait(&rel, 5000).is_some());
        (assets, Roots { omsi: dir.join("omsi"), content }, rel, dir)
    }

    fn road(doc: &mut Document, file: &str, id: i64, from: DVec2, to: DVec2) {
        let s = roads::straight(from, to).unwrap();
        let k = tile_of(from);
        let org = tile_origin(k);
        doc.tiles.get_mut(&k).unwrap().tile.splines.push(MapSpline { file: file.into(), id, pos: [from.x - org.x, from.y - org.y, 0.0], heading: s.heading, length: s.length, ..Default::default() });
    }

    #[test]
    fn roads_meeting_at_a_place_become_a_junction_that_opens_again_and_undoes_in_one_step() {
        let (mut assets, roots, rel, dir) = fixture("build");
        let mut doc = crate::selection::tests::flat_map(1);
        doc.dir = roots.content.join("maps").join("CJ");
        let c = DVec2::new(150.0, 150.0);
        // three roads ending a few metres short of the place, at uneven angles: one runs in
        // (its end there), two run out (their starts there)
        road(&mut doc, &rel, 1, c + roads::dir(200.0) * 70.0, c + roads::dir(200.0) * 6.0);
        road(&mut doc, &rel, 2, c + roads::dir(80.0) * 5.0, c + roads::dir(80.0) * 80.0);
        road(&mut doc, &rel, 3, c + roads::dir(315.0) * 8.0, c + roads::dir(315.0) * 90.0);
        let mut ed = Editor::default();
        ed.content_dir = Some(roots.content.clone());
        ed.open(doc);
        let d = Draft::gather(ed.doc.as_ref().unwrap(), Some(&roots), &mut assets, c + DVec2::new(2.0, -1.0), None);
        assert_eq!(d.junction.arms.len(), 3);
        assert!(d.links.iter().all(|l| l.is_some()));
        assert!((d.centre - c).length() < 1e-6, "the roads' lines meet at the place: {:?}", d.centre);
        let hs: Vec<f64> = d.junction.arms.iter().map(|a| a.heading).collect();
        for (h, want) in hs.iter().zip([80.0, 200.0, 315.0]) {
            assert!((h - want).abs() < 1e-6, "{hs:?}");
        }
        let splines_before: usize = ed.doc.as_ref().unwrap().tiles.values().map(|t| t.tile.splines.len()).sum();
        let (k, id) = ed.build_complex_junction(&roots, &d).unwrap();
        let doc = ed.doc.as_ref().unwrap();
        let o = doc.object(k, id).expect("the junction object");
        let sco = omsi_cfg::resolve_path(&roots.content, &o.file);
        let text = std::fs::read_to_string(&sco).unwrap();
        assert_eq!(text.matches("[splinehelper]").count(), 3);
        assert!(text.matches("[path]").count() > 10);
        assert!(Junction::spec_path(&sco).is_file());
        // every road's end now lies on its arm's end, facing it
        let plan = d.junction.plan();
        for (i, a) in d.junction.arms.iter().enumerate() {
            let e = c + a.at(plan.arms[i].reach, 0.0);
            let hit = doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().map(move |s| (*k, s.id))).any(|(k, id)| {
                [false, true].iter().any(|&at_end| end_of(doc, k, id, at_end).map(|(p, out)| (p.truncate() - e).length() < 0.02 && roads::signed_deg(out - a.heading).abs() < 0.5).unwrap_or(false))
            });
            assert!(hit, "arm {i} at {e:?} has its road");
        }
        // opened again: the same arms, each joined to its road
        let again = Draft::open(doc, &roots, k, id).unwrap();
        assert_eq!(again.junction.arms.len(), d.junction.arms.len());
        for (x, y) in again.junction.arms.iter().zip(&d.junction.arms) {
            assert!((x.heading - y.heading).abs() < 1e-9 && x.road == y.road && x.corner == y.corner);
        }
        assert!(again.links.iter().all(|l| l.is_some()), "{:?}", again.links);
        // and built again over itself: still one junction
        let (k2, id2) = ed.build_complex_junction(&roots, &again).unwrap();
        let objects: usize = ed.doc.as_ref().unwrap().tiles.values().map(|t| t.tile.objects.len()).sum();
        assert_eq!(objects, 1);
        assert!(ed.doc.as_ref().unwrap().object(k2, id2).is_some());
        // one undo step each
        ed.undo();
        ed.undo();
        let doc = ed.doc.as_ref().unwrap();
        assert_eq!(doc.tiles.values().map(|t| t.tile.objects.len()).sum::<usize>(), 0);
        assert_eq!(doc.tiles.values().map(|t| t.tile.splines.len()).sum::<usize>(), splines_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_junction_gets_a_road_on_every_arm_and_a_road_running_past_is_cut() {
        let (mut assets, roots, rel, dir) = fixture("new");
        let mut doc = crate::selection::tests::flat_map(1);
        doc.dir = roots.content.join("maps").join("CJ2");
        road(&mut doc, &rel, 1, DVec2::new(20.0, 150.0), DVec2::new(280.0, 150.0));
        // (a custom junction of the old editor stood near: an object like any other, left alone)
        let old = "Sceneryobjects\\openMapper\\Junctions\\cj_Old\\cj_Old.sco";
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(MapObject { file: old.into(), id: 50, pos: [160.0, 160.0, 0.0], ..Default::default() });
        let mut ed = Editor::default();
        ed.content_dir = Some(roots.content.clone());
        ed.open(doc);
        // a click on the road's middle: two arms, the road cut there
        let mut d = Draft::gather(ed.doc.as_ref().unwrap(), Some(&roots), &mut assets, DVec2::new(150.0, 151.0), Some(&rel));
        assert_eq!(d.junction.arms.len(), 2);
        assert!(d.links.iter().all(|l| matches!(l, Some(Link::Cut { .. }))));
        d.add_arm();
        assert_eq!(d.junction.arms.len(), 3);
        let (k, id) = ed.build_complex_junction(&roots, &d).unwrap();
        let doc = ed.doc.as_ref().unwrap();
        assert!(doc.object(k, id).is_some());
        // the road in two (each cut back to its arm) and a new 20 m road on the third arm
        let all: Vec<&MapSpline> = doc.tiles.values().flat_map(|t| t.tile.splines.iter()).collect();
        assert_eq!(all.len(), 3, "{all:?}");
        assert_eq!(all.iter().filter(|s| (s.length - STUB).abs() < 1e-9).count(), 1);
        assert!(doc.tiles[&(0, 0)].tile.objects.iter().any(|o| o.file == old));
        let reopened = Draft::open(doc, &roots, k, id).unwrap();
        assert!(reopened.links.iter().all(|l| l.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_junction_drawn_in_the_editor_put_down_joins_the_roads_it_reaches() {
        let (mut assets, roots, rel, dir) = fixture("attach");
        let mut doc = crate::selection::tests::flat_map(1);
        doc.dir = roots.content.join("maps").join("CJ3");
        let c = DVec2::new(150.0, 150.0);
        // a road running out north from 16 m off, one coming in from the east to 18 m off and a
        // metre south of the place
        road(&mut doc, &rel, 1, c + DVec2::new(0.0, 16.0), c + DVec2::new(0.0, 90.0));
        road(&mut doc, &rel, 2, c + DVec2::new(90.0, -1.0), c + DVec2::new(18.0, -1.0));
        let mut ed = Editor::default();
        ed.content_dir = Some(roots.content.clone());
        ed.open(doc);
        // drawn in the editor: three arms (north a little off true, east, south-west), a turn
        // lane on the north arm, an island in the middle
        let profile = Profile::read(&assets.spline_wait(&rel, 2000).unwrap(), false, false);
        let mut j = Junction::default();
        for h in [8.0, 95.0, 220.0] {
            j.arms.push(Arm { heading: h, road: rel.clone(), profile: profile.clone(), ..Default::default() });
        }
        j.sort();
        let north = j.arms[0].id;
        let lanes = j.arms[0].own_lanes();
        let w = lanes[0].width;
        for l in lanes.iter_mut().filter(|l| l.way == super::super::Way::In) {
            l.x -= w;
        }
        lanes.push(super::super::GateLane { id: 9, x: -w / 2.0, width: w, way: super::super::Way::In, arrows: Some(super::super::arrow::LEFT), ..Default::default() });
        let mut d = Draft { junction: j, links: vec![None; 3], ..Default::default() };
        let joined = d.attach(ed.doc.as_ref().unwrap(), &mut assets, c);
        assert_eq!(joined, 2);
        let i = d.junction.arm_at(north).unwrap();
        assert!((d.junction.arms[i].heading - 0.0).abs() < 1e-6, "the arm takes the road's way: {}", d.junction.arms[i].heading);
        assert_eq!(d.junction.arms[i].lanes.len(), 3, "its lanes stay");
        let east = d.junction.arms.iter().position(|a| (a.heading - 90.0).abs() < 1e-6).expect("the east arm on its road");
        assert!((d.junction.arms[east].shift - 1.0).abs() < 1e-6, "{}", d.junction.arms[east].shift);
        assert_eq!(d.links.iter().filter(|l| l.is_some()).count(), 2);
        let (k, id) = ed.build_complex_junction(&roots, &d).unwrap();
        let doc = ed.doc.as_ref().unwrap();
        let plan = d.junction.plan();
        assert!(plan.problems.is_empty(), "{:?}", plan.problems);
        for (i, a) in d.junction.arms.iter().enumerate() {
            let e = c + a.at(plan.arms[i].reach, 0.0);
            let hit = doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().map(move |s| (*k, s.id))).any(|(k, id)| {
                [false, true].iter().any(|&at_end| end_of(doc, k, id, at_end).map(|(p, out)| (p.truncate() - e).length() < 0.02 && roads::signed_deg(out - a.heading).abs() < 0.5).unwrap_or(false))
            });
            assert!(hit, "arm {i} at {e:?} has its road");
        }
        // opened again in the editor: the same junction, lanes and all
        let again = Draft::open(doc, &roots, k, id).unwrap();
        assert_eq!(again.junction.arms, d.junction.arms);
        assert!(again.links.iter().all(|l| l.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_junction_saved_under_a_name_is_one_object_with_its_lights_rules_and_helpers() {
        let (mut assets, roots, rel, dir) = fixture("asset");
        let profile = Profile::read(&assets.spline_wait(&rel, 2000).unwrap(), false, false);
        let mut j = Junction::default();
        for h in [0.0, 90.0, 180.0, 270.0] {
            j.arms.push(Arm { heading: h, road: rel.clone(), profile: profile.clone(), ..Default::default() });
        }
        j.sort();
        j.arms[1].grade = 0.04;
        j.control = super::super::Control::Lights;
        // (unnamed, it is not saved)
        assert!(save_asset(&roots, &j, None).is_err());
        j.name = "cj_Market square".into();
        let at = save_asset(&roots, &j, None).unwrap();
        assert!(at.starts_with("Sceneryobjects\\openMapper\\Junctions\\j_cj_Market"), "{at}");
        assert!(super::super::is_saved_junction(&at) && !super::super::is_creator_object(&at.to_lowercase()));
        let sco = roots.resolve(&at);
        let text = std::fs::read_to_string(&sco).unwrap();
        assert_eq!(text.matches("[splinehelper]").count(), 4);
        assert_eq!(text.matches("[traffic_light]").count(), 4, "a light for each arm");
        assert!(text.matches("[use_traffic_light]").count() >= 8, "every way in waits at its light");
        assert!(text.contains("[blockpath]"), "turning across gives way");
        assert!(text.contains("[traffic_lights_group]"));
        // read back as it was, listed by its name, and an object the editor knows with its
        // helpers (which is how a copy placed on a map clicks onto the road ends)
        assert_eq!(Junction::read(&sco).unwrap(), j);
        assert_eq!(saved(&roots), vec![(j.name.clone(), at.clone())]);
        let m = assets.object_wait(&at, 5000).expect("the saved object loads");
        let plan = j.plan();
        for (i, a) in j.arms.iter().enumerate() {
            let e = a.at(plan.arms[i].reach, 0.0);
            assert!(m.helpers.iter().any(|(h, _)| (h[0] as f64 - e.x).abs() < 0.2 && (h[1] as f64 - e.y).abs() < 0.2), "a helper at arm {i}'s end {e:?}: {:?}", m.helpers);
        }
        // the climbing arm's helper stands as high as its grade takes it
        let e = j.arms[1].at(plan.arms[1].reach, 0.0);
        assert!((j.rise(e) - 0.04 * plan.arms[1].reach).abs() < 0.02, "{} vs {}", j.rise(e), 0.04 * plan.arms[1].reach);
        // saved again under its name: the same file, changed
        j.arms[0].corner = 9.0;
        assert_eq!(save_asset(&roots, &j, None).unwrap(), at);
        assert_eq!(Junction::read(&sco).unwrap().arms[0].corner, 9.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
