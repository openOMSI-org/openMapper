//! The map read once for its plan, in world metres: what each spline's profile lays (the
//! carriageway, the pavements, the verges, each where it lies across the road), what each
//! object's model lays on the ground (junctions, streets and squares made as objects), the
//! houses' footprints, trees, water, tracks, wires, stops, street names and the lines' ways.
//!
//! Two steps: `Input::of` takes what it needs from the map (quick, on the editor's thread),
//! `build` reads the spline and object types it names and lays them out (slow: every type's
//! file and model is read, side by side, so it runs in the background).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use glam::{DVec2, DVec3, Vec3};
use omsi_geometry::SplineCurve;

use super::geom::{self, Class, Ring};
use super::names;
use crate::doc::{tile_origin, tile_size, Document, TileKey};

/// A spline as the plan needs it.
#[derive(Clone)]
pub struct SplineIn {
    pub file: String,
    pub curve: SplineCurve,
    /// -1 when mirrored.
    pub side: f64,
}

/// An object (or one of a row's) where it stands: its place and its frame's x and y axes
/// seen from above.
#[derive(Clone)]
pub struct ObjIn {
    pub file: String,
    pub at: DVec2,
    pub ax: DVec2,
    pub ay: DVec2,
    pub strings: Vec<String>,
}

impl ObjIn {
    pub fn place(&self, p: DVec2) -> DVec2 {
        self.at + self.ax * p.x + self.ay * p.y
    }
}

/// What the plan takes from the map.
#[derive(Clone, Default)]
pub struct Input {
    pub name: String,
    pub ts: f64,
    pub tiles: Vec<TileKey>,
    pub splines: Vec<SplineIn>,
    pub objects: Vec<ObjIn>,
    pub water: Vec<Ring>,
    /// The ground painted as paving or water.
    pub painted: Vec<(Class, Ring)>,
    /// Each line's name and its trips' ways.
    pub lines: Vec<(String, Vec<Vec<DVec2>>)>,
    /// openOMSI's trolleybus spans (`trolley.txt`).
    pub spans: Vec<Vec<DVec2>>,
    pub roots: Vec<PathBuf>,
}

/// The plan's shapes (world metres).
#[derive(Clone, Default)]
pub struct PlanData {
    pub name: String,
    pub ts: f64,
    pub tiles: Vec<TileKey>,
    /// Ground shapes by what they are: strips of splines and faces of objects.
    pub areas: Vec<(Class, Ring)>,
    pub rails: Vec<Vec<DVec2>>,
    pub wires: Vec<Vec<DVec2>>,
    pub buildings: Vec<Ring>,
    /// Centre and the crown's radius.
    pub trees: Vec<(DVec2, f64)>,
    pub stops: Vec<(String, DVec2)>,
    /// A street's name, where to write it and the street's direction (radians, from east
    /// anticlockwise).
    pub streets: Vec<(String, DVec2, f64)>,
    pub lines: Vec<(String, Vec<Vec<DVec2>>)>,
    /// Spline and object types that could not be read.
    pub missing: usize,
}

impl Input {
    /// What the plan of `doc` needs (`roots`: where its splines and objects are found).
    pub fn of(doc: &Document, roots: &[PathBuf]) -> Input {
        let ts = tile_size();
        let mut inp = Input { name: if doc.global.friendly_name.is_empty() { doc.global.name.clone() } else { doc.global.friendly_name.clone() }, ts, roots: roots.to_vec(), ..Default::default() };
        inp.tiles = doc.tiles.keys().copied().collect();
        let index = crate::place::row_index(doc);
        for (k, td) in &doc.tiles {
            let org = tile_origin(*k);
            // (the tile as the game shows it today: its chrono patches laid over)
            let t = td.display(k.1);
            for sp in t.splines.iter().filter(|s| !s.deleted && s.length > 1e-6) {
                inp.splines.push(SplineIn { file: sp.file.clone(), curve: SplineCurve::from_map(sp, org), side: if sp.mirror { -1.0 } else { 1.0 } });
            }
            for o in &t.objects {
                let m = omsi_geometry::object_rotation(omsi_geometry::map_rotation(o.rot));
                inp.objects.push(ObjIn { file: o.file.clone(), at: org + DVec2::new(o.pos[0], o.pos[1]), ax: axis(m, Vec3::X), ay: axis(m, Vec3::Y), strings: o.extra.clone() });
            }
            // (the rows of objects along roads: lamps, trees, stops laid on a spline)
            for a in &t.spline_attachments {
                for r in crate::place::row_objects(a, &t.splines, org, &index) {
                    inp.objects.push(ObjIn { file: a.file.clone(), at: r.pose.pos.truncate(), ax: axis(r.pose.rot, Vec3::X), ay: axis(r.pose.rot, Vec3::Y), strings: a.strings.clone() });
                }
            }
        }
        let t0 = std::time::Instant::now();
        inp.water = water(doc);
        let t1 = std::time::Instant::now();
        inp.painted = painted(doc, roots);
        let t2 = std::time::Instant::now();
        inp.spans = doc.traffic.trolley.iter().flat_map(|w| w.spans.iter()).map(|s| s.points.iter().map(|p| p.truncate()).collect()).collect();
        inp.lines = line_ways(doc, roots);
        log::info!("plan: water {:.2} s, painted ground {:.2} s, lines' ways {:.2} s", (t1 - t0).as_secs_f64(), (t2 - t1).as_secs_f64(), t2.elapsed().as_secs_f64());
        inp
    }
}

fn axis(m: glam::Mat4, v: Vec3) -> DVec2 {
    m.transform_vector3(v).truncate().as_dvec2()
}

/// The water of the map: where the ground lies under its tile's water surface, on one grid
/// over all the tiles with water (2 m cells), so a lake over two tiles is one shape.
fn water(doc: &Document) -> Vec<Ring> {
    let ts = tile_size();
    let wet: Vec<&TileKey> = doc.tiles.iter().filter(|(_, t)| t.water.is_some()).map(|(k, _)| k).collect();
    if wet.is_empty() {
        return Vec::new();
    }
    let (lo, hi) = wet.iter().fold(((i32::MAX, i32::MAX), (i32::MIN, i32::MIN)), |(a, b), k| ((a.0.min(k.0), a.1.min(k.1)), (b.0.max(k.0), b.1.max(k.1))));
    let span = ((hi.0 - lo.0 + 1).max(hi.1 - lo.1 + 1)) as f64 * ts;
    // (2 m, coarser on a big map: the grid stays under 6000 cells a side)
    let cell = (ts / (ts / 2.0).round()).max(span / 6000.0);
    let per = (ts / cell).round() as usize;
    let cell = ts / per as f64;
    let (w, h) = ((hi.0 - lo.0 + 1) as usize * per, (hi.1 - lo.1 + 1) as usize * per);
    let mut cells = vec![false; w * h];
    for k in wet {
        let t = &doc.tiles[k];
        let Some(wl) = t.water else { continue };
        let (ox, oy) = ((k.0 - lo.0) as usize * per, (k.1 - lo.1) as usize * per);
        for j in 0..per {
            for i in 0..per {
                let (x, y) = ((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell);
                if (t.height_at(x, y) as f64) < geom::water_level(wl, ts, x, y) {
                    cells[(oy + j) * w + ox + i] = true;
                }
            }
        }
    }
    geom::trace_grid(&cells, w, h, tile_origin(lo), cell, 1.0)
}

/// What each `[groundtex]` is, by its name or else its picture's mean colour.
fn ground_classes(doc: &Document, roots: &[PathBuf]) -> Vec<Option<Class>> {
    let dirs: Vec<PathBuf> = [doc.dir.clone()].into_iter().chain(doc.source.clone()).chain(roots.iter().cloned()).collect();
    doc.global
        .ground_textures
        .iter()
        .enumerate()
        .map(|(i, g)| {
            // (the base ground is what the tile fill stands for)
            if i == 0 {
                return None;
            }
            names::ground_of(&g.texture).unwrap_or_else(|| {
                let file = dirs.iter().map(|d| omsi_cfg::resolve_path(d, &g.texture)).find(|p| omsi_cfg::vfs::is_file(p))?;
                let img = omsi_texture::decode_file(&file).ok()?;
                let step = (img.rgba.len() / 4 / 4096).max(1);
                let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
                for px in img.rgba.as_chunks::<4>().0.iter().step_by(step) {
                    for c in 0..3 {
                        sum[c] += px[c] as f32 / 255.0;
                    }
                    n += 1.0;
                }
                (n > 0.0).then(|| names::ground_by_colour(sum.map(|v| v / n))).flatten()
            })
        })
        .collect()
}

/// The ground painted as paving or water: on each tile, the cells whose uppermost painted
/// layer (over half covering) is one, traced into outlines (at most 256 cells a tile side).
fn painted(doc: &Document, roots: &[PathBuf]) -> Vec<(Class, Ring)> {
    let classes = ground_classes(doc, roots);
    if classes.iter().all(Option::is_none) {
        return Vec::new();
    }
    let ts = tile_size();
    let sizes: Vec<usize> = doc.global.ground_textures.iter().map(crate::doc::mask_size).collect();
    let tiles: Vec<(&TileKey, &crate::doc::TileDoc)> = doc.tiles.iter().filter(|(_, t)| t.masks.iter().enumerate().any(|(i, m)| m.is_some() && classes.get(i).copied().flatten().is_some())).collect();
    let next = AtomicUsize::new(0);
    let out = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((k, t)) = tiles.get(i) else { break };
                    let n = t.masks.iter().enumerate().filter_map(|(l, m)| m.as_ref().map(|_| sizes.get(l).copied().unwrap_or(256))).max().unwrap_or(256).min(256);
                    let mut grid: Vec<Option<Class>> = vec![None; n * n];
                    for (j, cell) in grid.iter_mut().enumerate() {
                        let (x, y) = (j % n, j / n);
                        // (the uppermost layer painted there decides, whatever it is)
                        for l in (1..t.masks.len()).rev() {
                            let (Some(m), Some(&size)) = (&t.masks[l], sizes.get(l)) else { continue };
                            if m.len() != size * size {
                                continue;
                            }
                            // (mask rows run from the north edge; the grid's from the south)
                            let (mx, my) = (x * size / n, (n - 1 - y) * size / n);
                            if m[my * size + mx] >= 128 {
                                *cell = classes.get(l).copied().flatten();
                                break;
                            }
                        }
                    }
                    let mut rings = Vec::new();
                    for c in [Class::Ground, Class::Water] {
                        let cells: Vec<bool> = grid.iter().map(|g| *g == Some(c)).collect();
                        if cells.iter().any(|b| *b) {
                            rings.extend(geom::trace_grid(&cells, n, n, tile_origin(**k), ts / n as f64, 1.0).into_iter().map(|r| (c, r)));
                        }
                    }
                    out.lock().unwrap().extend(rings);
                }
            });
        }
    });
    out.into_inner().unwrap()
}

/// Each line's ways along the roads, as the Lines window finds them.
fn line_ways(doc: &Document, roots: &[PathBuf]) -> Vec<(String, Vec<Vec<DVec2>>)> {
    let tt = &doc.timetable;
    if tt.trips.is_empty() {
        return Vec::new();
    }
    let mut files = crate::timetable::network::Files::new(roots.to_vec());
    let net = crate::timetable::network::Network::build(doc, &mut files);
    let mut out = Vec::new();
    for line in &tt.lines {
        let mut ways: Vec<Vec<DVec2>> = Vec::new();
        for trip in tt.trips.iter().filter(|t| t.line.eq_ignore_ascii_case(&line.name) && t.stations.len() >= 2) {
            let pos: Vec<Option<DVec3>> = trip.stations.iter().map(|id| crate::timetable::stop_world(doc, &mut files, *id)).collect();
            let r = crate::timetable::way::of_trip(&net, tt, &trip.name, &doc.order, &pos, doc.global.left_hand_traffic);
            let pts: Vec<DVec2> = r.polyline(&net).iter().map(|p| p.truncate()).collect();
            let pts = geom::simplify_line(&pts, 0.25);
            // (the trips of a line mostly run the same way: each drawn once)
            if pts.len() >= 2 && !ways.contains(&pts) {
                ways.push(pts);
            }
        }
        out.push((line.name.clone(), ways));
    }
    out
}

/// A spline type as the plan lays it: strips across it, tracks, a wire.
#[derive(Default)]
struct SliInfo {
    strips: Vec<(Class, f64, f64)>,
    /// Each track's x across at the start and the end.
    rails: Vec<(f64, f64)>,
    wire: Option<f64>,
}

/// An object type as the plan lays it, in its own frame.
#[derive(Default)]
struct ScoInfo {
    paved: Vec<(Class, Ring)>,
    houses: Vec<Ring>,
    rails: Vec<Vec<DVec2>>,
    tree: Option<f64>,
    stop: bool,
}

fn find(roots: &[PathBuf], rel: &str) -> Option<PathBuf> {
    roots.iter().map(|r| omsi_cfg::resolve_path(r, rel)).find(|p| omsi_cfg::vfs::is_file(p))
}

fn sli_info(path: &Path, file: &str) -> Option<SliInfo> {
    let def = omsi_scenery::Spline::load(path).ok()?;
    let mut info = SliInfo::default();
    if def.only_editor {
        return Some(info);
    }
    let has_cars = def.paths.iter().any(|p| p.kind == 0);
    let has_rails = def.paths.iter().any(|p| p.kind == 2);
    let mut strips = Vec::new();
    for profile in &def.profiles {
        let tex = def.textures.get(profile.texture).map(|t| t.file.as_str()).unwrap_or("");
        for pair in profile.points.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let (x0, x1) = (a.x.min(b.x) as f64, a.x.max(b.x) as f64);
            // (only what lies flat on the ground: a kerb's face, a fence, a wall, a wire high
            // up have no width seen from above or are not on the ground)
            if x1 - x0 < 0.02 || a.z.max(b.z) > 1.0 || (a.z - b.z).abs() as f64 > (x1 - x0) * 2.0 {
                continue;
            }
            let class = if names::water_name(tex) {
                Some(Class::Water)
            } else {
                match names::paving_of(tex) {
                    Some(Class::Road) if !has_cars && !has_rails && !names::road_surface_name(file) => Some(Class::Area),
                    Some(c) => Some(c),
                    // (a texture whose name says nothing: what runs over it does)
                    None => def.paths.iter().filter(|p| (x0..=x1).contains(&(p.start[0] as f64))).map(|p| p.kind).min().and_then(|k| match k {
                        0 => Some(Class::Road),
                        1 => Some(Class::Foot),
                        _ => None,
                    }),
                }
            };
            if let Some(c) = class {
                strips.push((c, x0, x1));
            }
        }
    }
    info.strips = geom::merge_strips(strips);
    for p in def.paths.iter().filter(|p| p.kind == 2) {
        let r = (p.start[0] as f64, p.end[0] as f64);
        // (a track both ways is often two paths on one line)
        if !info.rails.iter().any(|q| (q.0 - r.0).abs() < 0.2 && (q.1 - r.1).abs() < 0.2) {
            info.rails.push(r);
        }
    }
    info.wire = crate::trolley::wire_profile(&def).map(|w| w.0);
    Some(info)
}

/// A model's triangles in its own frame (z up), each with its texture.
fn model_triangles(sco: &omsi_scenery::SceneryObject, path: &Path) -> Vec<([Vec3; 3], String)> {
    let Some(sco_dir) = path.parent() else { return Vec::new() };
    let (model, model_dir) = match &sco.model_file {
        Some(m) => {
            let mp = omsi_cfg::resolve_path(sco_dir, m);
            let Ok(model) = omsi_model::Model::load(&mp) else { return Vec::new() };
            (model, mp.parent().map(Path::to_path_buf).unwrap_or_default())
        }
        None => (sco.model.clone(), sco_dir.to_path_buf()),
    };
    let mut out = Vec::new();
    if model.lods.is_empty() {
        return out;
    }
    for md in model.lod_meshes(0) {
        if md.mouse_event.is_some() || md.is_shadow {
            continue;
        }
        let mp = omsi_cfg::resolve_path(&omsi_cfg::resolve_path(&model_dir, "model"), &md.file);
        let mp = if omsi_cfg::vfs::is_file(&mp) { mp } else { omsi_cfg::resolve_path(&model_dir, &md.file) };
        let Ok(m) = omsi_o3d::load_mesh(&mp) else { continue };
        // (the file's y is up)
        let swap = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        for t in &m.triangles {
            let p = t.indices.map(|i| m.vertices.get(i as usize).map(|v| swap(v.position)).unwrap_or(Vec3::ZERO));
            let tex = m.materials.get(t.material as usize).map(|mt| mt.texture.clone()).unwrap_or_default();
            out.push((p, tex));
        }
    }
    out
}

fn sco_info(path: &Path, file: &str) -> Option<ScoInfo> {
    let sco = omsi_scenery::SceneryObject::load(path).ok()?;
    let mut info = ScoInfo { stop: sco.is_bus_stop, ..Default::default() };
    if sco.only_editor || sco.is_help_arrow {
        return Some(info);
    }
    // the tracks through a junction or a switch
    for p in sco.paths.iter().filter(|p| p.kind == 2) {
        let c = crate::lanes::object_path_curve(p);
        let n = geom::stations(&c).max(2);
        info.rails.push((0..=n).map(|k| c.point_at(c.length * k as f64 / n as f64).truncate()).collect());
    }
    if let Some(t) = &sco.tree {
        // ([tree]: texture, height min and max, width to height min and max)
        let h = (t.1 + t.2) as f64 * 0.5;
        let w = (t.3 + t.4) as f64 * 0.5;
        info.tree = Some((h * w * 0.5).clamp(1.0, 9.0));
        return Some(info);
    }
    let tris = model_triangles(&sco, path);
    if tris.is_empty() {
        return Some(info);
    }
    let (lo, hi) = tris.iter().flat_map(|(t, _)| t.iter()).fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    if !(lo.x.is_finite() && hi.x.is_finite()) || (hi - lo).max_element() > 2000.0 {
        return Some(info);
    }
    if names::tree_name(file) {
        info.tree = Some((((hi.x - lo.x).max(hi.y - lo.y)) as f64 * 0.5).clamp(1.0, 9.0));
        return Some(info);
    }
    // the ground the model lays (carriageways, pavements, islands): its faces seen from above
    // near its foot, by their texture, or where it says nothing by the paths over them
    let lanes: Vec<(i32, Vec<DVec2>)> = sco
        .paths
        .iter()
        .filter(|p| p.kind <= 1)
        .map(|p| {
            let c = crate::lanes::object_path_curve(p);
            let n = (c.length.ceil() as usize).clamp(1, 400);
            (p.kind, (0..=n).map(|k| c.point_at(c.length * k as f64 / n as f64).truncate()).collect())
        })
        .collect();
    let near_lane = |q: DVec2| -> Option<Class> {
        let mut best: Option<(f64, i32)> = None;
        for (kind, pts) in &lanes {
            for p in pts {
                let d = p.distance(q);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, *kind));
                }
            }
        }
        match best {
            Some((d, 0)) if d < 2.2 => Some(Class::Road),
            Some((d, 1)) if d < 1.5 => Some(Class::Foot),
            _ => None,
        }
    };
    let mut by_class: HashMap<Class, Vec<[DVec2; 3]>> = HashMap::new();
    for (t, tex) in &tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        if n.length_squared() < 1e-6 || n.z.abs() < n.length() * 0.5 || t.iter().any(|p| p.z > lo.z + 1.5) {
            continue;
        }
        let flat = t.map(|p| p.truncate().as_dvec2());
        let class = if names::water_name(tex) {
            Some(Class::Water)
        } else {
            match names::paving_of(tex) {
                Some(Class::Road) if sco.paths.is_empty() => Some(Class::Area),
                Some(c) => Some(c),
                None => near_lane((flat[0] + flat[1] + flat[2]) / 3.0),
            }
        };
        if let Some(c) = class {
            by_class.entry(c).or_default().push(flat);
        }
    }
    for (c, tris) in by_class {
        for r in geom::trace_triangles(&tris, 0.15, 900) {
            info.paved.push((c, r));
        }
    }
    if sco.surface || !sco.paths.is_empty() || sco.is_traffic_light || sco.is_bus_stop || names::never_a_house(file) {
        return Some(info);
    }
    // a house: its roofs, what stands 2 m or more over its foot, seen from above
    let size = hi - lo;
    if size.z < 2.2 || size.x < 3.0 || size.y < 3.0 {
        return Some(info);
    }
    let roof_min = lo.z.max(-1.0) + (size.z * 0.5).min(2.0);
    let roofs: Vec<[DVec2; 3]> = tris.iter().filter(|(t, _)| t.iter().all(|p| p.z > roof_min)).map(|(t, _)| t.map(|p| p.truncate().as_dvec2())).collect();
    let rings = geom::trace_triangles(&roofs, 0.25, 800);
    let covered: f64 = rings.iter().map(|r| geom::area2(r) * 0.5).sum();
    // (a roof over little of its box is a frame, a canopy, a mast)
    let boxed = (size.x * size.y) as f64;
    if covered < 12.0 || (covered < boxed * 0.25 && covered < 400.0) {
        return Some(info);
    }
    info.houses = rings;
    Some(info)
}

/// Read the types `files` names, side by side; `done` counts them.
fn read_types<T: Send>(roots: &[PathBuf], files: Vec<String>, done: &AtomicUsize, read: impl Fn(&Path, &str) -> Option<T> + Sync) -> HashMap<String, Option<T>> {
    let out = Mutex::new(HashMap::new());
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = files.get(i) else { break };
                    let r = find(roots, f).and_then(|p| read(&p, f));
                    out.lock().unwrap().insert(f.clone(), r);
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    out.into_inner().unwrap()
}

/// Lay the map out (`progress` from 0 to 1, from whichever thread reads).
pub fn build(inp: &Input, progress: &(dyn Fn(f32) + Sync)) -> PlanData {
    let key = |f: &str| f.trim().to_ascii_lowercase().replace('/', "\\");
    let mut sli_files: Vec<String> = inp.splines.iter().map(|s| key(&s.file)).collect();
    sli_files.sort();
    sli_files.dedup();
    let mut sco_files: Vec<String> = inp.objects.iter().map(|o| key(&o.file)).collect();
    sco_files.sort();
    sco_files.dedup();
    let total = (sli_files.len() + sco_files.len()).max(1);
    let done = AtomicUsize::new(0);
    let tick = || progress(done.load(Ordering::Relaxed) as f32 / total as f32 * 0.95);
    let slis = read_types(&inp.roots, sli_files, &done, |p, f| {
        tick();
        sli_info(p, f)
    });
    let scos = read_types(&inp.roots, sco_files, &done, |p, f| {
        tick();
        sco_info(p, f)
    });
    let mut d = PlanData { name: inp.name.clone(), ts: inp.ts, tiles: inp.tiles.clone(), lines: inp.lines.clone(), missing: slis.values().filter(|v| v.is_none()).count() + scos.values().filter(|v| v.is_none()).count(), ..Default::default() };
    d.areas.extend(inp.water.iter().map(|r| (Class::Water, r.clone())));
    d.areas.extend(inp.painted.iter().cloned());
    for s in &inp.splines {
        let Some(Some(info)) = slis.get(&key(&s.file)) else { continue };
        let c = &s.curve;
        let n = geom::stations(c);
        for (class, x0, x1) in &info.strips {
            d.areas.push((*class, geom::ribbon(c, s.side, *x0, *x1, n)));
        }
        let m = n.max((c.length / 25.0).ceil() as usize);
        for (a, b) in &info.rails {
            d.rails.push(geom::along(c, s.side, *a, *b, m));
        }
        if let Some(x) = info.wire {
            d.wires.push(geom::along(c, s.side, x, x, n));
        }
    }
    d.wires.extend(inp.spans.iter().cloned());
    let mut signs: Vec<(String, DVec2, f64)> = Vec::new();
    for o in &inp.objects {
        let Some(Some(info)) = scos.get(&key(&o.file)) else { continue };
        for (c, r) in &info.paved {
            d.areas.push((*c, r.iter().map(|p| o.place(*p)).collect()));
        }
        for r in &info.houses {
            d.buildings.push(r.iter().map(|p| o.place(*p)).collect());
        }
        for r in &info.rails {
            d.rails.push(r.iter().map(|p| o.place(*p)).collect());
        }
        if let Some(r) = info.tree {
            d.trees.push((o.at, r));
        }
        if info.stop
            && let Some(n) = o.strings.first().map(|s| s.trim()).filter(|s| !s.is_empty())
        {
            d.stops.push((n.to_string(), o.at));
        }
        // street name signs carry their street's name; their plate runs along it
        let text = if names::is_street_sign(&o.file) {
            o.strings.first().map(|t| names::clean_sign_text(t)).filter(|t| t.chars().filter(|c| c.is_alphabetic()).count() >= 3)
        } else if names::is_plate(&o.file) && !info.stop {
            o.strings.iter().take(3).find_map(|t| names::street_name_of(t))
        } else {
            None
        };
        if let Some(t) = text {
            signs.push((t, o.at, o.ax.y.atan2(o.ax.x)));
        }
    }
    // (a street has a sign at every corner: its name written once in every 250 m)
    for (name, at, dir) in signs {
        if !d.streets.iter().any(|(n, p, _)| *n == name && p.distance(at) < 250.0) {
            d.streets.push((name, at, dir));
        }
    }
    progress(1.0);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_turned_east_lays_its_front_to_the_east() {
        // (heading 90: the model's forward, +y, points east as a spline of heading 90 runs)
        let m = omsi_geometry::object_rotation(omsi_geometry::map_rotation([90.0, 0.0, 0.0]));
        let o = ObjIn { file: String::new(), at: DVec2::new(100.0, 50.0), ax: axis(m, Vec3::X), ay: axis(m, Vec3::Y), strings: Vec::new() };
        let p = o.place(DVec2::new(0.0, 10.0));
        let spline_dir = SplineCurve::dir(90.0);
        assert!((p - (o.at + spline_dir * 10.0)).length() < 1e-4, "{p}");
        // and its right, +x, to the south
        assert!((o.place(DVec2::new(10.0, 0.0)) - DVec2::new(100.0, 40.0)).length() < 1e-4);
    }

    #[test]
    fn the_water_follows_the_ground_under_the_surface() {
        let mut doc = crate::selection::tests::flat_map(2);
        // (flat ground at 0; water at 5 over one tile, none on the other)
        doc.tiles.get_mut(&(1, 0)).unwrap().water = Some([5.0; 4]);
        let rings = water(&doc);
        assert_eq!(rings.len(), 1);
        let (lo, hi) = geom::bounds(&rings[0]);
        let ts = tile_size();
        assert!((lo - tile_origin((1, 0))).length() < 1e-6 && (hi - (tile_origin((1, 0)) + DVec2::splat(ts))).length() < 1e-6, "{lo} {hi}");
        // (water below the ground is none)
        doc.tiles.get_mut(&(1, 0)).unwrap().water = Some([-5.0; 4]);
        assert!(water(&doc).is_empty());
    }

    #[test]
    fn ground_painted_as_paving_is_traced_where_it_is_uppermost() {
        let mut doc = crate::selection::tests::flat_map(1);
        doc.global.ground_textures = vec![
            omsi_map::GroundTex { texture: "texture\\gras.bmp".into(), detail_texture: String::new(), params: [0.0, 1.0, 60.0] },
            omsi_map::GroundTex { texture: "texture\\str_asphdrk.bmp".into(), detail_texture: String::new(), params: [4.0, 1.0, 60.0] },
            omsi_map::GroundTex { texture: "texture\\gras2.bmp".into(), detail_texture: String::new(), params: [4.0, 1.0, 60.0] },
        ];
        let n = crate::doc::mask_size(&doc.global.ground_textures[1]);
        // asphalt over the north half (mask rows from the north), grass painted over its west half
        let asphalt: Vec<u8> = (0..n * n).map(|i| if i / n < n / 2 { 255 } else { 0 }).collect();
        let grass: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 255 } else { 0 }).collect();
        doc.tiles.get_mut(&(0, 0)).unwrap().masks = vec![None, Some(asphalt), Some(grass)];
        let rings = painted(&doc, &[]);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].0, Class::Ground);
        // (what is left: the north-east quarter)
        let ts = tile_size();
        let (lo, hi) = geom::bounds(&rings[0].1);
        assert!((lo - DVec2::new(ts / 2.0, ts / 2.0)).length() < 1e-6 && (hi - DVec2::splat(ts)).length() < 1e-6, "{lo} {hi}");
    }
}
