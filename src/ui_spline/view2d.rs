//! The cross-section seen from the front, as drawn on paper: corners as squares, faces as
//! lines between them, lanes and height profiles, a grid and the ruler of the widths.

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use super::view::{self, Plane, Which};
use super::{Mode, SplineEditor, Tool};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::sli::edit::{self, Item, Selection};
use crate::theme::pal;

/// Where the 2D view looks: the place at its middle and how many pixels a metre takes.
#[derive(Clone)]
pub(crate) struct Cam2 {
    pub centre: (f64, f64),
    pub ppm: f32,
    pub fitted: bool,
}

impl Default for Cam2 {
    fn default() -> Self {
        Cam2 { centre: (0.0, 0.0), ppm: 40.0, fitted: false }
    }
}

#[derive(Clone)]
pub(crate) struct Flat {
    cam: Cam2,
    rect: Rect,
}

impl Flat {
    #[cfg(test)]
    pub fn rect_dbg(&self) -> Rect {
        self.rect
    }
}

impl Plane for Flat {
    fn screen(&self, x: f64, h: f64) -> Option<Pos2> {
        let c = self.rect.center();
        Some(Pos2::new(c.x + ((x - self.cam.centre.0) as f32) * self.cam.ppm, c.y - ((h - self.cam.centre.1) as f32) * self.cam.ppm))
    }
    fn ground(&self, p: Pos2) -> Option<(f64, f64)> {
        let c = self.rect.center();
        Some((self.cam.centre.0 + ((p.x - c.x) / self.cam.ppm) as f64, self.cam.centre.1 - ((p.y - c.y) / self.cam.ppm) as f64))
    }
}

/// The colour a texture's faces are drawn in, so that faces of one texture look alike.
pub(crate) fn tex_colour(i: usize) -> Color32 {
    const C: [Color32; 8] = [
        Color32::from_rgb(235, 235, 235),
        Color32::from_rgb(150, 200, 255),
        Color32::from_rgb(170, 230, 150),
        Color32::from_rgb(255, 190, 120),
        Color32::from_rgb(220, 160, 240),
        Color32::from_rgb(120, 225, 215),
        Color32::from_rgb(240, 150, 160),
        Color32::from_rgb(210, 200, 130),
    ];
    C[i % C.len()]
}

fn fit(ed: &mut SplineEditor, rect: Rect) {
    let (x0, x1, h0, h1) = edit::bounds(&ed.doc).unwrap_or((-3.0, 3.0, 0.0, 0.5));
    let (w, h) = ((x1 - x0).max(2.0), (h1 - h0).max(1.0));
    ed.v2.ppm = ((rect.width() - 60.0) / w as f32).min((rect.height() - 110.0) / h as f32).clamp(4.0, 900.0);
    // (the ruler and its labels below the section)
    ed.v2.centre = ((x0 + x1) * 0.5, (h0 + h1) * 0.5 - 30.0 / ed.v2.ppm as f64);
    ed.v2.fitted = true;
}

/// A grid step that keeps the lines at least `min` pixels apart.
fn grid_step(ppm: f32, min: f32) -> f64 {
    for s in [0.01, 0.02, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0] {
        if s as f32 * ppm >= min {
            return s;
        }
    }
    100.0
}

pub(crate) fn show(ed: &mut SplineEditor, ui: &mut egui::Ui, size: Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !ed.v2.fitted {
        fit(ed, rect);
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, pal().canvas);
    // pan with the right or middle button, zoom at the pointer with the wheel
    if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
        let d = resp.drag_delta();
        ed.v2.centre.0 -= (d.x / ed.v2.ppm) as f64;
        ed.v2.centre.1 += (d.y / ed.v2.ppm) as f64;
    }
    if resp.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let f = (scroll * 0.0018).exp() * zoom;
        if (f - 1.0).abs() > 1e-4 && let Some(at) = resp.hover_pos() {
            let plane = Flat { cam: ed.v2.clone(), rect };
            let before = plane.ground(at).unwrap();
            ed.v2.ppm = (ed.v2.ppm * f).clamp(4.0, 2000.0);
            let plane = Flat { cam: ed.v2.clone(), rect };
            let after = plane.ground(at).unwrap();
            ed.v2.centre.0 += before.0 - after.0;
            ed.v2.centre.1 += before.1 - after.1;
        }
    }
    let plane = Flat { cam: ed.v2.clone(), rect };
    ed.last_flat = Some(plane.clone());
    grid(&p, &plane, rect);

    // what the pointer is over, and the press, the drag, the letting go
    let hover = resp.hover_pos().filter(|_| ed.drag.is_none()).and_then(|at| pick(ed, &plane, at));
    {
        let r = rect;
        let cam = ed.v2.clone();
        let plane_at = move |_: f32| -> Box<dyn Plane> { Box::new(Flat { cam: cam.clone(), rect: r }) };
        let pk = |ed: &SplineEditor, at: Pos2| pick(ed, &Flat { cam: ed.v2.clone(), rect: r }, at).map(|i| (i, 0.0));
        let bx = |ed: &SplineEditor, b: Rect| boxed(ed, &Flat { cam: ed.v2.clone(), rect: r }, b);
        view::interact(ed, ui, &resp, Which::Flat, &plane_at, &pk, &bx);
    }
    if resp.double_clicked() && let Some(it) = resp.interact_pointer_pos().and_then(|at| pick(ed, &plane, at)) {
        ed.sel = edit::select_strips(&ed.doc, &Selection::from([it]));
        ed.mode = Mode::Faces;
    }
    if ui.input(|i| i.pointer.secondary_pressed()) && resp.hovered() && let Some(at) = resp.hover_pos() {
        ed.menu_at = Some((pick(ed, &plane, at), plane.ground(at).unwrap_or_default(), 0.0));
    }
    resp.context_menu(|ui| super::panel::context_menu(ed, ui));

    draw(ed, &p, &plane, hover);
    if !ed.sel.is_empty() && let Some(pv) = view::pivot(ed) {
        let gh = resp.hover_pos().filter(|_| ed.drag.is_none()).and_then(|at| view::gizmo_hit(&plane, pv, ed.tool, at));
        view::gizmo_draw(&p, &plane, pv, ed.tool, gh, ed.drag.as_ref().filter(|d| d.which == Which::Flat).map(|d| d.kind));
    }
    view::draw_box(&p, ed, Which::Flat);
    overlay(ed, ui, rect);
    // the pointer's place and what the drag does
    let line = view::drag_text(ed).or_else(|| resp.hover_pos().and_then(|at| plane.ground(at)).map(|(x, h)| format!("x {x:.3} m   h {h:.3} m")));
    if let Some(t) = line {
        p.text(rect.left_bottom() + Vec2::new(8.0, -6.0), Align2::LEFT_BOTTOM, t, FontId::monospace(11.0), pal().text_dim);
    }
    if resp.hovered() {
        resp.on_hover_text_at_pointer(tr(
            "Click: pick (Shift: add, Ctrl: toggle). Drag what is picked: move it; drag elsewhere: a box. Right or middle drag: pan, wheel: zoom. Double-click: the whole strip. Right-click: more",
            "Щелчок: выбрать (Shift: добавить, Ctrl: переключить). Тянуть выбранное: двигать; тянуть по пустому: рамка. Правая или средняя кнопка: сдвиг вида, колесо: масштаб. Двойной щелчок: вся полоса. Правый щелчок: ещё",
        ));
    }
}

fn grid(p: &egui::Painter, plane: &Flat, rect: Rect) {
    let ppm = plane.cam.ppm;
    let minor = grid_step(ppm, 12.0);
    let major = grid_step(ppm, 70.0);
    let (Some(a), Some(b)) = (plane.ground(rect.left_top()), plane.ground(rect.right_bottom())) else { return };
    for (step, col) in [(minor, pal().grid), (major, pal().grid_major)] {
        let mut x = (a.0 / step).floor() * step;
        while x <= b.0 {
            let sx = plane.screen(x, 0.0).unwrap().x;
            p.line_segment([Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())], Stroke::new(1.0, col));
            x += step;
        }
        let mut h = (b.1 / step).floor() * step;
        while h <= a.1 {
            let sy = plane.screen(0.0, h).unwrap().y;
            p.line_segment([Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)], Stroke::new(1.0, col));
            h += step;
        }
    }
    // the spline's line (x 0) and its height (h 0)
    let o = plane.screen(0.0, 0.0).unwrap();
    let axis = pal().text_dim.gamma_multiply(0.6);
    p.line_segment([Pos2::new(o.x, rect.top()), Pos2::new(o.x, rect.bottom())], Stroke::new(1.0, axis));
    p.line_segment([Pos2::new(rect.left(), o.y), Pos2::new(rect.right(), o.y)], Stroke::new(1.0, axis));
    // the major lines' numbers along the top and the left
    let font = FontId::monospace(10.0);
    let mut x = (a.0 / major).ceil() * major;
    while x <= b.0 {
        let sx = plane.screen(x, 0.0).unwrap().x;
        p.text(Pos2::new(sx + 2.0, rect.top() + 30.0), Align2::LEFT_TOP, view::trim(x), font.clone(), pal().text_dim);
        x += major;
    }
    let mut h = (b.1 / major).ceil() * major;
    while h <= a.1 {
        let sy = plane.screen(0.0, h).unwrap().y;
        p.text(Pos2::new(rect.left() + 3.0, sy - 1.0), Align2::LEFT_BOTTOM, view::trim(h), font.clone(), pal().text_dim);
        h += major;
    }
}

/// Whether a corner is picked: itself, or (moving together) another strip's point there.
fn corner_picked(ed: &SplineEditor, p: usize, i: usize) -> bool {
    ed.sel.contains(&Item::Vert(p, i)) || (ed.join && edit::joined(&ed.doc, p, i).iter().any(|(q, j)| ed.sel.contains(&Item::Vert(*q, *j))))
}

fn draw(ed: &SplineEditor, p: &egui::Painter, plane: &Flat, hover: Option<Item>) {
    let doc = &ed.doc;
    let faces = edit::faces(doc, &ed.sel);
    // height profiles: where vehicles stand
    if ed.show_heights {
        for (k, hp) in doc.heights.iter().enumerate() {
            let (Some(a), Some(b)) = (plane.screen(hp.x0, hp.h0), plane.screen(hp.x1, hp.h1)) else { continue };
            let picked = ed.sel.contains(&Item::Height(k));
            let col = if picked { view::PICKED } else if hover == Some(Item::Height(k)) { Color32::WHITE } else { view::HEIGHT };
            let off = Vec2::new(0.0, 5.0);
            view::dashed(p, a + off, b + off, Stroke::new(if picked { 3.0 } else { 1.5 }, col));
            for e in [a, b] {
                p.line_segment([e + off - Vec2::new(0.0, 4.0), e + off + Vec2::new(0.0, 4.0)], Stroke::new(1.5, col));
            }
        }
    }
    // faces, with a tick on the side they are seen from
    for (pi, pr) in doc.profiles.iter().enumerate() {
        for i in 0..pr.pts.len().saturating_sub(1) {
            let (q0, q1) = (pr.pts[i], pr.pts[i + 1]);
            let (Some(a), Some(b)) = (plane.screen(q0.x, q0.h), plane.screen(q1.x, q1.h)) else { continue };
            let picked = faces.contains(&(pi, i));
            let hovered = hover == Some(Item::Face(pi, i));
            let col = if picked { view::PICKED } else { tex_colour(pr.tex) };
            p.line_segment([a, b], Stroke::new(if picked || hovered { 4.0 } else { 2.5 }, if hovered && !picked { Color32::WHITE } else { col }));
            let d = b - a;
            if d.length() > 14.0 {
                let n = Vec2::new(d.y, -d.x).normalized();
                let m = a + d * 0.5;
                p.line_segment([m, m + n * 6.0], Stroke::new(1.0, col.gamma_multiply(0.7)));
            }
        }
    }
    // the ruler of the widths below everything
    let base = edit::bounds(doc).map(|b| b.2).unwrap_or(0.0);
    view::ruler(p, ed, plane, base, Vec2::new(0.0, 26.0));
    // lanes: the lane's width as a bar, its way as an arrow
    if ed.show_paths {
        for (k, l) in doc.paths.iter().enumerate() {
            let (Some(a), Some(b), Some(c)) = (plane.screen(l.x - l.width * 0.5, l.h), plane.screen(l.x + l.width * 0.5, l.h), plane.screen(l.x, l.h)) else { continue };
            let picked = ed.sel.contains(&Item::Path(k));
            let col = if picked { view::PICKED } else if hover == Some(Item::Path(k)) { Color32::WHITE } else { view::path_colour(l.kind) };
            let up = Vec2::new(0.0, -10.0);
            p.line_segment([a + up, b + up], Stroke::new(2.0, col.gamma_multiply(0.8)));
            for e in [a, b] {
                p.line_segment([e + up - Vec2::new(0.0, 3.0), e + up + Vec2::new(0.0, 3.0)], Stroke::new(2.0, col.gamma_multiply(0.8)));
            }
            p.circle_filled(c + up, 8.0, col);
            let arrow = match l.dir {
                0 => "↑",
                1 => "↓",
                _ => "↕",
            };
            p.text(c + up, Align2::CENTER_CENTER, arrow, FontId::proportional(12.0), Color32::BLACK);
            p.text(c + up + Vec2::new(10.0, -2.0), Align2::LEFT_BOTTOM, format!("#{k}"), FontId::monospace(10.0), col);
        }
    }
    // corners last, on top
    let big = ed.mode == Mode::Verts;
    for (pi, i, q) in edit::all_points(doc) {
        let Some(c) = plane.screen(q.x, q.h) else { continue };
        let picked = corner_picked(ed, pi, i) || faces.iter().any(|(fp, fi)| *fp == pi && (*fi == i || fi + 1 == i));
        let hovered = hover == Some(Item::Vert(pi, i));
        let s = if big { 9.0 } else { 6.0 };
        let col = if picked { view::PICKED } else if hovered { Color32::WHITE } else { view::CORNER };
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(s)), 1.0, col);
        p.rect_stroke(Rect::from_center_size(c, Vec2::splat(s)), 1.0, Stroke::new(1.0, Color32::BLACK.gamma_multiply(0.6)), egui::StrokeKind::Outside);
    }
}

/// What is under a point of the view: corners first when corners are picked, faces first
/// when faces are; lanes and height profiles either way.
pub(crate) fn pick(ed: &SplineEditor, plane: &Flat, at: Pos2) -> Option<Item> {
    let doc = &ed.doc;
    let near_corner = edit::all_points(doc)
        .filter_map(|(p, i, q)| plane.screen(q.x, q.h).map(|s| ((s - at).length(), p, i)))
        .filter(|(d, _, _)| *d < 8.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p, i)| Item::Vert(p, i));
    let near_face = doc
        .profiles
        .iter()
        .enumerate()
        .flat_map(|(p, pr)| pr.pts.windows(2).enumerate().map(move |(i, w)| (p, i, w[0], w[1])))
        .filter_map(|(p, i, a, b)| Some((seg_dist(at, plane.screen(a.x, a.h)?, plane.screen(b.x, b.h)?), p, i)))
        .filter(|(d, _, _)| *d < 6.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p, i)| Item::Face(p, i));
    let near_path = ed.show_paths.then(|| {
        doc.paths.iter().enumerate().filter_map(|(k, l)| {
            let c = plane.screen(l.x, l.h)? + Vec2::new(0.0, -10.0);
            let (a, b) = (plane.screen(l.x - l.width * 0.5, l.h)? + Vec2::new(0.0, -10.0), plane.screen(l.x + l.width * 0.5, l.h)? + Vec2::new(0.0, -10.0));
            let d = (c - at).length().min(seg_dist(at, a, b) + 3.0);
            (d < 9.0).then_some((d, k))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| Item::Path(k))
    }).flatten();
    let near_height = ed.show_heights.then(|| {
        doc.heights.iter().enumerate().filter_map(|(k, h)| {
            let off = Vec2::new(0.0, 5.0);
            let d = seg_dist(at, plane.screen(h.x0, h.h0)? + off, plane.screen(h.x1, h.h1)? + off);
            (d < 5.0).then_some((d, k))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| Item::Height(k))
    }).flatten();
    match ed.mode {
        Mode::Verts => near_corner.or(near_path).or(near_face).or(near_height),
        Mode::Faces => near_path.or(near_face).or(near_height),
    }
}

/// What lies inside a box drawn on the view.
pub(crate) fn boxed(ed: &SplineEditor, plane: &Flat, r: Rect) -> Selection {
    let doc = &ed.doc;
    let mut sel = Selection::new();
    let inside = |x: f64, h: f64| plane.screen(x, h).is_some_and(|s| r.contains(s));
    for (p, pr) in doc.profiles.iter().enumerate() {
        for (i, q) in pr.pts.iter().enumerate() {
            match ed.mode {
                Mode::Verts if inside(q.x, q.h) => {
                    sel.insert(Item::Vert(p, i));
                }
                Mode::Faces if i + 1 < pr.pts.len() && inside(q.x, q.h) && inside(pr.pts[i + 1].x, pr.pts[i + 1].h) => {
                    sel.insert(Item::Face(p, i));
                }
                _ => {}
            }
        }
    }
    if ed.show_paths {
        for (k, l) in doc.paths.iter().enumerate() {
            if inside(l.x, l.h) {
                sel.insert(Item::Path(k));
            }
        }
    }
    sel
}

pub(crate) fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

/// The buttons over the view: what a click picks, what the handles do, the whole section.
fn overlay(ed: &mut SplineEditor, ui: &mut egui::Ui, rect: Rect) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.left_top() + Vec2::new(6.0, 4.0), Vec2::new(rect.width() - 12.0, 24.0))));
    tools(ed, &mut child, Which::Flat);
}

/// The mode, handle and view buttons both views carry.
pub(crate) fn tools(ed: &mut SplineEditor, ui: &mut egui::Ui, which: Which) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let r = ui.selectable_label(ed.mode == Mode::Verts, RichText::new(tr("Corners", "Вершины")).small());
        if r.on_hover_text(tr("Pick corners of the cross-section (1). In 3D a corner is the edge it draws along the road", "Выбирать вершины сечения (1). В 3D вершина — это ребро вдоль дороги")).clicked() {
            ed.set_mode(Mode::Verts);
        }
        let r = ui.selectable_label(ed.mode == Mode::Faces, RichText::new(tr("Faces", "Грани")).small());
        if r.on_hover_text(tr("Pick faces: the strip between two corners along the road (2)", "Выбирать грани: полосу между двумя вершинами вдоль дороги (2)")).clicked() {
            ed.set_mode(Mode::Faces);
        }
        ui.add_space(6.0);
        for (t, icon, hint) in [
            (Tool::Move, Icon::Move, tr("Move handles (W): drag an arrow to move along it, the circle to move freely", "Ручки перемещения (W): стрелка двигает вдоль себя, круг — свободно")),
            (Tool::Rotate, Icon::Rotate, tr("Turn handle (E): drag the ring to turn the selection about its middle (in 5° steps while snapping)", "Ручка поворота (E): тяните кольцо, чтобы повернуть выделение вокруг его середины (шагами по 5° при привязке)")),
            (Tool::Scale, Icon::Scale, tr("Scale handles (R): drag a square to stretch along that axis, the circle for both", "Ручки масштаба (R): квадрат растягивает вдоль оси, круг — по обеим")),
        ] {
            if ui.selectable_label(ed.tool == t, icon.text(15.0)).on_hover_text(hint).clicked() {
                ed.tool = t;
            }
        }
        ui.add_space(6.0);
        if icons::small(ui, Icon::Fit, tr("Show the whole cross-section (F)", "Показать всё сечение (F)")).clicked() {
            match which {
                Which::Flat => ed.v2.fitted = false,
                Which::Solid => ed.v3.fitted = false,
            }
        }
    });
}
