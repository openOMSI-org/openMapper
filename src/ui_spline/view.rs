//! What the 2D and the 3D view share: a click picks, a drag on what is picked moves it, a
//! drag on nothing draws a box, and the handles (move, turn, scale) work the same in both.
//! Each view says where a place of the cross-section is on the screen and back.

use egui::{Color32, Pos2, Rect, Stroke, Vec2};

use super::{SplineEditor, Tool};
use crate::i18n::tr;
use crate::sli::edit::{self, Handle, Item, Selection};
use crate::sli::Sli;
use crate::theme::pal;

/// A view's way of laying the cross-section on the screen: `x` across (to the right), `h`
/// up, in metres.
pub(crate) trait Plane {
    fn screen(&self, x: f64, h: f64) -> Option<Pos2>;
    /// The place of the cross-section under a point of the screen.
    fn ground(&self, p: Pos2) -> Option<(f64, f64)>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    Flat,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    H,
}

/// A part of the handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// The square in the middle: anywhere.
    Free,
    Arrow(Axis),
    Ring,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DragKind {
    Move(Option<Axis>),
    Rotate,
    Scale(Option<Axis>),
    Box,
}

/// A drag in a view.
#[derive(Clone)]
pub(crate) struct Drag {
    pub which: Which,
    pub kind: DragKind,
    /// The file as it was when the drag began (each frame starts from it again).
    start: Sli,
    handles: Vec<Handle>,
    pivot: (f64, f64),
    /// The corner the drag snaps (the one nearest to where it began).
    anchor: (f64, f64),
    /// Where on the cross-section it began.
    from: (f64, f64),
    pub from_screen: Pos2,
    pub to_screen: Pos2,
    moved: bool,
    /// What a click without moving selects alone on letting go.
    click: Option<Item>,
    /// The 3D view: how far along the road the drag's slice is.
    pub slice: f32,
}

/// The colours of the views.
pub(crate) const PICKED: Color32 = Color32::from_rgb(235, 52, 52);
pub(crate) const CORNER: Color32 = Color32::from_rgb(255, 214, 40);
pub(crate) const RULER: Color32 = Color32::from_rgb(255, 214, 40);
pub(crate) const AXIS_X: Color32 = Color32::from_rgb(232, 64, 64);
pub(crate) const AXIS_H: Color32 = Color32::from_rgb(64, 200, 80);
pub(crate) const HEIGHT: Color32 = Color32::from_rgb(64, 200, 230);

pub(crate) fn path_colour(kind: i32) -> Color32 {
    match kind {
        0 => Color32::from_rgb(90, 170, 255),
        1 => Color32::from_rgb(120, 220, 120),
        2 => Color32::from_rgb(230, 150, 60),
        _ => Color32::from_rgb(200, 120, 220),
    }
}

/// Where the handles stand: in the middle of what moves.
pub(crate) fn pivot(ed: &SplineEditor) -> Option<(f64, f64)> {
    let hs = edit::handles(&ed.doc, &ed.sel, false);
    edit::centre(&ed.doc, &hs)
}

/// The screen directions of the axes at a place, and the pixels a metre takes there.
fn axes(plane: &dyn Plane, at: (f64, f64)) -> Option<(Pos2, Vec2, Vec2, f32)> {
    let o = plane.screen(at.0, at.1)?;
    let e = 0.01;
    let ax = plane.screen(at.0 + e, at.1)? - o;
    let ah = plane.screen(at.0, at.1 + e)? - o;
    let ppm = ax.length().max(ah.length()) / e as f32;
    if ppm < 1e-3 {
        return None;
    }
    Some((o, ax.normalized(), ah.normalized(), ppm))
}

const ARROW: f32 = 70.0;
const RING: f32 = 62.0;

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

/// The part of the handles under the pointer.
pub(crate) fn gizmo_hit(plane: &dyn Plane, at: (f64, f64), tool: Tool, p: Pos2) -> Option<Part> {
    let (o, ax, ah, _) = axes(plane, at)?;
    if (p - o).length() < 11.0 {
        return Some(Part::Free);
    }
    match tool {
        Tool::Move | Tool::Scale => {
            if dist_to_segment(p, o, o + ax * ARROW) < 8.0 {
                return Some(Part::Arrow(Axis::X));
            }
            if dist_to_segment(p, o, o + ah * ARROW) < 8.0 {
                return Some(Part::Arrow(Axis::H));
            }
            None
        }
        Tool::Rotate => ring_points(plane, at).windows(2).any(|w| dist_to_segment(p, w[0], w[1]) < 7.0).then_some(Part::Ring),
    }
}

/// The ring of the turning handle, as the view shows the cross-section's plane.
fn ring_points(plane: &dyn Plane, at: (f64, f64)) -> Vec<Pos2> {
    let Some((_, _, _, ppm)) = axes(plane, at) else { return Vec::new() };
    let r = (RING / ppm) as f64;
    (0..=48).filter_map(|k| {
        let t = k as f64 / 48.0 * std::f64::consts::TAU;
        plane.screen(at.0 + r * t.cos(), at.1 + r * t.sin())
    }).collect()
}

/// Draw the handles of `tool` at `at`.
pub(crate) fn gizmo_draw(p: &egui::Painter, plane: &dyn Plane, at: (f64, f64), tool: Tool, hover: Option<Part>, active: Option<DragKind>) {
    let Some((o, ax, ah, _)) = axes(plane, at) else { return };
    let lit = |part: Part, c: Color32| if hover == Some(part) { Color32::WHITE } else { c };
    match tool {
        Tool::Move | Tool::Scale => {
            for (axis, dir, col) in [(Axis::X, ax, AXIS_X), (Axis::H, ah, AXIS_H)] {
                let col = lit(Part::Arrow(axis), col);
                let end = o + dir * ARROW;
                p.line_segment([o, end], Stroke::new(3.0, col));
                let side = Vec2::new(-dir.y, dir.x);
                if tool == Tool::Move {
                    p.add(egui::Shape::convex_polygon(vec![end + dir * 14.0, end + side * 6.0, end - side * 6.0], col, Stroke::NONE));
                } else {
                    p.rect_filled(Rect::from_center_size(end + dir * 5.0, Vec2::splat(11.0)), 1.0, col);
                }
            }
        }
        Tool::Rotate => {
            let pts = ring_points(plane, at);
            let col = lit(Part::Ring, Color32::from_rgb(80, 150, 255));
            p.add(egui::Shape::line(pts, Stroke::new(3.0, col)));
        }
    }
    let free = lit(Part::Free, if active.is_some() { Color32::WHITE } else { Color32::from_rgb(255, 255, 255).gamma_multiply(0.85) });
    p.circle_stroke(o, 9.0, Stroke::new(2.0, free));
    p.circle_filled(o, 3.0, PICKED);
}

/// What a view says is under a point: the item and how far along the road.
pub(crate) type Pick<'a> = &'a dyn Fn(&SplineEditor, Pos2) -> Option<(Item, f32)>;

/// The press, the drag and the letting go of the primary button in a view. `pick` says what
/// is under a point (and how far along the road), `boxed` what lies in a box.
pub(crate) fn interact(
    ed: &mut SplineEditor,
    ui: &egui::Ui,
    resp: &egui::Response,
    which: Which,
    plane_at: &dyn Fn(f32) -> Box<dyn Plane>,
    pick: Pick,
    boxed: &dyn Fn(&SplineEditor, Rect) -> Selection,
) {
    let (pressed, down, released, mods, pos) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.modifiers, i.pointer.interact_pos()));
    let Some(pos) = pos else { return };
    if pressed && resp.hovered() {
        let gizmo = pivot(ed).filter(|_| !ed.sel.is_empty()).and_then(|pv| gizmo_hit(&*plane_at(0.0), pv, ed.tool, pos).map(|g| (g, pv)));
        if let Some((part, pv)) = gizmo {
            let kind = match (ed.tool, part) {
                (Tool::Move, Part::Arrow(a)) => DragKind::Move(Some(a)),
                (Tool::Scale, Part::Arrow(a)) => DragKind::Scale(Some(a)),
                (Tool::Scale, Part::Free) => DragKind::Scale(None),
                (Tool::Rotate, Part::Ring) => DragKind::Rotate,
                _ => DragKind::Move(None),
            };
            begin(ed, which, kind, pos, 0.0, &*plane_at(0.0), Some(pv), None);
        } else if let Some((item, slice)) = pick(ed, pos) {
            if mods.shift {
                ed.sel.insert(item);
            } else if mods.command {
                if !ed.sel.remove(&item) {
                    ed.sel.insert(item);
                }
            } else {
                let click = ed.sel.contains(&item).then_some(item);
                if click.is_none() {
                    ed.sel = Selection::from([item]);
                }
                begin(ed, which, DragKind::Move(None), pos, slice, &*plane_at(slice), None, click);
            }
        } else {
            begin(ed, which, DragKind::Box, pos, 0.0, &*plane_at(0.0), None, None);
        }
    }
    let Some(d) = ed.drag.clone() else { return };
    if d.which != which {
        return;
    }
    if down {
        update(ed, &*plane_at(d.slice), pos, mods.command);
    }
    if released || !down {
        let d = ed.drag.take().unwrap();
        match d.kind {
            DragKind::Box if d.moved => {
                let r = Rect::from_two_pos(d.from_screen, d.to_screen);
                let got = boxed(ed, r);
                if !(mods.shift || mods.command) {
                    ed.sel.clear();
                }
                if mods.command && !mods.shift {
                    for it in got {
                        if !ed.sel.remove(&it) {
                            ed.sel.insert(it);
                        }
                    }
                } else {
                    ed.sel.extend(got);
                }
            }
            DragKind::Box => {
                if !(mods.shift || mods.command) {
                    ed.sel.clear();
                }
            }
            _ if !d.moved => {
                if let Some(it) = d.click {
                    ed.sel = Selection::from([it]);
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn begin(ed: &mut SplineEditor, which: Which, kind: DragKind, pos: Pos2, slice: f32, plane: &dyn Plane, pivot: Option<(f64, f64)>, click: Option<Item>) {
    let handles = edit::handles(&ed.doc, &ed.sel, ed.join);
    let from = plane.ground(pos).unwrap_or((0.0, 0.0));
    let pivot = pivot.or_else(|| self::pivot(ed)).unwrap_or(from);
    // (the corner a moved selection snaps by: the one nearest to where the drag took it)
    let anchor = handles.iter().filter_map(|h| edit::pos(&ed.doc, *h)).min_by(|a, b| {
        let d = |p: &(f64, f64)| (p.0 - from.0).powi(2) + (p.1 - from.1).powi(2);
        d(a).total_cmp(&d(b))
    });
    ed.drag = Some(Drag { which, kind, start: ed.doc.clone(), handles, pivot, anchor: anchor.unwrap_or(from), from, from_screen: pos, to_screen: pos, moved: false, click, slice });
}

/// Follow the pointer: the file is made again from where the drag began each frame.
fn update(ed: &mut SplineEditor, plane: &dyn Plane, pos: Pos2, invert_snap: bool) {
    let Some(d) = ed.drag.as_mut() else { return };
    d.to_screen = pos;
    if !d.moved && (pos - d.from_screen).length() < 3.0 {
        return;
    }
    d.moved = true;
    if d.kind == DragKind::Box {
        return;
    }
    let Some(now) = plane.ground(pos) else { return };
    let snap = ed.snap != invert_snap;
    let grid = if snap { ed.grid } else { 0.0 };
    let mut doc = d.start.clone();
    match d.kind {
        DragKind::Move(axis) => {
            let (mut dx, mut dh) = (now.0 - d.from.0, now.1 - d.from.1);
            match axis {
                Some(Axis::X) => dh = 0.0,
                Some(Axis::H) => dx = 0.0,
                None => {}
            }
            if grid > 0.0 {
                if axis != Some(Axis::H) {
                    dx = edit::snap(d.anchor.0 + dx, grid) - d.anchor.0;
                }
                if axis != Some(Axis::X) {
                    dh = edit::snap(d.anchor.1 + dh, grid) - d.anchor.1;
                }
            }
            edit::move_by(&mut doc, &d.handles, dx, dh);
        }
        DragKind::Rotate => {
            let a0 = (d.from.1 - d.pivot.1).atan2(d.from.0 - d.pivot.0);
            let a1 = (now.1 - d.pivot.1).atan2(now.0 - d.pivot.0);
            let mut a = a1 - a0;
            if snap {
                let step = 5f64.to_radians();
                a = (a / step).round() * step;
            }
            edit::rotate(&mut doc, &d.handles, d.pivot, a);
        }
        DragKind::Scale(axis) => {
            let f = |a: f64, b: f64| if a.abs() > 1e-4 { b / a } else { 1.0 };
            let (mut sx, mut sh) = (f(d.from.0 - d.pivot.0, now.0 - d.pivot.0), f(d.from.1 - d.pivot.1, now.1 - d.pivot.1));
            match axis {
                Some(Axis::X) => sh = 1.0,
                Some(Axis::H) => sx = 1.0,
                None => {
                    let r0 = ((d.from.0 - d.pivot.0).powi(2) + (d.from.1 - d.pivot.1).powi(2)).sqrt();
                    let r1 = ((now.0 - d.pivot.0).powi(2) + (now.1 - d.pivot.1).powi(2)).sqrt();
                    sx = f(r0, r1);
                    sh = sx;
                }
            }
            if snap {
                sx = (sx * 20.0).round() / 20.0;
                sh = (sh * 20.0).round() / 20.0;
            }
            edit::scale(&mut doc, &d.handles, d.pivot, sx, sh);
        }
        DragKind::Box => {}
    }
    ed.doc = doc;
}

/// What the drag is doing, for the line under the view.
pub(crate) fn drag_text(ed: &SplineEditor) -> Option<String> {
    let d = ed.drag.as_ref()?;
    if !d.moved {
        return None;
    }
    let a = d.anchor;
    let now = d.handles.iter().filter_map(|h| edit::pos(&ed.doc, *h)).min_by(|p, q| {
        let dd = |p: &(f64, f64)| (p.0 - a.0).powi(2) + (p.1 - a.1).powi(2);
        dd(p).total_cmp(&dd(q))
    })?;
    Some(match d.kind {
        DragKind::Move(_) => {
            let (dx, dh) = (now.0 - a.0, now.1 - a.1);
            format!("Δx {dx:+.3} m   Δh {dh:+.3} m")
        }
        DragKind::Rotate => tr("Turning (Ctrl: free)", "Поворот (Ctrl: свободно)").to_string(),
        DragKind::Scale(_) => tr("Scaling (Ctrl: free)", "Масштаб (Ctrl: свободно)").to_string(),
        DragKind::Box => return None,
    })
}

/// The box being drawn.
pub(crate) fn draw_box(p: &egui::Painter, ed: &SplineEditor, which: Which) {
    if let Some(d) = &ed.drag && d.which == which && d.kind == DragKind::Box && d.moved {
        let r = Rect::from_two_pos(d.from_screen, d.to_screen);
        p.rect(r, 0.0, pal().accent.gamma_multiply(0.12), Stroke::new(1.0, pal().accent), egui::StrokeKind::Inside);
    }
}

/// Dashes of a vertical line from `a` down to `b`.
pub(crate) fn dashed(p: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    let len = (b - a).length();
    if len < 1.0 {
        return;
    }
    let dir = (b - a) / len;
    let mut t = 0.0;
    while t < len {
        let e = (t + 5.0).min(len);
        p.line_segment([a + dir * t, a + dir * e], stroke);
        t += 9.0;
    }
}

/// The widths along the ruler under the cross-section: a yellow line, a dashed red line down
/// from every corner, the width between neighbours written under it (on a second row when
/// the first is full, left out when both are).
pub(crate) fn ruler(p: &egui::Painter, ed: &SplineEditor, plane: &dyn Plane, base: f64, below: Vec2) {
    let xs = edit::ruler(&ed.doc);
    if xs.len() < 2 {
        return;
    }
    let (Some(a), Some(b)) = (plane.screen(xs[0], base), plane.screen(xs[xs.len() - 1], base)) else { return };
    let (a, b) = (a + below, b + below);
    p.line_segment([a, b], Stroke::new(2.0, RULER));
    for x in &xs {
        let top = edit::all_points(&ed.doc).filter(|(_, _, q)| (q.x - x).abs() < edit::JOIN).map(|(_, _, q)| q.h).fold(f64::NEG_INFINITY, f64::max);
        if let (Some(t), Some(f)) = (plane.screen(*x, top), plane.screen(*x, base)) {
            dashed(p, t, f + below, Stroke::new(1.0, PICKED.gamma_multiply(0.85)));
        }
    }
    let font = egui::FontId::proportional(12.0);
    let mut row_end = [f32::NEG_INFINITY; 2];
    let along = (b - a).normalized();
    let down = Vec2::new(-along.y, along.x);
    let down = if down.y < 0.0 { -down } else { down };
    for w in xs.windows(2) {
        let (Some(l), Some(r)) = (plane.screen(w[0], base), plane.screen(w[1], base)) else { continue };
        let text = format!("{} m", trim(w[1] - w[0]));
        let galley = p.layout_no_wrap(text, font.clone(), RULER);
        let mid = (l + r.to_vec2()) / 2.0 + below;
        let half = galley.size().x * 0.5 + 3.0;
        let at = mid.to_vec2().dot(along);
        for (row, end) in row_end.iter_mut().enumerate() {
            if at - half > *end {
                let c = mid + down * (9.0 + row as f32 * 15.0);
                p.galley(c - galley.size() * 0.5, galley, RULER);
                *end = at + half;
                break;
            }
        }
    }
}

/// A width as the ruler writes it: to the centimetre, or the millimetre when it is small.
pub(crate) fn trim(v: f64) -> String {
    let s = if v.abs() < 0.1 { format!("{v:.3}") } else { format!("{v:.2}") };
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}
