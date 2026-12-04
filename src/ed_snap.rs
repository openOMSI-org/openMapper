//! Aim-based vertex and edge snap helpers for [`Editor`]: picks what the ray meets first,
//! then snaps to that object's, row copy's, or spline's own vertices or edges so dense spline
//! profile samples behind an object do not steal the snap.

use glam::DVec3;

use crate::assets::Assets;
use crate::doc::{Document, Sel, TileKey, tile_origin};
use crate::editor::{Editor, ray_model, ray_near_edge, spline_profiles};

/// Where a free object or one hanging on a parent actually stands.
pub(crate) fn pose_of_map_object(doc: &Document, assets: &mut Assets, k: TileKey, id: i64) -> Option<(crate::place::Pose, std::sync::Arc<crate::assets::ObjectModel>)> {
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

/// The copy of a spline row the ray meets.
fn aimed_row(doc: &Document, assets: &mut Assets, k: TileKey, id: i64, o: DVec3, dir: DVec3) -> Option<(crate::place::Pose, std::sync::Arc<crate::assets::ObjectModel>)> {
    let a = doc.attachment(k, id)?;
    let model = assets.object(&a.file)?;
    let tile = doc.tiles.get(&k)?;
    let rows = crate::place::row_index(doc);
    let mut best: Option<(f64, crate::place::Pose)> = None;
    for ro in crate::place::row_objects(a, &tile.tile.splines, tile_origin(k), &rows) {
        let m = ro.pose.matrix_from(o);
        let c = m.transform_point3(model.centre());
        if !omsi_geometry::ray_near_sphere(glam::Vec3::ZERO, dir.as_vec3(), c, model.radius().max(0.5)) {
            continue;
        }
        let hit = if model.parts.is_empty() {
            let t = c.as_dvec3().dot(dir);
            (t > 0.0).then_some(t)
        } else {
            ray_model(glam::Vec3::ZERO, dir.as_vec3(), &m, &model)
        };
        if let Some(t) = hit {
            if best.as_ref().map(|(b, _)| t < *b).unwrap_or(true) {
                best = Some((t, ro.pose));
            }
        }
    }
    best.map(|(_, pose)| (pose, model))
}

fn mesh_verts(pose: crate::place::Pose, model: &crate::assets::ObjectModel) -> Vec<DVec3> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for part in &model.parts {
        for &p in &part.mesh.positions {
            let key = ((p.x * 200.0).round() as i64, (p.y * 200.0).round() as i64, (p.z * 200.0).round() as i64);
            if seen.insert(key) {
                out.push(pose.pos + pose.rot.transform_vector3(p).as_dvec3());
            }
        }
    }
    if seen.is_empty() {
        out.push(pose.pos);
        let (lo, hi) = (model.lo, model.hi);
        if lo != hi {
            for x in [lo.x, hi.x] {
                for y in [lo.y, hi.y] {
                    for z in [lo.z, hi.z] {
                        out.push(pose.pos + pose.rot.transform_vector3(glam::Vec3::new(x, y, z)).as_dvec3());
                    }
                }
            }
        }
    }
    for (h, _) in &model.helpers {
        out.push(pose.pos + pose.rot.transform_vector3(glam::Vec3::new(h[0], h[1], h[2])).as_dvec3());
    }
    out
}

fn mesh_edges(pose: crate::place::Pose, model: &crate::assets::ObjectModel) -> Vec<[DVec3; 2]> {
    let mut mesh_edges = Vec::new();
    let mut seen_edges = std::collections::HashSet::new();
    for (part_idx, part) in model.parts.iter().enumerate() {
        let pos = &part.mesh.positions;
        for tri in part.mesh.indices.chunks_exact(3) {
            let idxs = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if idxs.iter().any(|i| *i >= pos.len()) {
                continue;
            }
            for (a, b) in [(idxs[0], idxs[1]), (idxs[1], idxs[2]), (idxs[2], idxs[0])] {
                let key = (part_idx, if a < b { (a, b) } else { (b, a) });
                if !seen_edges.insert(key) {
                    continue;
                }
                let pa = pose.pos + pose.rot.transform_vector3(pos[a]).as_dvec3();
                let pb = pose.pos + pose.rot.transform_vector3(pos[b]).as_dvec3();
                if (pa - pb).length_squared() > 1e-4 {
                    mesh_edges.push([pa, pb]);
                }
                if mesh_edges.len() >= 200_000 {
                    return mesh_edges;
                }
            }
        }
    }
    mesh_edges
}

/// The point whose perpendicular distance to the ray is smallest.
fn closest_on_ray(o: DVec3, dir: DVec3, pts: &[DVec3]) -> Option<DVec3> {
    let mut best: Option<(f64, DVec3)> = None;
    for &p in pts {
        let to = p - o;
        let t = to.dot(dir);
        if t <= 0.1 || t > 500.0 {
            continue;
        }
        let lat = (to - dir * t).length();
        if best.map(|(b, _)| lat < b).unwrap_or(true) {
            best = Some((lat, p));
        }
    }
    best.map(|(_, p)| p)
}

impl Editor {
    /// The mesh vertex of `sel` closest to the ray. A row is the copy the ray meets.
    fn nearest_vertex_of(&self, assets: &mut Assets, sel: Sel, o: DVec3, dir: DVec3) -> Option<DVec3> {
        let doc = self.doc.as_ref()?;
        let pts = match sel {
            Sel::Object(k, id) => {
                let (pose, model) = pose_of_map_object(doc, assets, k, id)?;
                mesh_verts(pose, &model)
            }
            Sel::Attached(k, id) => {
                let (pose, model) = aimed_row(doc, assets, k, id, o, dir)?;
                mesh_verts(pose, &model)
            }
            Sel::Spline(k, id) => {
                let sp = doc.spline(k, id)?;
                let model = assets.spline(&sp.file);
                spline_profiles(sp, tile_origin(k), model.as_deref()).into_iter().flatten().flatten().collect()
            }
        };
        closest_on_ray(o, dir, &pts)
    }

    /// What the ray meets first, then a vertex of that thing. The source object is stepped
    /// through, so the snap lands on whatever is behind it.
    pub(crate) fn vertex_on_aimed(&self, assets: &mut Assets, o: DVec3, dir: DVec3, g: Option<DVec3>, skip: &[(TileKey, i64)]) -> Option<DVec3> {
        let mut stack = Vec::new();
        self.pick_into(assets, o, dir, g, &mut stack);
        for sel in stack {
            if let Sel::Object(k, id) = sel {
                if skip.iter().any(|&(sk, sid)| sk == k && sid == id) {
                    continue;
                }
            }
            if let Some(p) = self.nearest_vertex_of(assets, sel, o, dir) {
                return Some(p);
            }
        }
        None
    }

    /// The edge of `sel` the ray passes closest to.
    fn nearest_edge_of(&self, assets: &mut Assets, sel: Sel, o: DVec3, dir: DVec3) -> Option<([DVec3; 2], DVec3)> {
        let doc = self.doc.as_ref()?;
        let mut best: Option<(f64, [DVec3; 2], DVec3)> = None;
        let consider = |a: DVec3, b: DVec3, best: &mut Option<(f64, [DVec3; 2], DVec3)>| {
            let Some((lat, along, p)) = ray_near_edge(o, dir, a, b) else { return };
            if along <= 0.1 || along > 500.0 {
                return;
            }
            if best.map(|(d, _, _)| lat < d).unwrap_or(true) {
                *best = Some((lat, [a, b], p));
            }
        };
        match sel {
            Sel::Object(k, id) => {
                let (pose, model) = pose_of_map_object(doc, assets, k, id)?;
                for e in mesh_edges(pose, &model) {
                    consider(e[0], e[1], &mut best);
                }
            }
            Sel::Attached(k, id) => {
                let (pose, model) = aimed_row(doc, assets, k, id, o, dir)?;
                for e in mesh_edges(pose, &model) {
                    consider(e[0], e[1], &mut best);
                }
            }
            Sel::Spline(k, id) => {
                let sp = doc.spline(k, id)?;
                let model = assets.spline(&sp.file);
                for profile in spline_profiles(sp, tile_origin(k), model.as_deref()) {
                    for (i, station) in profile.iter().enumerate() {
                        for w in station.windows(2) {
                            consider(w[0], w[1], &mut best);
                        }
                        if let Some(next) = profile.get(i + 1) {
                            for (a, b) in station.iter().zip(next.iter()) {
                                consider(*a, *b, &mut best);
                            }
                        }
                    }
                }
            }
        }
        best.map(|(_, e, p)| (e, p))
    }

    /// What the ray meets first, then an edge of that thing.
    pub(crate) fn edge_on_aimed(&self, assets: &mut Assets, o: DVec3, dir: DVec3, g: Option<DVec3>, skip: &[(TileKey, i64)]) -> Option<([DVec3; 2], DVec3)> {
        let mut stack = Vec::new();
        self.pick_into(assets, o, dir, g, &mut stack);
        for sel in stack {
            if let Sel::Object(k, id) = sel {
                if skip.iter().any(|&(sk, sid)| sk == k && sid == id) {
                    continue;
                }
            }
            if let Some(e) = self.nearest_edge_of(assets, sel, o, dir) {
                return Some(e);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, Vec3};

    use crate::assets::Assets;
    use crate::editor::Editor;
    use crate::selection::tests::{add_object, add_spline, flat_map};

    /// A road nearer the camera must not take the snap from an object the aim is on.
    /// The road's sample is closer to the ray than any corner of the face, but the ray
    /// meets the face, so the face's corner is the snap.
    #[test]
    fn an_aimed_object_wins_over_a_nearer_spline() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 83.0, 120.0);
        add_spline(&mut doc, (0, 0), 7, 80.36, 40.0, 0.0, 40.0, 0, 0);
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.last_mut().unwrap().pos[2] = 0.31;
        let mut ed = Editor::default();
        ed.open(doc);
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.lo = Vec3::new(-5.0, -1.0, -2.0);
        object_model.hi = Vec3::new(1.0, 1.0, 2.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![Vec3::new(-4.2, 0.0, 1.2), Vec3::new(-4.2, 0.0, -1.2), Vec3::new(-1.5, 0.0, 0.0)],
                indices: vec![0, 1, 2],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        let model = crate::assets::SplineModel {
            def: omsi_scenery::Spline {
                profiles: vec![omsi_scenery::SplineProfile {
                    points: vec![
                        omsi_scenery::SplineProfilePoint { x: -0.02, z: 0.0, ..Default::default() },
                        omsi_scenery::SplineProfilePoint { x: 0.02, z: 0.0, ..Default::default() },
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: 0.05,
        };
        assets.splines.insert("splines/road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
        let face = DVec3::new(80.0, 120.0, 0.0);
        let eye = DVec3::new(80.2, 30.0, 0.4);
        let dir = (face - eye).normalize();
        let hit = ed.vertex_at_ray(&mut assets, eye, dir, None, Some(DVec3::ZERO)).expect("a vertex");
        assert!(hit.y > 100.0, "the object is what was aimed at, got {hit}");
        assert!((hit - face).length() < 2.0, "the corner is the face under the aim, got {hit}");
    }
}
