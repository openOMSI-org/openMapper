//! The app's side of custom shapes (`shape`, `shape_edit`): the selected shape's session kept
//! at hand, laid again on what is under it when it moved (Fit To Mesh), its mesh made again
//! with the models of what is under it, its files written once a change has rested; its keys,
//! and what needs the content folder or a file dialog (a new shape, its texture).

use glam::{DVec2, DVec3};
use winit::keyboard::KeyCode;

use super::App;
use crate::doc::Sel;
use crate::editable::{self, Source};
use crate::i18n::tr;
use crate::shape::CustomShape;
use crate::shape_edit::Session;
use crate::shape_fit::Cover;
use crate::ui_shape::ShapeAction;

impl App {
    /// Each frame, after the mesh's: the shape selected alone opened (or let go), where it
    /// stands, what the cursor is on in the vertex mode, its mesh made again and its files
    /// written once a change has rested.
    pub(super) fn shape_frame(&mut self) {
        let Some(roots) = self.roots.clone() else { return };
        if self.frames == 40
            && let Ok(h) = std::env::var("OPENMAPPER_SHAPE")
        {
            self.shape_hook(&h);
        }
        // (an outline clicked out on the map: the shape made of it)
        if let Some(pts) = self.ed.shape_new.take()
            && let Err(e) = self.new_shape(&pts)
        {
            self.ed.error(e.to_string());
        }
        // (another tool chosen: the outline being clicked out is let go)
        if self.ed.shape_drawing() && self.ed.tool != crate::editor::Tool::Select {
            self.ed.shape_draw = None;
        }
        // (the object's source is read by the mesh's session: a shape is one with vertices of its own)
        let want = self.ed.mesh.as_ref().filter(|m| m.src.shape.is_some() && self.ed.selected == Some(m.inst) && self.ed.selection().len() == 1).map(|m| (m.rel.clone(), m.inst, m.src.clone()));
        let keep = match (&self.ed.shape, &want) {
            (Some(s), Some((rel, inst, _))) => s.rel.eq_ignore_ascii_case(rel) && s.inst == *inst,
            // (the mesh's session not open yet, a frame after a write or a new shape)
            (Some(s), None) => self.ed.selected == Some(s.inst) && self.ed.selection().len() == 1,
            _ => false,
        };
        if !keep {
            self.drop_shape();
            if let Some((rel, inst, src)) = want {
                let tex = editable::folder_of(&roots, &rel).0.join("texture");
                self.ed.shape = Some(Session::of(src, &rel, inst, tex));
            }
        }
        let view = self.ed.gizmo_view();
        let (over_ui, held) = (self.mouse.over_ui, self.mouse.left);
        let ed = &mut self.ed;
        let Some(s) = ed.shape.as_mut() else { return };
        // where its map object stands (it may have moved, or have gone by an undo)
        let place = ed.doc.as_ref().and_then(|d| {
            let Sel::Object(k, id) = s.inst else { return None };
            let (k, o) = crate::selection::object_by_id(d, id).or_else(|| d.object(k, id).map(|o| (k, o)))?;
            Some(editable::placement(d.object_world(k, o, s.src.abs_height), o.rot))
        });
        let Some(place) = place else {
            s.editing = false;
            return;
        };
        s.place = place;
        if s.editing && ed.tool != crate::editor::Tool::Select {
            s.editing = false;
            s.sel.clear();
        }
        if s.editing && !over_ui && !held {
            s.hover = view.as_ref().and_then(|v| s.pick(v));
        } else if !s.editing {
            s.hover = None;
        }
        let fit = s.shape().fit.on;
        // (moved or turned with Fit To Mesh on: laid again where it is now)
        if fit && !s.dragging() {
            match s.laid_at {
                Some(at) if at != place => s.changed(),
                None => s.laid_at = Some(place),
                _ => {}
            }
        }
        if s.rebuild {
            build(s, ed.doc.as_ref(), self.assets.as_mut(), ed.hide, held);
        }
        if held {
            return;
        }
        let rel = s.rel.clone();
        match s.write_if_due(&roots, false) {
            Ok(true) => {
                self.mesh_known = None;
                self.forget_object(&rel);
                // (the mesh's session reads the source again: it is the one the panel shows)
                self.ed.mesh = None;
            }
            Ok(false) => {}
            Err(e) => {
                s.dirty = false;
                self.ed.error(format!("{}: {e}", tr("Could not write the shape", "Не удалось записать форму")));
            }
        }
    }

    /// Let the shape's session go, what was changed written.
    fn drop_shape(&mut self) {
        let Some(mut s) = self.ed.shape.take() else { return };
        let Some(roots) = self.roots.clone() else { return };
        if s.rebuild {
            build(&mut s, self.ed.doc.as_ref(), self.assets.as_mut(), self.ed.hide, false);
        }
        match s.write_if_due(&roots, true) {
            Ok(true) => self.forget_object(&s.rel),
            Ok(false) => {}
            Err(e) => self.ed.error(format!("{}: {e}", tr("Could not write the shape", "Не удалось записать форму"))),
        }
    }

    /// Into the vertex mode of the selected shape, or out of it: whether the selection is a
    /// shape (a Tab on one never opens its mesh's edit mode, which its vertices would undo).
    pub(super) fn shape_toggle(&mut self) -> bool {
        let Some(s) = self.ed.shape.as_mut().filter(|s| self.ed.selected == Some(s.inst)) else { return false };
        if s.editing {
            s.editing = false;
            s.sel.clear();
            s.hover = None;
            return true;
        }
        s.editing = true;
        if let Some(m) = self.ed.mesh.as_mut() {
            m.editing = false;
        }
        self.ed.set_tool(crate::editor::Tool::Select);
        self.ed.xform = crate::editor::Xform::Select;
        true
    }

    /// A key while an outline is clicked out, or in the vertex mode: whether it was taken.
    pub(super) fn shape_key(&mut self, code: KeyCode) -> bool {
        let (ctrl, shift) = (self.keys.ctrl, self.keys.shift);
        if self.ed.shape_drawing() {
            match code {
                KeyCode::Escape | KeyCode::Backspace => {
                    self.ed.shape_draw_back();
                }
                KeyCode::Enter | KeyCode::NumpadEnter => self.ed.finish_shape_draw(),
                _ => return false,
            }
            return true;
        }
        if code == KeyCode::Tab && !ctrl {
            return self.shape_toggle();
        }
        let Some(s) = self.ed.shape.as_mut().filter(|s| s.editing) else { return false };
        match code {
            KeyCode::Escape => {
                if s.dragging() {
                    s.cancel_drag();
                    self.ed.stop_drag();
                } else {
                    self.shape_toggle();
                }
            }
            KeyCode::Delete | KeyCode::Backspace => {
                if !s.delete_selected() && !s.sel.is_empty() {
                    self.ed.toast(tr("The outline keeps three vertices at least", "У контура остаётся не меньше трёх вершин"));
                }
            }
            KeyCode::KeyZ if ctrl && shift => s.redo(),
            KeyCode::KeyZ if ctrl => s.undo(),
            KeyCode::KeyY if ctrl => s.redo(),
            KeyCode::KeyA if !ctrl => crate::ui_shape::select_all(s),
            KeyCode::KeyI if !ctrl => s.insert_after_selected(),
            _ => return false,
        }
        true
    }

    pub(super) fn shape_action(&mut self, a: ShapeAction) {
        let result = (|| -> anyhow::Result<()> {
            match a {
                ShapeAction::New => self.ed.start_shape_draw(None),
                ShapeAction::Hole => {
                    if let Some(inst) = self.ed.shape.as_ref().map(|s| s.inst) {
                        self.ed.start_shape_draw(Some(inst));
                    }
                }
                ShapeAction::ToggleEdit => {
                    self.shape_toggle();
                }
                ShapeAction::PickTexture => self.shape_texture()?,
                ShapeAction::ExportLayout => self.export_layout()?,
                ShapeAction::ExportGrid => self.export_grid()?,
                ShapeAction::MakePlain => {
                    let Some(roots) = self.roots.clone() else { return Ok(()) };
                    let Some(mut s) = self.ed.shape.take() else { return Ok(()) };
                    if s.rebuild {
                        s.build(None);
                    }
                    s.src.shape = None;
                    editable::save(&roots, &s.rel, &s.src)?;
                    self.mesh_known = None;
                    self.ed.mesh = None;
                    self.forget_object(&s.rel);
                    self.ed.toast(tr("Now a plain mesh: Tab edits it", "Теперь обычный меш: Tab — редактирование"));
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            self.ed.error(e.to_string());
        }
    }

    /// A new shape of the outline clicked out on the map (world points): its object stands in
    /// the middle of them, selected with its vertices being edited.
    fn new_shape(&mut self, pts: &[DVec3]) -> anyhow::Result<()> {
        let n = pts.len().max(1) as f64;
        let at = pts.iter().sum::<DVec3>() / n;
        let shape = CustomShape::outline(pts.iter().map(|p| (*p - at).as_vec3()).collect());
        self.new_shape_at(at, shape)
    }

    /// `OPENMAPPER_SHAPE=<dx>,<dy>[,<length>,<width>]` (with a map, at the 40th frame): a shape
    /// along the road nearest that point from the map's middle (an outline of 18 vertices,
    /// 24 × 6 m), laid on it with Fit To Mesh; `OPENMAPPER_SHAPE_HOLE` cuts a hole in it and
    /// raises a vertex inside, `OPENMAPPER_SHAPE_TEX=<picture>` lays that picture on it,
    /// `OPENMAPPER_SHAPE_DONE` leaves the vertex mode. For checks with no one at the screen.
    fn shape_hook(&mut self, h: &str) {
        let v: Vec<f64> = h.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let Some(doc) = self.ed.doc.as_ref() else { return };
        let n = doc.tiles.len().max(1) as f64;
        let centre = doc.tiles.keys().fold(DVec2::ZERO, |a, k| a + crate::doc::tile_origin(*k) + DVec2::splat(crate::doc::tile_size() * 0.5)) / n;
        let p = centre + DVec2::new(v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0));
        let (len, wid) = (v.get(2).copied().unwrap_or(24.0), v.get(3).copied().unwrap_or(6.0));
        // (the nearest road's curve, and where along it the point is)
        let mut best: Option<(f64, omsi_geometry::SplineCurve, f64)> = None;
        for (k, t) in &doc.tiles {
            for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 1.0) {
                let c = omsi_geometry::SplineCurve::from_map(s, crate::doc::tile_origin(*k));
                for i in 0..=100 {
                    let at = c.length * i as f64 / 100.0;
                    let d = (c.point_at(at).truncate() - p).length();
                    if best.as_ref().is_none_or(|b| d < b.0) {
                        best = Some((d, c, at));
                    }
                }
            }
        }
        let Some((_, curve, mid)) = best else { return };
        // (its outline: along the road's left side, back along its right)
        let side = |f: f64| -> Vec<DVec3> { (0..9).map(|i| omsi_geometry::skewed_point(&curve, (mid - len / 2.0 + len * i as f64 / 8.0).clamp(0.0, curve.length), f * wid, 0.0).0).collect() };
        let mut pts = side(-0.5);
        pts.extend(side(0.5).into_iter().rev());
        let origin = curve.point_at(mid);
        let mut shape = CustomShape::outline(pts.iter().map(|q| (*q - origin).as_vec3()).collect());
        // (a hole in the middle of it, and a vertex inside raised for a relief)
        if std::env::var_os("OPENMAPPER_SHAPE_HOLE").is_some() {
            let c = omsi_geometry::skewed_point(&curve, mid + len * 0.2, 0.0, 0.0).0 - origin;
            shape.add_hole([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(x, y)| (c + DVec3::new(*x, *y, 0.0)).as_vec3()).collect());
            shape.add_inner(glam::Vec3::new(0.0, 0.0, 0.5));
        }
        shape.fit.step = 0.5;
        if let Some(lift) = std::env::var("OPENMAPPER_SHAPE_LIFT").ok().and_then(|v| v.parse().ok()) {
            shape.fit.offset = lift;
        }
        if let Err(e) = self.new_shape_at(origin, shape) {
            log::warn!("shape check: {e}");
            return;
        }
        if let (Ok(tex), Some(roots), Some(s)) = (std::env::var("OPENMAPPER_SHAPE_TEX"), self.roots.clone(), self.ed.shape.as_mut()) {
            let (_, stem) = editable::folder_of(&roots, &s.rel);
            if let Ok(name) = super::bring_picture(std::path::Path::new(&tex), &s.tex_dir, &format!("{stem}_texture")) {
                s.apply(|sh, _| sh.texture = Some(name));
            }
        }
        if std::env::var_os("OPENMAPPER_SHAPE_DONE").is_some() {
            self.shape_toggle();
        }
        if std::env::var_os("OPENMAPPER_CAM").is_none() {
            // (seen from the side, a little below the middle of the view)
            self.cam.jump_to(origin + DVec3::new(0.0, -4.0, 0.0), 30.0);
            self.cam.pitch = 30.0;
        }
        log::info!("shape check: made at ({:.1}, {:.1}, {:.2}) on a road of radius {:.1}", origin.x, origin.y, origin.z, curve.radius);
    }

    /// A new shape with its object's origin at `at`, put on the map, selected and its vertices
    /// being edited.
    fn new_shape_at(&mut self, at: DVec3, shape: CustomShape) -> anyhow::Result<()> {
        let Some(roots) = self.roots.clone() else { return Ok(()) };
        let src = Source { name: tr("Custom shape", "Произвольная форма").to_string(), model: shape.model(None), abs_height: true, shape: Some(shape), ..Default::default() };
        let rel = editable::new_rel(&roots, &self.map_folder(), "Shape");
        let tex = editable::folder_of(&roots, &rel).0.join("texture");
        crate::shape_edit::write_uv_grid(&tex, 512)?;
        let Some(sel) = self.add_map_object_abs_pending(&roots, &rel, &src, at)? else {
            anyhow::bail!("{}", tr("The shape lies outside the map", "Форма вне карты"));
        };
        self.lib.start_scan(&roots);
        self.ed.select(Some(sel));
        let mut s = Session::of(src, &rel, sel, tex);
        s.editing = true;
        s.changed();
        self.ed.shape = Some(s);
        self.ed.set_tool(crate::editor::Tool::Select);
        self.ed.xform = crate::editor::Xform::Select;
        self.ed.toast(tr("Custom shape made: drag its vertices, Ctrl+click adds one, Tab when done", "Произвольная форма создана: тащите вершины, Ctrl+клик добавляет вершину, Tab — готово"));
        Ok(())
    }

    /// The selected shape's triangles drawn where they lie on the texture, as a PNG (over the
    /// grid, if so chosen) or an SVG, where the user says.
    fn export_layout(&mut self) -> anyhow::Result<()> {
        let Some(s) = self.ed.shape.as_ref() else { return Ok(()) };
        let stem = std::path::Path::new(&s.rel.replace('\\', "/")).file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "Shape".into());
        let Some(path) = rfd::FileDialog::new()
            .set_title(tr("Export UV layout", "Экспорт развёртки UV"))
            .set_file_name(format!("{stem}_uv.png"))
            .add_filter("PNG", &["png"])
            .add_filter("SVG", &["svg"])
            .save_file()
        else {
            return Ok(());
        };
        let tris = s.shape().layout_triangles();
        let size = crate::uv_grid::size_of(s.export_size);
        write_layout(&path, &tris, size, s.export_over)?;
        // (what lies outside the picture is not on it)
        let outside = tris.iter().flatten().any(|uv| uv.x < -1e-3 || uv.y < -1e-3 || uv.x > 1.001 || uv.y > 1.001);
        self.ed.toast(if outside {
            tr("UV layout written; part of the shape lies outside the picture (Fit once lays it on it once)", "Развёртка записана; часть формы вне картинки («Уложить один раз» уложит её на картинку один раз)")
        } else {
            tr("UV layout written", "Развёртка UV записана")
        });
        Ok(())
    }

    /// The UV test grid as a picture, where the user says.
    fn export_grid(&mut self) -> anyhow::Result<()> {
        let size = self.ed.shape.as_ref().map_or(1024, |s| crate::uv_grid::size_of(s.export_size));
        let Some(path) = rfd::FileDialog::new().set_title(tr("Export UV grid", "Экспорт UV-сетки")).set_file_name(format!("uvgrid_{size}.png")).add_filter("PNG", &["png"]).save_file() else { return Ok(()) };
        crate::uv_grid::grid(size).save(path.with_extension("png"))?;
        self.ed.toast(tr("UV grid written", "UV-сетка записана"));
        Ok(())
    }

    /// A picture chosen from a file laid on the selected shape.
    fn shape_texture(&mut self) -> anyhow::Result<()> {
        let Some(roots) = self.roots.clone() else { return Ok(()) };
        if self.ed.shape.is_none() {
            return Ok(());
        }
        let Some(file) = rfd::FileDialog::new().set_title(tr("Choose a picture or a texture", "Выберите картинку или текстуру")).add_filter(tr("Pictures", "Картинки"), &["png", "jpg", "jpeg", "bmp", "tga", "dds", "tif", "tiff", "webp"]).pick_file() else { return Ok(()) };
        let img = crate::models::picture(None, Some(&file)).ok_or_else(|| anyhow::anyhow!("{}: {}", tr("cannot read the picture", "картинка не читается"), file.display()))?;
        let Some(s) = self.ed.shape.as_mut() else { return Ok(()) };
        let (_, stem) = editable::folder_of(&roots, &s.rel);
        let name = super::bring_picture(&file, &s.tex_dir, &format!("{stem}_texture"))?;
        let alpha = crate::models::alpha_of(&img);
        s.apply(|sh, _| {
            sh.texture = Some(name);
            sh.alpha = alpha;
        });
        Ok(())
    }
}

/// The shape's mesh made again: with Fit To Mesh on, laid on what is under it (gathered again
/// for each new drag, and once it is a few seconds old; one drag keeps it).
fn build(s: &mut Session, doc: Option<&crate::doc::Document>, assets: Option<&mut crate::assets::Assets>, hide: [bool; 3], held: bool) {
    let fit = s.shape().fit.on;
    if fit {
        let (lo, hi) = world_box(s);
        let old = !held && !s.dragging() && s.cover_at.elapsed().as_secs_f32() > 2.0;
        let fresh = !s.cover_stale && !old && s.cover.as_ref().is_some_and(|c| c.contains(lo, hi));
        if let (false, Some(doc), Some(assets)) = (fresh, doc, assets) {
            s.cover = Some(Cover::gather(doc, assets, lo, hi, Some(s.inst), hide));
            s.cover_stale = false;
            s.cover_at = std::time::Instant::now();
        }
    }
    let ground = |p: DVec2| doc.and_then(|d| d.height_at(p)).map(|h| h as f64);
    let off = s.shape().fit.offset as f64;
    let cover = s.cover.take();
    match (&cover, fit) {
        (Some(c), true) => {
            let lay = |p: DVec3| crate::shape_fit::lay(c, &ground, p, off);
            s.build(Some(&lay));
        }
        _ => s.build(None),
    }
    s.cover = cover;
}

/// The UV layout of these triangles written to `path`: an SVG drawing if it ends so, else a
/// PNG `size` pixels square, over the UV grid with `over`.
pub(crate) fn write_layout(path: &std::path::Path, tris: &[[glam::Vec2; 3]], size: u32, over: bool) -> anyhow::Result<()> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        std::fs::write(path, crate::uv_grid::layout_svg(tris, size))?;
    } else {
        let under = over.then(|| crate::uv_grid::grid(size));
        crate::uv_grid::layout(tris, size, under.as_ref()).save(path.with_extension("png"))?;
    }
    Ok(())
}

/// The world box of the shape's vertices.
fn world_box(s: &Session) -> (DVec2, DVec2) {
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for (_, p) in s.shape().vertices() {
        let w = s.place.transform_point3(p.as_dvec3()).truncate();
        lo = lo.min(w);
        hi = hi.max(w);
    }
    if !lo.x.is_finite() {
        let c = s.place.w_axis.truncate().truncate();
        return (c, c);
    }
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use glam::{DMat4, DVec3, Vec2, Vec3};

    use crate::doc::Sel;
    use crate::editable::Source;
    use crate::shape::CustomShape;
    use crate::shape_edit::Session;

    /// The faces' texture coordinates, in order.
    fn uvs(s: &Session) -> Vec<Vec2> {
        s.src.model.parts[0].mesh.faces.iter().flat_map(|f| f.uvs.iter().copied()).collect()
    }

    #[test]
    fn a_texture_painted_over_the_exported_layout_lies_where_the_layout_was() {
        let dir = std::env::temp_dir().join(format!("openmapper-uvlayout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // (an L-shaped shape with a hole, the texture laid over it once and turned)
        let mut shape = CustomShape::outline([(0.0, 0.0), (8.0, 0.0), (8.0, 3.0), (3.0, 3.0), (3.0, 7.0), (0.0, 7.0)].iter().map(|(x, y)| Vec3::new(*x, *y, 0.0)).collect());
        shape.add_hole([(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)].iter().map(|(x, y)| Vec3::new(*x, *y, 0.0)).collect());
        shape.uv.rotate = 30.0;
        let raw = shape.raw_uvs();
        shape.uv.fit(&raw);
        let src = Source { name: "Shape".into(), shape: Some(shape), abs_height: true, ..Default::default() };
        let mut s = Session::of(src, "x.sco", Sel::Object((0, 0), 1), dir.clone());
        s.place = DMat4::from_translation(DVec3::new(50.0, 50.0, 0.0));
        s.build(None);
        let tris = s.shape().layout_triangles();
        let before = uvs(&s);
        // (the layout written: each triangle's corners are on its lines)
        let png = dir.join("layout.png");
        super::write_layout(&png, &tris, 512, false).unwrap();
        let img = image::open(&png).unwrap().to_rgba8();
        assert_eq!(img.width(), 512);
        for uv in tris.iter().flatten() {
            let (x, y) = crate::uv_grid::uv_px(*uv, 512);
            let (x, y) = ((x.round() as u32).min(511), (y.round() as u32).min(511));
            assert!(img.get_pixel(x, y).0[3] > 100, "no line at {uv:?}");
        }
        super::write_layout(&dir.join("layout.svg"), &tris, 512, true).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("layout.svg")).unwrap().matches("<polygon").count(), tris.len());
        // (painted over and chosen back as the shape's texture: nothing of the mapping moves)
        std::fs::copy(&png, dir.join("x_texture.png")).unwrap();
        s.apply(|sh, _| sh.texture = Some("x_texture.png".into()));
        s.build(None);
        assert_eq!(uvs(&s), before);
        assert_eq!(s.shape().layout_triangles(), tris);
        // (nor once it is laid on a surface and cut finer: the corners keep theirs)
        s.shape_mut().fit.on = true;
        s.build(Some(&|p: DVec3| p + DVec3::Z * 0.3));
        assert_eq!(s.shape().layout_triangles(), tris);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
