//! The junction in 3D, as it will stand: its surfaces lit from above, its ways through and
//! footways over them. Turned with the right button, panned with the middle, zoomed with the
//! wheel; a click picks as in the plan.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use glam::{DVec2, DVec3};

use super::ComplexJunctions;
use crate::cjunction::geom::Plan;
use crate::cjunction::mesh::Tri;
use crate::cjunction::paths::PathRec;
use crate::i18n::tr;
use crate::theme::pal;

/// The camera, turning round a point of the junction (x east, y north, z up).
#[derive(Clone)]
pub(crate) struct Cam3 {
    pub yaw: f64,
    pub pitch: f64,
    pub dist: f64,
    pub target: DVec3,
    pub fitted: bool,
}

impl Default for Cam3 {
    fn default() -> Self {
        Cam3 { yaw: 0.5, pitch: 0.75, dist: 80.0, target: DVec3::ZERO, fitted: false }
    }
}

const FOV: f64 = 0.85;

struct Eye {
    rect: Rect,
    pos: DVec3,
    f: DVec3,
    r: DVec3,
    u: DVec3,
    focal: f64,
}

impl Eye {
    fn new(cam: &Cam3, rect: Rect) -> Eye {
        let (cp, sp) = (cam.pitch.cos(), cam.pitch.sin());
        // (yaw 0 looks north)
        let pos = cam.target + cam.dist * DVec3::new(-cp * cam.yaw.sin(), -cp * cam.yaw.cos(), sp);
        let f = (cam.target - pos).normalize_or(DVec3::Y);
        let r = f.cross(DVec3::Z).normalize_or(DVec3::X);
        let u = r.cross(f);
        Eye { rect, pos, f, r, u, focal: rect.height() as f64 * 0.5 / (FOV * 0.5).tan() }
    }

    fn project(&self, w: DVec3) -> Option<(Pos2, f64)> {
        let rel = w - self.pos;
        let z = rel.dot(self.f);
        if z < 0.1 {
            return None;
        }
        let c = self.rect.center();
        Some((Pos2::new(c.x + (rel.dot(self.r) * self.focal / z) as f32, c.y - (rel.dot(self.u) * self.focal / z) as f32), z))
    }
}

fn fit(cj: &mut ComplexJunctions, plan: &Plan) {
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = DVec2::splat(f64::NEG_INFINITY);
    for c in &plan.corners {
        for p in c.outer.iter().chain(c.kerb.iter()) {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    if !lo.is_finite() {
        lo = DVec2::splat(-30.0);
        hi = DVec2::splat(30.0);
    }
    let size = (hi - lo).length().max(20.0);
    cj.v3.target = ((lo + hi) / 2.0).extend(0.0);
    cj.v3.dist = size * 0.62 / (FOV * 0.5).tan();
    cj.v3.fitted = true;
}

pub(crate) fn show(cj: &mut ComplexJunctions, ui: &mut egui::Ui, size: Vec2, plan: &Plan, tris: &[Tri], paths: &[PathRec]) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !cj.v3.fitted {
        fit(cj, plan);
    }
    let alt = ui.input(|i| i.modifiers.alt);
    if resp.dragged_by(egui::PointerButton::Secondary) || (alt && resp.dragged_by(egui::PointerButton::Primary)) || (!alt && resp.dragged_by(egui::PointerButton::Primary)) {
        let d = resp.drag_delta();
        cj.v3.yaw += d.x as f64 * 0.008;
        cj.v3.pitch = (cj.v3.pitch + d.y as f64 * 0.008).clamp(0.05, 1.55);
    }
    if resp.dragged_by(egui::PointerButton::Middle) {
        let e = Eye::new(&cj.v3, rect);
        let d = resp.drag_delta();
        let k = cj.v3.dist / e.focal;
        let (r, fwd) = (DVec3::new(e.r.x, e.r.y, 0.0).normalize_or_zero(), DVec3::new(e.f.x, e.f.y, 0.0).normalize_or_zero());
        cj.v3.target += -r * d.x as f64 * k + fwd * d.y as f64 * k;
    }
    if resp.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let f = (-scroll as f64 * 0.0018).exp() / zoom as f64;
        if (f - 1.0).abs() > 1e-4 {
            cj.v3.dist = (cj.v3.dist * f).clamp(3.0, 1500.0);
        }
    }
    let eye = Eye::new(&cj.v3, rect);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, pal().canvas);
    // the ground: a faint grid round the junction
    let col = pal().grid_major.gamma_multiply(0.7);
    let t = cj.v3.target;
    let reach = (cj.v3.dist * 0.9).clamp(20.0, 400.0);
    let step = if reach > 150.0 { 20.0 } else { 10.0 };
    let n = (reach / step).ceil() as i32;
    for k in -n..=n {
        let o = k as f64 * step;
        for (a, b) in [(DVec3::new(t.x + o, t.y - reach, -0.3), DVec3::new(t.x + o, t.y + reach, -0.3)), (DVec3::new(t.x - reach, t.y + o, -0.3), DVec3::new(t.x + reach, t.y + o, -0.3))] {
            let pts: Vec<Pos2> = (0..=16).filter_map(|q| eye.project(a + (b - a) * (q as f64 / 16.0)).map(|x| x.0)).collect();
            p.add(Shape::line(pts, Stroke::new(1.0, col)));
        }
    }
    // the surfaces, far to near
    let light = DVec3::new(0.35, -0.3, 0.9).normalize();
    let mut faces: Vec<(f64, [Pos2; 3], Color32)> = Vec::with_capacity(tris.len());
    for t in tris {
        let (Some(a), Some(b), Some(c)) = (eye.project(t.p[0]), eye.project(t.p[1]), eye.project(t.p[2])) else { continue };
        let nrm = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).normalize_or_zero();
        let lit = 0.55 + 0.45 * nrm.dot(light).abs();
        let c0 = t.stuff.colour();
        let shade = |v: f32| ((v as f64 * lit).clamp(0.0, 1.0) * 255.0) as u8;
        faces.push(((a.1 + b.1 + c.1) / 3.0, [a.0, b.0, c.0], Color32::from_rgb(shade(c0[0]), shade(c0[1]), shade(c0[2]))));
    }
    faces.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut mesh = egui::Mesh::default();
    for (_, pts, c) in faces {
        let base = mesh.vertices.len() as u32;
        for q in pts {
            mesh.colored_vertex(q, c);
        }
        mesh.add_triangle(base, base + 1, base + 2);
    }
    p.add(Shape::mesh(mesh));
    // the ways over them
    for w in paths {
        if (w.kind == 0 && !cj.show_paths) || (w.kind == 1 && !cj.show_walks) {
            continue;
        }
        let colour = if w.kind == 0 { Color32::from_rgba_unmultiplied(255, 200, 50, 220) } else { Color32::from_rgba_unmultiplied(90, 200, 255, 200) };
        let m = (w.seg.length / 1.0).ceil().max(1.0) as usize;
        let pts: Vec<Pos2> = (0..=m)
            .filter_map(|q| {
                let s = w.seg.length * q as f64 / m as f64;
                let z = w.z0 + (w.z1 - w.z0) * s / w.seg.length.max(1e-9) + 0.15;
                eye.project(w.seg.point(s).extend(z)).map(|x| x.0)
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(1.5, colour)));
    }
    // the arms' numbers at their ends
    if let Some(d) = &cj.draft {
        for (i, a) in d.junction.arms.iter().enumerate() {
            if let Some(ap) = plan.arms.get(i)
                && let Some((s, _)) = eye.project(a.at(ap.reach + 3.0, 0.0).extend(1.0))
            {
                p.text(s, Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(13.0), pal().text);
            }
        }
    }
    if crate::ui_cjunction::view2d::icon_fit(ui, rect) {
        cj.v3.fitted = false;
    }
    if resp.hovered() {
        resp.on_hover_text_at_pointer(tr("Drag (or right drag): turn the view, middle drag: pan, wheel: zoom", "Тянуть (или правой кнопкой): вращать вид, средняя кнопка: сдвиг, колесо: масштаб"));
    }
}
