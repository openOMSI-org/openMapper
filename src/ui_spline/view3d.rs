//! The road in 3D: the cross-section drawn along a stretch of road (straight, or bent to a
//! radius), with its textures, its lanes, the ruler of the widths at its front and the
//! handles there. Faces are picked where they are seen, corners by the edge they draw along
//! the road.

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use glam::Vec3;

use super::view::{self, Plane, Which};
use super::{Mode, Season, SplineEditor};
use crate::i18n::tr;
use crate::install::Roots;
use crate::sli::edit::{self, Item, Selection};
use crate::theme::pal;

/// The 3D view's camera, turning round a point, and the stretch of road it shows.
#[derive(Clone)]
pub(crate) struct Cam3 {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: Vec3,
    pub fitted: bool,
    /// How long a stretch is drawn, metres.
    pub len: f32,
    /// Bent to this radius (metres, to the right when positive); 0 straight.
    pub radius: f32,
}

impl Default for Cam3 {
    fn default() -> Self {
        Cam3 { yaw: 0.6, pitch: 0.42, dist: 20.0, target: Vec3::ZERO, fitted: false, len: 12.0, radius: 0.0 }
    }
}

const FOV: f32 = 0.85;

/// Where the road is at `s` metres along: its point, the way to its right and its way on.
pub(crate) fn frame(cam: &Cam3, s: f32) -> (Vec3, Vec3, Vec3) {
    if cam.radius.abs() < 1.0 {
        return (Vec3::new(0.0, 0.0, s), Vec3::X, Vec3::Z);
    }
    let r = cam.radius;
    let a = s / r;
    (Vec3::new(r - r * a.cos(), 0.0, r * a.sin()), Vec3::new(a.cos(), 0.0, -a.sin()), Vec3::new(a.sin(), 0.0, a.cos()))
}

pub(crate) fn world(cam: &Cam3, x: f64, h: f64, s: f32) -> Vec3 {
    let (o, r, _) = frame(cam, s);
    o + r * x as f32 + Vec3::Y * h as f32
}

/// The camera as the screen sees it.
#[derive(Clone)]
pub(crate) struct Eye {
    pub cam: Cam3,
    pub rect: Rect,
    pos: Vec3,
    f: Vec3,
    r: Vec3,
    u: Vec3,
    focal: f32,
    /// The slice the cross-section's plane is taken at.
    pub slice: f32,
}

impl Eye {
    pub fn new(cam: &Cam3, rect: Rect) -> Eye {
        let (cp, sp) = (cam.pitch.cos(), cam.pitch.sin());
        let pos = cam.target + cam.dist * Vec3::new(cp * cam.yaw.sin(), sp, -cp * cam.yaw.cos());
        let f = (cam.target - pos).normalize_or(Vec3::Z);
        let r = Vec3::Y.cross(f).normalize_or(Vec3::X);
        let u = f.cross(r);
        Eye { cam: cam.clone(), rect, pos, f, r, u, focal: rect.height() * 0.5 / (FOV * 0.5).tan(), slice: 0.0 }
    }

    /// A point on the screen and how far ahead of the eye it is.
    pub fn project(&self, w: Vec3) -> Option<(Pos2, f32)> {
        let rel = w - self.pos;
        let z = rel.dot(self.f);
        if z < 0.05 {
            return None;
        }
        let c = self.rect.center();
        Some((Pos2::new(c.x + rel.dot(self.r) * self.focal / z, c.y - rel.dot(self.u) * self.focal / z), z))
    }

    fn ray(&self, p: Pos2) -> Vec3 {
        let c = self.rect.center();
        (self.f + self.r * ((p.x - c.x) / self.focal) - self.u * ((p.y - c.y) / self.focal)).normalize()
    }

    fn at(&self, slice: f32) -> Eye {
        Eye { slice, ..self.clone() }
    }
}

impl Plane for Eye {
    fn screen(&self, x: f64, h: f64) -> Option<Pos2> {
        self.project(world(&self.cam, x, h, self.slice)).map(|p| p.0)
    }
    fn ground(&self, p: Pos2) -> Option<(f64, f64)> {
        let (o, r, n) = frame(&self.cam, self.slice);
        let d = self.ray(p);
        let dn = d.dot(n);
        if dn.abs() < 1e-3 {
            // (looking along the plane: the place on the plane of the screen instead)
            let to = (o - self.pos).dot(self.f).max(0.1);
            let hit = self.pos + d * to / d.dot(self.f).max(1e-3);
            return Some(((hit - o).dot(r) as f64, (hit - o).y as f64));
        }
        let t = (o - self.pos).dot(n) / dn;
        if t <= 0.0 {
            return None;
        }
        let hit = self.pos + d * t;
        Some(((hit - o).dot(r) as f64, (hit - o).y as f64))
    }
}

fn fit(ed: &mut SplineEditor) {
    let (x0, x1, h0, h1) = edit::bounds(&ed.doc).unwrap_or((-3.0, 3.0, 0.0, 0.5));
    let w = ((x1 - x0) as f32).max(2.0);
    let c = ed.v3.len * 0.4;
    ed.v3.target = world(&ed.v3, (x0 + x1) * 0.5, (h0 + h1) * 0.5, c);
    ed.v3.dist = (w.max(ed.v3.len * 0.8) * 0.75 / (FOV * 0.5).tan()).max(4.0);
    ed.v3.fitted = true;
}

/// The places along the road the faces are cut at (a metre or so apart).
fn slices(cam: &Cam3) -> Vec<f32> {
    let n = (cam.len.round() as usize).clamp(6, 48);
    (0..=n).map(|k| cam.len * k as f32 / n as f32).collect()
}

/// A piece of a face to paint: its corners, their texture places, its texture and light.
struct Quad {
    depth: f32,
    pts: [Pos2; 4],
    uv: [Pos2; 4],
    tex: Option<egui::TextureId>,
    colour: Color32,
}

pub(crate) fn show(ed: &mut SplineEditor, ui: &mut egui::Ui, size: Vec2, roots: Option<&Roots>) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !ed.v3.fitted {
        fit(ed);
    }
    // turn with the right button (or Alt and the left), pan with the middle, zoom with the wheel
    let alt = ui.input(|i| i.modifiers.alt);
    if resp.dragged_by(egui::PointerButton::Secondary) || (alt && resp.dragged_by(egui::PointerButton::Primary)) {
        let d = resp.drag_delta();
        ed.v3.yaw += d.x * 0.008;
        ed.v3.pitch = (ed.v3.pitch + d.y * 0.008).clamp(-1.45, 1.45);
    }
    if resp.dragged_by(egui::PointerButton::Middle) {
        let e = Eye::new(&ed.v3, rect);
        let d = resp.drag_delta() * ed.v3.dist / e.focal;
        ed.v3.target += -e.r * d.x + e.u * d.y;
    }
    if resp.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let f = (-scroll * 0.0018).exp() / zoom;
        if (f - 1.0).abs() > 1e-4 {
            ed.v3.dist = (ed.v3.dist * f).clamp(1.0, 400.0);
        }
    }
    let eye = Eye::new(&ed.v3, rect);
    ed.last_eye = Some(eye.clone());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, pal().canvas);

    let hover = resp.hover_pos().filter(|_| ed.drag.is_none()).and_then(|at| pick(ed, &eye, at)).map(|h| h.0);
    if !(alt && ui.input(|i| i.pointer.primary_down())) {
        let e2 = eye.clone();
        let plane_at = move |s: f32| -> Box<dyn Plane> { Box::new(e2.at(s)) };
        let e3 = eye.clone();
        let pk = move |ed: &SplineEditor, at: Pos2| pick(ed, &e3, at);
        let e4 = eye.clone();
        let bx = move |ed: &SplineEditor, b: Rect| boxed(ed, &e4, b);
        view::interact(ed, ui, &resp, Which::Solid, &plane_at, &pk, &bx);
    }
    if resp.double_clicked() && let Some((it, _)) = resp.interact_pointer_pos().and_then(|at| pick(ed, &eye, at)) {
        ed.sel = edit::select_strips(&ed.doc, &Selection::from([it]));
        ed.mode = Mode::Faces;
    }
    if ui.input(|i| i.pointer.secondary_pressed()) && resp.hovered() && let Some(at) = resp.hover_pos() {
        let hit = pick(ed, &eye, at);
        let slice = hit.map(|h| h.1).unwrap_or(0.0);
        ed.menu_at = Some((hit.map(|h| h.0), eye.at(slice).ground(at).unwrap_or_default(), slice));
    }
    resp.context_menu(|ui| super::panel::context_menu(ed, ui));

    ground_grid(&p, ed, &eye);
    faces(ed, ui, &p, &eye, roots, hover);
    overlay_lines(ed, &p, &eye, hover);
    let front = eye.at(0.0);
    let base = edit::bounds(&ed.doc).map(|b| b.2).unwrap_or(0.0);
    view::ruler(&p, ed, &front, base, Vec2::ZERO);
    if !ed.sel.is_empty() && let Some(pv) = view::pivot(ed) {
        let gh = resp.hover_pos().filter(|_| ed.drag.is_none()).and_then(|at| view::gizmo_hit(&front, pv, ed.tool, at));
        view::gizmo_draw(&p, &front, pv, ed.tool, gh, ed.drag.as_ref().filter(|d| d.which == Which::Solid).map(|d| d.kind));
    }
    view::draw_box(&p, ed, Which::Solid);
    if let Some(t) = view::drag_text(ed).filter(|_| ed.drag.as_ref().is_some_and(|d| d.which == Which::Solid)) {
        p.text(rect.left_bottom() + Vec2::new(8.0, -6.0), Align2::LEFT_BOTTOM, t, FontId::monospace(11.0), pal().text_dim);
    }
    overlay(ed, ui, rect);
    if resp.hovered() {
        resp.on_hover_text_at_pointer(tr(
            "Click: pick (Shift: add, Ctrl: toggle). Drag what is picked: move it across the road; drag elsewhere: a box. Right drag (or Alt + drag): turn the view, middle drag: pan, wheel: zoom. Double-click: the whole strip",
            "Щелчок: выбрать (Shift: добавить, Ctrl: переключить). Тянуть выбранное: двигать поперёк дороги; тянуть по пустому: рамка. Правая кнопка (или Alt + тянуть): вращать вид, средняя: сдвиг, колесо: масштаб. Двойной щелчок: вся полоса",
        ));
    }
}

/// A faint grid on the ground the road stands on.
fn ground_grid(p: &egui::Painter, ed: &SplineEditor, eye: &Eye) {
    let (x0, x1, h0, _) = edit::bounds(&ed.doc).unwrap_or((-3.0, 3.0, 0.0, 0.5));
    let h = h0.min(0.0);
    let (a, b) = ((x0 - 4.0).floor() as i32, (x1 + 4.0).ceil() as i32);
    let col = pal().grid_major.gamma_multiply(0.8);
    let ss = slices(&ed.v3);
    for x in a..=b {
        let pts: Vec<Pos2> = ss.iter().filter_map(|s| eye.project(world(&ed.v3, x as f64, h, *s)).map(|q| q.0)).collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.0, col)));
    }
    for s in (0..=ed.v3.len.floor() as i32).step_by(2) {
        if let (Some(l), Some(r)) = (eye.project(world(&ed.v3, a as f64, h, s as f32)), eye.project(world(&ed.v3, b as f64, h, s as f32))) {
            p.line_segment([l.0, r.0], Stroke::new(1.0, col));
        }
    }
}

/// The faces, cut into small pieces and painted far to near.
fn faces(ed: &mut SplineEditor, ui: &egui::Ui, p: &egui::Painter, eye: &Eye, roots: Option<&Roots>, hover: Option<Item>) {
    let ctx = ui.ctx().clone();
    let season = ed.season;
    let texs: Vec<Option<egui::TextureId>> = (0..ed.doc.textures.len())
        .map(|i| {
            let path = ed.files.picture(&ed.doc.textures[i].file, ed.path.as_deref(), roots, season);
            path.and_then(|path| ed.pics.get(&ctx, &path))
        })
        .collect();
    let doc = &ed.doc;
    let cam = &ed.v3;
    let picked = edit::faces(doc, &ed.sel);
    let ss = slices(cam);
    let light = Vec3::new(0.35, 0.9, -0.3).normalize();
    let mut quads: Vec<Quad> = Vec::new();
    for (pi, pr) in doc.profiles.iter().enumerate() {
        let t = doc.textures.get(pr.tex);
        let tex = texs.get(pr.tex).copied().flatten();
        let by_len = t.is_some_and(|t| t.by_length);
        for i in 0..pr.pts.len().saturating_sub(1) {
            let (a, b) = (pr.pts[i], pr.pts[i + 1]);
            let across = (((b.x - a.x).powi(2) + (b.h - a.h).powi(2)).sqrt() / 1.5).ceil().max(1.0) as usize;
            let sel = picked.contains(&(pi, i));
            let lit = hover == Some(Item::Face(pi, i));
            for w in ss.windows(2) {
                let (s0, s1) = (w[0], w[1]);
                for k in 0..across {
                    let (t0, t1) = (k as f64 / across as f64, (k + 1) as f64 / across as f64);
                    let lerp = |t: f64| (a.x + (b.x - a.x) * t, a.h + (b.h - a.h) * t, a.u + (b.u - a.u) * t, a.v + (b.v - a.v) * t);
                    let (q0, q1) = (lerp(t0), lerp(t1));
                    let ws = [world(cam, q0.0, q0.1, s0), world(cam, q1.0, q1.1, s0), world(cam, q1.0, q1.1, s1), world(cam, q0.0, q0.1, s1)];
                    let mut pts = [Pos2::ZERO; 4];
                    let mut depth = 0.0;
                    let mut ok = true;
                    for (j, wp) in ws.iter().enumerate() {
                        match eye.project(*wp) {
                            Some((sp, z)) => {
                                pts[j] = sp;
                                depth += z * 0.25;
                            }
                            None => ok = false,
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let v = |s: f32, vv: f64| if by_len { s / cam.len * vv as f32 } else { s * vv as f32 };
                    let uv = [Pos2::new(q0.2 as f32, v(s0, q0.3)), Pos2::new(q1.2 as f32, v(s0, q1.3)), Pos2::new(q1.2 as f32, v(s1, q1.3)), Pos2::new(q0.2 as f32, v(s1, q0.3))];
                    // the face's front: its points left to right face up
                    let (_, _, fwd) = frame(cam, (s0 + s1) * 0.5);
                    let n = fwd.cross(ws[1] - ws[0]).normalize_or(Vec3::Y);
                    let centre = (ws[0] + ws[2]) * 0.5;
                    let front = n.dot(eye.pos - centre) > 0.0;
                    let shade = (0.5 + 0.5 * n.dot(light).abs()) * if front { 1.0 } else { 0.5 };
                    let base = if tex.is_some() { Color32::WHITE } else { super::view2d::tex_colour(pr.tex) };
                    let mut c = scale(base, shade);
                    if sel {
                        c = Color32::from_rgb(255, (c.g() as f32 * 0.45) as u8, (c.b() as f32 * 0.45) as u8);
                    } else if lit {
                        c = scale(c, 1.2);
                    }
                    quads.push(Quad { depth, pts, uv, tex, colour: c });
                }
            }
        }
    }
    quads.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    // (pieces of one texture in a row go as one mesh)
    let mut mesh: Option<egui::epaint::Mesh> = None;
    for q in quads {
        let tid = q.tex.unwrap_or_default();
        if mesh.as_ref().is_some_and(|m| m.texture_id != tid) {
            p.add(egui::Shape::mesh(mesh.take().unwrap()));
        }
        let m = mesh.get_or_insert_with(|| egui::epaint::Mesh::with_texture(tid));
        let base = m.vertices.len() as u32;
        for (pt, uv) in q.pts.iter().zip(q.uv) {
            m.vertices.push(egui::epaint::Vertex { pos: *pt, uv: if q.tex.is_some() { uv } else { egui::epaint::WHITE_UV }, color: q.colour });
        }
        m.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    if let Some(m) = mesh {
        p.add(egui::Shape::mesh(m));
    }
}

fn scale(c: Color32, f: f32) -> Color32 {
    let m = |v: u8| (v as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(m(c.r()), m(c.g()), m(c.b()), c.a())
}

/// A line along the road at a place of the cross-section.
fn along(eye: &Eye, x: f64, h: f64) -> Vec<Pos2> {
    slices(&eye.cam).iter().filter_map(|s| eye.project(world(&eye.cam, x, h, *s)).map(|q| q.0)).collect()
}

/// The edges along the road, the outline of the picked faces, the lanes.
fn overlay_lines(ed: &SplineEditor, p: &egui::Painter, eye: &Eye, hover: Option<Item>) {
    let doc = &ed.doc;
    let picked_faces = edit::faces(doc, &ed.sel);
    let hs = edit::handles(doc, &ed.sel, false);
    // every corner's edge, thin; picked ones red
    for (pi, i, q) in edit::all_points(doc) {
        let picked = hs.contains(&edit::Handle::Pt(pi, i)) && ed.mode == Mode::Verts;
        let lit = hover == Some(Item::Vert(pi, i));
        let (w, c) = if picked {
            (3.0, view::PICKED)
        } else if lit {
            (2.5, Color32::WHITE)
        } else if ed.mode == Mode::Verts {
            (1.0, Color32::from_black_alpha(140))
        } else {
            (1.0, Color32::from_black_alpha(70))
        };
        p.add(egui::Shape::line(along(eye, q.x, q.h), Stroke::new(w, c)));
    }
    // the picked faces' outline
    let len = ed.v3.len;
    for (pi, i) in &picked_faces {
        let (a, b) = (doc.profiles[*pi].pts[*i], doc.profiles[*pi].pts[*i + 1]);
        let stroke = Stroke::new(2.0, view::PICKED);
        p.add(egui::Shape::line(along(eye, a.x, a.h), stroke));
        p.add(egui::Shape::line(along(eye, b.x, b.h), stroke));
        for s in [0.0, len] {
            if let (Some(l), Some(r)) = (eye.project(world(&eye.cam, a.x, a.h, s)), eye.project(world(&eye.cam, b.x, b.h, s))) {
                p.line_segment([l.0, r.0], stroke);
            }
        }
    }
    // lanes: a line along the road with chevrons its way
    if ed.show_paths {
        for (k, l) in doc.paths.iter().enumerate() {
            let picked = ed.sel.contains(&Item::Path(k));
            let col = if picked { view::PICKED } else if hover == Some(Item::Path(k)) { Color32::WHITE } else { view::path_colour(l.kind) };
            let h = l.h + 0.03;
            p.add(egui::Shape::line(along(eye, l.x, h), Stroke::new(if picked { 3.0 } else { 2.0 }, col)));
            let mut s = 1.5;
            while s < len - 0.5 {
                let ways: &[f32] = match l.dir {
                    0 => &[1.0],
                    1 => &[-1.0],
                    _ => &[1.0, -1.0],
                };
                for w in ways {
                    let tip = world(&eye.cam, l.x, h, s + 0.35 * w);
                    let left = world(&eye.cam, l.x - 0.35, h, s - 0.25 * w);
                    let right = world(&eye.cam, l.x + 0.35, h, s - 0.25 * w);
                    if let (Some(t), Some(a), Some(b)) = (eye.project(tip), eye.project(left), eye.project(right)) {
                        p.line_segment([a.0, t.0], Stroke::new(2.0, col));
                        p.line_segment([b.0, t.0], Stroke::new(2.0, col));
                    }
                }
                s += 3.0;
            }
        }
    }
    // height profiles at the front
    if ed.show_heights {
        for (k, hp) in doc.heights.iter().enumerate() {
            let picked = ed.sel.contains(&Item::Height(k));
            if let (Some(a), Some(b)) = (eye.project(world(&eye.cam, hp.x0, hp.h0, 0.0)), eye.project(world(&eye.cam, hp.x1, hp.h1, 0.0))) {
                view::dashed(p, a.0, b.0, Stroke::new(if picked { 3.0 } else { 1.5 }, if picked { view::PICKED } else { view::HEIGHT }));
            }
        }
    }
}

fn poly_contains(pts: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// What is under a point: (the item, how far along the road).
pub(crate) fn pick(ed: &SplineEditor, eye: &Eye, at: Pos2) -> Option<(Item, f32)> {
    let doc = &ed.doc;
    let ss = slices(&ed.v3);
    let line_hit = |x: f64, h: f64| -> Option<(f32, f32)> {
        let mut best: Option<(f32, f32)> = None;
        for w in ss.windows(2) {
            let (Some(a), Some(b)) = (eye.project(world(&eye.cam, x, h, w[0])), eye.project(world(&eye.cam, x, h, w[1]))) else { continue };
            let d = super::view2d::seg_dist(at, a.0, b.0);
            if best.is_none_or(|bb| d < bb.0) {
                best = Some((d, (w[0] + w[1]) * 0.5));
            }
        }
        best
    };
    let corner = || {
        edit::all_points(doc)
            .filter_map(|(p, i, q)| line_hit(q.x, q.h).map(|(d, s)| (d, p, i, s)))
            .filter(|c| c.0 < 7.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p, i, s)| (Item::Vert(p, i), s))
    };
    let lane = |tol: f32| {
        if !ed.show_paths {
            return None;
        }
        doc.paths.iter().enumerate().filter_map(|(k, l)| line_hit(l.x, l.h + 0.03).map(|(d, s)| (d, k, s))).filter(|c| c.0 < tol).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k, s)| (Item::Path(k), s))
    };
    let face = || {
        let mut best: Option<(f32, Item, f32)> = None;
        for (pi, pr) in doc.profiles.iter().enumerate() {
            for i in 0..pr.pts.len().saturating_sub(1) {
                let (a, b) = (pr.pts[i], pr.pts[i + 1]);
                for w in ss.windows(2) {
                    let ws = [world(&eye.cam, a.x, a.h, w[0]), world(&eye.cam, b.x, b.h, w[0]), world(&eye.cam, b.x, b.h, w[1]), world(&eye.cam, a.x, a.h, w[1])];
                    let pr: Option<Vec<(Pos2, f32)>> = ws.iter().map(|q| eye.project(*q)).collect();
                    let Some(pr) = pr else { continue };
                    let pts: Vec<Pos2> = pr.iter().map(|q| q.0).collect();
                    if poly_contains(&pts, at) {
                        let depth = pr.iter().map(|q| q.1).sum::<f32>() * 0.25;
                        if best.is_none_or(|b| depth < b.0) {
                            best = Some((depth, Item::Face(pi, i), (w[0] + w[1]) * 0.5));
                        }
                    }
                }
            }
        }
        best.map(|b| (b.1, b.2))
    };
    match ed.mode {
        Mode::Verts => corner().or_else(|| lane(6.0)).or_else(face),
        Mode::Faces => lane(4.0).or_else(face),
    }
}

/// What lies in a box: corners and lanes by their front end, faces by their front edge or
/// their middle.
pub(crate) fn boxed(ed: &SplineEditor, eye: &Eye, r: Rect) -> Selection {
    let doc = &ed.doc;
    let mid = ed.v3.len * 0.5;
    let inside = |x: f64, h: f64, s: f32| eye.project(world(&eye.cam, x, h, s)).is_some_and(|q| r.contains(q.0));
    let mut sel = Selection::new();
    for (pi, pr) in doc.profiles.iter().enumerate() {
        for (i, q) in pr.pts.iter().enumerate() {
            match ed.mode {
                Mode::Verts if inside(q.x, q.h, 0.0) || inside(q.x, q.h, mid) => {
                    sel.insert(Item::Vert(pi, i));
                }
                Mode::Faces if i + 1 < pr.pts.len() => {
                    let b = pr.pts[i + 1];
                    if (inside(q.x, q.h, 0.0) && inside(b.x, b.h, 0.0)) || inside((q.x + b.x) * 0.5, (q.h + b.h) * 0.5, mid) {
                        sel.insert(Item::Face(pi, i));
                    }
                }
                _ => {}
            }
        }
    }
    if ed.show_paths {
        for (k, l) in doc.paths.iter().enumerate() {
            if inside(l.x, l.h, 0.0) || inside(l.x, l.h, mid) {
                sel.insert(Item::Path(k));
            }
        }
    }
    sel
}

/// The buttons over the 3D view: the tools, the season, the stretch's length and bend.
fn overlay(ed: &mut SplineEditor, ui: &mut egui::Ui, rect: Rect) {
    let mut top = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.left_top() + Vec2::new(6.0, 4.0), Vec2::new(rect.width() - 12.0, 24.0))));
    super::view2d::tools(ed, &mut top, Which::Solid);
    let mut bottom = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.left_bottom() + Vec2::new(6.0, -26.0), Vec2::new(rect.width() - 12.0, 22.0))));
    bottom.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        egui::ComboBox::from_id_salt("spline_season")
            .selected_text(RichText::new(ed.season.label()).small())
            .width(84.0)
            .show_ui(ui, |ui| {
                for s in [Season::Summer, Season::Winter, Season::Snow, Season::Snowfall] {
                    ui.selectable_value(&mut ed.season, s, s.label());
                }
            })
            .response
            .on_hover_text(tr("Which pictures of the textures to show: OMSI takes a season's from the Winter, WinterSnow and WinterSnowfall folders beside them", "Какие картинки текстур показывать: OMSI берёт картинки сезона из папок Winter, WinterSnow и WinterSnowfall рядом с ними"));
        ui.label(RichText::new(tr("Length", "Длина")).small());
        let r = ui.add(egui::DragValue::new(&mut ed.v3.len).range(2.0..=200.0).speed(0.2).suffix(" m").max_decimals(1));
        r.on_hover_text(tr("How long a stretch of the road the view shows (only the view)", "Какой длины участок дороги показан (только вид)"));
        ui.label(RichText::new(tr("Radius", "Радиус")).small());
        let r = ui.add(egui::DragValue::new(&mut ed.v3.radius).range(-2000.0..=2000.0).speed(0.5).suffix(" m").max_decimals(1));
        r.on_hover_text(tr("Bend the stretch to this radius to see the cross-section in a curve: positive to the right, 0 straight (only the view)", "Изогнуть участок с этим радиусом, чтобы увидеть сечение в повороте: положительный вправо, 0 прямо (только вид)"));
        if ui.small_button(tr("Front", "Спереди")).on_hover_text(tr("Look along the road from its start", "Смотреть вдоль дороги с её начала")).clicked() {
            ed.v3.yaw = 0.0;
            ed.v3.pitch = 0.12;
        }
    });
}
