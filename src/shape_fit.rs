//! Fit To Mesh: what lies under a custom shape (the faces of roads and splines as they are
//! drawn, with their height, gradient and banking, and of objects), gathered once round it in
//! cells of the ground, so that each of its points can be laid on the surface under it many
//! times a frame while it is dragged. Where nothing is under a point, the ground is.

use std::collections::HashMap;

use glam::{DVec2, DVec3, Vec3};

use crate::assets::Assets;
use crate::doc::{tile_origin, tile_size, Document, Sel, TileKey};

/// The side of a cell (m).
const CELL: f64 = 2.0;
/// How far above a point's height a surface may lie and still be the one it is laid on (m):
/// a kerb or a step up, not a bridge overhead.
const REACH_UP: f64 = 1.0;
/// How much round the shape is gathered (m), so that a drag does not leave it at once.
pub const MARGIN: f64 = 30.0;

/// The faces under an area, in world space.
#[derive(Default)]
pub struct Cover {
    pub lo: DVec2,
    pub hi: DVec2,
    tris: Vec<[DVec3; 3]>,
    cells: HashMap<(i64, i64), Vec<u32>>,
}

fn cell(p: DVec2) -> (i64, i64) {
    ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64)
}

/// Height of triangle `a b c` at `p`, when `p` lies in it.
fn face_z(t: &[DVec3; 3], p: DVec2) -> Option<f64> {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (b.truncate() - a.truncate(), c.truncate() - a.truncate(), p - a.truncate());
    let d = ab.x * ac.y - ab.y * ac.x;
    if d.abs() < 1e-9 {
        return None;
    }
    let u = (ap.x * ac.y - ap.y * ac.x) / d;
    let v = (ab.x * ap.y - ab.y * ap.x) / d;
    (u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6).then_some(a.z + (b.z - a.z) * u + (c.z - a.z) * v)
}

impl Cover {
    /// Whether the box `lo..hi` lies inside what was gathered.
    pub fn contains(&self, lo: DVec2, hi: DVec2) -> bool {
        self.hi.x > self.lo.x && lo.x >= self.lo.x && lo.y >= self.lo.y && hi.x <= self.hi.x && hi.y <= self.hi.y
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.tris.len()
    }

    /// A face kept, if it lies over the area and faces more up than sideways (walls and
    /// undersides are no surface to lie on).
    pub fn push(&mut self, t: [DVec3; 3]) {
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        let len = n.length();
        if len < 1e-9 || (n.z / len).abs() <= 0.3 {
            return;
        }
        let lo = t[0].truncate().min(t[1].truncate()).min(t[2].truncate());
        let hi = t[0].truncate().max(t[1].truncate()).max(t[2].truncate());
        if hi.x < self.lo.x || hi.y < self.lo.y || lo.x > self.hi.x || lo.y > self.hi.y {
            return;
        }
        let i = self.tris.len() as u32;
        self.tris.push(t);
        let (c0, c1) = (cell(lo.max(self.lo)), cell(hi.min(self.hi)));
        for x in c0.0..=c1.0 {
            for y in c0.1..=c1.1 {
                self.cells.entry((x, y)).or_default().push(i);
            }
        }
    }

    /// The surface a point at `p`, now at height `near`, is laid on: the highest face under it
    /// not more than a step above it, else the lowest above that; None where no face is (the
    /// ground is then the caller's).
    pub fn z_at(&self, p: DVec2, near: f64) -> Option<f64> {
        let list = self.cells.get(&cell(p))?;
        let mut below: Option<f64> = None;
        let mut above: Option<f64> = None;
        for &i in list {
            let Some(z) = face_z(&self.tris[i as usize], p) else { continue };
            if z <= near + REACH_UP {
                below = Some(below.map_or(z, |b| b.max(z)));
            } else {
                above = Some(above.map_or(z, |a| a.min(z)));
            }
        }
        below.or(above)
    }

    /// Roads, splines and objects round `lo..hi` (and `MARGIN` more), except `skip` (the
    /// shape itself), trees, and what the view hides (`hide`: trees, objects, splines).
    pub fn gather(doc: &Document, assets: &mut Assets, lo: DVec2, hi: DVec2, skip: Option<Sel>, hide: [bool; 3]) -> Cover {
        let (lo, hi) = (lo - DVec2::splat(MARGIN), hi + DVec2::splat(MARGIN));
        let mut cover = Cover { lo, hi, ..Default::default() };
        let near_tile = |k: TileKey| {
            // (a road or a big mesh standing on one tile may reach far over the next)
            let org = tile_origin(k);
            let pad = 600.0;
            hi.x >= org.x - pad && lo.x <= org.x + tile_size() + pad && hi.y >= org.y - pad && lo.y <= org.y + tile_size() + pad
        };
        for (k, t) in doc.tiles.iter().filter(|(k, _)| near_tile(**k)) {
            let org = tile_origin(*k);
            if !hide[2] {
                for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 1e-3) {
                    let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                    let reach = s.length + 60.0;
                    if start.x < lo.x - reach || start.x > hi.x + reach || start.y < lo.y - reach || start.y > hi.y + reach {
                        continue;
                    }
                    let Some(model) = assets.spline(&s.file) else { continue };
                    if model.is_ai_path() {
                        continue;
                    }
                    // (the road's faces as they are drawn, and as the game draws them)
                    let Some(mesh) = crate::render::build_spline(&model, s, org) else { continue };
                    let at = |i: u32| mesh.positions.get(i as usize).map(|p| p.as_dvec3() + DVec3::new(org.x, org.y, 0.0));
                    for [i, j, k] in mesh.indices.as_chunks::<3>().0 {
                        if let (Some(a), Some(b), Some(c)) = (at(*i), at(*j), at(*k)) {
                            cover.push([a, b, c]);
                        }
                    }
                }
            }
            if hide[1] {
                continue;
            }
            for ob in &t.tile.objects {
                if skip == Some(Sel::Object(*k, ob.id)) {
                    continue;
                }
                let Some(model) = assets.object(&ob.file) else { continue };
                if model.technical || model.parts.is_empty() || model.tree.is_some() || model.is_tree || crate::street_check::is_tree_file(&ob.file) {
                    continue;
                }
                let pose = crate::place::Pose::of_object(doc.object_world(*k, ob, model.abs_height), ob.rot);
                // (its box first: most objects are nowhere near)
                let (mut blo, mut bhi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
                for sx in [model.lo.x, model.hi.x] {
                    for sy in [model.lo.y, model.hi.y] {
                        for sz in [model.lo.z, model.hi.z] {
                            let w = pose.pos + pose.rot.transform_vector3(Vec3::new(sx, sy, sz)).as_dvec3();
                            blo = blo.min(w.truncate());
                            bhi = bhi.max(w.truncate());
                        }
                    }
                }
                if !blo.x.is_finite() || bhi.x < lo.x || bhi.y < lo.y || blo.x > hi.x || blo.y > hi.y {
                    continue;
                }
                for part in &model.parts {
                    let w: Vec<DVec3> = part.mesh.positions.iter().map(|v| pose.pos + pose.rot.transform_vector3(*v).as_dvec3()).collect();
                    for tri in part.mesh.indices.as_chunks::<3>().0 {
                        let idx = tri.map(|i| i as usize);
                        if idx.iter().any(|i| *i >= w.len()) {
                            continue;
                        }
                        cover.push([w[idx[0]], w[idx[1]], w[idx[2]]]);
                    }
                }
            }
        }
        cover
    }
}

/// Where Fit To Mesh lays a point at `p` (world): on the surface under it, else on the
/// ground (`ground`), `offset` above.
pub fn lay(cover: &Cover, ground: &dyn Fn(DVec2) -> Option<f64>, p: DVec3, offset: f64) -> DVec3 {
    let z = cover.z_at(p.truncate(), p.z - offset).or_else(|| ground(p.truncate()));
    match z {
        Some(z) => DVec3::new(p.x, p.y, z + offset),
        None => p,
    }
}

#[cfg(test)]
mod tests {
    use glam::{DMat4, Vec3};

    use super::*;
    use crate::assets::{Slot, SplineModel};
    use crate::selection::tests::{add_spline, flat_map};
    use crate::shape::CustomShape;

    /// A 9 m road, flat across, as a `.sli` with one profile.
    fn road(assets: &mut Assets) {
        let road = SplineModel {
            def: omsi_scenery::Spline {
                half_cant_width: Some(4.5),
                profiles: vec![omsi_scenery::SplineProfile {
                    points: vec![omsi_scenery::SplineProfilePoint { x: -4.5, z: 0.0, ..Default::default() }, omsi_scenery::SplineProfilePoint { x: 4.5, z: 0.0, ..Default::default() }],
                    ..Default::default()
                }],
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: 4.5,
        };
        assets.splines.insert("splines/road.sli".into(), Slot::Ready(std::sync::Arc::new(road)));
    }

    fn assets() -> Assets {
        Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"))
    }

    /// A road bending right (radius 40 m) over 60 m, climbing 6 % and banked 8 % into the bend,
    /// 3 m above the ground.
    fn curved_banked() -> (Document, omsi_geometry::SplineCurve) {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 7, 100.0, 60.0, 20.0, 60.0, 0, 0);
        let sp = doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.last_mut().unwrap();
        sp.pos[2] = 3.0;
        sp.radius = 40.0;
        sp.grad_start = 6.0;
        sp.grad_end = 6.0;
        sp.cant_start = 8.0;
        sp.cant_end = 8.0;
        let sp = sp.clone();
        let mut a = assets();
        road(&mut a);
        let model = a.spline("splines/road.sli").unwrap();
        let curve = omsi_geometry::SplineCurve::from_map(&sp, tile_origin((0, 0))).with_sli(&model.def);
        (doc, curve)
    }

    /// The road's own height under `p`, from its curve (the nearest of a fine net of its
    /// points, found apart from the cover's faces).
    fn road_z(curve: &omsi_geometry::SplineCurve, p: DVec2) -> Option<f64> {
        let mut best: Option<(f64, f64)> = None;
        let n = (curve.length * 20.0) as usize;
        for i in 0..=n {
            let s = curve.length * i as f64 / n as f64;
            for k in 0..=90 {
                let x = -4.5 + 9.0 * k as f64 / 90.0;
                let q = omsi_geometry::skewed_point(curve, s, x, 0.0).0;
                let d = (q.truncate() - p).length();
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, q.z));
                }
            }
        }
        best.filter(|b| b.0 < 0.08).map(|b| b.1)
    }

    #[test]
    fn a_point_is_laid_on_the_curved_banked_road() {
        let (doc, curve) = curved_banked();
        let mut a = assets();
        road(&mut a);
        let cover = Cover::gather(&doc, &mut a, DVec2::new(80.0, 40.0), DVec2::new(160.0, 140.0), None, [false; 3]);
        assert!(cover.len() > 0);
        let ground = |p: DVec2| Some(doc.ground(p));
        for (s, x) in [(5.0, -4.0), (20.0, 0.0), (33.0, 3.9), (50.0, -2.5), (58.0, 4.2)] {
            let on = omsi_geometry::skewed_point(&curve, s, x, 0.0).0;
            // (from well above and from the ground under it)
            for from in [on.z + 0.8, 0.0] {
                let got = lay(&cover, &ground, DVec3::new(on.x, on.y, from), 0.02);
                assert!((got.z - (on.z + 0.02)).abs() < 0.03, "s {s} x {x} from {from}: {} against {}", got.z, on.z);
            }
        }
        // (off the road: the ground)
        let off = lay(&cover, &ground, DVec3::new(10.0, 10.0, 5.0), 0.02);
        assert!((off.z - 0.02).abs() < 1e-9);
    }

    #[test]
    fn a_bridge_overhead_is_not_taken_for_the_road() {
        let mut cover = Cover { lo: DVec2::splat(-10.0), hi: DVec2::splat(10.0), ..Default::default() };
        let quad = |z: f64, c: &mut Cover| {
            c.push([DVec3::new(-5.0, -5.0, z), DVec3::new(5.0, -5.0, z), DVec3::new(5.0, 5.0, z)]);
            c.push([DVec3::new(-5.0, -5.0, z), DVec3::new(5.0, 5.0, z), DVec3::new(-5.0, 5.0, z)]);
        };
        quad(0.0, &mut cover);
        quad(6.0, &mut cover);
        assert_eq!(cover.z_at(DVec2::new(1.0, 1.0), 0.1), Some(0.0));
        assert_eq!(cover.z_at(DVec2::new(1.0, 1.0), 6.3), Some(6.0));
        // (a kerb a step up is climbed)
        assert_eq!(cover.z_at(DVec2::new(1.0, 1.0), -0.5), Some(0.0));
        // (a wall is no surface)
        cover.push([DVec3::new(-5.0, 0.0, 0.0), DVec3::new(5.0, 0.0, 0.0), DVec3::new(5.0, 0.0, 3.0)]);
        assert_eq!(cover.len(), 4);
    }

    /// The shape as the edit session lays it: through its object's place in the world.
    fn fitted_mesh(shape: &CustomShape, place: DMat4, cover: &Cover, doc: &Document) -> Vec<DVec3> {
        let inv = place.inverse();
        let ground = |p: DVec2| Some(doc.ground(p));
        let off = shape.fit.offset as f64;
        let fit = |p: Vec3| -> Vec3 {
            let w = place.transform_point3(p.as_dvec3());
            inv.transform_point3(lay(cover, &ground, w, off)).as_vec3()
        };
        let mut s = shape.clone();
        s.fit_vertices(&fit);
        let m = s.mesh(Some(&fit));
        m.positions.iter().map(|p| place.transform_point3(p.as_dvec3())).collect()
    }

    #[test]
    fn a_shape_dragged_along_the_curve_follows_its_height_and_banking() {
        let (doc, curve) = curved_banked();
        let mut a = assets();
        road(&mut a);
        let cover = Cover::gather(&doc, &mut a, DVec2::new(80.0, 40.0), DVec2::new(160.0, 140.0), None, [false; 3]);
        // (a 6 m × 3 m plate of six vertices, its points cut to 0.5 m)
        let mut shape = CustomShape::outline([(-3.0, -1.5), (0.0, -1.5), (3.0, -1.5), (3.0, 1.5), (0.0, 1.5), (-3.0, 1.5)].iter().map(|(x, y)| Vec3::new(*x, *y, 0.0)).collect());
        shape.fit.step = 0.5;
        // (dragged in steps along the road's centre, turned with it)
        for s in [10.0, 22.0, 30.0, 44.0] {
            let c = curve.point_at(s);
            let ahead = (curve.point_at(s + 0.5) - c).truncate().normalize();
            let heading = ahead.y.atan2(ahead.x) - std::f64::consts::FRAC_PI_2;
            let place = DMat4::from_rotation_translation(glam::DQuat::from_rotation_z(heading), DVec3::new(c.x, c.y, 0.0));
            let pts = fitted_mesh(&shape, place, &cover, &doc);
            assert!(pts.len() > 50);
            let (mut zlo, mut zhi) = (f64::MAX, f64::MIN);
            for p in &pts {
                let want = road_z(&curve, p.truncate()).expect("on the road");
                assert!((p.z - (want + 0.02)).abs() < 0.04, "at {s}: {p:?} against {want}");
                zlo = zlo.min(p.z);
                zhi = zhi.max(p.z);
            }
            // (banked 8 % over 6 m across: not laid flat)
            assert!(zhi - zlo > 0.4, "at {s}: {zlo}..{zhi}");
        }
    }

    #[test]
    fn the_shape_itself_is_left_out() {
        let mut doc = flat_map(1);
        crate::selection::tests::add_object(&mut doc, (0, 0), 3, 50.0, 50.0);
        let mut a = assets();
        let mut slab = crate::assets::ObjectModel { abs_height: false, lo: glam::Vec3::splat(-5.0), hi: glam::Vec3::splat(5.0), ..Default::default() };
        slab.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData { positions: vec![Vec3::new(-5.0, -5.0, 2.0), Vec3::new(5.0, -5.0, 2.0), Vec3::new(5.0, 5.0, 2.0)], indices: vec![0, 1, 2], ..Default::default() },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        a.objects.insert("sceneryobjects/x.sco".into(), Slot::Ready(std::sync::Arc::new(slab)));
        let lo = DVec2::new(40.0, 40.0);
        let hi = DVec2::new(60.0, 60.0);
        assert!(Cover::gather(&doc, &mut a, lo, hi, None, [false; 3]).len() > 0);
        assert_eq!(Cover::gather(&doc, &mut a, lo, hi, Some(Sel::Object((0, 0), 3)), [false; 3]).len(), 0);
    }
}
