//! The view's side of a custom shape's node mode (`shape_edit`): a press picks a node and
//! drags it straight away, Ctrl+click puts a node in (on a strip's line, or after the end of
//! the selected strip), the handles move, turn and scale the selected nodes, a box picks them.

use super::*;
use crate::shape_edit::Hit;

/// How soon a second click on a node takes its whole strip (ms).
const DOUBLE_MS: u128 = 450;

impl Editor {
    /// Whether a custom shape's nodes are being edited (Tab on a shape).
    pub fn shape_editing(&self) -> bool {
        self.shape.as_ref().is_some_and(|s| s.editing)
    }

    /// The handles on the selected nodes, in the node mode (None outside it).
    pub(super) fn shape_gizmo(&self) -> Option<Option<crate::gizmo::Gizmo>> {
        let s = self.shape.as_ref().filter(|s| s.editing)?;
        Some(s.gizmo(match self.xform {
            Xform::Rotate => crate::gizmo::Mode::Rotate,
            Xform::Scale => crate::gizmo::Mode::Scale,
            _ => crate::gizmo::Mode::Move,
        }))
    }

    /// A press in the node mode (not on a handle): whether it was taken.
    pub(super) fn shape_press(&mut self, shift: bool) -> bool {
        let ctrl = self.ctrl_held;
        let at = match (self.snap_surface, self.surface) {
            (true, Some(q)) => Some(q),
            _ => self.cursor,
        };
        let (Some(s), Some(view)) = (self.shape.as_mut().filter(|s| s.editing), self.gizmo_view.clone()) else { return false };
        let hit = s.pick(&view);
        match hit {
            Some(Hit::Segment(id, p)) if ctrl => s.insert_on_segment(id, p),
            None if ctrl => match at {
                Some(c) => s.add_node_at(c),
                None => return true,
            },
            Some(Hit::Node(id)) => {
                let double = !shift && s.last_click.is_some_and(|(n, t)| n == id && t.elapsed().as_millis() < DOUBLE_MS);
                s.click(hit, shift, double);
                s.last_click = if double { None } else { Some((id, Instant::now())) };
                if shift && !s.sel.contains(&id) {
                    return true;
                }
            }
            _ => {
                s.click(hit, shift, false);
                return true;
            }
        }
        // (a node pressed, or just put in: it follows the mouse over the ground until let go)
        let Some(pivot) = s.sel_world() else { return true };
        let gz = crate::gizmo::Gizmo { mode: crate::gizmo::Mode::Move, pivot, axes: glam::DMat3::IDENTITY, allowed: [true; 3], cap: f64::INFINITY };
        self.drag = Drag::MeshGizmo { grab: crate::gizmo::Grab::new(gz, crate::gizmo::Part::Centre, &view), started: false };
        true
    }

    /// A handle (or a node) held in the node mode: the selected nodes follow.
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
        // (a node dragged over the ground keeps to the grid while snapping is on)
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

    /// The box let go in the node mode: the nodes inside it picked. Whether it was taken.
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

    /// The shape drawn by the view while its files are behind it, and its strips and nodes in
    /// the node mode.
    pub(super) fn shape_extras(&self, x: &mut FrameExtras) {
        if let (Some(s), Some(view)) = (self.shape.as_ref(), self.gizmo_view.as_ref()) {
            s.extras(view, x);
            if s.editing {
                x.hover = None;
            }
        }
    }
}
