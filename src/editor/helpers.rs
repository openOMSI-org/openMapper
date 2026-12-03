//! Free helpers the editor's methods share: junction plates and joins, road heights and the
//! ground under them, AI path chains, grips and the crossing paths' overlay.

use super::*;

/// A shaded ball (the light from above and a little aside), for the grips.
pub(super) fn ball(out: &mut Vec<OverlayPoint>, c: DVec3, r: f64, color: [f32; 4]) {
    let (rows, cols) = (8, 14);
    let light = DVec3::new(0.35, -0.45, 0.82).normalize();
    let at = |i: usize, j: usize| {
        let (lat, lon) = (std::f64::consts::PI * i as f64 / rows as f64, std::f64::consts::TAU * j as f64 / cols as f64);
        let n = DVec3::new(lat.sin() * lon.cos(), lat.sin() * lon.sin(), lat.cos());
        let k = (0.5 + 0.5 * n.dot(light).max(0.0)) as f32;
        OverlayPoint { pos: c + n * r, color: [color[0] * k, color[1] * k, color[2] * k, 1.0] }
    };
    for i in 0..rows {
        for j in 0..cols {
            let (a, b, c2, d) = (at(i, j), at(i, j + 1), at(i + 1, j), at(i + 1, j + 1));
            out.extend([a, b, c2, b, d, c2]);
        }
    }
}

/// Join two road ends that were cut back for a junction that turned out to have only these
/// two (the others too short to keep): a smooth piece of the first one's road between them.
/// A new junction's options from its roads' styles: lights if any road asks for them, a
/// zebra on every arm if any road does.
/// A spline end as recorded when it was laid: the same if its spline is still there, else the
/// free end lying where it was (its spline was cut back at its other end and made anew).
pub(super) fn relocate_end(doc: &Document, e: (TileKey, i64, bool), at: Option<(DVec2, f64)>) -> Option<(TileKey, i64, bool)> {
    if doc.spline(e.0, e.1).is_some() {
        return Some(e);
    }
    // (several roads end at one node: the one running the same way there)
    let (at, heading) = at?;
    let same = |h: f64| (roads::norm_deg(h - heading + 180.0) - 180.0).abs() < 3.0;
    for (k, t) in &doc.tiles {
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(*k));
            // (an end is found as the same kind of end: a start stays a start)
            if !e.2 && s.prev_id == 0 && (c.point_at(0.0).truncate() - at).length() < 0.05 && same(c.heading_at(0.0)) {
                return Some((*k, s.id, false));
            }
            if e.2 && s.next_id == 0 && (c.end_point().truncate() - at).length() < 0.05 && same(c.heading_at(s.length)) {
                return Some((*k, s.id, true));
            }
        }
    }
    None
}

pub(super) fn style_options(doc: &Document, styles: &crate::road_maker::Styles, arms: &[crate::junction::Arm], centre: DVec3) -> crate::junction::Options {
    let st: Vec<crate::road_maker::JunctionStyle> = arms.iter().filter_map(|a| doc.spline(a.key, a.id)).map(|s| styles.get(&s.file)).collect();
    let mut o = crate::junction::Options { lights: st.iter().any(|s| s.lights), ..Default::default() };
    if st.iter().any(|s| s.crossings) {
        o.crossings = arm_ends_world(doc, arms).iter().map(|e| roads::heading_of(e.truncate() - centre.truncate())).collect();
    }
    o
}

/// A bus pocket's taper: metres cut back each side per metre the width changes (1:6 over both).
pub(super) const POCKET_TAPER: f64 = 3.0;

/// How much wider (half width, m) the road of one arm is than the other's, if the roads
/// differ enough to need a taper between them.
pub(super) fn width_step(doc: &Document, assets: &mut Assets, a: &crate::junction::Arm, b: &crate::junction::Arm) -> Option<f64> {
    // (the drawn extent either side of the road's middle, as the map sees it: a mirrored
    // spline is turned round)
    let extent = |assets: &mut Assets, arm: &crate::junction::Arm| -> Option<(f64, f64)> {
        let s = doc.spline(arm.key, arm.id)?;
        let m = assets.spline(&s.file)?;
        if !(m.joinable() && !m.is_track()) {
            return None;
        }
        let (lo, hi) = crate::pocket::extent(&m).unwrap_or((-m.half_width, m.half_width));
        let (lo, hi) = (lo as f64, hi as f64);
        Some(if s.mirror { (-hi, -lo) } else { (lo, hi) })
    };
    let (ea, eb) = (extent(assets, a)?, extent(assets, b)?);
    let step = (ea.0 - eb.0).abs().max((ea.1 - eb.1).abs());
    (step >= 0.25).then_some(step)
}

/// How far each of two roads of different width is cut back for the plate that tapers from
/// one to the other (a taper of 1:10 on each side).
pub(super) fn taper_back(step: f64) -> f64 {
    taper_back_by(step, 5.0)
}

pub(super) fn taper_back_by(step: f64, ratio: f64) -> f64 {
    (step * ratio).clamp(6.0, 30.0)
}

/// How far the road runs from its end `at_end` of spline `id` along its chain, up to a limit
/// far past any taper (m).
pub(crate) fn reach_along(doc: &Document, k: TileKey, id: i64, at_end: bool) -> f64 {
    let (mut cur, mut total) = ((k, id, at_end), 0.0);
    for _ in 0..8 {
        let Some(s) = doc.spline(cur.0, cur.1) else { break };
        total += s.length;
        if total > 60.0 {
            break;
        }
        // (on from the other end of this piece)
        let next = if cur.2 { s.prev_id } else { s.next_id };
        match doc.find_spline(next) {
            Some((nk, n)) => cur = (nk, n.id, n.next_id == cur.1),
            None => break,
        }
    }
    total
}

/// The far end of the chain of splines running on from one end of a spline (`x`: tile, id,
/// that end is its end): how far it runs and where it stops.
pub(super) fn chain_far_end(doc: &Document, x: (TileKey, i64, bool)) -> Option<(f64, DVec2)> {
    let (mut cur, mut total) = (x, 0.0);
    for _ in 0..16 {
        let s = doc.spline(cur.0, cur.1)?;
        total += s.length;
        let next = if cur.2 { s.prev_id } else { s.next_id };
        match doc.find_spline(next) {
            Some((nk, n)) => cur = (nk, n.id, n.next_id == cur.1),
            None => {
                let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(cur.0));
                return Some((total, if cur.2 { c.point_at(0.0) } else { c.end_point() }.truncate()));
            }
        }
    }
    None
}

/// The shortest piece of road left between two junctions (m): nearer, they are made one. A
/// few metres of road between two plates looked like a junction cut off between two others.
pub(super) const SHORTEST_BETWEEN_JUNCTIONS: f64 = 10.0;

/// One of openMapper's junctions that the road running on from `x` ends at, when that road
/// would be cut back (`back`) to less than [`SHORTEST_BETWEEN_JUNCTIONS`]: a junction made just
/// beside one made before. Cut back to nothing, the road between them was taken away, and both
/// were left with two arms and made into bends (#152); to a few metres, a sliver of road stood
/// between the two plates.
pub(super) fn plate_beside(doc: &Document, assets: &mut Assets, content: &Path, x: (TileKey, i64, bool), back: f64) -> Option<(TileKey, i64)> {
    let (len, far) = chain_far_end(doc, x)?;
    if len >= back + SHORTEST_BETWEEN_JUNCTIONS {
        return None;
    }
    for (k, t) in &doc.tiles {
        for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file)) {
            if (tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1]) - far).length() > 150.0 {
                continue;
            }
            let Some((abs, helpers)) = plate_helpers(content, assets, &o.file) else { continue };
            if selection::helper_points(doc, *k, o.id, abs, &helpers).iter().any(|(p, _)| (p.truncate() - far).length() < 1.5) {
                return Some((*k, o.id));
            }
        }
    }
    None
}

/// Make ready a junction to take in roads meeting just beside it at `at`: its middle moved
/// halfway there, so the old arms and the new lie round it alike. Gives back the arms it
/// holds now (it is found again by them when it is made anew; its helpers move with it).
pub(super) fn fold_into_plate(doc: &mut Document, assets: &mut Assets, content: &Path, k: TileKey, id: i64, at: DVec3) -> Vec<crate::junction::Arm> {
    let Some(file) = doc.object(k, id).map(|o| o.file.clone()) else { return Vec::new() };
    let Some((abs, helpers)) = plate_helpers(content, assets, &file) else { return Vec::new() };
    let pts = selection::helper_points(doc, k, id, abs, &helpers);
    let mut held: Vec<crate::junction::Arm> = Vec::new();
    for a in selection::arms_of(doc, &pts) {
        if let Some((ak, sid, at_end)) = selection::free_end_at(doc, a.pos.truncate()) {
            if !held.iter().any(|x| x.id == sid && x.at_end == at_end) {
                held.push(crate::junction::Arm { key: ak, id: sid, at_end });
            }
        }
    }
    let org = tile_origin(k);
    if let Some(t) = doc.tiles.get_mut(&k) {
        if let Some(o) = t.tile.objects.iter_mut().find(|o| o.id == id) {
            let mid = (org + DVec2::new(o.pos[0], o.pos[1]) + at.truncate()) * 0.5;
            o.pos[0] = mid.x - org.x;
            o.pos[1] = mid.y - org.y;
        }
        t.touch_content();
    }
    held
}

/// Join the two arms left of a junction: roads of different width get a plate that tapers
/// from the one to the other (as a junction of two roads), else a bend of the first's type.
/// Gives back whether the plate was laid (false: the ends are only joined by a bend).
pub(super) fn join_two(doc: &mut Document, assets: &mut Assets, adapt: bool, follow: bool, content: &Path, asphalt: Option<&Path>, a: &crate::junction::Arm, b: &crate::junction::Arm) -> bool {
    if adapt && width_step(doc, assets, a, b).is_some() {
        let ends = arm_ends_world(doc, &[*a, *b]);
        if ends.len() == 2 {
            let centre = (ends[0] + ends[1]) * 0.5;
            match crate::junction::make_with(doc, assets, content, asphalt, centre, &[*a, *b], &crate::junction::Options::default()) {
                Ok(_) => {
                    if follow {
                        let reach = crate::junction::reach(doc, assets, centre, &[*a, *b]).max(4.0);
                        conform_disc(doc, centre, reach, &ends);
                    }
                    return true;
                }
                Err(e) => log::warn!("road adapter: {e}"),
            }
        }
    }
    join_arms(doc, a, b);
    false
}

pub(super) fn join_arms(doc: &mut Document, a: &crate::junction::Arm, b: &crate::junction::Arm) {
    let end = |arm: &crate::junction::Arm| -> Option<(DVec3, f64, String, f64)> {
        let s = doc.spline(arm.key, arm.id)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(arm.key));
        let at = if arm.at_end { s.length } else { 0.0 };
        // heading towards the gap, and the gradient going that way
        let h = if arm.at_end { c.heading_at(at) } else { c.heading_at(at) + 180.0 };
        let g = c.slope_at(at) * 100.0 * if arm.at_end { 1.0 } else { -1.0 };
        Some((c.point_at(at), roads::norm_deg(h), s.file.clone(), g))
    };
    let (Some((pa, ha, file, ga)), Some((pb, hb, _, gb))) = (end(a), end(b)) else { return };
    let Some(segs) = roads::biarc(pa.truncate(), ha, pb.truncate(), roads::norm_deg(hb + 180.0)).or_else(|| roads::straight(pa.truncate(), pb.truncate()).map(|s| vec![s])) else { return };
    let total: f64 = segs.iter().map(|s| s.length).sum::<f64>().max(0.01);
    let mut ids = Vec::new();
    let mut acc = 0.0;
    for sg in &segs {
        let z0 = pa.z + (pb.z - pa.z) * acc / total;
        acc += sg.length;
        let z1 = pa.z + (pb.z - pa.z) * acc / total;
        let k = tile_of(sg.start);
        if !doc.tiles.contains_key(&k) {
            return;
        }
        let id = doc.new_id();
        let org = tile_origin(k);
        let t0 = if ids.is_empty() { ga } else { (z1 - z0) / sg.length.max(0.01) * 100.0 };
        let t1 = if acc >= total - 1e-6 { -gb } else { (z1 - z0) / sg.length.max(0.01) * 100.0 };
        let sp = MapSpline {
            file: file.clone(),
            id,
            pos: [sg.start.x - org.x, sg.start.y - org.y, z0],
            heading: sg.heading,
            length: sg.length,
            radius: sg.radius,
            grad_start: t0,
            grad_end: t1,
            delta_h: Some(z1 - z0),
            is_h: true,
            ..Default::default()
        };
        let t = doc.tiles.get_mut(&k).unwrap();
        t.tile.splines.push(sp);
        t.touch_content();
        ids.push((k, id));
    }
    // link the chain: a's end -> new pieces -> b's end
    let set = |doc: &mut Document, k: TileKey, id: i64, at_end: bool, other: i64| {
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id) {
                if at_end { s.next_id = other } else { s.prev_id = other }
            }
            t.touch_content();
        }
    };
    for (i, (k, id)) in ids.iter().enumerate() {
        let prev = if i == 0 { a.id } else { ids[i - 1].1 };
        let next = if i + 1 == ids.len() { b.id } else { ids[i + 1].1 };
        set(doc, *k, *id, false, prev);
        set(doc, *k, *id, true, next);
    }
    set(doc, a.key, a.id, a.at_end, ids[0].1);
    set(doc, b.key, b.id, b.at_end, ids[ids.len() - 1].1);
}

/// Keep the entry points' records in step with their objects.
/// The angles that tilt an object facing `heading` at `at` to the ground under it: its
/// forward and right axes, as the view turns them, climbing as the ground climbs along them
/// (sampled 2 m either side; the signs found by trying, so they follow OMSI's convention).
pub fn lean_rotation(heading: f64, ground: &dyn Fn(DVec2) -> f64, at: DVec2) -> [f64; 3] {
    let axes = |rot: [f64; 3]| {
        let m = object_matrix(DVec3::ZERO, rot);
        (m.transform_vector3(glam::Vec3::Y).as_dvec3(), m.transform_vector3(glam::Vec3::X).as_dvec3())
    };
    let (f0, r0) = axes([heading, 0.0, 0.0]);
    let grade = |d: DVec3| {
        let d = d.truncate().normalize_or_zero();
        (ground(at + d * 2.0) - ground(at - d * 2.0)) / 4.0
    };
    let (gf, gr) = (grade(f0), grade(r0));
    let (a, b) = (gf.atan().to_degrees(), gr.atan().to_degrees());
    let rise = |v: DVec3| v.z / v.truncate().length().max(1e-9);
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .into_iter()
        .map(|(s1, s2)| [heading, s1 * a, s2 * b])
        .min_by(|x, y| {
            let err = |rot: [f64; 3]| {
                let (f, r) = axes(rot);
                (rise(f) - gf).abs() + (rise(r) - gr).abs()
            };
            err(*x).total_cmp(&err(*y))
        })
        .unwrap()
}

pub fn sync_entry_points(doc: &mut Document) {
    // (nothing names an entry point: the walk of the whole map is not worth making, and a move
    // of a big selection makes it every frame)
    if doc.global.entry_points.is_empty() {
        doc.global_dirty = true;
        return;
    }
    // (each IDCode's place and tile read once: a map of a hundred thousand objects walked for
    // every entry point is what a grab of them answered with)
    let mut at: std::collections::HashMap<i64, (TileKey, usize)> = std::collections::HashMap::new();
    for (k, t) in &doc.tiles {
        for (i, o) in t.tile.objects.iter().enumerate() {
            at.insert(o.id, (*k, i));
        }
    }
    let groups: std::collections::HashMap<TileKey, i32> = doc.order.iter().enumerate().map(|(i, k)| (*k, i as i32)).collect();
    let mut eps = std::mem::take(&mut doc.global.entry_points);
    for e in &mut eps {
        let Some((k, i)) = at.get(&e.object_id).copied() else { continue };
        let Some(o) = doc.tiles.get(&k).and_then(|t| t.tile.objects.get(i)) else { continue };
        e.index = i as i32;
        e.pos = [o.pos[0], o.pos[1], o.pos[2]];
        let h = (o.rot[0] / 2.0).to_radians();
        e.quat = [0.0, h.sin(), 0.0, h.cos()];
        e.group = groups.get(&k).copied().unwrap_or(0);
    }
    doc.global.entry_points = eps;
    doc.global_dirty = true;
}

/// The tiles a sample of the map-wide grid (tile × 60 + i) belongs to along one axis.
pub(super) fn owners(g: i64, n: i64) -> Vec<i64> {
    if g.rem_euclid(n) == 0 { vec![g.div_euclid(n), g.div_euclid(n) - 1] } else { vec![g.div_euclid(n)] }
}

/// A terrain sample on the map-wide grid.
pub(crate) fn world_sample(doc: &Document, gx: i64, gy: i64, n: i64) -> Option<f32> {
    for tx in owners(gx, n) {
        for ty in owners(gy, n) {
            if let Some(t) = doc.tiles.get(&(tx as i32, ty as i32)) {
                let (i, j) = ((gx - tx * n) as usize, (gy - ty * n) as usize);
                return Some(t.terrain.height_at(i, j));
            }
        }
    }
    None
}

/// The ground under an outline (`lo`..`hi` in the frame of something at `centre` turned
/// `heading`) made `level`, blending into the ground about over 3 m.
pub(super) fn level_ground(doc: &mut Document, hist: &mut History, centre: DVec2, heading: f64, (lo, hi): (Vec3, Vec3), level: f64) {
    const MARGIN: f64 = 3.0;
    let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
    let n = (TERRAIN_SAMPLES - 1) as i64;
    let inv = object_matrix(DVec3::ZERO, [heading, 0.0, 0.0]).inverse();
    let r = ((hi.x - lo.x).hypot(hi.y - lo.y) as f64) * 0.5 + MARGIN + DVec2::new(((lo.x + hi.x) * 0.5) as f64, ((lo.y + hi.y) * 0.5) as f64).length();
    let (gx0, gx1) = (((centre.x - r) / cell).floor() as i64, ((centre.x + r) / cell).ceil() as i64);
    let (gy0, gy1) = (((centre.y - r) / cell).floor() as i64, ((centre.y + r) / cell).ceil() as i64);
    for gy in gy0..=gy1 {
        for gx in gx0..=gx1 {
            let p = DVec2::new(gx as f64 * cell, gy as f64 * cell) - centre;
            let l = inv.transform_point3(Vec3::new(p.x as f32, p.y as f32, 0.0));
            // how far outside the outline (0 inside)
            let dx = (lo.x - l.x).max(l.x - hi.x).max(0.0) as f64;
            let dy = (lo.y - l.y).max(l.y - hi.y).max(0.0) as f64;
            let out = dx.hypot(dy);
            if out >= MARGIN {
                continue;
            }
            let Some(h) = world_sample(doc, gx, gy, n) else { continue };
            let t = out / MARGIN;
            let w = 1.0 - t * t * (3.0 - 2.0 * t);
            set_world_sample(doc, hist, gx, gy, n, (h as f64 + (level - h as f64) * w) as f32);
        }
    }
}

/// Set a sample of the map-wide grid in every tile that has it (edges are shared).
pub(crate) fn set_world_sample(doc: &mut Document, hist: &mut History, gx: i64, gy: i64, n: i64, h: f32) {
    let txs = owners(gx, n);
    let tys = owners(gy, n);
    for &tx in &txs {
        for &ty in &tys {
            let key = (tx as i32, ty as i32);
            if !doc.tiles.contains_key(&key) {
                continue;
            }
            hist.touch_tile(doc, key);
            let t = doc.tiles.get_mut(&key).unwrap();
            let i = (gx - tx * n) as usize;
            let j = (gy - ty * n) as usize;
            let s = TERRAIN_SAMPLES;
            if i < s && j < s {
                t.terrain.heights[j * s + i] = h;
                t.touch_terrain();
            }
        }
    }
}

/// The heights of a planned road at the joints of its pieces, (height, gradient %): the
/// ground's, smoothed along the road (so it climbs hills instead of cutting through them),
/// from `z0` at the start to `z1` at the end, no steeper than 10 %.
/// An even climb from `z0` to `z1` (a road that keeps its height: a bridge, an embankment).
pub(super) fn even_profile(pieces: &[Seg], z0: f64, z1: f64) -> Vec<(f64, f64)> {
    let total = roads::total_length(pieces).max(0.1);
    let g = (z1 - z0) / total * 100.0;
    let mut acc = 0.0;
    let mut out = vec![(z0, g)];
    for p in pieces {
        acc += p.length;
        out.push((z0 + (z1 - z0) * acc / total, g));
    }
    out
}

/// The topmost surface under `p`: an object's face, or a road's ribbon (and the reach beside
/// its edge), else the ground. A wall, a fence and an AI path are not a surface.
pub(super) fn cover_z(doc: &Document, assets: &mut Assets, hide_roads: bool, p: DVec2) -> f64 {
    let ground = doc.ground(p);
    let mut best = ground;
    let origin = DVec3::new(p.x, p.y, ground + 80.0);
    let down = DVec3::new(0.0, 0.0, -1.0);
    let ov = Vec3::ZERO;
    let dv = down.as_vec3();
    let span = tile_size();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        if (org + DVec2::splat(span * 0.5) - p).length() > span {
            continue;
        }
        for ob in &t.tile.objects {
            let Some(model) = assets.object(&ob.file) else { continue };
            if model.parts.is_empty() || model.technical {
                continue;
            }
            let world = doc.object_world(*k, ob, model.abs_height);
            if (world.truncate() - p).length() > model.radius() as f64 + 2.0 {
                continue;
            }
            let m = object_matrix(world - origin, ob.rot);
            if let Some(h) = model.parts.iter().filter_map(|part| omsi_geometry::ray_mesh(ov, dv, &part.mesh, &m)).reduce(f32::min) {
                let z = origin.z + down.z * h as f64;
                if z > best {
                    best = z;
                }
            }
        }
        if hide_roads {
            continue;
        }
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            if (org + DVec2::new(s.pos[0], s.pos[1]) - p).length() > s.length + 40.0 {
                continue;
            }
            let Some(model) = assets.spline(&s.file) else { continue };
            if model.is_ai_path() {
                continue;
            }
            let (sx0, sx1, top, standing) = model.surface_span();
            if standing {
                continue;
            }
            let (x0, x1) = if s.mirror { (-(sx1 as f64), -(sx0 as f64)) } else { (sx0 as f64, sx1 as f64) };
            let Some((along, beside)) = selection::on_spline(s, org, p) else { continue };
            let lo = x0.min(x1) - EDGE_REACH;
            let hi = x0.max(x1) + EDGE_REACH;
            if beside < lo || beside > hi {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(s, org);
            let z = c.point_at(along).z + top as f64;
            if z > best {
                best = z;
            }
        }
    }
    best
}

pub(super) fn road_profile(pieces: &[Seg], z0: f64, z1: f64, at: &mut dyn FnMut(DVec2) -> f64, limit_slope: bool) -> Vec<(f64, f64)> {
    let mut nodes = vec![0.0];
    let mut where_at = vec![pieces.first().map(|p| p.start).unwrap_or(DVec2::ZERO)];
    for p in pieces {
        nodes.push(nodes.last().unwrap() + p.length);
        where_at.push(p.end());
    }
    let total = *nodes.last().unwrap();
    // the height every 4 m along the road
    let mut samples: Vec<(f64, f64)> = Vec::new();
    let mut acc = 0.0;
    for p in pieces {
        let c = p.curve();
        let n = (p.length / 4.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let s = p.length * i as f64 / n as f64;
            samples.push((acc + s, at(c.point_at(s).truncate())));
        }
        acc += p.length;
    }
    let window = 20.0;
    let mut z: Vec<f64> = nodes
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let near: Vec<f64> = samples.iter().filter(|q| (q.0 - s).abs() <= window).map(|q| q.1).collect();
            if near.is_empty() { at(where_at[i]) } else { near.iter().sum::<f64>() / near.len() as f64 }
        })
        .collect();
    let last = z.len() - 1;
    z[0] = z0;
    z[last] = z1;
    // no steeper than 10 % (a few passes both ways). A surface is followed as steep as it is.
    if limit_slope {
        for _ in 0..4 {
            for i in 1..=last {
                let d = (nodes[i] - nodes[i - 1]).max(0.1) * 0.10;
                if i != last {
                    z[i] = z[i].clamp(z[i - 1] - d, z[i - 1] + d);
                }
            }
            for i in (0..last).rev() {
                let d = (nodes[i + 1] - nodes[i]).max(0.1) * 0.10;
                if i != 0 {
                    z[i] = z[i].clamp(z[i + 1] - d, z[i + 1] + d);
                }
            }
        }
    }
    let _ = total;
    (0..=last)
        .map(|i| {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(last));
            let g = if b > a { (z[b] - z[a]) / (nodes[b] - nodes[a]).max(0.1) * 100.0 } else { 0.0 };
            (z[i], g)
        })
        .collect()
}

/// Piece `i` of a planned road as a `[spline_h]` (its height a smooth cubic between the
/// joints' heights and gradients), tile-local to `org`.
/// Bring a track that goes on beyond a switch round to the switch's straight heel: where
/// it bent away under the (straight) switch it is cut back a little more and joined to the
/// heel by a pair of arcs, tangent at both ends. `end`: the track's spline and whether its
/// end (else its start) is where it stops; `heel`: the heel's place and heading out.
pub(super) fn rejoin_track(doc: &mut Document, end: (TileKey, i64, bool), heel: (DVec3, f64)) {
    let at = |doc: &Document, e: (TileKey, i64, bool)| -> Option<(DVec3, f64, String)> {
        let s = doc.spline(e.0, e.1)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(e.0));
        // (the heading on along the track, away from the switch)
        Some(if e.2 { (c.end_point(), roads::norm_deg(c.heading_at(s.length) + 180.0), s.file.clone()) } else { (c.point_at(0.0), s.heading, s.file.clone()) })
    };
    let Some((p, h, _)) = at(doc, end) else { return };
    let off = (p.truncate() - heel.0.truncate()).length();
    let turn = (roads::norm_deg(h - heel.1 + 180.0) - 180.0).abs();
    if off < 0.05 && turn < 0.2 {
        return;
    }
    // (room for the arcs to bring it round as gently as a track bends, some 300 m: an S of
    // that radius moves sideways L² / 4R over its length L, and turns L / R)
    const R: f64 = 300.0;
    let room = (4.0 * R * off).sqrt() + R * turn.to_radians();
    let Some(end) = doc.trim(end.0, end.1, end.2, room.clamp(10.0, 150.0)) else { return };
    let Some((q, hq, file)) = at(doc, end) else { return };
    let Some(segs) = roads::biarc(heel.0.truncate(), heel.1, q.truncate(), hq) else { return };
    let pieces = roads::split(&segs, 50.0);
    let profile = even_profile(&pieces, heel.0.z.max(q.z.min(heel.0.z + 5.0)), q.z);
    let ids: Vec<i64> = pieces.iter().map(|_| doc.new_id()).collect();
    for (i, piece) in pieces.iter().enumerate() {
        let k = tile_of(piece.start);
        let Some(t) = doc.tiles.get_mut(&k) else { continue };
        let mut sp = piece_spline(&file, piece, &profile, i, tile_origin(k));
        sp.id = ids[i];
        sp.prev_id = if i > 0 { ids[i - 1] } else { 0 };
        sp.next_id = if i + 1 < ids.len() { ids[i + 1] } else { 0 };
        t.tile.splines.push(sp);
        t.touch_content();
    }
    // the last piece runs on into the track
    let last = *ids.last().unwrap();
    if let Some((k, s)) = doc.find_spline(end.1).map(|(k, s)| (k, s.id)) {
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(sp) = t.tile.splines.iter_mut().find(|x| x.id == s) {
                if end.2 { sp.next_id = last } else { sp.prev_id = last }
            }
            t.touch_content();
        }
        if let Some(pk) = doc.find_spline(last).map(|(k, _)| k) {
            if let Some(sp) = doc.tiles.get_mut(&pk).and_then(|t| t.tile.splines.iter_mut().find(|x| x.id == last)) {
                sp.next_id = s;
            }
        }
    }
}

/// Every piece of the path that holds `id`, from its free start along to its free end.
pub(super) fn path_chain(doc: &Document, id: i64) -> Vec<(TileKey, i64)> {
    let mut head = id;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5000 {
        if !seen.insert(head) {
            break;
        }
        let Some((_, s)) = doc.find_spline(head) else { break };
        if s.prev_id == 0 || s.prev_id == head {
            break;
        }
        let Some((_, p)) = doc.find_spline(s.prev_id) else { break };
        if p.next_id != head && p.prev_id != head {
            break;
        }
        head = s.prev_id;
    }
    let mut out = Vec::new();
    let mut id = head;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5000 {
        if !seen.insert(id) {
            break;
        }
        let Some((k, s)) = doc.find_spline(id) else { break };
        let next = s.next_id;
        out.push((k, id));
        if next == 0 || next == id {
            break;
        }
        id = next;
    }
    out
}

pub(super) fn chain_has_rows(doc: &Document, chain: &[(TileKey, i64)]) -> bool {
    chain.iter().any(|(k, id)| {
        let Some(t) = doc.tiles.get(k) else { return false };
        let Some(idx) = t.tile.splines.iter().position(|s| s.id == *id && !s.deleted) else { return false };
        t.tile.spline_attachments.iter().any(|a| a.spline_index == idx as i32)
    })
}

/// Each piece turned round, so the path runs the other way and its links stay a chain.
pub(super) fn reverse_path(doc: &mut Document, chain: &[(TileKey, i64)]) {
    let snaps: Vec<(TileKey, MapSpline)> = chain
        .iter()
        .filter_map(|(k, id)| {
            let s = doc.spline(*k, *id)?;
            Some((*k, reshape::reversed(s, tile_origin(*k), s.tex_offset)))
        })
        .collect();
    for (k, s) in snaps {
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(x) = t.tile.splines.iter_mut().find(|x| x.id == s.id && !x.deleted) {
                *x = s;
            }
            t.touch_content();
        }
    }
}

pub(super) fn set_path_link(doc: &mut Document, k: TileKey, id: i64, next: Option<i64>, prev: Option<i64>) {
    if let Some(t) = doc.tiles.get_mut(&k) {
        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
            if let Some(n) = next {
                s.next_id = n;
            }
            if let Some(p) = prev {
                s.prev_id = p;
            }
        }
        t.touch_content();
    }
}

/// A road type whose car lanes keep right: the lanes that run with the road lie right of
/// those that run against it.
pub(super) fn keeps_right(m: &crate::assets::SplineModel) -> bool {
    let mean = |dir: i32| {
        let xs: Vec<f64> = m.def.paths.iter().filter(|p| p.kind == 0 && p.direction == dir).map(|p| p.start[0] as f64).collect();
        (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
    };
    matches!((mean(0), mean(1)), (Some(with), Some(against)) if with > against)
}

/// What a road type draws lies as far left of its middle as right (so laying it mirrored
/// changes nothing but its lanes' ways).
pub(super) fn symmetric(m: &crate::assets::SplineModel) -> bool {
    crate::pocket::extent(m).map(|(lo, hi)| (lo + hi).abs() < 0.3).unwrap_or(true)
}

pub(super) fn piece_spline(rel: &str, p: &Seg, profile: &[(f64, f64)], i: usize, org: DVec2) -> MapSpline {
    let (za, ga) = profile[i];
    let (zb, gb) = profile[i + 1];
    MapSpline {
        file: rel.to_string(),
        pos: [p.start.x - org.x, p.start.y - org.y, za],
        heading: p.heading,
        length: p.length,
        radius: p.radius,
        grad_start: ga,
        grad_end: gb,
        delta_h: Some(zb - za),
        is_h: true,
        ..Default::default()
    }
}

/// Bring the ground to a road: flat under it, blending back to the old ground beside it.
/// The whole road at once (each ground point follows the road's nearest point), so the
/// blend beside one piece never lifts the ground back over the piece next to it.
pub(super) fn conform_ground(doc: &mut Document, curves: &[omsi_geometry::SplineCurve], half: f64) {
    let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
    let n = (TERRAIN_SAMPLES - 1) as i64;
    let core = half + 0.5;
    let blend = 8.0;
    // (the ground is drawn as triangles between its samples: a sample one cell beside the
    // road, left high on a slope, lifts the triangle it shares with one under the road up
    // through the road's edge. Within a cell's diagonal of the edge the ground is only ever
    // taken down to the road)
    let below = half + cell * std::f64::consts::SQRT_2 + 0.1;
    let reach = (core + blend).max(below);
    let mut pts: Vec<(DVec2, f64)> = Vec::new();
    for c in curves {
        let steps = (c.length / 1.0).ceil().max(2.0) as usize;
        for i in 0..=steps {
            let q = c.point_at(c.length * i as f64 / steps as f64);
            pts.push((q.truncate(), q.z));
        }
    }
    if pts.is_empty() {
        return;
    }
    let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for (q, _) in &pts {
        lo = lo.min(*q);
        hi = hi.max(*q);
    }
    lo -= DVec2::splat(reach);
    hi += DVec2::splat(reach);
    let mut dummy = History::default();
    for gy in (lo.y / cell).floor() as i64..=(hi.y / cell).ceil() as i64 {
        for gx in (lo.x / cell).floor() as i64..=(hi.x / cell).ceil() as i64 {
            let q = DVec2::new(gx as f64 * cell, gy as f64 * cell);
            let (d, z) = pts.iter().map(|(a, z)| ((*a - q).length(), *z)).fold((f64::MAX, 0.0), |b, x| if x.0 < b.0 { x } else { b });
            if d > reach {
                continue;
            }
            let Some(old) = world_sample(doc, gx, gy, n) else { continue };
            let target = z - 0.12;
            let w = if d <= core { 1.0 } else { 1.0 - ((d - core) / blend).clamp(0.0, 1.0) };
            let w = w * w * (3.0 - 2.0 * w);
            let h = old as f64 + (target - old as f64) * w;
            let h = if d <= below { h.min(target) } else { h };
            set_world_sample(doc, &mut dummy, gx, gy, n, h as f32);
        }
    }
}

/// Points along the visible roads within `within` of `c`, every metre: (point, height,
/// half width).
pub(super) fn road_points_near(doc: &Document, assets: &mut Assets, c: DVec2, within: f64) -> Vec<(DVec2, f64, f64)> {
    let mut out = Vec::new();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
            if (start - c).length() > s.length + within + 20.0 {
                continue;
            }
            let Some(m) = assets.spline(&s.file) else { continue };
            if !m.joinable() {
                continue;
            }
            let hw = m.half_width as f64;
            let curve = omsi_geometry::SplineCurve::from_map(s, org);
            let steps = s.length.ceil().max(1.0) as usize;
            for i in 0..=steps {
                let q = curve.point_at(s.length * i as f64 / steps as f64);
                if (q.truncate() - c).length() <= within + hw {
                    out.push((q.truncate(), q.z, hw));
                }
            }
        }
    }
    out
}

/// A road selected alone turns about its start, so it stays where the piece before it ends
/// (a wall's next section at a right angle, a corner that closes).
pub(super) fn road_start(doc: &Document, sels: &[Sel]) -> Option<DVec3> {
    let [Sel::Spline(k, id)] = sels else { return None };
    doc.spline(*k, *id).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(*k)).point_at(0.0))
}

/// The piece before the one spline in `sels`, when the turn is about that spline's start:
/// `(previous tile, previous id, this tile, this id, the previous piece meets this one at its end)`.
pub(super) fn start_joint(doc: &Document, sels: &[Sel]) -> Option<(TileKey, i64, TileKey, i64, bool)> {
    let [Sel::Spline(k, id)] = sels else { return None };
    let s = doc.spline(*k, *id)?;
    let (pk, prev) = doc.find_spline(s.prev_id)?;
    let at_its_end = prev.next_id == *id;
    if !at_its_end && prev.prev_id != *id {
        return None;
    }
    Some((pk, s.prev_id, *k, *id, at_its_end))
}

/// Put back the link between a spline and the piece it starts from. Turning about the start
/// leaves that joint where it was, so the two stay joined; a turn still drops a link to
/// anything that was not carried round with it.
pub(super) fn relink_start(doc: &mut Document, hist: &mut crate::history::History, pk: TileKey, pid: i64, k: TileKey, id: i64, at_its_end: bool) {
    selection::touch_spline(hist, doc, pk, pid);
    selection::touch_spline(hist, doc, k, id);
    if let Some(t) = doc.tiles.get_mut(&k) {
        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
            s.prev_id = pid;
        }
        t.touch_content();
    }
    if let Some(t) = doc.tiles.get_mut(&pk) {
        if let Some(p) = t.tile.splines.iter_mut().find(|s| s.id == pid && !s.deleted) {
            if at_its_end { p.next_id = id } else { p.prev_id = id };
        }
        t.touch_content();
    }
}

/// The splines linked on after the one spline in `sels`, where they stand now.
/// Where a road drawn from `from` towards `to` runs into a junction plate round `centre`
/// (its arms reach `r`): the centre when the road is aimed at it, else the point of the road's
/// line nearest the centre, so the road comes in straight, an arm a few metres off the middle.
/// A line that only grazes the plate still goes to the centre.
pub(super) fn plate_entry(from: DVec2, to: DVec2, centre: DVec2, r: f64) -> DVec2 {
    let d = to - from;
    let len2 = d.length_squared();
    if len2 < 1e-6 {
        return centre;
    }
    let foot = from + d * ((centre - from).dot(d) / len2).max(0.0);
    let off = (foot - centre).length();
    if off < 1.5 || off > r {
        centre
    } else {
        foot
    }
}

pub(super) fn spline_tail(doc: &Document, sels: &[Sel]) -> Vec<Origin> {
    let Sel::Spline(_, id) = (if sels.len() == 1 { sels[0] } else { return Vec::new() }) else { return Vec::new() };
    reshape::chain_after(doc, id).into_iter().filter_map(|(k, sid)| selection::origin_of(doc, Sel::Spline(k, sid))).collect()
}

/// Pitch and bank of the objects in a selection, as they stand when R takes hold.
pub(super) fn object_tilt(doc: &Document, sels: &[Sel]) -> Vec<(Sel, f64, f64)> {
    sels.iter()
        .filter_map(|s| match *s {
            Sel::Object(k, id) => doc.object(k, id).map(|o| (*s, o.rot[1], o.rot[2])),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| (*s, a.rot[1], a.rot[2])),
            Sel::Spline(_, _) => None,
        })
        .collect()
}

/// The highest the ground sample at `p` may lie without its triangles showing through a
/// road beside it (see `conform_ground`), if a road is that near.
pub(super) fn ground_cap(roads: &[(DVec2, f64, f64)], p: DVec2, cell: f64) -> Option<f64> {
    roads
        .iter()
        .filter(|(q, _, hw)| (*q - p).length() <= hw + cell * std::f64::consts::SQRT_2 + 0.1)
        .map(|(_, z, _)| z - 0.12)
        .min_by(|a, b| a.total_cmp(b))
}

/// Where the arms of a junction end (world, with their heights).
pub(super) fn arm_ends_world(doc: &Document, arms: &[crate::junction::Arm]) -> Vec<DVec3> {
    arms.iter()
        .filter_map(|a| {
            let s = doc.spline(a.key, a.id)?;
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(a.key));
            Some(if a.at_end { c.end_point() } else { c.point_at(0.0) })
        })
        .collect()
}

/// Bring the ground under a junction to its plate: within `r` of the centre onto the plane
/// through its arms' ends (a junction on a hill slopes with its roads), blending back to
/// the old ground over the next 8 m.
pub(crate) fn conform_disc(doc: &mut Document, centre: DVec3, r: f64, ends: &[DVec3]) {
    // the plane z = a + b x + c y through the ends (least squares; level at the centre's
    // height if they say nothing)
    let plane = {
        let n = ends.len() as f64;
        let (mx, my, mz) = (ends.iter().map(|p| p.x - centre.x).sum::<f64>() / n.max(1.0), ends.iter().map(|p| p.y - centre.y).sum::<f64>() / n.max(1.0), ends.iter().map(|p| p.z).sum::<f64>() / n.max(1.0));
        let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for p in ends {
            let (x, y, z) = (p.x - centre.x - mx, p.y - centre.y - my, p.z - mz);
            sxx += x * x;
            sxy += x * y;
            syy += y * y;
            sxz += x * z;
            syz += y * z;
        }
        let det = sxx * syy - sxy * sxy;
        let (b, c) = if ends.len() >= 3 && det.abs() > 1e-6 { ((sxz * syy - syz * sxy) / det, (syz * sxx - sxz * sxy) / det) } else { (0.0, 0.0) };
        let mz = if ends.is_empty() { centre.z } else { mz };
        move |q: DVec2| mz + b * (q.x - centre.x - mx) + c * (q.y - centre.y - my)
    };
    let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
    let n = (TERRAIN_SAMPLES - 1) as i64;
    let blend = 8.0;
    let reach = r + blend;
    let c = centre.truncate();
    let mut dummy = History::default();
    for gy in ((c.y - reach) / cell).floor() as i64..=((c.y + reach) / cell).ceil() as i64 {
        for gx in ((c.x - reach) / cell).floor() as i64..=((c.x + reach) / cell).ceil() as i64 {
            let q = DVec2::new(gx as f64 * cell, gy as f64 * cell);
            let d = (q - c).length();
            if d > reach {
                continue;
            }
            let Some(old) = world_sample(doc, gx, gy, n) else { continue };
            let w = if d <= r { 1.0 } else { 1.0 - ((d - r) / blend).clamp(0.0, 1.0) };
            let w = w * w * (3.0 - 2.0 * w);
            let z = plane(q) - 0.12;
            let h = old as f64 + (z - old as f64) * w;
            set_world_sample(doc, &mut dummy, gx, gy, n, h as f32);
        }
    }
}

/// Set a selected thing's height (an object's above its ground, or absolute; a road's
/// start), found by IDCode wherever it is now.
pub(super) fn set_height(doc: &mut Document, hist: &mut History, s: Sel, z: f64) {
    match s {
        Sel::Object(_, id) => {
            let Some((k, _)) = selection::object_by_id(doc, id) else { return };
            hist.touch_tile(doc, k);
            if let Some(o) = doc.object_mut(k, id) {
                o.pos[2] = z;
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
        Sel::Spline(_, id) => {
            let Some((k, _)) = doc.find_spline(id) else { return };
            selection::touch_spline(hist, doc, k, id);
            if let Some(t) = doc.tiles.get_mut(&k) {
                if let Some(sp) = t.tile.splines.iter_mut().find(|s| s.id == id) {
                    sp.pos[2] = z;
                }
                t.touch_content();
            }
        }
        Sel::Attached(k, id) => {
            hist.touch_tile(doc, k);
            if let Some(a) = doc.attachment_mut(k, id) {
                a.offset[1] = z;
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
    }
}

/// Put an object (by IDCode) at a world point, turned so: its height is kept above the
/// ground there unless its type has an absolute one.
pub(super) fn put_object_3d(doc: &mut Document, hist: &mut History, id: i64, p: DVec3, rot: [f64; 3], known: &std::collections::HashMap<String, (bool, Vec<[f32; 4]>)>) -> Option<Sel> {
    let (cur, o) = selection::object_by_id(doc, id)?;
    let abs = known.get(&o.file.to_lowercase()).map(|h| h.0).unwrap_or(false);
    hist.touch_tile(doc, cur);
    let target = tile_of(p.truncate());
    if doc.tiles.contains_key(&target) {
        hist.touch_tile(doc, target);
    }
    let placed = selection::place_object_at(doc, cur, id, p.truncate()).unwrap_or(Sel::Object(cur, id));
    let Sel::Object(k, _) = placed else { return None };
    let z = if abs { p.z } else { p.z - doc.ground(p.truncate()) };
    if let Some(ob) = doc.object_mut(k, id) {
        ob.pos[2] = z;
        ob.rot = rot;
    }
    if let Some(t) = doc.tiles.get_mut(&k) {
        t.touch_content();
    }
    Some(placed)
}

/// One crossing path on the map. `pts` are already in the world. The picked one is darker,
/// with its width as a grey band under the line. How many overlay points were added.
pub(super) fn paint_crossing_path(out: &mut Vec<OverlayPoint>, cam: &crate::camera::Camera, p: &crate::crossing_edit::Path, pts: &[DVec3], lw: f32, lift: DVec3, picked: bool, sink: f64, discs: bool) -> usize {
    let before = out.len();
    // (a path under the deck is not the same as one on it: red, so it is seen without
    // opening its numbers)
    let color = if sink < -0.02 {
        [0.95, 0.32, 0.42, 0.95]
    } else {
        match p.kind() {
            1 => [0.42, 0.74, 0.92, 0.95],
            2 => [0.78, 0.58, 0.84, 0.95],
            _ => [0.98, 0.72, 0.22, 0.95],
        }
    };
    // (the one being edited is a step darker, so it is told from the others without a second
    // bright line on top of it)
    let ribbon_color = if picked { [color[0] * 0.68, color[1] * 0.68, color[2] * 0.68, 1.0] } else { color };
    let lifted: Vec<DVec3> = pts.iter().map(|q| *q + lift).collect();
    // (the picked path shows its own width as a grey band lying on the deck, under its line:
    // what a vehicle would take, not just where it runs)
    if picked {
        band(out, &lifted, p.width() as f64, [0.72, 0.72, 0.75, 0.30]);
    }
    // (one ribbon the whole way: the segments drawn one at a time leave a notch on the
    // outside of every bend)
    ribbon(out, cam, &lifted, lw, ribbon_color);
    // (which way it goes: a flat mark beside the line. A piece shorter than a metre says
    // nothing, and is left out)
    if p.length() >= 1.0 {
        let (along, against) = crate::ui_crossing::path_ways(p.direction());
        chevrons(out, cam, &lifted, lw, (lw as f64 * 5.0).clamp(0.14, 0.48), (cam.distance * 0.09).clamp(9.0, 50.0), along, against, color);
    }
    // (how far off the deck it is: a stem from the middle of the path down, or up, to the
    // surface, so a path floating over it or sunk into it is seen)
    if sink.abs() > 0.05 && let Some(mid) = pts.get(pts.len() / 2) {
        let foot = *mid + lift - DVec3::Z * sink;
        line(out, cam, *mid + lift, foot, lw, [0.95, 0.32, 0.42, 0.8]);
    }
    // (the ends, where they are dragged: only near, or the picked path's own)
    if discs || picked {
        let a = if picked { (lw * 0.95).max(0.028) } else { (lw * 0.62).max(0.018) };
        for at in [pts.first().copied(), pts.last().copied()].into_iter().flatten() {
            disc(out, cam, at + lift, a, color);
        }
    }
    out.len() - before
}

/// An asset's default things to place when it is chosen.
pub fn asset_hint(a: &Asset) -> &'static str {
    if a.is_entry_point {
        tr("Start point: where the bus appears in openOMSI", "Точка старта: здесь автобус появляется в openOMSI")
    } else if a.is_bus_stop {
        tr("Bus stop: name it in the panel on the right", "Остановка: задайте имя в панели справа")
    } else {
        ""
    }
}

/// Rolls of the natural ground at `p`: smooth value noise of two sizes (about 40 m and
/// 12 m across), between -1 and 1.
pub(super) fn rolls(p: DVec2) -> f64 {
    let hash = |x: i64, y: i64| {
        let mut h = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
        h ^= h >> 31;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        (h % 20_001) as f64 / 10_000.0 - 1.0
    };
    let noise = |q: DVec2| {
        let (x0, y0) = (q.x.floor(), q.y.floor());
        let (fx, fy) = (q.x - x0, q.y - y0);
        let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        let (ix, iy) = (x0 as i64, y0 as i64);
        let a = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * sx;
        let b = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * sx;
        a + (b - a) * sy
    };
    noise(p / 40.0) * 0.7 + noise(p / 12.0 + DVec2::splat(17.3)) * 0.3
}

/// The smaller angle between two headings, degrees.
pub(super) fn heading_apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Every path of the object or road `held`, as it would stand at `pos` / `heading` / `z`
/// (its height as the map stores it): each path's kind and its two ends (point, the heading
/// that points back off the path). A path with no length is left out of the pair and is None.
pub(super) fn path_ends_at(doc: &Document, assets: &mut Assets, held: &Origin, pos: DVec2, heading: f64, z: f64) -> Option<Vec<Option<(i32, [(DVec3, f64); 2])>>> {
    match held.sel {
        Sel::Spline(k, id) => {
            let s = doc.spline(k, id)?;
            let model = assets.spline(&s.file)?;
            let org = tile_origin(k);
            let mut ghost = s.clone();
            ghost.pos = [pos.x - org.x, pos.y - org.y, z];
            ghost.heading = heading;
            let c = omsi_geometry::SplineCurve::from_map(&ghost, org);
            let mirror = if s.mirror { -1.0 } else { 1.0 };
            Some(model.def.paths.iter().map(|p| {
                let x = p.start[0] as f64 * mirror;
                let pz = p.start[2] as f64;
                let a = c.offset_point(0.0, x, pz);
                let b = c.offset_point(s.length.max(0.0), x, pz);
                let ha = c.heading_at(0.0);
                let hb = c.heading_at(s.length.max(0.0));
                Some((p.kind, [(a, roads::norm_deg(ha + 180.0)), (b, roads::norm_deg(hb))]))
            }).collect())
        }
        Sel::Object(k, id) => {
            let o = doc.object(k, id)?;
            let model = assets.object(&o.file)?;
            let world = if model.abs_height { DVec3::new(pos.x, pos.y, z) } else { DVec3::new(pos.x, pos.y, doc.ground(pos) + z) };
            let pose = crate::place::Pose::of_object(world, [heading, o.rot[1], o.rot[2]]);
            Some(model.paths.iter().map(|p| {
                let c = crate::lanes::object_path_curve(p);
                if c.length <= 0.05 {
                    return None;
                }
                let at = |s: f64| crate::object_paths::world_point(&c, s, &pose, model.deform.as_deref());
                let (a, b) = (at(0.0), at(c.length));
                let step = (c.length * 0.05).clamp(0.05, 1.0);
                let ha = roads::heading_of((at(step) - a).truncate());
                let hb = roads::heading_of((b - at(c.length - step)).truncate());
                (ha.is_finite() && hb.is_finite()).then_some((p.kind, [(a, roads::norm_deg(ha + 180.0)), (b, roads::norm_deg(hb))]))
            }).collect())
        }
        Sel::Attached(..) => None,
    }
}
