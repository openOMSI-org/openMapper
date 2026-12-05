//! Editing a custom shape (`shape`) in the view. A new one, or a hole in one, is clicked out
//! vertex by vertex as a lake's shore is (`Draw`: the first vertex again, or Enter, closes it;
//! a right click or Esc takes the last one back). In the vertex mode (Tab) its vertices are
//! picked with a click (Shift adds, a second click soon takes the whole outline or hole) or a
//! box, dragged straight away or moved, turned and scaled with the handles, typed in, put in
//! with Ctrl+click (on an edge: there; inside: a vertex for a relief; outside: on the nearest
//! edge) and taken away with Delete. With Fit To Mesh on, each change, and each move of the
//! whole object, lays it again on what is under it.
//!
//! The session lives as long as the shape's object is selected. Its mesh is made again after
//! each change (by the app, which has the models of what is under it) and drawn here until its
//! files have been written and read back.

use std::collections::BTreeSet;
use std::time::Instant;

use glam::{DMat4, DQuat, DVec2, DVec3, Mat4, Vec3};

use crate::doc::Sel;
use crate::editable::{self, Source};
use crate::gizmo::{self, View};
use crate::install::Roots;
use crate::render::{FrameExtras, OverlayPoint};
use crate::shape::{CustomShape, Vid};
use crate::shape_fit::Cover;

/// What is under the cursor in the vertex mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Vertex(Vid),
    /// A point (the object's frame) on the edge of ring `.0` from its vertex `.1` to the next.
    Edge(usize, usize, Vec3),
    /// An edge between two triangles inside the shape (edge selection).
    Pair(Vid, Vid),
    /// A triangle (face selection, or the whole mesh).
    Face([Vid; 3]),
}

/// What a click picks (OMSI editors' "shape selection").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pick {
    #[default]
    Vertices,
    Edges,
    Faces,
    /// Every vertex: the whole mesh moves together.
    Whole,
}

/// An outline being clicked out on the map (world points): a new shape, or a hole in the
/// shape of the selected object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draw {
    pub pts: Vec<DVec3>,
    pub hole_in: Option<Sel>,
}

/// How many points from a vertex or an edge a click still takes it.
const PICK_PX: f64 = 9.0;

const OUTLINE: [f32; 4] = [0.98, 0.82, 0.2, 1.0];
const HOLE: [f32; 4] = [0.3, 0.85, 1.0, 1.0];
const INNER: [f32; 4] = [0.55, 1.0, 0.45, 1.0];
const PICKED: [f32; 4] = [1.0, 0.55, 0.12, 1.0];

pub struct Session {
    /// The object's file, and the map object it stands as.
    pub rel: String,
    pub inst: Sel,
    pub src: Source,
    /// The vertex mode: vertices are picked and moved, not the object.
    pub editing: bool,
    pub sel: BTreeSet<Vid>,
    /// What a click picks, and the faces picked (face selection: their vertices are `sel`).
    pub pick: Pick,
    pub faces: BTreeSet<[Vid; 3]>,
    pub hover: Option<Hit>,
    /// The last vertex clicked, and when (a second click soon takes its outline or hole).
    pub last_click: Option<(Vid, Instant)>,
    /// The files need writing (since `changed_at`).
    pub dirty: bool,
    changed_at: Instant,
    /// Its mesh is to be made again (with the surface under it, by the app).
    pub rebuild: bool,
    /// Where its map object stands, set each frame; where it stood when last laid on what is
    /// under it.
    pub place: DMat4,
    pub laid_at: Option<DMat4>,
    /// What is under it (Fit To Mesh), whether that is to be gathered again, and when it was.
    pub cover: Option<Cover>,
    pub cover_stale: bool,
    pub cover_at: Instant,
    undo: Vec<(CustomShape, BTreeSet<Vid>)>,
    redo: Vec<(CustomShape, BTreeSet<Vid>)>,
    drag_base: Option<CustomShape>,
    /// A number of the panel is being dragged: its changes are one step of undo.
    pub panel_drag: bool,
    /// The texture mapping presets (by name), and the name being typed for a new one.
    pub presets: Vec<(String, crate::shape::UvMap)>,
    pub preset_name: String,
    /// The texture of the strip last clicked.
    pub strip_pick: Option<usize>,
    /// The UV layout's export: its size (pixels a side), and whether it is drawn over the grid.
    pub export_size: u32,
    pub export_over: bool,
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
            pick: Pick::Vertices,
            faces: BTreeSet::new(),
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
            presets: Vec::new(),
            preset_name: String::new(),
            strip_pick: None,
            export_size: 1024,
            export_over: true,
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
        self.sel.retain(|id| shape.vertex(*id).is_some());
        self.faces.clear();
        self.drag_base = None;
        self.changed();
    }

    /// The mesh made again from the vertices: laid on what is under it, when fitted, by `lay`
    /// (a world point to where it goes).
    pub fn build(&mut self, lay: Option<&dyn Fn(DVec3) -> DVec3>) {
        let place = self.place;
        let inv = place.inverse();
        let fit = lay.map(|lay| move |p: Vec3| -> Vec3 { inv.transform_point3(lay(place.transform_point3(p.as_dvec3()))).as_vec3() });
        let fitting = self.shape().fit.on && fit.is_some();
        let fit_ref = fit.as_ref().filter(|_| fitting).map(|f| f as &dyn Fn(Vec3) -> Vec3);
        if let Some(f) = fit_ref {
            self.shape_mut().fit_vertices(f);
            self.laid_at = Some(place);
        }
        let model = self.shape().model(fit_ref);
        self.src.model = model;
        self.src.extra = crate::shape::with_surface(&self.src.extra, self.shape().surface);
        self.rebuild = false;
    }

    /// Write the files once a change has rested a moment (or at once with `now`): whether
    /// they were written. Its look's picture is written beside it, and the `.cfg` of each of its
    /// textures (OMSI's wetness, puddles, ground mapping and surface).
    pub fn write_if_due(&mut self, roots: &Roots, now: bool) -> anyhow::Result<bool> {
        if !self.dirty || self.rebuild || self.drag_base.is_some() || (!now && self.changed_at.elapsed().as_millis() < 300) {
            return Ok(false);
        }
        write_look(&self.tex_dir, self.shape())?;
        for t in &self.shape().textures {
            write_cfg(&self.tex_dir, t)?;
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

    pub fn world(&self, p: Vec3) -> DVec3 {
        self.place.transform_point3(p.as_dvec3())
    }

    pub fn local(&self, p: DVec3) -> Vec3 {
        self.place.inverse().transform_point3(p).as_vec3()
    }

    fn rotation(&self) -> DQuat {
        let (_, r, _) = self.place.to_scale_rotation_translation();
        r
    }

    /// The vertex nearest the cursor on the screen within a few points, else the nearest edge
    /// of the outline or a hole.
    pub fn pick(&self, view: &View) -> Option<Hit> {
        let shape = self.shape();
        match self.pick {
            Pick::Faces | Pick::Whole => return self.face_under(view).map(Hit::Face),
            Pick::Edges => {
                // (the outline's and the holes' edges first: a Ctrl+click puts a vertex in there)
                if let Some(h) = self.ring_edge_under(view) {
                    return Some(h);
                }
                let mut best: Option<(f64, Vid, Vid)> = None;
                for t in shape.triangles() {
                    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                        let (Some(pa), Some(pb)) = (shape.vertex(a), shape.vertex(b)) else { continue };
                        let Some(d) = seg_px(view, self.world(pa), self.world(pb)).map(|x| x.0) else { continue };
                        if d <= PICK_PX * 0.7 && best.is_none_or(|e| d < e.0) {
                            best = Some((d, a.min(b), a.max(b)));
                        }
                    }
                }
                return best.map(|(_, a, b)| Hit::Pair(a, b));
            }
            Pick::Vertices => {}
        }
        let mut best: Option<(f64, Vid)> = None;
        for (id, p) in shape.vertices() {
            let Some(s) = view_px(view, self.world(p)) else { continue };
            let d = (s - view.pointer).length();
            if d <= PICK_PX && best.is_none_or(|b| d < b.0) {
                best = Some((d, id));
            }
        }
        if let Some((_, id)) = best {
            return Some(Hit::Vertex(id));
        }
        self.ring_edge_under(view)
    }

    /// The edge of the outline or a hole nearest the cursor, within a few points.
    fn ring_edge_under(&self, view: &View) -> Option<Hit> {
        let mut edge: Option<(f64, usize, usize, Vec3)> = None;
        for (r, i, a3, b3) in self.shape().edges() {
            let Some((d, t)) = seg_px(view, self.world(a3), self.world(b3)) else { continue };
            if d <= PICK_PX * 0.7 && edge.is_none_or(|e| d < e.0) {
                edge = Some((d, r, i, a3 + (b3 - a3) * t as f32));
            }
        }
        edge.map(|(_, r, i, p)| Hit::Edge(r, i, p))
    }

    /// The triangle under the cursor, the nearest to the eye (its vertices in order).
    pub fn face_under(&self, view: &View) -> Option<[Vid; 3]> {
        let shape = self.shape();
        let eye = view.cam.eye();
        let mut best: Option<(f64, [Vid; 3])> = None;
        for t in shape.triangles() {
            let w: Option<Vec<DVec3>> = t.iter().map(|v| shape.vertex(*v).map(|p| self.world(p))).collect();
            let Some(w) = w else { continue };
            let s: Option<Vec<DVec2>> = w.iter().map(|p| view_px(view, *p)).collect();
            let Some(s) = s else { continue };
            let p = view.pointer;
            let (x, y, z) = ((s[1] - s[0]).perp_dot(p - s[0]), (s[2] - s[1]).perp_dot(p - s[1]), (s[0] - s[2]).perp_dot(p - s[2]));
            if !((x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)) {
                continue;
            }
            let d = ((w[0] + w[1] + w[2]) / 3.0 - eye).length();
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, crate::shape::face_key(t)));
            }
        }
        best.map(|b| b.1)
    }

    /// The vertices of the faces picked made the selection (face selection moves them).
    fn faces_to_sel(&mut self) {
        self.sel = self.faces.iter().flatten().copied().collect();
    }

    /// What a click picks from now on; the picks made so far kept as far as they can be.
    pub fn set_pick(&mut self, pick: Pick) {
        self.pick = pick;
        match pick {
            Pick::Whole => {
                self.faces.clear();
                self.sel = self.shape().vertices().map(|(v, _)| v).collect();
            }
            Pick::Faces => {
                // (the faces whose three corners are picked)
                let sel = self.sel.clone();
                self.faces = self.shape().triangles().into_iter().filter(|t| t.iter().all(|v| sel.contains(v))).map(crate::shape::face_key).collect();
                self.faces_to_sel();
            }
            _ => self.faces.clear(),
        }
    }

    /// Every vertex of the outline or hole `id` belongs to (of those inside, all of them).
    fn group_of(&self, id: Vid) -> Vec<Vid> {
        match id {
            Vid::Ring(r, _) => (0..self.shape().rings.get(r).map_or(0, Vec::len)).map(|i| Vid::Ring(r, i)).collect(),
            Vid::Inner(_) => (0..self.shape().inner.len()).map(Vid::Inner).collect(),
        }
    }

    /// A click on `hit`: that vertex (its whole outline or hole with `whole`, an edge's two
    /// ends) is selected, added with `shift`; on nothing, the selection is let go.
    pub fn click(&mut self, hit: Option<Hit>, shift: bool, whole: bool) {
        match hit {
            Some(Hit::Vertex(id)) if whole => {
                if !shift {
                    self.sel.clear();
                }
                let g = self.group_of(id);
                self.sel.extend(g);
            }
            Some(Hit::Vertex(id)) => {
                if shift {
                    if !self.sel.remove(&id) {
                        self.sel.insert(id);
                    }
                } else if !self.sel.contains(&id) {
                    self.sel.clear();
                    self.sel.insert(id);
                }
            }
            Some(Hit::Edge(r, i, _)) => {
                if !shift {
                    self.sel.clear();
                }
                let n = self.shape().rings.get(r).map_or(1, Vec::len).max(1);
                self.sel.extend([Vid::Ring(r, i), Vid::Ring(r, (i + 1) % n)]);
            }
            Some(Hit::Pair(a, b)) => {
                if !shift {
                    self.sel.clear();
                }
                self.sel.extend([a, b]);
            }
            Some(Hit::Face(_)) if self.pick == Pick::Whole => {
                self.sel = self.shape().vertices().map(|(v, _)| v).collect();
            }
            Some(Hit::Face(f)) => {
                if shift {
                    if !self.faces.remove(&f) {
                        self.faces.insert(f);
                    }
                } else if !self.faces.contains(&f) {
                    self.faces.clear();
                    self.faces.insert(f);
                }
                self.faces_to_sel();
            }
            None => {
                if !shift {
                    self.sel.clear();
                    self.faces.clear();
                }
            }
        }
    }

    /// The vertices inside the box (view points) selected, added to the selection with `add`.
    pub fn box_select(&mut self, view: &View, a: DVec2, b: DVec2, add: bool) {
        let (lo, hi) = (a.min(b), a.max(b));
        if !add {
            self.sel.clear();
        }
        let inside: Vec<Vid> = self.shape().vertices().filter(|(_, p)| view_px(view, self.world(*p)).is_some_and(|s| s.x >= lo.x && s.x <= hi.x && s.y >= lo.y && s.y <= hi.y)).map(|(id, _)| id).collect();
        self.sel.extend(inside);
        if self.pick == Pick::Faces {
            // (the faces wholly inside the box)
            if !add {
                self.faces.clear();
            }
            let sel = self.sel.clone();
            let picked: Vec<[Vid; 3]> = self.shape().triangles().into_iter().filter(|t| t.iter().all(|v| sel.contains(v))).map(crate::shape::face_key).collect();
            self.faces.extend(picked);
            self.faces_to_sel();
        }
    }

    /// The middle of the selected vertices, in the object's frame.
    pub fn sel_center(&self) -> Option<Vec3> {
        let pts: Vec<Vec3> = self.sel.iter().filter_map(|id| self.shape().vertex(*id)).collect();
        (!pts.is_empty()).then(|| pts.iter().sum::<Vec3>() / pts.len() as f32)
    }

    /// The middle of the selected vertices in the world.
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

    /// A handle dragged: the selected vertices moved, turned or scaled from where they were.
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
            if let Some(p) = shape.vertex_mut(id) {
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
    pub fn apply(&mut self, f: impl FnOnce(&mut CustomShape, &mut BTreeSet<Vid>)) {
        self.checkpoint();
        let mut sel = std::mem::take(&mut self.sel);
        f(self.shape_mut(), &mut sel);
        self.sel = sel;
        let shape = self.shape().clone();
        self.sel.retain(|id| shape.vertex(*id).is_some());
        self.changed();
    }

    /// The selected vertices taken away (a hole left with fewer than three goes; the outline
    /// keeps three). Whether any went.
    pub fn delete_selected(&mut self) -> bool {
        if self.sel.is_empty() {
            return false;
        }
        let ids: Vec<Vid> = self.sel.iter().copied().collect();
        let mut gone = false;
        self.apply(|s, sel| {
            gone = s.delete(&ids);
            if gone {
                sel.clear();
            }
        });
        if !gone {
            self.undo.pop();
        }
        gone
    }

    /// A vertex put in after each selected one of an outline or a hole (halfway to the next);
    /// the new ones selected.
    pub fn insert_after_selected(&mut self) {
        let ids: Vec<Vid> = self.sel.iter().copied().filter(|v| matches!(v, Vid::Ring(..))).collect();
        if ids.is_empty() {
            return;
        }
        self.apply(|s, sel| {
            sel.clear();
            // (from the last, so the ones before keep their places)
            let mut made: Vec<Vid> = Vec::new();
            for id in ids.into_iter().rev() {
                if let Some(Vid::Ring(r, i)) = s.insert_after(id) {
                    for m in &mut made {
                        if let Vid::Ring(mr, mi) = m
                            && *mr == r
                            && *mi >= i
                        {
                            *mi += 1;
                        }
                    }
                    made.push(Vid::Ring(r, i));
                }
            }
            sel.extend(made);
        });
    }

    /// A vertex put in at `world` (Ctrl+click): on the edge under the cursor there; inside the
    /// shape a vertex of its own, for a relief; outside it on the outline's nearest edge. It is
    /// selected.
    pub fn add_vertex(&mut self, world: DVec3, on_edge: Option<(usize, usize, Vec3)>) {
        let p = self.local(world);
        self.apply(|s, sel| {
            let id = match on_edge {
                Some((r, i, q)) => s.insert_on_edge(r, i, q),
                None if s.contains(p.truncate()) => Some(s.add_inner(p)),
                None => {
                    let nearest = s.edges().filter(|e| e.0 == 0).min_by(|a, b| seg_dist(a.2, a.3, p).total_cmp(&seg_dist(b.2, b.3, p))).map(|e| e.1);
                    nearest.and_then(|i| s.insert_on_edge(0, i, p))
                }
            };
            sel.clear();
            sel.extend(id);
        });
    }

    /// A hole of these world points cut out of the shape; its vertices selected.
    pub fn add_hole(&mut self, world: &[DVec3]) {
        let pts: Vec<Vec3> = world.iter().map(|p| self.local(*p)).collect();
        self.apply(|s, sel| {
            if let Some(r) = s.add_hole(pts) {
                sel.clear();
                sel.extend((0..s.rings[r].len()).map(|i| Vid::Ring(r, i)));
            }
        });
    }

    /// A hole (ring `r` from 1 on) taken away, its vertices with it.
    pub fn remove_hole(&mut self, r: usize) {
        if r == 0 {
            return;
        }
        self.apply(|s, sel| {
            s.remove_hole(r);
            sel.clear();
        });
    }

    /// Every vertex of ring `r` selected.
    pub fn select_ring(&mut self, r: usize) {
        self.sel = self.group_of(Vid::Ring(r, 0)).into_iter().collect();
    }

    /// Every vertex inside selected.
    pub fn select_inner(&mut self) {
        self.sel = (0..self.shape().inner.len()).map(Vid::Inner).collect();
    }

    /// The faces picked (with no face picked: none).
    pub fn picked_faces(&self) -> Vec<[Vid; 3]> {
        self.faces.iter().copied().collect()
    }

    /// The picked faces given texture `tex` of the strip (None: the main one); with no face
    /// picked, the whole shape wears it.
    pub fn give_texture(&mut self, tex: Option<usize>) {
        let faces = self.picked_faces();
        self.apply(|s, _| {
            if faces.is_empty() {
                s.main = tex;
            } else {
                s.set_face_tex(&faces, tex);
            }
        });
    }

    /// The texture mapping the panel shows and changes: the first picked face's own, else the
    /// shape's.
    pub fn uv_target(&self) -> crate::shape::UvMap {
        let sh = self.shape();
        self.faces.iter().next().and_then(|f| sh.style_of(*f)).map_or_else(|| sh.uv.clone(), |s| s.uv.clone())
    }

    /// The texture the panel's properties are of: the first picked face's, else the main one.
    pub fn tex_target(&self) -> Option<usize> {
        let sh = self.shape();
        self.faces.iter().next().and_then(|f| sh.style_of(*f)).and_then(|s| s.tex).or(sh.main)
    }

    // ------------------------------------------------------------------------- drawing

    /// The shape as the view shows it: its mesh solid (tinted as its texture runs) while its
    /// files are behind it; in the vertex mode its triangles, outline, holes and vertices.
    pub fn extras(&self, view: &View, x: &mut FrameExtras) {
        let eye = view.cam.eye();
        if self.drawn_here() {
            let light = Vec3::new(0.35, -0.45, 0.82).normalize();
            let look = self.shape().look;
            if let Some(mesh) = self.src.model.parts.first().map(|p| &p.mesh) {
                for (fi, f) in mesh.faces.iter().enumerate() {
                    let n = mesh.face_normal(fi);
                    let lit = 0.55 + 0.45 * n.dot(light).abs();
                    let uv = f.uvs.iter().copied().sum::<glam::Vec2>() / f.uvs.len().max(1) as f32;
                    let base = if f.material == 0 { look_color(look, uv) } else { [0.72, 0.72, 0.74] };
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
        let hover_face = match self.hover {
            Some(Hit::Face(f)) => Some(f),
            _ => None,
        };
        // (the triangles between the vertices, thin; picked faces and edges coloured)
        for t in shape.triangles() {
            let key = crate::shape::face_key(t);
            let p = t.map(|id| self.world(shape.vertex(id).unwrap_or_default()));
            let tint = if self.faces.contains(&key) { Some([1.0, 0.55, 0.12, 0.45]) } else if hover_face == Some(key) { Some([1.0, 1.0, 1.0, 0.25]) } else { None };
            if let Some(c) = tint {
                let mpp = view.metres_per_point(p[0]);
                for q in p {
                    x.overlay.push(OverlayPoint { pos: lift(q, mpp * 2.0), color: c });
                }
            }
            for (k, (a, b)) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])].into_iter().enumerate() {
                let (va, vb) = (t[k], t[(k + 1) % 3]);
                let picked = self.pick == Pick::Edges && self.sel.contains(&va) && self.sel.contains(&vb);
                let hot = self.hover == Some(Hit::Pair(va.min(vb), va.max(vb)));
                let mpp = view.metres_per_point((a + b) * 0.5);
                let (w, c) = if hot { (2.5, [1.0, 1.0, 1.0, 1.0]) } else if picked { (2.5, PICKED) } else { (1.0, [0.05, 0.05, 0.07, 0.7]) };
                gizmo::ribbon(&mut x.overlay_depth, eye, lift(a, mpp * 2.0), lift(b, mpp * 2.0), mpp * w, c);
            }
        }
        // (the outline and the holes; the edge under the cursor white)
        let hover_edge = match self.hover {
            Some(Hit::Edge(r, i, _)) => Some((r, i)),
            _ => None,
        };
        for (r, i, a, b) in shape.edges() {
            let col = if hover_edge == Some((r, i)) { [1.0, 1.0, 1.0, 1.0] } else if r == 0 { OUTLINE } else { HOLE };
            let (a, b) = (self.world(a), self.world(b));
            let mpp = view.metres_per_point((a + b) * 0.5);
            gizmo::ribbon(&mut x.overlay, eye, lift(a, mpp * 2.5), lift(b, mpp * 2.5), mpp * 3.0, col);
        }
        for (id, p) in shape.vertices() {
            let w = self.world(p);
            let mpp = view.metres_per_point(w);
            let on = self.sel.contains(&id);
            let hot = self.hover == Some(Hit::Vertex(id));
            let own = match id {
                Vid::Ring(0, _) => OUTLINE,
                Vid::Ring(..) => HOLE,
                Vid::Inner(_) => INNER,
            };
            let color = if hot { [1.0, 1.0, 1.0, 1.0] } else if on { PICKED } else { own };
            square(&mut x.overlay, &view.cam, lift(w, mpp * 3.0), mpp * if on || hot { 9.0 } else { 7.0 }, [0.02, 0.02, 0.02, 1.0]);
            square(&mut x.overlay, &view.cam, lift(w, mpp * 3.5), mpp * if on || hot { 7.0 } else { 5.0 }, color);
        }
        // (where a Ctrl+click on an edge puts a vertex)
        if let Some(Hit::Edge(_, _, p)) = self.hover {
            let w = self.world(p);
            let mpp = view.metres_per_point(w);
            square(&mut x.overlay, &view.cam, lift(w, mpp * 3.0), mpp * 5.0, [1.0, 1.0, 1.0, 0.8]);
        }
    }
}

impl Draw {
    /// A click at `c`: the outline closed (true) when it is on the first vertex (within
    /// `close` m) and there are three, else a vertex added.
    pub fn click(&mut self, c: DVec3, close: f64) -> bool {
        if self.pts.len() >= 3 && (self.pts[0].truncate() - c.truncate()).length() < close {
            return true;
        }
        if self.pts.last().is_none_or(|q| (q.truncate() - c.truncate()).length() > 1e-3) {
            self.pts.push(c);
        }
        false
    }

    /// The outline clicked so far, on to the cursor, and its vertices.
    pub fn extras(&self, view: &View, cursor: Option<DVec3>, x: &mut FrameExtras) {
        let eye = view.cam.eye();
        let col = if self.hole_in.is_some() { HOLE } else { OUTLINE };
        let mut pts = self.pts.clone();
        pts.extend(cursor);
        for w in pts.windows(2) {
            let mpp = view.metres_per_point(w[0]);
            gizmo::ribbon(&mut x.overlay, eye, w[0] + DVec3::Z * 0.1, w[1] + DVec3::Z * 0.1, mpp * 3.0, col);
        }
        if pts.len() >= 3 {
            let (a, b) = (pts[pts.len() - 1], pts[0]);
            let mpp = view.metres_per_point(a);
            gizmo::ribbon(&mut x.overlay, eye, a + DVec3::Z * 0.1, b + DVec3::Z * 0.1, mpp * 1.5, [col[0], col[1], col[2], 0.5]);
        }
        for (i, p) in self.pts.iter().enumerate() {
            let mpp = view.metres_per_point(*p);
            // (the first a little bigger: a click on it closes the outline)
            let size = if i == 0 { 10.0 } else { 7.0 };
            square(&mut x.overlay, &view.cam, *p + DVec3::Z * 0.1, mpp * size, [0.02, 0.02, 0.02, 1.0]);
            square(&mut x.overlay, &view.cam, *p + DVec3::Z * 0.1, mpp * (size - 2.0), col);
        }
    }
}

/// Distance (seen from above) from `p` to the segment `a b`.
fn seg_dist(a: Vec3, b: Vec3, p: Vec3) -> f32 {
    let (a, b, p) = (a.truncate(), b.truncate(), p.truncate());
    let d = b - a;
    let t = if d.length_squared() < 1e-12 { 0.0 } else { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
    (a + d * t - p).length()
}

/// The colour of the shape's look at a texture coordinate (for the mesh drawn in the view):
/// the rainbow's hue there, or the grid's cell.
fn look_color(look: crate::shape::Look, uv: glam::Vec2) -> [f32; 3] {
    match look {
        crate::shape::Look::Rainbow => {
            let c = crate::uv_grid::rainbow(64, 1).get_pixel(((uv.x.rem_euclid(1.0) * 64.0) as u32).min(63), 0).0;
            [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
        }
        crate::shape::Look::Grid => {
            let cells = 8;
            let at = |t: f32| ((t.rem_euclid(1.0) * cells as f32) as u32).min(cells - 1);
            crate::uv_grid::cell_color(at(uv.x), at(uv.y), cells).map(|c| c as f32 / 255.0)
        }
    }
}

/// The picture of the shape's look written into its `texture` folder, unless it is there.
pub fn write_look(dir: &std::path::Path, shape: &CustomShape) -> anyhow::Result<()> {
    let path = dir.join(shape.look_file());
    if path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    match shape.look {
        crate::shape::Look::Rainbow => crate::uv_grid::rainbow(256, 32).save(&path)?,
        crate::shape::Look::Grid => crate::uv_grid::grid(shape.grid).save(&path)?,
    }
    Ok(())
}

/// A texture's `.cfg` beside it, as OMSI 2 reads it: wetness, puddles, the ground's mapping and
/// what it is made of. One with none of them has none (the shape's own folder: it is ours).
pub fn write_cfg(dir: &std::path::Path, t: &crate::shape::ShapeTex) -> anyhow::Result<()> {
    let path = dir.join(format!("{}.cfg", t.file));
    let mut out: Vec<String> = Vec::new();
    for (on, key) in [(t.terrain_mapping, "terrainmapping"), (t.moisture, "moisture"), (t.puddles, "puddles")] {
        if on {
            out.push(format!("[{key}]"));
            out.push(String::new());
        }
    }
    if let Some(s) = t.surface {
        out.push("[surface]".into());
        out.push(s.to_string());
        out.push(String::new());
    }
    if out.is_empty() {
        if path.is_file() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(&path, out.join("\r\n"))?;
    Ok(())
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

/// How far (points) the cursor is from the segment `a b` on the screen, and where along it.
fn seg_px(view: &View, a: DVec3, b: DVec3) -> Option<(f64, f64)> {
    let (a, b) = (view_px(view, a)?, view_px(view, b)?);
    let ab = b - a;
    let t = if ab.length_squared() < 1e-9 { 0.0 } else { ((view.pointer - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
    Some(((a + ab * t - view.pointer).length(), t))
}

fn view_px(view: &View, p: DVec3) -> Option<DVec2> {
    crate::selection::project(&view.cam, p, view.w, view.h).map(|(x, y)| DVec2::new(x as f64, y as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square4(h: f32) -> Vec<Vec3> {
        vec![Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)]
    }

    fn session() -> Session {
        let src = Source { name: "Shape".into(), shape: Some(CustomShape::outline(square4(2.0))), abs_height: true, ..Default::default() };
        let mut s = Session::of(src, "x.sco", Sel::Object((0, 0), 1), std::env::temp_dir());
        s.place = DMat4::from_translation(DVec3::new(100.0, 50.0, 2.0));
        s.build(None);
        s
    }

    #[test]
    fn a_drag_moves_the_selected_vertices_and_is_undone_whole() {
        let mut s = session();
        s.click(Some(Hit::Vertex(Vid::Ring(0, 1))), false, false);
        s.click(Some(Hit::Vertex(Vid::Ring(0, 2))), true, false);
        assert_eq!(s.sel.len(), 2);
        s.begin_drag();
        s.drag(gizmo::Change::Move(DVec3::new(0.5, 0.0, 0.0)), DVec3::ZERO);
        s.drag(gizmo::Change::Move(DVec3::new(1.0, 0.0, 0.0)), DVec3::ZERO);
        s.end_drag();
        assert_eq!(s.shape().vertex(Vid::Ring(0, 1)), Some(Vec3::new(3.0, -2.0, 0.0)));
        assert_eq!(s.shape().vertex(Vid::Ring(0, 2)), Some(Vec3::new(3.0, 2.0, 0.0)));
        assert_eq!(s.shape().vertex(Vid::Ring(0, 0)), Some(Vec3::new(-2.0, -2.0, 0.0)), "the others stay");
        s.undo();
        assert_eq!(s.shape().vertex(Vid::Ring(0, 1)), Some(Vec3::new(2.0, -2.0, 0.0)));
        s.redo();
        assert_eq!(s.shape().vertex(Vid::Ring(0, 1)), Some(Vec3::new(3.0, -2.0, 0.0)));
    }

    #[test]
    fn a_turned_object_moves_its_vertices_the_worlds_way() {
        let mut s = session();
        s.place = DMat4::from_rotation_translation(DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2), DVec3::new(10.0, 0.0, 0.0));
        s.click(Some(Hit::Vertex(Vid::Ring(0, 0))), false, false);
        s.begin_drag();
        // (east in the world is backwards for an object turned a quarter left)
        s.drag(gizmo::Change::Move(DVec3::new(1.0, 0.0, 0.0)), DVec3::ZERO);
        s.end_drag();
        let p = s.shape().vertex(Vid::Ring(0, 0)).unwrap();
        assert!((p - Vec3::new(-2.0, -3.0, 0.0)).length() < 1e-5, "{p:?}");
    }

    #[test]
    fn ctrl_click_puts_a_vertex_on_an_edge_inside_or_on_the_nearest_edge() {
        let mut s = session();
        // (on the edge under the cursor)
        s.add_vertex(DVec3::new(100.0, 48.0, 2.0), Some((0, 0, Vec3::new(0.0, -2.0, 0.0))));
        assert_eq!(s.shape().rings[0].len(), 5);
        assert_eq!(s.sel.iter().copied().collect::<Vec<_>>(), vec![Vid::Ring(0, 1)]);
        // (inside: a vertex of the relief)
        s.add_vertex(DVec3::new(100.5, 50.5, 2.0), None);
        assert_eq!(s.shape().inner, vec![Vec3::new(0.5, 0.5, 0.0)]);
        assert_eq!(s.sel.iter().copied().collect::<Vec<_>>(), vec![Vid::Inner(0)]);
        // (outside, east of it: on the east edge, which runs from the 3rd vertex now)
        s.add_vertex(DVec3::new(104.0, 50.0, 2.0), None);
        assert_eq!(s.shape().rings[0].len(), 6);
        assert_eq!(s.shape().vertex(Vid::Ring(0, 3)), Some(Vec3::new(4.0, 0.0, 0.0)));
        s.undo();
        s.undo();
        s.undo();
        assert_eq!(s.shape(), &CustomShape::outline(square4(2.0)));
    }

    #[test]
    fn vertices_are_inserted_and_deleted_with_undo() {
        let mut s = session();
        s.sel = [Vid::Ring(0, 0), Vid::Ring(0, 2)].into();
        s.insert_after_selected();
        assert_eq!(s.shape().rings[0].len(), 6);
        assert_eq!(s.shape().vertex(Vid::Ring(0, 1)), Some(Vec3::new(0.0, -2.0, 0.0)));
        assert_eq!(s.shape().vertex(Vid::Ring(0, 4)), Some(Vec3::new(0.0, 2.0, 0.0)));
        assert!(s.sel.contains(&Vid::Ring(0, 1)) && s.sel.contains(&Vid::Ring(0, 4)), "{:?}", s.sel);
        assert!(s.delete_selected());
        assert_eq!(s.shape().rings[0].len(), 4);
        // (not below three: nothing changes, nothing to undo)
        s.sel = [Vid::Ring(0, 0), Vid::Ring(0, 1)].into();
        assert!(!s.delete_selected());
        assert_eq!(s.shape().rings[0].len(), 4);
        s.undo();
        assert_eq!(s.shape().rings[0].len(), 6);
        assert!(s.rebuild && s.dirty);
    }

    #[test]
    fn a_hole_is_drawn_into_the_shape() {
        let mut s = session();
        s.add_hole(&[DVec3::new(99.5, 49.5, 2.0), DVec3::new(100.5, 49.5, 2.0), DVec3::new(100.5, 50.5, 2.0)]);
        assert_eq!(s.shape().rings.len(), 2);
        assert_eq!(s.sel.len(), 3);
        assert!(!s.shape().contains(glam::Vec2::new(0.2, -0.3)));
        s.remove_hole(1);
        assert_eq!(s.shape().rings.len(), 1);
    }

    #[test]
    fn a_click_on_an_edge_or_a_double_click_takes_more() {
        let mut s = session();
        s.click(Some(Hit::Edge(0, 3, Vec3::ZERO)), false, false);
        assert_eq!(s.sel, [Vid::Ring(0, 3), Vid::Ring(0, 0)].into());
        s.click(Some(Hit::Vertex(Vid::Ring(0, 2))), false, true);
        assert_eq!(s.sel.len(), 4);
        s.click(None, false, false);
        assert!(s.sel.is_empty());
    }

    #[test]
    fn an_outline_is_clicked_out_and_closed_on_its_first_vertex() {
        let mut d = Draw::default();
        assert!(!d.click(DVec3::new(0.0, 0.0, 0.0), 1.0));
        assert!(!d.click(DVec3::new(0.3, 0.0, 0.0), 1.0), "too few to close: a vertex");
        assert!(!d.click(DVec3::new(5.0, 0.0, 0.0), 1.0));
        assert!(!d.click(DVec3::new(5.0, 5.0, 0.0), 1.0));
        assert!(d.click(DVec3::new(0.2, 0.2, 0.0), 1.0), "closed");
        assert_eq!(d.pts.len(), 4);
    }

    #[test]
    fn built_with_the_fit_the_vertices_lie_on_the_surface() {
        let mut s = session();
        s.shape_mut().inner.push(Vec3::new(0.5, 0.5, 3.0));
        s.shape_mut().fit.on = true;
        // (a slope rising 10 % to the east)
        let lay = |p: DVec3| DVec3::new(p.x, p.y, p.x * 0.1 + 0.02);
        s.build(Some(&lay));
        for (_, p) in s.shape().vertices() {
            let w = s.world(p);
            assert!((w.z - (w.x * 0.1 + 0.02)).abs() < 1e-4, "{w:?}");
        }
        assert_eq!(s.laid_at, Some(s.place));
        // (off: built as drawn)
        s.shape_mut().fit.on = false;
        s.build(Some(&|p: DVec3| p + DVec3::Z));
        let w = s.world(s.shape().vertex(Vid::Ring(0, 0)).unwrap());
        assert!((w.z - (w.x * 0.1 + 0.02)).abs() < 1e-4);
    }

    #[test]
    fn faces_are_picked_given_a_texture_and_moved_together() {
        let mut s = session();
        let tris = s.shape().triangles();
        s.set_pick(Pick::Faces);
        s.click(Some(Hit::Face(crate::shape::face_key(tris[0]))), false, false);
        assert_eq!(s.faces.len(), 1);
        assert_eq!(s.sel.len(), 3, "its corners are what moves");
        let t = s.shape_mut().add_texture("kerb.png");
        s.give_texture(Some(t));
        assert_eq!(s.shape().face_look(tris[0]).0, 1);
        assert_eq!(s.shape().face_look(tris[1]).0, 0, "the other keeps the look");
        assert_eq!(s.tex_target(), Some(t));
        // (with no face picked, the whole shape)
        s.click(None, false, false);
        s.give_texture(Some(t));
        assert_eq!(s.shape().main, Some(t));
        // (the whole mesh: every vertex)
        s.set_pick(Pick::Whole);
        assert_eq!(s.sel.len(), 4);
        s.set_pick(Pick::Edges);
        s.click(Some(Hit::Pair(Vid::Ring(0, 0), Vid::Ring(0, 2))), false, false);
        assert_eq!(s.sel, [Vid::Ring(0, 0), Vid::Ring(0, 2)].into());
    }

    #[test]
    fn a_textures_properties_are_written_in_its_cfg() {
        let dir = std::env::temp_dir().join(format!("openmapper-shapecfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut t = crate::shape::ShapeTex { file: "cobbles.png".into(), moisture: true, puddles: true, surface: Some(2), ..Default::default() };
        write_cfg(&dir, &t).unwrap();
        let text = std::fs::read_to_string(dir.join("cobbles.png.cfg")).unwrap();
        let cfg = omsi_texture::TextureCfg::load(&dir.join("cobbles.png.cfg"));
        assert!(cfg.moisture && cfg.puddles && !cfg.terrain_mapping && cfg.surface_given && cfg.surface == 2, "{text}");
        // (none of them: no .cfg)
        t = crate::shape::ShapeTex { file: "cobbles.png".into(), ..Default::default() };
        write_cfg(&dir, &t).unwrap();
        assert!(!dir.join("cobbles.png.cfg").exists());
        let _ = std::fs::remove_dir_all(&dir);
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
        assert!(x.contains(crate::shape::RAINBOW), "the mesh names its look's picture");
        assert!(obj.join("texture").join(crate::shape::RAINBOW).is_file());
        // (and comes back as a shape)
        let back = Session::open(&roots, rel, Sel::Object((0, 0), 1)).expect("a shape again");
        assert_eq!(back.shape(), s.shape());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
