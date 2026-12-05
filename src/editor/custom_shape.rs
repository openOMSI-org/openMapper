//! The view's side of custom shapes (`shape_edit`): an outline clicked out vertex by vertex as a
//! lake's shore is (a new shape, or a hole in one), and the vertex mode: a press picks a vertex
//! and drags it straight away, Ctrl+click puts one in, the handles move, turn and scale the
//! selected vertices, a box picks them.

use super::*;
use crate::shape_edit::{Draw, Hit};

/// How soon a second click on a vertex takes its whole outline or hole (ms).
const DOUBLE_MS: u128 = 450;

impl Editor {
    /// Whether a custom shape's vertices are being edited (Tab on a shape).
    pub fn shape_editing(&self) -> bool {
        self.shape.as_ref().is_some_and(|s| s.editing)
    }

    /// Clicking out a new shape's outline, or a hole: the clicks on the map are its vertices.
    pub fn shape_drawing(&self) -> bool {
        self.shape_draw.is_some()
    }

    /// Begin clicking out a new shape (`hole_in`: a hole in that shape).
    pub fn start_shape_draw(&mut self, hole_in: Option<Sel>) {
        self.set_tool(Tool::Select);
        self.shape_draw = Some(Draw { pts: Vec::new(), hole_in });
        self.toast(tr("Click the vertices on the ground or the road; the first one again or Enter closes the outline, a right click or Esc takes the last one back", "Кликайте по вершинам на земле или дороге; снова первая или Enter замыкает контур, правый клик или Esc убирает последнюю"));
    }

    /// The outline clicked so far closed (Enter, or a click on its first vertex): handed to the
    /// app to make the shape (or cut the hole). Too few vertices: said so.
    pub fn finish_shape_draw(&mut self) {
        let Some(d) = self.shape_draw.take() else { return };
        if d.pts.len() < 3 {
            self.toast(tr("A shape needs three vertices", "Для формы нужны три вершины"));
            self.shape_draw = Some(d);
            return;
        }
        match d.hole_in {
            Some(inst) => {
                if let Some(s) = self.shape.as_mut().filter(|s| s.inst == inst) {
                    s.add_hole(&d.pts);
                    s.editing = true;
                }
            }
            None => self.shape_new = Some(d.pts),
        }
    }

    /// A right click or Esc while an outline is clicked out: its last vertex taken back (with
    /// none left, the drawing is over). Whether it was taken.
    pub fn shape_draw_back(&mut self) -> bool {
        let Some(d) = self.shape_draw.as_mut() else { return false };
        if d.pts.pop().is_none() {
            self.shape_draw = None;
        }
        true
    }

    /// The handles on the selected vertices, in the vertex mode (None outside it).
    pub(super) fn shape_gizmo(&self) -> Option<Option<crate::gizmo::Gizmo>> {
        let s = self.shape.as_ref().filter(|s| s.editing)?;
        Some(s.gizmo(match self.xform {
            Xform::Rotate => crate::gizmo::Mode::Rotate,
            Xform::Scale => crate::gizmo::Mode::Scale,
            _ => crate::gizmo::Mode::Move,
        }))
    }

    /// A press while an outline is clicked out, or in the vertex mode (not on a handle):
    /// whether it was taken.
    pub(super) fn shape_press(&mut self, shift: bool) -> bool {
        let at = match (self.snap_surface, self.surface) {
            (true, Some(q)) => Some(q),
            _ => self.cursor,
        };
        if self.shape_draw.is_some() {
            let close = self.close_radius();
            let done = match (self.shape_draw.as_mut(), at) {
                (Some(d), Some(c)) => d.click(c, close),
                _ => false,
            };
            if done {
                self.finish_shape_draw();
            }
            return true;
        }
        let ctrl = self.ctrl_held;
        let (Some(s), Some(view)) = (self.shape.as_mut().filter(|s| s.editing), self.gizmo_view.clone()) else { return false };
        let hit = s.pick(&view);
        match hit {
            Some(Hit::Edge(r, i, p)) if ctrl => s.add_vertex(s.world(p), Some((r, i, p))),
            None | Some(Hit::Face(_)) | Some(Hit::Pair(..)) if ctrl => match at {
                Some(c) => s.add_vertex(c, None),
                None => return true,
            },
            Some(Hit::Vertex(id)) => {
                let double = !shift && s.last_click.is_some_and(|(n, t)| n == id && t.elapsed().as_millis() < DOUBLE_MS);
                s.click(hit, shift, double);
                s.last_click = if double { None } else { Some((id, Instant::now())) };
                if shift && !s.sel.contains(&id) {
                    return true;
                }
            }
            Some(h) => {
                // (an edge, a face or the whole mesh: picked, and dragged straight away)
                s.click(Some(h), shift, false);
                let held = match h {
                    Hit::Face(f) => s.pick == crate::shape_edit::Pick::Whole || s.faces.contains(&f),
                    Hit::Pair(a, b) => s.sel.contains(&a) && s.sel.contains(&b),
                    _ => !s.sel.is_empty(),
                };
                if !held {
                    return true;
                }
            }
            None => {
                s.click(None, shift, false);
                return true;
            }
        }
        // (a vertex pressed, or just put in: it follows the mouse over the ground until let go)
        let Some(pivot) = s.sel_world() else { return true };
        let gz = crate::gizmo::Gizmo { mode: crate::gizmo::Mode::Move, pivot, axes: glam::DMat3::IDENTITY, allowed: [true; 3], cap: f64::INFINITY };
        self.drag = Drag::MeshGizmo { grab: crate::gizmo::Grab::new(gz, crate::gizmo::Part::Centre, &view), started: false };
        true
    }

    /// A handle (or a vertex) held in the vertex mode: the selected vertices follow.
    pub(super) fn shape_drag(&mut self, grab: crate::gizmo::Grab, started: bool) {
        let (Some(view), Some(s)) = (self.gizmo_view.clone(), self.shape.as_mut()) else { return };
        if !started {
            if !grab.moved(&view) {
                return;
            }
            s.begin_drag();
            self.drag = Drag::MeshGizmo { grab, started: true };
        }
        let mut change = grab.change(&view, self.snap_angle.then_some(self.angle_step));
        // (a vertex dragged over the ground keeps to the grid while snapping is on)
        if let (crate::gizmo::Change::Move(d), true) = (change, self.snap_grid) {
            let to = self.snap_point((grab.gizmo.pivot + d).truncate());
            change = crate::gizmo::Change::Move(DVec3::new(to.x - grab.gizmo.pivot.x, to.y - grab.gizmo.pivot.y, d.z));
        }
        let Some(s) = self.shape.as_mut() else { return };
        s.drag(change, grab.gizmo.pivot);
        self.xform_value = match change {
            crate::gizmo::Change::Move(d) => d.length(),
            crate::gizmo::Change::Turn(_, deg) => deg,
            crate::gizmo::Change::Scale(f) => f.max_element().max(f.min_element()),
        };
    }

    /// The box let go in the vertex mode: the vertices inside it picked. Whether it was taken.
    pub(super) fn shape_box(&mut self, a: (f32, f32), b: (f32, f32), view: (f32, f32), add: bool) -> bool {
        let (Some(s), Some(gv)) = (self.shape.as_mut().filter(|s| s.editing), self.gizmo_view.as_ref()) else { return false };
        if (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0 {
            if !add {
                s.click(None, false, false);
            }
            return true;
        }
        s.box_select(gv, DVec2::new((a.0 - view.0) as f64, (a.1 - view.1) as f64), DVec2::new((b.0 - view.0) as f64, (b.1 - view.1) as f64), add);
        true
    }

    /// The shape drawn by the view while its files are behind it, its outline and vertices in
    /// the vertex mode, and an outline being clicked out.
    pub(super) fn shape_extras(&self, x: &mut FrameExtras) {
        let Some(view) = self.gizmo_view.as_ref() else { return };
        if let Some(s) = self.shape.as_ref() {
            s.extras(view, x);
            if s.editing {
                x.hover = None;
            }
        }
        if let Some(d) = &self.shape_draw {
            d.extras(view, self.cursor.filter(|_| self.cursor_in_view), x);
            x.hover = None;
        }
    }
}
