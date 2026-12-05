//! One frame: the editor, the interface and the picture.

use super::*;

impl App {
    // ------------------------------------------------------------------ frame

    pub(super) fn frame(&mut self, el: &ActiveEventLoop) {
        self.poll_save();
        let imported = self.importer.take_finished();
        if !imported.is_empty() {
            self.imported(imported);
        }
        let now = Instant::now();
        let gap = (now - self.last).as_secs_f64();
        // (a frame that took far longer than a frame: the first ones build the map's picture
        // and its models, so only those after them are worth a word)
        if gap > 0.4 && self.frames > 10 {
            log::warn!("a frame took {gap:.2} s (frame {})", self.frames);
        }
        let dt = (now - self.last).as_secs_f64().min(0.1);
        self.last = now;
        // (the view's hour when the View menu lets it run: a minute of the map's day a
        // second at 1x, as many times that as the testing speed chosen)
        if self.ui.time_flows {
            if let Some(h) = &mut self.ui.daytime {
                *h = crate::render::daylight::hour_after_at(*h, dt as f32, self.ui.time_speed);
            }
        }
        if let Some(a) = &mut self.assets {
            a.poll();
        }
        self.lib.poll();
        // (what a press on the selection does: OMSI 2's and Blender's key sets move it with G
        // alone, so a press there only picks, as it does in those editors)
        self.ed.press_drags = Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls) == Preset::Mapper;
        self.collab.tick(&mut self.ed, self.roots.as_ref());
        if let Some(doc) = self.collab.take_joined() {
            self.after_open(doc);
            self.collab.joined_open(&mut self.ed);
        }
        // (what a running openOMSI writes into the content folder is not the catalogue's news)
        let game_runs = self.drive.is_running();
        if !self.prefs.content_watch_off && self.hot.as_ref().map(|h| h.poll()).unwrap_or(false) && !game_runs {
            log::info!("content files changed on disk: reading them again");
            self.reload_content();
            self.ed.toast(tr("Files changed on disk: the catalogue and models are updated", "Файлы на диске изменились: каталог и модели обновлены"));
        }
        // (the switches on offer, once the library is read)
        // (once per library: a library with no switch in it is not looked through every frame)
        if !self.lib.scanning && self.switches_for != self.lib.assets.len() {
            self.switches_for = self.lib.assets.len();
            self.ed.switch_catalogue = crate::switches::catalogue(&self.lib);
        }
        self.poll_textures();
        // camera
        // (looking round: all the mouse moved since the last frame, turned at once)
        if self.mouse.look_raw {
            let (dx, dy) = std::mem::take(&mut self.mouse.look_acc);
            if dx != 0.0 || dy != 0.0 {
                self.cam.look_pixels((dx.clamp(-400.0, 400.0) * 0.8) as f32, (dy.clamp(-400.0, 400.0) * 0.8) as f32);
                self.mouse.right_moved += (dx.abs() + dy.abs()) as f32;
            }
        }
        let fwd = (self.keys.w as i32 - self.keys.s as i32) as f64;
        let side = (self.keys.d as i32 - self.keys.a as i32) as f64;
        let turn = (self.keys.e as i32 - self.keys.q as i32) as f64;
        let ar = self.keys.arrows;
        let (afwd, aside) = ((ar[0] as i32 - ar[2] as i32) as f64, (ar[3] as i32 - ar[1] as i32) as f64);
        let typing = self.gfx.as_ref().map(|g| g.egui_ctx.egui_wants_keyboard_input()).unwrap_or(false);
        // (Alt + arrows move the selection, not the camera)
        let keys_on = !typing && !self.keys.ctrl && !(self.keys.alt && self.ed.selected.is_some() && ar.iter().any(|a| *a));
        if keys_on && self.ui.view_2d {
            // (the plan view: the keys always move over the map, nothing turns)
            let (m_fwd, m_side) = ((fwd + afwd).clamp(-1.0, 1.0), (side + aside).clamp(-1.0, 1.0));
            if m_fwd != 0.0 || m_side != 0.0 {
                self.cam.drive(m_fwd, m_side, 0.0, self.keys.shift, dt);
            }
        } else if keys_on && (self.fly_style() || self.mouse.right) {
            // W A S D / Q E fly only while the right button is held (Q down, E up); the arrows move
            if self.mouse.right && (fwd != 0.0 || side != 0.0 || turn != 0.0) {
                self.keys.fly_held += dt;
                self.cam.fly(fwd, side, turn, self.keys.shift, dt, self.keys.fly_held);
            } else {
                self.keys.fly_held = 0.0;
            }
            if afwd != 0.0 || aside != 0.0 {
                self.cam.fly(afwd, aside, 0.0, self.keys.shift, dt, 0.0);
            }
        } else if keys_on && (fwd != 0.0 || side != 0.0 || turn != 0.0 || afwd != 0.0 || aside != 0.0) {
            // (map style: over the map, Q E turn)
            self.cam.drive((fwd + afwd).clamp(-1.0, 1.0), (side + aside).clamp(-1.0, 1.0), turn, self.keys.shift, dt);
        }
        if let Some(doc) = &self.ed.doc {
            let h = doc.ground(self.cam.wanted_eye().truncate());
            self.cam.keep_above(h);
        }
        if crate::render::profile::orbit() {
            self.cam.yaw += dt * 12.0;
        }
        // the plan view: straight down, north up, whatever the mouse did to the tilt and the turn;
        // leaving it brings the tilt back
        self.cam.plan = self.ui.view_2d;
        if self.ui.view_2d {
            if self.pre_2d.is_none() {
                self.pre_2d = Some((self.cam.pitch, self.cam.yaw));
            }
            self.cam.pitch = 89.5;
            self.cam.yaw = (self.cam.yaw / 360.0).round() * 360.0;
        } else if let Some((p, y)) = self.pre_2d.take() {
            self.cam.pitch = p;
            self.cam.yaw = y;
        }
        let cam_moving = self.cam.is_moving();
        self.cam.update(dt);
        // the Roads tool starts with an ordinary two-lane road, so the first click builds
        if self.ed.tool == Tool::Roads && self.ed.road_type.is_none() && !self.lib.scanning {
            let roads: Vec<&crate::library::Asset> = self.lib.assets.iter().filter(|a| a.category == crate::library::Category::Roads).collect();
            let pick = roads.iter().find(|a| a.rel.to_lowercase().contains("2spur") && a.lanes.1 > 0).or_else(|| roads.first());
            self.ed.road_type = pick.map(|a| a.rel.clone());
        }
        // the toolbox's pictures, drawn with the models' sizes
        if let Some(a) = self.assets.as_mut() {
            self.ui.groups.frame(a, &self.lib);
        }
        // the editor
        let t_ed = Instant::now();
        // (while the crossing editor has a crossing open the map is held: nothing on it answers
        // the pointer, and the crossing's own paths are what is picked. With none open yet, a
        // crossing is picked on the map as anything is)
        self.ed.crossing_hold = self.crossing_holds();
        // (gathered in the window below, from this same distance, then placed on the map)
        self.ed.note_view_distance(self.cam.distance);
        self.ed.crossing_nearby.clear();
        let place = self.crossing_place();
        self.ed.crossing_world = if self.crossing.open { place } else { None };
        self.ed.cursor_in_view = !self.mouse.over_ui || self.pinned_cursor.is_some();
        self.ed.set_gizmo_view(&self.cam, self.view.width(), self.view.height(), self.mouse.pos.0 - self.view.min.x, self.mouse.pos.1 - self.view.min.y);
        if let Some(p) = self.pinned_cursor {
            self.ed.cursor = Some(p);
        }
        if self.ed.doc.is_some() && (self.mouse.moved || cam_moving || self.ed.hover_ground_only || self.mouse.left || self.assets.as_ref().map(|a| a.pending > 0).unwrap_or(false)) {
            if let (Some((o, d)), Some(assets)) = (self.view_ray(), self.assets.as_mut()) {
                if !self.mouse.over_ui {
                    self.ed.hover_ground_only = cam_moving;
                    let t_hover = Instant::now();
                    self.ed.hover_ray(assets, &self.lib, o, d);
                    let ms = t_hover.elapsed().as_secs_f32() * 1000.0;
                    if ms > 200.0 {
                        log::warn!("cursor pick took {ms:.0} ms (camera moving: {cam_moving})");
                    }
                }
            }
            self.mouse.moved = false;
        }
        // (a turn taken hold of by R: the selection turns round its middle as the pointer goes
        // round it)
        if self.ed.rot_dragging() {
            self.ed.rot_follow(self.mouse.pos, self.keys.shift);
        }
        // (a grab: the selection follows the pointer, from where it was taken)
        if self.ed.grab.is_some() {
            if let Some(at) = self.ed.cursor {
                // (the pieces a grab carries: a whole chain can be many, and what each frame
                // of it costs is what a big map answers slowly with)
                let t = Instant::now();
                crate::logging::busy("the grab: the selection following the pointer");
                self.ed.grab_follow_with(self.assets.as_mut(), at, self.mouse.pos);
                crate::logging::busy("");
                let ms = t.elapsed().as_millis();
                if ms > 50 {
                    log::warn!("the grab took {ms} ms");
                }
            }
        }
        if let (Some((pieces, at)), Some(assets), Some(roots)) = (self.ed.lane_detach_request.take(), self.assets.as_mut(), &self.roots) {
            self.ed.set_selection(pieces.into_iter().map(|(k, id)| Sel::Spline(k, id)).collect());
            self.ed.detach_lanes(assets, roots);
            self.ed.pick_ai_path_near(assets, at);
        }
        // (an edit that kept every tile lets go of the copies it did not need at once, not with
        // the next edit: on a city that is a copy of the whole map held meanwhile)
        if let Some(doc) = self.ed.doc.as_ref() {
            self.ed.history.settle(doc);
        }
        if let Some(assets) = self.assets.as_mut() {
            self.ed.tick(assets, dt, self.mouse.left && !self.mouse.over_ui);
            if let Some(roots) = &self.roots {
                self.ed.apply_scales(roots);
            }
        }
        self.mesh_frame();
        self.shape_frame();

        let Some(mut g) = self.gfx.take() else { return };
        g.renderer.profile.add("editor", crate::render::profile::ms(t_ed));
        let t_ui = Instant::now();
        // the interface
        let mut raw = g.egui_state.take_egui_input(&g.window);
        // OPENMAPPER_CLICK=x,y[;x,y…]: a click at each of those window points, ten frames
        // apart from the 40th (a menu opened for a picture with no one at the screen)
        if let Ok(v) = std::env::var("OPENMAPPER_CLICK") {
            let n = self.frames.wrapping_sub(40);
            let at = v.split(';').nth((n / 10) as usize).and_then(|p| p.split_once(',')).and_then(|(x, y)| Some(egui::pos2(x.trim().parse().ok()?, y.trim().parse().ok()?)));
            if let (true, Some(pos)) = (self.frames >= 40, at) {
                // (moved there first, pressed and let go on later frames, as a hand does)
                match n % 10 {
                    0 => raw.events.push(egui::Event::PointerMoved(pos)),
                    2 | 4 => raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: n % 10 == 2, modifiers: Default::default() }),
                    _ => {}
                }
            }
        }
        let mut actions: Vec<Action> = Vec::new();
        let mut wanted_thumbs: Vec<(String, bool)> = Vec::new();
        let mut wanted_swatches: Vec<String> = Vec::new();
        let loading = self.assets.as_ref().map(|a| a.pending).unwrap_or(0);
        let mut view: Option<(egui::Rect, bool)> = None;
        let gpu_name = g.gpu.adapter_name.clone();
        let mut recover_answer = None;
        let mut sync_answer = None;
        let mut restart_now = false;
        // (the selected object's PBR state for its properties: looked up when it changes)
        let sel_file = match (self.ed.selected, &self.ed.doc) {
            (Some(Sel::Object(k, id)), Some(doc)) => crate::selection::any_object(doc, k, id).map(|o| (o.file.clone(), false)),
            (Some(Sel::Spline(k, id)), Some(doc)) => doc.spline(k, id).map(|s| (s.file.clone(), true)),
            (Some(Sel::Attached(k, id)), Some(doc)) => doc.attachment(k, id).map(|a| (a.file.clone(), false)),
            _ => None,
        };
        if let (Some((f, spline)), Some(a), Some(r)) = (sel_file, self.assets.as_mut(), &self.roots) {
            if self.ui.pbr_made.as_ref().map(|(rel, _)| rel != &f).unwrap_or(true) {
                let textures = if spline { spline_textures(a, &f) } else { object_textures(a, &f) };
                // (not loaded yet: asked again next frame)
                if !textures.is_empty() {
                    let made = textures.iter().any(|t| crate::ui_pbr::is_made(t, r));
                    self.ui.pbr_made = Some((f.clone(), made));
                }
                // (the model's size and textures for the properties)
                self.ui.obj_info = if spline { None } else { a.object(&f) }.map(|m| crate::ui::ObjInfo {
                    file: f.clone(),
                    size: (m.hi - m.lo).to_array(),
                    triangles: m.parts.iter().map(|p| p.mesh.indices.len() / 3).sum(),
                    textures: textures.iter().map(|t| (t.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), crate::ui_pbr::is_made(t, r) || !omsi_texture::pbr::find(t).is_empty())).collect(),
                    pieces: m
                        .parts
                        .iter()
                        .map(|p| crate::ui::PieceInfo {
                            triangles: p.mesh.indices.len() / 3,
                            materials: {
                                let mut seen: HashMap<String, i32> = HashMap::new();
                                p.materials
                                    .iter()
                                    .map(|mat| {
                                        let name = mat.texture.as_ref().and_then(|t| t.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                        let n = seen.entry(name.to_lowercase()).or_insert(-1);
                                        *n += 1;
                                        (name, *n, match mat.alpha {
                                            crate::assets::Alpha::Opaque => 0,
                                            crate::assets::Alpha::Test => 1,
                                            crate::assets::Alpha::Blend => 2,
                                        })
                                    })
                                    .collect()
                            },
                        })
                        .collect(),
                    labels: m.labels.clone(),
                    paths: m.paths.len(),
                    attach_points: m.attachments.len(),
                    lights: m.light_names(),
                    light_head: m.light_head,
                });
            }
        }
        // (the program of the crossing the selection takes its light from: one head, or several
        // that all take it from the same crossing)
        self.ui.parent_lights = match (&self.ed.doc, self.assets.as_mut()) {
            (Some(doc), Some(a)) => crate::ui_edit::shared_signal_heads(&self.ed, &self.lib)
                .map(|(p, _)| p)
                .or_else(|| match self.ed.selected {
                    Some(Sel::Object(k, id) | Sel::Attached(k, id)) => crate::selection::state_holder(doc, k, id).and_then(|(_, p, _)| p),
                    _ => None,
                })
                .and_then(|p| crate::selection::file_by_id(doc, p))
                .and_then(|f| a.object(&f).map(|m| (f, m.light_names()))),
            _ => None,
        };
        // (the overview map stays out of the map's picture)
        let minimap_open = self.ui.minimap.open;
        if self.snapshot || self.ui.groups.wants_view() {
            self.ui.minimap.open = false;
        }
        let mut guide: Vec<crate::ui_guide::Go> = Vec::new();
        self.geo.fill_bridge(&mut self.ui.geo, &self.ed);
        self.ui.minimap.imagery = self.geo.minimap_tiles();
        g.renderer.profile.add("ui.before", crate::render::profile::ms(t_ui));
        crate::controls::show_keys(&Keymap::of(&self.prefs.keys, Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls)));
        let full = g.egui_ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            crate::theme::sync(&ctx);
            if self.ed.doc.is_none() {
                ui::welcome(ui, &mut self.ui, &self.prefs, self.roots.as_ref().map(|r| r.omsi.as_path()), &mut actions);
            } else {
                let can_undo = self.ed.history.can_undo();
                let can_redo = self.ed.history.can_redo();
                let cursor = self.ed.cursor;
                view = Some(ui::editor(
                    ui,
                    &mut self.ui,
                    ui::EditorUi {
                        ed: &mut self.ed,
                        lib: &self.lib,
                        thumbs: &g.renderer.thumbs,
                        wanted: &mut wanted_thumbs,
                        swatches: &self.swatches,
                        wanted_swatches: &mut wanted_swatches,
                        can_undo,
                        can_redo,
                        game_found: self.game.is_some(),
                        texture_files: &self.texture_files,
                        prefs: &self.prefs,
                        status: ui::Status { cursor, loading, gpu: gpu_name.clone(), cam: Some(crate::ui_minimap::CamView { yaw: self.cam.yaw, distance: self.cam.distance, eye: self.cam.wanted_eye().truncate() }) },
                    },
                    &mut actions,
                ));
            }
            // (the pictures taken of the view are clean of them)
            if !self.snapshot {
                crate::ui_edit::paint_names(&ctx, &self.ed, &self.lib, &self.cam, self.view);
                if let (Some(sel), Some(doc), Some(a)) = (self.ed.path_numbers.filter(|s| self.ed.selected == Some(*s)), self.ed.doc.as_ref(), self.assets.as_mut()) {
                    crate::ui_edit::paint_path_numbers(&ctx, &crate::lanes::of_one(doc, a, sel), &self.cam, self.view);
                }
            }
            crate::ui_edit::paint_box(&ctx, &self.ed);
            crate::ui_edit::paint_ruler(&ctx, &self.ed, &self.cam, self.view);
            crate::ruler_area::paint(&ctx, &self.ed, &self.cam, self.view);
            crate::ui_edit::paint_cut(&ctx, &self.ed, &self.cam, self.view);
            crate::ui_vcs::paint(&ctx, &self.ui.vcs, &self.ed, &self.cam, self.view);
            crate::collab::presence::paint(&ctx, &self.collab, &self.ed, &self.cam, self.view);
            crate::ui_menu::show(&ctx, &mut self.ui.view_menu, &mut crate::ctx_menu::Run { ed: &mut self.ed, lib: &self.lib, assets: self.assets.as_mut(), cam: Some(&mut self.cam), actions: &mut actions, clipboard: None }, &self.ui.recent_assets);
            crate::ui_edit::road_entry(&ctx, &mut self.ed, self.view, &mut actions);
            if self.ed.doc.is_some() {
                if let Some(doc) = self.ed.doc.as_ref() {
                    if let Some(req) = self.drive.window(&ctx, doc, self.roots.as_ref(), &mut self.prefs.drive) {
                        actions.push(Action::DriveStart(req));
                    }
                }
                self.tt.window(&ctx, &mut self.ed, self.roots.as_ref(), &mut actions);
                self.traffic.window(&ctx, &mut self.ed, self.roots.as_ref());
                self.pbr.window(&ctx, self.roots.as_ref(), &mut actions);
                self.road_types.window(&ctx, &mut self.ed, &self.lib, self.roots.as_ref(), &mut actions);
                self.cj.window(&ctx, &mut self.ed, &self.lib, self.roots.as_ref(), self.assets.as_mut(), self.cam.target.truncate(), &mut actions);
                self.crossing.window(&ctx, &mut self.ed, &self.lib, self.roots.as_ref(), self.assets.as_mut(), &mut actions);
                self.sync_crossing_nearby();
                let folder = self.map_folder();
                self.scripts.window(&ctx, &mut self.ed, self.roots.as_ref(), &folder, &mut actions);
                self.map_settings.window(&ctx, &mut self.ed, self.roots.as_ref());
                self.calendar.window(&ctx, &mut self.ed);
                self.chrono.window(&ctx, &mut self.ed, &self.lib, self.roots.as_ref(), &mut actions);
                self.signals.window(&ctx, &mut self.ed, &self.lib, self.roots.as_ref(), &mut actions);
                self.trolley.window(&ctx, &mut self.ed, &self.lib, self.roots.as_ref(), self.assets.as_mut(), &mut actions);
                self.geo.window(&ctx, &mut self.ed, &mut self.prefs);
                self.ui.views.follow(self.ed.doc.as_ref().map(|d| d.dir.as_path()));
                self.ui.views.window(&ctx, &mut self.cam);
                self.osm.window(&ctx, &mut self.ed, &self.lib, self.geo.georef());
                self.trace.window(&ctx, &mut self.ed, &self.lib, self.geo.georef());
                // (within 12 m of a side with no tile beyond, or 2 m of a road's dead end: the
                // game samples a lane's last point on the very edge of its road)
                let at_edge = |p: DVec2| {
                    let Some(d) = self.ed.doc.as_ref() else { return false };
                    [DVec2::X, -DVec2::X, DVec2::Y, -DVec2::Y].iter().any(|v| !d.tiles.contains_key(&crate::doc::tile_of(p + *v * 12.0)))
                        || d.tiles.iter().any(|(k, t)| {
                            t.tile.splines.iter().filter(|s| !s.deleted && (s.prev_id == 0 || s.next_id == 0)).any(|s| {
                                let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(*k));
                                (s.prev_id == 0 && (c.point_at(0.0).truncate() - p).length() < 2.0) || (s.next_id == 0 && (c.end_point().truncate() - p).length() < 2.0)
                            })
                        })
                };
                if self.gamecheck.window(&ctx, &at_edge) {
                    actions.push(Action::GameCheck);
                }
                if let Some(p) = self.gamecheck.look.take() {
                    actions.push(Action::LookAt(p));
                }
                if let Some(p) = self.ed.look_request.take() {
                    actions.push(Action::LookAt(p));
                }
                if let Some(p) = self.geo.look.take() {
                    actions.push(Action::LookAt(p));
                }
                guide = self.guide.window(&ctx, &self.ed, &self.lib, &self.prefs, self.game.is_some(), self.ui.check.errors_left() == Some(0));
            }
            let selected_spline_rel = match self.ed.selected {
                Some(crate::doc::Sel::Spline(k, id)) => self.ed.doc.as_ref().and_then(|d| d.spline(k, id)).map(|s| s.file.clone()),
                _ => None,
            };
            self.spline_ed.window(&ctx, self.roots.as_ref(), selected_spline_rel.as_deref(), &mut actions);
            crate::ui_uv::window(&ctx, &mut self.ui.uv, &mut self.ui.uv_open, &mut self.ed, self.roots.as_ref());
            crate::ui_collab::window(&ctx, &mut self.collab, &mut self.ed);
            self.importer.window(&ctx, self.roots.as_ref());
            crate::ui_newmap::dialog(&ctx, &mut self.ui.new_map, self.roots.as_ref(), &self.texture_files, &self.swatches, &mut wanted_swatches, &mut actions);
            ui::confirm_unsaved(&ctx, &mut self.ui, &mut actions);
            if let Some(m) = &self.recover {
                recover_answer = crate::doc::autosave::offer(&ctx, m);
            }
            sync_answer = crate::ui_sync::window(&ctx, &self.sync);
            let unsaved = self.ed.doc.as_ref().map(|d| d.is_dirty()).unwrap_or(false) || self.crossing.unsaved();
            restart_now = self.updater.frame(&ctx, &mut self.prefs, unsaved) && self.recover.is_none();
        });
        match view {
            Some((rect, hovered)) => {
                self.view = rect;
                // (a preset dragged out of the toolbox: the view follows the pointer under it)
                self.mouse.over_ui = !hovered || (g.egui_ctx.egui_is_using_pointer() && !self.ui.groups.dragging());
            }
            None => {
                self.view = egui::Rect::NOTHING;
                self.mouse.over_ui = true;
            }
        }
        self.geo.take_bridge(&mut self.ui.geo, &mut self.ed, &self.prefs);
        // a GPS track built into a road: its runs over the map's tiles, as a street of the type chosen
        if let (Some((pts, rt)), Some(assets), Some(doc)) = (self.trace.build.take(), self.assets.as_mut(), self.ed.doc.as_ref()) {
            let mut runs: Vec<Vec<DVec2>> = vec![Vec::new()];
            for p in pts {
                if doc.tiles.contains_key(&crate::doc::tile_of(p)) {
                    runs.last_mut().unwrap().push(p);
                } else if !runs.last().unwrap().is_empty() {
                    runs.push(Vec::new());
                }
            }
            let roads: Vec<crate::osm::Road> = runs.into_iter().filter(|r| r.len() >= 2).map(|r| crate::osm::Road { class: crate::osm::Class::Street, oneway: false, points: crate::osm::simplify(&r) }).collect();
            if roads.is_empty() {
                self.ed.error(tr("The track does not run over the map's tiles", "Трек не проходит по тайлам карты"));
            } else {
                let mark = self.ed.history.mark();
                let (n, j) = self.ed.build_osm(assets, &roads, &[(crate::osm::Class::Street, rt)], None);
                self.ed.history.merge_since(mark, tr("Road along a GPS track", "Дорога по GPS-треку"));
                self.ed.toast(format!("{} {n} · {} {j}", tr("Roads built:", "Дорог построено:"), tr("junctions:", "перекрёстков:")));
            }
        }
        if let (Some(b), Some(assets)) = (self.osm.build.take(), self.assets.as_mut()) {
            let mark = self.ed.history.mark();
            let (roads, junctions) = self.ed.build_osm(assets, &b.roads, &b.types, b.oneway_type.as_deref());
            if let (Some((areas, islands, depth)), Some(doc)) = (&b.water, self.ed.doc.as_mut()) {
                crate::osm_water::apply(doc, &mut self.ed.history, areas, islands, *depth);
            }
            let stops = b.stop_type.map(|t| self.ed.place_osm_stops(assets, &b.stops, &t)).unwrap_or(0);
            let mut text = format!("{} {roads} · {} {junctions} · {} {stops}", tr("Roads built:", "Дорог построено:"), tr("junctions:", "перекрёстков:"), tr("stops:", "остановок:"));
            if let (false, Some(doc), Some(roots)) = (b.lines.is_empty(), self.ed.doc.as_mut(), &self.roots) {
                let before = crate::history::Snapshot { timetable: Some(doc.timetable.clone()), traffic: Some(doc.traffic.clone()), ..Default::default() };
                let added = crate::osm_lines::add(doc, vec![roots.content.clone(), roots.omsi.clone()], &b.lines);
                if added.trips > 0 {
                    self.ed.history.push_snapshot(tr("Lines from OpenStreetMap", "Линии из OpenStreetMap"), before);
                }
                text += &format!(" · {} {} · {} {}/{}", tr("lines:", "линий:"), added.lines, tr("trips found their way:", "рейсов с путём:"), added.routed, added.trips);
            }
            if !b.buildings.is_empty() {
                let n = self.ed.place_osm_buildings(assets, &b.buildings, &b.pool);
                text += &format!(" · {} {n}/{}", tr("buildings:", "зданий:"), b.buildings.len());
            }
            if !b.trees.is_empty() {
                let n = self.ed.plant_osm(&b.trees, &b.mix);
                text += &format!(" · {} {n}", tr("trees:", "деревьев:"));
            }
            // a start point where there is none, so the town can be driven at once
            if let (Some(doc), Some(roots)) = (self.ed.doc.as_mut(), &self.roots) {
                if doc.global.entry_points.is_empty() && roads > 0 {
                    if let Some((at, heading)) = crate::sample::start_spot(doc, roots) {
                        let k = crate::doc::tile_of(at);
                        self.ed.history.begin(tr("Start point", "Точка старта"));
                        self.ed.history.touch_tile(doc, k);
                        self.ed.history.touch_global(doc);
                        crate::sample::add_start(doc, at, heading, tr("Start", "Старт"));
                        self.ed.history.commit();
                        text += &format!(" · {}", tr("a start point", "точка старта"));
                    }
                }
            }
            // (all of it one step: undone at once)
            self.ed.history.merge_since(mark, tr("From OpenStreetMap", "Из OpenStreetMap"));
            log::info!("osm: {text}");
            self.ed.toast(text);
        }
        g.egui_state.handle_platform_output(&g.window, full.platform_output.clone());
        self.load_swatches(&g.egui_ctx, wanted_swatches);

        // the interface's textures go up whether or not this frame is drawn (a font atlas
        // lost with a skipped frame is never sent again)
        for (id, delta) in &full.textures_delta.set {
            g.egui_renderer.update_texture(&g.gpu.device, &g.gpu.queue, *id, delta);
        }
        let snap = self.ed.snap_settings();
        if snap != self.prefs.snap {
            self.prefs.snap = snap;
            self.prefs.save();
        }
        let plant = self.ed.plant_settings(&self.prefs.plant);
        if plant != self.prefs.plant {
            self.prefs.plant = plant;
            self.prefs.save();
        }
        g.renderer.profile.add("ui", crate::render::profile::ms(t_ui));
        let t_acquire = Instant::now();
        // draw
        let frame = match g.gpu.surface.as_ref().expect("the window's surface").get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let s = g.window.inner_size();
                g.gpu.resize(s.width, s.height);
                None
            }
            _ => None,
        };
        g.renderer.profile.add("acquire", crate::render::profile::ms(t_acquire));
        if let Some(frame) = frame {
            let view = frame.texture.create_view(&Default::default());
            let scene_view = frame.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(g.gpu.scene_format), ..Default::default() });
            let mut enc = g.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
            // (the lamps' programs run on the editor's own seconds, so the testing speed
            // shortens their cycle too: the phase still follows the program's own time)
            g.renderer.time = crate::render::daylight::seconds_after(g.renderer.time, dt as f32, self.ui.time_speed);
            if let (Some(doc), Some(assets)) = (&self.ed.doc, self.assets.as_mut()) {
                let t_x = Instant::now();
                let mut extras = self.ed.extras(&self.cam, assets);
                self.tt.overlay(&self.ed, &self.cam, &mut extras);
                self.cj.overlay(&self.cam, &mut extras);
                g.renderer.profile.add("extras", crate::render::profile::ms(t_x));
                let t_geo = Instant::now();
                self.geo.feed(&mut g.renderer.imagery, &g.gpu, &self.ed, super::camera_on_map(&self.cam));
                g.renderer.profile.add("geo.feed", crate::render::profile::ms(t_geo));
                g.renderer.daytime = self.ui.daytime.map(|h| crate::render::daylight::at_map(h, &doc.traffic.timezone));
                if let Some((set, stamp)) = stream_window(doc, self.prefs.tile_streaming == Some(true), stream_count(self.prefs.stream_tiles), &mut self.stream_at, &self.cam, self.stream_set.as_ref().map(|s| s.1)) {
                    g.renderer.set_live(set.clone());
                    self.stream_set = Some((set, stamp));
                }
                g.renderer.sync(&g.gpu, doc, assets, &extras, &self.cam);
                let ppp = full.pixels_per_point;
                let (w, h) = (g.gpu.config.width as f32, g.gpu.config.height as f32);
                let v = self.view;
                let x0 = (v.min.x * ppp).clamp(0.0, w - 1.0);
                let y0 = (v.min.y * ppp).clamp(0.0, h - 1.0);
                let vp = [x0, y0, (v.width() * ppp).min(w - x0).max(1.0), (v.height() * ppp).min(h - y0).max(1.0)];
                g.renderer.draw(&g.gpu, &mut enc, &scene_view, &self.cam, &extras, vp);
                if crate::render::profile::gpu() {
                    g.renderer.time_gpu(&g.gpu, &self.cam, &extras, vp);
                }
            } else {
                // the start screen: a calm backdrop
                let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.035, g: 0.04, b: 0.05, a: 1.0 }), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            if let Some(assets) = self.assets.as_mut() {
                wanted_thumbs.dedup();
                g.renderer.render_thumbs(&g.gpu, &mut g.egui_renderer, assets, &wanted_thumbs, 4);
            }
            // the interface over it
            let ppp = full.pixels_per_point;
            let t_tess = Instant::now();
            let prims = g.egui_ctx.tessellate(full.shapes, ppp);
            g.renderer.profile.add("egui tessellate", crate::render::profile::ms(t_tess));
            let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [g.gpu.config.width, g.gpu.config.height], pixels_per_point: ppp };
            let t_up = Instant::now();
            let extra = g.egui_renderer.update_buffers(&g.gpu.device, &g.gpu.queue, &mut enc, &prims, &sd);
            g.renderer.profile.add("egui buffers", crate::render::profile::ms(t_up));
            {
                let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let mut pass = pass.forget_lifetime();
                g.egui_renderer.render(&mut pass, &prims, &sd);
            }
            let t_submit = Instant::now();
            g.gpu.queue.submit(extra.into_iter().chain([enc.finish()]));
            // (freed only after the frame that may still draw them is submitted: a texture
            // dropped by the interface in a frame it was drawn in is destroyed, and a draw
            // of a destroyed texture is a fatal wgpu validation error)
            for id in &full.textures_delta.free {
                g.egui_renderer.free_texture(id);
            }
            g.renderer.profile.add("submit", crate::render::profile::ms(t_submit));

            g.renderer.profile.add("frame cpu", crate::render::profile::ms(now));
            g.renderer.profile.add("frame interval", dt as f32 * 1000.0);
            g.renderer.profile.end_frame();
            self.frames += 1;
            crate::logging::beat();
            // (the start is behind: a wait now is not "first frames")
            if self.frames == 3 {
                crate::logging::busy("");
            }
            // OPENMAPPER_SAVE=1: what the checks above did saved at the third frame (a larger
            // number: at that frame, after what is built a few frames in)
            let save_at = std::env::var("OPENMAPPER_SAVE").ok().map(|v| v.parse::<u64>().ok().filter(|n| *n > 1).unwrap_or(3));
            if save_at == Some(self.frames as u64) {
                self.save();
            }
            // OPENMAPPER_PRESS=G:Y:2:Enter: those keys pressed one a frame, from
            // OPENMAPPER_PRESS_AT (the frame, 30 unless given), what it came to logged: the
            // keys checked with no one at the screen
            if let Ok(s) = std::env::var("OPENMAPPER_PRESS") {
                let at = std::env::var("OPENMAPPER_PRESS_AT").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(30);
                let n = self.frames.wrapping_sub(at);
                if self.frames >= at && n % 2 == 0 {
                    if let Some(code) = s.split(':').filter(|x| !x.is_empty()).nth((n / 2) as usize).map(|x| if x.eq_ignore_ascii_case("Escape") || x.eq_ignore_ascii_case("Esc") { Some(KeyCode::Escape) } else { crate::controls::code_of(x) }).unwrap_or(None) {
                        let t = std::time::Instant::now();
                        let key = Key::Named(NamedKey::Space);
                        self.key(Some(code), &key, true, el);
                        self.key(Some(code), &key, false, el);
                        let ms = t.elapsed().as_millis();
                        let grab = self.ed.grab.as_ref().map(|g| (g.axis_name(), g.delta.to_array()));
                        let sel = self.ed.doc.as_ref().and_then(|d| crate::selection::origin_of(d, self.ed.selected?)).map(|o| o.pos.to_array());
                        log::info!("press {} in {ms} ms: grab {grab:?}, the selection at {sel:?}, readout {:?}", crate::controls::code_name(code), self.ed.drag_readout());
                    }
                }
            }
            // OPENMAPPER_DRAG=dx,dy: with a grab going, the pointer walked that many points a
            // frame and the cursor with it (a drag with no one at the screen: what a grab of
            // a big selection costs is seen in the frame times it logs)
            if let Ok(d) = std::env::var("OPENMAPPER_DRAG").map(|c| c.split(',').filter_map(|x| x.trim().parse::<f32>().ok()).collect::<Vec<_>>()).map_err(|_| ()).and_then(|v| if v.len() == 2 { Ok(v) } else { Err(()) }) {
                if self.ed.grab.is_some() {
                    self.mouse.pos.0 += d[0];
                    self.mouse.pos.1 += d[1];
                    self.mouse.moved = true;
                    // (no pointer of a person here: the cursor is walked over the map by the
                    // few centimetres a frame the points stand for)
                    if let Some(c) = self.ed.cursor {
                        self.ed.cursor = Some(c + DVec3::new(d[0] as f64 * 0.02, d[1] as f64 * 0.02, 0.0));
                    }
                }
            }
            // OPENMAPPER_SELECT_ALL=o|s|*: every object (o), every road (s) or both selected at
            // the second frame (a check of a move of a whole map, with no one at the screen)
            if self.frames == 2 {
                if let Ok(what) = std::env::var("OPENMAPPER_SELECT_ALL") {
                    if let Some(doc) = self.ed.doc.as_ref() {
                        let mut v = Vec::new();
                        for (k, t) in &doc.tiles {
                            if what.contains('o') || what == "*" {
                                v.extend(t.tile.objects.iter().map(|o| Sel::Object(*k, o.id)));
                            }
                            if what.contains('s') || what == "*" {
                                v.extend(t.tile.splines.iter().map(|s| Sel::Spline(*k, s.id)));
                            }
                        }
                        log::info!("select all: {} things", v.len());
                        self.ed.set_selection(v);
                    }
                }
            }
            if self.frames == 3 {
                if let Ok(d) = std::env::var("OPENMAPPER_DEMO") {
                    if d == "T" {
                        self.demo_t();
                    } else if d.starts_with("SAMPLE:") {
                        // OPENMAPPER_DEMO=SAMPLE:<name>: a new map with the sample, saved
                        let name = d.trim_start_matches("SAMPLE:").to_string();
                        while self.lib.scanning {
                            self.lib.poll();
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        self.new_map(&name, &name, 3, &crate::ui_newmap::NewMapOptions { left_hand: std::env::var_os("OPENMAPPER_LHT").is_some(), seasons: crate::ui_newmap::Seasons::Summer, ..Default::default() });
                        self.sample();
                        // OPENMAPPER_POCKET=<dx>,<dy>[,<pocket width>]: a bus pocket pressed that far from
                        // the map's middle (a bay of 3 m or the width)
                        if let Ok(p) = std::env::var("OPENMAPPER_POCKET") {
                            self.demo_pocket(&p);
                        }
                        self.save();
                    } else if d == "RING" {
                        self.demo_ring();
                    } else if d == "JOIN" {
                        self.demo_join();
                    } else {
                        self.demo(&d);
                        // OPENMAPPER_TIMETABLE with the demo: stops and a line on its roads
                        if std::env::var_os("OPENMAPPER_TIMETABLE").is_some() {
                            self.tt.demo(&mut self.ed, self.roots.as_ref());
                            self.save();
                        }
                    }
                }
            }
            if self.frames == 4 && std::env::var_os("OPENMAPPER_NOGUIDE").is_some() {
                self.guide.open = false;
            }
            if self.snapshot {
                self.snapshot = false;
                self.ui.minimap.open = minimap_open;
                let ppp = full.pixels_per_point;
                let v = self.view;
                let crop = [(v.min.x * ppp) as u32, (v.min.y * ppp) as u32, (v.width() * ppp) as u32, (v.height() * ppp) as u32];
                let name = self.ed.doc.as_ref().map(|d| d.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).unwrap_or_default();
                let dir = crate::install::home().join("Pictures").join("openMapper");
                let path = dir.join(format!("{name} {}.png", crate::doc::safe::stamp()));
                let done = read_frame(&g.gpu, &frame.texture).and_then(|img| {
                    let (w, h) = (crop[2].min(img.width().saturating_sub(crop[0])), crop[3].min(img.height().saturating_sub(crop[1])));
                    anyhow::ensure!(w > 8 && h > 8, "the view is too small");
                    std::fs::create_dir_all(&dir)?;
                    image::DynamicImage::ImageRgba8(image::imageops::crop_imm(&img, crop[0], crop[1], w, h).to_image()).to_rgb8().save(&path)?;
                    Ok(())
                });
                match done {
                    Ok(()) => self.ed.toast(format!("{} {}", tr("Picture saved:", "Картинка сохранена:"), path.display())),
                    Err(e) => self.ed.error(format!("{}: {e}", tr("Could not save the picture", "Не удалось сохранить картинку"))),
                }
            }
            // (the preset being saved takes its picture from the view)
            if self.ui.groups.wants_view() {
                let ppp = full.pixels_per_point;
                let v = self.view;
                let img = read_frame(&g.gpu, &frame.texture).unwrap_or_default();
                self.ui.groups.take_view(img, [(v.min.x * ppp) as u32, (v.min.y * ppp) as u32, (v.width() * ppp) as u32, (v.height() * ppp) as u32]);
                self.ui.minimap.open = minimap_open;
            }
            if let Some((path, at)) = &self.shot {
                // (a running imagery load is waited for: it ends by itself)
                let ready = !self.geo.busy() && (self.frames >= *at && self.assets.as_ref().map(|a| a.pending == 0).unwrap_or(true) || self.frames >= at * 6);
                // OPENMAPPER_SNAPSHOT=1: View > Save a picture of the view taken first (checks)
                if ready && std::env::var_os("OPENMAPPER_SNAPSHOT").is_some() && !self.snapshot_done {
                    self.snapshot_done = true;
                    self.snapshot = true;
                } else if ready {
                    match save_shot(&g.gpu, &frame.texture, path) {
                        Ok(()) => log::info!("screenshot: {}", path.display()),
                        Err(e) => log::error!("screenshot: {e}"),
                    }
                    self.shot = None;
                    el.exit();
                }
            }
            g.window.pre_present_notify();
            frame.present();
        }
        let title = match &self.ed.doc {
            Some(d) => format!("{}{} - openMapper", if d.is_dirty() { "• " } else { "" }, d.display_name()),
            None => "openMapper".to_string(),
        };
        g.window.set_title(&title);
        self.gfx = Some(g);
        for go in guide {
            use crate::ui_guide::Go;
            match go {
                Go::Tool(t) => self.ed.set_tool(t),
                Go::Logic(m) => {
                    self.ed.set_tool(Tool::Logic);
                    self.ed.set_logic(m);
                }
                Go::Lines => self.tt.open = true,
                Go::Traffic => self.traffic.open = true,
                Go::Save => actions.push(Action::Save),
                Go::Check => {
                    self.ui.check.open = true;
                    self.ui.check.issues = None;
                }
                Go::Play => actions.push(Action::Play),
                Go::LookAt(p) => actions.push(Action::LookAt(p)),
                Go::Auto(on) => {
                    self.prefs.guide_off = !on;
                    self.prefs.save();
                }
            }
        }
        if restart_now {
            self.remember_view();
            crate::updater::restart();
        }
        if let Some(yes) = recover_answer {
            if let Some(meta) = self.recover.take() {
                self.recover_autosave(yes, &meta);
            }
        }
        for a in actions {
            self.do_action(a, el);
        }
        // the changes kept every few minutes (not in the middle of an edit, nor while an
        // earlier session's autosave is still offered: there is one, it would be written over)
        let editing = self.mouse.left || self.ed.history.is_open() || self.recover.is_some() || self.chrono.in_session();
        self.autosave.tick(self.ed.doc.as_ref(), self.roots.as_ref().map(|r| r.content.as_path()), editing);
        // what other programs changed in the map's files read in (not in multiplayer as a
        // guest: that map is the host's)
        let busy = editing || self.save_flight.is_some() || self.collab.is_guest() || self.shot.is_some();
        // (not at all when it is switched off: File > Reload from disk still reads the map in)
        let done = if self.prefs.map_watch_off { None } else { self.sync.tick(self.ed.doc.as_mut(), self.roots.as_ref(), busy) };
        if let Some(done) = done {
            self.read_in_again(&done);
        }
        if let Some(yes) = sync_answer {
            match self.sync.answer(self.ed.doc.as_mut(), yes) {
                crate::ui_sync::Answered::Reloaded(done) => self.read_in_again(&done),
                crate::ui_sync::Answered::Took(n) => log::info!("{n} file(s) taken from the installation's map"),
                crate::ui_sync::Answered::Failed(e) => self.ed.error(format!("{}: {e}", tr("Could not bring the changes over", "Не удалось перенести изменения"))),
                crate::ui_sync::Answered::Nothing => {}
            }
        }
    }

    /// A scripted session (`OPENMAPPER_DEMO=<map name>`): a new map with roads, objects and
    /// paint, saved; shows that every tool works without a hand on the mouse.
    pub(super) fn demo(&mut self, name: &str) {
        while self.lib.scanning {
            self.lib.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.wait_textures();
        self.new_map(name, name, 3, &Default::default());
        let Some(assets) = self.assets.as_mut() else { return };
        let road = self.lib.find("Splines\\Marcel\\str_2spur_8m_borkumer1.sli").map(|a| a.rel.clone()).or_else(|| self.lib.assets.iter().find(|a| a.category == crate::library::Category::Roads).map(|a| a.rel.clone()));
        self.ed.set_tool(Tool::Roads);
        self.ed.road_type = road;
        // a straight, then a bend, then a branch from the first road's start
        let click = |ed: &mut Editor, assets: &mut Assets, lib: &Library, x: f64, y: f64| {
            let z = ed.doc.as_ref().map(|d| d.ground(DVec2::new(x, y))).unwrap_or(0.0);
            ed.hover_point(assets, lib, DVec3::new(x, y, z));
            ed.left_press(assets, lib, false);
            ed.tick(assets, 0.0, false);
        };
        for (x, y) in [(-200.0, 20.0), (0.0, 20.0), (160.0, 120.0), (200.0, 300.0)] {
            click(&mut self.ed, assets, &self.lib, x, y);
            // (the spline type must be loaded to know the road's width)
            let _ = assets.spline(self.ed.road_type.as_deref().unwrap_or(""));
        }
        self.ed.right_click();
        // a branch that runs into the middle of the first road (it is cut there)
        while self.ed.road_type.as_deref().map(|r| assets.spline(r).is_none()).unwrap_or(false) {
            assets.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let before: usize = self.ed.doc.as_ref().map(|d| d.tiles.values().map(|t| t.tile.splines.len()).sum()).unwrap_or(0);
        click(&mut self.ed, assets, &self.lib, -100.0, -90.0);
        click(&mut self.ed, assets, &self.lib, -100.0, 18.0);
        let after: usize = self.ed.doc.as_ref().map(|d| d.tiles.values().map(|t| t.tile.splines.len()).sum()).unwrap_or(0);
        log::info!("demo: branch into the middle of a road: {before} splines before, {after} after, still drawing: {}", self.ed.road_start_active());
        self.ed.right_click();
        // a road straight across the bend (an X junction)
        click(&mut self.ed, assets, &self.lib, 80.0, -120.0);
        click(&mut self.ed, assets, &self.lib, 80.0, 200.0);
        self.ed.right_click();
        if let Some(d) = &self.ed.doc {
            let j: Vec<String> = d.tiles.values().flat_map(|t| t.tile.objects.iter()).filter(|o| o.file.contains("junction_")).map(|o| o.file.clone()).collect();
            log::info!("demo: {} junction objects: {:?}", j.len(), j);
            let n: usize = d.tiles.values().map(|t| t.tile.splines.len()).sum();
            log::info!("demo: {n} splines; messages: {:?}", self.ed.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
        }
        // terrain: a hill
        self.ed.set_tool(Tool::Terrain);
        self.ed.brush_radius = 60.0;
        self.ed.terrain_mode = crate::editor::TerrainMode::Raise;
        self.ed.hover_point(assets, &self.lib, DVec3::new(-150.0, 200.0, 0.0));
        self.ed.left_press(assets, &self.lib, false);
        for _ in 0..60 {
            self.ed.tick(assets, 0.05, true);
        }
        self.ed.tick(assets, 0.0, false);
        // objects: houses along the road
        let house = self.lib.assets.iter().find(|a| a.category == crate::library::Category::Objects && a.dir.to_lowercase().contains("build")).map(|a| a.rel.clone());
        let tree = self.lib.assets.iter().find(|a| a.category == crate::library::Category::Trees).map(|a| a.rel.clone());
        let stop = self.lib.assets.iter().find(|a| a.is_bus_stop).map(|a| a.rel.clone());
        let start = self.lib.assets.iter().find(|a| a.is_entry_point).map(|a| a.rel.clone());
        self.ed.set_tool(Tool::Objects);
        for (rel, pts) in [(house, vec![(-150.0, 45.0), (-100.0, 45.0), (-50.0, 45.0)]), (tree, vec![(-120.0, -20.0), (-90.0, -30.0), (-60.0, -15.0), (40.0, -40.0)]), (stop, vec![(-20.0, 27.0)]), (start, vec![(-180.0, 18.0)])] {
            self.ed.object_type = rel;
            for (x, y) in pts {
                click(&mut self.ed, assets, &self.lib, x, y);
            }
        }
        // paint: a second ground texture
        if let Some(t) = self.texture_files.iter().find(|t| t.to_lowercase().contains("kopfstein") || t.to_lowercase().contains("sand")).cloned() {
            let el_free = Action::AddGroundTexture(t);
            if let Action::AddGroundTexture(rel) = el_free {
                if let Some(doc) = self.ed.doc.as_mut() {
                    doc.global.ground_textures.push(omsi_map::GroundTex { texture: rel, detail_texture: "Texture\\noise_low.bmp".into(), params: [8.0, 16.0, 4.0] });
                    doc.sync_mask_slots();
                }
                self.ed.paint_layer = 1;
            }
            self.ed.set_tool(Tool::Paint);
            self.ed.brush_radius = 35.0;
            self.ed.hover_point(assets, &self.lib, DVec3::new(60.0, -80.0, 0.0));
            self.ed.left_press(assets, &self.lib, false);
            for _ in 0..30 {
                self.ed.tick(assets, 0.05, true);
            }
            self.ed.tick(assets, 0.0, false);
        }
        self.ed.set_tool(Tool::Roads);
        self.save();
        self.cam.jump_to(DVec3::new(-30.0, 80.0, 0.0), 330.0);
        self.cam.yaw = 15.0;
        self.cam.pitch = 42.0;
    }

    /// OPENMAPPER_HILL=x,y,radius,seconds: a hill raised with the terrain brush (before the
    /// roads are drawn, or after them with OPENMAPPER_HILL_AFTER).
    pub(super) fn demo_hill(&mut self) {
        let Some(assets) = self.assets.as_mut() else { return };
        if let Some(v) = std::env::var("OPENMAPPER_HILL").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 4) {
            self.ed.set_tool(Tool::Terrain);
            self.ed.brush_radius = v[2] as f32;
            self.ed.terrain_mode = crate::editor::TerrainMode::Raise;
            self.ed.hover_point(assets, &self.lib, DVec3::new(v[0], v[1], 0.0));
            self.ed.left_press(assets, &self.lib, false);
            for _ in 0..(v[3] / 0.05) as usize {
                self.ed.tick(assets, 0.05, true);
            }
            self.ed.tick(assets, 0.0, false);
        }
    }

    /// `OPENMAPPER_DEMO=T`: one short road and another one run into its middle.
    pub(super) fn demo_t(&mut self) {
        while self.lib.scanning {
            self.lib.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.new_map("T check", "T check", 1, &Default::default());
        if std::env::var_os("OPENMAPPER_HILL_AFTER").is_none() {
            self.demo_hill();
        }
        let Some(assets) = self.assets.as_mut() else { return };
        self.ed.set_tool(Tool::Roads);
        let want = std::env::var("OPENMAPPER_ROAD").unwrap_or_else(|_| "Splines\\Marcel\\str_2spur_8m_borkumer1.sli".into());
        self.ed.road_type = self.lib.find(&want).map(|a| a.rel.clone());
        while self.ed.road_type.as_deref().map(|r| assets.spline(r).is_none()).unwrap_or(false) {
            assets.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let click = |ed: &mut Editor, assets: &mut Assets, lib: &Library, x: f64, y: f64| {
            ed.hover_point(assets, lib, DVec3::new(x, y, 0.0));
            ed.left_press(assets, lib, false);
            ed.tick(assets, 0.0, false);
        };
        let main: Vec<(f64, f64)> = std::env::var("OPENMAPPER_MAIN").ok().map(|v| v.split(';').filter_map(|p| { let mut it = p.split(','); Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?)) }).collect()).unwrap_or(vec![(60.0, 150.0), (240.0, 150.0)]);
        let branch: Vec<(f64, f64)> = std::env::var("OPENMAPPER_BRANCH").ok().map(|v| v.split(';').filter_map(|p| { let mut it = p.split(','); Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?)) }).collect()).unwrap_or(vec![(150.0, 260.0), (150.0, 151.0)]);
        for (x, y) in main {
            click(&mut self.ed, assets, &self.lib, x, y);
        }
        self.ed.right_click();
        // OPENMAPPER_BRANCH_ROAD: the branch of another road type
        if let Some(b) = std::env::var("OPENMAPPER_BRANCH_ROAD").ok().and_then(|b| self.lib.find(&b).map(|a| a.rel.clone())) {
            while assets.spline(&b).is_none() && !assets.spline_failed(&b) {
                assets.poll();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            self.ed.road_type = Some(b);
            self.ed.inherit_type = false;
        }
        for (x, y) in branch {
            click(&mut self.ed, assets, &self.lib, x, y);
        }
        self.ed.right_click();
        if std::env::var_os("OPENMAPPER_HILL_AFTER").is_some() {
            self.demo_hill();
        }
        // OPENMAPPER_PATH=x,y;x,y...: an AI car path drawn with the Logic tool
        if let Ok(v) = std::env::var("OPENMAPPER_PATH") {
            let pts: Vec<(f64, f64)> = v.split(';').filter_map(|p| { let mut it = p.split(','); Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?)) }).collect();
            let Some(assets) = self.assets.as_mut() else { return };
            let file = "Splines\\Marcel\\invis_street.sli";
            while assets.spline(file).is_none() && !assets.spline_failed(file) {
                assets.poll();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            self.ed.set_tool(Tool::Logic);
            self.ed.set_logic(crate::editor::LogicMode::Paths);
            self.ed.set_path_type(file.to_string());
            for (x, y) in pts {
                self.ed.hover_point(assets, &self.lib, DVec3::new(x, y, 0.0));
                log::info!("path check: snap at ({x}, {y}): {:?}", self.ed.road_snap.map(|a| (a.pos.x, a.pos.y, a.heading)));
                self.ed.left_press(assets, &self.lib, false);
                self.ed.tick(assets, 0.0, false);
            }
            self.ed.right_click();
        }
        if let Some(d) = &self.ed.doc {
            for t in d.tiles.values() {
                for s in &t.tile.splines {
                    log::info!("T check: spline {} at ({:.1}, {:.1}) heading {:.0} length {:.1} prev {} next {}", s.id, s.pos[0], s.pos[1], s.heading, s.length, s.prev_id, s.next_id);
                }
                for o in &t.tile.objects {
                    log::info!("T check: object {}", o.file);
                }
            }
        }
        // OPENMAPPER_CAM=x,y,distance,yaw,pitch: where to look at the result
        if let Some(v) = std::env::var("OPENMAPPER_CAM").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 5) {
            self.cam.jump_to(DVec3::new(v[0], v[1], 0.0), v[2]);
            self.cam.yaw = v[3];
            self.cam.pitch = v[4];
        }
    }

    /// `OPENMAPPER_DEMO=JOIN` (with a map on the command line): a road run into the middle
    /// of one of the map's own roads.
    /// `OPENMAPPER_DEMO=RING`: a new map with two roads crossing and a roundabout laid on
    /// their crossing (checks of the roundabout, also in openOMSI).
    pub(super) fn demo_ring(&mut self) {
        while self.lib.scanning {
            self.lib.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.new_map("ring", "ring", 3, &Default::default());
        let Some(assets) = self.assets.as_mut() else { return };
        self.ed.set_tool(Tool::Roads);
        self.ed.road_type = self.lib.find("Splines\\Marcel\\str_2spur_8m_borkumer1.sli").map(|a| a.rel.clone());
        while self.ed.road_type.as_deref().map(|r| assets.spline(r).is_none()).unwrap_or(false) {
            assets.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let click = |ed: &mut Editor, assets: &mut Assets, lib: &Library, x: f64, y: f64| {
            let z = ed.doc.as_ref().map(|d| d.ground(DVec2::new(x, y))).unwrap_or(0.0);
            ed.hover_point(assets, lib, DVec3::new(x, y, z));
            ed.left_press(assets, lib, false);
            ed.tick(assets, 0.0, false);
        };
        for (a, b) in [((-250.0, 10.0), (250.0, 10.0)), ((10.0, -250.0), (10.0, 250.0))] {
            click(&mut self.ed, assets, &self.lib, a.0, a.1);
            click(&mut self.ed, assets, &self.lib, b.0, b.1);
            self.ed.right_click();
        }
        self.ed.roundabout = true;
        click(&mut self.ed, assets, &self.lib, 10.0, 10.0);
        click(&mut self.ed, assets, &self.lib, 45.0, 10.0);
        self.ed.roundabout = false;
        let n: usize = self.ed.doc.as_ref().map(|d| d.tiles.values().map(|t| t.tile.splines.len()).sum()).unwrap_or(0);
        log::info!("demo: ring: {n} splines; messages: {:?}", self.ed.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
    }

    pub(super) fn demo_join(&mut self) {
        while self.lib.scanning {
            self.lib.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let Some(assets) = self.assets.as_mut() else { return };
        // (every spline type of the map loaded first)
        let files: Vec<String> = self.ed.doc.as_ref().map(|d| d.tiles.values().flat_map(|t| t.tile.splines.iter().map(|s| s.file.clone())).collect()).unwrap_or_default();
        for f in &files {
            let _ = assets.spline(f);
        }
        while assets.pending > 0 {
            assets.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for f in &files {
            let _ = assets.spline(f);
        }
        let Some(doc) = self.ed.doc.as_ref() else { return };
        // a street spline near the camera, long enough
        let cam = self.cam.target.truncate();
        let mut best: Option<(f64, DVec2, f64, String)> = None;
        for (k, t) in &doc.tiles {
            for sp in &t.tile.splines {
                if sp.length < 40.0 {
                    continue;
                }
                let Some(m) = assets.spline(&sp.file) else { continue };
                if !m.joinable() {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                let p = c.point_at(sp.length / 2.0).truncate();
                let d = (p - cam).length();
                if best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, p, c.heading_at(sp.length / 2.0), sp.file.clone()));
                }
            }
        }
        let Some((_, p, h, file)) = best else {
            log::warn!("join check: no road found");
            return;
        };
        log::info!("join check: target road {file} at ({:.1}, {:.1}) heading {h:.0}", p.x, p.y);
        self.ed.set_tool(Tool::Roads);
        let from = p + crate::roads::right(h) * 70.0;
        let click = |ed: &mut Editor, assets: &mut Assets, lib: &Library, q: DVec2| {
            let z = ed.doc.as_ref().map(|d| d.ground(q)).unwrap_or(0.0);
            ed.hover_point(assets, lib, DVec3::new(q.x, q.y, z));
            ed.left_press(assets, lib, false);
            ed.tick(assets, 0.0, false);
        };
        self.ed.road_type = Some(file.clone());
        if std::env::var_os("OPENMAPPER_JOIN_DRY").is_none() {
            click(&mut self.ed, assets, &self.lib, from);
            click(&mut self.ed, assets, &self.lib, p + crate::roads::right(h) * 1.0);
        }
        log::info!("join check: road type {:?}; messages {:?}", self.ed.road_type, self.ed.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
        self.cam.jump_to(DVec3::new(p.x, p.y, self.ed.doc.as_ref().map(|d| d.ground(p)).unwrap_or(0.0)), 70.0);
        self.cam.pitch = 35.0;
        self.cam.yaw = h + 90.0 + 30.0;
    }

    /// Small pictures of ground textures for the interface.
    pub(super) fn load_swatches(&mut self, ctx: &egui::Context, wanted: Vec<String>) {
        let (Some(assets), Some(roots)) = (self.assets.as_mut(), self.roots.as_ref()) else { return };
        let map_dirs: Vec<PathBuf> = self.ed.doc.as_ref().map(|d| [Some(d.dir.clone()), d.source.clone()].into_iter().flatten().collect()).unwrap_or_default();
        for rel in wanted.into_iter().take(12) {
            let key = rel.to_lowercase();
            if self.swatches.contains_key(&key) {
                continue;
            }
            let path = map_dirs.iter().map(|d| omsi_cfg::resolve_path(d, &rel)).chain([roots.resolve(&rel)]).find(|p| omsi_cfg::vfs::is_file(p));
            let Some(path) = path else { continue };
            let Some(img) = assets.texture(&path) else { continue };
            let mut small = img.image.clone();
            while small.width > 96 {
                small = crate::assets::half(&small);
            }
            let ci = egui::ColorImage::from_rgba_unmultiplied([small.width as usize, small.height as usize], &small.rgba.chunks(4).flat_map(|c| [c[0], c[1], c[2], 255]).collect::<Vec<u8>>());
            let h = ctx.load_texture(format!("swatch:{key}"), ci, egui::TextureOptions::LINEAR);
            self.swatches.insert(key, h);
        }
    }
}
