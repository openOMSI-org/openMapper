//! What the editor does every frame.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- per frame

    /// Mouse moved or the view changed: update the cursor and what the tool shows.
    pub fn hover_ray(&mut self, assets: &mut Assets, _lib: &Library, o: DVec3, d: DVec3) {
        if self.doc.is_none() {
            return;
        }
        let g = self.ground_hit(o, d);
        self.cursor = g;
        self.aim = Some((o, d));
        // (the face of an object, or the edge of a road, under the cursor: where a spline's end
        // goes if it is laid on it. Only the roads tool draws it, but any tool snaps to it.)
        self.surface = if self.snap_surface && !self.hover_ground_only { self.surface_hit(assets, o, d, g) } else { None };
        if self.hover_ground_only {
            return;
        }
        self.hover = None;
        self.hover_stack.clear();
        self.hover_tile = None;
        // (the crossing editor holds the map: nothing under the cursor is hovered or picked
        // there - no object, no spline, and not the crossing's own object either - so the map
        // does not even answer the pointer while its paths are being edited)
        if self.crossing_hold {
            self.hover_handle = None;
            self.hover_handle_of = None;
            self.hover_stack.clear();
            return;
        }
        if self.vertex_snap.is_some() {
            let target = match self.vertex_snap.as_ref().unwrap().stage {
                VertexSnapStage::PickSource => None,
                VertexSnapStage::PickTarget { source } => Some(source),
                VertexSnapStage::PickSource2 { anchor } => Some(anchor),
                VertexSnapStage::PickTarget2 { source2, .. } => Some(source2),
            };
            let hover = self.vertex_at_ray(assets, o, d, g, target);
            if let Some(snap) = &mut self.vertex_snap {
                snap.hover = hover;
            }
            self.hover = None;
            self.hover_handle = None;
            self.hover_handle_of = None;
            self.hover_stack.clear();
            return;
        }
        if self.edge_snap.is_some() {
            let target_mode = match self.edge_snap.as_ref().unwrap().stage {
                EdgeSnapStage::PickSource => false,
                EdgeSnapStage::PickTarget { .. } => true,
            };
            let hover = self.edge_at_ray(assets, o, d, g, target_mode);
            if let Some(snap) = &mut self.edge_snap {
                snap.hover = hover;
            }
            self.hover = None;
            self.hover_handle = None;
            self.hover_handle_of = None;
            self.hover_stack.clear();
            return;
        }
        match self.acts_as() {
            Tool::Select => {
                if self.drag == Drag::None {
                    let found = self.handle_at_ray(assets, o, d);
                    self.hover_handle = found.map(|f| f.1);
                    self.hover_handle_of = found.map(|f| f.0);
                    let mut stack = Vec::new();
                    self.hover = if self.hover_handle.is_some() { self.selected } else { self.pick_into(assets, o, d, g, &mut stack) };
                    self.hover_stack = stack;
                }
            }
            Tool::Tiles => {
                self.hover_tile = g.map(|p| tile_of(p.truncate()));
            }
            Tool::Roads => self.plan_road(assets),
            // (Game logic: a stop, start point or other helper already there is picked to
            // select and move, not put again on top of it)
            Tool::Objects if self.tool == Tool::Logic && self.drag == Drag::None => {
                self.hover = self.pick(assets, o, d, g).filter(|s| self.is_logic_object(assets, *s));
                if self.hover.is_some() {
                    self.ghost_pos = None;
                    self.stop_twin = None;
                } else {
                    self.plan_object(assets, _lib);
                }
            }
            Tool::Objects => self.plan_object(assets, _lib),
            _ => {}
        }
    }

    /// What the Game logic tool picks rather than places over: a bus stop, a start point or
    /// any helper the game does not show (car parks, sound sources, …).
    pub(super) fn is_logic_object(&self, assets: &mut Assets, s: Sel) -> bool {
        let Sel::Object(k, id) = s else { return false };
        let Some(o) = self.doc.as_ref().and_then(|d| selection::any_object(d, k, id)) else { return false };
        let file = o.file.clone();
        o.flag == 7 || self.doc.as_ref().map(|d| d.global.entry_points.iter().any(|e| e.object_id == id)).unwrap_or(false) || assets.object(&file).map(|m| m.technical).unwrap_or(false)
    }

    /// The cursor at a ground point (scripted use: the demo and tests).
    pub fn hover_point(&mut self, assets: &mut Assets, _lib: &Library, p: DVec3) {
        self.cursor = Some(p);
        self.cursor_in_view = true;
        // (no ray is given: there is no face to read under the cursor)
        self.surface = None;
        match self.acts_as() {
            Tool::Roads => self.plan_road(assets),
            Tool::Objects => self.plan_object(assets, _lib),
            Tool::Tiles => self.hover_tile = Some(tile_of(p.truncate())),
            _ => {}
        }
    }

    /// Continuous work while a button is held (brushes, dragging).
    pub fn tick(&mut self, assets: &mut Assets, dt: f64, held: bool) {
        self.learn(assets);
        if let Some((k, id, length, radius)) = self.shape_request.take() {
            self.set_spline_shape(assets, k, id, length, radius);
        }
        if let Some((k, id, at_end, heading)) = self.heading_request.take() {
            self.set_spline_heading(assets, k, id, at_end, heading);
        }
        // (once the objects' models are there: their outlines are needed)
        if self.level_request {
            let files: Vec<String> = self.doc.as_ref().map(|d| self.selection().iter().filter_map(|s| if let Sel::Object(k, id) = s { d.object(*k, *id).map(|o| o.file.clone()) } else { None }).collect()).unwrap_or_default();
            if files.iter().all(|f| assets.object(f).is_some() || assets.object_failed(f)) {
                self.level_request = false;
                let n = self.level_under_objects(assets);
                self.toast(format!("{} {n}", tr("Ground levelled under objects:", "Земля выровнена под объектами:")));
            }
        }
        // (an undo in between closed the step: the plates are as they were)
        if !self.pending_rebuild.is_empty() && self.drag == Drag::None {
            if self.history.is_open() {
                self.rebuild_pending(assets);
                self.history.commit();
            }
            self.pending_rebuild.clear();
            self.pending_options.clear();
            self.pending_arms.clear();
        }
        // (numbers typed or Shift changed: the road drawn follows at once)
        if self.replan && self.acts_as() == Tool::Roads {
            self.plan_road(assets);
        }
        self.replan = false;
        if !held {
            match std::mem::replace(&mut self.drag, Drag::None) {
                Drag::None => {}
                Drag::Move { started, .. } => {
                    if started {
                        let sels = self.selection();
                        if let Some(doc) = self.doc.as_mut() {
                            selection::unlink_outside(doc, &mut self.history, &sels);
                        }
                        let arms = std::mem::take(&mut self.move_arms);
                        self.carry(&arms, DVec2::ZERO, 0.0, self.move_delta, 0.0);
                        self.ground_to_selection();
                        self.rebuild_pending(assets);
                    }
                    self.carry_preview.clear();
                    self.history.commit();
                }
                Drag::MeshGizmo { started, .. } => {
                    if let (true, Some(s)) = (started, self.shape.as_mut().filter(|s| s.editing)) {
                        s.end_drag();
                    } else if let (true, Some(m)) = (started, self.mesh.as_mut()) {
                        m.end_drag();
                    }
                }
                Drag::Gizmo { grab, started } => {
                    if started {
                        self.finish_gizmo(assets, grab);
                    }
                    self.carry_preview.clear();
                    // (a scale is finished by the app, which makes the scaled files: in the same step)
                    if self.scale_requests.is_empty() {
                        self.history.commit();
                    }
                }
                Drag::Reshape(k, id, _) => self.finish_reshape(k, id),
                Drag::Brush => self.history.commit(),
            }
            return;
        }
        let Some(c) = self.cursor else { return };
        match self.drag {
            Drag::Brush => match self.tool {
                Tool::Terrain => self.brush_terrain(assets, c.truncate(), dt),
                Tool::Paint => self.brush_paint(c.truncate(), dt),
                Tool::Objects => self.brush_plants(assets, c.truncate(), dt),
                _ => {}
            },
            Drag::Move { grab, started } => {
                let raw = c.truncate() - grab;
                if !started {
                    if raw.length() < MOVE_THRESHOLD || self.move_from.is_empty() {
                        return;
                    }
                    self.history.begin(tr("Move", "Перемещение"));
                    self.drag = Drag::Move { grab, started: true };
                    self.move_arms = self.arms_for(&self.selection());
                }
                // (the grid holds the first one's place; the rest keep their distances)
                let first = self.move_from[0].pos;
                let delta = self.snap_point(first + raw) - first;
                let Some(doc) = self.doc.as_mut() else { return };
                let now = selection::transform(doc, &mut self.history, &self.move_from, DVec2::ZERO, 0.0, delta);
                // (the roads a junction holds follow when it is let go; meanwhile their new shape
                // is shown)
                let all: Vec<selection::Arm> = self.move_arms.iter().flat_map(|g| g.1.iter().copied()).collect();
                self.carry_preview = selection::carry_plans(doc, &all, DVec2::ZERO, 0.0, delta, 0.0, &|_| false).into_iter().flatten().collect();
                self.move_delta = delta;
                self.set_selection_unique(now);
            }
            Drag::Gizmo { grab, started } => self.drag_gizmo(grab, started),
            Drag::MeshGizmo { grab, started } if self.shape_editing() => self.shape_drag(grab, started),
            Drag::MeshGizmo { grab, started } => {
                let (Some(view), Some(m)) = (self.gizmo_view.clone(), self.mesh.as_mut()) else { return };
                if !started {
                    if !grab.moved(&view) {
                        return;
                    }
                    m.begin_drag();
                    self.drag = Drag::MeshGizmo { grab, started: true };
                }
                let change = grab.change(&view, self.snap_angle.then_some(self.angle_step));
                m.drag(change, grab.gizmo.pivot);
                self.xform_value = match change {
                    crate::gizmo::Change::Move(d) => d.length(),
                    crate::gizmo::Change::Turn(_, deg) => deg,
                    crate::gizmo::Change::Scale(f) => f.max_element().max(f.min_element()),
                };
            }
            Drag::Reshape(k, id, h) => {
                let mut p = self.snap_point(c.truncate());
                // an end dropped on a junction plate goes to its centre and becomes an arm
                let ai = self.editing_paths();
                self.reshape_plate = if h == Handle::Mid || ai { None } else { self.plate_at(assets, c.truncate()) };
                if let Some((_, centre, _)) = self.reshape_plate {
                    p = centre.truncate();
                }
                // (an AI path's end dragged to the end of a lane: it goes there, tangent to it, to join it)
                let kind = self.doc.as_ref().and_then(|d| d.spline(k, id)).and_then(|s| assets.spline(&s.file)).and_then(|m| m.def.paths.first().map(|q| q.kind));
                let lane = match (ai, h, kind) {
                    (true, Handle::Start | Handle::End, Some(kind)) => self.snap_lane_kind(assets, c.truncate(), h == Handle::Start, kind).filter(|(a, _)| a.mid.is_none()).map(|(a, _)| a),
                    _ => None,
                };
                if let Some(a) = &lane {
                    p = a.pos.truncate();
                }
                // (the face of an object under the cursor: the end laid on a bridge's deck, a
                // platform or a ramp, at that face's height. A junction plate or the end of a
                // lane it is to join comes first.)
                let surf = match (h, self.snap_surface, self.reshape_plate, &lane) {
                    (Handle::Start | Handle::End, true, None, None) => self.surface,
                    _ => None,
                };
                if let Some(q) = surf {
                    p = q.truncate();
                }
                let joined = self.helper_anchors(assets, c.truncate(), f64::MAX);
                let locked = |q: DVec2| joined.iter().any(|j| (j.truncate() - q).length() < 0.6);
                let Some(doc) = self.doc.as_ref() else { return };
                let ground = |q: DVec2| doc.ground(q);
                self.reshape = Some(match h {
                    Handle::Start | Handle::End => match (&lane, surf) {
                        (Some(a), _) => reshape::drag_end_aligned(doc, k, id, h == Handle::End, p, roads::norm_deg(a.heading + 180.0), &ground, &|_| false).or_else(|_| reshape::drag_end(doc, k, id, h == Handle::End, p, &ground, &locked)),
                        (None, Some(q)) => reshape::drag_end_at(doc, k, id, h == Handle::End, q.truncate(), q.z, &locked),
                        (None, None) => reshape::drag_end(doc, k, id, h == Handle::End, p, &ground, &locked),
                    },
                    // (an AI path bent in the middle keeps the way it leaves and meets the lanes it is joined to)
                    Handle::Mid if ai => reshape::drag_mid(doc, k, id, p, &|_| true).or_else(|_| reshape::drag_mid(doc, k, id, p, &locked)),
                    Handle::Mid => reshape::drag_mid(doc, k, id, p, &locked),
                });
            }
            Drag::None => {}
        }
    }
}
