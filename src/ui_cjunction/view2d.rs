//! The junction seen from above, as on a plan: its surfaces, kerbs, islands, lanes and every
//! way through it, with handles to drag. A click picks (Shift adds, Ctrl toggles), a drag on
//! a handle reshapes, a drag on nothing draws a box; the tools draw islands, crossings and
//! ways through.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use glam::DVec2;

use super::edit::{self, Item, Selection};
use super::{ComplexJunctions, Tool};
use crate::cjunction::geom::{bez, inside, Plan};
use crate::cjunction::mesh::{Stuff, Tri};
use crate::cjunction::paths::PathRec;
use crate::cjunction::{map::Draft, Free, LinkKey, Way};
use crate::i18n::tr;
use crate::roads;
use crate::theme::pal;

pub(crate) const PICKED: Color32 = Color32::from_rgb(255, 150, 40);
const HANDLE: Color32 = Color32::from_rgb(255, 214, 40);
const LANE_IN: Color32 = Color32::from_rgb(110, 200, 255);
const LANE_OUT: Color32 = Color32::from_rgb(255, 190, 110);
const WALK: Color32 = Color32::from_rgb(90, 200, 255);

/// Where the plan looks: the place at its middle and how many pixels a metre takes.
#[derive(Clone)]
pub(crate) struct Cam2 {
    pub centre: DVec2,
    pub ppm: f32,
    pub fitted: bool,
}

impl Default for Cam2 {
    fn default() -> Self {
        Cam2 { centre: DVec2::ZERO, ppm: 8.0, fitted: false }
    }
}

#[derive(Clone)]
pub(crate) struct View {
    pub cam: Cam2,
    pub rect: Rect,
}

impl View {
    pub fn screen(&self, p: DVec2) -> Pos2 {
        let c = self.rect.center();
        Pos2::new(c.x + ((p.x - self.cam.centre.x) as f32) * self.cam.ppm, c.y - ((p.y - self.cam.centre.y) as f32) * self.cam.ppm)
    }
    pub fn ground(&self, s: Pos2) -> DVec2 {
        let c = self.rect.center();
        DVec2::new(self.cam.centre.x + ((s.x - c.x) / self.cam.ppm) as f64, self.cam.centre.y - ((s.y - c.y) / self.cam.ppm) as f64)
    }
    /// Metres a number of pixels takes.
    pub fn m(&self, px: f32) -> f64 {
        (px / self.cam.ppm) as f64
    }
}

/// What a handle does when dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Grip {
    /// An arm's end: its way out and its length.
    ArmEnd(u32),
    /// An arm moved sideways off the centre.
    ArmShift(u32),
    /// Where the stop line's layout ends, and where the taper ends.
    Hold(u32),
    Taper(u32),
    LaneMove(u32, u32),
    LaneWidth(u32, u32),
    /// A round corner's radius.
    CornerRadius(u32),
    /// A free corner: 0 its start on the arm, 1 and 2 its handles, 3 its end on the next arm.
    CornerFree(u32, u8),
    Crosswalk(u32),
    Stop(u32),
    /// What is picked of the islands and crossings, moved together.
    Parts,
    CrossingEnd(u32, bool),
    /// A way through's pull at its start (0) or end (1).
    LinkPull(LinkKey, u8),
    Box,
    /// The Connect tool: from a lane coming in (arm, lane).
    Connect((u32, u32)),
    /// The Crossing tool: a crossing drawn.
    DrawCrossing,
}

/// A drag in the plan.
#[derive(Clone)]
pub(crate) struct Drag {
    pub grip: Grip,
    /// The junction as it was when the drag began (each frame starts from it again).
    pub start: Draft,
    pub plan: Plan,
    pub from: DVec2,
    pub from_screen: Pos2,
    pub to: DVec2,
    pub moved: bool,
    /// What a click without moving picks on letting go.
    pub click: Option<Item>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape2 {
    Circle,
    Square,
    Diamond,
}

struct Handle {
    grip: Grip,
    at: DVec2,
    shape: Shape2,
}

fn grid_step(ppm: f32, min: f32) -> f64 {
    for s in [0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0] {
        if s as f32 * ppm >= min {
            return s;
        }
    }
    200.0
}

fn colour(c: [f32; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (c[3] * 255.0) as u8)
}

/// Whether an item (or what it belongs to) is picked.
fn picked_arm(sel: &Selection, id: u32) -> bool {
    sel.iter().any(|i| i.arm() == Some(id))
}

/// The handles to draw and drag.
fn handles(cj: &ComplexJunctions, plan: &Plan) -> Vec<Handle> {
    let Some(d) = &cj.draft else { return Vec::new() };
    let j = &d.junction;
    let mut out = Vec::new();
    let n = j.arms.len();
    if plan.arms.len() != n || plan.corners.len() != n {
        return out;
    }
    for (i, a) in j.arms.iter().enumerate() {
        let ap = &plan.arms[i];
        out.push(Handle { grip: Grip::ArmEnd(a.id), at: a.at(ap.reach, 0.0), shape: Shape2::Circle });
        let c = &plan.corners[i];
        match (&a.corner_free, c.mid, c.ctrl) {
            (Some(_), _, Some(p)) if cj.sel.contains(&Item::Corner(a.id)) => {
                for (k, q) in p.iter().enumerate() {
                    out.push(Handle { grip: Grip::CornerFree(a.id, k as u8), at: *q, shape: if k == 0 || k == 3 { Shape2::Square } else { Shape2::Circle } });
                }
            }
            (None, Some(m), _) => out.push(Handle { grip: Grip::CornerRadius(a.id), at: m, shape: Shape2::Diamond }),
            _ => {}
        }
        if picked_arm(&cj.sel, a.id) {
            out.push(Handle { grip: Grip::ArmShift(a.id), at: a.at((ap.gate_t + ap.reach) / 2.0, 0.0), shape: Shape2::Square });
            out.push(Handle { grip: Grip::Hold(a.id), at: a.at(ap.zone, ap.gate_kerb.1 + 1.2), shape: Shape2::Diamond });
            if ap.taper > 0.0 {
                out.push(Handle { grip: Grip::Taper(a.id), at: a.at(ap.zone + ap.taper, ap.mouth_kerb.1 + 1.2), shape: Shape2::Diamond });
            }
            let t = lane_t(ap);
            for l in &ap.gate {
                out.push(Handle { grip: Grip::LaneMove(a.id, l.id), at: a.at(t, l.x), shape: Shape2::Circle });
                out.push(Handle { grip: Grip::LaneWidth(a.id, l.id), at: a.at(t, l.x + l.width / 2.0), shape: Shape2::Square });
            }
        }
    }
    for isl in &j.islands {
        for (k, p) in isl.pts.iter().enumerate() {
            let _ = k;
            out.push(Handle { grip: Grip::Parts, at: *p, shape: Shape2::Square });
        }
    }
    for c in &j.crossings {
        if cj.sel.contains(&Item::Crossing(c.id)) {
            out.push(Handle { grip: Grip::CrossingEnd(c.id, false), at: c.a, shape: Shape2::Square });
            out.push(Handle { grip: Grip::CrossingEnd(c.id, true), at: c.b, shape: Shape2::Square });
        }
    }
    for l in &plan.links {
        if l.slip.is_none() && cj.sel.contains(&Item::Link(l.key)) {
            out.push(Handle { grip: Grip::LinkPull(l.key, 0), at: l.ctrl[1], shape: Shape2::Circle });
            out.push(Handle { grip: Grip::LinkPull(l.key, 1), at: l.ctrl[2], shape: Shape2::Circle });
        }
    }
    out
}

/// How far out along an arm its lanes' handles sit: between the stop line and the hold's end.
fn lane_t(ap: &crate::cjunction::geom::ArmPlan) -> f64 {
    let from = ap.stop.map(|s| s.1).unwrap_or(ap.gate_t) + 2.0;
    from.max(ap.gate_t + 1.0).min(ap.zone.max(ap.gate_t + 1.0) + ap.taper * 0.3)
}

/// The handle under a point of the screen: the nearest within reach, island corners named.
fn handle_at(cj: &ComplexJunctions, plan: &Plan, view: &View, s: Pos2) -> Option<(Grip, Option<Item>)> {
    let d = cj.draft.as_ref()?;
    let mut best: Option<(f32, Grip, Option<Item>)> = None;
    for h in handles(cj, plan) {
        let dist = (view.screen(h.at) - s).length();
        if dist < 9.0 && best.as_ref().map(|b| dist < b.0).unwrap_or(true) {
            // (an island's corner is an item of its own)
            let item = if h.grip == Grip::Parts {
                d.junction.islands.iter().find_map(|isl| isl.pts.iter().position(|p| *p == h.at).map(|k| Item::IslandPt(isl.id, k)))
            } else {
                None
            };
            best = Some((dist, h.grip, item));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// What lies under a point of the plan.
pub(crate) fn pick(cj: &ComplexJunctions, plan: &Plan, view: &View, p: DVec2) -> Option<Item> {
    let d = cj.draft.as_ref()?;
    let j = &d.junction;
    let n = j.arms.len();
    if plan.arms.len() != n || plan.corners.len() != n {
        return None;
    }
    // crossings and stop lines across arms
    for (i, a) in j.arms.iter().enumerate() {
        let ap = &plan.arms[i];
        let (t, x) = a.local(p);
        let (kl, kr) = ap.kerb(t);
        if x < kl - 0.2 || x > kr + 0.2 {
            continue;
        }
        if let Some((c0, c1)) = ap.crosswalk
            && t >= c0 && t <= c1
        {
            return Some(Item::Crosswalk(a.id));
        }
        if let Some((s0, s1)) = ap.stop
            && t >= s0 - view.m(4.0) && t <= s1 + view.m(4.0)
        {
            return Some(Item::Stop(a.id));
        }
    }
    // drawn islands and crossings
    for c in &j.crossings {
        let (u, len) = ((c.b - c.a).normalize_or_zero(), (c.b - c.a).length());
        let q = p - c.a;
        if q.dot(u) >= 0.0 && q.dot(u) <= len && q.perp_dot(u).abs() <= c.width / 2.0 {
            return Some(Item::Crossing(c.id));
        }
    }
    for isl in j.islands.iter().rev() {
        if isl.pts.len() >= 3 && inside(&isl.pts, p) {
            return Some(Item::Island(isl.id));
        }
    }
    // the ways through, when they are shown
    if cj.show_paths {
        let near = view.m(5.0).max(0.4);
        let mut best: Option<(f64, LinkKey)> = None;
        for l in &plan.links {
            for w in l.pts.windows(2) {
                let dd = seg_dist(p, w[0], w[1]);
                if dd < near && best.map(|b| dd < b.0).unwrap_or(true) {
                    best = Some((dd, l.key));
                }
            }
        }
        if let Some((_, k)) = best {
            return Some(Item::Link(k));
        }
    }
    // lanes, by the stop line
    for (i, a) in j.arms.iter().enumerate() {
        let ap = &plan.arms[i];
        let (t, x) = a.local(p);
        if t < ap.gate_t || t > ap.zone.max(ap.gate_t + 4.0) + ap.taper * 0.3 {
            continue;
        }
        for l in &ap.gate {
            if (x - l.x).abs() <= l.width / 2.0 {
                return Some(Item::Lane(a.id, l.id));
            }
        }
    }
    // corners: near the bend
    for (k, c) in plan.corners.iter().enumerate() {
        let bend = c.bend_pts();
        let near = bend.windows(2).any(|w| seg_dist(p, w[0], w[1]) < view.m(7.0).max(0.8)) || bend.first().is_some_and(|q| (*q - p).length() < view.m(7.0).max(0.8));
        let on_slip = plan.islands.iter().any(|isl| isl.source == crate::cjunction::geom::Source::Slip(j.arms[k].id) && inside(&isl.pts, p));
        if near || on_slip {
            return Some(Item::Corner(j.arms[k].id));
        }
    }
    // an arm: on its roadway past the middle
    for (i, a) in j.arms.iter().enumerate() {
        let ap = &plan.arms[i];
        let (t, x) = a.local(p);
        let (kl, kr) = ap.kerb(t);
        if t > ap.corner_t.0.max(ap.corner_t.1).min(ap.gate_t) && t <= ap.reach && x >= kl && x <= kr {
            return Some(Item::Arm(a.id));
        }
    }
    None
}

pub(crate) fn seg_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

fn fit(cj: &mut ComplexJunctions, plan: &Plan, rect: Rect) {
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = DVec2::splat(f64::NEG_INFINITY);
    for c in &plan.corners {
        for p in c.kerb.iter().chain(c.outer.iter()) {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    if !lo.is_finite() {
        lo = DVec2::splat(-30.0);
        hi = DVec2::splat(30.0);
    }
    let size = (hi - lo).max(DVec2::splat(10.0));
    cj.v2.ppm = ((rect.width() - 40.0) / size.x as f32).min((rect.height() - 70.0) / size.y as f32).clamp(0.5, 200.0);
    cj.v2.centre = (lo + hi) / 2.0;
    cj.v2.fitted = true;
}

pub(crate) fn show(cj: &mut ComplexJunctions, ui: &mut egui::Ui, size: Vec2, plan: &Plan, tris: &[Tri], paths: &[PathRec]) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !cj.v2.fitted {
        fit(cj, plan, rect);
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, pal().canvas);
    // pan with the right or middle button, zoom at the pointer with the wheel
    if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
        let d = resp.drag_delta();
        cj.v2.centre.x -= (d.x / cj.v2.ppm) as f64;
        cj.v2.centre.y += (d.y / cj.v2.ppm) as f64;
    }
    if resp.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let f = (scroll * 0.0018).exp() * zoom;
        if (f - 1.0).abs() > 1e-4
            && let Some(at) = resp.hover_pos()
        {
            let before = View { cam: cj.v2.clone(), rect }.ground(at);
            cj.v2.ppm = (cj.v2.ppm * f).clamp(0.5, 400.0);
            let after = View { cam: cj.v2.clone(), rect }.ground(at);
            cj.v2.centre += before - after;
        }
    }
    let view = View { cam: cj.v2.clone(), rect };
    cj.last_view = Some(view.clone());
    grid(&p, &view);
    surfaces(&p, &view, tris);
    interact(cj, ui, &resp, &view, plan);
    if icon_fit(ui, rect) {
        cj.v2.fitted = false;
    }
    let Some(d) = cj.draft.as_ref() else { return };
    draw(cj, d, &p, &view, plan, paths, resp.hover_pos());
    // the pointer's place and what is drawn or dragged
    let line = drag_text(cj).or_else(|| resp.hover_pos().map(|s| { let g = view.ground(s); format!("x {:.2} m   y {:.2} m", g.x, g.y) }));
    if let Some(t) = line {
        p.text(rect.left_bottom() + Vec2::new(8.0, -6.0), Align2::LEFT_BOTTOM, t, FontId::monospace(11.0), pal().text_dim);
    }
    if resp.hovered() && cj.drag.is_none() {
        let hint = match cj.tool {
            Tool::Select => tr(
                "Click: pick (Shift: add, Ctrl: toggle). Drag a handle: reshape; drag an island or crossing: move it; drag elsewhere: a box. Right or middle drag: pan, wheel: zoom",
                "Щелчок: выбрать (Shift: добавить, Ctrl: переключить). Тянуть ручку: менять форму; тянуть островок или переход: двигать; тянуть по пустому: рамка. Правая или средняя кнопка: сдвиг вида, колесо: масштаб",
            ),
            Tool::Island | Tool::Painted => tr("Click the island's corners; click the first again, double-click or press Enter to close it. Backspace: the last corner back, Esc: stop", "Щёлкайте углы островка; щелчок по первому, двойной щелчок или Enter замыкают его. Backspace: убрать последний угол, Esc: отмена"),
            Tool::Crossing => tr("Drag from one footway or island across the road to the other: a zebra crossing", "Протяните от тротуара или островка через дорогу к другому: пешеходный переход"),
            Tool::Connect => tr("Drag from a lane coming in (at its stop line) to a lane going out: a new way through", "Протяните от входящей полосы (у её стоп-линии) к выходящей полосе: новый путь"),
        };
        resp.on_hover_text_at_pointer(hint);
    }
}

fn grid(p: &egui::Painter, view: &View) {
    let rect = view.rect;
    let minor = grid_step(view.cam.ppm, 14.0);
    let major = grid_step(view.cam.ppm, 80.0);
    let (a, b) = (view.ground(rect.left_top()), view.ground(rect.right_bottom()));
    for (step, col) in [(minor, pal().grid), (major, pal().grid_major)] {
        let mut x = (a.x / step).floor() * step;
        while x <= b.x {
            let sx = view.screen(DVec2::new(x, 0.0)).x;
            p.line_segment([Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())], Stroke::new(1.0, col));
            x += step;
        }
        let mut y = (b.y / step).floor() * step;
        while y <= a.y {
            let sy = view.screen(DVec2::new(0.0, y)).y;
            p.line_segment([Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)], Stroke::new(1.0, col));
            y += step;
        }
    }
    // north
    let n = rect.right_top() + Vec2::new(-18.0, 34.0);
    p.arrow(n + Vec2::new(0.0, 10.0), Vec2::new(0.0, -18.0), Stroke::new(1.5, pal().text_dim));
    p.text(n + Vec2::new(0.0, 14.0), Align2::CENTER_TOP, "N", FontId::proportional(11.0), pal().text_dim);
}

/// The surfaces seen from above (the kerbs' faces stand on edge and are left out).
fn surfaces(p: &egui::Painter, view: &View, tris: &[Tri]) {
    let mut mesh = egui::Mesh::default();
    for pass in 0..4 {
        for t in tris {
            let order = match t.stuff {
                Stuff::Asphalt => 0,
                Stuff::Tint(_) | Stuff::Surface(_) => 1,
                Stuff::Walk(_) => 2,
                Stuff::Paint | Stuff::Rail => 3,
                _ => continue,
            };
            if order != pass {
                continue;
            }
            let c = colour(t.stuff.colour());
            let base = mesh.vertices.len() as u32;
            for q in t.p {
                mesh.colored_vertex(view.screen(q.truncate()), c);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
    }
    p.add(Shape::mesh(mesh));
}

fn draw(cj: &ComplexJunctions, d: &Draft, p: &egui::Painter, view: &View, plan: &Plan, paths: &[PathRec], hover_s: Option<Pos2>) {
    let j = &d.junction;
    let sel = &cj.sel;
    let line = |pts: &[DVec2], st: Stroke| {
        p.add(Shape::line(pts.iter().map(|q| view.screen(*q)).collect(), st));
    };
    let hover = hover_s.filter(|_| cj.drag.is_none() && cj.tool == Tool::Select).and_then(|s| {
        if handle_at(cj, plan, view, s).is_some() {
            None
        } else {
            pick(cj, plan, view, view.ground(s))
        }
    });
    let lit = |it: Item, base: Color32| if sel.contains(&it) { PICKED } else if hover == Some(it) { Color32::WHITE } else { base };
    // kerbs and islands' edges
    for (k, c) in plan.corners.iter().enumerate() {
        let id = j.arms.get(k).map(|a| a.id).unwrap_or(0);
        line(&c.kerb, Stroke::new(1.5, Color32::from_gray(30)));
        let col = lit(Item::Corner(id), Color32::TRANSPARENT);
        if col != Color32::TRANSPARENT {
            line(c.bend_pts(), Stroke::new(4.0, col));
        }
    }
    for isl in &plan.islands {
        let mut ring = isl.pts.clone();
        if let Some(f) = ring.first().copied() {
            ring.push(f);
        }
        let it = match isl.source {
            crate::cjunction::geom::Source::Drawn(i) => Some(Item::Island(i)),
            _ => None,
        };
        let col = it.map(|it| lit(it, Color32::from_gray(40))).unwrap_or(Color32::from_gray(40));
        line(&ring, Stroke::new(if col == Color32::from_gray(40) { 1.2 } else { 3.0 }, col));
    }
    // each arm: its middle line, its lanes by the stop line, its crossing and stop line
    for (i, a) in j.arms.iter().enumerate() {
        let Some(ap) = plan.arms.get(i) else { continue };
        let mine = picked_arm(sel, a.id);
        let mid_col = lit(Item::Arm(a.id), Color32::from_white_alpha(70));
        view_dash(p, view.screen(a.at(0.0, 0.0)), view.screen(a.at(ap.reach, 0.0)), Stroke::new(if mid_col == Color32::from_white_alpha(70) { 1.0 } else { 3.0 }, mid_col));
        // (its number at its end)
        let end = view.screen(a.at(ap.reach + view.m(16.0), 0.0));
        p.text(end, Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(13.0), if mine { PICKED } else { pal().text });
        let joined = d.links.get(i).copied().flatten().is_some();
        if joined {
            p.text(end + Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, tr("road", "дорога"), FontId::proportional(10.0), pal().text_dim);
        }
        // (who goes first, by the stop line: the main road, giving way, the light's stages)
        let rule: Option<(String, Color32)> = match j.control {
            crate::cjunction::Control::Open => None,
            crate::cjunction::Control::Priority => Some(if j.major.contains(&a.id) { (tr("main road", "главная").to_string(), Color32::from_rgb(250, 210, 60)) } else { (tr("give way", "уступи").to_string(), Color32::from_rgb(240, 120, 110)) }),
            crate::cjunction::Control::Lights => {
                let on: Vec<String> = j.stages_now().iter().enumerate().filter(|(_, s)| s.arms.contains(&a.id)).map(|(k, _)| (k + 1).to_string()).collect();
                Some(if on.is_empty() { (tr("never green", "нет зелёного").to_string(), Color32::from_rgb(240, 120, 110)) } else { (format!("{} {}", tr("green in stage", "зелёный в стадии"), on.join(", ")), Color32::from_rgb(110, 220, 120)) })
            }
        };
        if let Some((text, col)) = rule {
            let at = view.screen(a.at(ap.gate_t, ap.gate_kerb.0 - 1.5));
            p.circle_filled(at, 4.0, col);
            p.text(at + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(10.0), col);
        }
        // lanes
        let t0 = ap.stop.map(|s| s.1).unwrap_or(ap.gate_t);
        let t1 = ap.zone.max(ap.gate_t + 4.0).min(ap.reach).max(t0 + 1.0);
        for (g, l) in ap.gate.iter().enumerate() {
            let it = Item::Lane(a.id, l.id);
            let base = if l.way == Way::In { LANE_IN } else { LANE_OUT };
            let col = lit(it, if mine { base } else { base.gamma_multiply(0.45) });
            let r = [a.at(t0, l.x - l.width / 2.0), a.at(t1, l.x - l.width / 2.0), a.at(t1, l.x + l.width / 2.0), a.at(t0, l.x + l.width / 2.0)];
            let mut ring: Vec<Pos2> = r.iter().map(|q| view.screen(*q)).collect();
            ring.push(ring[0]);
            p.add(Shape::line(ring, Stroke::new(if sel.contains(&it) || hover == Some(it) { 2.5 } else { 1.0 }, col)));
            // (its way and arrows, drawn on it)
            let bits = ap.arrows.get(g).copied().unwrap_or(0);
            if view.cam.ppm * l.width as f32 > 12.0 {
                let at = view.screen(a.at((t0 + t1) / 2.0, l.x));
                let out = (view.screen(a.at(1.0, l.x)) - view.screen(a.at(0.0, l.x))).normalized();
                let (fwd, bits) = if l.way == Way::Out { (out, crate::cjunction::arrow::STRAIGHT) } else { (-out, bits) };
                let size = (view.cam.ppm * l.width as f32 * 0.45).clamp(7.0, 22.0);
                arrow_glyph(p, at, fwd, bits, size, col, j.left_hand);
            }
        }
        if let Some((c0, c1)) = ap.crosswalk {
            let it = Item::Crosswalk(a.id);
            let col = lit(it, Color32::TRANSPARENT);
            if col != Color32::TRANSPARENT {
                let (kl, kr) = ap.gate_kerb;
                let r: Vec<Pos2> = [a.at(c0, kl), a.at(c1, kl), a.at(c1, kr), a.at(c0, kr), a.at(c0, kl)].iter().map(|q| view.screen(*q)).collect();
                p.add(Shape::line(r, Stroke::new(2.5, col)));
            }
        }
        if let Some((s0, s1)) = ap.stop {
            let it = Item::Stop(a.id);
            let col = lit(it, Color32::TRANSPARENT);
            if col != Color32::TRANSPARENT {
                let (kl, kr) = ap.gate_kerb;
                let t = (s0 + s1) / 2.0;
                p.line_segment([view.screen(a.at(t, kl)), view.screen(a.at(t, kr))], Stroke::new(4.0, col));
            }
        }
    }
    // drawn crossings
    for c in &j.crossings {
        let it = Item::Crossing(c.id);
        let col = lit(it, Color32::from_white_alpha(120));
        let u = (c.b - c.a).normalize_or_zero();
        let v = DVec2::new(-u.y, u.x) * (c.width / 2.0);
        let r: Vec<Pos2> = [c.a - v, c.b - v, c.b + v, c.a + v, c.a - v].iter().map(|q| view.screen(*q)).collect();
        p.add(Shape::line(r, Stroke::new(if col == Color32::from_white_alpha(120) { 1.0 } else { 2.5 }, col)));
    }
    // footways
    if cj.show_walks {
        for w in paths.iter().filter(|w| w.kind == 1) {
            p.line_segment([view.screen(w.seg.start), view.screen(w.seg.end())], Stroke::new(1.0, WALK.gamma_multiply(0.8)));
        }
    }
    // the ways through
    if cj.show_paths {
        for l in &plan.links {
            let it = Item::Link(l.key);
            let base = match l.blinker {
                2 => Color32::from_rgb(120, 170, 255),
                3 => Color32::from_rgb(120, 230, 140),
                _ => Color32::from_rgb(240, 240, 240),
            };
            let col = lit(it, if l.auto { base.gamma_multiply(0.85) } else { Color32::from_rgb(255, 120, 220) });
            let w = if sel.contains(&it) || hover == Some(it) { 3.0 } else { 1.5 };
            line(&l.pts, Stroke::new(w, col));
            // (an arrowhead two thirds along)
            if l.pts.len() >= 3 {
                let k = l.pts.len() * 2 / 3;
                let (a, b) = (view.screen(l.pts[k - 1]), view.screen(l.pts[k]));
                let dir = (b - a).normalized();
                if dir.length() > 0.5 {
                    let n = Vec2::new(-dir.y, dir.x);
                    p.add(Shape::convex_polygon(vec![b + dir * 6.0, b - dir * 4.0 + n * 4.5, b - dir * 4.0 - n * 4.5], col, Stroke::NONE));
                }
            }
            if sel.contains(&it) && l.slip.is_none() {
                for (e, h) in [(0, 1), (3, 2)] {
                    p.line_segment([view.screen(l.ctrl[e]), view.screen(l.ctrl[h])], Stroke::new(1.0, HANDLE));
                }
            }
        }
    }
    // a free corner's handles' lines
    for (k, c) in plan.corners.iter().enumerate() {
        if let (Some(ctrl), Some(a)) = (c.ctrl, j.arms.get(k))
            && sel.contains(&Item::Corner(a.id))
        {
            p.line_segment([view.screen(ctrl[0]), view.screen(ctrl[1])], Stroke::new(1.0, HANDLE));
            p.line_segment([view.screen(ctrl[3]), view.screen(ctrl[2])], Stroke::new(1.0, HANDLE));
        }
    }
    // handles
    let hov_grip = hover_s.filter(|_| cj.drag.is_none()).and_then(|s| handle_at(cj, plan, view, s));
    for h in handles(cj, plan) {
        let s = view.screen(h.at);
        let island_pt = h.grip == Grip::Parts;
        let on = match hov_grip {
            Some((g, Some(it))) => island_pt && g == h.grip && matches!(it, Item::IslandPt(i, k) if j.islands.iter().any(|x| x.id == i && x.pts.get(k) == Some(&h.at))),
            Some((g, None)) => g == h.grip && !island_pt,
            None => false,
        };
        let chosen = island_pt && j.islands.iter().any(|x| x.pts.iter().enumerate().any(|(k, q)| *q == h.at && (sel.contains(&Item::IslandPt(x.id, k)) || sel.contains(&Item::Island(x.id)))));
        let fill = if on { Color32::WHITE } else if chosen { PICKED } else { HANDLE };
        let r = if island_pt { 3.5 } else { 5.0 };
        let st = Stroke::new(1.0, Color32::BLACK.gamma_multiply(0.7));
        match h.shape {
            Shape2::Circle => {
                p.circle_filled(s, r, fill);
                p.circle_stroke(s, r, st);
            }
            Shape2::Square => {
                p.rect_filled(Rect::from_center_size(s, Vec2::splat(r * 1.8)), 1.0, fill);
                p.rect_stroke(Rect::from_center_size(s, Vec2::splat(r * 1.8)), 1.0, st, egui::StrokeKind::Outside);
            }
            Shape2::Diamond => {
                let pts = vec![s + Vec2::new(0.0, -r - 1.0), s + Vec2::new(r + 1.0, 0.0), s + Vec2::new(0.0, r + 1.0), s + Vec2::new(-r - 1.0, 0.0)];
                p.add(Shape::convex_polygon(pts, fill, st));
            }
        }
    }
    // an island being drawn, a crossing or a way being drawn, a box
    if !cj.drawing.is_empty() {
        let mut pts: Vec<Pos2> = cj.drawing.iter().map(|q| view.screen(*q)).collect();
        if let Some(h) = hover_s {
            pts.push(h);
        }
        p.add(Shape::line(pts.clone(), Stroke::new(2.0, PICKED)));
        for q in &pts[..cj.drawing.len()] {
            p.circle_filled(*q, 3.5, PICKED);
        }
    }
    if let Some(dr) = &cj.drag {
        match dr.grip {
            Grip::Box => {
                let r = Rect::from_two_pos(dr.from_screen, view.screen(dr.to));
                p.rect_filled(r, 0.0, PICKED.gamma_multiply(0.12));
                p.rect_stroke(r, 0.0, Stroke::new(1.0, PICKED), egui::StrokeKind::Inside);
            }
            Grip::Connect(_) | Grip::DrawCrossing => {
                p.line_segment([dr.from_screen, view.screen(dr.to)], Stroke::new(2.0, PICKED));
            }
            _ => {}
        }
    }
}

fn view_dash(p: &egui::Painter, a: Pos2, b: Pos2, st: Stroke) {
    let d = b - a;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let u = d / len;
    let mut s = 0.0;
    while s < len {
        p.line_segment([a + u * s, a + u * (s + 6.0).min(len)], st);
        s += 10.0;
    }
}

/// A lane's arrows in words.
pub(crate) fn arrows_text(bits: u8) -> String {
    use crate::cjunction::arrow;
    let mut v: Vec<&str> = Vec::new();
    for (b, c) in [(arrow::BACK, tr("back", "разворот")), (arrow::LEFT, tr("left", "налево")), (arrow::STRAIGHT, tr("straight", "прямо")), (arrow::RIGHT, tr("right", "направо"))] {
        if bits & b != 0 {
            v.push(c);
        }
    }
    v.join(", ")
}

/// A lane's arrows drawn at `at`, pointing `fwd` (on the screen), `size` pixels long.
pub(crate) fn arrow_glyph(p: &egui::Painter, at: Pos2, fwd: Vec2, bits: u8, size: f32, col: Color32, left_hand: bool) {
    use crate::cjunction::arrow;
    let f = fwd.normalized();
    // (the driver's right: the screen's y runs down)
    let r = Vec2::new(-f.y, f.x);
    let st = Stroke::new((size * 0.12).max(1.5), col);
    let base = at - f * size * 0.5;
    let fork = at + f * size * 0.05;
    let head = |tip: Pos2, d: Vec2| {
        let n = Vec2::new(-d.y, d.x);
        p.add(Shape::convex_polygon(vec![tip, tip - d * size * 0.28 + n * size * 0.18, tip - d * size * 0.28 - n * size * 0.18], col, Stroke::NONE));
    };
    p.line_segment([base, fork], st);
    if bits & arrow::STRAIGHT != 0 {
        let tip = at + f * size * 0.5;
        p.line_segment([fork, tip - f * size * 0.2], st);
        head(tip, f);
    }
    for (b, s) in [(arrow::RIGHT, 1.0), (arrow::LEFT, -1.0)] {
        if bits & b != 0 {
            let tip = fork + f * size * 0.25 + r * s * size * 0.45;
            p.line_segment([fork, tip - r * s * size * 0.2], st);
            head(tip, r * s);
        }
    }
    if bits & arrow::BACK != 0 {
        let s = if left_hand { 1.0 } else { -1.0 };
        let top = fork + f * size * 0.3;
        let side = top + r * s * size * 0.35;
        p.line_segment([fork, top], st);
        p.line_segment([top, side], st);
        let tip = side - f * size * 0.45;
        p.line_segment([side, tip + f * size * 0.2], st);
        head(tip, -f);
    }
}

/// What a drag in progress says.
fn drag_text(cj: &ComplexJunctions) -> Option<String> {
    let dr = cj.drag.as_ref().filter(|d| d.moved)?;
    let d = cj.draft.as_ref()?;
    let j = &d.junction;
    let arm = |id: u32| j.arm_at(id).map(|i| &j.arms[i]);
    Some(match dr.grip {
        Grip::ArmEnd(a) => {
            let a = arm(a)?;
            format!("{} {:.1}°   {} {}", tr("way out", "направление"), a.heading, tr("length", "длина"), a.length.map(|l| format!("{l:.1} m")).unwrap_or_default())
        }
        Grip::ArmShift(a) => format!("{} {:.2} m", tr("off the centre", "смещение"), arm(a)?.shift),
        Grip::Hold(a) => format!("{} {:.1} m", tr("lanes hold for", "полосы держатся"), arm(a)?.hold.unwrap_or(0.0)),
        Grip::Taper(a) => format!("{} {:.1} m", tr("taper", "переход ширины"), arm(a)?.taper.unwrap_or(0.0)),
        Grip::LaneMove(a, l) | Grip::LaneWidth(a, l) => {
            let g = arm(a)?.gate_lanes().into_iter().find(|g| g.id == l)?;
            format!("{} {:.2} m   {} {:.2} m", tr("across", "поперёк"), g.x, tr("width", "ширина"), g.width)
        }
        Grip::CornerRadius(a) => format!("{} {:.1} m", tr("radius", "радиус"), arm(a)?.corner),
        Grip::CornerFree(a, _) => {
            let f = arm(a)?.corner_free?;
            format!("{:.1} / {:.1} m   {} {:.1} / {:.1} m", f.ta, f.tb, tr("pull", "натяжение"), f.la, f.lb)
        }
        Grip::Crosswalk(a) => format!("{} {:.1} m", tr("crossing at", "переход на"), arm(a)?.crosswalk_at.unwrap_or(0.0)),
        Grip::Stop(a) => format!("{} {:.1} m", tr("stop line at", "стоп-линия на"), arm(a)?.stop_at.unwrap_or(0.0)),
        Grip::LinkPull(k, _) => {
            let b = j.bends.iter().find(|(x, _)| *x == k).map(|(_, b)| *b)?;
            format!("{} {:.1} / {:.1} m", tr("pull", "натяжение"), b[0], b[1])
        }
        Grip::Parts | Grip::CrossingEnd(..) => {
            let v = dr.to - dr.from;
            format!("{} {:.2}, {:.2} m", tr("moved by", "сдвиг на"), v.x, v.y)
        }
        _ => return None,
    })
}

/// The press, the drag and the letting go in the plan.
fn interact(cj: &mut ComplexJunctions, ui: &egui::Ui, resp: &egui::Response, view: &View, plan: &Plan) {
    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    let snap = cj.snap != ui.input(|i| i.modifiers.alt);
    // clicks
    if resp.clicked_by(egui::PointerButton::Primary)
        && let Some(s) = resp.interact_pointer_pos()
    {
        let at = view.ground(s);
        match cj.tool {
            Tool::Island | Tool::Painted => {
                let close = cj.drawing.len() >= 3 && (view.screen(cj.drawing[0]) - s).length() < 10.0;
                if close {
                    cj.finish_island();
                } else {
                    cj.drawing.push(snapped(at, snap));
                }
            }
            Tool::Select => {
                let hit = handle_at(cj, plan, view, s).and_then(|h| h.1).or_else(|| pick(cj, plan, view, at));
                select(cj, hit, shift, ctrl);
            }
            _ => {}
        }
    }
    if resp.double_clicked_by(egui::PointerButton::Primary) && matches!(cj.tool, Tool::Island | Tool::Painted) {
        // (the double click's second click added a corner where the first did)
        if cj.drawing.len() >= 2 && (cj.drawing[cj.drawing.len() - 1] - cj.drawing[cj.drawing.len() - 2]).length() < 0.05 {
            cj.drawing.pop();
        }
        cj.finish_island();
    }
    // a drag begins
    if resp.drag_started_by(egui::PointerButton::Primary) && cj.drag.is_none() {
        let s = ui.input(|i| i.pointer.press_origin()).unwrap_or_else(|| resp.interact_pointer_pos().unwrap_or_default());
        let at = view.ground(s);
        let Some(d) = cj.draft.clone() else { return };
        let mut drag = Drag { grip: Grip::Box, start: d.clone(), plan: plan.clone(), from: at, from_screen: s, to: at, moved: false, click: None };
        match cj.tool {
            Tool::Select => {
                if let Some((g, item)) = handle_at(cj, plan, view, s) {
                    drag.grip = g;
                    if let Some(it) = item {
                        // (an island's corner: picked, and moved with what else is picked)
                        if !cj.sel.contains(&it) {
                            if !shift && !ctrl {
                                cj.sel.clear();
                            }
                            cj.sel.insert(it);
                        }
                    }
                    if let Grip::LinkPull(k, _) = g
                        && !d.junction.bends.iter().any(|(x, _)| *x == k)
                        && let Some(l) = plan.links.iter().find(|l| l.key == k)
                    {
                        // (from where it is drawn now)
                        let p0 = (l.ctrl[1] - l.ctrl[0]).length();
                        let p1 = (l.ctrl[3] - l.ctrl[2]).length();
                        drag.start.junction.bends.push((k, [p0, p1]));
                    }
                    if let Grip::CornerFree(a, _) = g
                        && let Some(i) = d.junction.arm_at(a)
                        && d.junction.arms[i].corner_free.is_none()
                    {
                        let n = d.junction.arms.len();
                        drag.start.junction.arms[i].corner_free = Some(crate::cjunction::geom::free_of(&plan.corners[i], &d.junction.arms[i], &d.junction.arms[(i + 1) % n]));
                    }
                } else {
                    let it = pick(cj, plan, view, at);
                    match it {
                        Some(it @ (Item::Island(_) | Item::Crossing(_))) => {
                            if !cj.sel.contains(&it) {
                                if !shift && !ctrl {
                                    cj.sel.clear();
                                }
                                cj.sel.insert(it);
                            }
                            drag.grip = Grip::Parts;
                            drag.click = Some(it);
                        }
                        Some(Item::Crosswalk(a)) => {
                            drag.grip = Grip::Crosswalk(a);
                            cj.sel = Selection::from([Item::Crosswalk(a)]);
                        }
                        Some(Item::Stop(a)) => {
                            drag.grip = Grip::Stop(a);
                            cj.sel = Selection::from([Item::Stop(a)]);
                        }
                        Some(Item::Lane(a, l)) => {
                            drag.grip = Grip::LaneMove(a, l);
                            cj.sel = Selection::from([Item::Lane(a, l)]);
                        }
                        _ => {}
                    }
                }
            }
            Tool::Connect => {
                // (from the nearest lane coming in, at its stop line)
                let mut best: Option<(f64, (u32, u32))> = None;
                for (i, a) in d.junction.arms.iter().enumerate() {
                    let Some(ap) = plan.arms.get(i) else { continue };
                    for l in ap.gate.iter().filter(|l| l.way == Way::In) {
                        let dd = (a.at(ap.gate_t, l.x) - at).length();
                        if dd < (l.width / 2.0).max(view.m(10.0)) && best.map(|b| dd < b.0).unwrap_or(true) {
                            best = Some((dd, (a.id, l.id)));
                        }
                    }
                }
                match best {
                    Some((_, lane)) => {
                        drag.grip = Grip::Connect(lane);
                        let i = d.junction.arm_at(lane.0).unwrap();
                        let g = plan.arms[i].gate.iter().find(|g| g.id == lane.1).unwrap();
                        drag.from = d.junction.arms[i].at(plan.arms[i].gate_t, g.x);
                        drag.from_screen = view.screen(drag.from);
                    }
                    None => return,
                }
            }
            Tool::Crossing => {
                drag.grip = Grip::DrawCrossing;
                drag.from = snapped(at, snap);
                drag.from_screen = view.screen(drag.from);
            }
            Tool::Island | Tool::Painted => return,
        }
        cj.drag = Some(drag);
    }
    // the drag goes on
    if let Some(mut dr) = cj.drag.take() {
        let now = ui.input(|i| i.pointer.interact_pos()).unwrap_or(dr.from_screen);
        dr.to = view.ground(now);
        if (now - dr.from_screen).length() > 2.0 {
            dr.moved = true;
        }
        if dr.moved {
            apply(cj, &dr, snap);
        }
        let released = !ui.input(|i| i.pointer.primary_down());
        if released {
            finish(cj, &dr, view, plan, shift, ctrl, snap);
        } else {
            cj.drag = Some(dr);
        }
    }
}

fn snapped(p: DVec2, snap: bool) -> DVec2 {
    if snap { (p * 4.0).round() / 4.0 } else { p }
}

/// Pick `it` as a click does: alone, added (Shift) or toggled (Ctrl); nothing clears.
pub(crate) fn select(cj: &mut ComplexJunctions, it: Option<Item>, shift: bool, ctrl: bool) {
    match it {
        Some(it) if ctrl => {
            if !cj.sel.remove(&it) {
                cj.sel.insert(it);
            }
        }
        Some(it) if shift => {
            cj.sel.insert(it);
        }
        Some(it) => cj.sel = Selection::from([it]),
        None if !shift && !ctrl => cj.sel.clear(),
        None => {}
    }
}

/// The junction as the drag makes it: from how it was when the drag began.
fn apply(cj: &mut ComplexJunctions, dr: &Drag, snap: bool) {
    let mut d = dr.start.clone();
    let v = dr.to - dr.from;
    let plan = &dr.plan;
    let j = &mut d.junction;
    let step = |x: f64, s: f64| if snap { (x / s).round() * s } else { x };
    let arm_i = |j: &crate::cjunction::Junction, id: u32| j.arm_at(id);
    match dr.grip {
        Grip::ArmEnd(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let to = dr.to;
            let arm = &mut j.arms[i];
            let h = step(roads::heading_of(to - arm.right_v() * arm.shift), 1.0);
            arm.heading = roads::norm_deg(h);
            let len = (to - arm.right_v() * arm.shift).dot(arm.dir());
            arm.length = Some(step(len.max(1.0), 0.5));
        }
        Grip::ArmShift(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let arm = &mut j.arms[i];
            arm.shift = step(arm.shift + v.dot(arm.right_v()), 0.25);
        }
        Grip::Hold(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let ap = &plan.arms[i];
            let base = ap.zone - j.arms[i].hold.unwrap_or(if ap.taper > 0.0 { 15.0 } else { 0.0 });
            let arm = &mut j.arms[i];
            let t = (dr.to - arm.right_v() * arm.shift).dot(arm.dir());
            arm.hold = Some(step((t - base).max(0.0), 0.5));
        }
        Grip::Taper(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let ap = &plan.arms[i];
            let arm = &mut j.arms[i];
            let t = (dr.to - arm.right_v() * arm.shift).dot(arm.dir());
            arm.taper = Some(step((t - ap.zone).max(3.0), 0.5));
        }
        Grip::LaneMove(a, l) | Grip::LaneWidth(a, l) => {
            let Some(i) = arm_i(j, a) else { return };
            let rv = j.arms[i].right_v();
            let lanes = j.arms[i].own_lanes();
            let Some(g) = lanes.iter_mut().find(|g| g.id == l) else { return };
            if matches!(dr.grip, Grip::LaneMove(..)) {
                g.x = step(g.x + v.dot(rv), 0.05);
            } else {
                g.width = step((g.width + v.dot(rv) * 2.0).max(1.5), 0.05);
            }
        }
        Grip::CornerRadius(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let n = j.arms.len();
            let (Some(mid), Some(apex)) = (plan.corners[i].mid, apex(j, plan, i)) else { return };
            let u = (mid - apex).normalize_or_zero();
            let phi = crate::cjunction::geom::deflection(&j.arms[i], &j.arms[(i + 1) % n]).abs().to_radians();
            let k = 1.0 / (phi / 2.0).cos() - 1.0;
            if k > 1e-3 {
                let dist = (dr.to - apex).dot(u);
                j.arms[i].corner = step((dist / k).clamp(0.0, 80.0), 0.5);
            }
        }
        Grip::CornerFree(a, w) => {
            let Some(i) = arm_i(j, a) else { return };
            let n = j.arms.len();
            let (da, db) = (j.arms[i].dir(), j.arms[(i + 1) % n].dir());
            let Some(f) = j.arms[i].corner_free else { return };
            let ra = plan.arms[i].gate_kerb.1;
            let lb = plan.arms[(i + 1) % n].gate_kerb.0;
            let p0 = j.arms[i].at(f.ta, ra);
            let p3 = j.arms[(i + 1) % n].at(f.tb, lb);
            let shift_a = j.arms[i].right_v() * j.arms[i].shift;
            let shift_b = j.arms[(i + 1) % n].right_v() * j.arms[(i + 1) % n].shift;
            let nf = match w {
                0 => Free { ta: step((dr.to - shift_a).dot(da), 0.25), ..f },
                3 => Free { tb: step((dr.to - shift_b).dot(db), 0.25), ..f },
                1 => Free { la: step((p0 - dr.to).dot(da).max(0.0), 0.25), ..f },
                _ => Free { lb: step((p3 - dr.to).dot(db).max(0.0), 0.25), ..f },
            };
            j.arms[i].corner_free = Some(nf);
        }
        Grip::Crosswalk(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let c0 = plan.arms[i].crosswalk.map(|c| c.0).unwrap_or(0.0);
            let arm = &mut j.arms[i];
            arm.crosswalk_at = Some(step((c0 + v.dot(arm.dir())).max(0.0), 0.25));
        }
        Grip::Stop(a) => {
            let Some(i) = arm_i(j, a) else { return };
            let s0 = plan.arms[i].stop.map(|c| c.0).unwrap_or(0.0);
            let arm = &mut j.arms[i];
            arm.stop_at = Some(step((s0 + v.dot(arm.dir())).max(0.0), 0.25));
        }
        Grip::Parts => {
            let v = if snap { (v * 4.0).round() / 4.0 } else { v };
            edit::move_by(j, &cj.sel, v);
        }
        Grip::CrossingEnd(c, b) => {
            if let Some(x) = j.crossings.iter_mut().find(|x| x.id == c) {
                let to = snapped(dr.to, snap);
                if b {
                    x.b = to;
                } else {
                    x.a = to;
                }
            }
        }
        Grip::LinkPull(k, e) => {
            let Some(l) = plan.links.iter().find(|l| l.key == k) else { return };
            let (d0, d3) = ((l.ctrl[1] - l.ctrl[0]).normalize_or_zero(), (l.ctrl[3] - l.ctrl[2]).normalize_or_zero());
            let (d0, d3) = (if d0.length() < 0.5 { -j.arms[l.from.0].dir() } else { d0 }, if d3.length() < 0.5 { j.arms[l.to.0].dir() } else { d3 });
            let Some(b) = j.bends.iter_mut().find(|(x, _)| *x == k) else { return };
            if e == 0 {
                b.1[0] = step((dr.to - l.ctrl[0]).dot(d0).max(0.0), 0.25);
            } else {
                b.1[1] = step((l.ctrl[3] - dr.to).dot(d3).max(0.0), 0.25);
            }
        }
        Grip::Box | Grip::Connect(_) | Grip::DrawCrossing => return,
    }
    cj.draft = Some(d);
}

/// Where the kerb lines of the corner after arm `i` meet.
fn apex(j: &crate::cjunction::Junction, plan: &Plan, i: usize) -> Option<DVec2> {
    let n = j.arms.len();
    let (a, b) = (&j.arms[i], &j.arms[(i + 1) % n]);
    let (pa, pb) = (a.at(0.0, plan.arms[i].gate_kerb.1), b.at(0.0, plan.arms[(i + 1) % n].gate_kerb.0));
    let (da, db) = (a.dir(), b.dir());
    let det = da.perp_dot(db);
    if det.abs() < 1e-9 {
        return None;
    }
    let s = (pb - pa).perp_dot(db) / det;
    Some(pa + da * s)
}

/// Letting go: a box picks, a click picks, a drawn crossing or way is made.
#[allow(clippy::too_many_arguments)]
fn finish(cj: &mut ComplexJunctions, dr: &Drag, view: &View, plan: &Plan, shift: bool, ctrl: bool, snap: bool) {
    match dr.grip {
        Grip::Box if dr.moved => {
            let r = Rect::from_two_pos(dr.from_screen, view.screen(dr.to));
            let mut got = Selection::new();
            if let Some(d) = &cj.draft {
                let j = &d.junction;
                let inr = |p: DVec2| r.contains(view.screen(p));
                for isl in &j.islands {
                    if !isl.pts.is_empty() && isl.pts.iter().all(|p| inr(*p)) {
                        got.insert(Item::Island(isl.id));
                    } else {
                        for (k, p) in isl.pts.iter().enumerate() {
                            if inr(*p) {
                                got.insert(Item::IslandPt(isl.id, k));
                            }
                        }
                    }
                }
                for c in &j.crossings {
                    if inr(c.a) && inr(c.b) {
                        got.insert(Item::Crossing(c.id));
                    }
                }
                for (i, a) in j.arms.iter().enumerate() {
                    if let Some(ap) = plan.arms.get(i)
                        && inr(a.at(ap.reach, 0.0))
                    {
                        got.insert(Item::Arm(a.id));
                    }
                }
            }
            if !shift && !ctrl {
                cj.sel.clear();
            }
            cj.sel.extend(got);
        }
        Grip::Box => {}
        Grip::Connect(from) => {
            let Some(d) = cj.draft.as_mut() else { return };
            let mut best: Option<(f64, (u32, u32))> = None;
            for (i, a) in d.junction.arms.iter().enumerate() {
                let Some(ap) = plan.arms.get(i) else { continue };
                for l in ap.gate.iter().filter(|l| l.way == Way::Out) {
                    let dd = (a.at(ap.gate_t, l.x) - dr.to).length();
                    if dd < (l.width / 2.0 + 1.0).max(view.m(12.0)) && best.map(|b| dd < b.0).unwrap_or(true) {
                        best = Some((dd, (a.id, l.id)));
                    }
                }
            }
            if let Some((_, to)) = best {
                let key = edit::connect(&mut d.junction, from, to);
                cj.sel = Selection::from([Item::Link(key)]);
            }
        }
        Grip::DrawCrossing => {
            let to = snapped(dr.to, snap);
            if let Some(d) = cj.draft.as_mut()
                && (to - dr.from).length() > 2.0
            {
                let id = edit::add_crossing(&mut d.junction, dr.from, to);
                cj.sel = Selection::from([Item::Crossing(id)]);
            }
        }
        _ => {
            if !dr.moved && let Some(it) = dr.click {
                select(cj, Some(it), shift, ctrl);
            }
        }
    }
    let _ = bez;
}

/// The button over a view that shows the whole junction again.
pub(crate) fn icon_fit(ui: &mut egui::Ui, rect: Rect) -> bool {
    let r = Rect::from_min_size(rect.left_top() + Vec2::new(6.0, 6.0), Vec2::splat(26.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    crate::icons::small(&mut child, crate::icons::Icon::Fit, tr("Show the whole junction (F)", "Показать весь перекрёсток (F)")).clicked()
}

#[cfg(test)]
pub(crate) fn lane_t_for_tests(ap: &crate::cjunction::geom::ArmPlan) -> f64 {
    lane_t(ap)
}
