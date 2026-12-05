//! The mouse and the keys in the view.

use super::*;

impl App {
    // ------------------------------------------------------------------ input

    pub(super) fn key(&mut self, code: Option<KeyCode>, logical: &Key, pressed: bool, el: &ActiveEventLoop) {
        let map = Keymap::of(&self.prefs.keys, Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls));
        if let Some(code) = code {
            if pressed && self.ui.key_capture.is_some() {
                self.capture_key(code);
                return;
            }
            // (the spline editor's or the junction editor's window under the pointer takes its own keys)
            if self.spline_ed.takes_keys || self.cj.takes_keys {
                return;
            }
            // (the edit mode of a mesh takes its keys first, Blender's where it can)
            if pressed && (self.shape_key(code) || self.mesh_key(code)) {
                return;
            }
            let held = [(Cmd::Forward, 0), (Cmd::Back, 1), (Cmd::Left, 2), (Cmd::Right, 3), (Cmd::TurnLeft, 4), (Cmd::TurnRight, 5)];
            for (cmd, which) in held {
                if map.is_key(cmd, code) {
                    match which {
                        0 => self.keys.w = pressed,
                        1 => self.keys.s = pressed,
                        2 => self.keys.a = pressed,
                        3 => self.keys.d = pressed,
                        4 => self.keys.q = pressed,
                        _ => self.keys.e = pressed,
                    }
                }
            }
            match code {
                KeyCode::ArrowUp => self.keys.arrows[0] = pressed,
                KeyCode::ArrowLeft => self.keys.arrows[1] = pressed,
                KeyCode::ArrowDown => self.keys.arrows[2] = pressed,
                KeyCode::ArrowRight => self.keys.arrows[3] = pressed,
                _ => {}
            }
        }
        if !pressed || self.ed.doc.is_none() {
            return;
        }
        // (a grab holds the keyboard, as Blender's does: X, Y, Z lock it, numbers say how far,
        // Enter or Esc lets it go; Ctrl is left to the rest, for an undo. F9 changes which
        // path Ctrl snaps, and it has to work while Ctrl is held)
        if self.ed.grab.is_some() && code == Some(KeyCode::F9) {
            self.ed.grab_next_path();
            if let Some(at) = self.ed.cursor {
                self.ed.grab_follow_with(self.assets.as_mut(), at, self.mouse.pos);
            }
            return;
        }
        if self.ed.grab.is_some() && !self.keys.ctrl {
            self.grab_key(code);
            return;
        }
        // (a turn taken hold of by R holds the keyboard as the grab does: numbers say the angle,
        // Enter or Esc lets it go)
        if self.ed.rot_dragging() && !self.keys.ctrl {
            self.rot_key(code);
            return;
        }
        // (the crossing editor: N adds a path carried on from the picked one, as its "+"
        // does - before the map's own "new object" takes the key)
        if self.crossing.open
            && code == Some(KeyCode::KeyN)
            && !self.keys.ctrl
            && !self.keys.alt
            && !self.keys.shift
            && self.crossing.continue_path()
        {
            return;
        }
        // (the same N, on the map itself: a spline is selected and the roads tool is not the
        // one in hand, so a piece is carried on from its end instead of a new object)
        if !self.crossing.open
            && code == Some(KeyCode::KeyN)
            && !self.keys.ctrl
            && !self.keys.alt
            && !self.keys.shift
            && self.ed.continue_spline()
        {
            return;
        }
        // (the crossing editor: Delete takes the picked path out, as the list's bin does)
        if self.crossing.open
            && code == Some(KeyCode::Delete)
            && !self.keys.ctrl
            && !self.keys.alt
            && self.crossing.delete_picked()
        {
            return;
        }
        // (the crossing editor: K cuts the picked path in two, the same key as the map's knife,
        // which is what cuts a spline. The map is held while the editor is open, so the knife
        // itself has nothing to cut here)
        if self.crossing.open
            && code == Some(KeyCode::KeyK)
            && !self.keys.ctrl
            && !self.keys.alt
            && !self.keys.shift
            && self.crossing.split_picked()
        {
            self.ed.toast(tr("Cut in two: each piece can now be changed on its own", "Разрезана надвое: каждый кусок теперь можно менять отдельно"));
            return;
        }
        let ctrl = self.keys.ctrl;
        let shift = self.keys.shift;
        let mut actions = Vec::new();
        let cmd = code.and_then(|c| map.find(c, ctrl, shift));
        match code {
            Some(KeyCode::KeyY) if ctrl => actions.push(Action::Redo),
            Some(KeyCode::KeyP) if ctrl && shift => self.ui.palette.show(),
            // Ctrl+1…9: a saved view gone to (Shift: the view kept there)
            Some(k @ (KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 | KeyCode::Digit5 | KeyCode::Digit6 | KeyCode::Digit7 | KeyCode::Digit8 | KeyCode::Digit9)) if ctrl => {
                let n = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9].iter().position(|d| *d == k).unwrap_or(0);
                self.ui.views.follow(self.ed.doc.as_ref().map(|d| d.dir.as_path()));
                if shift {
                    let at = self.ui.views.store(n, &self.cam);
                    self.ed.toast(format!("{} {}", tr("View kept as", "Вид запомнен как"), at + 1));
                } else if !self.ui.views.go(n, &mut self.cam) {
                    self.ed.toast(format!("{} {} (Ctrl+Shift+{})", tr("No view kept as", "Нет вида под номером"), n + 1, n + 1));
                }
            }
            // Alt + arrows: the selection a step (the grid's; Shift: 10 cm) along the map's axis
            // nearest to the way the arrow points on the screen
            Some(k @ (KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight)) if self.keys.alt && self.ed.selected.is_some() => {
                let (f, r, _) = self.cam.axes();
                let ground = |v: DVec3| DVec2::new(v.x, v.y).normalize_or(DVec2::Y);
                let dir = match k {
                    KeyCode::ArrowUp => ground(f),
                    KeyCode::ArrowDown => -ground(f),
                    KeyCode::ArrowRight => ground(r),
                    _ => -ground(r),
                };
                let axis = if dir.x.abs() > dir.y.abs() { DVec2::new(dir.x.signum(), 0.0) } else { DVec2::new(0.0, dir.y.signum()) };
                let step = if shift { 0.1 } else { self.ed.grid_step };
                self.ed.move_selection_by(axis * step);
            }
            // Alt + Page Up / Down: the selection up or down 10 cm (Shift: 1 m)
            Some(k @ (KeyCode::PageUp | KeyCode::PageDown)) if self.keys.alt && self.ed.selected.is_some() => {
                let step = if shift { 1.0 } else { 0.1 };
                self.ed.raise_selection(if k == KeyCode::PageUp { step } else { -step });
            }
            Some(KeyCode::Backspace) | Some(KeyCode::Delete) => self.ed.delete_selected(),
            _ => {
                if let Some(c) = cmd {
                    self.run_cmd(c, shift, &mut actions);
                }
            }
        }
        if let Key::Named(NamedKey::Escape) = logical {
            if self.ui.view_menu.take().is_some() {
                // (only the view's menu closes)
            } else if self.ed.vertex_snap.is_some() {
                self.ed.cancel_vertex_snap();
            } else if self.ed.edge_snap.is_some() {
                self.ed.cancel_edge_snap();
            } else if std::mem::take(&mut self.ed.cutting) {
                // (only the knife goes, the selection stays)
            } else if self.ed.link_pick.take().is_some() | self.ed.link_pick_many.take().is_some() {
                // (only the linking is called off, the object stays selected)
            } else if self.ed.take_path_connect() {
                // (only the path connect is called off, the point stays picked)
            } else if self.ed.tool != Tool::Select && !self.ed_has_pending() {
                self.ed.set_tool(Tool::Select);
            } else {
                // (Select: Esc lets the selection go; another tool calls off what it was doing)
                if self.ed.right_click() {
                    self.ed.select(None);
                }
                self.ed.cancel();
            }
        }
        for a in actions {
            self.do_action(a, el);
        }
    }

    /// The keys a grab takes (Blender's G in the Blender and OMSI key sets): the axis to lock
    /// it to, the distance typed, and the end of it. Everything else is held off meanwhile.
    pub(super) fn grab_key(&mut self, code: Option<KeyCode>) {
        let Some(code) = code else { return };
        let digit = |c: KeyCode| -> Option<u8> {
            let rows = [
                [KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9],
                [KeyCode::Numpad0, KeyCode::Numpad1, KeyCode::Numpad2, KeyCode::Numpad3, KeyCode::Numpad4, KeyCode::Numpad5, KeyCode::Numpad6, KeyCode::Numpad7, KeyCode::Numpad8, KeyCode::Numpad9],
            ];
            rows.iter().find_map(|r| r.iter().position(|k| *k == c).map(|n| n as u8))
        };
        match code {
            KeyCode::Escape => {
                self.ed.grab_cancel();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.ed.grab_confirm();
            }
            KeyCode::KeyX => self.ed.grab_axis(0),
            KeyCode::KeyY => self.ed.grab_axis(1),
            KeyCode::KeyZ => self.ed.grab_axis(2),
            KeyCode::Backspace => self.ed.grab_backspace(),
            KeyCode::Minus | KeyCode::NumpadSubtract => self.ed.grab_type('-'),
            KeyCode::Period | KeyCode::Comma | KeyCode::NumpadDecimal => self.ed.grab_type('.'),
            _ => {
                if let Some(n) = digit(code) {
                    self.ed.grab_type((b'0' + n) as char);
                }
            }
        }
    }

    /// The crossing editor holds the map: its window is open with a crossing in it.
    pub(super) fn crossing_holds(&self) -> bool {
        self.crossing.open && self.crossing.has_sheet()
    }

    /// The keys a turn taken hold of by R answers: numbers type the angle, Enter keeps it, Esc
    /// puts it back.
    pub(super) fn rot_key(&mut self, code: Option<KeyCode>) {
        let Some(code) = code else { return };
        let digit = |c: KeyCode| -> Option<u8> {
            let rows = [
                [KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9],
                [KeyCode::Numpad0, KeyCode::Numpad1, KeyCode::Numpad2, KeyCode::Numpad3, KeyCode::Numpad4, KeyCode::Numpad5, KeyCode::Numpad6, KeyCode::Numpad7, KeyCode::Numpad8, KeyCode::Numpad9],
            ];
            rows.iter().find_map(|r| r.iter().position(|k| *k == c).map(|n| n as u8))
        };
        match code {
            KeyCode::Escape => {
                self.ed.rot_cancel();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.ed.rot_confirm();
            }
            KeyCode::KeyX => self.ed.rot_axis(0),
            KeyCode::KeyY => self.ed.rot_axis(1),
            KeyCode::KeyZ => self.ed.rot_axis(2),
            KeyCode::Backspace => self.ed.rot_backspace(),
            KeyCode::Minus | KeyCode::NumpadSubtract => self.ed.rot_type('-'),
            KeyCode::Period | KeyCode::Comma | KeyCode::NumpadDecimal => self.ed.rot_type('.'),
            _ => {
                if let Some(n) = digit(code) {
                    self.ed.rot_type((b'0' + n) as char);
                }
            }
        }
    }

    /// Puts the command being set on the key just pressed (Esc: leaves it as it was).
    pub(super) fn capture_key(&mut self, code: KeyCode) {
        if code == KeyCode::Escape {
            self.ui.key_capture = None;
        } else if crate::controls::bindable(code) {
            if let Some(cmd) = self.ui.key_capture.take() {
                let chord = crate::controls::Chord { code, ctrl: self.keys.ctrl, shift: self.keys.shift };
                let preset = Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls);
                crate::controls::bind(&mut self.prefs.keys, preset, cmd, Some(chord));
                self.prefs.save();
            }
        }
    }

    pub(super) fn run_cmd(&mut self, c: Cmd, shift: bool, actions: &mut Vec<Action>) {
        match c {
            // (held keys: the camera takes them every frame)
            Cmd::Forward | Cmd::Back | Cmd::Left | Cmd::Right | Cmd::TurnLeft | Cmd::TurnRight => {}
            Cmd::Undo => actions.push(Action::Undo),
            Cmd::Redo => actions.push(Action::Redo),
            Cmd::Save => actions.push(Action::Save),
            Cmd::Copy => actions.push(Action::Copy),
            Cmd::Cut => actions.push(Action::Cut),
            Cmd::Paste => actions.push(Action::Paste),
            Cmd::Duplicate => actions.push(Action::Duplicate),
            Cmd::SelectAll => actions.push(Action::SelectAll),
            Cmd::Find => self.ui.find.show(),
            Cmd::Commands => self.ui.palette.show(),
            Cmd::Settings => self.ui.help_open = true,
            Cmd::ToolSelect => self.ed.set_tool(Tool::Select),
            Cmd::ToolRoads => self.ed.set_tool(Tool::Roads),
            Cmd::ToolObjects => self.ed.set_tool(Tool::Objects),
            Cmd::ToolLogic => self.ed.set_tool(Tool::Logic),
            Cmd::ToolTerrain => self.ed.set_tool(Tool::Terrain),
            Cmd::ToolPaint => self.ed.set_tool(Tool::Paint),
            Cmd::ToolTiles => self.ed.set_tool(Tool::Tiles),
            Cmd::Rotate => {
                // (Blender's R: the selection is taken hold of and turns with the pointer, as G
                // moves it. The OMSI key set keeps R as one turn of the angle step, and Shift
                // still turns by a step in either set)
                let blender = matches!(Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls), Preset::Blender);
                // (the Objects tool turns the object it is about to place, by a step, in either set)
                if shift || !blender || self.ed.places_objects() {
                    self.ed.rotate(if shift { -self.ed.angle_step } else { self.ed.angle_step });
                } else {
                    self.ed.rot_begin(self.mouse.pos);
                }
            }
            Cmd::Ruler => self.ed.toggle_ruler(),
            Cmd::Knife => self.ed.toggle_cutting(),
            Cmd::NextPiece | Cmd::PrevPiece => {
                self.ed.select_linked(c == Cmd::NextPiece, shift);
            }
            Cmd::SnapVertex if !self.crossing.open => {
                if self.ed.vertex_snap.is_some() {
                    self.ed.cancel_vertex_snap();
                } else {
                    self.ed.start_vertex_snap();
                }
            }
            Cmd::SnapEdge if !self.crossing.open => {
                if self.ed.edge_snap.is_some() {
                    self.ed.cancel_edge_snap();
                } else {
                    self.ed.start_edge_snap();
                }
            }
            Cmd::CompleteTo => self.ed.complete_to(),
            Cmd::EditMesh => self.toggle_edit_mode(),
            Cmd::Polygon | Cmd::PolygonClick => {
                let splines = self.ed.selection().iter().any(|s| matches!(s, Sel::Spline(..)));
                self.mesh_action(if splines && c == Cmd::Polygon { crate::ui_mesh::MeshAction::PolygonFromSplines } else { crate::ui_mesh::MeshAction::PolygonDraw });
            }
            Cmd::JoinObjects => self.mesh_action(crate::ui_mesh::MeshAction::Join),
            Cmd::XformMove | Cmd::XformRotate | Cmd::XformScale => {
                use crate::editor::Xform;
                let x = match c { Cmd::XformMove => Xform::Move, Cmd::XformRotate => Xform::Rotate, _ => Xform::Scale };
                // (Blender's G, in the Blender and OMSI key sets: the selection is taken hold of
                // and follows the pointer at once; X, Y, Z lock it. Nothing selected: the
                // handles come up instead, as openMapper has them)
                let grab = x == Xform::Move && matches!(Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls), Preset::Omsi | Preset::Blender);
                if grab {
                    self.ed.set_tool(Tool::Select);
                }
                if !(grab && self.ed.grab_begin(self.mouse.pos)) {
                    self.ed.set_tool(Tool::Select);
                    self.ed.xform = if self.ed.xform == x { Xform::Select } else { x };
                }
            }
            Cmd::BuildRoad => actions.push(Action::BuildRoad),
            // (Enter, as OMSI 2's editor has it: what is being drawn is finished)
            Cmd::Confirm => actions.push(Action::BuildRoad),
            Cmd::NewObject => self.ed.new_object(&self.lib),
            Cmd::TileGrid => self.ed.show_grid = !self.ed.show_grid,
            Cmd::Group => self.ed.group_selection(),
            Cmd::Ungroup => self.ed.ungroup_selection(),
            Cmd::LookDown => {
                self.cam.yaw = (self.cam.yaw / 360.0).round() * 360.0;
                self.cam.pitch = 89.0;
            }
            Cmd::View2d => self.ui.view_2d = !self.ui.view_2d,
            Cmd::Assets => self.ui.assets.open = !self.ui.assets.open,
            Cmd::Overview => self.ui.minimap.open = !self.ui.minimap.open,
            Cmd::Lines => self.tt.open = !self.tt.open,
            Cmd::Traffic => self.traffic.open = !self.traffic.open,
            Cmd::Imagery => self.geo.open = !self.geo.open,
            Cmd::BrushSmaller => self.ed.brush_radius = (self.ed.brush_radius / 1.2).max(3.0),
            Cmd::BrushLarger => self.ed.brush_radius = (self.ed.brush_radius * 1.2).min(150.0),
            Cmd::Delete => self.ed.delete_selected(),
            Cmd::Focus => actions.push(Action::FocusSelection),
            Cmd::TestDrive => actions.push(if shift { Action::PlayHere(false) } else { Action::Play }),
            Cmd::Picture => actions.push(Action::ViewPicture),
            // (the crossing editor has its own use for the keys)
            Cmd::SnapVertex | Cmd::SnapEdge => {}
        }
    }

    pub(super) fn ed_has_pending(&self) -> bool {
        self.ed.selected.is_some() || !self.ed.plant_outline.is_empty() || self.ed.ramp_start.is_some()
    }

    /// The camera moves like a fly-through (Unity / Unreal) rather than over a map.
    /// The camera works as Unity's scene view (the default), else as a map editor's.
    pub(super) fn fly_style(&self) -> bool {
        !self.prefs.omsi_controls && self.prefs.camera != "map"
    }

    /// While the view was moving only the ground was followed under the cursor (a city-sized map
    /// cannot be searched every frame): what stands there is looked for now, before a click
    /// takes it.
    pub(super) fn fresh_hover(&mut self) {
        if !self.ed.hover_ground_only {
            return;
        }
        self.ed.hover_ground_only = false;
        if let (Some((o, d)), Some(assets)) = (self.view_ray(), self.assets.as_mut()) {
            self.ed.hover_ray(assets, &self.lib, o, d);
        }
    }

    /// What a drag of the map holds: the point under the cursor, else where the cursor's ray
    /// meets the level of the point looked at.
    pub(super) fn grab_point(&self) -> Option<DVec3> {
        // (the cursor's own ray at the cursor point's level: several trackpad moves come
        // within one frame, before the cursor point is found again)
        let (o, d) = self.view_ray()?;
        let z = self.ed.cursor.map(|c| c.z).unwrap_or(self.cam.target.z);
        (d.z.abs() > 1e-3 && (z - o.z) / d.z > 0.0).then(|| o + d * ((z - o.z) / d.z))
    }

    pub(super) fn view_ray(&self) -> Option<(DVec3, DVec3)> {
        let v = self.view;
        if !v.is_positive() {
            return None;
        }
        Some(self.cam.ray(self.mouse.pos.0 - v.min.x, self.mouse.pos.1 - v.min.y, v.width(), v.height()))
    }

    /// The point of the 3D view a world point is drawn at (the interface's points). The view
    /// matrix is relative to the camera's render origin (f32 precision), so
    /// [`Camera::project`] is what works it out: doing it here without that origin put every
    /// click metres from the path it was aimed at.
    pub(super) fn view_point(&self, w: DVec3) -> Option<(f32, f32)> {
        let v = self.view;
        if !v.is_positive() {
            return None;
        }
        let (x, y) = self.cam.project(w, v.width(), v.height())?;
        Some((v.min.x + x, v.min.y + y))
    }

    /// Where the crossing being edited stands on the map, and how the object's own frame
    /// lies there (the paths of the window are written in that frame).
    pub(super) fn crossing_place(&mut self) -> Option<(DVec3, glam::Mat4)> {
        let Sel::Object(k, id) = self.crossing.object()? else { return None };
        let (file, rot) = {
            let doc = self.ed.doc.as_ref()?;
            let o = doc.object(k, id)?;
            (o.file.clone(), o.rot)
        };
        let abs = self.assets.as_mut().and_then(|a| a.object(&file)).map(|m| m.abs_height).unwrap_or(true);
        let doc = self.ed.doc.as_ref()?;
        let o = doc.object(k, id)?;
        let world = doc.object_world(k, o, abs);
        Some((world, crate::render::object_matrix(DVec3::ZERO, rot)))
    }

    /// Puts the nearby ends the window just gathered onto the map, at the crossing's place
    /// now. Done after the window, so the circles drawn this frame are the ones a click hits.
    pub(super) fn sync_crossing_nearby(&mut self) {
        if !self.crossing.open {
            self.ed.crossing_nearby.clear();
            self.ed.crossing_world = None;
            return;
        }
        let place = self.crossing_place();
        self.ed.crossing_world = place;
        self.ed.crossing_nearby.clear();
        self.ed.crossing_complete = false;
        if !self.crossing.wants_nearby() {
            return;
        }
        let Some((world, m)) = place else { return };
        // (the point is the map's, so it can be drawn and clicked where it is; the joint itself
        // stays in the object's frame, the frame the crossing's paths are written in - nothing
        // else is to convert it)
        let mapped = nearby_on_map(self.crossing.neighbours(), world, &m);
        let reach = (self.cam.distance * 3.0).clamp(500.0, 3500.0);
        self.ed.crossing_nearby = cull_nearby(mapped, self.crossing.nearby_own(), self.cam.target.truncate(), reach, 500);
        self.ed.crossing_complete = self.crossing.completing();
    }

    /// How wide a green circle is on the screen, in pixels, with room for its tick and for
    /// a click that lands on the circle rather than on its exact centre.
    pub(super) fn nearby_hit_px(&self, at: DVec3) -> f32 {
        // (the disc as it is drawn, which is thinner now: the pick stays generous, since a
        // green end is a small thing to hit on a junction)
        let r = (self.cam.distance * 0.00115).clamp(0.035, 0.72);
        let tick = (self.cam.distance * 0.012).clamp(0.35, 2.6);
        let Some(a) = self.view_point(at) else { return 40.0 };
        let Some(b) = self.view_point(at + DVec3::X * r.max(tick)) else { return 40.0 };
        let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        (d + 18.0).clamp(32.0, 96.0)
    }

    /// A click on the map of the crossing being edited: an end of a path is taken (the drag
    /// then moves it), or a path is picked. False when nothing of the crossing is there.
    ///
    /// The crossing editor holds the map while it is open (no object or spline is picked or
    /// moved), so its paths answer the click with whatever tool is chosen.
    pub(super) fn crossing_pick_on_map(&mut self) -> bool {
        if !self.crossing.on_map() || self.keys.alt {
            return false;
        }
        // (a gizmo handle under the cursor belongs to the map's own move, turn and scale)
        if self.ed.gizmo_under_cursor() {
            return false;
        }
        // (the place the frame was drawn with: a green circle is judged by exactly where it
        // was seen, not by a place worked out again - which may differ once a model has
        // loaded in the background)
        let place = self.ed.crossing_world.or_else(|| self.crossing_place());
        let Some((world, m)) = place else { return false };
        let p = self.mouse.pos;
        let screen_of = |q: DVec3, world: DVec3, m: glam::Mat4| -> Option<(f32, f32)> {
            self.view_point(world + m.transform_point3(q.as_vec3()).as_dvec3())
        };
        let dist = |s: (f32, f32)| ((s.0 - p.0).powi(2) + (s.1 - p.1).powi(2)).sqrt();
        // (a nearby end picked: the green circles are the ones the frame drew, judged where
        // they were seen - not worked out again from the object's place, which a model
        // finishing its load in the background can shift)
        if self.crossing.wants_nearby() {
            let mut pick: Option<(f32, crate::crossing_edit::Joint)> = None;
            // (completing: the two arrows either side of the end, not the disc they share.
            // The nearer arrow is the way the join arrives)
            let choices = |w: DVec3, j: crate::crossing_edit::Joint| -> Vec<(DVec3, crate::crossing_edit::Joint)> {
                if self.crossing.completing() {
                    let gap = crate::crossing_edit::end_mark_len(self.cam.distance) * 0.7;
                    let dir = self.ed.crossing_world.as_ref().map(|(_, m)| crate::crossing_edit::heading_in_frame(j.geom, m)).unwrap_or(j.geom);
                    crate::crossing_edit::arrival_choices(w, j, gap, dir).to_vec()
                } else {
                    vec![(w, j)]
                }
            };
            for (w, j) in &self.ed.crossing_nearby {
                for (at, q) in choices(*w, *j) {
                    // (the circle is drawn 0.55 m up: disc() adds 0.15 on a lift of 0.4. Judging
                    // the click on the ground put it tens of pixels off the circle when the
                    // view is low, so the circle was seen and the click missed)
                    let at = at + DVec3::Z * 0.55;
                    let Some(s) = self.view_point(at) else { continue };
                    let d = dist(s);
                    if d <= self.nearby_hit_px(at) && pick.as_ref().map(|b| d < b.0).unwrap_or(true) {
                        pick = Some((d, q));
                    }
                }
            }
            if let Some((_, j)) = pick {
                // (the joint itself is already in the object's frame - `sync_crossing_nearby`
                // only turns its *point* into the map's for drawing and picking. Converting it
                // again puts it millions of metres out, which `FAR_JOIN` then refuses, and the
                // circle would answer no click at all.)
                self.crossing.take_nearby(j);
                return true;
            }
        }
        // (an end: nearer than a path's line, since it is what is dragged. The picked paths'
        // own ends win - the end of one piece and the start of the next are the same point, so
        // nearest-first dragged the neighbour instead of the path being worked on)
        let picked = self.crossing.selection();
        let mut best: Option<(f32, (usize, bool))> = None;
        for (i, at_end, q) in self.crossing.map_ends() {
            if !picked.contains(&i) {
                continue;
            }
            let Some(s) = screen_of(q, world, m) else { continue };
            let d = dist(s);
            if d <= 14.0 && best.map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, (i, at_end)));
            }
        }
        if best.is_none() {
            for (i, at_end, q) in self.crossing.map_ends() {
                if picked.contains(&i) {
                    continue;
                }
                let Some(s) = screen_of(q, world, m) else { continue };
                let d = dist(s);
                if d <= 14.0 && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, (i, at_end)));
                }
            }
        }
        if let Some((_, hit)) = best {
            self.crossing.push_undo();
            return self.crossing.take_map_end(Some(hit));
        }
        // (otherwise the path itself: the nearest point of its line, not only its samples,
        // so a click between two samples still lands on it)
        let mut best: Option<(f32, usize)> = None;
        for (i, pts) in self.crossing.map_paths() {
            let line: Vec<(f32, f32)> = pts.iter().filter_map(|q| screen_of(*q, world, m)).collect();
            for w in line.windows(2) {
                let d = dist_to_segment(p, w[0], w[1]);
                if d <= 9.0 && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, i));
                }
            }
        }
        // (Ctrl or Shift adds the path to the pick rather than replacing it, as the list does)
        let add = self.keys.ctrl || self.keys.shift;
        best.is_some_and(|(_, i)| self.crossing.select_on_map(Some(i), add))
    }

    /// The end the map took, moved to where the cursor is: on the crossing's own level, so a
    /// path stays where the object has it. It snaps to another path's end - the crossing's
    /// own, or a nearby object's, which can be joined but not changed - unless Ctrl is held.
    pub(super) fn crossing_drag_end(&mut self) {
        if self.crossing.map_dragging().is_none() {
            return;
        }
        let Some((i, at_end)) = self.crossing.map_dragging() else { return };
        let Some((world, m)) = self.crossing_place() else { return };
        let Some((o, d)) = self.view_ray() else { return };
        // (the disc is drawn just above the end: the ray meets that height, not the object's
        // own ground, meeting the ground put the point tens of metres from the cursor
        // whenever the path sat above the pivot)
        let handle = self.crossing.map_ends().into_iter().find(|(ii, ae, _)| *ii == i && *ae == at_end).map(|(_, _, q)| q);
        let Some(q) = handle else { return };
        let handle_w = world + m.transform_point3(q.as_vec3()).as_dvec3();
        let plane_z = self.crossing.map_drag_plane(handle_w.z + 0.4);
        let at = if d.z.abs() > 0.02 {
            let t = (plane_z - o.z) / d.z;
            if t > 0.0 { o + d * t } else { return }
        } else {
            return;
        };
        if (at - o).length() > 8_000.0 {
            return;
        };
        // (the snap gives the joint already in the object's frame: the paths are written there)
        let joint = self.crossing_snap_end(at, world, m);
        let local = m.inverse().transform_point3((at - world).as_vec3()).as_dvec3();
        // (what is under the point: the object's own mesh, else the road or the ground. The
        // crossing window knows the object; the map knows the rest)
        let hint = self.crossing.deck_at(&mut self.ed, self.assets.as_mut(), local.truncate());
        self.crossing.drag_map_end(local, joint, hint);
    }

    /// The point a dragged end is taken to: the nearest end of the crossing's own paths or of
    /// a nearby object's, when one is within a few pixels of the cursor - with the way that
    /// path runs away from it, and its rise, so the two pieces meet smoothly. Ctrl keeps the
    /// end where the mouse is. The judgement is made where the circles are drawn - 0.40 m
    /// above its own ends and 0.55 m above a lane's - not at the bare point, since at a low
    /// camera angle the two are tens of pixels apart and the circle under the cursor misses.
    pub(super) fn crossing_snap_end(&mut self, _at: DVec3, world: DVec3, m: glam::Mat4) -> Option<crate::crossing_edit::Joint> {
        if self.keys.ctrl {
            return None;
        }
        let skip = self.crossing.map_dragging();
        let mouse = self.mouse.pos;
        let mut best: Option<(f32, crate::crossing_edit::Joint)> = None;
        let consider = |s: Option<(f32, f32)>, j: crate::crossing_edit::Joint, best: &mut Option<(f32, crate::crossing_edit::Joint)>| {
            let Some(s) = s else { return };
            let d = ((s.0 - mouse.0).powi(2) + (s.1 - mouse.1).powi(2)).sqrt();
            if d <= 16.0 && best.map(|b| d < b.0).unwrap_or(true) {
                *best = Some((d, j));
            }
        };
        for (i, at_end, q) in self.crossing.map_ends() {
            // (the end being dragged is not a target: it is where the cursor already is)
            if skip == Some((i, at_end)) {
                continue;
            }
            let w = world + m.transform_point3(q.as_vec3()).as_dvec3();
            let Some(j) = self.crossing.joint_at(i, at_end) else { continue };
            // (its circle is drawn 0.40 m up - a lift of 0.25 plus the 0.15 `disc()` adds - so
            // that is where the cursor has to be for the end to answer)
            consider(self.view_point(w + DVec3::Z * 0.40), j, &mut best);
        }
        for j in self.crossing_neighbour_joints() {
            // (gathered in the map's frame, so it is judged on the map and handed on in the
            // object's - one frame for every joint `best` holds)
            // (a lane's circle sits 0.55 m up - a lift of 0.4 plus the 0.15 - and judging the
            // bare joint left the green circle under the cursor with nothing to snap to)
            consider(self.view_point(j.pos + DVec3::Z * 0.55), joint_in_object(j, world, &m), &mut best);
        }
        best.map(|b| b.1)
    }

    /// The ends of the paths around the crossing being edited - other objects' and the roads'
    /// own lanes - with the way each runs away from its end and its rise: they are shown on
    /// the map, and a path can be put onto one, but they are not changed from here.
    pub(super) fn crossing_neighbour_joints(&mut self) -> Vec<crate::crossing_edit::Joint> {
        let Some(Sel::Object(k, id)) = self.crossing.object() else { return Vec::new() };
        let Some(doc) = self.ed.doc.as_ref() else { return Vec::new() };
        let Some(_o) = doc.object(k, id) else { return Vec::new() };
        let centre = self.cam.target.truncate();
        let radius = (self.cam.distance * 3.0).clamp(300.0, 3500.0);
        let Some(assets) = self.assets.as_mut() else { return Vec::new() };
        let (lanes, _) = crate::lanes::near_skipping(doc, assets, centre, radius, Some((k, id)));
        // (roads' lanes as well as other objects': a crossing's end is put onto either. Their
        // way and rise come from the lane's own points, so a path put onto one meets it in
        // more than the point)
        let mut out = Vec::new();
        for l in lanes.iter().filter(|l| l.object != Some((k, id))) {
            let n = l.pts.len();
            if n < 2 {
                continue;
            }
            // (both ends. `heading` is the way the lane runs *into* its own body from there, as
            // the crossing's own ends have it; `travel` is the way its traffic actually moves,
            // the other way round when the lane is driven against its geometry)
            for (pos, geom, d, at_end) in [
                (l.pts[0], crate::roads::heading_of((l.pts[1] - l.pts[0]).truncate()), l.pts[1] - l.pts[0], false),
                (l.pts[n - 1], crate::roads::heading_of((l.pts[n - 1] - l.pts[n - 2]).truncate()), l.pts[n - 1] - l.pts[n - 2], true),
            ] {
                let len = d.truncate().length().max(1e-6);
                let heading = if at_end { crate::roads::norm_deg(geom + 180.0) } else { geom };
                let travel = if l.direction == 1 { crate::roads::norm_deg(geom + 180.0) } else { geom };
                let slope = d.z / len;
                out.push(crate::crossing_edit::Joint { pos, heading, slope, flow: crate::crossing_edit::outward_flow(l.direction, at_end), dir: l.direction, travel, geom, kind: l.kind });
            }
        }
        out
    }
}
