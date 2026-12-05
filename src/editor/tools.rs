//! Objects along roads, drawing by numbers, roundabouts, bus pockets, the ruler, snapping and the selection's marks.

use super::*;

impl Editor {
    // ------------------------------------------------------------ objects along roads

    /// Put the object type chosen in the catalogue along the selected roads.
    pub fn place_rows(&mut self) {
        let Some(file) = self.object_type.clone() else {
            self.toast(tr("Pick an object in the Objects tool's catalogue first", "Сначала выберите объект в каталоге инструмента «Объекты»"));
            return;
        };
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        let chains = crate::rows::chains(doc, &sels);
        let rows: Vec<_> = chains.iter().flat_map(|c| crate::rows::plan(doc, c, &file, &self.row_params)).collect();
        if rows.is_empty() {
            self.toast(tr("The road is too short for that", "Дорога для этого слишком короткая"));
            return;
        }
        self.history.begin(tr("Objects along the road", "Объекты вдоль дороги"));
        for (k, _, _) in &rows {
            self.history.touch_tile(doc, *k);
        }
        self.history.touch_global(doc);
        // (splines whose chain distance the game would refuse the new rows by: given the one
        // their tile's links say, in the same step, #155)
        for (k, id, to) in crate::rows::chain_repairs(doc, &chains) {
            self.history.touch_tile(doc, k);
            crate::rows::set_chain_offset(doc, k, id, to);
        }
        let objects = crate::rows::objects_in(&rows);
        let n = crate::rows::add(doc, rows);
        self.history.commit();
        self.toast(format!("{} {objects} ({} {n})", tr("Objects placed:", "Расставлено объектов:"), tr("rows:", "рядов:")));
    }

    /// Change a row (the road's properties): one step while a number is dragged.
    pub fn edit_row(&mut self, k: TileKey, row: usize, f: impl FnOnce(&mut omsi_map::SplineAttachment)) {
        self.begin_panel_step(tr("Edit row of objects", "Изменение ряда объектов"));
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.touch_tile(doc, k);
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(a) = t.tile.spline_attachments.get_mut(row) {
                f(a);
                t.touch_content();
            }
        }
    }

    pub fn remove_row(&mut self, k: TileKey, row: usize) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Remove row of objects", "Удаление ряда объектов"));
        self.history.touch_tile(doc, k);
        crate::rows::remove(doc, k, row);
        self.history.commit();
    }

    /// Take every row off the selected roads.
    pub fn remove_rows_of_selection(&mut self) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Remove rows of objects", "Удаление рядов объектов"));
        for s in &sels {
            let Sel::Spline(k, id) = *s else { continue };
            self.history.touch_tile(doc, k);
            // (from the last: the places of the others stay)
            for r in crate::rows::rows_on(doc, k, id).into_iter().rev() {
                crate::rows::remove(doc, k, r);
            }
        }
        self.history.commit();
    }

    // ------------------------------------------------------------ drawing by numbers

    /// The numbers typed for the road being drawn.
    pub fn typed(&self) -> crate::draw::Typed {
        let t = &self.typed_text;
        crate::draw::Typed { length: crate::draw::parse(&t[0]).filter(|v| *v > 0.0), radius: crate::draw::parse(&t[1]), heading: crate::draw::parse(&t[2]).map(roads::norm_deg) }
    }

    /// How much a road that keeps its height climbs to its end (m).
    pub fn typed_rise(&self) -> f64 {
        crate::draw::parse(&self.typed_text[3]).unwrap_or(0.0)
    }

    /// The road being drawn, as it would be built: length, radius of its last arc (0:
    /// straight), heading at its end, rise.
    pub fn road_plan_facts(&self) -> Option<(f64, f64, f64, f64)> {
        let (segs, z0, z1, _) = self.road_plan.as_ref()?;
        let last = segs.last()?;
        Some((roads::total_length(segs), last.radius, roads::norm_deg(last.end_heading()), z1 - z0))
    }

    /// Build the road drawn so far (Enter).
    pub fn confirm_road(&mut self, assets: &mut Assets, lib: &Library) {
        if self.tool == Tool::Objects && self.poly_draw {
            self.finish_polygon();
            return;
        }
        if self.tool == Tool::Objects && !self.plant_outline.is_empty() {
            self.finish_plant_outline(assets);
            return;
        }
        if self.tool == Tool::Terrain && !self.water_pts.is_empty() {
            self.make_water();
            return;
        }
        if self.acts_as() == Tool::Roads && self.road_start.is_some() {
            self.plan_road(assets);
            self.road_click(assets, lib);
        }
    }

    // ------------------------------------------------------------ roundabouts

    /// The ring's radius for the cursor now (None: no centre yet).
    pub(super) fn ring_radius(&self) -> Option<(DVec3, f64)> {
        let c = self.ring_centre?;
        let r = (self.cursor?.truncate() - c.truncate()).length();
        // (nor a ring round half the world, the cursor looking at the horizon)
        (r * std::f64::consts::TAU <= crate::draw::MAX_LENGTH).then_some((c, r.max(crate::roundabout::MIN_RADIUS)))
    }

    /// The ring goes the way traffic goes round: anticlockwise where it keeps right, unless
    /// the road type's lanes run backwards.
    pub(super) fn ring_clockwise(&self, assets: &mut Assets, rel: &str) -> bool {
        let left = self.doc.as_ref().map(|d| d.global.left_hand_traffic).unwrap_or(false);
        let backwards = assets.spline(rel).map(|m| {
            let streets: Vec<i32> = m.def.paths.iter().filter(|p| p.kind == 0).map(|p| p.direction).collect();
            !streets.is_empty() && streets.iter().all(|d| *d == 1)
        });
        left != backwards.unwrap_or(false)
    }

    pub(super) fn ring_click(&mut self, assets: &mut Assets) {
        let Some(c) = self.cursor else { return };
        if self.ring_centre.is_none() {
            self.ring_centre = Some(c);
            return;
        }
        let Some((centre, r)) = self.ring_radius() else { return };
        self.ring_centre = None;
        self.build_roundabout(assets, centre, r);
    }

    /// Build a roundabout of the chosen road type: the ring, the roads inside it cut back
    /// to its edge, junctions where they meet it.
    pub fn build_roundabout(&mut self, assets: &mut Assets, centre: DVec3, r: f64) {
        let Some(rel) = self.road_type.clone() else {
            self.toast(tr("Pick a road type in the catalogue first", "Сначала выберите тип дороги в каталоге"));
            return;
        };
        let Some(model) = assets.spline(&rel) else { return };
        let two_way = {
            let dirs: Vec<i32> = model.def.paths.iter().filter(|p| p.kind == 0).map(|p| p.direction).collect();
            dirs.contains(&2) || (dirs.contains(&0) && dirs.contains(&1))
        };
        let half = model.half_width as f64;
        let clockwise = self.ring_clockwise(assets, &rel);
        let segs = crate::roundabout::ring(centre.truncate(), r, clockwise);
        let Some(doc) = self.doc.as_ref() else { return };
        // (the roads one sees that come into the circle: they are cut back to it)
        let mut inside: Vec<(TileKey, i64)> = Vec::new();
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                if !assets.spline(&s.file).map(|m| m.joinable()).unwrap_or(false) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let n = (s.length / 2.0).ceil().max(2.0) as usize;
                if (0..=n).any(|i| (c.point_at(s.length * i as f64 / n as f64).truncate() - centre.truncate()).length() < r) {
                    inside.push((*k, s.id));
                }
            }
        }
        // (level, at the height the roads meet it)
        let z = crate::roundabout::ring_height(&crate::roundabout::heights_at(doc, &inside, centre.truncate(), r), doc.ground(centre.truncate()));
        let Some(made) = self.build_road(assets, &rel, &segs, z, z, Anchor::default(), None, half) else { return };
        let Some(doc) = self.doc.as_mut() else { return };
        // the ring closes on itself
        let (first, last) = (made[0], *made.last().unwrap());
        if let Some(s) = doc.tiles.get_mut(&first.0).and_then(|t| t.tile.splines.iter_mut().find(|s| s.id == first.1)) {
            s.prev_id = last.1;
        }
        if let Some(s) = doc.tiles.get_mut(&last.0).and_then(|t| t.tile.splines.iter_mut().find(|s| s.id == last.1)) {
            s.next_id = first.1;
        }
        // (cut a metre inside the ring's centre line, so each road still crosses it there)
        let (_, cut) = crate::roundabout::clear_inside(doc, &inside, centre.truncate(), r - 1.0);
        // openMapper's junctions inside go with the roads they joined
        crate::roundabout::remove_junctions_inside(doc, centre.truncate(), r - 1.0);
        for k in made.iter().map(|m| m.0).collect::<Vec<_>>() {
            doc.tiles.get_mut(&k).map(|t| t.touch_content());
        }
        // the roads brought in square to the ring, at its height
        self.ring_entries(assets, centre.truncate(), r, z, half, &made, &cut);
        let n = if self.auto_junctions { self.make_junctions(assets, &made, half, None, None) } else { 0 };
        self.history.commit();
        self.toast(format!("{} {n}", tr("Roundabout built; roads joined to it:", "Кольцо построено; дорог присоединено:")));
        if two_way {
            self.error(tr("This road type carries traffic both ways: pick a one-way road for a proper roundabout", "У этого типа дороги движение в обе стороны: для настоящего кольца выберите одностороннюю дорогу"));
        }
    }

    // ------------------------------------------------------------ bus pockets

    /// A bus pocket where the cursor is on a road: the stretch of the road, `pocket_len` m of
    /// full width and a taper each end, takes the pocket's road type; the width adapter lays
    /// the plates that taper between the types.
    pub fn pocket_click(&mut self, assets: &mut Assets) {
        let Some(c) = self.cursor else { return };
        let Some(doc) = self.doc.as_ref() else { return };
        let mut seen: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
        let mut wanted = |f: &str| *seen.entry(f.to_lowercase()).or_insert_with(|| assets.spline_wait(f, 1000).map(|m| m.joinable() && !m.is_track()).unwrap_or(false));
        let Some((k, id, at)) = crate::pocket::road_near(doc, c.truncate(), 8.0, &mut wanted) else {
            self.toast(tr("Press on a road", "Нажмите на дорогу"));
            return;
        };
        let Some((main_file, mirrored)) = doc.spline(k, id).map(|s| (s.file.clone(), s.mirror)) else { return };
        let left_hand = doc.global.left_hand_traffic;
        let Some(content) = self.content_dir.clone() else { return };
        if main_file.to_lowercase().contains("_bay_") {
            self.toast(tr("This stretch is already of the pocket's road type", "Этот участок уже того типа, что карман"));
            return;
        }
        // (the bay's road type: the road's own, widened along the kerb its traffic keeps to; the
        // other side is left as it is)
        let width = if self.pocket_width > 0.0 { self.pocket_width } else { 3.0 };
        let (cfg, _) = match crate::pocket::bay_type(assets, &content, &main_file, mirrored, left_hand, width) {
            Ok(v) => v,
            Err(e) => {
                self.error(format!("{}: {e}", tr("The bus pocket could not be made", "Не удалось сделать автобусный карман")));
                return;
            }
        };
        crate::hot::own_change();
        if assets.spline_wait(&cfg, 3000).is_none() {
            self.error(tr("The pocket's road type could not be read", "Не удалось прочитать тип дороги кармана"));
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        let step = width as f64;
        let ratio_in = self.pocket_taper_in.clamp(1.0, 12.0);
        let ratio_out = if self.pocket_alike { ratio_in } else { self.pocket_taper_out.clamp(1.0, 12.0) };
        // (a taper in metres is a plate that long: half of it is cut from each road)
        let (m_in, m_out) = (self.pocket_in_m.clamp(12.0, 60.0), if self.pocket_alike { self.pocket_in_m.clamp(12.0, 60.0) } else { self.pocket_out_m.clamp(12.0, 60.0) });
        let (back_in, back_out) = if self.pocket_metres { (m_in / 2.0, m_out / 2.0) } else { (taper_back_by(step.max(0.25), ratio_in), taper_back_by(step.max(0.25), ratio_out)) };
        // (the ratio the plates are laid with: the length asked for over the width changed)
        let (ratio_in, ratio_out) = if self.pocket_metres { (back_in / step.max(0.25), back_out / step.max(0.25)) } else { (ratio_in, ratio_out) };
        let len = self.pocket_len.clamp(4.0, 80.0);
        let stretch = len + back_in + back_out;
        let Some((start, total)) = crate::pocket::chain_position(doc, k, id) else { return };
        // (the road must go on for the taper on each side: a bay is never ended by a step)
        let (lo, hi) = (back_in + 1.0, total - back_out - 1.0 - stretch);
        let mut from = start + at - len / 2.0 - back_in;
        if hi < lo - 1e-6 {
            self.error(tr("The road is too short here for a bay with a taper at both ends", "Дорога здесь слишком короткая для кармана с переходом с обеих сторон"));
            return;
        }
        if from < lo || from > hi {
            if !self.pocket_fit {
                self.error(tr("Too near the end of the road for the taper at both ends of the bay", "Слишком близко к концу дороги для перехода с обеих сторон кармана"));
                return;
            }
            from = from.clamp(lo, hi);
        }
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Bus pocket", "Автобусный карман"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for key in keys {
            self.history.touch_tile(doc, key);
        }
        self.history.touch_global(doc);
        let result = crate::pocket::cut_out(doc, k, id, from, from + stretch).and_then(|cut| {
            let mut inner = crate::pocket::retype(doc, &cut, &cfg, 0.0)?;
            // (one piece where the stretch's pieces make one curve: the taper needs length)
            let mut i = 0;
            while i + 1 < inner.len() {
                if doc.join_splines(inner[i].0, inner[i].1).is_ok() {
                    inner.remove(i + 1);
                } else {
                    i += 1;
                }
            }
            Ok((cut.before, cut.after, inner))
        });
        match result {
            Ok((before, after, inner)) => {
                let (mut laid, mut wanted_plates) = (0, 0);
                if let (Some((bk, bid)), true) = (before, !inner.is_empty()) {
                    wanted_plates += 1;
                    laid += self.adapt_joints_by(assets, vec![(bk, bid, true)], ratio_in);
                }
                if let (Some((ak, aid)), true) = (after, !inner.is_empty()) {
                    wanted_plates += 1;
                    laid += self.adapt_joints_by(assets, vec![(ak, aid, false)], ratio_out);
                }
                if wanted_plates < 2 || laid < wanted_plates {
                    if let Some(d) = self.doc.as_mut() {
                        self.history.rollback(d);
                    }
                    self.error(tr("The bay needs a taper at both ends and one could not be laid there", "Карману нужен переход с обеих сторон, а один здесь уложить не удалось"));
                    return;
                }
                self.history.commit();
                self.set_selection(inner.into_iter().filter(|(k, id)| self.doc.as_ref().map(|d| d.spline(*k, *id).is_some()).unwrap_or(false)).map(|(k, id)| Sel::Spline(k, id)).collect());
                self.toast(tr("Bus pocket laid", "Автобусный карман создан"));
            }
            Err(e) => {
                if let Some(d) = self.doc.as_mut() {
                    self.history.rollback(d);
                }
                self.error(e);
            }
        }
    }

    // ------------------------------------------------------------ ruler

    /// The status bar's switches, to be kept for the next time the program opens.
    pub fn snap_settings(&self) -> crate::install::SnapBar {
        crate::install::SnapBar {
            auto_align: self.align_to_road,
            auto_adapt: self.auto_adapt,
            auto_junction: self.auto_junctions,
            auto_switch: self.auto_switches,
            auto_terrain: self.auto_terrain,
            surface: self.snap_surface,
            knife: self.cutting,
            ruler: self.ruler.is_some(),
            grid: self.snap_grid,
            grid_step: self.grid_step,
            angle: self.snap_angle,
            angle_step: self.angle_step,
        }
    }

    /// Puts the status bar back as it was saved.
    pub fn apply_snap_settings(&mut self, s: crate::install::SnapBar) {
        self.align_to_road = s.auto_align;
        self.auto_adapt = s.auto_adapt;
        self.auto_junctions = s.auto_junction;
        self.auto_switches = s.auto_switch;
        self.auto_terrain = s.auto_terrain;
        self.snap_surface = s.surface;
        self.cutting = s.knife;
        self.ruler = if s.ruler { Some((None, None)) } else { None };
        self.snap_grid = s.grid;
        self.grid_step = s.grid_step;
        self.snap_angle = s.angle;
        self.angle_step = s.angle_step;
    }

    /// Toggle `rel` in the plant brush mix (Shift+click multi-select). If the mix was empty and
    /// a different object was currently picked, keep that object in the mix too.
    pub fn toggle_plant_mix(&mut self, rel: &str) {
        if self.plant_mix.is_empty() {
            if let Some(cur) = self.object_type.clone() {
                if !cur.eq_ignore_ascii_case(rel) {
                    self.plant_mix.push(cur);
                }
            }
        }
        if let Some(i) = self.plant_mix.iter().position(|m| m.eq_ignore_ascii_case(rel)) {
            self.plant_mix.remove(i);
        } else {
            self.plant_mix.push(rel.to_string());
            self.object_type = Some(rel.to_string());
        }
    }

    /// The plant brush's settings and chosen mix, to save in prefs.
    pub fn plant_settings(&self, prev: &crate::install::PlantSettings) -> crate::install::PlantSettings {
        crate::install::PlantSettings {
            mix: self.plant_mix.clone(),
            spacing: self.plant_spacing,
            radius: if self.plant_brush { self.brush_radius } else { prev.radius },
            area: self.plant_area,
            erase: self.plant_erase,
        }
    }

    /// Puts the plant brush's settings and mix back as they were saved.
    pub fn apply_plant_settings(&mut self, s: &crate::install::PlantSettings) {
        self.plant_mix = s.mix.clone();
        self.plant_spacing = s.spacing.clamp(1.0, 40.0);
        self.plant_area = s.area;
        self.plant_erase = s.erase;
        self.brush_radius = s.radius.clamp(3.0, 150.0);
        if self.object_type.is_none() {
            self.object_type = s.mix.first().cloned();
        }
    }

    /// The ruler on or off.
    pub fn toggle_ruler(&mut self) {
        self.ruler = if self.ruler.is_some() { None } else { Some((None, None)) };
        self.ruler_area.clear();
    }

    /// What the ruler measures: from its first point to its second (or the cursor).
    pub fn ruler_line(&self) -> Option<(DVec3, DVec3)> {
        let (Some(a), b) = self.ruler? else { return None };
        Some((a, b.or(self.cursor)?))
    }

    // ------------------------------------------------------------ snapping

    /// A point to the grid, when the grid snaps.
    pub fn snap_point(&self, p: DVec2) -> DVec2 {
        if self.snap_grid && self.grid_step > 0.0 {
            (p / self.grid_step).round() * self.grid_step
        } else {
            p
        }
    }

    /// A heading to whole 15 degrees, when angles snap.
    pub fn snap_heading(&self, h: f64) -> f64 {
        if self.snap_angle { snap_deg(h, self.angle_step) } else { h }
    }

    // ------------------------------------------------------------ drawing

    /// The selection drawn over the view: splines' centre lines, a ring round each object
    /// selected with others, the grips of a spline selected alone, a reshape's new shape.
    pub(super) fn selection_extras(&self, x: &mut FrameExtras, cam: &crate::camera::Camera, w: f32, assets: &mut Assets) {
        let Some(doc) = self.doc.as_ref() else { return };
        let sels = self.selection();
        // (the handles are about as long as the selection is big: read for the one thing it is
        // about, never for a selection of thousands, whose every record would be looked up
        // and its model found for a number then thrown away)
        let size = if sels.len() != 1 { f64::INFINITY } else { sels.iter().map(|s| match *s {
            Sel::Object(k, id) => doc.object(k, id).and_then(|o| assets.object(&o.file)).map(|m| m.radius() as f64 * 1.3).unwrap_or(f64::INFINITY),
            Sel::Attached(k, id) => doc.attachment(k, id).and_then(|a| assets.object(&a.file)).map(|m| m.radius() as f64 * 1.3).unwrap_or(f64::INFINITY),
            Sel::Spline(..) => f64::INFINITY,
        }).fold(0.0, f64::max) };
        self.gizmo_cap.set(if sels.len() == 1 { size.max(2.0) } else { f64::INFINITY });
        // (what is selected glows in the scene itself: no outline or ball is drawn over it)
        // what one record takes its state from (cyan) and what takes it from it. A record is any
        // of the three the map has - an object, one hanging on another, or one laid along a
        // road - and a link is drawn whichever of them the selected thing is and whichever the
        // other end is: a signal head on a pole placed along a road took its light from the
        // pole, and no line was drawn because the pole is a `[splineAttachement]`.
        if let (Some(sel), 1) = (self.selected, sels.len())
            && let Some(me) = record_point(doc, sel)
        {
            let others = record_links(doc, sel);
            for (other, up) in others {
                let Some(there) = record_point(doc, other) else { continue };
                let r = record_radius(doc, assets, other).clamp(0.15, 1.5) as f32;
                let (dash, gap) = ((w as f64 * 1.2).max(0.25), (w as f64 * 0.8).max(0.18));
                // (thin, but a share of the view's own scale: a fixed few centimetres was under a
                // pixel at any ordinary distance)
                dashed_line(&mut x.overlay, cam, me, there, (w * 0.25).min(r), dash, gap, LINK);
                disc(&mut x.overlay, cam, there, r * if up { 1.4 } else { 1.0 }, LINK);
            }
        }
        if self.acts_as() == Tool::Select {
            let eye = cam.eye();
            for (sp, h, p) in self.handles() {
                let on = (self.hover_handle == Some(h) && self.hover_handle_of == Some(sp)) || matches!(self.drag, Drag::Reshape(k, i, d) if d == h && (k, i) == sp);
                let picked = self.path_point == Some((sp, h));
                let (c, r) = self.grip(assets, sp, h, p, (p - eye).length());
                ball(&mut x.overlay_depth, c, r, if picked { ORANGE } else if on { GREEN } else { WHITE });
            }
            if let Some((sp, h)) = self.path_connect {
                if let Some(s) = doc.spline(sp.0, sp.1) {
                    let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(sp.0));
                    let p = match h {
                        Handle::Start => c.point_at(0.0),
                        Handle::End => c.end_point(),
                        Handle::Mid => c.point_at(s.length * 0.5),
                    };
                    if let Some(cur) = self.cursor {
                        line(&mut x.overlay, cam, p + DVec3::Z * 0.3, cur + DVec3::Z * 0.3, w, ORANGE);
                    }
                }
            }
        }
        // (the face of an object under the cursor a spline's end would be laid on: a ring on it)
        if let (Some((color, ka, kb)), Some(q)) = (surface_ring(self.tool), self.surface) {
            disc(&mut x.overlay, cam, q, (w * ka).max(0.045), color);
            disc(&mut x.overlay, cam, q, (w * kb).max(0.0225), WHITE);
        }
        for plan in &self.carry_preview {
            for mut s in reshape::preview(doc, plan) {
                s.pos[2] += 0.03;
                let file = s.file.clone();
                x.ghost_splines.push((file, s, [0.35, 0.85, 0.45, 0.35]));
            }
        }
        match &self.reshape {
            Some(Ok(plan)) => {
                for s in reshape::preview(doc, plan) {
                    let mut s = s;
                    s.pos[2] += 0.03;
                    let file = s.file.clone();
                    x.ghost_splines.push((file, s, [0.35, 0.85, 0.45, 0.35]));
                }
            }
            Some(Err(_)) => {
                if let Some(c) = self.cursor {
                    disc(&mut x.overlay, cam, c, w * 3.0, [1.0, 0.3, 0.3, 0.9]);
                }
            }
            None => {}
        }
    }
}
