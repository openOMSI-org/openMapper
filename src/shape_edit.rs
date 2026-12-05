//! Editing a custom shape (`shape`) in the view: its nodes picked with a click (Shift adds, a
//! second click soon takes the whole strip) or a box, moved, turned and scaled with the
//! handles or dragged straight away, put in with Ctrl+click and taken away with Delete; its
//! strips added, taken away, turned round and put in another order in the panel. With Fit
//! To Mesh on, each change, and each move of the whole object, lays it again on what is
//! under it.
//!
//! The session lives as long as the shape's object is selected; `editing` is the node mode
//! (Tab). Its mesh is made again after each change (by the app, which has the models of what
//! is under it) and drawn here until its files have been written and read back.

use std::collections::BTreeSet;
use std::time::Instant;

use glam::{DMat4, DQuat, DVec2, DVec3, Mat4, Vec3};

use crate::doc::Sel;
use crate::editable::{self, Source};
use crate::gizmo::{self, View};
use crate::install::Roots;
use crate::render::{FrameExtras, OverlayPoint};
use crate::shape::{CustomShape, NodeId, UV_CHECK};
use crate::shape_fit::Cover;

/// What is under the cursor in the node mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Node(NodeId),
    /// A point (the object's frame) on the line from this node to the next of its strip.
    Segment(NodeId, Vec3),
}

/// How many points from a node or a strip's line a click still takes it.
const PICK_PX: f64 = 9.0;

/// The colours the strips are told apart by.
const STRIP_COLORS: [[f32; 4]; 6] = [[0.98, 0.82, 0.2, 1.0], [0.3, 0.85, 1.0, 1.0], [1.0, 0.45, 0.75, 1.0], [0.55, 1.0, 0.45, 1.0], [0.75, 0.6, 1.0, 1.0], [1.0, 0.62, 0.3, 1.0]];
const PICKED: [f32; 4] = [1.0, 0.55, 0.12, 1.0];

pub struct Session {
    /// The object's file, and the map object it stands as.
    pub rel: String,
    pub inst: Sel,
    pub src: Source,
    /// The node mode: nodes are picked and moved, not the object.
    pub editing: bool,
    pub sel: BTreeSet<NodeId>,
    pub hover: Option<Hit>,
    /// The last node clicked, and when (a second click soon takes its strip).
    pub last_click: Option<(NodeId, Instant)>,
    /// The files need writing (since `changed_at`).
    pub dirty: bool,
    changed_at: Instant,
    /// Its mesh is to be made again (with the surface under it, by the app).
    pub rebuild: bool,
    /// Where its map object stands, set each frame; where it stood when last laid on what is
    /// under it.
    pub place: DMat4,
    pub laid_at: Option<DMat4>,
    /// What is under it (Fit To Mesh), and whether that is to be gathered again.
    pub cover: Option<Cover>,
    pub cover_stale: bool,
    pub cover_at: Instant,
    undo: Vec<(CustomShape, BTreeSet<NodeId>)>,
    redo: Vec<(CustomShape, BTreeSet<NodeId>)>,
    drag_base: Option<CustomShape>,
    /// A number of the panel is being dragged: its changes are one step of undo.
    pub panel_drag: bool,
    /// The object's `texture` folder.
    pub tex_dir: std::path::PathBuf,
}

impl Session {
    #[cfg(test)]
    pub fn open(roots: &Roots, rel: &str, inst: Sel) -> Option<Session> {
        let src = editable::load(roots, rel)?;
        src.shape.as_ref()?;
        Some(Session::of(src, rel, inst, editable::folder_of(roots, rel).0.join("texture")))
    }

    pub fn of(src: Source, rel: &str, inst: Sel, tex_dir: std::path::PathBuf) -> Session {
        Session {
            rel: rel.to_string(),
            inst,
            src,
            editing: false,
            sel: BTreeSet::new(),
            hover: None,
            last_click: None,
            dirty: false,
            changed_at: Instant::now(),
            rebuild: false,
            place: DMat4::IDENTITY,
            laid_at: None,
            cover: None,
            cover_stale: true,
            cover_at: Instant::now(),
            undo: Vec::new(),
            redo: Vec::new(),
            drag_base: None,
            panel_drag: false,
            tex_dir,
        }
    }

    pub fn shape(&self) -> &CustomShape {
        self.src.shape.as_ref().expect("a shape's session")
    }

    pub fn shape_mut(&mut self) -> &mut CustomShape {
        self.src.shape.get_or_insert_with(CustomShape::default)
    }

    /// Keep things as they are before a change, for undo.
    pub fn checkpoint(&mut self) {
        self.undo.push((self.shape().clone(), self.sel.clone()));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The shape changed in the panel to `after` from `before`: kept for undo unless a drag of
    /// the same number goes on.
    pub fn panel_change(&mut self, before: CustomShape, after: CustomShape, dragging: bool) {
        if !self.panel_drag {
            self.undo.push((before, self.sel.clone()));
            self.redo.clear();
        }
        self.panel_drag = dragging;
        *self.shape_mut() = after;
        self.changed();
    }

    /// The shape changed: its mesh is made again and its files written once it rests.
    pub fn changed(&mut self) {
        self.rebuild = true;
        self.dirty = true;
        self.changed_at = Instant::now();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some((s, sel)) = self.undo.pop() {
            let now = (std::mem::replace(self.shape_mut(), s), std::mem::replace(&mut self.sel, sel));
            self.redo.push(now);
            self.after_undo();
        }
    }

    pub fn redo(&mut self) {
        if let Some((s, sel)) = self.redo.pop() {
            let now = (std::mem::replace(self.shape_mut(), s), std::mem::replace(&mut self.sel, sel));
            self.undo.push(now);
            self.after_undo();
        }
    }

    fn after_undo(&mut self) {
        let shape = self.shape().clone();
        self.sel.retain(|id| shape.node(*id).is_some());
        self.drag_base = None;
        self.changed();
    }

    /// The mesh made again from the strips: laid on what is under it, when fitted, by `lay`
    /// (a world point to where it goes).
    pub fn build(&mut self, lay: Option<&dyn Fn(DVec3) -> DVec3>) {
        let place = self.place;
        let inv = place.inverse();
        let fit = lay.map(|lay| move |p: Vec3| -> Vec3 { inv.transform_point3(lay(place.transform_point3(p.as_dvec3()))).as_vec3() });
        let fitting = self.shape().fit.on && fit.is_some();
        let fit_ref = fit.as_ref().filter(|_| fitting).map(|f| f as &dyn Fn(Vec3) -> Vec3);
        if let Some(f) = fit_ref {
            self.shape_mut().fit_nodes(f);
            self.laid_at = Some(place);
        }
        let model = self.shape().model(fit_ref);
        self.src.model = model;
        self.src.extra = crate::shape::with_surface(&self.src.extra, self.shape().surface);
        self.rebuild = false;
    }

    /// Write the files once a change has rested a moment (or at once with `now`): whether
    /// they were written. A shape with no texture of its own gets the UV check.
    pub fn write_if_due(&mut self, roots: &Roots, now: bool) -> anyhow::Result<bool> {
        if !self.dirty || self.rebuild || self.drag_base.is_some() || (!now && self.changed_at.elapsed().as_millis() < 300) {
            return Ok(false);
        }
        if self.shape().texture.is_none() {
            write_uv_check(&self.tex_dir)?;
        }
        editable::save(roots, &self.rel, &self.src)?;
        self.dirty = false;
        Ok(true)
    }

    /// The mesh shown by the view itself, the map object hidden: while the files are behind
    /// the shape (a drag, a change not written yet).
    pub fn drawn_here(&self) -> bool {
        self.dirty || self.rebuild || self.drag_base.is_some()
    }

    // ------------------------------------------------------------------------- the view

    fn world(&self, p: Vec3) -> DVec3 {
        self.place.transform_point3(p.as_dvec3())
    }

    fn rotation(&self) -> DQuat {
        let (_, r, _) = self.place.to_scale_rotation_translation();
        r
    }

    /// The node nearest the cursor on the screen within a few points, else the nearest line
    /// of a strip.
    pub fn pick(&self, view: &View) -> Option<Hit> {
        let shape = self.shape();
        let mut best: Option<(f64, NodeId)> = None;
        for (id, p) in shape.nodes() {
            let Some(s) = view_px(view, self.world(p)) else { continue };
            let d = (s - view.pointer).length();
            if d <= PICK_PX && best.is_none_or(|b| d < b.0) {
                best = Some((d, id));
            }
        }
        if let Some((_, id)) = best {
            return Some(Hit::Node(id));
        }
        let mut seg: Option<(f64, NodeId, Vec3)> = None;
        for (si, st) in shape.strips.iter().enumerate() {
            for (ni, w) in st.nodes.windows(2).enumerate() {
                let (Some(a), Some(b)) = (view_px(view, self.world(w[0])), view_px(view, self.world(w[1]))) else { continue };
                let ab = b - a;
                let t = if ab.length_squared() < 1e-9 { 0.0 } else { ((view.pointer - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
                let d = (a + ab * t - view.pointer).length();
                if d <= PICK_PX * 0.7 && seg.is_none_or(|s| d < s.0) {
                    seg = Some((d, (si, ni), w[0] + (w[1] - w[0]) * t as f32));
                }
            }
        }
        seg.map(|(_, id, p)| Hit::Segment(id, p))
    }

    /// A click on `hit`: that node (or that strip, for a line or a second click soon on a
    /// node) is selected, added with `shift`; on nothing, the selection is let go.
    pub fn click(&mut self, hit: Option<Hit>, shift: bool, whole_strip: bool) {
        let strip_of = |s: &Session, i: usize| -> Vec<NodeId> { (0..s.shape().strips.get(i).map_or(0, |st| st.nodes.len())).map(|n| (i, n)).collect() };
        match hit {
            Some(Hit::Node(id)) if whole_strip => {
                if !shift {
                    self.sel.clear();
                }
                self.sel.extend(strip_of(self, id.0));
            }
            Some(Hit::Node(id)) => {
                if shift {
                    if !self.sel.remove(&id) {
                        self.sel.insert(id);
                    }
                } else if !self.sel.contains(&id) {
                    self.sel.clear();
                    self.sel.insert(id);
                }
            }
            Some(Hit::Segment(id, _)) => {
                if !shift {
                    self.sel.clear();
                }
                self.sel.extend(strip_of(self, id.0));
            }
            None => {
                if !shift {
                    self.sel.clear();
                }
            }
        }
    }

    /// The nodes inside the box (view points) selected, added to the selection with `add`.
    pub fn box_select(&mut self, view: &View, a: DVec2, b: DVec2, add: bool) {
        let (lo, hi) = (a.min(b), a.max(b));
        if !add {
            self.sel.clear();
        }
        let inside: Vec<NodeId> = self.shape().nodes().filter(|(_, p)| view_px(view, self.world(*p)).is_some_and(|s| s.x >= lo.x && s.x <= hi.x && s.y >= lo.y && s.y <= hi.y)).map(|(id, _)| id).collect();
        self.sel.extend(inside);
    }

    /// The middle of the selected nodes, in the object's frame.
    pub fn sel_center(&self) -> Option<Vec3> {
        let pts: Vec<Vec3> = self.sel.iter().filter_map(|id| self.shape().node(*id)).collect();
        (!pts.is_empty()).then(|| pts.iter().sum::<Vec3>() / pts.len() as f32)
    }

    /// The middle of the selected nodes in the world.
    pub fn sel_world(&self) -> Option<DVec3> {
        self.sel_center().map(|c| self.world(c))
    }

    pub fn gizmo(&self, mode: gizmo::Mode) -> Option<gizmo::Gizmo> {
        let c = self.sel_world()?;
        Some(gizmo::Gizmo { mode, pivot: c, axes: glam::DMat3::from_quat(self.rotation()), allowed: [true; 3], cap: f64::INFINITY })
    }

    pub fn begin_drag(&mut self) {
        self.checkpoint();
        self.drag_base = Some(self.shape().clone());
        self.cover_stale = true;
    }

    /// A handle dragged: the selected nodes moved, turned or scaled from where they were.
    pub fn drag(&mut self, change: gizmo::Change, pivot: DVec3) {
        let Some(base) = self.drag_base.clone() else { return };
        let inv = self.rotation().inverse();
        let c = self.place.inverse().transform_point3(pivot).as_vec3();
        let m = match change {
            gizmo::Change::Move(d) => Mat4::from_translation((inv * d).as_vec3()),
            gizmo::Change::Turn(axis, deg) => {
                let a = (inv * axis).as_vec3().normalize();
                Mat4::from_translation(c) * Mat4::from_axis_angle(a, (deg as f32).to_radians()) * Mat4::from_translation(-c)
            }
            gizmo::Change::Scale(s) => Mat4::from_translation(c) * Mat4::from_scale(s.as_vec3()) * Mat4::from_translation(-c),
        };
        let sel = self.sel.clone();
        let shape = self.shape_mut();
        *shape = base;
        for id in sel {
            if let Some(p) = shape.node_mut(id) {
                *p = m.transform_point3(*p);
            }
        }
        self.rebuild = true;
    }

    pub fn end_drag(&mut self) {
        if self.drag_base.take().is_some() {
            self.changed();
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag_base.is_some()
    }

    pub fn cancel_drag(&mut self) {
        if let Some(base) = self.drag_base.take() {
            *self.shape_mut() = base;
            self.undo.pop();
            self.changed();
        }
    }

    /// A change of the panel or a key: kept for undo, then made.
    pub fn apply(&mut self, f: impl FnOnce(&mut CustomShape, &mut BTreeSet<NodeId>)) {
        self.checkpoint();
        let mut sel = std::mem::take(&mut self.sel);
        f(self.shape_mut(), &mut sel);
        self.sel = sel;
        let shape = self.shape().clone();
        self.sel.retain(|id| shape.node(*id).is_some());
        self.changed();
    }

    /// The selected nodes taken away (strips left empty go too).
    pub fn delete_selected(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        let ids: Vec<NodeId> = self.sel.iter().copied().collect();
        self.apply(|s, sel| {
            s.delete(&ids);
            sel.clear();
        });
    }

    /// A node put in after each selected one (halfway to the next); the new ones selected.
    pub fn insert_after_selected(&mut self) {
        let ids: Vec<NodeId> = self.sel.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        self.apply(|s, sel| {
            sel.clear();
            // (from the last, so the ones before keep their places)
            let mut made = Vec::new();
            for id in ids.into_iter().rev() {
                if let Some(n) = s.insert_after(id) {
                    for m in &mut made {
                        let m: &mut NodeId = m;
                        if m.0 == n.0 && m.1 >= n.1 {
                            m.1 += 1;
                        }
                    }
                    made.push(n);
                }
            }
            sel.extend(made);
        });
    }

    /// A node at `world` put on the strip of the selection: after its last node when that is
    /// selected (or nothing is), before its first when that is; a new strip if there is none.
    pub fn add_node_at(&mut self, world: DVec3) {
        let p = self.place.inverse().transform_point3(world).as_vec3();
        let sel: Vec<NodeId> = self.sel.iter().copied().collect();
        self.apply(|s, out| {
            if s.strips.is_empty() {
                s.strips.push(crate::shape::Strip { nodes: vec![p] });
                out.clear();
                out.insert((0, 0));
                return;
            }
            let strip = sel.first().map(|id| id.0).unwrap_or(s.strips.len() - 1).min(s.strips.len() - 1);
            let at_start = sel.len() == 1 && sel[0].1 == 0 && s.strips[strip].nodes.len() > 1;
            let st = &mut s.strips[strip].nodes;
            let id = if at_start {
                st.insert(0, p);
                (strip, 0)
            } else {
                st.push(p);
                (strip, st.len() - 1)
            };
            out.clear();
            out.insert(id);
        });
    }

    /// A node put in where the cursor is on a strip's line; it is selected.
    pub fn insert_on_segment(&mut self, id: NodeId, p: Vec3) {
        self.apply(|s, sel| {
            if let Some(n) = s.insert_at(id, p) {
                sel.clear();
                sel.insert(n);
            }
        });
    }

    /// The strip of the selection (the first selected node's).
    pub fn sel_strip(&self) -> Option<usize> {
        self.sel.iter().next().map(|id| id.0)
    }

    /// Every node of strip `i` selected.
    pub fn select_strip(&mut self, i: usize) {
        self.sel.clear();
        let n = self.shape().strips.get(i).map_or(0, |s| s.nodes.len());
        self.sel.extend((0..n).map(|k| (i, k)));
    }

    // ------------------------------------------------------------------------- drawing

    /// The shape as the view shows it: its mesh solid (tinted as its texture runs) while its
    /// files are behind it; in the node mode its strips' lines, the triangles between them,
    /// and its nodes.
    pub fn extras(&self, view: &View, x: &mut FrameExtras) {
        let eye = view.cam.eye();
        if self.drawn_here() {
            let mesh = self.src.model.parts.first().map(|p| &p.mesh);
            let light = Vec3::new(0.35, -0.45, 0.82).normalize();
            let checks = self.shape().texture.is_none();
            if let Some(mesh) = mesh {
                for (fi, f) in mesh.faces.iter().enumerate() {
                    let n = mesh.face_normal(fi);
                    let lit = 0.55 + 0.45 * n.dot(light).abs();
                    let uv = f.uvs.iter().copied().sum::<glam::Vec2>() / f.uvs.len().max(1) as f32;
                    let base = if checks { check_color(uv) } else { [0.72, 0.72, 0.74] };
                    let col = [base[0] * lit, base[1] * lit, base[2] * lit, 1.0];
                    for t in mesh.triangulate_face(fi) {
                        for k in t {
                            x.solid.push(OverlayPoint { pos: self.world(mesh.positions[f.verts[k] as usize]), color: col });
                        }
                    }
                }
            }
            x.resized.push((self.inst, DVec3::ZERO));
        }
        if !self.editing {
            return;
        }
        let lift = |p: DVec3, by: f64| p + (eye - p).normalize_or_zero() * by;
        let shape = self.shape();
        // (the triangles between the strips, thin)
        for t in shape.triangles() {
            let p = t.map(|id| self.world(shape.node(id).unwrap_or_default()));
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                let mpp = view.metres_per_point((a + b) * 0.5);
                gizmo::ribbon(&mut x.overlay_depth, eye, lift(a, mpp * 2.0), lift(b, mpp * 2.0), mpp * 1.0, [0.05, 0.05, 0.07, 0.7]);
            }
        }
        // (the strips, each in its colour; the one under the cursor white)
        let hover_strip = match self.hover {
            Some(Hit::Segment(id, _)) => Some(id.0),
            _ => None,
        };
        for (si, st) in shape.strips.iter().enumerate() {
            let col = if hover_strip == Some(si) { [1.0, 1.0, 1.0, 1.0] } else { STRIP_COLORS[si % STRIP_COLORS.len()] };
            for w in st.nodes.windows(2) {
                let (a, b) = (self.world(w[0]), self.world(w[1]));
                let mpp = view.metres_per_point((a + b) * 0.5);
                gizmo::ribbon(&mut x.overlay, eye, lift(a, mpp * 2.5), lift(b, mpp * 2.5), mpp * 3.0, col);
            }
            // (an arrow head at its end: the way it runs)
            if let [.., a, b] = st.nodes.as_slice() {
                let (a, b) = (self.world(*a), self.world(*b));
                let mpp = view.metres_per_point(b);
                let d = (b - a).normalize_or_zero();
                let side = d.cross(DVec3::Z).normalize_or_zero();
                let back = b - d * mpp * 14.0;
                gizmo::ribbon(&mut x.overlay, eye, lift(back + side * mpp * 6.0, mpp * 2.5), lift(b, mpp * 2.5), mpp * 2.5, col);
                gizmo::ribbon(&mut x.overlay, eye, lift(back - side * mpp * 6.0, mpp * 2.5), lift(b, mpp * 2.5), mpp * 2.5, col);
            }
        }
        for (id, p) in shape.nodes() {
            let w = self.world(p);
            let mpp = view.metres_per_point(w);
            let on = self.sel.contains(&id);
            let hot = self.hover == Some(Hit::Node(id));
            let color = if hot { [1.0, 1.0, 1.0, 1.0] } else if on { PICKED } else { STRIP_COLORS[id.0 % STRIP_COLORS.len()] };
            square(&mut x.overlay, &view.cam, lift(w, mpp * 3.0), mpp * if on || hot { 9.0 } else { 7.0 }, [0.02, 0.02, 0.02, 1.0]);
            square(&mut x.overlay, &view.cam, lift(w, mpp * 3.5), mpp * if on || hot { 7.0 } else { 5.0 }, color);
        }
        // (where a Ctrl+click on a line puts a node)
        if let Some(Hit::Segment(_, p)) = self.hover {
            let w = self.world(p);
            let mpp = view.metres_per_point(w);
            square(&mut x.overlay, &view.cam, lift(w, mpp * 3.0), mpp * 5.0, [1.0, 1.0, 1.0, 0.8]);
        }
    }
}

/// The UV check's colour at a texture coordinate (for the mesh drawn in the view): its stripe,
/// lighter along V.
fn check_color(uv: glam::Vec2) -> [f32; 3] {
    let u = uv.x.rem_euclid(1.0);
    let v = uv.y.rem_euclid(1.0);
    let band = [[0.89, 0.2, 0.2], [0.19, 0.73, 0.28], [0.2, 0.38, 0.9]][((u * 3.0) as usize).min(2)];
    let k = [0.62, 0.76, 0.88, 1.0][((v * 4.0) as usize).min(3)];
    [band[0] * k, band[1] * k, band[2] * k]
}

/// The UV check picture written into a `texture` folder, unless it is there.
pub fn write_uv_check(dir: &std::path::Path) -> anyhow::Result<()> {
    let path = dir.join(UV_CHECK);
    if path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    crate::app::mesh::save_picture(&crate::shape::uv_check(128), &path)
}

/// A small square facing the eye.
fn square(out: &mut Vec<OverlayPoint>, cam: &crate::camera::Camera, c: DVec3, size: f64, color: [f32; 4]) {
    let (_, r, u) = cam.axes();
    let (r, u) = (r * size * 0.5, u * size * 0.5);
    let q = [c - r - u, c + r - u, c + r + u, c - r + u];
    for t in [[0, 1, 2], [0, 2, 3]] {
        for k in t {
            out.push(OverlayPoint { pos: q[k], color });
        }
    }
}

fn view_px(view: &View, p: DVec3) -> Option<DVec2> {
    crate::selection::project(&view.cam, p, view.w, view.h).map(|(x, y)| DVec2::new(x as f64, y as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let src = Source { name: "Shape".into(), shape: Some(CustomShape::grid(2, 3, 4.0, 2.0)), abs_height: true, ..Default::default() };
        let mut s = Session::of(src, "x.sco", Sel::Object((0, 0), 1), std::env::temp_dir());
        s.place = DMat4::from_translation(DVec3::new(100.0, 50.0, 2.0));
        s.build(None);
        s
    }

    #[test]
    fn a_drag_moves_the_selected_nodes_and_is_undone_whole() {
        let mut s = session();
        s.click(Some(Hit::Node((0, 1))), false, false);
        s.click(Some(Hit::Node((1, 1))), true, false);
        assert_eq!(s.sel.len(), 2);
        s.begin_drag();
        s.drag(gizmo::Change::Move(DVec3::new(0.0, 0.5, 0.0)), DVec3::ZERO);
        s.drag(gizmo::Change::Move(DVec3::new(0.0, 1.0, 0.0)), DVec3::ZERO);
        s.end_drag();
        assert_eq!(s.shape().node((0, 1)), Some(Vec3::new(0.0, 0.0, 0.0)));
        assert_eq!(s.shape().node((1, 1)), Some(Vec3::new(0.0, 2.0, 0.0)));
        assert_eq!(s.shape().node((0, 0)), Some(Vec3::new(-2.0, -1.0, 0.0)), "the others stay");
        s.undo();
        assert_eq!(s.shape().node((0, 1)), Some(Vec3::new(0.0, -1.0, 0.0)));
        s.redo();
        assert_eq!(s.shape().node((0, 1)), Some(Vec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn a_turned_object_moves_its_nodes_the_worlds_way() {
        let mut s = session();
        s.place = DMat4::from_rotation_translation(DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2), DVec3::new(10.0, 0.0, 0.0));
        s.click(Some(Hit::Node((0, 0))), false, false);
        s.begin_drag();
        // (east in the world is backwards for an object turned a quarter left)
        s.drag(gizmo::Change::Move(DVec3::new(1.0, 0.0, 0.0)), DVec3::ZERO);
        s.end_drag();
        let p = s.shape().node((0, 0)).unwrap();
        assert!((p - Vec3::new(-2.0, -2.0, 0.0)).length() < 1e-5, "{p:?}");
    }

    #[test]
    fn nodes_are_added_inserted_and_deleted_with_undo() {
        let mut s = session();
        s.sel.insert((1, 2));
        s.add_node_at(DVec3::new(104.0, 51.0, 2.0));
        assert_eq!(s.shape().strips[1].nodes.len(), 4);
        assert_eq!(s.sel.iter().copied().collect::<Vec<_>>(), vec![(1, 3)]);
        assert_eq!(s.shape().node((1, 3)), Some(Vec3::new(4.0, 1.0, 0.0)));
        // (the first node selected: before it)
        s.sel = [(0, 0)].into();
        s.add_node_at(DVec3::new(96.0, 49.0, 2.0));
        assert_eq!(s.shape().node((0, 0)), Some(Vec3::new(-4.0, -1.0, 0.0)));
        s.sel = [(0, 0), (0, 2)].into();
        s.insert_after_selected();
        assert_eq!(s.shape().strips[0].nodes.len(), 6);
        assert_eq!(s.sel.len(), 2);
        assert_eq!(s.shape().node((0, 1)), Some(Vec3::new(-3.0, -1.0, 0.0)));
        assert_eq!(s.shape().node((0, 4)), Some(Vec3::new(1.0, -1.0, 0.0)));
        assert!(s.sel.contains(&(0, 1)) && s.sel.contains(&(0, 4)), "{:?}", s.sel);
        s.delete_selected();
        assert_eq!(s.shape().strips[0].nodes.len(), 4);
        s.undo();
        assert_eq!(s.shape().strips[0].nodes.len(), 6);
        assert!(s.rebuild && s.dirty);
    }

    #[test]
    fn a_click_on_a_line_or_a_double_click_takes_the_strip() {
        let mut s = session();
        s.click(Some(Hit::Segment((1, 0), Vec3::ZERO)), false, false);
        assert_eq!(s.sel.len(), 3);
        assert!(s.sel.iter().all(|id| id.0 == 1));
        s.click(Some(Hit::Node((0, 2))), false, true);
        assert!(s.sel.iter().all(|id| id.0 == 0) && s.sel.len() == 3);
        s.click(None, false, false);
        assert!(s.sel.is_empty());
    }

    #[test]
    fn built_with_the_fit_the_nodes_lie_on_the_surface() {
        let mut s = session();
        s.shape_mut().fit.on = true;
        // (a slope rising 10 % to the east)
        let lay = |p: DVec3| DVec3::new(p.x, p.y, p.x * 0.1 + 0.02);
        s.build(Some(&lay));
        for (_, p) in s.shape().nodes() {
            let w = s.world(p);
            assert!((w.z - (w.x * 0.1 + 0.02)).abs() < 1e-4, "{w:?}");
        }
        assert_eq!(s.laid_at, Some(s.place));
        // (off: built as drawn)
        s.shape_mut().fit.on = false;
        s.build(Some(&|p: DVec3| p + DVec3::Z));
        let w = s.world(s.shape().node((0, 0)).unwrap());
        assert!((w.z - (w.x * 0.1 + 0.02)).abs() < 1e-4);
    }

    #[test]
    fn the_shape_is_written_as_an_object_omsi_reads() {
        let dir = std::env::temp_dir().join(format!("openmapper-shape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let roots = Roots { omsi: dir.join("omsi"), content: dir.join("content") };
        let rel = "Sceneryobjects\\openMapper\\Test\\Shape\\Shape.sco";
        let mut s = session();
        s.rel = rel.into();
        s.tex_dir = editable::folder_of(&roots, rel).0.join("texture");
        s.changed();
        s.build(None);
        assert!(s.write_if_due(&roots, true).unwrap());
        let (obj, _) = editable::folder_of(&roots, rel);
        let sco = std::fs::read_to_string(obj.join("Shape.sco")).unwrap();
        assert!(sco.contains("[mesh]\r\nShape_Shape.x"), "{sco}");
        assert!(sco.contains("[absheight]"));
        assert!(sco.contains("[surface]"), "it lies on the road as part of it");
        assert!(obj.join("model").join("Shape_Shape.x").is_file());
        let x = std::fs::read_to_string(obj.join("model").join("Shape_Shape.x")).unwrap();
        assert!(x.contains(UV_CHECK), "the mesh names its texture");
        assert!(obj.join("texture").join(UV_CHECK).is_file());
        // (and comes back as a shape)
        let back = Session::open(&roots, rel, Sel::Object((0, 0), 1)).expect("a shape again");
        assert_eq!(back.shape(), s.shape());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
