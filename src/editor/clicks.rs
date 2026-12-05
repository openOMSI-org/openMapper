//! Clicks in the view, by tool.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- clicks

    pub fn left_press(&mut self, assets: &mut Assets, lib: &Library, shift: bool) {
        if self.doc.is_none() {
            return;
        }
        if self.placing.is_some() {
            self.place_preset(lib);
            return;
        }
        if let Some(snap) = &self.vertex_snap {
            let stage = snap.stage;
            let hover = snap.hover.or_else(|| {
                let (o, d) = self.aim?;
                let g = self.ground_hit(o, d);
                match stage {
                    VertexSnapStage::PickSource => self.vertex_at_ray(assets, o, d, g, None),
                    VertexSnapStage::PickTarget { source } => self.vertex_at_ray(assets, o, d, g, Some(source)),
                    VertexSnapStage::PickSource2 { anchor } => self.vertex_at_ray(assets, o, d, g, Some(anchor)),
                    VertexSnapStage::PickTarget2 { source2, .. } => self.vertex_at_ray(assets, o, d, g, Some(source2)),
                }
            });
            match (stage, hover) {
                (VertexSnapStage::PickSource, Some(source)) => {
                    if let Some(s) = &mut self.vertex_snap {
                        s.stage = VertexSnapStage::PickTarget { source };
                        s.hover = None;
                    }
                    self.toast(tr("Source vertex chosen. Click a target vertex to snap (Shift: horizontal only, Esc: cancel)", "Исходная точка выбрана. Щёлкните целевую вершину для привязки (Shift: только по горизонтали, Esc: отмена)"));
                }
                (VertexSnapStage::PickSource, None) => {
                    self.toast(tr("Aim at a vertex of the selected object", "Наведите на вершину выбранного объекта"));
                }
                (VertexSnapStage::PickTarget { source }, Some(target)) => {
                    let mut delta = target - source;
                    if shift {
                        delta.z = 0.0;
                    }
                    self.apply_vertex_snap(assets, delta);
                    let anchor = source + delta;
                    if let Some(s) = &mut self.vertex_snap {
                        s.stage = VertexSnapStage::PickSource2 { anchor };
                        s.hover = None;
                    }
                    self.toast(tr("Point 1 aligned! Click a 2nd point on object to rotate, or Esc to finish", "Точка 1 совмещена! Кликните вторую точку на объекте для поворота или Esc для завершения"));
                }
                (VertexSnapStage::PickTarget { .. }, None) => {
                    self.toast(tr("Aim at a target vertex or spline endpoint", "Наведите на целевую вершину или конец дороги"));
                }
                (VertexSnapStage::PickSource2 { anchor }, Some(source2)) => {
                    if (source2 - anchor).length() > 0.02 {
                        if let Some(s) = &mut self.vertex_snap {
                            s.stage = VertexSnapStage::PickTarget2 { anchor, source2 };
                            s.hover = None;
                        }
                        self.toast(tr("Reference angle set. Click a target point or spline to align (Esc: finish)", "Опорный угол задан. Кликните целевую точку или дорогу для выравнивания (Esc: завершить)"));
                    } else {
                        self.toast(tr("Pick a different vertex on the object", "Выберите другую вершину на объекте"));
                    }
                }
                (VertexSnapStage::PickSource2 { .. }, None) => {
                    self.toast(tr("Click a 2nd reference point on the object, or Esc to finish", "Кликните 2-ю опорную точку на объекте или нажмите Esc для завершения"));
                }
                (VertexSnapStage::PickTarget2 { anchor, source2 }, Some(target2)) => {
                    let v_src = (source2 - anchor).truncate();
                    let v_tgt = (target2 - anchor).truncate();
                    if v_src.length_squared() > 1e-6 && v_tgt.length_squared() > 1e-6 {
                        let h_src = roads::heading_of(v_src);
                        let h_tgt = roads::heading_of(v_tgt);
                        let deg = (h_tgt - h_src + 540.0).rem_euclid(360.0) - 180.0;
                        self.apply_vertex_snap_rotation(assets, anchor.truncate(), deg);
                        self.toast(tr("Aligned angle! (Ctrl+Z to undo)", "Угол выровнен! (Ctrl+Z для отмены)"));
                    }
                    self.vertex_snap = None;
                }
                (VertexSnapStage::PickTarget2 { .. }, None) => {
                    self.toast(tr("Aim at a target vertex or spline endpoint", "Наведите на целевую вершину или конец дороги"));
                }
            }
            return;
        }
        if let Some(snap) = &self.edge_snap {
            let stage = snap.stage;
            let hover = snap.hover.or_else(|| {
                let (o, d) = self.aim?;
                let g = self.ground_hit(o, d);
                match stage {
                    EdgeSnapStage::PickSource => self.edge_at_ray(assets, o, d, g, false),
                    EdgeSnapStage::PickTarget { .. } => self.edge_at_ray(assets, o, d, g, true),
                }
            });
            match (stage, hover) {
                (EdgeSnapStage::PickSource, Some((edge, hit))) => {
                    let source = if (hit - edge[0]).length_squared() <= (hit - edge[1]).length_squared() {
                        edge
                    } else {
                        [edge[1], edge[0]]
                    };
                    if let Some(s) = &mut self.edge_snap {
                        s.stage = EdgeSnapStage::PickTarget { source };
                        s.hover = None;
                    }
                    self.toast(tr("Source edge chosen. Click a target edge or road to align (Shift: horizontal only, Esc: cancel)", "Исходное ребро выбрано. Щёлкните целевое ребро или дорогу для выравнивания (Shift: только по горизонтали, Esc: отмена)"));
                }
                (EdgeSnapStage::PickSource, None) => {
                    self.toast(tr("Aim at an edge of the selected object", "Наведите на ребро выбранного объекта"));
                }
                (EdgeSnapStage::PickTarget { source }, Some((target, target_hit))) => {
                    self.edge_snap = None;
                    self.apply_edge_snap(assets, source, target, target_hit, shift);
                    self.toast(tr("Aligned edge to edge! (Ctrl+Z to undo)", "Ребро выровнено по ребру! (Ctrl+Z для отмены)"));
                }
                (EdgeSnapStage::PickTarget { .. }, None) => {
                    self.toast(tr("Aim at a target edge or road", "Наведите на целевое ребро или дорогу"));
                }
            }
            return;
        }
        // "Connect to": the next click is the other end of the path, not a new selection
        if self.path_connect.is_some() && self.editing_paths() {
            match (self.hover_handle, self.hover_handle_of) {
                (Some(h), Some(to)) => {
                    let from = self.path_connect.take().unwrap();
                    self.connect_path_points(from, (to, h));
                }
                _ => self.toast(tr("Click an end point of a path", "Щёлкните конечную точку пути")),
            }
            return;
        }
        if let (Some((k, id)), Tool::Select) = (self.link_pick, self.tool) {
            self.link_pick = None;
            match self.hover {
                Some(Sel::Object(_, p) | Sel::Attached(_, p)) if p != id => self.link_to(k, id, p),
                _ => self.toast(tr("No object clicked: nothing linked", "Объект не выбран: ничего не связано")),
            }
            return;
        }
        // (several at once: the same click, and every one of them takes its state from it)
        if let (Some(many), Tool::Select) = (self.link_pick_many.take(), self.tool) {
            match self.hover {
                Some(Sel::Object(_, p) | Sel::Attached(_, p)) => self.link_many_to(&many, p),
                _ => self.toast(tr("No object clicked: nothing linked", "Объект не выбран: ничего не связано")),
            }
            return;
        }
        if self.pick_mode && self.tool == Tool::Select {
            self.picked = Some((self.hover, self.cursor));
            return;
        }
        if self.sample.is_some() {
            self.sample_click(assets, lib);
            return;
        }
        // the knife takes the clicks while it is on: each cuts the road under the cursor
        if self.cutting {
            match self.cut_preview() {
                Some(c) if c.fits => self.cut_spline(c.key, c.id, c.at),
                Some(_) => self.error(tr("Too near the road's end to cut it there", "Слишком близко к концу дороги, чтобы разрезать её здесь")),
                None => self.toast(tr("No road under the cursor", "Под курсором нет дороги")),
            }
            return;
        }
        // (the Trolleybus wire window picks a span or a switch with a click)
        if self.wire.picking || self.wire.drawing.is_some() {
            self.wire.click = self.cursor;
            return;
        }
        // the ruler takes the clicks while it is on: from one point to the next
        if let (true, Some(c)) = (self.ruler.is_some(), self.cursor) {
            if self.ruler_area_click(c, shift) {
                return;
            }
            let r = self.ruler.as_mut().unwrap();
            *r = match *r {
                (Some(a), None) => (Some(a), Some(c)),
                _ => (Some(c), None),
            };
            return;
        }
        // (editing AI paths: a press on a road's own lane makes the road's lanes editable and picks it)
        if self.editing_paths() && self.hover.is_none() && self.hover_handle.is_none() {
            if let Some(req) = self.road_lane_under_cursor(assets) {
                self.lane_detach_request = Some(req);
                return;
            }
        }
        // (Game logic: a press on one already there selects it, and a drag moves it)
        if self.tool == Tool::Logic && self.acts_as() == Tool::Objects && self.hover.is_some() {
            self.select_press(shift);
            return;
        }
        match self.acts_as() {
            Tool::Select => self.select_press(shift),
            Tool::Terrain if self.tool == Tool::Terrain && self.terrain_mode == TerrainMode::AlongSpline => self.align_spline_click(),
            Tool::Terrain if self.tool == Tool::Terrain && self.terrain_mode == TerrainMode::Ramp => {
                let Some(c) = self.cursor else { return };
                match self.ramp_start.take() {
                    None => self.ramp_start = Some(c),
                    Some(a) => {
                        let grade = self.ramp(a, c);
                        self.toast(format!("{} {:+.1} %", tr("Ramp:", "Пандус:"), grade));
                    }
                }
            }
            Tool::Terrain if self.tool == Tool::Terrain && self.terrain_mode == TerrainMode::Water && self.water_shape != WaterShape::Brush => {
                let Some(c) = self.cursor else { return };
                let near = |p: Option<&DVec3>| p.map(|p| (p.truncate() - c.truncate()).length() < self.close_radius()).unwrap_or(false);
                let done = match self.water_shape {
                    WaterShape::Lake => self.water_pts.len() >= 3 && near(self.water_pts.first()),
                    _ => self.water_pts.len() >= 2 && near(self.water_pts.last()),
                };
                if done {
                    self.make_water();
                } else {
                    self.water_pts.push(c);
                }
            }
            Tool::Terrain | Tool::Paint => {
                self.history.begin(if self.tool == Tool::Terrain { tr("Shape terrain", "Рельеф") } else { tr("Paint ground", "Покраска") });
                self.flatten_to = self.flatten_fixed.or(self.cursor.map(|c| c.z as f32));
                // (a lake's surface: the tile's water if it has some, else a little under where the stroke starts)
                self.water_level = self.cursor.map(|c| {
                    let tile = self.doc.as_ref().and_then(|d| d.tiles.get(&tile_of(c.truncate())).and_then(|t| t.water));
                    tile.map(|w| w.iter().sum::<f32>() / 4.0).unwrap_or(c.z as f32 - 0.3)
                });
                self.drag = Drag::Brush;
            }
            Tool::Roads if self.bus_pocket && !self.drawing_paths() => self.bay_click(assets, lib),
            Tool::Roads if self.fork_tool && !self.drawing_paths() => self.fork_click(assets),
            Tool::Roads if self.roundabout && !self.drawing_paths() => self.ring_click(assets),
            Tool::Roads => self.road_click(assets, lib),
            Tool::Objects if self.tool == Tool::Logic && self.logic == LogicMode::Parking && self.parking_row => self.parking_click(assets, lib),
            Tool::Objects if self.tool == Tool::Objects && self.poly_draw => {
                let Some(c) = self.poly_corner() else { return };
                // (a click on the first corner closes the outline)
                if self.poly_pts.len() >= 3 && (self.poly_pts[0].truncate() - c.truncate()).length() < self.close_radius() {
                    self.finish_polygon();
                } else {
                    self.poly_pts.push(c);
                }
            }
            Tool::Objects if self.tool == Tool::Objects && self.plant_brush && self.plant_area => {
                let Some(c) = self.cursor else { return };
                // (a click on the first corner closes the outline)
                let close = self.plant_outline.len() >= 3 && (self.plant_outline[0] - c.truncate()).length() < self.close_radius();
                if close {
                    self.finish_plant_outline(assets);
                } else {
                    self.plant_outline.push(c.truncate());
                }
            }
            Tool::Objects if self.tool == Tool::Objects && self.plant_brush => {
                self.history.begin(if self.plant_erase { tr("Clear plants", "Убрать растения") } else { tr("Plant", "Посадка") });
                self.drag = Drag::Brush;
            }
            Tool::Objects => {
                self.place_object(lib, shift);
            }
            Tool::Tiles => self.tile_click(shift),
            Tool::Logic => {}
        }
    }


    /// The dropper's click, or the click that chooses a spline to stand on.
    pub(super) fn sample_click(&mut self, assets: &mut Assets, lib: &Library) {
        let Some(mode) = self.sample.take() else { return };
        let browser = self.sample_browser;
        let Some((o, d)) = self.aim else {
            self.sample = Some(mode);
            self.sample_browser = browser;
            return;
        };
        let hit = self.pick(assets, o, d, self.cursor);
        let miss = |this: &mut Self, say: &'static str| {
            this.sample = Some(mode);
            this.sample_browser = browser;
            this.toast(say);
        };
        match mode {
            Sample::Attach => match hit {
                Some(Sel::Spline(sk, sid)) => {
                    self.sample_browser = false;
                    let ids = std::mem::take(&mut self.attach_to);
                    if let Err(e) = self.attach_objects_onto(lib, &ids, Some((sk, sid))) {
                        if !e.is_empty() {
                            self.toast(e);
                        }
                    }
                }
                _ => miss(self, attach_hint(self.attach_to.len())),
            },
            Sample::Spline => match hit {
                Some(Sel::Spline(k, id)) => {
                    if let Some(file) = self.file_of(Sel::Spline(k, id)) {
                        self.took(file, true);
                    }
                }
                _ => miss(self, tr("Click a spline in the view", "Щёлкните сплайн в виде")),
            },
            Sample::Object => match hit {
                Some(sel @ (Sel::Object(_, _) | Sel::Attached(_, _))) => {
                    if let Some(file) = self.file_of(sel) {
                        self.took(file, false);
                    }
                }
                _ => miss(self, tr("Click an object in the view", "Щёлкните объект в виде")),
            },
            Sample::Either => match hit {
                Some(Sel::Spline(k, id)) => {
                    if let Some(file) = self.file_of(Sel::Spline(k, id)) {
                        self.took(file, true);
                    }
                }
                Some(sel @ (Sel::Object(_, _) | Sel::Attached(_, _))) => {
                    if let Some(file) = self.file_of(sel) {
                        self.took(file, false);
                    }
                }
                _ => miss(self, tr("Click an object or a spline in the view", "Щёлкните объект или сплайн в виде")),
            },
        }
    }

    pub(super) fn file_of(&self, sel: Sel) -> Option<String> {
        let doc = self.doc.as_ref()?;
        match sel {
            Sel::Object(k, id) => doc.object(k, id).map(|o| o.file.clone()),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.file.clone()),
            Sel::Spline(k, id) => doc.spline(k, id).map(|s| s.file.clone()),
        }
    }

    pub(super) fn took(&mut self, file: String, spline: bool) {
        if spline {
            self.road_type = Some(file.clone());
        } else {
            self.object_type = Some(file.clone());
            self.place_heading = 0.0;
        }
        self.reveal = Some((file, self.sample_browser));
        self.sample_browser = false;
        self.toast(tr("That is the one", "Это он"));
    }


    /// The left button let go; `dragged`: the mouse moved since it went down (a road is
    /// built by dragging from its start to its end, as well as by two clicks).
    pub fn left_release(&mut self, assets: &mut Assets, lib: &Library, dragged: bool) {
        if self.acts_as() == Tool::Roads && self.roundabout && dragged && self.ring_centre.is_some() {
            self.ring_click(assets);
            return;
        }
        if self.acts_as() == Tool::Roads && dragged && self.road_start.is_some() && self.road_plan.is_some() {
            self.road_click(assets, lib);
        }
    }

    pub fn road_start_active(&self) -> bool {
        self.road_start.is_some()
    }

    /// A right click without a drag: what the tool was doing is called off; true when the
    /// view's menu is to open instead.
    pub fn right_click(&mut self) -> bool {
        if self.placing.take().is_some() {
            return false;
        }
        if self.shape_draw_back() {
            return false;
        }
        if let Some(snap) = &mut self.vertex_snap {
            match snap.stage {
                VertexSnapStage::PickTarget { .. } => {
                    snap.stage = VertexSnapStage::PickSource;
                    snap.hover = None;
                    self.toast(tr("Target cancelled. Pick a source vertex again", "Выбор цели отменен. Выберите исходную вершину снова"));
                    return false;
                }
                VertexSnapStage::PickSource2 { .. } => {
                    self.vertex_snap = None;
                    self.toast(tr("Vertex snap complete", "Привязка вершины завершена"));
                    return false;
                }
                VertexSnapStage::PickTarget2 { anchor, .. } => {
                    snap.stage = VertexSnapStage::PickSource2 { anchor };
                    snap.hover = None;
                    self.toast(tr("Point 1 aligned! Click a 2nd point on object to rotate, or Esc to finish", "Точка 1 совмещена! Кликните вторую точку на объекте для поворота или Esc для завершения"));
                    return false;
                }
                VertexSnapStage::PickSource => {
                    self.vertex_snap = None;
                    self.toast(tr("Vertex snap cancelled", "Привязка вершины отменена"));
                    return false;
                }
            }
        }
        if let Some(snap) = &mut self.edge_snap {
            if let EdgeSnapStage::PickTarget { .. } = snap.stage {
                snap.stage = EdgeSnapStage::PickSource;
                snap.hover = None;
                self.toast(tr("Target cancelled. Pick a source edge again", "Выбор цели отменен. Выберите исходное ребро снова"));
                return false;
            } else {
                self.edge_snap = None;
                self.toast(tr("Edge snap cancelled", "Привязка ребра отменена"));
                return false;
            }
        }
        if let Some(m) = self.mesh.as_mut().filter(|m| m.modal_active()) {
            m.cancel();
            return false;
        }
        if self.cutting {
            self.cutting = false;
            return false;
        }
        if self.ruler.is_some() {
            self.ruler = None;
            return false;
        }
        if self.sample.take().is_some() {
            self.attach_to.clear();
            self.sample_browser = false;
            return false;
        }
        match self.acts_as() {
            Tool::Roads if self.ring_centre.is_some() => {
                self.ring_centre = None;
            }
            Tool::Roads if self.road_start.is_some() => {
                self.road_start = None;
                self.road_plan = None;
            }
            Tool::Terrain if self.ramp_start.is_some() => {
                self.ramp_start = None;
            }
            Tool::Terrain if !self.water_pts.is_empty() => {
                self.water_pts.pop();
            }
            Tool::Objects if self.poly_draw => {
                if self.poly_pts.pop().is_none() {
                    self.poly_draw = false;
                }
            }
            Tool::Objects if !self.plant_outline.is_empty() => {
                self.plant_outline.pop();
            }
            Tool::Objects if self.parking_start.is_some() => {
                self.parking_start = None;
            }
            Tool::Objects if self.object_type.is_some() => {
                self.object_type = None;
                self.ghost_pos = None;
            }
            Tool::Tiles => {
                if let Some(k) = self.hover_tile {
                    self.remove_tile(k);
                }
            }
            // (Select, and Game logic on a thing of its own: what is under the cursor is
            // selected, its group with it, and the view's menu opens)
            Tool::Select => {
                if let Some(h) = self.hover.filter(|h| !self.is_selected(*h)) {
                    let v = if self.ctrl_held { vec![h] } else { self.with_groups(vec![h]) };
                    self.set_selection(v);
                }
                return true;
            }
            Tool::Objects if self.tool == Tool::Logic && self.hover.is_some() => {
                if let Some(h) = self.hover.filter(|h| !self.is_selected(*h)) {
                    let v = self.with_groups(vec![h]);
                    self.set_selection(v);
                }
                return true;
            }
            _ => {
                self.select(None);
            }
        }
        false
    }

    /// Turn what is placed or selected (degrees): a selection turns round its middle.
    pub fn rotate(&mut self, deg: f64) {
        if let Some(p) = self.placing.as_mut() {
            p.turn = roads::norm_deg(p.turn + deg);
            return;
        }
        match self.acts_as() {
            Tool::Objects => self.place_heading = self.snap_heading(roads::norm_deg(self.place_heading + deg)),
            _ => {
                let sels = self.selection();
                let arms = self.arms_for(&sels);
                let Some(doc) = self.doc.as_mut() else { return };
                let pivot = road_start(doc, &sels).map(|p| p.truncate()).or_else(|| selection::centre(doc, &sels));
                let Some(pivot) = pivot else { return };
                let from: Vec<Origin> = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
                let tail = spline_tail(doc, &sels);
                // (one thing alone, with angle snapping on, comes to a whole step)
                let deg = match (&from[..], self.snap_angle) {
                    ([one], true) => snap_deg(one.heading + deg, self.angle_step) - one.heading,
                    _ => deg,
                };
                self.history.begin(if sels.len() > 1 { tr("Rotate selection", "Поворот выделенного") } else { tr("Rotate", "Поворот") });
                let now = selection::transform(doc, &mut self.history, &from, pivot, deg, DVec2::ZERO);
                if !tail.is_empty() {
                    selection::transform(doc, &mut self.history, &tail, pivot, deg, DVec2::ZERO);
                }
                let mut keep = now.clone();
                keep.extend(tail.iter().map(|o| o.sel));
                let joint = start_joint(doc, &sels);
                selection::unlink_outside(doc, &mut self.history, &keep);
                if let Some((pk, pid, k, id, at_end)) = joint {
                    relink_start(doc, &mut self.history, pk, pid, k, id, at_end);
                }
                self.set_selection_unique(now);
                self.carry(&arms, pivot, deg, DVec2::ZERO, 0.0);
                if let Some((_, _, k, id, _)) = joint {
                    if deg.abs() > 1e-6 {
                        self.miter_start(k, id);
                    }
                }
                self.ground_to_selection();
                self.finish_step();
            }
        }
    }

    /// Take hold of the selection and turn it, as Blender's R does: it turns round its middle as
    /// the pointer goes round it, X / Y / Z … no (the map turns about the vertical, as its
    /// headings are), numbers type a turn in degrees, Enter or a click keeps it, Esc puts it
    /// back. False when there is nothing selected to turn.
    pub fn rot_begin(&mut self, mouse: (f32, f32)) -> bool {
        let sels = self.selection();
        if sels.is_empty() {
            return false;
        }
        let Some(doc) = self.doc.as_ref() else { return false };
        let pivot = road_start(doc, &sels).map(|p| p.truncate()).or_else(|| selection::centre(doc, &sels));
        let Some(pivot) = pivot else { return false };
        let from: Vec<Origin> = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
        if from.is_empty() {
            return false;
        }
        let links = (from.len() > 16).then(|| selection::SplineWhere::of(doc));
        let arms = self.arms_for(&sels);
        // (the pivot on the screen: the pointer's angle round it is what the turn follows)
        let ground = doc.ground(pivot);
        let pivot_px = self.gizmo_view.as_ref().and_then(|v| crate::selection::project(&v.cam, DVec3::new(pivot.x, pivot.y, ground), v.w, v.h));
        if self.rot.is_some() {
            self.rot_cancel();
        }
        self.history.begin(tr("Rotate", "Поворот"));
        let start_angle = pivot_px.map(|q| screen_angle(q, mouse)).unwrap_or(0.0);
        let tail = self.doc.as_ref().map(|d| spline_tail(d, &sels)).unwrap_or_default();
        let tilt = self.doc.as_ref().map(|d| object_tilt(d, &sels)).unwrap_or_default();
        self.rot = Some(RotGrab { from, arms, pivot, pivot_px, start_angle, start_mouse: mouse, typed: String::new(), done: 0.0, asked: f64::NAN, links, tail, tilt, axis: None, tilted: false });
        self.xform_value = 0.0;
        true
    }

    /// Whether the tool at hand places objects: R turns the one about to be placed, by a step.
    pub fn places_objects(&self) -> bool {
        self.acts_as() == Tool::Objects || self.placing.is_some()
    }

    /// Whether a turn is being taken hold of by R.
    pub fn rot_dragging(&self) -> bool {
        self.rot.is_some()
    }

    /// The pointer has gone to `mouse` (window points): the selection turns to follow it.
    /// `fine` (Shift) moves it in tenths of a degree.
    pub fn rot_follow(&mut self, mouse: (f32, f32), fine: bool) {
        let Some(g) = self.rot.as_ref() else { return };
        let deg = match g.typed.parse::<f64>() {
            // (a turn typed in says what it is, the pointer no more, and no snapping either)
            Ok(v) => v,
            Err(_) => {
                let swept = match g.pivot_px {
                    // (the angle the pointer has swept round the pivot, as Blender's R: the whole
                    // way it has gone, not a slice of it)
                    Some(q) => {
                        let swept = (screen_angle(q, mouse) - g.start_angle).to_degrees();
                        ((swept + 180.0).rem_euclid(360.0)) - 180.0
                    }
                    // (no view at hand: the pointer's sideways movement, a half degree a point, as
                    // a trackpad turns what is selected)
                    None => (mouse.0 - g.start_mouse.0) as f64 * 0.5,
                };
                // (the angle step holds it, as R's step does: the snapping switch is the same;
                // Shift moves it in tenths)
                let step = if self.snap_angle && self.angle_step > 0.0 {
                    self.angle_step
                } else if fine {
                    0.1
                } else {
                    0.0
                };
                if step > 0.0 { (swept / step).round() * step } else { swept }
            }
        };
        // (nothing asked for that is not already done: the same turn again is the whole map
        // moved for nothing, and every frame of a still pointer asks for it)
        if let Some(g) = self.rot.as_mut() {
            if g.asked.is_finite() && (deg - g.asked).abs() < 1e-9 {
                return;
            }
            g.asked = deg;
        }
        self.rot_to(deg);
    }

    /// A character typed while turning: a turn in degrees (a minus turns the other way).
    pub fn rot_type(&mut self, ch: char) {
        let Some(g) = self.rot.as_mut() else { return };
        match ch {
            '0'..='9' => g.typed.push(ch),
            '.' | ',' => {
                if !g.typed.contains('.') {
                    g.typed.push('.');
                }
            }
            '-' => {
                if g.typed.starts_with('-') {
                    g.typed.remove(0);
                } else {
                    g.typed.insert(0, '-');
                }
            }
            _ => return,
        }
        let mouse = g.start_mouse;
        self.rot_follow(mouse, false);
    }

    /// A digit rubbed out of the turn typed.
    pub fn rot_backspace(&mut self) {
        let Some(g) = self.rot.as_mut() else { return };
        g.typed.pop();
        let mouse = g.start_mouse;
        self.rot_follow(mouse, false);
    }

    /// Turn about X (pitch), Y (bank) or Z (heading). The same key again goes back to Z, which
    /// is also what R does when no axis has been pressed.
    pub fn rot_axis(&mut self, axis: u8) {
        let Some(g) = self.rot.as_mut() else { return };
        // (only objects tilt: splines alone keep turning about Z)
        if axis < 2 && g.tilt.is_empty() {
            return;
        }
        g.axis = if g.axis == Some(axis) { None } else { Some(axis) };
        g.typed.clear();
        g.asked = f64::NAN;
    }

    /// Keep the turn where it stands.
    pub fn rot_confirm(&mut self) -> bool {
        let Some(g) = self.rot.take() else { return false };
        let joint = self.doc.as_ref().and_then(|d| start_joint(d, &g.from.iter().map(|o| o.sel).collect::<Vec<_>>()));
        let sels: Vec<Sel> = g.from.iter().map(|o| o.sel).chain(g.tail.iter().map(|o| o.sel)).collect();
        if let Some(doc) = self.doc.as_mut() {
            selection::unlink_outside(doc, &mut self.history, &sels);
            if let Some((pk, pid, k, id, at_end)) = joint {
                relink_start(doc, &mut self.history, pk, pid, k, id, at_end);
            }
        }
        self.ground_to_selection();
        self.finish_step();
        self.xform_value = g.done;
        true
    }

    /// Call the turn off: everything back where it stood.
    pub fn rot_cancel(&mut self) -> bool {
        let Some(g) = self.rot.take() else { return false };
        if let Some(doc) = self.doc.as_mut() {
            self.history.rollback(doc);
        }
        self.set_selection(g.from.iter().map(|o| o.sel).collect());
        self.xform_value = 0.0;
        true
    }

    /// Turn the selection to `deg`, from where it stood when it was taken.
    pub(super) fn rot_to(&mut self, deg: f64) {
        if deg.abs() < 1e-12 {
            // (nothing turned: it is put back where it stood, so a drag that comes back to
            // where it began leaves nothing behind)
            let Some(g) = self.rot.as_mut() else { return };
            let Some(doc) = self.doc.as_mut() else { return };
            let from = std::mem::take(&mut g.from);
            let tail = std::mem::take(&mut g.tail);
            let now = selection::transform_known(doc, &mut self.history, &from, g.pivot, 0.0, DVec2::ZERO, g.links.as_ref());
            if !tail.is_empty() {
                selection::transform_known(doc, &mut self.history, &tail, g.pivot, 0.0, DVec2::ZERO, g.links.as_ref());
            }
            self.set_selection_unique(now);
            if self.rot.as_ref().is_some_and(|g| g.tilted || matches!(g.axis, Some(0) | Some(1))) {
                self.apply_tilt(0.0);
            }
            if let Some(g) = self.rot.as_mut() {
                g.from = from;
                g.tail = tail;
                g.done = 0.0;
            }
            self.xform_value = 0.0;
            return;
        }
        let Some(g) = self.rot.as_mut() else { return };
        let pivot = g.pivot;
        let flat = matches!(g.axis, Some(0) | Some(1));
        let turn = if flat { 0.0 } else { deg };
        let mut from = std::mem::take(&mut g.from);
        let mut tail = std::mem::take(&mut g.tail);
        let mut arms = std::mem::take(&mut g.arms);
        let links = g.links.as_ref();
        let Some(doc) = self.doc.as_mut() else {
            if let Some(g) = self.rot.as_mut() {
                g.from = from;
                g.tail = tail;
                g.arms = arms;
            }
            return;
        };
        let now = selection::transform_known(doc, &mut self.history, &from, pivot, turn, DVec2::ZERO, links);
        if !tail.is_empty() {
            selection::transform_known(doc, &mut self.history, &tail, pivot, turn, DVec2::ZERO, links);
        }
        self.set_selection_unique(now);
        self.carry(&arms, pivot, turn, DVec2::ZERO, 0.0);
        if flat {
            self.apply_tilt(deg);
        } else {
            if self.rot.as_ref().is_some_and(|g| g.tilted) {
                self.apply_tilt(0.0);
            }
            self.miter_if_one_spline();
        }
        self.xform_value = deg;
        if let Some(g) = self.rot.as_mut() {
            g.from = std::mem::take(&mut from);
            g.tail = std::mem::take(&mut tail);
            g.arms = std::mem::take(&mut arms);
            g.done = deg;
        }
    }

    /// Set each object's pitch and bank from where the turn began. X adds `deg` to the pitch,
    /// Y to the bank; any other axis puts both back, so a heading turn does not keep a tilt
    /// from a moment ago.
    pub(super) fn apply_tilt(&mut self, deg: f64) {
        let Some(g) = self.rot.as_ref() else { return };
        let axis = g.axis;
        let tilt = g.tilt.clone();
        if tilt.is_empty() {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        for (sel, pitch, bank) in tilt {
            let (p, b) = match axis {
                Some(0) => (pitch + deg, bank),
                Some(1) => (pitch, bank + deg),
                _ => (pitch, bank),
            };
            match sel {
                Sel::Object(k, id) => {
                    let cur = if doc.object(k, id).is_some() {
                        Some(k)
                    } else {
                        doc.tiles.iter().find(|(_, t)| t.tile.objects.iter().any(|o| o.id == id)).map(|(kk, _)| *kk)
                    };
                    let Some(cur) = cur else { continue };
                    self.history.touch_tile(doc, cur);
                    if let Some(o) = doc.object_mut(cur, id) {
                        o.rot[1] = p;
                        o.rot[2] = b;
                    }
                    if let Some(t) = doc.tiles.get_mut(&cur) {
                        t.touch_content();
                    }
                }
                Sel::Attached(k, id) => {
                    self.history.touch_tile(doc, k);
                    if let Some(a) = doc.attachment_mut(k, id) {
                        a.rot[1] = p;
                        a.rot[2] = b;
                    }
                    if let Some(t) = doc.tiles.get_mut(&k) {
                        t.touch_content();
                    }
                }
                Sel::Spline(_, _) => {}
            }
        }
        if let Some(g) = self.rot.as_mut() {
            g.tilted = matches!(axis, Some(0) | Some(1));
        }
    }

    pub fn delete_selected(&mut self) {
        // (an AI path's point picked: that point only)
        if self.editing_paths() && self.path_point.is_some() {
            self.remove_path_point();
            return;
        }
        let sels = self.selection();
        if self.doc.is_none() || sels.is_empty() {
            return;
        }
        self.history.begin(match sels[..] {
            [Sel::Object(..)] => tr("Delete object", "Удаление объекта"),
            [Sel::Spline(..)] => tr("Delete road", "Удаление дороги"),
            [Sel::Attached(..)] => tr("Delete object along a road", "Удаление объекта вдоль дороги"),
            _ => tr("Delete selection", "Удаление выделенного"),
        });
        // a junction's signal heads go with it
        let mut sels = sels;
        if let Some(doc) = self.doc.as_ref() {
            let kids: Vec<Sel> = sels.iter().filter_map(|s| if let Sel::Object(_, id) = s { Some(*id) } else { None }).flat_map(|id| crate::junction::children(doc, id)).map(|(k, c)| Sel::Object(k, c)).collect();
            sels.extend(kids.into_iter().filter(|k| !sels.contains(k)).collect::<Vec<_>>());
        }
        // the junctions that lose an arm are made again with the rest (two left: a joint)
        let hit = self.junctions_at_ends(&sels);
        let Some(doc) = self.doc.as_mut() else { return };
        selection::delete(doc, &mut self.history, &sels);
        self.pending_rebuild.extend(hit);
        self.finish_step();
        self.select(None);
    }
}
