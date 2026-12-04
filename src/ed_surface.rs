//! Surface-fitting terrain brush (`TerrainMode::ToSurface`): fits terrain samples inside the
//! brush circle to just under the lowest object or spline surface covering each point, plus an
//! optional adjustable height offset.

use glam::{DVec2, DVec3, Vec3};

use crate::assets::Assets;
use crate::doc::{TileKey, tile_origin, tile_size};
use crate::ed_snap::pose_of_map_object;
use crate::editor::{Editor, Tool};

struct SplineCover {
    at: DVec2,
    z: f64,
    half: f64,
}

struct CoverObj {
    lo: DVec2,
    hi: DVec2,
    /// Whether the map places it at an absolute height. One that follows the ground cannot
    /// have the ground raised under it: the ground would lift it, and the next stroke would
    /// lift both again (a mound that grows every stroke).
    abs: bool,
    /// Whether the `.sco` marks this object as a ground/road surface (`[surface]` or
    /// `[rendertype] surface`). Absolute surface objects can lift flat ground up to high
    /// hillside roads; non-surface objects cap lifting so tall roofs do not spike the ground.
    surface: bool,
    grid: ObjectGrid,
}

/// A mesh as 1 m cells (world x, y) holding the upward-facing triangles that cross each cell.
/// The height at a sample is the faces' own barycentric interpolation there, so a slope stays
/// a slope.
///
/// For one-sided OMSI `.o3d` meshes (Direct3D clockwise front faces, matching the renderer's
/// `FrontFace::Cw` and `compute_normals_d3d`), only faces whose front side points upward
/// (`(d - a).cross(b - a).z / len > 0.3`) are kept: walls and undersides of floors, bridges,
/// or foundations are excluded. Two-sided meshes (`!one_sided`) are visible from both sides,
/// so any non-vertical face counts.
#[derive(Default)]
struct ObjectGrid {
    /// (a, b, c): the mesh's upward-facing triangles overlapping the brush, in world space.
    tris: Vec<(DVec3, DVec3, DVec3)>,
    /// The faces that may cross a cell.
    cells: std::collections::HashMap<(i64, i64), Vec<u32>>,
}

/// The side of `ObjectGrid`'s cells (m).
const COVER_CELL: f64 = 1.0;
/// How far under the ground a ground-relative object's surface may lie and still be taken
/// for that ground's own shape rather than a step to another tile's height (m).
const COVER_NEAR: f64 = 2.0;

impl ObjectGrid {
    fn cell(&self, p: DVec2) -> (i64, i64) {
        ((p.x / COVER_CELL).floor() as i64, (p.y / COVER_CELL).floor() as i64)
    }

    /// The lowest upward-facing triangle of this mesh crossing `p` whose height lies within
    /// `[min_z, max_z]`. Filtering inside the cell ensures a stray face hundreds of metres
    /// below (or a high roof above) never shadows the real surface at the same spot.
    fn surface_at(&self, p: DVec2, min_z: f64, max_z: f64) -> Option<f64> {
        let list = self.cells.get(&self.cell(p))?;
        let mut best = f64::INFINITY;
        for &i in list {
            let (a, b, c) = self.tris[i as usize];
            let Some(z) = face_z(a, b, c, p) else { continue };
            if z < min_z || z > max_z {
                continue;
            }
            best = best.min(z);
        }
        best.is_finite().then_some(best)
    }
}

#[derive(Default)]
pub(crate) struct SurfaceCover {
    splines: Vec<SplineCover>,
    objects: Vec<CoverObj>,
}

fn push_cover(cover: &mut SurfaceCover, pose: crate::place::Pose, model: std::sync::Arc<crate::assets::ObjectModel>, abs: bool, c: DVec2, r: f64) {
    if model.parts.is_empty() {
        return;
    }
    // World XY bounding box of the rotated model: handles both small props and multi-kilometre
    // meshes whose pivot lies far from the geometry.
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
    if !lo.x.is_finite() || hi.x < c.x - r || lo.x > c.x + r || hi.y < c.y - r || lo.y > c.y + r {
        return;
    }
    let grid = object_grid(pose, &model, c, r);
    if grid.cells.is_empty() {
        return;
    }
    cover.objects.push(CoverObj { lo, hi, abs, surface: model.surface, grid });
}

/// The mesh's upward-facing triangles in 1 m cells overlapping the brush.
fn object_grid(pose: crate::place::Pose, model: &crate::assets::ObjectModel, c: DVec2, r: f64) -> ObjectGrid {
    let inner = r + COVER_CELL;
    let lo_box = c - DVec2::splat(inner);
    let hi_box = c + DVec2::splat(inner);
    let mut grid = ObjectGrid::default();
    for part in &model.parts {
        let w: Vec<DVec3> = part.mesh.positions.iter().map(|v| pose.pos + pose.rot.transform_vector3(*v).as_dvec3()).collect();
        let one_sided = part.mesh.one_sided;
        for tri in part.mesh.indices.chunks_exact(3) {
            let idx = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if idx.iter().any(|i| *i >= w.len()) {
                continue;
            }
            let (a, b, d) = (w[idx[0]], w[idx[1]], w[idx[2]]);
            let lo = a.truncate().min(b.truncate()).min(d.truncate());
            let hi = a.truncate().max(b.truncate()).max(d.truncate());
            if hi.x < lo_box.x || lo.x > hi_box.x || hi.y < lo_box.y || lo.y > hi_box.y {
                continue;
            }
            // One-sided `.o3d` meshes use Direct3D clockwise front faces, so `(d - a) × (b - a)`
            // points out of the visible front side; only faces sloping upward (`nz > 0.3`) count,
            // excluding walls and undersides. Two-sided meshes are visible from both sides.
            let n = (d - a).cross(b - a);
            let len = n.length();
            if len < 1e-6 {
                continue;
            }
            let nz = n.z / len;
            let up = if one_sided { nz > 0.3 } else { nz.abs() > 0.3 };
            if !up {
                continue;
            }
            let ti = grid.tris.len() as u32;
            grid.tris.push((a, b, d));
            let (i0, j0) = grid.cell(lo.max(lo_box));
            let (i1, j1) = grid.cell(hi.min(hi_box));
            for i in i0..=i1 {
                for j in j0..=j1 {
                    grid.cells.entry((i, j)).or_default().push(ti);
                }
            }
        }
    }
    grid
}

/// Height of triangle `a b c` at `p`, when `p` lies in it.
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

/// The lowest object or spline surface over `p`, as the brush should leave the ground.
/// None when nothing covers that spot.
pub(crate) fn lowest_surface(cover: &SurfaceCover, p: DVec2, floor: f64, offset: f64) -> Option<f64> {
    let mut z: Option<f64> = None;
    let take = |z: &mut Option<f64>, v: f64| *z = Some(z.map(|a| a.min(v)).unwrap_or(v));
    let extra_up = (-offset).max(0.0);
    let extra_down = offset.max(0.0);
    for s in &cover.splines {
        // (a road or a bridge deck far above the ground would spike it)
        if (s.at - p).length() <= s.half && s.z >= floor - 120.0 - extra_down && s.z <= floor + 16.0 + extra_up {
            take(&mut z, s.z);
        }
    }
    for o in &cover.objects {
        if p.x < o.lo.x || p.x > o.hi.x || p.y < o.lo.y || p.y > o.hi.y {
            continue;
        }
        // Allowed vertical window relative to current ground `floor`:
        // - Ground-relative objects (`!abs`): never raise ground (would lift the object itself on
        //   the next stroke), and only trim bumps up to `COVER_NEAR` sticking up through them.
        // - Absolute surface objects (`abs && surface`, roads/crossings/hillsides): allow lifting
        //   flat ground up to high hillside surfaces (+120 m) and lowering hills down (-120 m).
        // - Other absolute objects (`abs && !surface`, buildings/props): cap lifting at +16 m so
        //   overhanging or hollow roofs far overhead do not spike the ground.
        let (min_z, max_z) = if !o.abs {
            (floor - COVER_NEAR, (floor - 0.05).min(floor + 0.12 - offset - 0.05))
        } else if o.surface {
            (floor - 120.0 - extra_down, floor + 120.0 + extra_up)
        } else {
            (floor - 120.0 - extra_down, floor + 16.0 + extra_up)
        };
        let Some(b) = o.grid.surface_at(p, min_z, max_z) else { continue };
        take(&mut z, b);
    }
    z
}

impl Editor {
    /// Objects and splines near the brush, so each ground sample can take the lowest surface
    /// that covers it.
    pub(crate) fn surface_cover(&self, assets: &mut Assets, c: DVec2, r: f64) -> SurfaceCover {
        let Some(doc) = self.doc.as_ref() else { return SurfaceCover::default() };
        let show_technical = self.show_technical || self.tool == Tool::Logic;
        let mut cover = SurfaceCover::default();
        let near_tile = |k: TileKey| {
            // A large estate or road mesh can stand on one tile and span several kilometres
            // across neighbouring tiles: a brush on any of those tiles must still see it.
            let org = tile_origin(k);
            let ts = tile_size();
            let pad = r + 2500.0;
            c.x >= org.x - pad && c.x <= org.x + ts + pad && c.y >= org.y - pad && c.y <= org.y + ts + pad
        };
        for (k, t) in doc.tiles.iter().filter(|(k, _)| near_tile(**k)) {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 1e-3) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                if (start - c).length() > s.length + r + 30.0 {
                    continue;
                }
                let Some(model) = assets.spline(&s.file) else { continue };
                if model.is_ai_path() || model.def.profiles.iter().all(|p| p.points.len() < 2) {
                    continue;
                }
                // A profile point hundreds of metres down, or far out to the side, is not a
                // surface the ground should follow (a stray point was pulling whole brushes
                // down to it).
                let mut x0 = f32::MAX;
                let mut x1 = f32::MIN;
                let mut zoff = f64::MAX;
                for q in model.def.profiles.iter().flat_map(|p| p.points.iter()) {
                    if !(-8.0..=40.0).contains(&q.z) || q.x.abs() > 80.0 {
                        continue;
                    }
                    x0 = x0.min(q.x);
                    x1 = x1.max(q.x);
                    zoff = zoff.min(q.z as f64);
                }
                if !zoff.is_finite() {
                    continue;
                }
                let half = (x0.abs().max(x1.abs()) as f64).clamp(0.05, 80.0);
                let curve = omsi_geometry::SplineCurve::from_map(s, org);
                let steps = (s.length / 2.0).ceil().max(1.0) as usize;
                for i in 0..=steps {
                    let q = curve.point_at(s.length * i as f64 / steps as f64);
                    if (q.truncate() - c).length() <= r + half {
                        cover.splines.push(SplineCover { at: q.truncate(), z: q.z + zoff, half });
                    }
                }
            }
            for ob in &t.tile.objects {
                let Some(model) = assets.object(&ob.file) else { continue };
                if model.technical && !show_technical || model.parts.is_empty() {
                    continue;
                }
                let world = doc.object_world(*k, ob, model.abs_height);
                let abs = model.abs_height;
                push_cover(&mut cover, crate::place::Pose::of_object(world, ob.rot), model, abs, c, r);
            }
            for ob in &t.tile.attach_objects {
                let Some((pose, model)) = pose_of_map_object(doc, assets, *k, ob.id) else { continue };
                if model.technical && !show_technical {
                    continue;
                }
                let abs = model.abs_height;
                push_cover(&mut cover, pose, model, abs, c, r);
            }
            if t.tile.spline_attachments.is_empty() {
                continue;
            }
            let rows = crate::place::row_index(doc);
            for a in &t.tile.spline_attachments {
                let Some(model) = assets.object(&a.file) else { continue };
                if model.technical && !show_technical {
                    continue;
                }
                let abs = model.abs_height;
                for ro in crate::place::row_objects(a, &t.tile.splines, org, &rows) {
                    push_cover(&mut cover, ro.pose, model.clone(), abs, c, r);
                }
            }
        }
        cover
    }
}

#[cfg(test)]
mod tests {
    use glam::{DVec2, Vec3};
    use omsi_map::TERRAIN_SAMPLES;

    use crate::assets::Assets;
    use crate::doc::tile_size;
    use crate::editor::{Editor, TerrainMode};
    use crate::selection::tests::{add_object, add_spline, flat_map};

    /// The brush brings the ground to just under the lowest object or spline that covers a
    /// spot, lowers ground that stood above it, and leaves a spot nothing covers.
    #[test]
    fn the_brush_fits_the_ground_under_the_lowest_surface() {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 7, 100.0, 80.0, 0.0, 80.0, 0, 0);
        let sp = doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.last_mut().unwrap();
        sp.pos[2] = 5.0;
        sp.is_h = true;
        sp.delta_h = Some(0.0);
        add_object(&mut doc, (0, 0), 1, 100.0, 140.0);
        let s = TERRAIN_SAMPLES;
        let cell = tile_size() / (s - 1) as f64;
        let at = |x: f64, y: f64| (y / cell).round() as usize * s + (x / cell).round() as usize;
        doc.tiles.get_mut(&(0, 0)).unwrap().terrain.heights[at(100.0, 140.0)] = 9.0;
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 36.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.lo = Vec3::new(-100.0, -100.0, -847.4);
        object_model.hi = Vec3::new(100.0, 100.0, 40.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-6.0, -6.0, 2.0),
                    Vec3::new(6.0, -6.0, 2.0),
                    Vec3::new(6.0, 6.0, 2.0),
                    Vec3::new(-6.0, 6.0, 2.0),
                    Vec3::new(-100.0, -100.0, -847.4),
                    Vec3::new(100.0, -100.0, -847.4),
                    Vec3::new(100.0, 100.0, -847.4),
                    Vec3::new(-100.0, 100.0, -847.4),
                    Vec3::new(-20.0, -20.0, 40.0),
                    Vec3::new(20.0, -20.0, 40.0),
                    Vec3::new(20.0, 20.0, 40.0),
                    Vec3::new(-20.0, 20.0, 40.0),
                    // the walls standing on the base (a roof quad alone is not a base)
                    Vec3::new(-6.0, -6.0, 8.0),
                    Vec3::new(6.0, -6.0, 8.0),
                    Vec3::new(6.0, 6.0, 8.0),
                    Vec3::new(-6.0, 6.0, 8.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11, 12, 13, 14, 12, 14, 15],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        let road = crate::assets::SplineModel {
            def: omsi_scenery::Spline {
                profiles: vec![omsi_scenery::SplineProfile {
                    points: vec![
                        omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                        omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                        omsi_scenery::SplineProfilePoint { x: 2.0, z: -800.0, ..Default::default() },
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: 4.0,
        };
        assets.splines.insert("splines/road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
        ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        let doc = ed.doc.as_ref().unwrap();
        let on_road = doc.ground(DVec2::new(100.0, 100.0));
        let under_both = doc.ground(DVec2::new(100.0, 140.0));
        let bare = doc.ground(DVec2::new(70.0, 120.0));
        let deep = doc.ground(DVec2::new(125.0, 130.0));
        let under_roof = doc.ground(DVec2::new(112.0, 150.0));
        let outside = doc.ground(DVec2::new(200.0, 200.0));
        assert!((on_road - 4.88).abs() < 0.05, "the road lifts the ground, got {on_road}");
        assert!((under_both - 1.88).abs() < 0.05, "the lower object wins, and high ground comes down, got {under_both}");
        assert!(bare.abs() < 0.05, "nothing covers this spot, got {bare}");
        assert!(deep.abs() < 0.05, "a face far below the ground is not a surface, got {deep}");
        assert!(under_roof.abs() < 0.05, "past the base, a high overhanging roof does not spike the ground, got {under_roof}");
        assert!(outside.abs() < 0.05, "outside the brush, got {outside}");
    }

    /// A mesh that crosses into the next tile: brushing the next tile follows its base there,
    /// not its roof, and not the height of anything back on the first tile.
    #[test]
    fn the_brush_follows_an_object_onto_the_next_tile() {
        let mut doc = flat_map(2);
        add_object(&mut doc, (0, 0), 1, 290.0, 150.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 20.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.lo = Vec3::new(-8.0, -8.0, 3.0);
        object_model.hi = Vec3::new(40.0, 8.0, 25.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-8.0, -8.0, 3.0),
                    Vec3::new(40.0, -8.0, 3.0),
                    Vec3::new(40.0, 8.0, 3.0),
                    Vec3::new(-8.0, 8.0, 3.0),
                    Vec3::new(-8.0, -8.0, 25.0),
                    Vec3::new(40.0, -8.0, 25.0),
                    Vec3::new(40.0, 8.0, 25.0),
                    Vec3::new(-8.0, 8.0, 25.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        ed.brush_terrain(&mut assets, DVec2::new(315.0, 150.0), 0.1);
        let doc = ed.doc.as_ref().unwrap();
        let across = doc.ground(DVec2::new(315.0, 150.0));
        let on_base = doc.ground(DVec2::new(290.0, 150.0));
        assert!((across - 2.88).abs() < 0.05, "the next tile follows the object's base, got {across}");
        assert!(on_base.abs() < 0.05, "outside the brush, got {on_base}");
    }

    /// A pad at height 0 on the object's own tile must not lay the part that crosses onto the
    /// next tile down to 0. That part keeps the height of the mesh beside it.
    #[test]
    fn a_zero_pad_on_the_home_tile_does_not_flatten_the_next_tile() {
        let mut doc = flat_map(2);
        add_object(&mut doc, (0, 0), 1, 80.0, 150.0);
        let s = TERRAIN_SAMPLES;
        let cell = tile_size() / (s - 1) as f64;
        let local_x = 315.0 - tile_size();
        let idx = (150.0 / cell).round() as usize * s + (local_x / cell).round() as usize;
        doc.tiles.get_mut(&(1, 0)).unwrap().terrain.heights[idx] = 2.0;
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 20.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.lo = Vec3::new(-4.0, -4.0, 0.0);
        object_model.hi = Vec3::new(250.0, 8.0, 8.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-4.0, -4.0, 0.0),
                    Vec3::new(4.0, -4.0, 0.0),
                    Vec3::new(4.0, 4.0, 0.0),
                    Vec3::new(-4.0, 4.0, 0.0),
                    Vec3::new(210.0, -8.0, 8.0),
                    Vec3::new(250.0, -8.0, 8.0),
                    Vec3::new(250.0, 8.0, 8.0),
                    Vec3::new(210.0, 8.0, 8.0),
                    Vec3::new(210.0, -8.0, 12.0),
                    Vec3::new(250.0, -8.0, 12.0),
                    Vec3::new(250.0, 8.0, 12.0),
                    Vec3::new(210.0, 8.0, 12.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        ed.brush_terrain(&mut assets, DVec2::new(315.0, 150.0), 0.1);
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(315.0, 150.0));
        assert!((got - 7.88).abs() < 0.05, "the next tile keeps the mesh height beside it, got {got}");
    }

    /// An object that follows the ground must not pull it up: it would rise with it, and each
    /// further stroke would lift both again (a mound growing every stroke).
    #[test]
    fn a_ground_relative_object_does_not_lift_the_ground() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 120.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 20.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.lo = Vec3::new(-10.0, -10.0, 3.0);
        object_model.hi = Vec3::new(10.0, 10.0, 12.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-10.0, -10.0, 3.0),
                    Vec3::new(10.0, -10.0, 3.0),
                    Vec3::new(10.0, 10.0, 3.0),
                    Vec3::new(-10.0, 10.0, 3.0),
                    Vec3::new(-10.0, -10.0, 12.0),
                    Vec3::new(10.0, -10.0, 12.0),
                    Vec3::new(10.0, 10.0, 12.0),
                    Vec3::new(-10.0, 10.0, 12.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        for _ in 0..6 {
            ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        }
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!(got.abs() < 0.05, "the ground must stay where it is, got {got}");
    }

    /// An object that follows the ground must not pull a tile it crosses into down to the
    /// ground of the tile it is placed on: its height is that ground's own, so it says
    /// nothing about the next tile (whole tiles were dug to the height of the object's own).
    #[test]
    fn a_ground_relative_object_does_not_dig_the_tile_it_crosses_into() {
        let mut doc = flat_map(2);
        // (the next tile stands 8 m higher: a step the object knows nothing of)
        doc.tiles.get_mut(&(1, 0)).unwrap().terrain.heights.fill(8.0);
        add_object(&mut doc, (0, 0), 1, 290.0, 150.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 20.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.lo = Vec3::new(-8.0, -8.0, 0.0);
        object_model.hi = Vec3::new(40.0, 8.0, 0.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-8.0, -8.0, 0.0),
                    Vec3::new(40.0, -8.0, 0.0),
                    Vec3::new(40.0, 8.0, 0.0),
                    Vec3::new(-8.0, 8.0, 0.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        for _ in 0..4 {
            ed.brush_terrain(&mut assets, DVec2::new(310.0, 150.0), 0.1);
        }
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(310.0, 150.0));
        assert!((got - 8.0).abs() < 0.05, "the next tile keeps its own height, got {got}");
    }

    /// A bump standing up through an object that follows the ground is levelled to its base:
    /// the object does shape the ground it is set on, as long as that is a small step.
    #[test]
    fn a_bump_under_a_ground_relative_object_is_levelled() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 150.0, 150.0);
        let s = TERRAIN_SAMPLES;
        let cell = tile_size() / (s - 1) as f64;
        let (bx, by) = ((155.0 / cell).round() * cell, (150.0 / cell).round() * cell);
        let idx = (by / cell).round() as usize * s + (bx / cell).round() as usize;
        doc.tiles.get_mut(&(0, 0)).unwrap().terrain.heights[idx] = 0.8;
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 15.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.lo = Vec3::new(-10.0, -10.0, 0.0);
        object_model.hi = Vec3::new(10.0, 10.0, 0.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-10.0, -10.0, 0.0),
                    Vec3::new(10.0, -10.0, 0.0),
                    Vec3::new(10.0, 10.0, 0.0),
                    Vec3::new(-10.0, 10.0, 0.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        ed.brush_terrain(&mut assets, DVec2::new(150.0, 150.0), 0.1);
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(bx, by));
        assert!((got + 0.12).abs() < 0.05, "the bump comes down to the object's base, got {got}");
    }

    /// An object placed at an absolute height: the ground comes to its base and stops there,
    /// however many strokes follow.
    #[test]
    fn the_ground_stops_under_an_absolute_object() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 120.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 20.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.lo = Vec3::new(-10.0, -10.0, 3.0);
        object_model.hi = Vec3::new(10.0, 10.0, 12.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-10.0, -10.0, 3.0),
                    Vec3::new(10.0, -10.0, 3.0),
                    Vec3::new(10.0, 10.0, 3.0),
                    Vec3::new(-10.0, 10.0, 3.0),
                    Vec3::new(-10.0, -10.0, 12.0),
                    Vec3::new(10.0, -10.0, 12.0),
                    Vec3::new(10.0, 10.0, 12.0),
                    Vec3::new(-10.0, 10.0, 12.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        for _ in 0..6 {
            ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        }
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!((got - 2.88).abs() < 0.05, "the ground sits just under the base, got {got}");
    }

    /// An object with two parts three tiles apart: the empty ground between them is not its
    /// footprint (a convex hull of the whole mesh used to stand that gap up in a mound).
    #[test]
    fn the_gap_between_two_parts_of_one_object_is_not_a_surface() {
        let mut doc = flat_map(2);
        add_object(&mut doc, (0, 0), 1, 150.0, 150.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 15.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.lo = Vec3::new(-5.0, -5.0, 3.0);
        object_model.hi = Vec3::new(260.0, 5.0, 9.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                positions: vec![
                    Vec3::new(-5.0, -5.0, 3.0),
                    Vec3::new(5.0, -5.0, 3.0),
                    Vec3::new(5.0, 5.0, 3.0),
                    Vec3::new(-5.0, 5.0, 3.0),
                    Vec3::new(250.0, -5.0, 3.0),
                    Vec3::new(260.0, -5.0, 3.0),
                    Vec3::new(260.0, 5.0, 3.0),
                    Vec3::new(250.0, 5.0, 3.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        // (the gap, and both parts, each brushed in turn)
        ed.brush_terrain(&mut assets, DVec2::new(150.0, 150.0), 0.1);
        ed.brush_terrain(&mut assets, DVec2::new(280.0, 150.0), 0.1);
        ed.brush_terrain(&mut assets, DVec2::new(405.0, 150.0), 0.1);
        let doc = ed.doc.as_ref().unwrap();
        let gap = doc.ground(DVec2::new(280.0, 150.0));
        let near = doc.ground(DVec2::new(150.0, 150.0));
        let far = doc.ground(DVec2::new(405.0, 150.0));
        assert!(gap.abs() < 0.05, "the gap has no surface, got {gap}");
        assert!((near - 2.88).abs() < 0.05, "the first part lifts its ground, got {near}");
        assert!((far - 2.88).abs() < 0.05, "the part in the next tile lifts its own, got {far}");
    }

    /// A sloped surface whose only vertices are at its corners: the ground follows the slope,
    /// rather than dropping to the lowest corner and standing there flat.
    #[test]
    fn a_sloped_surface_keeps_its_slope() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 120.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 30.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.lo = Vec3::new(0.0, 0.0, 0.0);
        object_model.hi = Vec3::new(60.0, 20.0, 6.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                // (a 10 % climb along x; no vertices but these four)
                positions: vec![
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec3::new(60.0, 0.0, 6.0),
                    Vec3::new(60.0, 20.0, 6.0),
                    Vec3::new(0.0, 20.0, 0.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        ed.brush_terrain(&mut assets, DVec2::new(130.0, 130.0), 0.1);
        let doc = ed.doc.as_ref().unwrap();
        let low = doc.ground(DVec2::new(110.0, 130.0));
        let high = doc.ground(DVec2::new(150.0, 130.0));
        let mid = doc.ground(DVec2::new(130.0, 130.0));
        assert!((mid - 2.88).abs() < 0.15, "the middle of the slope, got {mid}");
        assert!((low - 0.88).abs() < 0.15, "the low end of the slope, got {low}");
        assert!((high - 4.88).abs() < 0.15, "the high end of the slope, got {high}");
    }

    /// Real OMSI `.o3d` meshes are `one_sided` with Direct3D clockwise front faces:
    /// upward-facing clockwise faces snap the ground, while downward-facing undersides
    /// (foundations, bridge bottoms) and vertical walls are ignored.
    #[test]
    fn an_o3d_clockwise_surface_matches_and_its_underside_is_ignored() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 120.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 20.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.surface = true;
        object_model.lo = Vec3::new(-10.0, -10.0, -15.0);
        object_model.hi = Vec3::new(10.0, 10.0, 3.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![
                    // Top surface at z = 3.0 (CW viewed from +z: 0 -> 3 -> 2 -> 1)
                    Vec3::new(-10.0, -10.0, 3.0),
                    Vec3::new(10.0, -10.0, 3.0),
                    Vec3::new(10.0, 10.0, 3.0),
                    Vec3::new(-10.0, 10.0, 3.0),
                    // Downward-facing underside at z = -15.0 (CCW viewed from +z = CW from below)
                    Vec3::new(-10.0, -10.0, -15.0),
                    Vec3::new(10.0, -10.0, -15.0),
                    Vec3::new(10.0, 10.0, -15.0),
                    Vec3::new(-10.0, 10.0, -15.0),
                ],
                indices: vec![
                    // CW upward top surface: (0, 3, 2) and (0, 2, 1)
                    0, 3, 2, 0, 2, 1,
                    // Downward underside: (4, 5, 6) and (4, 6, 7)
                    4, 5, 6, 4, 6, 7,
                    // Vertical side wall: (0, 4, 5) and (0, 5, 1)
                    0, 4, 5, 0, 5, 1,
                ],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!((got - 2.88).abs() < 0.05, "CW top surface must snap to 2.88 and ignore -15 underside, got {got}");
    }

    /// A long hillside surface road climbing more than 10 m (e.g. 0.25 m to 30 m):
    /// brushing the uphill end must keep the uphill height, never dropping to the valley floor,
    /// and lifting flat 0 m terrain up to high hillside surfaces must work.
    #[test]
    fn a_tall_sloped_surface_road_keeps_its_high_end() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 50.0, 120.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 25.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.surface = true;
        object_model.lo = Vec3::new(0.0, -10.0, 0.25);
        object_model.hi = Vec3::new(200.0, 10.0, 30.25);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![
                    Vec3::new(0.0, -10.0, 0.25),
                    Vec3::new(200.0, -10.0, 30.25),
                    Vec3::new(200.0, 10.0, 30.25),
                    Vec3::new(0.0, 10.0, 0.25),
                ],
                // CW from above
                indices: vec![0, 3, 2, 0, 2, 1],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        // Brush near x = 230 (180 m along the 200 m slope -> z = 0.25 + 30 * 0.9 = 27.25)
        ed.brush_terrain(&mut assets, DVec2::new(230.0, 120.0), 0.1);
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(230.0, 120.0));
        assert!((got - 27.13).abs() < 0.2, "uphill road must lift flat terrain to 27.13, got {got}");
    }

    /// A small bump poking 5 cm above an absolute road surface must still be lowered under it,
    /// and repeated strokes must stop at 12 cm below the surface.
    #[test]
    fn a_small_bump_above_an_absolute_surface_is_lowered() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 120.0);
        doc.tiles.get_mut(&(0, 0)).unwrap().terrain.heights.fill(2.05);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 15.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.surface = true;
        object_model.lo = Vec3::new(-10.0, -10.0, 2.0);
        object_model.hi = Vec3::new(10.0, 10.0, 2.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![
                    Vec3::new(-10.0, -10.0, 2.0),
                    Vec3::new(10.0, -10.0, 2.0),
                    Vec3::new(10.0, 10.0, 2.0),
                    Vec3::new(-10.0, 10.0, 2.0),
                ],
                indices: vec![0, 3, 2, 0, 2, 1],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        for _ in 0..4 {
            ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        }
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!((got - 1.88).abs() < 0.02, "small bump above abs surface must lower to 1.88 and stay there, got {got}");
    }

    /// A huge mesh whose pivot is shifted far away in X/Y and Z (e.g. >900 m horizontally and
    /// pose_z = -366 m) must still be seen by the brush without being clipped by reach or pose_z.
    #[test]
    fn a_distant_mesh_with_shifted_pivot_still_snaps() {
        let mut doc = flat_map(4);
        add_object(&mut doc, (0, 0), 1, 50.0, 150.0);
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.last_mut().unwrap().pos[2] = -366.0;
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 15.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.surface = true;
        object_model.lo = Vec3::new(950.0, -10.0, 380.0);
        object_model.hi = Vec3::new(990.0, 10.0, 380.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![
                    Vec3::new(950.0, -10.0, 380.0),
                    Vec3::new(990.0, -10.0, 380.0),
                    Vec3::new(990.0, 10.0, 380.0),
                    Vec3::new(950.0, 10.0, 380.0),
                ],
                indices: vec![0, 3, 2, 0, 2, 1],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        // World x = 50 + 970 = 1020 (on tile (3, 0)), world z = -366 + 380 = 14.0
        ed.brush_terrain(&mut assets, DVec2::new(1020.0, 150.0), 0.1);
        let got = ed.doc.as_ref().unwrap().ground(DVec2::new(1020.0, 150.0));
        assert!((got - 13.88).abs() < 0.05, "distant shifted-pivot surface must snap to 13.88, got {got}");
    }

    /// `surface_offset` shifts the `ToSurface` baseline (0.12 m below the surface) up or down,
    /// defaulting to 0 m and staying stable across repeated strokes.
    #[test]
    fn the_surface_brush_applies_the_height_offset() {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 120.0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.terrain_mode = TerrainMode::ToSurface;
        ed.brush_radius = 15.0;
        assert_eq!(ed.surface_offset, 0.0);
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let mut object_model = crate::assets::ObjectModel::default();
        object_model.abs_height = true;
        object_model.surface = true;
        object_model.lo = Vec3::new(-10.0, -10.0, 5.0);
        object_model.hi = Vec3::new(10.0, 10.0, 5.0);
        object_model.parts.push(crate::assets::Part {
            mesh: omsi_geometry::MeshData {
                one_sided: true,
                positions: vec![
                    Vec3::new(-10.0, -10.0, 5.0),
                    Vec3::new(10.0, -10.0, 5.0),
                    Vec3::new(10.0, 10.0, 5.0),
                    Vec3::new(-10.0, 10.0, 5.0),
                ],
                indices: vec![0, 3, 2, 0, 2, 1],
                ..Default::default()
            },
            materials: Vec::new(),
            texts: Vec::new(),
            freetex: Vec::new(),
            visible: None,
            faded: None,
        });
        assets.objects.insert("sceneryobjects/x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(object_model)));
        // Default 0 m -> 5.0 - 0.12 = 4.88
        ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        let base = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!((base - 4.88).abs() < 0.05, "default offset 0 -> 4.88, got {base}");
        // -1 m -> 3.88 (idempotent across strokes)
        ed.surface_offset = -1.0;
        for _ in 0..3 {
            ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        }
        let lower = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!((lower - 3.88).abs() < 0.05, "offset -1 -> 3.88, got {lower}");
        // +1 m -> 5.88 (idempotent across strokes)
        ed.surface_offset = 1.0;
        for _ in 0..3 {
            ed.brush_terrain(&mut assets, DVec2::new(100.0, 120.0), 0.1);
        }
        let higher = ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 120.0));
        assert!((higher - 5.88).abs() < 0.05, "offset +1 -> 5.88, got {higher}");
    }
}
