//! Picking: what lies under the pointer, roads, objects, the ground and the handles.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- picking

    /// Where a ray meets the ground (outside the map: the plane at height 0).
    pub fn ground_hit(&self, o: DVec3, d: DVec3) -> Option<DVec3> {
        let doc = self.doc.as_ref()?;
        let mut t = 0.0;
        let max = 20000.0;
        let mut prev = o;
        let above = |p: DVec3| -> Option<bool> { doc.height_at(p.truncate()).map(|h| p.z > h as f64) };
        let mut step = 2.0f64;
        while t < max {
            let p = o + d * t;
            match above(p) {
                Some(false) => {
                    // refine between prev and p
                    let (mut a, mut b) = (prev, p);
                    for _ in 0..24 {
                        let m = (a + b) * 0.5;
                        if above(m).unwrap_or(true) {
                            a = m;
                        } else {
                            b = m;
                        }
                    }
                    let q = (a + b) * 0.5;
                    return Some(DVec3::new(q.x, q.y, doc.ground(q.truncate())));
                }
                _ => {}
            }
            prev = p;
            step = (t * 0.01).clamp(1.0, 25.0);
            t += step;
        }
        let _ = step;
        // the plane at 0
        if d.z < -1e-6 {
            let t = -o.z / d.z;
            return Some(o + d * t);
        }
        None
    }

    /// Where the cursor meets a drawn surface: an object's own face (its meshes, never its box
    /// or a tree's cards), or a road's own drawn ribbon - **its edge** when the cursor is beside
    /// one (the ground beside the road is taken in, so an edge is easy to hold), the road's
    /// surface at the road's height when it is over the middle of it. That is what a spline's end
    /// laid on it takes: a bridge's deck, a platform, a ramp, the edge of the road beside it.
    /// Objects seen only in the editor and those hidden are passed by, and so is what stands
    /// behind the ground (`ground`, where the ray meets it). Nothing drawn there: None.
    pub fn surface_hit(&self, assets: &mut Assets, o: DVec3, d: DVec3, ground: Option<DVec3>) -> Option<DVec3> {
        let doc = self.doc.as_ref()?;
        // (relative to the ray's origin: f32 world positions far from the map's origin are
        // half a metre coarse)
        let ov = glam::Vec3::ZERO;
        let dv = d.as_vec3();
        let limit = ground.map(|g| (g - o).length()).unwrap_or(f64::MAX) + 2.0;
        let extras = FrameExtras { show_technical: self.show_technical || self.tool == Tool::Logic, hide: self.hide, ..Default::default() };
        let mut best: Option<(f64, DVec3)> = None;
        for (k, t) in doc.tiles.iter() {
            if !Self::ray_meets_tile(*k, Self::tile_overhang(t), o, d, limit) {
                continue;
            }
            let org = tile_origin(*k);
            for ob in &t.tile.objects {
                if Self::object_off_ray(doc, o, dv, org, ob) {
                    continue;
                }
                let Some(model) = assets.object(&ob.file) else { continue };
                if model.parts.is_empty() || model.technical && !extras.show_technical || crate::render::hidden_layer(&model, &extras) {
                    continue;
                }
                let world = doc.object_world(*k, ob, model.abs_height);
                let m = object_matrix(world - o, ob.rot);
                let c = m.transform_point3(model.centre());
                let r = model.radius().max(1.0);
                if !omsi_geometry::ray_near_sphere(ov, dv, c, r) {
                    continue;
                }
                let hit = model.parts.iter().filter_map(|p| omsi_geometry::ray_mesh(ov, dv, &p.mesh, &m)).reduce(f32::min);
                if let Some(h) = hit {
                    let h = h as f64;
                    if h <= limit && best.map(|b| h < b.0).unwrap_or(true) {
                        best = Some((h, o + d * h));
                    }
                }
            }
        }
        if let Some((t, p)) = self.road_edge_at(assets, o, d, limit) {
            if best.map(|b| t < b.0).unwrap_or(true) {
                best = Some((t, p));
            }
        }
        best.map(|b| b.1)
    }

    /// The edge of a road's drawn ribbon nearest the cursor, at the road's own height there:
    /// `(how far along the ray, where on the edge)`. Only a road that is drawn (an AI path has
    /// no ribbon), and only its flat ribbon (a wall or a fence stands up from its line and has
    /// no edge to lay anything along). `limit` is as far as it is looked for.
    pub(super) fn road_edge_at(&self, assets: &mut Assets, o: DVec3, d: DVec3, limit: f64) -> Option<(f64, DVec3)> {
        let doc = self.doc.as_ref()?;
        if self.hide[2] {
            return None;
        }
        // (the road whose end is being dragged, and the pieces it is joined to, keep their own
        // places: taking hold of an end must not throw it sideways onto its own edge)
        let skip = self.dragged_splines();
        let ov = glam::Vec3::ZERO;
        let dv = d.as_vec3();
        let mut best: Option<(f64, DVec3)> = None;
        for (k, t) in doc.tiles.iter() {
            if !Self::ray_meets_tile(*k, Self::tile_overhang(t), o, d, limit) {
                continue;
            }
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                if skip.contains(&(*k, s.id)) {
                    continue;
                }
                if Self::spline_off_ray(o, dv, org, s) {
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
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let centre = (c.point_at(s.length * 0.5) - o).as_vec3();
                let reach = (s.length * 0.5 + x0.abs().max(x1.abs()) + EDGE_REACH + 1.0) as f32;
                if !omsi_geometry::ray_near_sphere(ov, dv, centre, reach) {
                    continue;
                }
                // (a metre's samples, as `pick` uses: the ribbon's own surface, met as finely
                // as the road is wide)
                let n = (s.length / 1.0).ceil().max(2.0) as usize;
                let lift = DVec3::Z * top as f64;
                let mut from = c.point_at(0.0);
                for i in 1..=n {
                    let to = c.point_at(s.length * i as f64 / n as f64);
                    let u = to - from;
                    let flat = u.truncate();
                    let fu = flat.length_squared();
                    if fu > 1e-12 {
                        // (the ribbon widened by `EDGE_REACH` either side: the ground just beside
                        // a road takes hold of its edge, which is where a kerb or a pavement is laid)
                        if let Some((out, cross)) = ray_on_ribbon(o, d, from + lift, to + lift, x0 - EDGE_REACH, x1 + EDGE_REACH) {
                            if out <= 0.0 && cross > 0.0 && cross <= limit {
                                let hit = o + d * cross;
                                let sfrac = ((hit - from).truncate().dot(flat) / fu).clamp(0.0, 1.0);
                                let on = from + u * sfrac;
                                let right = DVec2::new(flat.y, -flat.x) / fu.sqrt();
                                let lat = (hit - on).truncate().dot(right);
                                // (beside an edge, its own edge, which is where a kerb or a
                                // pavement is laid; otherwise the road's surface under the aim,
                                // as high as the road is there)
                                let edge = if (lat - x0).abs() <= (lat - x1).abs() { x0 } else { x1 };
                                let across = if (lat - edge).abs() <= EDGE_BAND { edge } else { lat.clamp(x0.min(x1), x0.max(x1)) };
                                let p = on + DVec3::new(right.x, right.y, 0.0) * across + lift;
                                if best.map(|b| cross < b.0).unwrap_or(true) {
                                    best = Some((cross, p));
                                }
                            }
                        }
                    }
                    from = to;
                }
            }
        }
        best
    }

    /// The road whose end is being dragged, and the pieces it is joined to at that end: the
    /// ones whose edges are its own place, and so are not snapped to.
    pub(super) fn dragged_splines(&self) -> Vec<(TileKey, i64)> {
        let Drag::Reshape(k, id, _) = self.drag else { return Vec::new() };
        let mut out = vec![(k, id)];
        if let Some(s) = self.doc.as_ref().and_then(|d| d.spline(k, id)) {
            for n in [s.prev_id, s.next_id] {
                if n != 0 && !out.iter().any(|(_, o)| *o == n) {
                    out.push((k, n));
                }
            }
        }
        out
    }

    /// The object or spline under a ray.
    pub fn pick(&self, assets: &mut Assets, o: DVec3, d: DVec3, ground: Option<DVec3>) -> Option<Sel> {
        let mut stack = Vec::new();
        self.pick_into(assets, o, d, ground, &mut stack)
    }

    /// How far an object's model is taken to reach from where it stands, for passing by the
    /// objects a ray cannot meet before their models are read.
    const OBJECT_REACH: f64 = 400.0;

    /// The ray, out to `tmax`, meets this tile, widened by `pad` (`tile_overhang`) for what
    /// stands on it and reaches past its edge.
    pub(super) fn ray_meets_tile(k: TileKey, pad: f64, o: DVec3, d: DVec3, tmax: f64) -> bool {
        let org = tile_origin(k);
        let ts = tile_size();
        let lo = [org.x - pad, org.y - pad];
        let hi = [org.x + ts + pad, org.y + ts + pad];
        let mut t0 = 0.0f64;
        let mut t1 = tmax.max(0.0);
        for i in 0..2 {
            if d[i].abs() < 1e-9 {
                if o[i] < lo[i] || o[i] > hi[i] {
                    return false;
                }
            } else {
                let (mut a, mut b) = ((lo[i] - o[i]) / d[i], (hi[i] - o[i]) / d[i]);
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                }
                t0 = t0.max(a);
                t1 = t1.min(b);
                if t0 > t1 {
                    return false;
                }
            }
        }
        true
    }

    /// How far past its own square anything on a tile can be met: an object's model
    /// (`OBJECT_REACH` from where it stands), a spline that runs on past the tile it starts in
    /// (a long straight one goes hundreds of metres). From positions and lengths only.
    pub(super) fn tile_overhang(t: &crate::doc::TileDoc) -> f64 {
        let ts = tile_size();
        let out = |p: [f64; 3]| (-p[0]).max(p[0] - ts).max(-p[1]).max(p[1] - ts).max(0.0);
        let objects = t.tile.objects.iter().map(|ob| out(ob.pos) + Self::OBJECT_REACH).fold(0.0, f64::max);
        t.tile.splines.iter().filter(|s| !s.deleted).map(|s| out(s.pos) + s.length + Self::spline_climb(s) + Self::SPLINE_MARGIN).fold(objects, f64::max)
    }

    /// What a spline's surface takes beyond its line: the road's width, a wall's height, a cant.
    const SPLINE_MARGIN: f64 = 80.0;

    /// The most a spline's height moves away from its start's: its height runs as a cubic
    /// between its gradients (or a parabola), ending `delta_h` higher.
    pub(super) fn spline_climb(s: &MapSpline) -> f64 {
        s.delta_h.unwrap_or(0.0).abs() + s.length * s.grad_start.abs().max(s.grad_end.abs()) / 100.0
    }

    /// The ray cannot meet this spline. Decided from its start, heading and length, before a
    /// curve is built or its model is read: a city has tens of thousands of splines, and the
    /// view looks at all of them whenever the camera moves.
    pub(super) fn spline_off_ray(o: DVec3, d: glam::Vec3, org: DVec2, s: &MapSpline) -> bool {
        let start = DVec3::new(org.x + s.pos[0], org.y + s.pos[1], s.pos[2]);
        let climb = Self::spline_climb(s);
        let (centre, reach) = if s.radius.abs() < 1.0 {
            (start + roads::dir(s.heading).extend(0.0) * (s.length * 0.5), s.length * 0.5 + climb + Self::SPLINE_MARGIN)
        } else {
            // (an arc stays within its own length of where it starts)
            (start, s.length + climb + Self::SPLINE_MARGIN)
        };
        !omsi_geometry::ray_near_sphere(glam::Vec3::ZERO, d, (centre - o).as_vec3(), reach.max(1.0) as f32)
    }

    /// The ray cannot meet this object, from where it stands, before its model is read. Its
    /// height is the ground's plus its own, unless the model stands at an absolute height,
    /// which only the model says: both are looked at.
    pub(super) fn object_off_ray(doc: &Document, o: DVec3, d: glam::Vec3, org: DVec2, ob: &MapObject) -> bool {
        let p = DVec2::new(org.x + ob.pos[0], org.y + ob.pos[1]);
        let off = |z: f64| !omsi_geometry::ray_near_sphere(glam::Vec3::ZERO, d, (DVec3::new(p.x, p.y, z) - o).as_vec3(), Self::OBJECT_REACH as f32);
        off(ob.pos[2]) && off(doc.ground(p) + ob.pos[2])
    }

    /// The object or spline under a ray. `stack` receives everything the ray meets, nearest first.
    pub(crate) fn pick_into(&self, assets: &mut Assets, o: DVec3, d: DVec3, ground: Option<DVec3>, stack: &mut Vec<Sel>) -> Option<Sel> {
        let doc = self.doc.as_ref()?;
        let mut best: Option<(f64, Sel)> = None;
        // (every thing the ray meets, nearest first: a click takes the first, the next click the
        // one behind it, so two splines or a spline and an object a hand's breadth apart can
        // each be picked)
        let mut all: Vec<(f64, Sel)> = Vec::new();
        // (relative to the ray's origin: f32 world positions far from the map's origin are
        // half a metre coarse)
        let ov = glam::Vec3::ZERO;
        let dv = d.as_vec3();
        let gdist = ground.map(|g| (g - o).length()).unwrap_or(f64::MAX);
        let paths_only = self.editing_paths();
        let t_pick = Instant::now();
        let mut n_obj = 0usize;
        let mut n_swept = 0usize;
        // (what is not drawn is not picked)
        let extras = FrameExtras { show_technical: self.show_technical || self.tool == Tool::Logic, hide: self.hide, ..Default::default() };
        let unseen = |m: &crate::assets::ObjectModel| m.technical && !extras.show_technical || crate::render::hidden_layer(m, &extras);
        for (k, t) in doc.tiles.iter().filter(|_| !paths_only) {
            if !Self::ray_meets_tile(*k, Self::tile_overhang(t), o, d, gdist + 2.0) {
                continue;
            }
            let org = tile_origin(*k);
            for ob in &t.tile.objects {
                // (the model is not read for an object the ray cannot reach: a city has tens of
                // thousands, and looking each one up on every move of the view took seconds)
                if Self::object_off_ray(doc, o, dv, org, ob) {
                    continue;
                }
                n_obj += 1;
                let Some(model) = assets.object(&ob.file) else { continue };
                if unseen(&model) {
                    continue;
                }
                let world = doc.object_world(*k, ob, model.abs_height);
                let m = object_matrix(world - o, ob.rot);
                let c = m.transform_point3(model.centre());
                let r = model.radius().max(1.0);
                if !omsi_geometry::ray_near_sphere(ov, dv, c, r) {
                    continue;
                }
                let hit = if let Some((dirs, tex, h, r)) = model.tree.clone() {
                    // (a tree is its cards, cut by its picture, meshes and all)
                    let mask = assets.tree_mask(&dirs, &tex);
                    let cards = ray_tree(ov, dv, &m, h, r, mask.as_deref());
                    let meshes = model.parts.iter().filter_map(|p| omsi_geometry::ray_mesh(ov, dv, &p.mesh, &m)).reduce(f32::min).map(|t| t as f64);
                    match (cards, meshes) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    }
                } else if model.parts.is_empty() {
                    // a marker: its sphere
                    let oc = c.as_dvec3();
                    let tca = oc.dot(d);
                    (tca > 0.0).then_some(tca)
                } else {
                    ray_model(ov, dv, &m, &model)
                };
                if let Some(t) = hit {
                    if t < gdist + 2.0 && best.map(|b| t < b.0).unwrap_or(true) {
                        best = Some((t, Sel::Object(*k, ob.id)));
                    }
                    if t < gdist + 2.0 {
                        all.push((t, Sel::Object(*k, ob.id)));
                    }
                }
            }
        }
        // what hangs on objects and rows (signs on posts, lamps on masts), placed as they are drawn
        // (only near where the ray meets the ground: rows are worked out along their roads)
        let t_obj = t_pick.elapsed().as_secs_f64() * 1000.0;
        let near = |k: &TileKey| ground.map(|g| (tile_origin(*k) + DVec2::splat(tile_size() * 0.5) - g.truncate()).length() < tile_size() * 1.5).unwrap_or(false);
        let mut rows: Option<std::sync::Arc<omsi_world::map_index::MapIndex>> = None;
        for (k, t) in doc.tiles.iter().filter(|_| !paths_only) {
            if t.tile.attach_objects.is_empty() || !near(k) {
                continue;
            }
            let rows = rows.get_or_insert_with(|| crate::place::row_index(doc));
            let mut parents: std::collections::HashMap<i64, (crate::place::Pose, std::sync::Arc<crate::assets::ObjectModel>)> = std::collections::HashMap::new();
            for ob in &t.tile.objects {
                let Some(model) = assets.object(&ob.file) else { continue };
                parents.insert(ob.id, (crate::place::Pose::of_object(doc.object_world(*k, ob, model.abs_height), ob.rot), model));
            }
            for a in t.tile.spline_attachments.iter().filter(|a| a.repeater.is_none()) {
                let Some(model) = assets.object(&a.file) else { continue };
                let objs = crate::place::row_objects(a, &t.tile.splines, tile_origin(*k), rows);
                if let Some(first) = objs.iter().min_by_key(|o| o.index) {
                    parents.entry(a.id).or_insert((first.pose, model));
                }
            }
            for ob in &t.tile.attach_objects {
                let Some(model) = assets.object(&ob.file) else { continue };
                let Some((parent, pmodel)) = ob.parent_id.and_then(|p| parents.get(&p)).cloned() else { continue };
                let attach = pmodel.attachments.get(ob.attach_index).copied().unwrap_or(glam::Mat4::IDENTITY);
                let pose = parent.attached(&attach, omsi_geometry::map_rotation(ob.rot));
                parents.insert(ob.id, (pose, model.clone()));
                if unseen(&model) {
                    continue;
                }
                let m = pose.matrix_from(o);
                let c = m.transform_point3(model.centre());
                if !omsi_geometry::ray_near_sphere(ov, dv, c, model.radius().max(0.5)) {
                    continue;
                }
                let hit = if model.parts.is_empty() {
                    let tca = c.as_dvec3().dot(d);
                    (tca > 0.0).then_some(tca)
                } else {
                    ray_model(ov, dv, &m, &model)
                };
                if let Some(t) = hit {
                    if t < gdist + 2.0 && best.map(|b| t < b.0).unwrap_or(true) {
                        best = Some((t, Sel::Object(*k, ob.id)));
                    }
                    if t < gdist + 2.0 {
                        all.push((t, Sel::Object(*k, ob.id)));
                    }
                }
            }
        }
        let t_att1 = t_pick.elapsed().as_secs_f64() * 1000.0;
        // the lamps, posts and bays that stand along a spline (`[splineAtt]` rows): each record
        // is a thing of its own (its copies are one object), so a click on one of its copies
        // picks that record and its properties.
        if !paths_only && (!self.hide[0] || !self.hide[1]) {
            for (k, t) in doc.tiles.iter() {
                if t.tile.spline_attachments.is_empty() || !near(k) {
                    continue;
                }
                let rows = rows.get_or_insert_with(|| crate::place::row_index(doc));
                for a in &t.tile.spline_attachments {
                    let Some(model) = assets.object(&a.file) else { continue };
                    if unseen(&model) {
                        continue;
                    }
                    for ro in crate::place::row_objects(a, &t.tile.splines, tile_origin(*k), rows) {
                        let m = ro.pose.matrix_from(o);
                        let c = m.transform_point3(model.centre());
                        if !omsi_geometry::ray_near_sphere(ov, dv, c, model.radius().max(0.5)) {
                            continue;
                        }
                        let hit = if let Some((dirs, tex, h, r)) = model.tree.clone() {
                            let mask = assets.tree_mask(&dirs, &tex);
                            ray_tree(ov, dv, &m, h, r, mask.as_deref())
                        } else if model.parts.is_empty() {
                            let tca = c.as_dvec3().dot(d);
                            (tca > 0.0).then_some(tca)
                        } else {
                            ray_model(ov, dv, &m, &model)
                        };
                        if let Some(t) = hit {
                            if t < gdist + 2.0 && best.map(|b| t < b.0).unwrap_or(true) {
                                best = Some((t, Sel::Attached(*k, a.id)));
                            }
                            if t < gdist + 2.0 {
                                all.push((t, Sel::Attached(*k, a.id)));
                            }
                        }
                    }
                }
            }
        }
        // splines: the one whose surface the ray meets first, in three dimensions. Ranked by
        // their place on the ground alone, a bridge's deck and the road under it, a fence and
        // the railing beside it, a marking and the road under that are one place - so the one
        // that came first in the map's order was always picked, and the other could not be
        // chosen at all, however plainly the camera was looking at it.
        //
        // `limit` is as far as an object is taken: what the ray meets after it has met the
        // ground is behind the hillside, not under the cursor.
        let limit = gdist + 2.0;
        let mut sbest: Option<(f64, f64, f64, Sel)> = None;
        let t_att = t_pick.elapsed().as_secs_f64() * 1000.0;
        for (k, t) in doc.tiles.iter().filter(|_| !self.hide[2] || paths_only) {
            if !Self::ray_meets_tile(*k, Self::tile_overhang(t), o, d, gdist + 2.0) {
                continue;
            }
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                if Self::spline_off_ray(o, dv, org, s) {
                    continue;
                }
                let model = assets.spline(&s.file);
                let ai = model.as_ref().map(|m| m.is_ai_path()).unwrap_or(false);
                if paths_only && !ai {
                    continue;
                }
                // (an AI path is seen only as lines, with the lanes shown: otherwise not picked)
                if ai && !paths_only && !(self.show_lanes || self.show_technical) {
                    continue;
                }
                // (the drawn surface, not the centre line: a kerb sits beside its line, a road
                // fills the metres either side of it. A wall or a fence is the face at that
                // offset. Mirrored, the profile flips across the line, as the mesh does.)
                let (sx0, sx1, top, standing) = model.as_ref().map(|m| m.surface_span()).unwrap_or((-3.0, 3.0, 0.0, false));
                let (x0, x1) = if s.mirror { (-sx1 as f64, -sx0 as f64) } else { (sx0 as f64, sx1 as f64) };
                let hw = x0.abs().max(x1.abs()).max(0.25);
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                // (the box round the whole road first: a map of this size has tens of thousands
                // of splines, and every mouse move looks at all of them)
                let centre = (c.point_at(s.length * 0.5) - o).as_vec3();
                let reach = (s.length * 0.5 + hw + 1.0) as f32;
                if !omsi_geometry::ray_near_sphere(ov, dv, centre, reach) {
                    continue;
                }
                n_swept += 1;
                let n = (s.length / 1.0).ceil().max(2.0) as usize;
                // (the road's own surface is where the ray meets *its height there*, not where
                // the ray first comes within the road's width. A ray at a slant comes within a
                // lane's width of a road several metres before it reaches it, so an object stood
                // on the road - a lamp, a bench, a low tree, a parking bay - was always behind
                // the road and could not be clicked; the road under a bridge could not be picked
                // either. The piece the ray passes nearest is the one whose height it meets.)
                //
                // (the pieces between the samples, not the samples themselves: a wall, a fence,
                // a hedge or a painted line is a tenth of a metre wide, and samples a metre
                // apart lie up to half a metre either side of the aim - so the thinnest splines,
                // which are exactly the ones that need aiming at, could not be clicked at all)
                //
                // (a wall, a fence, a hedge stands *up* from its line and is drawn from it to
                // `top`: clicking the middle of the face a person sees, two metres up, was a
                // click on the air above the line, so the tallest and most visible things on
                // the map - London's 4 m retaining walls - could not be picked at all. The aim
                // is met against the whole drawn height, sampled as finely as the road is wide)
                // (a thing standing up from its line is met as the face it is drawn as, over
                // the height it is drawn to; a road, a marking, a kerb lies on the line and is
                // met where the aim crosses its height)
                let width = (x1 - x0).abs();
                let mut nearest: Option<(f64, f64, Sel)> = None;
                let mut prev = c.point_at(0.0);
                for i in 1..=n {
                    let next = c.point_at(s.length * i as f64 / n as f64);
                    let met = if standing {
                        let mid = (x0 + x1) * 0.5;
                        let flat = (next - prev).truncate();
                        let len = flat.length();
                        if len < 1e-9 {
                            None
                        } else {
                            let right = DVec3::new(flat.y / len, -flat.x / len, 0.0) * mid;
                            ray_wall_piece(o, d, prev + right, next + right, top as f64).filter(|(lat, _)| *lat <= width * 0.5 + 0.06)
                        }
                    } else {
                        let lift = DVec3::Z * top as f64;
                        ray_on_ribbon(o, d, prev + lift, next + lift, x0, x1).filter(|(out, _)| *out <= 0.05)
                    };
                    if let Some((lat, cross)) = met {
                        if cross > 0.0 && cross <= limit && nearest.map(|b| cross < b.1 - 1e-4 || ((cross - b.1).abs() <= 1e-4 && lat < b.0)).unwrap_or(true) {
                            nearest = Some((lat, cross, Sel::Spline(*k, s.id)));
                        }
                    }
                    prev = next;
                }
                if let Some((lat, t, sel)) = nearest {
                    all.push((t, sel));
                    // (the surface the aim meets first. Two at the same place - a painted line
                    // on a road, a kerb beside it - the narrower one is the one under the cursor)
                    let better = match sbest {
                        Some((bt, blat, bw, _)) => t < bt - 1e-3 || ((t - bt).abs() <= 1e-3 && (lat < blat - 1e-3 || ((lat - blat).abs() <= 1e-3 && width < bw))),
                        None => true,
                    };
                    if better {
                        sbest = Some((t, lat, width, sel));
                    }
                }
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let total = t_pick.elapsed().as_secs_f64() * 1000.0;
        if total > 150.0 {
            log::warn!("pick {total:.0} ms: objects {t_obj:.0} (near {n_obj}), rows/attached {:.0}, copies {:.0}, splines {:.0} (swept {n_swept}), ground {gdist:.0} m", t_att1 - t_obj, t_att - t_att1, total - t_att);
        }
        stack.clear();
        // (what the right-click menu hid or locked is passed by: the next one behind it counts)
        let skip = |s: Sel| self.view_marks.skips(s);
        best = best.filter(|b| !skip(b.1)).or_else(|| all.iter().copied().find(|(_, s)| !skip(*s) && matches!(s, Sel::Object(..) | Sel::Attached(..))));
        sbest = sbest.filter(|b| !skip(b.3)).or_else(|| all.iter().find(|(_, s)| !skip(*s) && matches!(s, Sel::Spline(..))).map(|(t, s)| (*t, 0.0, 0.0, *s)));
        for (_, s) in all.into_iter().filter(|(_, s)| !skip(*s)) {
            if !stack.contains(&s) {
                stack.push(s);
            }
        }
        // (whichever the ray reaches first. An object used to win over every spline at the same
        // place on the ground, however far behind it, so a spline drawn in front of a building
        // could not be picked until the building was moved off the ray. A few centimetres still
        // go to the object: the road under its foot can be met a hair sooner than the foot.
        // More than that, and a spline lying over an object, a marking, a kerb, a cable a
        // hand's breadth above a wall, is the one the click gives, not the object below it.)
        match (best, sbest) {
            (Some((a, sel)), Some((b, _, _, ssel))) => Some(if a <= b + 0.05 { sel } else { ssel }),
            (Some((_, sel)), None) => Some(sel),
            (None, s) => s.map(|b| b.3),
        }
    }
}
