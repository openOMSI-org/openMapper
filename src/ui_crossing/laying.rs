//! Laying the crossing's paths: their pieces on the deck's surface, snapping ends, joining paths and
//! linking them to the roads.

use super::*;

/// Whether an object of the map is one the crossing editor can open: one of openMapper's own
/// junctions, or an object of the catalogue that has `[path]`s of its own.
///
/// The catalogue files every signal head and every light program under Junctions as well (they
/// are junction pieces), and none of those has a path: offering them made a list of red lights.
pub(super) fn is_crossing(lib: &Library, file: &str) -> bool {
    crate::editor::is_own_junction(file) || lib.find(file).is_some_and(|a| a.paths > 0)
}

/// Where the mark that a `.sco` is this editor's own copy sits.
pub(super) fn sidecar(abs: &std::path::Path) -> std::path::PathBuf {
    abs.with_extension("crossing.json")
}

/// The most triangles the drawing of the object takes: a big model is thinned evenly, so the
/// crossing is seen under the paths without the drawing slowing down.
pub(super) const FOOTPRINT_TRIS: usize = 12000;

/// The object's own mesh seen from above: what the crossing looks like under its paths.
pub(super) fn footprint_of(assets: &mut Assets, rel: &str) -> Option<(String, Vec<f32>, [f64; 4])> {
    let model = assets.object(rel)?;
    let total: usize = model.parts.iter().map(|p| p.mesh.indices.len() / 3).sum();
    if total == 0 {
        return None;
    }
    let stride = (total.div_ceil(FOOTPRINT_TRIS)).max(1);
    let mut tris: Vec<f32> = Vec::with_capacity((total / stride + 1) * 9);
    let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    let mut n = 0usize;
    for part in &model.parts {
        let m = &part.mesh;
        for tri in m.indices.chunks_exact(3) {
            let take = n % stride == 0;
            n += 1;
            if !take {
                continue;
            }
            let pts: Option<Vec<_>> = tri.iter().map(|&i| m.positions.get(i as usize).copied()).collect();
            let Some(pts) = pts else { continue };
            for p in pts {
                tris.extend_from_slice(&[p.x, p.y, p.z]);
                lo = lo.min(DVec2::new(p.x as f64, p.y as f64));
                hi = hi.max(DVec2::new(p.x as f64, p.y as f64));
            }
        }
    }
    if tris.len() < 9 {
        return None;
    }
    Some((rel.to_string(), tris, [lo.x, lo.y, hi.x, hi.y]))
}

/// Every triangle of the object, for sitting a path on the deck. Capped so a huge model
/// cannot make a drag walk millions of them; the drawing's own mesh is thinned further.
pub(super) fn surface_tris(assets: &mut Assets, rel: &str) -> Option<Vec<f32>> {
    let model = assets.object(rel)?;
    let total: usize = model.parts.iter().map(|p| p.mesh.indices.len() / 3).sum();
    if total == 0 {
        return None;
    }
    let stride = (total.div_ceil(60_000)).max(1);
    let mut tris = Vec::new();
    let mut n = 0usize;
    for part in &model.parts {
        let m = &part.mesh;
        for tri in m.indices.chunks_exact(3) {
            let take = n % stride == 0;
            n += 1;
            if !take {
                continue;
            }
            let pts: Option<Vec<_>> = tri.iter().map(|&i| m.positions.get(i as usize).copied()).collect();
            let Some(pts) = pts else { continue };
            for p in pts {
                tris.extend_from_slice(&[p.x, p.y, p.z]);
            }
        }
    }
    (!tris.is_empty()).then_some(tris)
}

/// Move one end of a path to `q` (the object's frame); `snapped` is the heading of the path
/// it was snapped to, when the crossing's own Ctrl snapping found one.
/// Snapping only moves an end: the heading is left to `set_start` / `set_end`, which work it
/// out from the chord. Taking the other path's heading as well turned a path round by 180
/// degrees whenever the two ran opposite ways.
pub(super) fn drag_end(crossing: &mut Crossing, i: usize, at_end: bool, q: DVec2) {
    let Some(p) = crossing.paths.get_mut(i) else { return };
    if at_end {
        p.set_end(DVec3::new(q.x, q.y, p.end().z));
    } else {
        p.set_start(DVec3::new(q.x, q.y, p.start().z));
    }
}

/// The reach a snap works at, from the drawing's zoom: ends closer than this on the screen
/// are taken as the same point (14 pixels), so a snap is something seen, not a stray one.
pub(super) fn snap_reach(scale: f32) -> f64 {
    (14.0 / scale.max(0.6) as f64).clamp(0.05, 8.0)
}

/// Where a dragged end of path `i` is taken: another path's end within `reach`, unless Ctrl is
/// held (the mouse's own point then).
/// The end another path has near `q`, with the way it runs away from it: what a dragged end
/// is put onto, so the two pieces meet not only at the point but in their way and their rise.
pub(super) fn snap_joint(crossing: &Crossing, i: usize, q: DVec2, reach: f64, ctrl: bool) -> Option<Joint> {
    if ctrl {
        return None;
    }
    crossing.nearest_joint(DVec3::new(q.x, q.y, 0.0), reach, i)
}

/// The nearest of a pool of gathered ends - the lanes the map shows, and other objects' paths -
/// within `reach` of `q`. The dragged path's own ends are never taken from it: they are what
/// the drag is moving, and the crossing's own ends come from [`snap_joint`].
pub(super) fn snap_pool_joint(crossing: &Crossing, pool: &[Joint], i: usize, q: DVec2, reach: f64) -> Option<Joint> {
    let own = crossing.paths.get(i);
    pool.iter()
        .copied()
        .filter(|j| (j.pos.truncate() - q).length() <= reach)
        .filter(|j| {
            own.is_none_or(|p| {
                (j.pos.truncate() - p.start().truncate()).length() > 1e-3
                    && (j.pos.truncate() - p.end().truncate()).length() > 1e-3
            })
        })
        .min_by(|a, b| (a.pos.truncate() - q).length().total_cmp(&(b.pos.truncate() - q).length()))
}

/// The end a dragged end is taken onto: the crossing's own ends ([`snap_joint`]) or a pooled
/// lane end, whichever is nearer. Ctrl keeps the end where the mouse is, as in the map's view.
pub(super) fn snap_any(crossing: &Crossing, pool: &[Joint], i: usize, q: DVec2, reach: f64, ctrl: bool) -> Option<Joint> {
    if ctrl {
        return None;
    }
    let own = snap_joint(crossing, i, q, reach, ctrl);
    let Some(pooled) = snap_pool_joint(crossing, pool, i, q, reach) else { return own };
    match own {
        Some(j) if (j.pos.truncate() - q).length() <= (pooled.pos.truncate() - q).length() => Some(j),
        _ => Some(pooled),
    }
}

/// Put path `i`'s start onto a joint: at its point, in its way, and at its rise - so the
/// piece joins the next one smoothly instead of merely touching it.
pub(super) fn join_start(crossing: &mut Crossing, i: usize, j: Joint) {
    let Some(p) = crossing.paths.get_mut(i) else { return };
    p.set_start(DVec3::new(j.pos.x, j.pos.y, j.pos.z));
    p.fit_start_tangent(j.outward());
    p.set_start_height_and_slope(j.pos.z, j.slope);
}

/// Put path `i`'s end onto a joint: its point and its rise. The way the path leaves its start
/// is kept - a drag moves an end, and turning the other end round to match the joint would
/// silently change the rotate the user set.
pub(super) fn join_end(crossing: &mut Crossing, i: usize, j: Joint) {
    let Some(p) = crossing.paths.get_mut(i) else { return };
    let leave = p.heading();
    p.set_end(DVec3::new(j.pos.x, j.pos.y, p.end().z));
    p.fit_start_tangent(leave);
    p.set_end_height_and_slope(j.pos.z, j.slope);
}

/// One end (`at_end`) of a crossing path as a [`Joint`].
pub(super) fn path_end_joint(p: &Path, at_end: bool) -> Joint {
    let c = p.curve();
    let (pos, heading, slope) = if at_end {
        (p.end(), crate::roads::norm_deg(c.heading_at(c.length.max(0.0)) + 180.0), p.slope_end())
    } else {
        (p.start(), crate::roads::norm_deg(c.heading_at(0.0)), p.slope_start())
    };
    let geom = if at_end { c.heading_at(c.length.max(0.0)) } else { c.heading_at(0.0) };
    Joint { pos, heading, slope, flow: outward_flow(p.direction(), at_end), dir: p.direction(), travel: p.travel_at(at_end), geom, kind: p.kind() }
}

/// Outcome of batch-snapping selected crossing path ends to nearby path ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapResult {
    /// How many endpoints moved onto a nearby path's end.
    pub ends: usize,
    /// How many paths changed.
    pub paths: usize,
}

/// Maximum deflection (degrees) between a path end and a candidate continuation joint when
/// snapping in bulk, so parallel or opposite-facing lanes are never folded back onto each other.
const SNAP_MAX_ANGLE: f64 = 75.0;

/// Endpoints closer than this in 3D (m) are already connected and left untouched.
const SNAP_ALREADY: f64 = 0.005;

/// Whether path `p`'s end (`at_start`) can continue cleanly into/from joint `j`.
fn joint_compatible(p: &Path, at_start: bool, j: &Joint, require_flow: bool) -> bool {
    if p.kind() != j.kind {
        return false;
    }
    let c = p.curve();
    let (h, target_h) = if at_start {
        (crate::roads::norm_deg(p.heading()), j.outward())
    } else {
        (crate::roads::norm_deg(c.heading_at(c.length.max(0.0))), j.heading)
    };
    if ang_delta(h, target_h).abs() > SNAP_MAX_ANGLE {
        return false;
    }
    if require_flow && p.direction() != 2 && j.dir != 2 {
        let p_feeds = (at_start && p.direction() == 1) || (!at_start && p.direction() == 0);
        let j_receives = j.flow == 1;
        if p_feeds != j_receives {
            return false;
        }
    }
    true
}

/// Oriented rise per metre of joint `j` when viewed along a path tangent `tangent`.
fn oriented_slope(j: &Joint, tangent: f64) -> f64 {
    if ang_delta(tangent, j.geom).abs() < 90.0 { j.slope } else { -j.slope }
}

/// Whether path `i`'s end (`at_start`) is already connected in 3D to a compatible continuation
/// end of another path in the same crossing.
fn already_internally_joined(crossing: &Crossing, i: usize, at_start: bool) -> bool {
    let Some(p) = crossing.paths.get(i) else { return false };
    let cur = if at_start { p.start() } else { p.end() };
    for (k, other) in crossing.paths.iter().enumerate() {
        if k == i {
            continue;
        }
        for at_end in [false, true] {
            let j = path_end_joint(other, at_end);
            if (j.pos - cur).length() < SNAP_ALREADY && joint_compatible(p, at_start, &j, true) {
                return true;
            }
        }
    }
    false
}

/// Apply snapped start and/or end joints to path `i`, keeping any unsnapped end fixed and
/// matching smooth tangents/heights without creating degenerate or looping geometry.
/// Returns the number of endpoints actually moved (0, 1, or 2).
fn apply_snap_ends(crossing: &mut Crossing, i: usize, start_j: Option<Joint>, end_j: Option<Joint>) -> usize {
    let Some(before) = crossing.paths.get(i).cloned() else { return 0 };
    let start_j = start_j.filter(|j| (j.pos - before.start()).length() >= SNAP_ALREADY);
    let end_j = end_j.filter(|j| (j.pos - before.end()).length() >= SNAP_ALREADY);
    match (start_j, end_j) {
        (None, None) => 0,
        (Some(js), Some(je)) => {
            let chord = (je.pos.truncate() - js.pos.truncate()).length();
            if chord < 0.05 {
                let ds = (js.pos - before.start()).length();
                let de = (je.pos - before.end()).length();
                return if ds <= de {
                    apply_snap_ends(crossing, i, Some(js), None)
                } else {
                    apply_snap_ends(crossing, i, None, Some(je))
                };
            }
            let mut cand = before.clone();
            cand.v[0] = js.pos.x as f32;
            cand.v[1] = js.pos.y as f32;
            cand.v[2] = js.pos.z as f32;
            cand.set_end(DVec3::new(je.pos.x, je.pos.y, je.pos.z));
            let mut smooth = cand.clone();
            smooth.fit_start_tangent(js.outward());
            if (smooth.end().truncate() - je.pos.truncate()).length() <= 0.05 && smooth.length() <= chord * 1.5 {
                cand = smooth;
            }
            let l = cand.length();
            if !(l > 1e-3) {
                return 0;
            }
            let h_end = cand.curve().heading_at(l);
            let s0 = oriented_slope(&js, cand.heading());
            let s1 = oriented_slope(&je, h_end);
            let avg = (je.pos.z - js.pos.z) / l;
            let shift = avg - 0.5 * (s0 + s1);
            let (a, b) = (s0 + shift, s1 + shift);
            if a.abs() <= MAX_RISE && b.abs() <= MAX_RISE {
                cand.v[6] = a as f32;
                cand.v[7] = b as f32;
            } else {
                cand.v[6] = avg as f32;
                cand.v[7] = avg as f32;
            }
            if (cand.start() - js.pos).length() > 0.05 || (cand.end() - je.pos).length() > 0.05 {
                return 0;
            }
            crossing.paths[i] = cand;
            2
        }
        (Some(js), None) => {
            let keep = before.end();
            let chord = (keep.truncate() - js.pos.truncate()).length();
            if chord < 0.05 {
                return 0;
            }
            let mut cand = before.clone();
            cand.set_start(js.pos);
            let mut smooth = cand.clone();
            smooth.fit_start_tangent(js.outward());
            if (smooth.end().truncate() - keep.truncate()).length() <= 0.05 && smooth.length() <= chord * 1.5 {
                cand = smooth;
            }
            let l = cand.length();
            if !(l > 1e-3) {
                return 0;
            }
            let s0 = oriented_slope(&js, cand.heading());
            let s1 = 2.0 * (keep.z - js.pos.z) / l - s0;
            if s0.abs() <= MAX_RISE && s1.abs() <= MAX_RISE {
                cand.v[6] = s0 as f32;
                cand.v[7] = s1 as f32;
            } else {
                let avg = (keep.z - js.pos.z) / l;
                cand.v[6] = avg as f32;
                cand.v[7] = avg as f32;
            }
            if (cand.start() - js.pos).length() > 0.05 || (cand.end() - keep).length() > 0.05 {
                return 0;
            }
            crossing.paths[i] = cand;
            1
        }
        (None, Some(je)) => {
            let keep = before.start();
            let chord = (je.pos.truncate() - keep.truncate()).length();
            if chord < 0.05 {
                return 0;
            }
            let mut cand = before.clone();
            cand.set_end(DVec3::new(je.pos.x, je.pos.y, cand.end().z));
            let mut smooth = cand.clone();
            smooth.fit_end_tangent(je.heading);
            if (smooth.start().truncate() - keep.truncate()).length() <= 0.05
                && (smooth.end().truncate() - je.pos.truncate()).length() <= 0.05
                && smooth.length() <= chord * 1.5
            {
                cand = smooth;
            }
            let l = cand.length();
            if !(l > 1e-3) {
                return 0;
            }
            let h_end = cand.curve().heading_at(l);
            let s1 = oriented_slope(&je, h_end);
            let s0 = 2.0 * (je.pos.z - keep.z) / l - s1;
            if s0.abs() <= MAX_RISE && s1.abs() <= MAX_RISE {
                cand.v[6] = s0 as f32;
                cand.v[7] = s1 as f32;
            } else {
                let avg = (je.pos.z - keep.z) / l;
                cand.v[6] = avg as f32;
                cand.v[7] = avg as f32;
            }
            if (cand.start() - keep).length() > 0.05 || (cand.end() - je.pos).length() > 0.05 {
                return 0;
            }
            crossing.paths[i] = cand;
            1
        }
    }
}

/// Snap the free ends of `sel` paths in `crossing` to the nearest compatible nearby path end
/// within `max_dist` (m): Pass 1 snaps boundary ends to `external` road/object path ends; Pass 2
/// closes remaining gaps against other paths of `crossing` itself (preferring unselected paths).
pub(super) fn snap_paths_to_nearby(crossing: &mut Crossing, sel: &[usize], external: &[Joint], max_dist: f64) -> SnapResult {
    use std::collections::HashSet;
    if sel.is_empty() || !(max_dist > 0.0) {
        return SnapResult::default();
    }
    let max_dz = (max_dist * 2.0).max(5.0);
    let single = sel.len() == 1;
    let sel_set: HashSet<usize> = sel.iter().copied().collect();
    let mut ext_snapped: HashSet<(usize, bool)> = HashSet::new();
    let mut changed_paths: HashSet<usize> = HashSet::new();
    let mut total_ends = 0usize;

    let pick_best = |p: &Path, at_start: bool, pool: &[(Joint, bool)], require_flow: bool| -> Option<Joint> {
        let cur = if at_start { p.start() } else { p.end() };
        let other = if at_start { p.end() } else { p.start() };
        let mut best: Option<(f64, bool, Joint)> = None;
        for &(j, fixed) in pool {
            let d_xy = (j.pos.truncate() - cur.truncate()).length();
            if d_xy > max_dist || (j.pos.z - cur.z).abs() > max_dz {
                continue;
            }
            if (j.pos.truncate() - other.truncate()).length() <= 0.1 {
                continue;
            }
            if !joint_compatible(p, at_start, &j, require_flow) {
                continue;
            }
            let d3 = (j.pos - cur).length();
            let better = match best {
                None => true,
                Some((bd, bfixed, _)) => {
                    if (d3 - bd).abs() <= 0.02 && fixed != bfixed {
                        fixed
                    } else {
                        d3 < bd
                    }
                }
            };
            if better {
                best = Some((d3, fixed, j));
            }
        }
        best.and_then(|(d3, _, j)| (d3 >= SNAP_ALREADY).then_some(j))
    };

    // Pass 1: snap free boundary ends to external nearby road/object lanes first.
    if !external.is_empty() {
        let ext_pool: Vec<(Joint, bool)> = external.iter().copied().map(|j| (j, true)).collect();
        for &i in sel {
            let Some(p) = crossing.paths.get(i).cloned() else { continue };
            let start_j = if already_internally_joined(crossing, i, true) {
                None
            } else {
                pick_best(&p, true, &ext_pool, true)
                    .or_else(|| if single { pick_best(&p, true, &ext_pool, false) } else { None })
            };
            let end_j = if already_internally_joined(crossing, i, false) {
                None
            } else {
                pick_best(&p, false, &ext_pool, true)
                    .or_else(|| if single { pick_best(&p, false, &ext_pool, false) } else { None })
            };
            let (start_j, end_j) = match (start_j, end_j) {
                (Some(a), Some(b)) if (a.pos.truncate() - b.pos.truncate()).length() < 0.1 => {
                    if (a.pos - p.start()).length() <= (b.pos - p.end()).length() {
                        (Some(a), None)
                    } else {
                        (None, Some(b))
                    }
                }
                pair => pair,
            };
            let moved = apply_snap_ends(crossing, i, start_j, end_j);
            if moved > 0 {
                if start_j.is_some() {
                    ext_snapped.insert((i, true));
                }
                if end_j.is_some() {
                    ext_snapped.insert((i, false));
                }
                total_ends += moved;
                changed_paths.insert(i);
            }
        }
    }

    // Pass 2: snap remaining unconnected ends to other paths of this crossing.
    for &i in sel {
        let Some(p) = crossing.paths.get(i).cloned() else { continue };
        let mut own_pool: Vec<(Joint, bool)> = Vec::with_capacity(crossing.paths.len().saturating_sub(1) * 2);
        for (k, other) in crossing.paths.iter().enumerate() {
            if k == i {
                continue;
            }
            let fixed = !sel_set.contains(&k);
            own_pool.push((path_end_joint(other, false), fixed));
            own_pool.push((path_end_joint(other, true), fixed));
        }
        if own_pool.is_empty() {
            continue;
        }
        let start_j = if ext_snapped.contains(&(i, true)) || already_internally_joined(crossing, i, true) {
            None
        } else {
            pick_best(&p, true, &own_pool, true)
                .or_else(|| if single { pick_best(&p, true, &own_pool, false) } else { None })
        };
        let end_j = if ext_snapped.contains(&(i, false)) || already_internally_joined(crossing, i, false) {
            None
        } else {
            pick_best(&p, false, &own_pool, true)
                .or_else(|| if single { pick_best(&p, false, &own_pool, false) } else { None })
        };
        let (start_j, end_j) = match (start_j, end_j) {
            (Some(a), Some(b)) if (a.pos.truncate() - b.pos.truncate()).length() < 0.1 => {
                if (a.pos - p.start()).length() <= (b.pos - p.end()).length() {
                    (Some(a), None)
                } else {
                    (None, Some(b))
                }
            }
            pair => pair,
        };
        let moved = apply_snap_ends(crossing, i, start_j, end_j);
        if moved > 0 {
            total_ends += moved;
            changed_paths.insert(i);
        }
    }

    SnapResult { ends: total_ends, paths: changed_paths.len() }
}

/// The steepest rise a join's piece may take (m per metre). A piece of a few centimetres cannot
/// climb a kerb at any percentage at all: it climbs as fast as this allows and its end height is
/// a little out, which is nothing at that length. Without the limit a 0.7 m stub joining a path
/// 0.26 m higher asked for 68%.
pub(super) const MAX_RISE: f64 = 0.5;

/// Set a piece's slopes so its end is at height `z`, with an even grade and no rise steeper
/// than [`MAX_RISE`].
pub(super) fn climb_to(q: &mut Path, z: f64) {
    let l = q.length().max(0.05);
    let rise = ((z - q.start().z) / l).clamp(-MAX_RISE, MAX_RISE);
    q.v[6] = rise as f32;
    q.v[7] = rise as f32;
}

/// Put a path's end at height `z` by the rise its slopes carry: the `.sco` has no end height
/// of its own, so both slopes are set to the rise the end asks for.
pub(super) fn set_end_height(p: &mut Path, z: f64) {
    let l = p.length();
    if l > 1e-3 {
        let rise = ((z - p.start().z) / l) as f32;
        p.v[6] = rise;
        p.v[7] = rise;
    }
}

/// The signed turn from `from` to `to`, in degrees, between -180 and 180.
pub(super) fn ang_delta(from: f64, to: f64) -> f64 {
    let d = (to - from).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// Height of one triangle (nine floats) over `p` in the object's own frame, when `p` is
/// inside it (a hair outside still counts: the drawn paths run along the mesh's edge).
pub(super) fn tri_z(t: &[f32], p: DVec2) -> Option<f64> {
    let a = DVec2::new(t[0] as f64, t[1] as f64);
    let b = DVec2::new(t[3] as f64, t[4] as f64);
    let c = DVec2::new(t[6] as f64, t[7] as f64);
    let (za, zb, zc) = (t[2] as f64, t[5] as f64, t[8] as f64);
    let v0 = c - a;
    let v1 = b - a;
    let v2 = p - a;
    let den = v0.x * v1.y - v1.x * v0.y;
    if den.abs() < 1e-12 {
        return None;
    }
    let u = (v2.x * v1.y - v1.x * v2.y) / den;
    let v = (v0.x * v2.y - v2.x * v0.y) / den;
    if u >= -0.02 && v >= -0.02 && u + v <= 1.02 {
        Some(za * (1.0 - u - v) + zb * v + zc * u)
    } else {
        None
    }
}

/// Height of the object's surface at `p` (its own frame): the highest triangle that covers
/// the point, which is the deck rather than the underside. None when the point is off the mesh.
/// This is the slow reference (every triangle); the window uses [`SurfaceGrid`] through
/// [`CrossingPaths::surface_height`].
pub(super) fn surface_z(tris: &[f32], p: DVec2) -> Option<f64> {
    let mut best: Option<f64> = None;
    for t in tris.chunks_exact(9) {
        if let Some(z) = tri_z(t, p) {
            best = Some(best.map(|h| h.max(z)).unwrap_or(z));
        }
    }
    best
}

/// A coarse 2D grid over the surface's triangles: each triangle is listed in every cell its
/// XY bounding box touches, so sampling a point only tests the handful of triangles near it.
/// A 787-path object used to walk all 60,000 triangles for every path, four times a second.
pub(super) struct SurfaceGrid {
    pub(super) cell: f64,
    pub(super) ox: f64,
    pub(super) oy: f64,
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) cells: Vec<Vec<u32>>,
}

impl SurfaceGrid {
    pub(super) fn build(tris: &[f32]) -> Option<SurfaceGrid> {
        if tris.len() < 9 {
            return None;
        }
        let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for t in tris.chunks_exact(9) {
            for k in [0, 3, 6] {
                let q = DVec2::new(t[k] as f64, t[k + 1] as f64);
                lo = lo.min(q);
                hi = hi.max(q);
            }
        }
        if !lo.is_finite() || !hi.is_finite() || hi.x < lo.x || hi.y < lo.y {
            return None;
        }
        let mut cell = 4.0_f64;
        let mut nx = (((hi.x - lo.x) / cell).floor() as usize).saturating_add(1).max(1);
        let mut ny = (((hi.y - lo.y) / cell).floor() as usize).saturating_add(1).max(1);
        // (a huge object gets wider cells rather than a table no one wants to hold)
        while nx.max(ny) > 512 {
            cell *= 2.0;
            nx = (((hi.x - lo.x) / cell).floor() as usize).saturating_add(1).max(1);
            ny = (((hi.y - lo.y) / cell).floor() as usize).saturating_add(1).max(1);
        }
        let mut cells = vec![Vec::new(); nx * ny];
        for (i, t) in tris.chunks_exact(9).enumerate() {
            let (mut tx0, mut tx1) = (f64::MAX, f64::MIN);
            let (mut ty0, mut ty1) = (f64::MAX, f64::MIN);
            for k in [0, 3, 6] {
                let (x, y) = (t[k] as f64, t[k + 1] as f64);
                tx0 = tx0.min(x);
                tx1 = tx1.max(x);
                ty0 = ty0.min(y);
                ty1 = ty1.max(y);
            }
            let x0 = (((tx0 - lo.x) / cell).floor() as isize).clamp(0, nx as isize - 1) as usize;
            let x1 = (((tx1 - lo.x) / cell).floor() as isize).clamp(0, nx as isize - 1) as usize;
            let y0 = (((ty0 - lo.y) / cell).floor() as isize).clamp(0, ny as isize - 1) as usize;
            let y1 = (((ty1 - lo.y) / cell).floor() as isize).clamp(0, ny as isize - 1) as usize;
            for cy in y0..=y1 {
                let row = cy * nx;
                for cx in x0..=x1 {
                    cells[row + cx].push(i as u32);
                }
            }
        }
        Some(SurfaceGrid { cell, ox: lo.x, oy: lo.y, nx, ny, cells })
    }

    pub(super) fn cell_of(&self, p: DVec2) -> Option<usize> {
        let (x, y) = ((p.x - self.ox) / self.cell, (p.y - self.oy) / self.cell);
        if !(x >= 0.0) || !(y >= 0.0) {
            return None;
        }
        let (cx, cy) = (x.floor() as usize, y.floor() as usize);
        (cx < self.nx && cy < self.ny).then_some(cy * self.nx + cx)
    }

    pub(super) fn z(&self, tris: &[f32], p: DVec2) -> Option<f64> {
        self.z_tests(tris, p).0
    }

    /// The height, and how many triangles were looked at (so the saving can be measured).
    pub(super) fn z_tests(&self, tris: &[f32], p: DVec2) -> (Option<f64>, usize) {
        let Some(c) = self.cell_of(p) else { return (None, 0) };
        let mut best: Option<f64> = None;
        let mut tests = 0usize;
        for &i in &self.cells[c] {
            let o = i as usize * 9;
            let Some(t) = tris.get(o..o + 9) else { continue };
            tests += 1;
            if let Some(z) = tri_z(t, p) {
                best = Some(best.map(|h| h.max(z)).unwrap_or(z));
            }
        }
        (best, tests)
    }
}

/// A drag of one end's rotation: `original` is the path it started from, and `spawned` is
/// how many pieces the last rebuild inserted after it; `made`, those pieces as it left them.
pub(super) struct RotGesture {
    pub(super) index: usize,
    pub(super) at_end: bool,
    pub(super) original: Path,
    pub(super) spawned: usize,
    pub(super) made: Vec<Path>,
}

/// Rebuild `template` so it leaves on `h0` and arrives on `h1`, the two ends staying where
/// they are. One piece when a single arc does that; several when it would loop.
pub(super) fn retarget(template: &Path, h0: f64, h1: f64) -> Vec<Path> {
    let a = template.start().truncate();
    let b = template.end().truncate();
    if (b - a).length() < 0.25 {
        return vec![template.clone()];
    }
    let h0 = crate::roads::norm_deg(h0);
    let h1 = crate::roads::norm_deg(h1);
    if let Some(segs) = crate::reshape::fit(crate::reshape::End { pos: a, heading: Some(h0) }, crate::reshape::End { pos: b, heading: Some(h1) }) {
        return lay_segments(template, &segs);
    }
    let segs = connect_segs(a, h0, b, h1, Side::Auto);
    if segs.is_empty() {
        return Vec::new();
    }
    let mut z = template.start().z;
    let mut out = Vec::new();
    for seg in &segs {
        let q = lay_seg(template, seg, z);
        z = q.end().z;
        out.push(q);
    }
    if let Some(last) = out.last_mut() {
        last.set_end_height_and_slope(template.end().z, template.slope_end());
    }
    out
}

/// `segs` as paths copied from `template`. One keeps the slopes; several share the rise
/// and the last one ends at the template's own end height.
pub(super) fn lay_segments(template: &Path, segs: &[crate::roads::Seg]) -> Vec<Path> {
    if segs.is_empty() {
        return Vec::new();
    }
    if segs.len() == 1 {
        let mut q = template.clone();
        let s = &segs[0];
        q.v[0] = s.start.x as f32;
        q.v[1] = s.start.y as f32;
        q.v[3] = s.heading as f32;
        q.v[4] = s.radius as f32;
        q.v[5] = s.length as f32;
        return vec![q];
    }
    let end_z = template.end().z;
    let s1 = template.slope_end();
    let s0 = template.slope_start();
    let total = segs.iter().map(|s| s.length).sum::<f64>().max(0.01);
    let mut z = template.start().z;
    let mut along = 0.0;
    let mut out = Vec::new();
    for (k, s) in segs.iter().enumerate() {
        let mut q = template.clone();
        q.v[0] = s.start.x as f32;
        q.v[1] = s.start.y as f32;
        q.v[2] = z as f32;
        q.v[3] = s.heading as f32;
        q.v[4] = s.radius as f32;
        q.v[5] = s.length as f32;
        if k + 1 == segs.len() {
            q.set_end_height_and_slope(end_z, s1);
        } else {
            let f0 = along / total;
            let f1 = (along + s.length) / total;
            q.v[6] = (s0 + (s1 - s0) * f0) as f32;
            q.v[7] = (s0 + (s1 - s0) * f1) as f32;
            z = q.end().z;
        }
        along += s.length;
        out.push(q);
    }
    out
}

/// Take `count` paths out after `from` (not including `from`), and the block rules that
/// named them.
pub(super) fn drop_inserted(paths: &mut Vec<Path>, from: usize, count: usize) {
    if count == 0 || from > paths.len() {
        return;
    }
    let to = (from + count).min(paths.len());
    let n = (to - from) as i32;
    paths.drain(from..to);
    let from_i = from as i32;
    let to_i = from_i + n;
    for p in paths.iter_mut() {
        p.blocks.retain(|(a, _)| *a < from_i || *a >= to_i);
        for (a, _) in &mut p.blocks {
            if *a >= to_i {
                *a -= n;
            }
        }
    }
}

/// Insert `extra` just after `index`, and the block rules that name later paths follow.
pub(super) fn insert_after(paths: &mut Vec<Path>, index: usize, mut extra: Vec<Path>) {
    if extra.is_empty() || index >= paths.len() {
        return;
    }
    let n = extra.len() as i32;
    let at = index as i32 + 1;
    for p in paths.iter_mut() {
        for (a, _) in &mut p.blocks {
            if *a >= at {
                *a += n;
            }
        }
    }
    for p in &mut extra {
        for (a, _) in &mut p.blocks {
            if *a >= at {
                *a += n;
            }
        }
    }
    for (k, p) in extra.into_iter().enumerate() {
        paths.insert(index + 1 + k, p);
    }
}

/// Cut path `i` in two `at` of the way along it (0..1), and give back the index of the second
/// piece. Both are arcs of the path's own radius, and the second begins in exactly the way the
/// first ends, so the line itself is unchanged where it was cut - what changes is that each
/// piece can now be turned, stretched and given a rotate of its own, which is the only way to
/// put a bend in the middle of a piece that was laid as one.
///
/// The piece that was written first keeps everything: kind, width, the way traffic goes, its
/// turn signal and light, its blocks. The second is a copy of it with its own start, and the
/// block rules that name later paths follow it ([`insert_after`]).
///
/// None when the path is too short to be worth cutting: a piece of a few centimetres is not
/// something a vehicle can use, and a cut within 5% of either end is moved away from it.
pub(super) fn split_path(crossing: &mut Crossing, i: usize, at: f64) -> Option<usize> {
    let p = crossing.paths.get(i)?.clone();
    let l = p.length();
    if !(l > 0.2) {
        return None;
    }
    let s = l * at.clamp(0.05, 0.95);
    let c = p.curve();
    let mid = c.point_at(s);
    let heading = crate::roads::norm_deg(c.heading_at(s));
    // (the rise where it is cut: the same on both sides, so the profile does not step)
    let rise = c.slope_at(s);
    let mut first = p.clone();
    first.v[5] = s as f32;
    first.v[7] = rise as f32;
    let mut second = p;
    second.v[0] = mid.x as f32;
    second.v[1] = mid.y as f32;
    second.v[2] = mid.z as f32;
    second.v[3] = heading as f32;
    second.v[5] = (l - s) as f32;
    second.v[6] = rise as f32;
    crossing.paths[i] = first;
    insert_after(&mut crossing.paths, i, vec![second]);
    Some(i + 1)
}

/// How far (m) a crossing end may be from a road end and be put onto it, and how far it may be
/// and still be reached with one connecting piece. Beyond that the road end is taken to be a
/// lane passing the crossing rather than one ending at it.
pub(super) const LINK_MOVE: f64 = 6.0;
pub(super) const LINK_CONNECT: f64 = 15.0;

/// One end of a road lane as openOMSI has it, in the crossing object's own frame: where traffic
/// enters the lane or leaves it, and the heading it moves in there.
#[derive(Clone, Debug)]
pub(super) struct RoadLaneEnd {
    pub(super) at: DVec3,
    pub(super) heading: f64,
    /// Traffic enters the lane here (its start); else it leaves it (its end).
    pub(super) entering: bool,
    pub(super) kind: i32,
    /// Which lane it is, for the report.
    pub(super) who: String,
    /// The road type of the spline it runs along (a `.sli`), when it is a spline's: what a
    /// `[splinehelper]` at this end names, for the game's own use.
    pub(super) file: Option<String>,
}

/// One end of a crossing path as openOMSI has it. A path of `direction` 0 makes one lane (its
/// start to its end), 1 one lane the other way (its end to its start), 2 a lane each way - so
/// at a path's start traffic may leave, arrive, or both.
#[derive(Clone, Copy, Debug)]
pub(super) struct CrossingEnd {
    pub(super) path: usize,
    pub(super) at_start: bool,
    pub(super) at: DVec3,
    /// The heading traffic leaving the crossing at this end moves in, when it can leave.
    pub(super) leave: Option<f64>,
    /// The heading traffic arriving at the crossing here moves in, when it can arrive.
    pub(super) arrive: Option<f64>,
    pub(super) kind: i32,
}

/// What became of one road end.
#[derive(Clone, Debug)]
pub(super) struct LinkNote {
    pub(super) who: String,
    pub(super) ok: bool,
    /// Why not, or how far it was moved.
    pub(super) why: String,
    /// Where the link is, and the way the road leaves the crossing there, for a
    /// `[splinehelper]` put on it.
    pub(super) at: Option<DVec3>,
    pub(super) away: f64,
    /// The road type of that lane's spline, when it is one's.
    pub(super) file: Option<String>,
}

/// The ends of the road lanes round the crossing, in its own frame, as openOMSI sees them.
/// An end already joined to another road lane (`linked`) is not one: it is a joint along the
/// road, not where the road meets the crossing.
pub(super) fn road_lane_ends(lanes: &[crate::lanes::Lane], linked: &[crate::lanes::LaneEnd], world: DVec3, m: &glam::Mat4, yaw: f64, doc: &crate::doc::Document) -> Vec<RoadLaneEnd> {
    let inv = m.inverse();
    let local = |p: DVec3| inv.transform_point3((p - world).as_vec3()).as_dvec3();
    let mut out = Vec::new();
    for l in lanes {
        let n = l.pts.len();
        if n < 2 {
            continue;
        }
        let h0 = crate::roads::heading_of((l.pts[1] - l.pts[0]).truncate());
        let h1 = crate::roads::heading_of((l.pts[n - 1] - l.pts[n - 2]).truncate());
        let who = match (l.spline, l.object) {
            (Some((_, id, _)), _) => format!("{} {id} #{}", tr("spline", "сплайн"), l.index),
            (None, Some((_, id))) => format!("{} {id} #{}", tr("object", "объект"), l.index),
            _ => format!("#{}", l.index),
        };
        let joined = |at: DVec3| linked.iter().any(|e| e.linked && e.kind == l.kind && (e.pos - at).truncate().length() < 0.1);
        // (the road type the game's `[splinehelper]` names, so a helper put on the link is
        // the one the road there is)
        let file = l.spline.and_then(|(k, id, _)| doc.spline(k, id).map(|s| s.file.clone()));
        let mut push = |at: DVec3, heading: f64, entering: bool| {
            if joined(at) {
                return;
            }
            out.push(RoadLaneEnd { at: local(at), heading: crate::roads::norm_deg(heading - yaw), entering, kind: l.kind, who: who.clone(), file: file.clone() });
        };
        // (a lane runs along its points, or against them; both ways makes one each way)
        if l.direction != 1 {
            push(l.pts[0], h0, true);
            push(l.pts[n - 1], h1, false);
        }
        if l.direction != 0 {
            push(l.pts[n - 1], crate::roads::norm_deg(h1 + 180.0), true);
            push(l.pts[0], crate::roads::norm_deg(h0 + 180.0), false);
        }
    }
    out
}

/// The ends of a crossing's paths, as openOMSI sees them.
pub(super) fn crossing_ends(crossing: &Crossing) -> Vec<CrossingEnd> {
    let mut out = Vec::new();
    for (i, p) in crossing.paths.iter().enumerate() {
        let c = p.curve();
        let hs = crate::roads::norm_deg(p.heading());
        let he = crate::roads::norm_deg(c.heading_at(c.length.max(0.0)));
        let d = p.direction();
        let (fwd, back) = (d != 1, d != 0);
        for (at_start, at) in [(true, p.start()), (false, p.end())] {
            let h = if at_start { hs } else { he };
            // (a forward lane leaves from the start and arrives at the end; a backward one the
            // other way round, so both roles exist at each end of a two-way path)
            let (leave, arrive) = if at_start {
                (fwd.then_some(h), back.then_some(crate::roads::norm_deg(h + 180.0)))
            } else {
                (back.then_some(crate::roads::norm_deg(h + 180.0)), fwd.then_some(h))
            };
            out.push(CrossingEnd { path: i, at_start, at, leave, arrive, kind: p.kind() });
        }
    }
    out
}

/// Put one end of path `i` on `to`, its geometry there on `tangent`, keeping the other end
/// where it is and the rise between the two. None when the turn would swing the other end
/// away (it is then restored rather than break a join at that end).
pub(super) fn align_end(crossing: &mut Crossing, i: usize, at_start: bool, to: DVec3, tangent: f64) -> bool {
    let Some(before) = crossing.paths.get(i).cloned() else { return false };
    let keep = if at_start { before.end() } else { before.start() };
    {
        let Some(p) = crossing.paths.get_mut(i) else { return false };
        if at_start {
            p.v[0] = to.x as f32;
            p.v[1] = to.y as f32;
            p.v[2] = to.z as f32;
            p.fit_start_tangent(tangent);
            let l = p.length();
            if l > 1e-3 {
                let rise = (2.0 * (keep.z - to.z) / l - p.slope_start() as f64).clamp(-MAX_RISE, MAX_RISE);
                p.v[7] = rise as f32;
            }
        } else {
            // (x and y move the end; the height comes from the slopes, set below)
            p.set_end(DVec3::new(to.x, to.y, p.end().z));
            p.fit_end_tangent(tangent);
            let l = p.length();
            if l > 1e-3 {
                let rise = (2.0 * (to.z - keep.z) / l - p.slope_end() as f64).clamp(-MAX_RISE, MAX_RISE);
                p.v[6] = rise as f32;
            }
        }
    }
    let Some(after) = crossing.paths.get(i) else { return false };
    let far = if at_start { after.end() } else { after.start() };
    if (far.truncate() - keep.truncate()).length() > 0.05 || (far.z - keep.z).abs() > 0.05 {
        crossing.paths[i] = before;
        return false;
    }
    true
}

/// Line the crossing's path ends up with the road lanes round it, so that openOMSI's own lane
/// joining finds them (see `crate::timetable::network::LINK`). Each road end is taken in turn, nearest first:
/// a crossing end of the same kind within [`LINK_MOVE`] is put onto it; within [`LINK_CONNECT`]
/// one connecting piece is added; further than that it is left and said so.
///
/// `tris` is the object's mesh, for seating a connecting piece; `side` is the way round a join
/// is made. Every note is returned, so the panel can say what happened.
pub(super) fn link_crossing(crossing: &mut Crossing, roads: &[RoadLaneEnd], tris: &[f32], side: Side) -> Vec<LinkNote> {
    let mut notes = Vec::new();
    let mut ends = crossing_ends(crossing);
    // (which crossing roles have already been given to a road end: a direction 2 path has both
    // roles at one point, so the role is part of the key)
    let mut used: Vec<(usize, bool, bool)> = Vec::new();
    let mut order: Vec<&RoadLaneEnd> = roads.iter().collect();
    order.sort_by(|a, b| a.at.truncate().length().total_cmp(&b.at.truncate().length()));
    for r in order {
        // (a lane that begins at the crossing is fed by the crossing: the crossing's traffic
        // arrives here. One that ends at it takes the crossing's traffic onward: it leaves
        // here)
        let want_leave = !r.entering;
        let mut best: Option<(f64, usize)> = None;
        for (n, e) in ends.iter().enumerate() {
            if e.kind != r.kind || used.contains(&(e.path, e.at_start, want_leave)) {
                continue;
            }
            let has = if want_leave { e.leave } else { e.arrive };
            if has.is_none() {
                continue;
            }
            let d = (e.at.truncate() - r.at.truncate()).length();
            if d > LINK_CONNECT {
                continue;
            }
            if best.is_none_or(|b: (f64, usize)| d < b.0) {
                best = Some((d, n));
            }
        }
        let Some((d, n)) = best else {
            // (a road end far from every end of the crossing is a road passing by, not one
            // that comes to it: it is left out of the report)
            if !ends.iter().any(|e| (e.at.truncate() - r.at.truncate()).length() <= LINK_CONNECT) {
                continue;
            }
            notes.push(LinkNote { who: r.who.clone(), ok: false, why: tr("no end of the crossing is near it", "ни один конец перекрёстка не рядом").to_string(), at: None, away: 0.0, file: None });
            continue;
        };
        // (the way the road leaves the crossing there: a helper on the link points out along
        // it, which is what the game snaps a spline by)
        let away = if r.entering { r.heading } else { crate::roads::norm_deg(r.heading + 180.0) };
        let e = ends[n];
        used.push((e.path, e.at_start, want_leave));
        if d > LINK_MOVE {
            // (one piece between the two, laid the way the traffic goes: a road that ends at
            // the crossing feeds it, so the piece runs from the road end to the crossing end;
            // a road that begins here is fed by it, so the piece runs the other way. Either
            // way its ends land exactly on the two points, on their headings)
            let (start, h_a, end, h_b, z0, z1) = if want_leave {
                (r.at.truncate(), r.heading, e.at.truncate(), e.leave.unwrap_or(r.heading), r.at.z, e.at.z)
            } else {
                (e.at.truncate(), e.arrive.unwrap_or(r.heading), r.at.truncate(), r.heading, e.at.z, r.at.z)
            };
            let segs = connect_segs(start, h_a, end, h_b, side);
            if segs.is_empty() {
                notes.push(LinkNote { who: r.who.clone(), ok: false, why: tr("the gap has no way through", "промежуток нечем заполнить").to_string(), at: None, away: 0.0, file: None });
                continue;
            }
            let template = crossing.paths[e.path].clone();
            let a = DVec3::new(start.x, start.y, z0);
            let made = lay_join(&template, a, 0.0, &segs, PieceEnd::At { z: z1, slope: template.slope_end() }, false, tris);
            for mut q in made {
                q.v[8] = r.kind as f32;
                // (one way with the piece it grows from; a two-way path stays two-way)
                q.v[10] = if template.direction() == 2 { 2.0 } else { 0.0 };
                crossing.paths.push(q);
            }
            notes.push(LinkNote { who: r.who.clone(), ok: true, why: tr("a piece added", "добавлен отрезок").to_string(), at: Some(r.at), away, file: r.file.clone() });
            continue;
        }
        // (put the crossing end on the road end: the geometry there has to be the road's
        // heading, or half a turn from it when the crossing's traffic runs the other way)
        let tangent = if (e.at_start && want_leave) || (!e.at_start && !want_leave) {
            r.heading
        } else {
            crate::roads::norm_deg(r.heading + 180.0)
        };
        if align_end(crossing, e.path, e.at_start, r.at, tangent) {
            ends[n].at = r.at;
            if want_leave {
                ends[n].leave = Some(r.heading);
            } else {
                ends[n].arrive = Some(r.heading);
            }
            notes.push(LinkNote { who: r.who.clone(), ok: true, why: format!("{d:.2} m"), at: Some(r.at), away, file: r.file.clone() });
        } else {
            notes.push(LinkNote { who: r.who.clone(), ok: false, why: tr("the other end would have moved", "другой конец сдвинулся бы").to_string(), at: None, away: 0.0, file: None });
        }
    }
    notes
}

/// The `[splinehelper]` a linked road end is given: at the road end, facing out along the road,
/// naming the road type there. The game snaps its splines onto the object by it (openOMSI does
/// not read it, its lanes meeting by geometry).
pub(super) fn helper_for(n: &LinkNote) -> Option<Helper> {
    let at = n.at?;
    let file = n.file.as_ref().filter(|f| !f.trim().is_empty())?;
    Some(Helper { spline: file.clone(), x: at.x as f32, up: at.z as f32, fwd: at.y as f32, heading: n.away as f32, length: 0.1, radius: 0.0 })
}

/// A join further than this from the path it joins is not a join: no crossing is tens of
/// kilometres across, so the joint must be in another frame (the map's, say). Refused rather
/// than built, since a join made from it is a path of millions of metres.
pub(super) const FAR_JOIN: f64 = 10_000.0;

/// Which way a join is to turn, shared with the planner ([`crate::join`]): the automatic choice
/// takes the widest arcs it can find; left or right says which way round to go instead.
pub use crate::join::Side;

/// Past this deflection of the chord (degrees), one arc to the point turns back on itself
/// (`length / chord = θ / sin θ`) and the way is split into pieces instead.
pub(super) const MAX_DEFLECT: f64 = 70.0;

/// One arc that leaves `start` on `heading`, turns `turn` degrees (its end is that much
/// further round), and is `chord` metres across. Its chord lies at `heading + turn / 2`.
pub(super) fn arc_piece(start: DVec2, heading: f64, turn: f64, chord: f64) -> crate::roads::Seg {
    use crate::roads::Seg;
    let heading = crate::roads::norm_deg(heading);
    let chord = chord.max(0.01);
    if turn.abs() < 1e-4 {
        return Seg { start, heading, length: chord, radius: 0.0 };
    }
    let half = (turn.to_radians() * 0.5).abs();
    let r = chord / (2.0 * half.sin());
    Seg { start, heading, length: half * 2.0 * r, radius: r * turn.signum() }
}

/// Pieces from `start` along `heading` to `end`, each an arc that begins in exactly the way
/// the piece before it ended. One piece when the point lies ahead or off to the side;
/// several when one arc would loop back.
pub(super) fn forward_segs(start: DVec2, heading: f64, end: DVec2, side: Side) -> Vec<crate::roads::Seg> {
    use crate::roads;
    let chord = (end - start).length();
    // (the planned way into the point: a turn, a straight, a turn, all on one radius and spread
    // over the whole distance. Stepping a piece at a time piles the turn into the last few
    // centimetres, which reads as a hook. Only when that way is much longer than the distance
    // itself - a point behind the path, where no radius can do anything else - is the stepping
    // below used instead)
    if (0.5..=2000.0).contains(&chord)
        && let Some(segs) = crate::join::plan_to_point(start, heading, end, side, MIN_PIECE_RADIUS)
    {
        let length: f64 = segs.iter().map(|s: &roads::Seg| s.length).sum();
        if !segs.is_empty() && length <= chord * 2.2 + 5.0 {
            return segs;
        }
    }
    let mut segs = Vec::new();
    let mut pos = start;
    let mut h = roads::norm_deg(heading);
    // (the way the run turns, chosen once: a car holds one way round until it is lined up,
    // it does not turn left, then right, then left again)
    let mut way = side.sign();
    // (how near the point the run has come: a piece that does not bring it nearer is going
    // round the point rather than to it, which winds the path into a ring. The last piece
    // then closes it)
    let mut closest = (end - start).length();
    for _ in 0..12 {
        let dist = (end - pos).length();
        if dist < 0.4 {
            return segs;
        }
        let deflect = ang_delta(h, roads::heading_of(end - pos));
        if way == 0.0 && deflect.abs() > 1.0 {
            way = deflect.signum();
        }
        if deflect.abs() <= MAX_DEFLECT && side.allows(2.0 * deflect) {
            // (an arc that leaves on `h` and passes through the point leaves its chord at
            // half its turn: the turn is twice the deflection. Only this closing piece does
            // that — doubling every piece swings past the point and the next one turns back,
            // which is the snake)
            segs.push(arc_piece(pos, h, 2.0 * deflect, dist));
            return segs;
        }
        // Part of the way round, and no further than the point itself lies, and the same way
        // as the piece before. Turning twice the deflection here would pass it.
        let chord = (dist * 0.6).clamp(1.0, 30.0);
        let turn = steer(side, way, deflect, chord);
        let s = arc_piece(pos, h, turn, chord);
        h = s.end_heading();
        pos = s.end();
        segs.push(s);
        let now = (end - pos).length();
        if now > closest - 0.05 {
            break;
        }
        closest = now;
    }
    if (end - pos).length() >= 0.4 {
        segs.push(closing_piece(pos, h, end));
    }
    segs
}

/// The last piece of a run: it lands on `end` and turns the way the point lies, whatever radius
/// that asks for. A closing piece is not turned round the other way to suit a chosen side - that
/// leaves the end of the join in mid-air - and a point almost exactly behind it is closed with a
/// straight, since the arc through that one is a loop of kilometres.
pub(super) fn closing_piece(pos: DVec2, h: f64, end: DVec2) -> crate::roads::Seg {
    let dist = (end - pos).length();
    let phi = crate::roads::heading_of(end - pos);
    let deflect = ang_delta(h, phi);
    if deflect.abs() * 2.0 > 340.0 {
        return crate::roads::Seg { start: pos, heading: phi, length: dist, radius: 0.0 };
    }
    arc_piece(pos, h, 2.0 * deflect, dist)
}

/// Whether `segs` really ends on `end`, arriving on heading `h_b`. A join is checked on this
/// rather than trusted: an arc built for the point but not the way in leaves a kink against the
/// next segment, which is what the panel's rotate shows.
pub(super) fn arrives(segs: &[crate::roads::Seg], end: DVec2, h_b: f64) -> bool {
    let Some(last) = segs.last() else { return false };
    (last.end() - end).length() < 0.02 && ang_delta(last.end_heading(), h_b).abs() < 0.5
}

/// A join shorter than this is closed with one straight piece: over a few centimetres there is
/// no room for a bend, and what a bend gives there is a knot.
pub(super) const SHORT_JOIN: f64 = 2.0;

/// The tightest radius a join's piece may have (m). Below it the piece is not a bend but a
/// knot: a path of a few centimetres curled round on itself, which reads as the wrong way.
/// A tight junction turn is a metre or two; a centimetre is not a path at all.
pub(super) const MIN_PIECE_RADIUS: f64 = crate::join::MIN_PIECE_RADIUS;

/// The most a piece may turn and still be a bend of at least `MIN_PIECE_RADIUS` across `chord`.
pub(super) fn most_turn(chord: f64) -> f64 {
    (2.0 * (chord / (2.0 * MIN_PIECE_RADIUS)).clamp(-1.0, 1.0).asin().to_degrees()).abs()
}

/// How far an intermediate piece turns. `way` is the way the run already goes (+1 right), and
/// the piece keeps it: it never turns back the other way, and it never turns further than the
/// point lies, so the next piece has no reason to reverse. A side the user chose is kept even
/// when the point lies the other way, which is the long way round.
pub(super) fn steer(side: Side, way: f64, deflect: f64, chord: f64) -> f64 {
    // (the whole of the way the point lies, not a slice of it: a slice leaves the heading
    // short, the chord walks past, and the next piece turns back — the snake)
    let toward = match side {
        Side::Auto => {
            if way * deflect > 0.0 { way * deflect.abs() } else { 0.0 }
        }
        s => s.sign() * deflect.abs().min(80.0),
    };
    toward.clamp(-most_turn(chord), most_turn(chord))
}

/// Two arcs that leave `start` on `h_a`, meet tangentially at a point in between, and arrive
/// at `end` on `h_b` - each arriving exactly in the way the next leaves, so the join has no
/// kink and both ways are kept. The meeting point is found by its own heading, taken in small
/// steps: a heading that puts the point in front of both ends is the one used, preferring the
/// widest radii.
///
/// A pair is only used when both of its arcs are real bends (`min_r` at least) and both are
/// longer than `min_len`: a pair of centimetre knots closes the join in geometry but is not a
/// path anyone can drive. The floors are lowered by [`connect_segs`] in turn, so a join that has
/// no wide answer still arrives exactly on its heading instead of stopping a few degrees short.
pub(super) fn s_join(start: DVec2, h_a: f64, end: DVec2, h_b: f64, side: Side) -> Option<Vec<crate::roads::Seg>> {
    s_join_with(start, h_a, end, h_b, side, MIN_PIECE_RADIUS, 1.0)
}

/// [`s_join`] with the radius and chord floors given. A biarc always exists for a pair of ends,
/// so with the floors lowered far enough this is the answer that cannot fail: it arrives on the
/// point and on `h_b` by construction.
pub(super) fn s_join_with(start: DVec2, h_a: f64, end: DVec2, h_b: f64, side: Side, min_r: f64, min_len: f64) -> Option<Vec<crate::roads::Seg>> {
    use crate::roads::{self, Seg};
    let (h_a, h_b) = (roads::norm_deg(h_a), roads::norm_deg(h_b));
    let v = end - start;
    let mut made: Vec<Vec<Seg>> = Vec::new();
    // (a finer sweep when the wide ones are barred: the meeting heading that puts both chords
    // in front of their ends is a narrow window at some angles)
    let fine = min_r < MIN_PIECE_RADIUS || min_len < 1.0;
    let (first, last, step_deg): (i32, i32, f64) = if fine {
        if v.length() < 8.0 { (-360, 360, 0.5) } else { (-180, 180, 1.0) }
    } else {
        (-36, 36, 5.0)
    };
    for step in first..=last {
        let hm = roads::norm_deg(h_a + step as f64 * step_deg as f64);
        let (t1, t2) = (ang_delta(h_a, hm), ang_delta(hm, h_b));
        if t1.abs() > 170.0 || t2.abs() > 170.0 {
            continue;
        }
        let u1 = roads::dir(roads::norm_deg(h_a + t1 * 0.5));
        let u2 = roads::dir(roads::norm_deg(hm + t2 * 0.5));
        let det = u1.x * u2.y - u1.y * u2.x;
        if det.abs() < 1e-6 {
            continue;
        }
        let a = (v.x * u2.y - v.y * u2.x) / det;
        let b = (u1.x * v.y - u1.y * v.x) / det;
        if !(a > min_len && b > min_len) {
            continue;
        }
        let r1 = if t1.abs() < 1e-4 { f64::MAX } else { a / (2.0 * (t1.to_radians() * 0.5).abs().sin()) };
        let r2 = if t2.abs() < 1e-4 { f64::MAX } else { b / (2.0 * (t2.to_radians() * 0.5).abs().sin()) };
        let narrow = r1.min(r2);
        // (a pair this tight is a knot, not a bend)
        if narrow < min_r {
            continue;
        }
        // (a side chosen is a side: this pair has to go that way round)
        if !side.allows(t1) || !side.allows(t2) {
            continue;
        }
        let mid = start + u1 * a;
        made.push(vec![arc_piece(start, h_a, t1, a), arc_piece(mid, hm, t2, b)]);
    }
    // (the same rule as a planned join: a stub-free pair first, then the one whose turn is most
    // evenly spread over its pieces. The widest meeting radius alone can leave one long gentle
    // arc and one centimetre doing all the turning, which is the stub this exists to avoid)
    crate::join::best(made, v.length())
}

/// The join that has to arrive on the next path's way, however tight its arcs: what `Complete
/// to` falls back on when the planned join lands a little off the point or the heading. It
/// tries the same kinds of candidate as [`connect_segs`] first, scored by [`crate::join::best`],
/// and only then lets the radii down as far as the pair needs. Even then no piece may be shorter
/// than `CURL`: a bend of half a metre is still a bend, but a five-centimetre arc is an invisible
/// curl written into the file. A line a few degrees out of the next segment's rotate is the kink
/// this exists to avoid, so when nothing usable arrives it answers None rather than that.
pub(super) fn forced_join(start: DVec2, h_a: f64, end: DVec2, h_b: f64, side: Side) -> Option<Vec<crate::roads::Seg>> {
    let chord = (end - start).length();
    // (no forced join may write a piece shorter than this into the file: below it the piece is
    // an invisible curl, not a bend anyone can drive)
    const CURL: f64 = 0.3;
    let usable = |segs: &Vec<crate::roads::Seg>| segs.iter().all(|s| s.length >= CURL);
    // (first the same kind of candidates `connect_segs` plans with: a very tight pair is not
    // the only answer, and on a nearly straight joint it is the wrong one. The best of them is
    // taken by the same scoring, so a retry cannot smuggle in a stub that the planned join
    // would have refused)
    let mut candidates: Vec<Vec<crate::roads::Seg>> = Vec::new();
    for f in [MIN_PIECE_RADIUS, 1.0, 0.6, 0.35, 0.2] {
        if let Some(planned) = crate::join::plan(start, h_a, end, h_b, side, f)
            && arrives(&planned, end, h_b)
            && usable(&planned)
        {
            candidates.push(planned);
        }
    }
    for (r, len) in [(MIN_PIECE_RADIUS, 1.0), (1.0, 0.3), (0.6, 0.1), (0.35, 0.05)] {
        if let Some(pair) = s_join_with(start, h_a, end, h_b, side, r, len)
            && arrives(&pair, end, h_b)
            && usable(&pair)
        {
            candidates.push(pair);
        }
    }
    if let Some(best) = crate::join::best(candidates, chord) {
        return Some(best);
    }
    // (nothing with a usable radius reaches the heading. Only now are the tight arcs let out,
    // and even then no piece may be shorter than `CURL`)
    for (r, len) in [(0.35, CURL), (0.2, CURL), (0.15, CURL), (0.1, CURL), (0.05, CURL)] {
        if let Some(pair) = s_join_with(start, h_a, end, h_b, side, r, len)
            && arrives(&pair, end, h_b)
            && usable(&pair)
        {
            return Some(pair);
        }
    }
    None
}

/// Pieces from `start` leaving on `h_a` and arriving at `end` on `h_b`. Every piece begins in
/// exactly the way the piece before it ended, so no join has a kink in it; the first leaves in
/// `h_a` and the last arrives in `h_b`.
///
/// One arc only when one arc can do both (an arc leaving on `h_a` arrives on `2 * phi - h_a`,
/// so meeting `h_b` is a coincidence of the geometry). Otherwise two arcs that meet tangentially
/// ([`s_join`]), and when the point is too far round for that, forward pieces that bring the way
/// round. The way the join leaves is never turned to make a single piece fit.
///
/// A join of a couple of metres or less is planned and checked like any other: a short gap
/// between two ways that cross needs two or three pieces, and one straight along the gap
/// arrived on its own angle instead of the next segment's. A straight on the gap is only the
/// last resort, for a pair of ends no bend of a usable radius can join.
///
/// `side` is the way round the user asked for. A left or right join only takes arcs that turn
/// that way, and its forward pieces turn that way, so the long way round a junction is not what
/// comes out when the short way was meant.
pub(super) fn connect_segs(start: DVec2, h_a: f64, end: DVec2, h_b: f64, side: Side) -> Vec<crate::roads::Seg> {
    let chord = (end - start).length();
    if chord < 1e-3 {
        return Vec::new();
    }
    // (the planned join: at most three pieces, all on one radius, leaving in `h_a` and arriving
    // in `h_b`. This is what keeps the turn spread over the whole gap. It is checked on the way
    // it actually ends - on the point and on the heading - because a piece that lands a few
    // degrees off is a kink against the next segment, which is exactly what the panel's rotate
    // then shows. A biarc (two arcs that meet tangentially) always has an answer for a pair of
    // ends, so it is asked with lower and lower floors until one lands properly, and the
    // stepping loop below is the very last resort)
    let floor = MIN_PIECE_RADIUS;
    // (a join whose ways cross - leave north, arrive at a point beside you still north - has no
    // answer on a wide radius at all, only on a tight one, so the floor is lowered in turn. Every
    // candidate is checked on the way it actually ends, because a piece that lands a few degrees
    // off is the kink the next segment's rotate then shows. A gap of a couple of metres or less
    // may not use a radius below `CLOSE_RADIUS`: there is no room for it, and the bend it makes
    // is the centimetre curl that reads as the wrong way)
    let allow = |r: f64| {
        let floor = if chord < 0.5 { CLOSE_RADIUS } else { 0.35 };
        r == 0.0 || r.abs() >= floor
    };
    let fits = |segs: &[crate::roads::Seg]| arrives(segs, end, h_b) && segs.iter().all(|q| allow(q.radius));
    // (the longest a planned join may be: a guard against a planner that loops for millions of
    // metres, not a curb on going round. A short gap between two ways that cross needs two or
    // three pieces several times longer than the gap, and a cap that was a multiple of the gap
    // threw exactly those away, leaving a straight that arrived on the wrong way)
    let cap = (chord * 20.0 + 50.0).min(500.0);
    let total = |p: &Vec<crate::roads::Seg>| p.iter().map(|s| s.length).sum::<f64>();
    // (every candidate that lands on the point and on the way is scored by `join::best`: a join
    // with no stub wins outright, and among those the one that goes least far round the junction
    // while spreading its turn over pieces long enough to drive. A final piece of a few
    // centimetres is exactly the jerk this is here to keep out, whatever radius it claims)
    let mut candidates: Vec<Vec<crate::roads::Seg>> = Vec::new();
    for f in [floor, 1.0, 0.6, 0.35, 0.2] {
        if let Some(planned) = crate::join::plan(start, h_a, end, h_b, side, f)
            && fits(&planned)
            && total(&planned) <= cap
        {
            candidates.push(planned);
        }
    }
    // (two arcs that meet tangentially, with the floors let down as far as a usable path allows:
    // a biarc answers for a pair of ends that no plain turn onto a circle does. These are scored
    // with the planned joins rather than kept as a fallback, since a biarc can be the even answer
    // when the tangent construction only manages a stub)
    for (r, len) in [(MIN_PIECE_RADIUS, 1.0), (1.0, 0.3), (0.6, 0.1), (0.35, 0.05)] {
        if let Some(pair) = s_join_with(start, h_a, end, h_b, side, r, len)
            && fits(&pair)
            && total(&pair) <= cap
        {
            candidates.push(pair);
        }
    }
    if let Some(best) = crate::join::best(candidates, chord) {
        // (a planner can still answer with a piece that turns most of a circle to move a couple
        // of metres sideways. When it does, the forward run is built as well and scored against
        // it: the run's pieces actually go on towards the point, rather than round it)
        if !crate::join::has_loop(&best) {
            return best;
        }
        let stepped = stepping_join(start, h_a, end, h_b, side);
        if fits(&stepped) && !stepped.is_empty() {
            if let Some(picked) = crate::join::best(vec![best.clone(), stepped], chord) {
                return picked;
            }
        }
        return best;
    }
    stepping_join(start, h_a, end, h_b, side)
}

/// The forward run: pieces that go on from `start` towards `end`, turning no further than the
/// point lies, and arriving on `h_b`. This is the last resort of [`connect_segs`], and also the
/// answer when the planner can only offer a loop.
pub(super) fn stepping_join(start: DVec2, h_a: f64, end: DVec2, h_b: f64, side: Side) -> Vec<crate::roads::Seg> {
    use crate::roads;
    let mut segs = Vec::new();
    let mut pos = start;
    let mut h = roads::norm_deg(h_a);
    let h_b = roads::norm_deg(h_b);
    let mut way = side.sign();
    // (a piece that does not bring the point nearer is going round it, and enough of those
    // wind the join into a ring. The last piece closes it instead)
    let mut closest = (end - start).length();
    for _ in 0..12 {
        let dist = (end - pos).length();
        if dist < 0.02 {
            return segs;
        }
        if dist < 0.5 {
            // (under half a metre a bend is a knot: one straight, whatever the next piece's angle)
            if dist >= 0.02 {
                segs.push(crate::roads::Seg { start: pos, heading: roads::heading_of(end - pos), length: dist, radius: 0.0 });
            }
            return segs;
        }
        if dist < SHORT_JOIN {
            // (short, but long enough to arrive in the next piece's way when a bend of a
            // usable radius does it. A straight along the gap is what left this piece on
            // its own angle instead of the next segment's)
            if let Some(done) = arrive_on(pos, h, end, h_b, side) {
                segs.extend(done);
                return segs;
            }
            if dist >= 0.05 {
                let phi = roads::heading_of(end - pos);
                let agrees = ang_delta(h, phi).abs() <= 8.0 && ang_delta(h, h_b).abs() <= 8.0;
                if segs.is_empty() {
                    segs.push(crate::roads::Seg { start: pos, heading: if agrees { h } else { phi }, length: dist, radius: 0.0 });
                } else if agrees {
                    segs.push(crate::roads::Seg { start: pos, heading: h, length: dist, radius: 0.0 });
                } else {
                    // (keep the way the previous piece arrived: a straight on the gap's own
                    // angle would kink against it)
                    let off = ang_delta(h, phi).clamp(-MAX_DEFLECT, MAX_DEFLECT);
                    segs.push(arc_piece(pos, h, 2.0 * off, dist));
                }
            }
            return segs;
        }
        let phi = roads::heading_of(end - pos);
        let deflect = ang_delta(h, phi);
        if way == 0.0 && deflect.abs() > 1.0 {
            way = deflect.signum();
        }
        // (one arc: its chord must lie at half its turn, and it must turn into `h_b`)
        let turn = ang_delta(h, h_b);
        if turn.abs() <= 140.0 && side.allows(turn) && ang_delta(roads::norm_deg(h + turn * 0.5), phi).abs() <= 3.0 && (turn.abs() < 1e-4 || dist / (2.0 * (turn.to_radians() * 0.5).abs().sin()) >= MIN_PIECE_RADIUS) {
            segs.push(arc_piece(pos, h, turn, dist));
            return segs;
        }
        if let Some(two) = s_join(pos, h, end, h_b, side) {
            segs.extend(two);
            return segs;
        }
        // (too far round for either: go on the same way, and not past where the point lies,
        // or the next piece turns back and the run snakes)
        let chord = (dist * 0.6).clamp(1.0, 30.0);
        let turn = steer(side, way, deflect, chord);
        let s = arc_piece(pos, h, turn, chord);
        h = s.end_heading();
        pos = s.end();
        segs.push(s);
        let now = (end - pos).length();
        if now > closest - 0.05 {
            break;
        }
        closest = now;
    }
    if (end - pos).length() >= 0.4 {
        if let Some(done) = arrive_on(pos, h, end, h_b, side) {
            segs.extend(done);
        } else {
            segs.push(closing_piece(pos, h, end));
        }
    }
    segs
}

/// Pieces that leave `pos` on `h` and arrive at `end` on `h_b`, when a bend of at least
/// [`CLOSE_RADIUS`] can do it. None when the only way onto that heading would be a knot.
/// One arc when the point lies on it, otherwise the two arcs of [`s_join`].
pub(super) fn arrive_on(pos: DVec2, h: f64, end: DVec2, h_b: f64, side: Side) -> Option<Vec<crate::roads::Seg>> {
    let dist = (end - pos).length();
    if dist < 0.5 {
        return None;
    }
    let turn = ang_delta(h, h_b);
    let radius = if turn.abs() < 1e-3 { f64::MAX } else { dist / (2.0 * (turn.to_radians() * 0.5).abs().sin()) };
    if turn.abs() <= 140.0 && side.allows(turn) && radius >= CLOSE_RADIUS {
        let piece = arc_piece(pos, h, turn, dist);
        // (the arc only counts when it actually ends on the point, not merely near its direction)
        if (piece.end() - end).length() < 0.02 {
            return Some(vec![piece]);
        }
    }
    s_join(pos, h, end, h_b, side)
}

/// The tightest radius a short join may use to arrive on the next piece's heading (m).
/// A metre of path can turn onto the next segment; a few centimetres curled round cannot.
pub(super) const CLOSE_RADIUS: f64 = 1.0;

/// `template` laid along `seg`, starting at height `z0`. The seg is an arc (or a straight) of
/// a known way out, turn and length, so it is written as it is: no fitting, and no fallback
/// that would break the way the next piece is to begin.
pub(super) fn lay_seg(template: &Path, s: &crate::roads::Seg, z0: f64) -> Path {
    let mut q = template.clone();
    q.v[0] = s.start.x as f32;
    q.v[1] = s.start.y as f32;
    q.v[2] = z0 as f32;
    q.v[3] = s.heading as f32;
    q.v[4] = s.radius as f32;
    q.v[5] = s.length as f32;
    let edges = (s.end() - s.start).length();
    // (a piece never becomes a loop: if what came out is far longer than the gap it spans,
    // a straight to the same point is written instead)
    if !q.length().is_finite() || q.length() > edges * 4.0 + 8.0 {
        q.v[3] = s.heading as f32;
        q.v[4] = 0.0;
        q.v[5] = edges.max(0.05) as f32;
    }
    q
}
/// What the last piece of a join ends at.
pub(super) enum PieceEnd {
    /// A free end: seated on the object's surface where the mesh has one.
    Surface,
    /// Another path's end: its height and its rise, exactly.
    At { z: f64, slope: f64 },
}

/// `template`'s shape laid along `segs`, beginning at `a` with the rise `s_a` there. For a free
/// end the pieces between sit on the surface, so a join follows the deck rather than cutting
/// through it; for another path's end the rise is spread along the join, and the last piece
/// lands on that end's height and rise exactly. `inherit`: the first piece keeps the template's
/// own rules (a drag of an end, rather than a new piece added beside it).
pub(super) fn lay_join(template: &Path, a: DVec3, s_a: f64, segs: &[crate::roads::Seg], end: PieceEnd, inherit: bool, tris: &[f32]) -> Vec<Path> {
    let n = segs.len();
    let mut out: Vec<Path> = Vec::new();
    let mut z = a.z;
    // (a join to another path's end spreads its rise over the whole join: the last piece
    // alone cannot carry a kerb's rise when it is ten centimetres long, and the 130% grade
    // that asked for is not a path. Each piece ends where its share of the length puts it)
    let at = match end {
        PieceEnd::At { z, slope } => Some((z, slope)),
        PieceEnd::Surface => None,
    };
    let total: f64 = segs.iter().map(|s| s.length).sum();
    let mut cum = 0.0;
    for (k, seg) in segs.iter().enumerate() {
        let start_z = if k == 0 { a.z } else { z };
        let mut q = lay_seg(template, seg, start_z);
        if k == 0 && inherit {
            q.blocks = template.blocks.clone();
            q.crossing_problem = template.crossing_problem;
        } else {
            q.blocks.clear();
            q.crossing_problem = false;
        }
        q.light = template.light;
        let want = surface_z(tris, seg.end());
        cum += q.length();
        if let Some((z_target, slope)) = at {
            if k + 1 == n {
                // (the end is where the other path's is, at its rise: a footway joined to the
                // next footway takes its height and its slope exactly, however short this
                // piece is. The rise has been spread along the join, so the last piece lands
                // on that height with a sane grade instead of taking the whole climb at its
                // own end)
                q.set_end_height_and_slope(z_target, slope);
            } else if total > 0.03 {
                let zk = a.z + (z_target - a.z) * (cum / total).clamp(0.0, 1.0);
                // (both slopes of one piece become its own share of the rise, so the next
                // piece begins where this one ended, in height as in position)
                let l = q.length().max(1e-6);
                let rise = (zk - q.start().z) / l;
                if k == 0 {
                    // (the first piece still leaves at the rise the path before it has: the
                    // join meets that path without a step in grade. Its share of the climb
                    // goes into its end slope, so it still ends at the interpolated height)
                    q.v[6] = s_a as f32;
                    q.v[7] = (2.0 * rise - s_a) as f32;
                } else {
                    q.v[6] = rise as f32;
                    q.v[7] = rise as f32;
                }
            } else {
                // (a join of a few centimetres has no length to spread a rise over. The whole
                // rise is carried straight across - steep, but the two pieces then agree in
                // height, which is what makes them one line: `MAX_RISE` is not applied here,
                // since a clamped rise is exactly what left the end short of the next path)
                let rise = ((z_target - a.z) / total.max(1e-6)) as f32;
                q.v[6] = rise;
                q.v[7] = rise;
            }
        } else if k + 1 == n {
            // (`PieceEnd::Surface` stays as it was: a free end is seated on the deck, and
            // `MAX_RISE` keeps a short piece from standing on end)
            match want {
                Some(z) => climb_to(&mut q, z),
                None => {
                    q.v[6] = s_a as f32;
                    q.v[7] = s_a as f32;
                }
            }
        } else if k == 0 {
            // (the first piece leaves at the rise the path had, and still lands on the deck)
            let l = q.length();
            let z1 = want.unwrap_or(a.z + s_a * l);
            q.v[6] = s_a as f32;
            let mut end_rise = if l >= SHORT_JOIN { 2.0 * (z1 - a.z) / l - s_a } else { s_a };
            end_rise = end_rise.clamp(-MAX_RISE, MAX_RISE);
            q.v[7] = end_rise as f32;
        } else if let Some(z1) = want {
            climb_to(&mut q, z1);
        }
        z = q.end().z;
        out.push(q);
    }
    out
}

/// A path carried on from the end of path `i`: it leaves in the way that one arrives, at
/// the same rise, on the same radius, a short piece (not a copy of a kilometre-long path,
/// and not straightened — a straight piece is only what the previous one already was).
/// None when `i` is not a path (a plain piece of ten metres is added instead).
pub(super) fn continue_path(crossing: &mut Crossing, i: Option<usize>) -> Option<usize> {
    let q = match i.and_then(|i| crossing.paths.get(i)).cloned() {
        Some(p) => {
            let end = p.end();
            let c = p.curve();
            let heading = c.heading_at(c.length.max(0.0));
            let rise = p.slope_end();
            let mut q = p.clone();
            q.v[0] = end.x as f32;
            q.v[1] = end.y as f32;
            q.v[2] = end.z as f32;
            q.v[3] = heading as f32;
            // (the radius stays: zeroing it made the next piece a straight line that no
            // longer followed the one it came from)
            q.v[5] = (p.length().clamp(8.0, 15.0)) as f32;
            q.v[6] = rise as f32;
            q.v[7] = rise as f32;
            q.v[11] = TURN_NONE as f32;
            q.blocks.clear();
            q.crossing_problem = false;
            q
        }
        None => Path::default(),
    };
    crossing.paths.push(q);
    Some(crossing.paths.len() - 1)
}

/// Move one end to `q` and put it on the object's surface: the end sits where the deck is, and
/// the rise between the two ends is what the path climbs at. A drag that only kept the height
/// the end already had left a path floating over the deck or sunk into it.
pub(super) fn move_end_on_surface(crossing: &mut Crossing, i: usize, at_end: bool, q: DVec2, tris: &[f32], hint: Option<f64>) {
    if at_end {
        move_end(crossing, i, at_end, q);
        let Some(p) = crossing.paths.get_mut(i) else { return };
        // (the dragged end takes the deck's height, at one grade)
        if let Some(z) = surface_z(tris, p.end().truncate()).or(hint) {
            climb_to(p, z);
        }
    } else {
        // (the far end stays where it is, at its own height: the start is put on the deck and
        // the rise is set so the end does not move)
        move_end(crossing, i, at_end, q);
        let Some(p) = crossing.paths.get_mut(i) else { return };
        let (end_z, end_rise) = (p.end().z, p.slope_end() as f64);
        let Some(z) = surface_z(tris, p.start().truncate()).or(hint) else { return };
        p.v[2] = z as f32;
        let l = p.length();
        if l > 1e-3 {
            let rise = (2.0 * (end_z - z) / l - end_rise).clamp(-MAX_RISE, MAX_RISE);
            p.v[6] = rise as f32;
        }
    }
}

/// Move one end to `q`, keeping the way the path runs at the other end and the rise it
/// leaves with, and keeping this end's height. The point then stays where the cursor put
/// it, and the piece still meets the path it was carried on from.
pub(super) fn move_end(crossing: &mut Crossing, i: usize, at_end: bool, q: DVec2) {
    let Some(p) = crossing.paths.get(i) else { return };
    let (hold, slope, z) = if at_end {
        (p.heading(), p.slope_start(), p.end().z)
    } else {
        let c = p.curve();
        (c.heading_at(c.length.max(0.0)), p.slope_start(), p.start().z)
    };
    drag_end(crossing, i, at_end, q);
    let Some(p) = crossing.paths.get_mut(i) else { return };
    if at_end {
        p.fit_start_tangent(hold);
        // (a point behind the path would be a loop of kilometres: a straight piece to the
        // cursor instead, still at the same height)
        let chord = (p.end().truncate() - p.start().truncate()).length();
        if !p.length().is_finite() || p.length() > chord * 4.0 + 40.0 {
            p.v[4] = 0.0;
            p.set_end(DVec3::new(q.x, q.y, z));
        }
        let l = p.length();
        p.v[6] = slope as f32;
        if l > 1e-3 {
            p.v[7] = (2.0 * (z - p.start().z) / l - slope) as f32;
        }
    } else {
        p.fit_end_tangent(hold);
        let chord = (p.end().truncate() - p.start().truncate()).length();
        if !p.length().is_finite() || p.length() > chord * 4.0 + 40.0 {
            p.v[4] = 0.0;
            p.set_start(DVec3::new(q.x, q.y, z));
        }
        p.set_start_height_and_slope(z, slope);
    }
}
