//! The window itself: its head (what is open, save and revert), the body of each page and
//! what it shows when no crossing is open.

use super::*;

impl CrossingPaths {
    /// The window.
    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor, lib: &Library, roots: Option<&Roots>, assets: Option<&mut Assets>, actions: &mut Vec<crate::ui::Action>) {
        let _ = lib;
        if !self.open {
            if ed.crossing_draft.is_some() {
                ed.crossing_draft = None;
            }
            if !ed.crossing_selected.is_empty() {
                ed.crossing_selected.clear();
            }
            ed.crossing_sink.clear();
            return;
        }
        // (a change to the crossing is a step of its own undo: taken here, before the window
        // draws, so what a drag turned into is one record)
        self.checkpoint(ctx.input(|i| i.time));
        let mut open = self.open;
        if self.sheet.is_some() {
            // the map shows the paths as they are here, not as the file still has them
            if let (Some(Sel::Object(k, id)), Some(sheet)) = (self.target, self.sheet.as_ref()) {
                ed.crossing_draft = Some((k, id, sheet.crossing.paths.clone()));
                // (how far each path sits off the deck, so the map can colour a path that is
                // under it. The mesh is sampled at each path's middle: a few times a second,
                // never every frame)
                let now = ctx.input(|i| i.time);
                if now >= self.sink_at && !self.surface.is_empty() {
                    self.sink_at = now + 0.25;
                    let n = sheet.crossing.paths.len();
                    if self.sink.len() != n {
                        self.sink.resize(n, 0.0);
                        self.sink_next = 0;
                    }
                    // (about 150 paths a tick: 787 of them sampled at once was a stall, and
                    // each sample used to walk every triangle of the mesh)
                    let budget = n.min(150);
                    let mut tests = 0usize;
                    for _ in 0..budget {
                        if n == 0 {
                            break;
                        }
                        let idx = self.sink_next % n;
                        self.sink_next = (self.sink_next + 1) % n;
                        let c = sheet.crossing.paths[idx].curve();
                        let mid = c.point_at(c.length.max(0.0) * 0.5);
                        let (z, t) = match &self.surface_grid {
                            Some(g) => g.z_tests(&self.surface, mid.truncate()),
                            None => (surface_z(&self.surface, mid.truncate()), self.surface.len() / 9),
                        };
                        tests += t;
                        self.sink[idx] = match z {
                            Some(z) => (mid.z - z) as f32,
                            None => 0.0,
                        };
                    }
                    log::trace!("crossing sink: {budget} of {n} paths sampled, {tests} triangles tested");
                }
            }
            ed.crossing_selected = self.selection();
            ed.crossing_sink.clone_from(&self.sink);
        } else {
            ed.crossing_draft = None;
            ed.crossing_selected.clear();
        }
        let screen = ctx.content_rect();
        // (the paths laid on the map itself: the window keeps the properties at the screen's
        // right edge, so the crossing - the object in 3D - is what is seen and worked on)
        let beside = self.view_3d && self.tab == Tab::Paths;
        // (never larger than the screen: at 1366 x 768 and 150 % there are some 910 x 512
        // points, and the window's least size had its bottom - the drawing, or the side
        // panel's last rows - out of reach)
        let fit = (screen.size() - Vec2::new(16.0, 44.0)).max(Vec2::splat(240.0));
        let low = (fit.y - 150.0).clamp(160.0, 400.0);
        let size = if beside { Vec2::new(400.0f32.min(fit.x), (screen.height() - 90.0).max(420.0).min(fit.y)) } else { Vec2::new(1000.0, 660.0).min(fit) };
        // (in the middle of the screen, as the crossing editor's own window is)
        let pos = if beside { Pos2::new(screen.right() - size.x - 10.0, screen.top() + 34.0) } else { screen.center() - size * 0.5 };
        let mut save = false;
        let mut revert = false;
        let mut assets = assets;
        // (the object's own mesh, read here rather than in the drawing: a drag on the map has
        // to follow the surface even when the crossing is not drawn from above)
        self.load_mesh(assets.as_deref_mut());
        // (a new path started from a nearby path: its ends are gathered here, so the drawing
        // and the map both know what can be clicked. Kept for a short while: gathering them
        // walks every lane around the crossing, and doing that every frame stalled the view)
        if self.wants_nearby() && self.sheet.is_some() {
            let now = ctx.input(|i| i.time);
            let npaths = self.sheet.as_ref().map(|s| s.crossing.paths.len()).unwrap_or(0);
            let key = ((ed.neighbour_reach() * 10.0).round() as i32, npaths, self.selected.unwrap_or(usize::MAX));
            if now >= self.nearby_until || key != self.nearby_key {
                let found = self.gather_nearby(ed, assets.as_deref_mut());
                let own = self.sheet.as_ref().map(|s| s.crossing.paths.len().saturating_sub(usize::from(self.selected.is_some())) * 2).unwrap_or(0);
                self.nearby_own = own.min(found.len());
                self.nearby = found;
                self.nearby_until = now + 0.5;
                self.nearby_key = key;
            }
        } else if !self.nearby.is_empty() {
            self.nearby.clear();
            self.nearby_own = 0;
        }
        // (each page named as the crossing editor's own window names it)
        let title = match self.tab {
            Tab::Paths => icons::labelled(Icon::Crossing, tr("Crossing editor", "Редактор перекрёстка")),
            Tab::Lights => icons::labelled(Icon::Traffic, tr("Traffic lights", "Светофоры")),
        };
        let mut window = egui::Window::new(title)
            .id(egui::Id::new("crossing paths window"))
            .open(&mut open)
            .default_pos(pos)
            .default_size(size)
            .resizable(!beside);
        window = if beside { window.current_pos(pos).fixed_size(size) } else { window.min_size(Vec2::new(880.0, 540.0).min(fit)).max_size(fit) };
        let shown = window
            .show(ctx, |ui| {
                // (a scroll area takes the layout of the ui it is made in, so each half gets
                // its own top-down layout: put straight into the row below, the left side
                // would lay its labels out sideways and push the view off the window)
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                // (the content is held to the width the window has: no minimum taken from the
                // available width, which made the window grow a little every frame, and no
                // ceiling of its own, which let a long hint run on and pulled the window out
                // to that width)
                let room = if beside { (size.x - 16.0).max(320.0) } else { ui.available_width().clamp(320.0, 1200.0) };
                ui.set_max_width(room);
                ui.set_min_height(low);
                let Some(mut sheet) = self.sheet.take() else {
                    self.no_target(ui, ed, roots, lib);
                    return;
                };
                self.head(ui, &sheet, &mut save, &mut revert, roots);                ui.separator();
                let body = if beside {
                    Vec2::new(ui.available_width().max(320.0), ui.available_height().max(low))
                } else {
                    Vec2::new(ui.available_width().max(800.0f32.min(fit.x - 24.0)), ui.available_height().max(low))
                };
                match self.tab {
                    Tab::Paths if beside => {
                        // (the panel's whole height scrolls: the numbers of the picked path -
                        // its radius and length among them - are always within reach)
                        egui::ScrollArea::vertical().id_salt("crossing 3d side").auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_max_width(340.0);
                            ui.set_min_width(340.0);
                            ui.horizontal(|ui| {
                                if ui.button(icons::labelled(Icon::Map, tr("Back to 2D", "К 2D"))).on_hover_text(tr("Draw the crossing from above, in the window, and lay paths there", "Рисовать перекрёсток сверху, в окне, и проводить пути там")).clicked() {
                                    self.view_3d = false;
                                }
                                if ui.button(icons::labelled(Icon::Fit, tr("Frame", "Вписать"))).on_hover_text(tr("Put the crossing in the middle of the map's view", "Поставить перекрёсток в середину вида карты")).clicked() {
                                    self.frame_on_map = true;
                                }
                                if ui.selectable_label(ed.hide[0], icons::labelled(Icon::Tree, tr("Hide trees", "Скрыть деревья"))).on_hover_text(tr("Hide trees: hide 2D and 3D trees in the view so roads and crossings underneath are easy to see", "Скрыть деревья: спрятать 2D- и 3D-деревья на виде, чтобы было видно дороги и перекрёстки под ними")).clicked() {
                                    ed.hide[0] = !ed.hide[0];
                                }
                            });
                            ui.label(RichText::new(tr("Click a path on the map to pick it. Drag an end there to move it: it snaps to another path's end - the crossing's own or a nearby object's - and Ctrl keeps it free. A snapped end takes that path's way and rise, so the two meet smoothly", "Щёлкните путь на карте, чтобы выбрать его. Тяните конец — он притягивается к концу другого пути (своего или соседнего объекта), с Ctrl — свободно. Притянутый конец принимает направление и уклон того пути, так что они сходятся плавно")).small().color(pal().text_dim));
                            ui.label(RichText::new(tr("Nearby paths are drawn paler: another object's, and the roads' own lanes. An end can be joined to theirs, but they are not changed from here", "Ближние пути нарисованы бледнее: чужих объектов и полосы самих дорог. К их концу можно присоединиться, но отсюда они не меняются")).small().color(pal().text_dim));
                            ui.separator();
                            self.paths_side(ui, ed, &mut sheet);
                        });
                    }
                    Tab::Paths => self.paths_body(ui, ed, &mut sheet, body, assets.as_deref_mut()),
                    Tab::Lights => self.lights_body(ui, ed, &mut sheet, body),
                }
                self.sheet = Some(sheet);
            });
        #[cfg(test)]
        if let Some(s) = &shown {
            self.last_window = Some(s.response.rect);
        }
        #[cfg(not(test))]
        let _ = &shown;
        // (the roads round the crossing: the lanes come from the map, so this is done here,
        // where the assets are still at hand, rather than inside the window)
        if self.link_now {
            self.link_now = false;
            self.link_roads(ed, assets.as_deref_mut());
        }
        if self.snap_now {
            self.snap_now = false;
            self.snap_selected_to_nearby(ed, assets.as_deref_mut());
        }
        // (the crossing put in the middle of the map's view: the object itself, in 3D)
        if self.frame_on_map {
            self.frame_on_map = false;
            actions.push(crate::ui::Action::CrossingFrame);
        }
        // (closed with edits in it: they are not dropped without a word - the question is
        // put below, and the window stays open until it is answered)
        if !open && self.unsaved() {
            open = true;
            self.ask_close = true;
        }
        self.open = open;
        if !self.open {
            self.discard();
            ed.crossing_draft = None;
            ed.crossing_selected.clear();
        } else if self.ask_close {
            // (asked: Save and close / Close without saving / Cancel)
            let mut answer: Option<bool> = None;
            let screen = ctx.content_rect();
            egui::Window::new(icons::labelled(Icon::Crossing, tr("Close the crossing editor", "Закрыть редактор перекрёстка")))
                .id(egui::Id::new("crossing close question"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_max_width((screen.width() * 0.5).clamp(280.0, 460.0));
                    ui.label(RichText::new(tr("There are changes here that are not saved yet. Save them before closing?", "Здесь есть несохранённые правки. Сохранить их перед закрытием?")).strong());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(icons::labelled(Icon::Save, tr("Save and close", "Сохранить и закрыть"))).clicked() {
                            answer = Some(true);
                        }
                        if ui.button(icons::labelled(Icon::Close, tr("Close without saving", "Закрыть без сохранения"))).clicked() {
                            answer = Some(false);
                        }
                        if ui.button(tr("Cancel", "Отмена")).clicked() {
                            self.ask_close = false;
                        }
                    });
                });
            match answer {
                Some(true) => {
                    // (saving may fail - a read-only file, no installation chosen: then the
                    // window stays open, with the reason on it)
                    if let (Some(roots), Some(assets)) = (roots, assets.as_deref_mut()) {
                        self.save(ed, roots, assets, actions);
                    }
                    self.ask_close = false;
                    if !self.unsaved() {
                        self.open = false;
                        self.discard();
                        ed.crossing_draft = None;
                        ed.crossing_selected.clear();
                    }
                }
                // (the file is as it was: the changes are dropped with the window)
                Some(false) => {
                    self.discard();
                    ed.crossing_draft = None;
                    ed.crossing_selected.clear();
                }
                None => {}
            }
        }
        if revert {
            if let Some(sheet) = self.sheet.as_mut() {
                sheet.crossing = self.seen.clone();
            }
            self.forget_gestures();
            self.fix_picks();
            self.message = Some((tr("Back to how it was opened", "Обратно к состоянию при открытии").into(), false));
        }
        if save {
            if let (Some(roots), Some(assets)) = (roots, assets.as_deref_mut()) {
                self.save(ed, roots, assets, actions);
            }
        }
    }

    /// Above both pages: what is open, the two pages, and saving - as the crossing editor's
    /// own title bar carries them.
    fn head(&mut self, ui: &mut egui::Ui, sheet: &Sheet, save: &mut bool, revert: &mut bool, roots: Option<&Roots>) {
        let name = std::path::Path::new(&self.rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.rel.clone());
        let copied = self.copied;
        // (beside the map the head is laid in rows: a single row of it would widen the panel
        // over the crossing it is there to leave seen)
        let side = self.view_3d && self.tab == Tab::Paths;
        let paths = format!("{} ({})", tr("Paths", "Пути"), sheet.crossing.paths.len());
        let lights = format!("{} ({})", tr("Traffic lights", "Светофоры"), sheet.crossing.lights.len());
        let in_place = self.save_mode == SaveMode::InPlace;
        let save_label = if in_place || copied {
            tr("Save", "Сохранить")
        } else {
            tr("Save as a copy", "Сохранить копию")
        };
        let save_hint = if in_place {
            tr("Write the paths into the object's own file; the file as it stood is kept as a .bak beside it", "Записать пути в собственный файл объекта; прежний файл сохраняется рядом как .bak")
        } else if copied {
            tr("Write the paths into openMapper's copy of the object", "Записать пути в копию объекта openMapper")
        } else {
            tr("The object's folder is copied into openMapper's, the paths written there, and the map's object pointed at it: the original file is not touched", "Папка объекта копируется в openMapper, пути пишутся туда, объект карты начинает ссылаться на неё: исходный файл не трогается")
        };
        let revert_hint = tr("Back to how the object was when it was opened (the file is not touched)", "Обратно к тому, каким объект был при открытии (файл не трогается)");
        // (how it saves, and the backups it has made: the crossing editor's own "Save as")
        let menu = |ui: &mut egui::Ui, me: &mut CrossingPaths| {
            ui.menu_button("…", |ui| {
                let in_place = me.save_mode == SaveMode::InPlace;
                if ui.selectable_label(in_place, tr("In the object's own file (a .bak keeps the old one)", "В собственном файле объекта (старый — в .bak)")).on_hover_text(tr("The map's object already names this file: the paths are written into it, and the file as it stood is kept beside it as its .bak", "Объект карты уже ссылается на этот файл: пути пишутся в него, прежний сохраняется рядом как .bak")).clicked() {
                    me.save_mode = SaveMode::InPlace;
                    ui.close();
                }
                if ui.selectable_label(!in_place, tr("As a new file", "Новым файлом")).on_hover_text(tr("The whole object is copied into openMapper's content folder under a name of its own, and the map's object points at the copy", "Объект целиком копируется в папку содержимого openMapper под собственным именем, объект карты ссылается на копию")).clicked() {
                    me.save_mode = SaveMode::Copy;
                    ui.close();
                }
                ui.separator();
                let own = roots.and_then(|r| crossing_edit::bak_of(&me.abs, r));
                if ui.add_enabled(own.is_some(), egui::Button::new(icons::labelled(Icon::Delete, tr("Remove this file's .bak", "Удалить .bak этого файла")))).clicked() {
                    if crossing_edit::remove_bak(&me.abs) {
                        me.message = Some((tr("Its .bak is gone", "Его .bak удалён").into(), false));
                    }
                    ui.close();
                }
                let count = roots.map(crossing_edit::baks::list).map(|l| l.len()).unwrap_or(0);
                if ui.add_enabled(count > 0, egui::Button::new(format!("{} ({count})", tr("Remove the .bak files this editor made", "Удалить .bak, сделанные этим редактором")))).clicked() {
                    if let Some(r) = roots {
                        let n = crossing_edit::baks::clear(r);
                        me.message = Some((format!("{n} .bak"), false));
                    }
                    ui.close();
                }
            });
        };
        if side {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    menu(ui, self);
                });
            });
            ui.horizontal(|ui| {
                if ui.selectable_label(self.tab == Tab::Paths, paths).clicked() {
                    self.tab = Tab::Paths;
                }
                if ui.selectable_label(self.tab == Tab::Lights, lights).clicked() {
                    self.tab = Tab::Lights;
                }
            });
            ui.horizontal(|ui| {
                *save = ui.button(icons::labelled(Icon::Save, save_label)).on_hover_text(save_hint).clicked();
                *revert = ui.button(icons::labelled(Icon::Undo, tr("Revert", "Отменить"))).on_hover_text(revert_hint).clicked();
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                let note = if in_place {
                    tr("in its own file (a .bak keeps the old one)", "в своём файле (старый — в .bak)")
                } else if copied {
                    tr("openMapper's copy", "Копия openMapper")
                } else {
                    tr("as a new file (a copy is made on saving)", "новым файлом (копия делается при сохранении)")
                };
                ui.label(RichText::new(note).small().color(pal().text_dim));
                ui.separator();
                if ui.selectable_label(self.tab == Tab::Paths, paths).clicked() {
                    self.tab = Tab::Paths;
                }
                if ui.selectable_label(self.tab == Tab::Lights, lights).clicked() {
                    self.tab = Tab::Lights;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    menu(ui, self);
                    *save = ui.button(icons::labelled(Icon::Save, save_label)).on_hover_text(save_hint).clicked();
                    *revert = ui.button(icons::labelled(Icon::Undo, tr("Revert", "Отменить"))).on_hover_text(revert_hint).clicked();
                });
            });
        }
        if let Some((msg, bad)) = &self.message {
            ui.label(RichText::new(msg).small().color(if *bad { pal().error } else { pal().ok }));
        }
    }

    /// The object's own mesh: read once, for drawing the crossing under its paths and for
    /// seating a dragged end on its surface.
    fn load_mesh(&mut self, mut assets: Option<&mut Assets>) {
        if self.footprint.as_ref().map(|f| f.0 != self.rel).unwrap_or(true) {
            self.footprint = assets.as_deref_mut().and_then(|a| footprint_of(a, &self.rel));
        }
        if self.surface_for != self.rel {
            let rel = self.rel.clone();
            let tris = assets.and_then(|a| surface_tris(a, &rel)).unwrap_or_default();
            self.surface_grid = SurfaceGrid::build(&tris);
            self.surface = std::sync::Arc::new(tris);
            self.surface_for = rel;
        }
    }

    /// The deck's height at a point of the object's frame, through the surface grid when
    /// there is one: the same answer as [`surface_z`], without walking every triangle.
    pub(super) fn surface_height(&self, p: DVec2) -> Option<f64> {
        match &self.surface_grid {
            Some(g) => g.z(&self.surface, p),
            None => surface_z(&self.surface, p),
        }
    }

    /// The paths page: the list and its numbers on the left, the crossing drawn on the right.
    fn paths_body(&mut self, ui: &mut egui::Ui, ed: &mut Editor, sheet: &mut Sheet, body: Vec2, assets: Option<&mut Assets>) {
        let mut assets = assets;
        let (left, rest) = (320.0f32, (body.x - 334.0).max(400.0));
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(left, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("crossing side").auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left - 18.0);
                        self.paths_side(ui, ed, sheet);
                    });
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new(rest, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                self.view_bar(ui);
                self.canvas_ui(ui, sheet, ed, assets.as_deref_mut());
            });
        });
    }

    /// The light page: the program on the left, its timeline on the right - the crossing
    /// editor's traffic light window.
    fn lights_body(&mut self, ui: &mut egui::Ui, _ed: &mut Editor, sheet: &mut Sheet, body: Vec2) {
        let (left, rest) = (352.0f32, (body.x - 366.0).max(400.0));
        let side = left - 20.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(left, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(side);
                // (a scroll area so a long request-loop or light list is never out of reach)
                egui::ScrollArea::vertical().id_salt("crossing lights side").auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(side);
                    self.lights_side(ui, sheet, side);
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new(rest, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                self.timeline_ui(ui, sheet);
            });
        });
    }

    fn no_target(&mut self, ui: &mut egui::Ui, ed: &mut Editor, roots: Option<&Roots>, lib: &Library) {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Pick a crossing object of the map", "Возьмите объект перекрёстка на карте")).strong());
        ui.label(RichText::new(tr("The paths, the blocking and the traffic light program of an existing crossing are edited here. A save writes the object's own file, the file as it stood kept as a .bak beside it; a copy of the object can be made instead.", "Здесь правят пути, блокировки и программу светофора готового перекрёстка. Сохранение пишет собственный файл объекта, прежний остаётся рядом как .bak; вместо этого можно сделать копию объекта.")).small().color(pal().text_dim));
        if let Some((msg, bad)) = &self.message {
            ui.colored_label(if *bad { pal().error } else { pal().text_dim }, msg);
        }
        ui.add_space(6.0);
        let mut pick = None;
        egui::ScrollArea::vertical().max_height((ui.available_height() - 40.0).max(80.0)).show(ui, |ui| {
            for (k, id, rel) in &self.candidates {
                // (its own name where the catalogue has one: the file's is a machine's)
                let name = lib.find(rel).map(|a| a.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| std::path::Path::new(&rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| rel.clone()));
                if ui.selectable_label(false, name).on_hover_text(format!("{rel}\n{}, {}", k.0, k.1)).clicked() {
                    pick = Some((*k, *id));
                }
            }
        });
        if let (Some((k, id)), Some(roots)) = (pick, roots) {
            if self.open_on(ed, roots, k, id) {
                self.message = None;
            }
        }
    }
}
