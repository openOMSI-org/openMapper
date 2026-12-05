//! Junctions and roundabouts laid by the editor on a flat map with the installation's own road
//! types, drawn from straight above with their textures into PNG files: how a plate's asphalt
//! lies against its roads, and how the roads come into a ring, seen without the game or a window.
//! Run by hand: `OPENMAPPER_VIEWS=<folder> cargo test --release junction_views -- --ignored`.

use super::*;

/// A picture of the map from straight above: `size` pixels a side over `span` metres round
/// `centre`, every road and object drawn with its textures, the highest surface on top.
struct TopView {
    centre: DVec2,
    span: f64,
    size: usize,
    rgb: Vec<[u8; 3]>,
    depth: Vec<f32>,
    textures: std::collections::HashMap<PathBuf, Option<omsi_texture::Image>>,
}

use std::path::PathBuf;

impl TopView {
    fn new(centre: DVec2, span: f64, size: usize) -> TopView {
        TopView { centre, span, size, rgb: vec![[96, 118, 84]; size * size], depth: vec![f32::MIN; size * size], textures: Default::default() }
    }

    fn pixel(&self, p: DVec2) -> (f64, f64) {
        let s = self.size as f64 / self.span;
        ((p.x - self.centre.x) * s + self.size as f64 * 0.5, (self.centre.y - p.y) * s + self.size as f64 * 0.5)
    }

    /// One triangle (map frame) with its uv, of the texture `tex` (None: plain grey).
    fn tri(&mut self, p: [DVec3; 3], uv: [[f32; 2]; 3], tex: Option<&Path>) {
        let img = tex.and_then(|t| self.textures.entry(t.to_path_buf()).or_insert_with(|| omsi_texture::decode_file(t).ok()).clone());
        let q: Vec<(f64, f64)> = p.iter().map(|v| self.pixel(v.truncate())).collect();
        let (x0, x1) = (q.iter().map(|v| v.0).fold(f64::MAX, f64::min).floor().max(0.0) as i64, q.iter().map(|v| v.0).fold(f64::MIN, f64::max).ceil().min(self.size as f64 - 1.0) as i64);
        let (y0, y1) = (q.iter().map(|v| v.1).fold(f64::MAX, f64::min).floor().max(0.0) as i64, q.iter().map(|v| v.1).fold(f64::MIN, f64::max).ceil().min(self.size as f64 - 1.0) as i64);
        let den = (q[1].0 - q[0].0) * (q[2].1 - q[0].1) - (q[2].0 - q[0].0) * (q[1].1 - q[0].1);
        if den.abs() < 1e-9 {
            return;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let b = ((q[1].0 - px) * (q[2].1 - py) - (q[2].0 - px) * (q[1].1 - py)) / den;
                let c = ((q[2].0 - px) * (q[0].1 - py) - (q[0].0 - px) * (q[2].1 - py)) / den;
                let a = 1.0 - b - c;
                if a < -1e-6 || b < -1e-6 || c < -1e-6 {
                    continue;
                }
                let (w0, w1, w2) = (b, c, a);
                let z = (p[0].z * w0 + p[1].z * w1 + p[2].z * w2) as f32;
                let i = y as usize * self.size + x as usize;
                if z < self.depth[i] {
                    continue;
                }
                let colour = match &img {
                    Some(im) if im.width > 0 && im.height > 0 => {
                        let u = uv[0][0] as f64 * w0 + uv[1][0] as f64 * w1 + uv[2][0] as f64 * w2;
                        let v = uv[0][1] as f64 * w0 + uv[1][1] as f64 * w1 + uv[2][1] as f64 * w2;
                        let (sx, sy) = (((u.rem_euclid(1.0)) * im.width as f64) as usize % im.width as usize, ((v.rem_euclid(1.0)) * im.height as f64) as usize % im.height as usize);
                        let k = (sy * im.width as usize + sx) * 4;
                        if im.has_alpha && im.rgba[k + 3] < 128 {
                            continue;
                        }
                        [im.rgba[k], im.rgba[k + 1], im.rgba[k + 2]]
                    }
                    _ => [128, 128, 128],
                };
                self.depth[i] = z;
                self.rgb[i] = colour;
            }
        }
    }

    fn mesh(&mut self, m: &omsi_geometry::MeshData, to_map: &dyn Fn(Vec3) -> DVec3, tex: &dyn Fn(u32) -> Option<PathBuf>) {
        for &(first, count, slot) in &m.ranges {
            let t = tex(slot);
            for k in (first..first + count).step_by(3) {
                let idx = [m.indices[k as usize] as usize, m.indices[k as usize + 1] as usize, m.indices[k as usize + 2] as usize];
                let p = idx.map(|i| to_map(m.positions[i]));
                let uv = idx.map(|i| m.uvs.get(i).map(|v| [v.x, v.y]).unwrap_or([0.0, 0.0]));
                self.tri(p, uv, t.as_deref());
            }
        }
    }

    /// Every road and object of the map.
    fn draw(&mut self, doc: &Document, assets: &mut Assets) {
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let Some(model) = assets.spline_wait(&s.file, 5000) else { continue };
                let Some(m) = crate::render::build_spline(&model, s, org) else { continue };
                let mats: Vec<Option<PathBuf>> = model.materials.iter().map(|m| m.texture.clone()).collect();
                self.mesh(&m, &|v| DVec3::new(org.x + v.x as f64, org.y + v.y as f64, v.z as f64), &|i| mats.get(i as usize).cloned().flatten());
            }
        }
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for o in &t.tile.objects {
                let Some(model) = assets.object_wait(&o.file, 5000) else { continue };
                let at = crate::render::object_matrix(DVec3::new(org.x + o.pos[0], org.y + o.pos[1], o.pos[2]), o.rot);
                for part in &model.parts {
                    let mats: Vec<Option<PathBuf>> = part.materials.iter().map(|m| m.texture.clone()).collect();
                    self.mesh(&part.mesh, &|v| at.transform_point3(v).as_dvec3(), &|i| mats.get(i as usize).cloned().flatten());
                }
            }
        }
    }

    /// The splines' centre lines drawn over it, thin and yellow; the ends of each piece marked.
    fn lines(&mut self, doc: &Document) {
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let n = (s.length / 0.05).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let (x, y) = self.pixel(c.point_at(s.length * i as f64 / n as f64).truncate());
                    self.dot(x, y, 0, [240, 210, 40]);
                }
                for e in [c.point_at(0.0), c.end_point()] {
                    let (x, y) = self.pixel(e.truncate());
                    self.dot(x, y, 2, [230, 40, 40]);
                }
            }
        }
    }

    fn dot(&mut self, x: f64, y: f64, r: i64, rgb: [u8; 3]) {
        for dy in -r..=r {
            for dx in -r..=r {
                let (px, py) = (x as i64 + dx, y as i64 + dy);
                if px >= 0 && py >= 0 && (px as usize) < self.size && (py as usize) < self.size {
                    self.rgb[py as usize * self.size + px as usize] = rgb;
                }
            }
        }
    }

    fn save(&self, path: &Path) {
        let mut img = image::RgbImage::new(self.size as u32, self.size as u32);
        for (i, c) in self.rgb.iter().enumerate() {
            img.put_pixel((i % self.size) as u32, (i / self.size) as u32, image::Rgb(*c));
        }
        img.save(path).unwrap();
    }
}

/// A flat map of 3×3 tiles and an editor on it with the installation's road types, junctions
/// made as roads are laid. None without OMSI 2.
fn views_editor(name: &str) -> Option<(Editor, Assets, PathBuf)> {
    let omsi = crate::install::find_omsi_root(&crate::install::Prefs::default())?;
    let content = std::env::temp_dir().join(format!("openmapper-views-{name}"));
    let _ = std::fs::remove_dir_all(&content);
    std::fs::create_dir_all(content.join("Sceneryobjects")).ok()?;
    let mut doc = crate::selection::tests::flat_map(3);
    for x in 0..3 {
        for y in 1..3 {
            doc.tiles.insert((x, y), crate::doc::TileDoc::new_flat(0.0));
            doc.order.push((x, y));
        }
    }
    doc.dir = content.join("maps").join(name);
    let assets = Assets::new(omsi.clone(), content.clone());
    let mut ed = Editor::default();
    ed.open(doc);
    ed.content_dir = Some(content.clone());
    ed.asphalt = crate::junction::asphalt_texture(&omsi);
    ed.auto_junctions = true;
    Some((ed, assets, content))
}

const ROAD: &str = "Splines\\Marcel\\str_2spur_8m_borkumer1.sli";

/// Roads laid one after the other as the OpenStreetMap import lays them (each joined to the
/// roads it meets by a junction).
fn lay(ed: &mut Editor, assets: &mut Assets, roads: &[Vec<DVec2>]) {
    ed.road_type = Some(ROAD.into());
    for pts in roads {
        let road = crate::osm::Road { class: crate::osm::Class::Street, oneway: false, points: pts.clone() };
        ed.build_osm(assets, &[road], &[(crate::osm::Class::Street, ROAD.to_string())], None);
    }
}

/// A straight road laid as the Roads tool lays one: junctions where it crosses the others.
fn draw(ed: &mut Editor, assets: &mut Assets, a: DVec2, b: DVec2) {
    let half = assets.spline_wait(ROAD, 5000).map(|m| m.half_width as f64).unwrap_or(4.0);
    let segs: Vec<Seg> = roads::straight(a, b).into_iter().collect();
    ed.road_type = Some(ROAD.into());
    if let Some(made) = ed.build_road(assets, ROAD, &segs, 0.0, 0.0, Anchor::default(), None, half) {
        let n = ed.make_junctions(assets, &made, half, None, None);
        eprintln!("views: {} pieces, {n} junctions", made.len());
    }
    ed.history.commit();
}

fn shoot(ed: &Editor, assets: &mut Assets, centre: DVec2, span: f64, out: &Path, name: &str) {
    let doc = ed.doc.as_ref().unwrap();
    let mut v = TopView::new(centre, span, 1024);
    v.draw(doc, assets);
    v.save(&out.join(format!("{name}.png")));
    v.lines(doc);
    v.save(&out.join(format!("{name}-lines.png")));
}

#[test]
#[ignore = "draws junctions with the installation's roads: run by hand with OPENMAPPER_VIEWS=<folder>"]
fn junction_views() {
    let Ok(out) = std::env::var("OPENMAPPER_VIEWS").map(PathBuf::from) else {
        eprintln!("OPENMAPPER_VIEWS=<folder>: skipped");
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let p = |x: f64, y: f64| DVec2::new(x, y);
    let turned = |c: DVec2, h: f64, d: f64| c + roads::dir(h) * d;
    // a T, the main road turned 20° off the map's axes
    if let Some((mut ed, mut assets, content)) = views_editor("t") {
        let c = p(450.0, 450.0);
        lay(&mut ed, &mut assets, &[vec![turned(c, 290.0, 150.0), turned(c, 110.0, 150.0)], vec![turned(c, 20.0, 120.0), c]]);
        shoot(&ed, &mut assets, c, 70.0, &out, "t-junction");
        shoot(&ed, &mut assets, c + roads::dir(20.0) * 4.0, 28.0, &out, "t-junction-close");
        let _ = std::fs::remove_dir_all(&content);
    }
    // two roads crossing at 63°
    if let Some((mut ed, mut assets, content)) = views_editor("x") {
        let c = p(450.0, 450.0);
        lay(&mut ed, &mut assets, &[vec![turned(c, 250.0, 150.0), turned(c, 70.0, 150.0)]]);
        draw(&mut ed, &mut assets, turned(c, 187.0, 150.0), turned(c, 7.0, 150.0));
        shoot(&ed, &mut assets, c, 70.0, &out, "x-63");
        shoot(&ed, &mut assets, c, 28.0, &out, "x-63-close");
        let _ = std::fs::remove_dir_all(&content);
    }
    // a roundabout on a curved road, a second road crossing it at a slant
    if let Some((mut ed, mut assets, content)) = views_editor("ring") {
        let c = p(450.0, 450.0);
        // (a bend of 150 m radius through the centre, and a road crossing it there at 60°)
        let o = c + DVec2::new(150.0, 40.0).normalize() * 150.0;
        let bend: Vec<DVec2> = (-6..=6).map(|i| {
            let a = (o - c).to_angle() + std::f64::consts::PI + i as f64 * 0.12;
            o + DVec2::new(a.cos(), a.sin()) * 150.0
        }).collect();
        lay(&mut ed, &mut assets, &[bend]);
        draw(&mut ed, &mut assets, turned(c, 215.0, 120.0), turned(c, 35.0, 120.0));
        shoot(&ed, &mut assets, c, 180.0, &out, "roundabout-0-roads");
        ed.road_type = Some(ROAD.into());
        ed.build_roundabout(&mut assets, DVec3::new(c.x, c.y, 0.0), 22.0);
        shoot(&ed, &mut assets, c, 180.0, &out, "roundabout-wide");
        shoot(&ed, &mut assets, c, 90.0, &out, "roundabout");
        let _ = std::fs::remove_dir_all(&content);
    }
}
