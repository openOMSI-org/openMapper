//! Lean selected objects onto the nearest object or spline surface directly beneath them,
//! computing exact OMSI X, Y and Z rotation angles so the object sits flush on sloped roads,
//! bridges, decks or crossings while preserving its horizontal facing direction.

use glam::{DMat3, DQuat, DVec2, DVec3, Vec3};

use crate::assets::Assets;
use crate::doc::{Document, Sel, TileKey, tile_origin, tile_size};
use crate::editor::{Editor, Tool};
use crate::i18n::tr;

/// Where a free object or one hanging on a parent (`[attachObj]`) stands in world space.
fn pose_of_map_object(doc: &Document, assets: &mut Assets, k: TileKey, id: i64) -> Option<(crate::place::Pose, std::sync::Arc<crate::assets::ObjectModel>)> {
    let tile = doc.tiles.get(&k)?;
    if let Some(ob) = tile.tile.objects.iter().find(|o| o.id == id) {
        let model = assets.object(&ob.file)?;
        let world = doc.object_world(k, ob, model.abs_height);
        return Some((crate::place::Pose::of_object(world, ob.rot), model));
    }
    let ob = tile.tile.attach_objects.iter().find(|o| o.id == id)?;
    let model = assets.object(&ob.file)?;
    let parent_id = ob.parent_id?;
    let own = omsi_geometry::map_rotation(ob.rot);
    if let Some(p) = tile.tile.objects.iter().find(|o| o.id == parent_id) {
        let pmodel = assets.object(&p.file)?;
        let parent = crate::place::Pose::of_object(doc.object_world(k, p, pmodel.abs_height), p.rot);
        let attach = pmodel.attachments.get(ob.attach_index).copied().unwrap_or(glam::Mat4::IDENTITY);
        return Some((parent.attached(&attach, own), model));
    }
    let a = tile.tile.spline_attachments.iter().find(|a| a.id == parent_id && a.repeater.is_none())?;
    let pmodel = assets.object(&a.file)?;
    let rows = crate::place::row_index(doc);
    let first = crate::place::row_objects(a, &tile.tile.splines, tile_origin(k), &rows).into_iter().min_by_key(|o| o.index)?;
    let attach = pmodel.attachments.get(ob.attach_index).copied().unwrap_or(glam::Mat4::IDENTITY);
    Some((first.pose.attached(&attach, own), model))
}

/// Height of triangle `a b c` at `p`, when `p` lies inside it.
fn face_z(a: DVec3, b: DVec3, c: DVec3, p: DVec2) -> Option<f64> {
    let (ab, ac, ap) = (b.truncate() - a.truncate(), c.truncate() - a.truncate(), p - a.truncate());
    let d = ab.x * ac.y - ab.y * ac.x;
    if d.abs() < 1e-8 {
        return None;
    }
    let u = (ap.x * ac.y - ap.y * ac.x) / d;
    let v = (ab.x * ap.y - ab.y * ap.x) / d;
    if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0 + 1e-4 {
        Some(a.z + (b.z - a.z) * u + (c.z - a.z) * v)
    } else {
        None
    }
}

fn is_tree_like(file: &str, model: &crate::assets::ObjectModel) -> bool {
    model.tree.is_some() || crate::street_check::is_tree_file(file)
}

impl Editor {
    /// The upward unit normal of the nearest object or spline surface directly beneath `at`,
    /// ignoring `skip` (the object or spline attachment itself) and any hidden layers or trees.
    ///
    /// Prefers the highest upward-facing surface at or below `at.z + 0.05` m (so a bridge deck
    /// directly under the object beats a lower road 10 m down, and an overpass above is ignored).
    /// If nothing lies at or below `at.z + 0.05` m, falls back to the lowest upward-facing surface
    /// within 2 m above `at.z` in case the object's origin is slightly embedded in the surface.
    pub(crate) fn surface_normal_under(&self, assets: &mut Assets, at: DVec3, skip: Option<Sel>) -> Option<DVec3> {
        let doc = self.doc.as_ref()?;
        let p = at.truncate();
        let show_technical = self.show_technical || self.tool == Tool::Logic;
        let mut best_below: Option<(f64, DVec3)> = None;
        let mut best_above: Option<(f64, DVec3)> = None;
        let mut consider = |z: f64, n: DVec3| {
            if z <= at.z + 0.05 && z >= at.z - 200.0 {
                if best_below.map(|(bz, _)| z > bz).unwrap_or(true) {
                    best_below = Some((z, n));
                }
            } else if z > at.z + 0.05 && z <= at.z + 2.0 && best_above.map(|(az, _)| z < az).unwrap_or(true) {
                best_above = Some((z, n));
            }
        };
        let near_tile = |k: TileKey| {
            let org = tile_origin(k);
            let ts = tile_size();
            let pad = 2500.0;
            p.x >= org.x - pad && p.x <= org.x + ts + pad && p.y >= org.y - pad && p.y <= org.y + ts + pad
        };
        for (k, t) in doc.tiles.iter().filter(|(k, _)| near_tile(**k)) {
            let org = tile_origin(*k);
            if !self.hide[2] {
                for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 1e-3) {
                    let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                    if (start - p).length() > s.length + 80.0 {
                        continue;
                    }
                    let Some(model) = assets.spline(&s.file) else { continue };
                    if model.is_ai_path() {
                        continue;
                    }
                    sample_spline_surface(s, org, Some(&model), p, &mut consider);
                }
            }
            if self.hide[1] {
                continue;
            }
            for ob in &t.tile.objects {
                if skip == Some(Sel::Object(*k, ob.id)) {
                    continue;
                }
                let Some(model) = assets.object(&ob.file) else { continue };
                if (model.technical && !show_technical) || model.parts.is_empty() || is_tree_like(&ob.file, &model) {
                    continue;
                }
                let world = doc.object_world(*k, ob, model.abs_height);
                sample_object_surface(crate::place::Pose::of_object(world, ob.rot), &model, p, &mut consider);
            }
            for ob in &t.tile.attach_objects {
                if skip == Some(Sel::Object(*k, ob.id)) {
                    continue;
                }
                let Some((pose, model)) = pose_of_map_object(doc, assets, *k, ob.id) else { continue };
                if (model.technical && !show_technical) || model.parts.is_empty() || is_tree_like(&ob.file, &model) {
                    continue;
                }
                sample_object_surface(pose, &model, p, &mut consider);
            }
            if t.tile.spline_attachments.is_empty() {
                continue;
            }
            let rows = crate::place::row_index(doc);
            for a in &t.tile.spline_attachments {
                if matches!(skip, Some(Sel::Attached(_, sid)) if sid == a.id) {
                    continue;
                }
                let Some(model) = assets.object(&a.file) else { continue };
                if (model.technical && !show_technical) || model.parts.is_empty() || is_tree_like(&a.file, &model) {
                    continue;
                }
                for ro in crate::place::row_objects(a, &t.tile.splines, org, &rows) {
                    sample_object_surface(ro.pose, &model, p, &mut consider);
                }
            }
        }
        best_below.or(best_above).map(|(_, n)| n)
    }

    /// Tilt the selected objects (free `[object]`, `[attachObj]`, and spline-attached
    /// `[splineAttachement]`) so their local up axis matches the nearest object or spline
    /// surface directly beneath each object (adjusting X, Y and Z rotation to sit flush while
    /// preserving the horizontal facing direction). Returns the number of objects updated.
    pub fn lean_objects_to_surface(&mut self, assets: &mut Assets) -> usize {
        enum Target {
            Free(TileKey, i64, [f64; 3]),
            AttachObj(TileKey, i64, [f64; 3]),
            SplineAtt(TileKey, i64, [f64; 3]),
        }
        let sels = self.selection();
        let mut updates: Vec<Target> = Vec::new();
        for s in &sels {
            match *s {
                Sel::Object(k, id) => {
                    if let Some((rot, world)) = self.doc.as_ref().and_then(|doc| {
                        let o = doc.object(k, id)?;
                        let abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false);
                        Some((o.rot, doc.object_world(k, o, abs)))
                    }) {
                        if let Some(normal) = self.surface_normal_under(assets, world, Some(Sel::Object(k, id))) {
                            updates.push(Target::Free(k, id, rotation_on_surface(rot, normal)));
                        }
                    } else if let Some((own_rot, pose)) = self.doc.as_ref().and_then(|doc| {
                        let ob = doc.tiles.get(&k)?.tile.attach_objects.iter().find(|o| o.id == id)?;
                        let (pose, _) = pose_of_map_object(doc, assets, k, id)?;
                        Some((ob.rot, pose))
                    }) {
                        if let Some(normal) = self.surface_normal_under(assets, pose.pos, Some(Sel::Object(k, id))) {
                            let cur_world_q = DQuat::from_mat4(&pose.rot.as_dmat4()).normalize();
                            if let Some(target_world_q) = aligned_world_quat(cur_world_q, normal) {
                                // `Pose::attached`: `world = ypr(own) * (attach_rot * parent_rot)`
                                let parent_attach_q = ypr_quat(own_rot).inverse() * cur_world_q;
                                let own_q_new = (target_world_q * parent_attach_q.inverse()).normalize();
                                updates.push(Target::AttachObj(k, id, ypr_rot(own_q_new)));
                            }
                        }
                    }
                }
                Sel::Attached(k, id) => {
                    let Some((own_rot, pose)) = self.doc.as_ref().and_then(|doc| {
                        let a = doc.attachment(k, id)?;
                        let first = crate::selection::attachment_first(doc, k, id)?;
                        Some((a.rot, first.pose))
                    }) else {
                        continue;
                    };
                    if let Some(normal) = self.surface_normal_under(assets, pose.pos, Some(Sel::Attached(k, id))) {
                        let cur_world_q = DQuat::from_mat4(&pose.rot.as_dmat4()).normalize();
                        if let Some(target_world_q) = aligned_world_quat(cur_world_q, normal) {
                            // `tile_row_objects`: `world = spline_frame * ypr(own)`
                            let spline_frame_q = cur_world_q * ypr_quat(own_rot).inverse();
                            let own_q_new = (spline_frame_q.inverse() * target_world_q).normalize();
                            updates.push(Target::SplineAtt(k, id, ypr_rot(own_q_new)));
                        }
                    }
                }
                Sel::Spline(..) => {}
            }
        }
        if updates.is_empty() {
            return 0;
        }
        let Some(doc) = self.doc.as_mut() else { return 0 };
        self.history.begin(tr("Lean with the surface", "Наклон по поверхности"));
        for u in &updates {
            match *u {
                Target::Free(k, id, rot) => {
                    self.history.touch_tile(doc, k);
                    if let Some(t) = doc.tiles.get_mut(&k) {
                        if let Some(o) = t.tile.objects.iter_mut().find(|o| o.id == id) {
                            o.rot = rot;
                        }
                        t.touch_content();
                    }
                }
                Target::AttachObj(k, id, rot) => {
                    self.history.touch_tile(doc, k);
                    if let Some(t) = doc.tiles.get_mut(&k) {
                        if let Some(o) = t.tile.attach_objects.iter_mut().find(|o| o.id == id) {
                            o.rot = rot;
                        }
                        t.touch_content();
                    }
                }
                Target::SplineAtt(k, id, rot) => {
                    self.history.touch_tile(doc, k);
                    if let Some(a) = doc.attachment_mut(k, id) {
                        a.rot = rot;
                    }
                    if let Some(t) = doc.tiles.get_mut(&k) {
                        t.touch_content();
                    }
                }
            }
        }
        crate::editor::sync_entry_points(doc);
        self.history.commit();
        updates.len()
    }
}

/// World quaternion aligning local `+Z` (up) with `normal` while preserving the horizontal
/// bearing of `cur_world_q * +Y`.
fn aligned_world_quat(cur_world_q: DQuat, normal: DVec3) -> Option<DQuat> {
    let up = normal.normalize_or_zero();
    if up.z <= 1e-4 {
        return None;
    }
    let cur_fwd = cur_world_q * DVec3::Y;
    let horiz = cur_fwd.truncate().normalize_or_zero();
    if horiz.length_squared() < 1e-8 {
        return None;
    }
    // Project `horiz` vertically onto the tangent plane so `fwd · up == 0` with identical XY bearing.
    let fz = -(horiz.x * up.x + horiz.y * up.y) / up.z;
    let fwd = DVec3::new(horiz.x, horiz.y, fz).normalize();
    let right = fwd.cross(up).normalize();
    Some(DQuat::from_mat3(&DMat3::from_cols(right, fwd, up)))
}

/// Exact inverse pair of `omsi_geometry::object_rotation_ypr(map_rotation(rot))` used by
/// `[splineAttachement]` and `[attachObj]`.
fn ypr_quat(rot: [f64; 3]) -> DQuat {
    let r = omsi_geometry::map_rotation(rot);
    DQuat::from_rotation_z((-r[0]).to_radians()) * DQuat::from_rotation_x(r[1].to_radians()) * DQuat::from_rotation_y(r[2].to_radians())
}

fn ypr_rot(q: DQuat) -> [f64; 3] {
    let (z, x, y) = q.to_euler(glam::EulerRot::ZXY);
    let clean = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
    let heading = (-z.to_degrees()).rem_euclid(360.0);
    [clean(heading), clean(-x.to_degrees()), clean(-y.to_degrees())]
}

/// Exact OMSI `[heading, pitch, roll]` rotation that aligns the object's local `+Z` (up) with
/// `normal` while keeping its horizontal forward (`+Y`) bearing unchanged.
pub fn rotation_on_surface(cur_rot: [f64; 3], normal: DVec3) -> [f64; 3] {
    let mut cur_q = crate::gizmo::object_quat(cur_rot);
    if (cur_q * DVec3::Y).truncate().length_squared() < 1e-8 {
        cur_q = crate::gizmo::object_quat([cur_rot[0], 0.0, 0.0]);
    }
    aligned_world_quat(cur_q, normal).map(crate::gizmo::object_rot).unwrap_or(cur_rot)
}

fn sample_object_surface(pose: crate::place::Pose, model: &crate::assets::ObjectModel, p: DVec2, consider: &mut impl FnMut(f64, DVec3)) {
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for sx in [model.lo.x, model.hi.x] {
        for sy in [model.lo.y, model.hi.y] {
            for sz in [model.lo.z, model.hi.z] {
                let w = pose.pos + pose.rot.transform_vector3(Vec3::new(sx, sy, sz)).as_dvec3();
                lo = lo.min(w.truncate());
                hi = hi.max(w.truncate());
            }
        }
    }
    if !lo.x.is_finite() || p.x < lo.x - 1e-3 || p.x > hi.x + 1e-3 || p.y < lo.y - 1e-3 || p.y > hi.y + 1e-3 {
        return;
    }
    for part in &model.parts {
        let w: Vec<DVec3> = part.mesh.positions.iter().map(|v| pose.pos + pose.rot.transform_vector3(*v).as_dvec3()).collect();
        let one_sided = part.mesh.one_sided;
        for tri in part.mesh.indices.chunks_exact(3) {
            let idx = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if idx.iter().any(|i| *i >= w.len()) {
                continue;
            }
            let (a, b, d) = (w[idx[0]], w[idx[1]], w[idx[2]]);
            let tlo = a.truncate().min(b.truncate()).min(d.truncate());
            let thi = a.truncate().max(b.truncate()).max(d.truncate());
            if p.x < tlo.x - 1e-3 || p.x > thi.x + 1e-3 || p.y < tlo.y - 1e-3 || p.y > thi.y + 1e-3 {
                continue;
            }
            let n = (d - a).cross(b - a);
            let len = n.length();
            if len < 1e-6 {
                continue;
            }
            let mut unit_n = n / len;
            if one_sided {
                if unit_n.z <= 0.3 {
                    continue;
                }
            } else {
                if unit_n.z.abs() <= 0.3 {
                    continue;
                }
                if unit_n.z < 0.0 {
                    unit_n = -unit_n;
                }
            }
            if let Some(z) = face_z(a, b, d, p) {
                consider(z, unit_n);
            }
        }
    }
}

fn sample_spline_surface(sp: &omsi_map::MapSpline, org: DVec2, model: Option<&crate::assets::SplineModel>, p: DVec2, consider: &mut impl FnMut(f64, DVec3)) {
    let mut test_tri = |p0: DVec3, p1: DVec3, p2: DVec3| {
        let tlo = p0.truncate().min(p1.truncate()).min(p2.truncate());
        let thi = p0.truncate().max(p1.truncate()).max(p2.truncate());
        if p.x < tlo.x - 1e-3 || p.x > thi.x + 1e-3 || p.y < tlo.y - 1e-3 || p.y > thi.y + 1e-3 {
            return;
        }
        let n = (p1 - p0).cross(p2 - p0);
        let len = n.length();
        if len < 1e-6 {
            return;
        }
        let mut unit_n = n / len;
        if unit_n.z.abs() <= 0.3 {
            return;
        }
        if unit_n.z < 0.0 {
            unit_n = -unit_n;
        }
        if let Some(z) = face_z(p0, p1, p2, p) {
            consider(z, unit_n);
        }
    };
    for profile in crate::editor::spline_profiles(sp, org, model) {
        for pair in profile.windows(2) {
            let (s0, s1) = (&pair[0], &pair[1]);
            let count = s0.len().min(s1.len());
            if count < 2 {
                continue;
            }
            for j in 0..(count - 1) {
                test_tri(s0[j], s0[j + 1], s1[j + 1]);
                test_tri(s0[j], s1[j + 1], s1[j]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use crate::assets::Assets;
    use crate::editor::Editor;
    use crate::selection::tests::{add_object, add_spline, flat_map};

    #[test]
    fn rotation_on_surface_matches_compound_slope_and_is_idempotent() {
        let up = glam::DVec3::new(-0.18, -0.27, 1.0).normalize();
        let start = [213.41, 1.30, -0.30];
        let want_horiz = (crate::gizmo::object_quat(start) * glam::DVec3::Y).truncate().normalize();
        let rot = super::rotation_on_surface(start, up);
        let q = crate::gizmo::object_quat(rot);
        let got_up = q * glam::DVec3::Z;
        let got_horiz = (q * glam::DVec3::Y).truncate().normalize();
        assert!((got_up - up).length() < 1e-6, "up mismatch: got {got_up:?}, want {up:?}");
        assert!((got_horiz - want_horiz).length() < 1e-6, "heading bearing drifted: got {got_horiz:?}, want {want_horiz:?}");
        let rot2 = super::rotation_on_surface(rot, up);
        for i in 0..3 {
            assert!((rot[i] - rot2[i]).abs() < 1e-6, "axis {i} changed on repeat: {rot:?} vs {rot2:?}");
        }
    }

    #[test]
    fn lean_objects_to_surface_follows_sloped_object_and_ignores_self_and_overpass() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.last_mut().unwrap().file = "sceneryobjects/deck.sco".into();
        add_object(&mut doc, (0, 0), 2, 100.0, 100.0);
        let prop = doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.last_mut().unwrap();
        prop.file = "sceneryobjects/prop.sco".into();
        prop.pos[2] = 5.25;
        prop.rot = [213.41, 0.0, 0.0];
        let mut ed = Editor::default();
        ed.open(doc);
        ed.selected = Some(crate::doc::Sel::Object((0, 0), 2));
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut deck = crate::assets::ObjectModel::default();
        deck.abs_height = true;
        deck.lo = Vec3::new(-10.0, -10.0, 0.0);
        deck.hi = Vec3::new(10.0, 10.0, 13.0);
        let z_slope = |x: f32, y: f32| 5.0 + 0.1 * x + 0.2 * y;
        deck.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![
                    Vec3::new(-10.0, -10.0, 1.0),
                    Vec3::new(10.0, -10.0, 1.0),
                    Vec3::new(10.0, 10.0, 1.0),
                    Vec3::new(-10.0, 10.0, 1.0),
                    Vec3::new(-10.0, -10.0, z_slope(-10.0, -10.0)),
                    Vec3::new(10.0, -10.0, z_slope(10.0, -10.0)),
                    Vec3::new(10.0, 10.0, z_slope(10.0, 10.0)),
                    Vec3::new(-10.0, 10.0, z_slope(-10.0, 10.0)),
                    Vec3::new(-10.0, -10.0, 12.0),
                    Vec3::new(10.0, -10.0, 12.0),
                    Vec3::new(10.0, 10.0, 12.0),
                    Vec3::new(-10.0, 10.0, 12.0),
                ],
                indices: vec![0, 3, 2, 0, 2, 1, 4, 7, 6, 4, 6, 5, 8, 11, 10, 8, 10, 9],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/deck.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(deck)));
        let mut prop_model = crate::assets::ObjectModel::default();
        prop_model.abs_height = true;
        prop_model.lo = Vec3::new(-1.0, -1.0, 0.0);
        prop_model.hi = Vec3::new(1.0, 1.0, 2.0);
        prop_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(-1.0, 1.0, 0.0)],
                indices: vec![0, 3, 2, 0, 2, 1],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/prop.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(prop_model)));
        let updated = ed.lean_objects_to_surface(&mut assets);
        assert_eq!(updated, 1);
        let rot = ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap().rot;
        let want_up = glam::DVec3::new(-0.1, -0.2, 1.0).normalize();
        let got_up = crate::gizmo::object_quat(rot) * glam::DVec3::Z;
        assert!((got_up - want_up).length() < 1e-4, "object did not align with sloped deck: got {got_up:?}, want {want_up:?}, rot={rot:?}");
        ed.undo();
        let undone = ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap().rot;
        assert!((undone[1]).abs() < 1e-6 && (undone[2]).abs() < 1e-6);
    }

    #[test]
    fn lean_objects_to_surface_follows_graded_and_canted_spline() {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 7, 100.0, 80.0, 0.0, 40.0, 0, 0);
        let sp = doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.last_mut().unwrap();
        sp.pos[2] = 2.0;
        sp.grad_start = 10.0;
        sp.grad_end = 10.0;
        sp.cant_start = 8.0;
        sp.cant_end = 8.0;
        add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
        let prop = doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.last_mut().unwrap();
        prop.file = "sceneryobjects/prop.sco".into();
        prop.pos[2] = 5.0;
        prop.rot = [30.0, 0.0, 0.0];
        let mut ed = Editor::default();
        ed.open(doc);
        ed.selected = Some(crate::doc::Sel::Object((0, 0), 1));
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut prop_model = crate::assets::ObjectModel::default();
        prop_model.abs_height = true;
        assets.objects.insert("sceneryobjects/prop.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(prop_model)));
        let road = crate::assets::SplineModel {
            def: omsi_scenery::Spline {
                half_cant_width: Some(4.0),
                profiles: vec![omsi_scenery::SplineProfile {
                    points: vec![
                        omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                        omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: 4.0,
        };
        assets.splines.insert("splines/road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
        assert_eq!(ed.lean_objects_to_surface(&mut assets), 1);
        let rot = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().rot;
        let up = crate::gizmo::object_quat(rot) * glam::DVec3::Z;
        assert!(up.y < -0.05, "expected pitch toward -Y from +10% grade, got {up:?}");
        assert!(up.x.abs() > 0.05, "expected roll from 8% cant, got {up:?}");
    }

    #[test]
    fn lean_objects_to_surface_returns_zero_when_nothing_underneath() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.selected = Some(crate::doc::Sel::Object((0, 0), 1));
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        assert_eq!(ed.lean_objects_to_surface(&mut assets), 0);
    }

    #[test]
    fn lean_objects_to_surface_supports_spline_attached_object() {
        for tilt in [false, true] {
            let mut doc = flat_map(1);
            add_spline(&mut doc, (0, 0), 7, 100.0, 80.0, 25.0, 40.0, 0, 0);
            let sp = doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.last_mut().unwrap();
            sp.pos[2] = 2.0;
            sp.grad_start = 10.0;
            sp.grad_end = 10.0;
            sp.cant_start = 8.0;
            sp.cant_end = 8.0;
            doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
                file: "sceneryobjects/prop.sco".into(),
                id: 50,
                spline_index: 0,
                offset: [1.0, 0.2, 20.0],
                rot: [15.0, 0.0, 0.0],
                tilt,
                ..Default::default()
            });
            let mut ed = Editor::default();
            ed.open(doc);
            ed.selected = Some(crate::doc::Sel::Attached((0, 0), 50));
            let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
            let mut prop_model = crate::assets::ObjectModel::default();
            prop_model.lo = Vec3::new(-1.0, -1.0, 0.0);
            prop_model.hi = Vec3::new(1.0, 1.0, 2.0);
            prop_model.parts.push(crate::assets::Part {
                mesh: omsi_geometry::MeshData {
                    one_sided: true,
                    positions: vec![Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(-1.0, 1.0, 0.0)],
                    indices: vec![0, 3, 2, 0, 2, 1],
                    ..Default::default()
                },
                materials: Vec::new(),
                texts: Vec::new(),
                freetex: Vec::new(),
                visible: None,
                faded: None,
            });
            assets.objects.insert("sceneryobjects/prop.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(prop_model)));
            let road = crate::assets::SplineModel {
                def: omsi_scenery::Spline {
                    half_cant_width: Some(4.0),
                    profiles: vec![omsi_scenery::SplineProfile {
                        points: vec![
                            omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                            omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                materials: Vec::new(),
                half_width: 4.0,
            };
            assets.splines.insert("splines/road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
            let before = crate::selection::attachment_first(ed.doc.as_ref().unwrap(), (0, 0), 50).unwrap();
            let want_normal = ed.surface_normal_under(&mut assets, before.pose.pos, Some(crate::doc::Sel::Attached((0, 0), 50))).expect("spline surface");
            let want_horiz = before.pose.rot.transform_vector3(Vec3::Y).as_dvec3().truncate().normalize();
            assert_eq!(ed.lean_objects_to_surface(&mut assets), 1);
            let after = crate::selection::attachment_first(ed.doc.as_ref().unwrap(), (0, 0), 50).unwrap();
            let got_up = after.pose.rot.transform_vector3(Vec3::Z).as_dvec3().normalize();
            let got_horiz = after.pose.rot.transform_vector3(Vec3::Y).as_dvec3().truncate().normalize();
            assert!((got_up - want_normal).length() < 1e-4, "tilt={tilt}: up mismatch got {got_up:?}, want {want_normal:?}");
            assert!((got_horiz - want_horiz).length() < 1e-4, "tilt={tilt}: heading drifted got {got_horiz:?}, want {want_horiz:?}");
            let rot_once = ed.doc.as_ref().unwrap().attachment((0, 0), 50).unwrap().rot;
            assert_eq!(ed.lean_objects_to_surface(&mut assets), 1);
            let rot_twice = ed.doc.as_ref().unwrap().attachment((0, 0), 50).unwrap().rot;
            for i in 0..3 {
                assert!((rot_once[i] - rot_twice[i]).abs() < 1e-4, "tilt={tilt}: axis {i} changed on repeat {rot_once:?} vs {rot_twice:?}");
            }
            ed.undo();
            ed.undo();
            assert_eq!(ed.doc.as_ref().unwrap().attachment((0, 0), 50).unwrap().rot, [15.0, 0.0, 0.0]);
        }
    }
}
