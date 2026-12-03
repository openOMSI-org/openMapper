//! The grab (G) and the edits of the selection: moving, turning, retyping, cutting, attaching, snapping, linking.

use super::*;

impl Editor {
    // ------------------------------------------------------------ the grab (G)

    /// Take hold of the selection, as Blender's G does: it follows the pointer from where it
    /// is until [`grab_confirm`](Self::grab_confirm) (Enter or a click) or
    /// [`grab_cancel`](Self::grab_cancel) (Esc or a right click). False: there is nothing
    /// selected to take hold of, or the pointer is not over the map.
    pub fn grab_begin(&mut self, mouse: (f32, f32)) -> bool {
        let Some(at) = self.cursor else { return false };
        let sels = self.selection();
        if sels.is_empty() {
            return false;
        }
        let Some(doc) = self.doc.as_ref() else { return false };
        let from: Vec<Origin> = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
        if from.is_empty() {
            return false;
        }
        // (the heights: the Z lock puts them back where they were and lifts them from there)
        let z: Vec<(Sel, f64)> = sels
            .iter()
            .filter_map(|s| match *s {
                Sel::Object(k, id) => doc.object(k, id).map(|o| (*s, o.pos[2])),
                Sel::Spline(k, id) => doc.spline(k, id).map(|sp| (*s, sp.pos[2])),
                Sel::Attached(k, id) => doc.attachment(k, id).map(|a| (*s, a.offset[1])),
            })
            .collect();
        // (a chain of thousands: its links read now, not on every frame of the drag)
        let links = (from.len() > 16).then(|| selection::SplineWhere::of(doc));
        let arms = self.arms_for(&sels);
        // (a move of a great many is worth a line: what a big map answers slowly with)
        if from.len() > 100 {
            log::info!("grab of {} things", from.len());
        }
        if self.grab.is_some() {
            self.grab_cancel();
        }
        self.history.begin(tr("Move", "Перемещение"));
        self.grab = Some(Grab { from, z, arms, start: at, start_mouse: mouse, at, mouse, axis: None, typed: String::new(), delta: DVec3::ZERO, asked: DVec3::ZERO, asked_key: None, links });
        self.xform_value = 0.0;
        true
    }

    /// The pointer has gone to `at` (world) / `mouse` (window points): the selection follows
    /// it, as the axis locked allows.
    pub fn grab_follow(&mut self, at: DVec3, mouse: (f32, f32)) {
        self.grab_follow_with(None, at, mouse);
    }

    /// As [`grab_follow`](Self::grab_follow). With the models, Ctrl lays a path of what is
    /// held onto a path nearby (F9 chooses which).
    pub fn grab_follow_with(&mut self, assets: Option<&mut Assets>, at: DVec3, mouse: (f32, f32)) {
        let Some(g) = self.grab.as_mut() else { return };
        g.at = at;
        g.mouse = mouse;
        let mpp = self.gizmo_view.as_ref().map(|v| v.metres_per_point(g.start)).unwrap_or(1.0);
        let mut d = DVec3::new(at.x - g.start.x, at.y - g.start.y, 0.0);
        match g.axis {
            // (Blender's Z: the pointer up the screen lifts it)
            Some(2) => {
                d.x = 0.0;
                d.y = 0.0;
                d.z = -(mouse.1 - g.start_mouse.1) as f64 * mpp;
            }
            Some(0) => d.y = 0.0,
            Some(1) => d.x = 0.0,
            _ => {}
        }
        // a distance typed in says how far it goes, the pointer no more
        if let Ok(v) = g.typed.parse::<f64>() {
            d = match g.axis {
                Some(2) => DVec3::new(0.0, 0.0, v),
                Some(0) => DVec3::new(v, 0.0, 0.0),
                Some(1) => DVec3::new(0.0, v, 0.0),
                // (no axis locked: the way the pointer has gone)
                _ => (d.truncate().normalize_or(DVec2::X) * v).extend(0.0),
            };
        }
        // (nothing asked for that is not already done: the selection is not moved again, which
        // on a map of many tiles and a road of many pieces is the frame's whole cost. Ctrl and
        // the path number are part of what was asked: F9, or Ctrl going down, moves it again
        // though the pointer is still)
        let key = (self.ctrl_held, self.path_snap);
        if (d - g.asked).length() < 1e-12 && g.asked_key == Some(key) {
            return;
        }
        g.asked = d;
        g.asked_key = Some(key);
        self.grab_to(assets, d);
    }

    /// The next path Ctrl lays on the one nearby, and round to the first after the last.
    pub fn grab_next_path(&mut self) {
        if self.path_count > 0 {
            self.path_snap = (self.path_snap + 1) % self.path_count;
        } else {
            self.path_snap = self.path_snap.wrapping_add(1);
        }
        if let Some(g) = self.grab.as_mut() {
            g.asked_key = None;
        }
    }

    /// Lock the grab to an axis (0: X, 1: Y, 2: Z): pressing that axis again lets it go free.
    pub fn grab_axis(&mut self, axis: u8) {
        let Some(g) = self.grab.as_mut() else { return };
        g.axis = if g.axis == Some(axis) { None } else { Some(axis) };
        g.typed.clear();
        let (at, mouse) = (g.at, g.mouse);
        // (it goes there at once: the pointer itself may not have moved)
        self.grab_follow(at, mouse);
    }

    /// A character typed while grabbing: a distance (m) it goes along the axis locked.
    pub fn grab_type(&mut self, ch: char) {
        let Some(g) = self.grab.as_mut() else { return };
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
        let (at, mouse) = (g.at, g.mouse);
        self.grab_follow(at, mouse);
    }

    /// A digit rubbed out of the distance typed.
    pub fn grab_backspace(&mut self) {
        let Some(g) = self.grab.as_mut() else { return };
        g.typed.pop();
        let (at, mouse) = (g.at, g.mouse);
        self.grab_follow(at, mouse);
    }

    /// Let the selection go where it is: the move stands.
    pub fn grab_confirm(&mut self) -> bool {
        if self.grab.take().is_none() {
            return false;
        }
        self.carry_preview.clear();
        self.finish_step();
        true
    }

    /// Call the grab off: everything back where it was taken.
    pub fn grab_cancel(&mut self) -> bool {
        let Some(g) = self.grab.take() else { return false };
        self.carry_preview.clear();
        if let Some(doc) = self.doc.as_mut() {
            self.history.rollback(doc);
        }
        self.set_selection(g.from.iter().map(|o| o.sel).collect());
        self.xform_value = 0.0;
        true
    }

    /// Put the selection where `d` (m) says, from where it was taken.
    pub(super) fn grab_to(&mut self, mut assets: Option<&mut Assets>, d: DVec3) {
        if self.grab.is_none() {
            return;
        }
        if let Some(a) = assets.as_deref_mut() {
            self.note_paths(a);
        }
        // (Ctrl, and no axis and no typed distance: a path of what is held meets a path nearby)
        let free = self.grab.as_ref().is_some_and(|g| g.axis.is_none() && g.typed.is_empty());
        let align = if self.ctrl_held && free { assets.as_deref_mut().and_then(|a| self.path_align(a, d)) } else { None };
        // (nothing has moved yet: nothing is put anywhere, the grid's snapping included, so
        // taking hold of something and locking an axis leaves it where it stands)
        if d.length() < 1e-9 && align.is_none() {
            self.xform_value = 0.0;
            return;
        }
        let Some(g) = self.grab.as_ref() else { return };
        // (the grid holds the first one's place, as a drag does; a path that met another
        // holds the whole selection so that path's end sits on the other)
        let (pivot, deg, delta, dz) = if let Some(a) = align {
            a
        } else {
            let first = g.from[0].pos;
            let snapped = self.snap_point(first + d.truncate()) - first;
            let dz = if self.snap_grid && self.grid_step > 0.0 { (d.z / self.grid_step).round() * self.grid_step } else { d.z };
            (DVec2::ZERO, 0.0, DVec2::new(snapped.x, snapped.y), dz)
        };
        // (what it carries is moved out and back: a selection of a hundred thousand pieces
        // copied on every frame of a drag is a frame's work for nothing)
        let arms: Vec<selection::Arm> = g.arms.iter().flat_map(|(_, a)| a.iter().copied()).collect();
        let Some(doc) = self.doc.as_mut() else { return };
        let Some(carried) = self.grab.as_mut() else { return };
        let from = std::mem::take(&mut carried.from);
        let z = std::mem::take(&mut carried.z);
        let n = from.len();
        let links = self.grab.as_ref().and_then(|g| g.links.as_ref());
        let t0 = std::time::Instant::now();
        let now = selection::transform_known(doc, &mut self.history, &from, pivot, deg, delta, links);
        let t_move = t0.elapsed();
        // (the roads the selected junctions hold follow, shown as they would be)
        self.carry_preview = selection::carry_plans(doc, &arms, pivot, deg, delta, dz, &|_| false).into_iter().flatten().collect();
        let t_preview = t0.elapsed() - t_move;
        self.set_selection_unique(now);
        if dz.abs() > 1e-9 {
            self.set_height_from(&z, dz);
        }
        if let Some(g) = self.grab.as_mut() {
            g.from = from;
            g.z = z;
            g.delta = delta.extend(dz);
        }
        self.xform_value = delta.extend(dz).length();
        let total = t0.elapsed();
        if total.as_millis() > 200 {
            log::warn!("the grab of {n} things took {:.0} ms (the move {:.0}, the preview {:.0}, the heights {:.0})", total.as_secs_f64() * 1000.0, t_move.as_secs_f64() * 1000.0, t_preview.as_secs_f64() * 1000.0, (total - t_move - t_preview).as_secs_f64() * 1000.0);
        }
    }

    /// How many paths the first object or road of the grab has.
    pub(super) fn note_paths(&mut self, assets: &mut Assets) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(g) = self.grab.as_ref() else { return };
        let n = g.from.iter().find_map(|o| match o.sel {
            Sel::Spline(k, id) => doc.spline(k, id).and_then(|s| assets.spline(&s.file)).map(|m| m.def.paths.len()),
            Sel::Object(k, id) => doc.object(k, id).and_then(|o| assets.object(&o.file)).map(|m| m.paths.len()),
            Sel::Attached(..) => None,
        });
        if let Some(n) = n {
            self.path_count = n;
            if n > 0 {
                self.path_snap %= n;
            }
        }
    }

    /// Where Ctrl puts the grab: the chosen path's nearer end on the nearest path end of the
    /// same kind within 5 m, headings within 45° of running on into each other. The whole
    /// selection turns and shifts so that end lands there. None: nothing near enough, and the
    /// pointer is followed instead.
    pub(super) fn path_align(&mut self, assets: &mut Assets, d: DVec3) -> Option<(DVec2, f64, DVec2, f64)> {
        let doc = self.doc.as_ref()?;
        let g = self.grab.as_ref()?;
        let held = g.from.iter().find(|o| matches!(o.sel, Sel::Object(..) | Sel::Spline(..)))?;
        let z0 = g.z.iter().find(|(s, _)| *s == held.sel).map(|(_, z)| *z).unwrap_or(0.0);
        let proposed = path_ends_at(doc, assets, held, held.pos + d.truncate(), held.heading, z0)?;
        if proposed.is_empty() {
            return None;
        }
        let index = self.path_snap % proposed.len();
        let (kind, ends) = proposed[index].as_ref()?;
        let reach = ends.iter().map(|(p, _)| (p.truncate() - (held.pos + d.truncate())).length()).fold(0.0, f64::max) + 5.0;
        let (lanes, _) = crate::lanes::near(doc, assets, held.pos + d.truncate(), reach);
        let own = |lane: &crate::lanes::Lane| {
            g.from.iter().any(|o| match o.sel {
                Sel::Spline(k, id) => lane.spline.is_some_and(|s| s.0 == k && s.1 == id),
                Sel::Object(k, id) => lane.object == Some((k, id)),
                Sel::Attached(..) => false,
            })
        };
        let mut best: Option<(f64, usize, DVec3, f64)> = None;
        for (which, (pos, heading)) in ends.iter().enumerate() {
            for lane in lanes.iter().filter(|l| l.kind == *kind && l.pts.len() >= 2 && !own(l)) {
                for e in lane.ends() {
                    let dist = (pos.truncate() - e.pos.truncate()).length();
                    if dist > 5.0 || heading_apart(*heading, e.heading + 180.0) > 45.0 {
                        continue;
                    }
                    if best.as_ref().map(|(b, ..)| dist < *b).unwrap_or(true) {
                        best = Some((dist, which, e.pos, e.heading));
                    }
                }
            }
        }
        let (_, which, target, target_heading) = best?;
        let original = path_ends_at(doc, assets, held, held.pos, held.heading, z0)?;
        let (end, end_heading) = original.get(index).and_then(|p| p.as_ref()).map(|(_, e)| e[which])?;
        let mut deg = (target_heading + 180.0 - end_heading).rem_euclid(360.0);
        if deg > 180.0 {
            deg -= 360.0;
        }
        let turned = selection::turn_point(end.truncate(), held.pos, deg);
        Some((held.pos, deg, target.truncate() - turned, target.z - end.z))
    }

    /// Put the height of what is being grabbed at its own plus `dz` (the Z lock).
    pub(super) fn set_height_from(&mut self, z: &[(Sel, f64)], dz: f64) {
        let Some(doc) = self.doc.as_mut() else { return };
        for (sel, z0) in z {
            match *sel {
                Sel::Object(k, id) => {
                    // (it may have gone over into another tile: it is found by its IDCode)
                    let k = if doc.object(k, id).is_some() { k } else { match doc.tiles.iter().find(|(_, t)| t.tile.objects.iter().any(|o| o.id == id)) { Some((k, _)) => *k, None => continue } };
                    self.history.touch_tile(doc, k);
                    if let Some(o) = doc.object_mut(k, id) {
                        o.pos[2] = z0 + dz;
                    }
                    doc.tiles.get_mut(&k).map(|t| t.touch_content());
                }
                Sel::Spline(k, id) => {
                    self.history.touch_tile(doc, k);
                    if let Some(sp) = doc.tiles.get_mut(&k).and_then(|t| t.tile.splines.iter_mut().find(|x| x.id == id)) {
                        sp.pos[2] = z0 + dz;
                    }
                    doc.tiles.get_mut(&k).map(|t| t.touch_content());
                }
                Sel::Attached(k, id) => {
                    self.history.touch_tile(doc, k);
                    if let Some(a) = doc.attachment_mut(k, id) {
                        a.offset[1] = z0 + dz;
                    }
                    doc.tiles.get_mut(&k).map(|t| t.touch_content());
                }
            }
        }
    }

    /// Move the selection by `delta` (m), as one step.
    pub fn move_selection_by(&mut self, delta: DVec2) {
        let sels = self.selection();
        let arms = self.arms_for(&sels);
        let Some(doc) = self.doc.as_mut() else { return };
        let from: Vec<Origin> = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
        if from.is_empty() || delta.length() < 1e-6 {
            return;
        }
        self.history.begin(tr("Move", "Перемещение"));
        let now = selection::transform(doc, &mut self.history, &from, DVec2::ZERO, 0.0, delta);
        selection::unlink_outside(doc, &mut self.history, &now);
        self.set_selection_unique(now);
        self.carry(&arms, DVec2::ZERO, 0.0, delta, 0.0);
        self.ground_to_selection();
        self.finish_step();
    }

    /// Put the object selected at a world position (the numbers in the properties).
    pub fn put_object(&mut self, k: TileKey, id: i64, to: DVec2) {
        let Some(o) = self.doc.as_ref().and_then(|d| selection::origin_of(d, Sel::Object(k, id))) else { return };
        self.begin_panel_step(tr("Edit object", "Изменение объекта"));
        let arms = self.arms_for(&[Sel::Object(k, id)]);
        let Some(doc) = self.doc.as_mut() else { return };
        let now = selection::transform(doc, &mut self.history, &[o], DVec2::ZERO, 0.0, to - o.pos);
        if let Some(s) = now.first() {
            if self.selected == Some(Sel::Object(k, id)) {
                self.selected = Some(*s);
            }
        }
        self.carry(&arms, DVec2::ZERO, 0.0, to - o.pos, 0.0);
        // (a number dragged moves the plate as it is: it is not made again every frame)
        self.pending_rebuild.clear();
    }

    /// Raise (or lower) the selection by `dz` metres: objects above their ground, splines'
    /// heights.
    /// The selected objects' headings: each a random one (`random`), or that of the one shown
    /// in the properties.
    /// The selected objects tilted to the ground under them (a fence or a shed on a slope),
    /// or stood upright again (`lean` false); things hanging on others are left alone.
    pub fn lean_objects(&mut self, lean: bool) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(if lean { tr("Lean with the ground", "Наклон по земле") } else { tr("Stand upright", "Поставить ровно") });
        for s in &sels {
            let Sel::Object(k, id) = *s else { continue };
            let Some(o) = doc.object(k, id) else { continue };
            let at = tile_origin(k) + DVec2::new(o.pos[0], o.pos[1]);
            let rot = if lean { lean_rotation(o.rot[0], &|p| doc.ground(p), at) } else { [o.rot[0], 0.0, 0.0] };
            self.history.touch_tile(doc, k);
            if let Some(t) = doc.tiles.get_mut(&k) {
                if let Some(o) = t.tile.objects.iter_mut().find(|o| o.id == id) {
                    o.rot = rot;
                }
                t.touch_content();
            }
        }
        self.history.commit();
    }

    pub fn turn_objects(&mut self, random: bool) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        let first = match self.selected {
            Some(Sel::Object(k, id)) => selection::any_object(doc, k, id).map(|o| o.rot[0]),
            _ => None,
        };
        if !random && first.is_none() {
            return;
        }
        self.history.begin(tr("Turn objects", "Поворот объектов"));
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0) ^ 0x9e37_79b9_7f4a_7c15;
        for s in &sels {
            let Sel::Object(k, id) = *s else { continue };
            self.history.touch_tile(doc, k);
            if let Some(o) = selection::any_object_mut(doc, k, id) {
                o.rot[0] = if random {
                    // (a hash of the IDCode: every object its own way)
                    let mut x = (id as u64).wrapping_mul(0x2545_f491_4f6c_dd1d) ^ seed;
                    x ^= x >> 33;
                    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
                    x ^= x >> 33;
                    (x % 36000) as f64 / 100.0
                } else {
                    first.unwrap_or(0.0)
                };
            }
            doc.tiles.get_mut(&k).map(|t| t.touch_content());
        }
        self.history.commit();
    }

    pub fn raise_selection(&mut self, dz: f64) {
        let sels = self.selection();
        let arms = self.arms_for(&sels);
        let Some(doc) = self.doc.as_mut() else { return };
        if sels.is_empty() || dz.abs() < 1e-9 {
            return;
        }
        self.history.begin(tr("Change height", "Изменение высоты"));
        for s in &sels {
            match *s {
                Sel::Object(k, id) => {
                    self.history.touch_tile(doc, k);
                    if let Some(o) = doc.object_mut(k, id) {
                        o.pos[2] += dz;
                    }
                    doc.tiles.get_mut(&k).map(|t| t.touch_content());
                }
                Sel::Spline(k, id) => {
                    self.history.touch_tile(doc, k);
                    if let Some(sp) = doc.tiles.get_mut(&k).and_then(|t| t.tile.splines.iter_mut().find(|x| x.id == id)) {
                        sp.pos[2] += dz;
                    }
                    doc.tiles.get_mut(&k).map(|t| t.touch_content());
                }
                Sel::Attached(k, id) => {
                    self.history.touch_tile(doc, k);
                    if let Some(a) = doc.attachment_mut(k, id) {
                        a.offset[1] += dz;
                    }
                    doc.tiles.get_mut(&k).map(|t| t.touch_content());
                }
            }
        }
        // a road joined from outside the selection meets it again: its end there comes up too
        let ids: Vec<i64> = sels.iter().filter_map(|s| if let Sel::Spline(_, id) = s { Some(*id) } else { None }).collect();
        for s in &sels {
            let Sel::Spline(k, id) = *s else { continue };
            let Some(sp) = doc.spline(k, id).cloned() else { continue };
            let c = omsi_geometry::SplineCurve::from_map(&sp, tile_origin(k));
            for (at_end, link, z) in [(false, sp.prev_id, c.point_at(0.0).z), (true, sp.next_id, c.end_point().z)] {
                if link != 0 && !ids.contains(&link) {
                    selection::touch_spline(&mut self.history, doc, k, id);
                    reshape::set_end(doc, k, id, at_end, Some(z), None);
                }
            }
        }
        self.history.touch_global(doc);
        sync_entry_points(doc);
        self.carry(&arms, DVec2::ZERO, 0.0, DVec2::ZERO, dz);
        self.finish_step();
    }

    /// Give every selected spline another type.
    pub fn retype_splines(&mut self, file: &str) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Change road type", "Смена типа дороги"));
        for s in &sels {
            if let Sel::Spline(k, id) = *s {
                self.history.touch_tile(doc, k);
                if let Some(t) = doc.tiles.get_mut(&k) {
                    if let Some(sp) = t.tile.splines.iter_mut().find(|x| x.id == id) {
                        sp.file = file.to_string();
                    }
                    t.touch_content();
                }
            }
        }
        self.history.commit();
    }

    /// The selected splines, one chain, given one even slope from the height at one end to
    /// that at the other (a bridge, a ramp).
    pub fn even_selected_chain(&mut self) {
        let splines: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect();
        let Some(doc) = self.doc.as_mut() else { return };
        let Some(chain) = reshape::chain_order(doc, &splines) else {
            self.error(tr("The selected roads are not one chain (they branch or leave gaps)", "Выбранные дороги не одна цепочка (ветвятся или с разрывами)"));
            return;
        };
        self.history.begin(tr("Even slope", "Ровный уклон"));
        for (k, _, _) in &chain {
            self.history.touch_tile(doc, *k);
        }
        reshape::even_chain(doc, &chain);
        self.history.commit();
    }

    /// The ground painted along the selected roads as `paint_along` says; how many texels.
    pub fn paint_along_selected(&mut self, lib: &Library) -> usize {
        let splines: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect();
        let a = self.paint_along;
        let Some(doc) = self.doc.as_mut() else { return 0 };
        crate::roadpaint::paint_along(doc, &mut self.history, &splines, |f| lib.find(f).map(|x| x.half_width as f64).unwrap_or(3.0), &a)
    }

    /// The selected roads laid on the ground again, the ground then shaped to them (with
    /// "Shape the ground" on).
    pub fn lay_selected_on_ground(&mut self) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_ref() else { return };
        if !sels.iter().any(|s| matches!(s, Sel::Spline(..))) {
            return;
        }
        self.history.begin(tr("Lay on the ground", "Положить на землю"));
        for s in &sels {
            if let Sel::Spline(k, id) = s {
                self.history.touch_tile(doc, *k);
                if let Some(sp) = doc.spline(*k, *id) {
                    for l in [sp.prev_id, sp.next_id] {
                        if let Some((nk, _)) = doc.find_spline(l) {
                            self.history.touch_tile(doc, nk);
                        }
                    }
                }
            }
        }
        let Some(doc) = self.doc.as_mut() else { return };
        crate::onground::lay(doc, &sels);
        self.ground_to_selection();
        self.history.commit();
    }

    /// The selected splines turned round (each starts where it ended), the traffic on them
    /// going the other way: a one-way street, a track's direction.
    pub fn reverse_selected(&mut self) {
        let splines: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect();
        let Some(doc) = self.doc.as_mut() else { return };
        if splines.is_empty() {
            return;
        }
        // (a row of objects is measured along its spline from the start: it would move)
        let with_rows = splines.iter().any(|(k, id)| {
            let Some(t) = doc.tiles.get(k) else { return false };
            let idx = t.tile.splines.iter().position(|s| s.id == *id && !s.deleted);
            idx.map(|i| t.tile.spline_attachments.iter().any(|a| a.spline_index == i as i32)).unwrap_or(false)
        });
        if with_rows {
            self.error(tr("Remove the rows of objects along it first (they are measured from its start)", "Сначала уберите ряды объектов вдоль неё (они отмеряются от её начала)"));
            return;
        }
        // the textures run on along a chain the new way
        let mut tex: std::collections::HashMap<i64, f64> = Default::default();
        if let Some(chain) = reshape::chain_order(doc, &splines) {
            let mut at = 0.0;
            for (k, id, _) in chain.iter().rev() {
                tex.insert(*id, at);
                at += doc.spline(*k, *id).map(|s| s.length).unwrap_or(0.0);
            }
        }
        self.history.begin(tr("Reverse direction", "Разворот направления"));
        for (k, id) in &splines {
            self.history.touch_tile(doc, *k);
            let org = tile_origin(*k);
            let t = doc.tiles.get_mut(k).unwrap();
            if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == *id && !s.deleted) {
                let at = tex.get(id).copied().unwrap_or(s.tex_offset);
                *s = reshape::reversed(s, org, at);
                t.touch_content();
            }
        }
        self.history.commit();
    }

    /// The knife on or off (K); on, the Select tool takes over and the ruler goes.
    pub fn toggle_cutting(&mut self) {
        let on = !self.cutting;
        self.set_tool(Tool::Select);
        self.ruler = None;
        self.cutting = on;
    }

    /// Where a click of the knife would cut: the road under the cursor, at the point nearest
    /// it (on whole grid steps along the road with grid snapping on).
    pub fn cut_preview(&self) -> Option<CutPreview> {
        if !self.cutting || !self.cursor_in_view {
            return None;
        }
        let (k, id, at) = self.road_at(self.cursor?.truncate())?;
        let s = self.doc.as_ref()?.spline(k, id)?;
        let at = if self.snap_grid && self.grid_step > 0.0 { ((at / self.grid_step).round() * self.grid_step).clamp(0.0, s.length) } else { at };
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        let h = c.heading_at(at).to_radians();
        Some(CutPreview { key: k, id, at, length: s.length, pos: c.point_at(at), dir: DVec2::new(h.sin(), h.cos()), fits: at >= 1.0 && at <= s.length - 1.0 })
    }

    /// The road or track nearest to `p` (within a few metres of its middle): tile, id and the
    /// distance along it.
    pub fn road_at(&self, p: DVec2) -> Option<(TileKey, i64, f64)> {
        crate::switches::spline_at(self.doc.as_ref()?, p, 8.0)
    }

    /// The road at `p` cut in two there (to give a stretch of it another type, a bridge, a
    /// junction later); both pieces selected.
    pub fn cut_road_at(&mut self, p: DVec2) {
        let Some((k, id, at)) = self.road_at(p) else {
            self.error(tr("No road there to cut", "Здесь нет дороги, которую можно разрезать"));
            return;
        };
        self.cut_spline(k, id, at);
    }

    /// Spline `id` cut in two `at` m along it; both pieces selected.
    pub fn cut_spline(&mut self, k: TileKey, id: i64, at: f64) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id) else { return };
        if at < 1.0 || at > s.length - 1.0 {
            self.error(tr("Too near the road's end to cut it there", "Слишком близко к концу дороги, чтобы разрезать её здесь"));
            return;
        }
        self.history.begin(tr("Cut the road", "Разрезать дорогу"));
        self.history.touch_tile(doc, k);
        if let Some((nk, _)) = doc.find_spline(s.next_id) {
            self.history.touch_tile(doc, nk);
        }
        let Some(new) = self.doc.as_mut().unwrap().split_spline(k, id, at) else {
            self.history.cancel();
            return;
        };
        self.history.commit();
        self.set_selection(vec![Sel::Spline(k, id), Sel::Spline(k, new)]);
        self.toast(tr("Cut in two: each piece can now be changed on its own", "Разрезана надвое: каждый кусок теперь можно менять отдельно"));
    }

    /// Spline `id` and the one after it made one spline again, where they make one curve.
    pub fn join_with_next(&mut self, k: TileKey, id: i64) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id) else { return };
        self.history.begin(tr("Join the pieces", "Соединить куски"));
        self.history.touch_tile(doc, k);
        if let Some((nk, n)) = doc.find_spline(s.next_id) {
            self.history.touch_tile(doc, nk);
            if let Some((ck, _)) = doc.find_spline(n.next_id) {
                self.history.touch_tile(doc, ck);
            }
        }
        match self.doc.as_mut().unwrap().join_splines(k, id) {
            Ok(()) => {
                self.history.commit();
                self.set_selection(vec![Sel::Spline(k, id)]);
                self.toast(tr("Joined into one piece", "Соединены в один кусок"));
            }
            Err(why) => {
                self.history.cancel();
                self.error(why);
            }
        }
    }

    /// The selected splines copied alongside, `d` m to the right of the first's way
    /// (negative: left); the copies are selected.
    pub fn parallel_copy(&mut self, d: f64) {
        let splines: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect();
        let Some(doc) = self.doc.as_mut() else { return };
        if splines.is_empty() {
            return;
        }
        self.history.begin(tr("Parallel copy", "Параллельная копия"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        match crate::parallel::copy(doc, &splines, d) {
            Ok(made) => {
                self.history.commit();
                self.set_selection(made.into_iter().map(|(k, id)| Sel::Spline(k, id)).collect());
            }
            Err(e) => {
                self.history.cancel();
                self.error(e);
            }
        }
    }

    /// A spline of type `wire` laid on each selected one (a track's overhead wire: its height
    /// is in the wire's own profile), the pieces linked as the track's are; one undo step.
    /// How many.
    pub fn wire_along(&mut self, wire: &str) -> usize {
        let splines: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect();
        let Some(doc) = self.doc.as_mut() else { return 0 };
        if splines.is_empty() {
            return 0;
        }
        self.history.begin(tr("Overhead wire", "Контактный провод"));
        self.history.touch_global(doc);
        let ids: std::collections::HashMap<i64, i64> = splines.iter().map(|(_, id)| (*id, doc.new_id())).collect();
        let link = |id: i64| ids.get(&id).copied().unwrap_or(0);
        for (k, id) in &splines {
            let Some(s) = doc.spline(*k, *id).cloned() else { continue };
            self.history.touch_tile(doc, *k);
            // (a wire cuts no hole in the ground under it)
            let w = MapSpline { file: wire.to_string(), id: ids[id], prev_id: link(s.prev_id), next_id: link(s.next_id), mirror: false, terrain_align: None, ..s };
            let t = doc.tiles.get_mut(k).unwrap();
            t.tile.splines.push(w);
            t.touch_content();
        }
        self.history.commit();
        ids.len()
    }

    /// Every object (or spline) of the same type as `s` on the map, selected; `s` stays the
    /// one in the properties. How many.
    pub fn select_alike(&mut self, s: Sel) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let file = match s {
            Sel::Object(k, id) => selection::any_object(doc, k, id).map(|o| o.file.clone()),
            Sel::Spline(k, id) => doc.spline(k, id).map(|x| x.file.clone()),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.file.clone()),
        };
        let Some(file) = file else { return 0 };
        let mut v = vec![s];
        for (k, t) in &doc.tiles {
            match s {
                Sel::Object(..) => v.extend(t.tile.objects.iter().chain(&t.tile.attach_objects).filter(|o| o.file.eq_ignore_ascii_case(&file)).map(|o| Sel::Object(*k, o.id)).filter(|x| *x != s)),
                Sel::Spline(..) => v.extend(t.tile.splines.iter().filter(|x| !x.deleted && x.file.eq_ignore_ascii_case(&file)).map(|x| Sel::Spline(*k, x.id)).filter(|x| *x != s)),
                Sel::Attached(..) => v.extend(t.tile.spline_attachments.iter().filter(|a| a.file.eq_ignore_ascii_case(&file)).map(|a| Sel::Attached(*k, a.id)).filter(|x| *x != s)),
            }
        }
        let n = v.len();
        self.set_selection(v);
        n
    }

    /// Objects and splines a chrono scenario had, put into the map's tile `k` (they are the
    /// map's again, from the first day on). Inside one step.
    pub fn put_back(&mut self, k: TileKey, objects: Vec<MapObject>, hanging: Vec<MapObject>, splines: Vec<MapSpline>) {
        let Some(doc) = self.doc.as_mut() else { return };
        if !doc.tiles.contains_key(&k) {
            return;
        }
        self.history.begin(tr("Back into the map", "Обратно в карту"));
        self.history.touch_tile(doc, k);
        let t = doc.tiles.get_mut(&k).unwrap();
        t.tile.objects.extend(objects);
        t.tile.attach_objects.extend(hanging);
        t.tile.splines.extend(splines);
        t.touch_content();
        self.history.commit();
    }

    /// The object `file` hung on point `at` of object `id` (`[attachObj]`); it is selected.
    pub fn attach_object(&mut self, k: TileKey, parent: i64, at: usize, file: &str) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Hang an object", "Подвесить объект"));
        self.history.touch_tile(doc, k);
        self.history.touch_global(doc);
        let id = doc.new_id();
        if let Some(t) = doc.tiles.get_mut(&k) {
            t.tile.attach_objects.push(MapObject { file: file.to_string(), id, parent_id: Some(parent), attach_index: at, ..Default::default() });
            t.touch_content();
        }
        self.history.commit();
        self.select(Some(Sel::Object(k, id)));
    }

    /// Put the free object `id` onto the road nearest it (`which` is None), or onto the spline
    /// that was clicked, as a `[splineAttachement]` record: from then on it stands on that road
    /// and follows it, keeping its IDCode. `Err` says why not.
    #[cfg(test)]
    pub fn attach_object_onto(&mut self, lib: &Library, k: TileKey, id: i64, which: Option<(TileKey, i64)>) -> Result<(), &'static str> {
        self.attach_objects_onto(lib, &[(k, id)], which)
    }

    /// The same, for every free object given, as one undo step. Each keeps its place beside
    /// that spline and its IDCode.
    pub fn attach_objects_onto(&mut self, lib: &Library, ids: &[(TileKey, i64)], which: Option<(TileKey, i64)>) -> Result<(), &'static str> {
        let mut planned = Vec::new();
        let mut why = "";
        for &(k, id) in ids {
            match self.plan_onto(lib, k, id, which) {
                Ok(p) => planned.push(p),
                Err(e) if why.is_empty() => why = e,
                Err(_) => {}
            }
        }
        if planned.is_empty() {
            return Err(why);
        }
        let Some(doc) = self.doc.as_mut() else { return Err("") };
        self.history.begin(tr("Put on a road", "Поставить на дорогу"));
        // (taking the free object away takes its start points with it: undo brings them back)
        self.history.touch_global(doc);
        let mut placed = Vec::new();
        for (from, onto, sid, u, rec) in planned {
            self.history.touch_tile(doc, from);
            self.history.touch_tile(doc, onto);
            let Some(idx) = doc.tiles.get(&onto).and_then(|t| t.tile.splines.iter().position(|s| s.id == sid && !s.deleted)) else { continue };
            let chain = crate::place::chain_offset_of(doc, &doc.tiles[&onto].tile.splines[idx]);
            let t = doc.tiles.get_mut(&onto).unwrap();
            let mut rec = rec;
            rec.spline_index = idx as i32;
            rec.offset[2] = chain + u;
            let id = rec.id;
            t.tile.spline_attachments.push(rec);
            t.touch_content();
            doc.delete_object(from, id);
            placed.push(Sel::Attached(onto, id));
        }
        self.history.commit();
        if placed.len() == 1 {
            self.select(placed.pop());
        } else {
            self.set_selection(placed);
        }
        Ok(())
    }

    /// Where one free object would stand on `which` (or on the nearest road).
    pub(super) fn plan_onto(&self, lib: &Library, k: TileKey, id: i64, which: Option<(TileKey, i64)>) -> Result<(TileKey, TileKey, i64, f64, omsi_map::SplineAttachment), &'static str> {
        let Some(doc) = self.doc.as_ref() else { return Err("") };
        let Some(o) = doc.object(k, id).cloned() else {
            return Err(tr("Only a free object can be put on a road", "На дорогу можно поставить только свободный объект"));
        };
        if o.parent_id.is_some() {
            return Err(tr("An object hanging on another cannot go onto a road", "Объект, висящий на другом, нельзя поставить на дорогу"));
        }
        let org = tile_origin(k);
        let p = org + DVec2::new(o.pos[0], o.pos[1]);
        let (sk, sid, u, beside, heading, road_z) = if let Some((sk, sid)) = which {
            let Some(s) = doc.spline(sk, sid).filter(|s| !s.deleted) else {
                return Err(tr("The road is gone", "Дороги уже нет"));
            };
            let torg = tile_origin(sk);
            let (u, beside) = selection::on_spline(s, torg, p).unwrap_or((0.0, 0.0));
            let c = omsi_geometry::SplineCurve::from_map(s, torg);
            (sk, sid, u, beside, c.heading_at(u), c.point_at(u).z)
        } else {
            let mut best: Option<(f64, TileKey, i64, f64, f64, f64, f64)> = None;
            for (tk, t) in &doc.tiles {
                let torg = tile_origin(*tk);
                for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                    if (torg + DVec2::new(s.pos[0], s.pos[1]) - p).length() > s.length + 30.0 {
                        continue;
                    }
                    let Some((u, beside)) = selection::on_spline(s, torg, p) else { continue };
                    let c = omsi_geometry::SplineCurve::from_map(s, torg);
                    let d = beside.abs();
                    if d < 30.0 && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, *tk, s.id, u, beside, c.heading_at(u), c.point_at(u).z));
                    }
                }
            }
            let Some((_, sk, sid, u, beside, heading, road_z)) = best else {
                return Err(tr("There is no road within 30 m", "В пределах 30 м нет дороги"));
            };
            (sk, sid, u, beside, heading, road_z)
        };
        let abs = lib.find(&o.file).map(|a| a.abs_height).unwrap_or(false);
        let world_z = if abs { o.pos[2] } else { doc.ground(p) + o.pos[2] };
        let rec = omsi_map::SplineAttachment {
            file: o.file.clone(),
            id: o.id,
            spline_index: -1,
            offset: [beside, world_z - road_z, 0.0],
            rot: [roads::norm_deg(o.rot[0] - heading), o.rot[1], o.rot[2]],
            interval: 0.0,
            range: 0.0,
            tilt: false,
            strings: o.extra.clone(),
            var_parent: o.var_parent,
            rules: o.rules.clone(),
            ..Default::default()
        };
        Ok((k, sk, sid, u, rec))
    }

    /// Free objects in the selection: a spline click can take all of them on.
    pub fn free_selected(&self) -> Vec<(TileKey, i64)> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        self.selection().into_iter().filter_map(|s| match s {
            Sel::Object(k, id) => doc.object(k, id).filter(|o| o.parent_id.is_none()).map(|_| (k, id)),
            _ => None,
        }).collect()
    }

    /// The next click in the view chooses the spline these free objects stand on.
    pub fn arm_attach(&mut self, ids: Vec<(TileKey, i64)>) {
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        self.sample = Some(Sample::Attach);
        self.sample_browser = false;
        self.attach_to = ids;
        self.toast(attach_hint(n));
    }

    /// Start vertex-to-vertex snapping for the selected objects.
    pub fn start_vertex_snap(&mut self) {
        let objs: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| match s {
            Sel::Object(k, id) => Some((k, id)),
            _ => None,
        }).collect();
        if objs.is_empty() {
            self.toast(tr("Select an object first to snap its vertex", "Сначала выберите объект для привязки вершины"));
            return;
        }
        self.cancel_edge_snap();
        self.vertex_snap = Some(VertexSnap {
            objects: objs,
            stage: VertexSnapStage::PickSource,
            hover: None,
        });
        self.toast(tr("Vertex snap: click a source vertex on the selected object (Esc to cancel)", "Привязка вершины: выберите исходную вершину на объекте (Esc для отмены)"));
    }

    /// Cancel the active vertex-to-vertex snapping.
    pub fn cancel_vertex_snap(&mut self) {
        if let Some(snap) = self.vertex_snap.take() {
            match snap.stage {
                VertexSnapStage::PickSource2 { .. } | VertexSnapStage::PickTarget2 { .. } => {
                    self.toast(tr("Vertex snap complete", "Привязка вершины завершена"));
                }
                _ => {
                    self.toast(tr("Vertex snap cancelled", "Привязка вершины отменена"));
                }
            }
        }
    }

    /// Find the nearest vertex to ray (o, d) on candidate objects or road splines.
    pub fn vertex_at_ray(&self, assets: &mut Assets, o: DVec3, d: DVec3, g: Option<DVec3>, target_mode: Option<DVec3>) -> Option<DVec3> {
        let doc = self.doc.as_ref()?;
        let dir = d.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }

        let max_dist = 500.0;
        let mut best_score = f64::MAX;
        let mut best_pt: Option<DVec3> = None;

        let snap_objects = self.vertex_snap.as_ref().map(|s| s.objects.as_slice()).unwrap_or(&[]);
        let ground_dist = g.map(|hit| (hit - o).length());

        let is_occluded = |p: DVec3, along: f64| -> bool {
            if let Some(gd) = ground_dist {
                if along > gd + 3.0 && p.z < g.unwrap().z - 0.5 {
                    return true;
                }
            }
            false
        };

        if target_mode.is_none() {
            // PickSource: only evaluate vertices of the selected objects
            for &(k, id) in snap_objects {
                let verts = Self::object_vertices_for_snap(doc, assets, k, id);
                for v in verts {
                    let to_v = v - o;
                    let t = to_v.dot(dir);
                    if t <= 0.1 || t > max_dist {
                        continue;
                    }
                    if is_occluded(v, t) {
                        continue;
                    }
                    let dist = (to_v - dir * t).length();
                    let ang = dist / t;
                    if ang < 0.045 {
                        let score = ang + (t / 100.0) * 0.015;
                        if score < best_score {
                            best_score = score;
                            best_pt = Some(v);
                        }
                    }
                }
            }
        } else {
            let anchor = target_mode.unwrap();
            let is_source2 = matches!(self.vertex_snap.as_ref().map(|s| s.stage), Some(VertexSnapStage::PickSource2 { .. }));

            if is_source2 {
                // PickSource2: evaluate vertices of selected objects, excluding points near anchor
                for &(k, id) in snap_objects {
                    let verts = Self::object_vertices_for_snap(doc, assets, k, id);
                    for v in verts {
                        if (v - anchor).length() < 0.02 {
                            continue;
                        }
                        let to_v = v - o;
                        let t = to_v.dot(dir);
                        if t <= 0.1 || t > max_dist {
                            continue;
                        }
                        if is_occluded(v, t) {
                            continue;
                        }
                        let dist = (to_v - dir * t).length();
                        let ang = dist / t;
                        if ang < 0.045 {
                            let score = ang + (t / 100.0) * 0.015;
                            if score < best_score {
                                best_score = score;
                                best_pt = Some(v);
                            }
                        }
                    }
                }
            } else {
                // PickTarget / PickTarget2: evaluate candidate object vertices across all tiles
                let extras = FrameExtras { show_technical: self.show_technical || self.tool == Tool::Logic, hide: self.hide, ..Default::default() };
                let unseen = |m: &crate::assets::ObjectModel| m.technical && !extras.show_technical || crate::render::hidden_layer(m, &extras);

                for (k, t) in doc.tiles.iter() {
                    for ob in t.tile.objects.iter().chain(&t.tile.attach_objects) {
                        if snap_objects.iter().any(|(sk, sid)| sk == k && *sid == ob.id) {
                            continue;
                        }
                        let Some(model) = assets.object(&ob.file) else { continue };
                        if unseen(&model) {
                            continue;
                        }
                        let world = doc.object_world(*k, ob, model.abs_height);
                        if (world - o).length() > max_dist + 100.0 {
                            continue;
                        }

                        let verts = Self::object_vertices_for_snap(doc, assets, *k, ob.id);
                        for v in verts {
                            let to_v = v - o;
                            let t = to_v.dot(dir);
                            if t <= 0.1 || t > max_dist {
                                continue;
                            }
                            if is_occluded(v, t) {
                                continue;
                            }
                            let dist = (to_v - dir * t).length();
                            let ang = dist / t;
                            if ang < 0.045 {
                                let score = ang + (t / 100.0) * 0.015;
                                if score < best_score {
                                    best_score = score;
                                    best_pt = Some(v);
                                }
                            }
                        }
                    }
                }

                // Spline endpoints and road vertices
                for (k, t) in doc.tiles.iter() {
                    for sp in t.tile.splines.iter().filter(|s| !s.deleted) {
                        let curve = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                        for pt in [curve.point_at(0.0), curve.end_point()] {
                            let to_v = pt - o;
                            let t = to_v.dot(dir);
                            if t <= 0.1 || t > max_dist {
                                continue;
                            }
                            if is_occluded(pt, t) {
                                continue;
                            }
                            let dist = (to_v - dir * t).length();
                            let ang = dist / t;
                            if ang < 0.045 {
                                let score = ang + (t / 100.0) * 0.015;
                                if score < best_score {
                                    best_score = score;
                                    best_pt = Some(pt);
                                }
                            }
                        }
                    }
                }
            }
        }

        best_pt
    }

    /// Apply the vertex snap translation to the selected objects.
    pub fn apply_vertex_snap(&mut self, assets: &mut Assets, delta: DVec3) {
        let snap_objects = self.vertex_snap.as_ref().map(|s| s.objects.clone()).unwrap_or_default();
        let mut sels = self.selection();
        if sels.is_empty() && !snap_objects.is_empty() {
            sels = snap_objects.iter().map(|&(k, id)| Sel::Object(k, id)).collect();
        }
        if sels.is_empty() || delta.length_squared() < 1e-12 {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let from: Vec<crate::selection::Origin> = sels.iter().filter_map(|s| crate::selection::origin_of(doc, *s)).collect();
        if from.is_empty() {
            return;
        }

        self.history.begin(tr("Snap vertex to vertex", "Привязка вершины к вершине"));
        let moved = crate::selection::transform(doc, &mut self.history, &from, glam::DVec2::ZERO, 0.0, glam::DVec2::new(delta.x, delta.y));

        for s in &moved {
            if let Sel::Object(k, id) = *s {
                self.history.touch_tile(doc, k);
                let (abs, pos_xy) = match doc.tiles.get(&k).and_then(|t| t.tile.objects.iter().chain(&t.tile.attach_objects).find(|o| o.id == id)) {
                    Some(o) => (
                        assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false),
                        [o.pos[0], o.pos[1]],
                    ),
                    None => continue,
                };
                let z_adj = if abs {
                    delta.z
                } else {
                    let p_new = glam::DVec2::new(tile_origin(k).x + pos_xy[0], tile_origin(k).y + pos_xy[1]);
                    let p_old = p_new - glam::DVec2::new(delta.x, delta.y);
                    let ground_old = doc.ground(p_old);
                    let ground_new = doc.ground(p_new);
                    delta.z + (ground_old - ground_new)
                };
                if let Some(o) = doc.object_mut(k, id) {
                    o.parent_id = None;
                    o.pos[2] += z_adj;
                } else if let Some(t) = doc.tiles.get_mut(&k) {
                    if let Some(o) = t.tile.attach_objects.iter_mut().find(|o| o.id == id) {
                        o.parent_id = None;
                        o.pos[2] += z_adj;
                    }
                }
                if let Some(t) = doc.tiles.get_mut(&k) {
                    t.touch_content();
                }
            }
        }

        self.selected = moved.first().copied();
        self.also = moved.into_iter().skip(1).collect();
        self.history.commit();
    }

    /// Apply rotation around a pivot point (in 2D world coords) to the selected objects.
    pub fn apply_vertex_snap_rotation(&mut self, assets: &mut Assets, pivot: DVec2, deg: f64) {
        if deg.abs() < 1e-4 {
            return;
        }
        let snap_objects = self.vertex_snap.as_ref().map(|s| s.objects.clone()).unwrap_or_default();
        let mut sels = self.selection();
        if sels.is_empty() && !snap_objects.is_empty() {
            sels = snap_objects.iter().map(|&(k, id)| Sel::Object(k, id)).collect();
        }
        if sels.is_empty() {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let from: Vec<crate::selection::Origin> = sels.iter().filter_map(|s| crate::selection::origin_of(doc, *s)).collect();
        if from.is_empty() {
            return;
        }

        self.history.begin(tr("Align vertex angle", "Выровнять угол вершины"));
        let moved = crate::selection::transform(doc, &mut self.history, &from, pivot, deg, glam::DVec2::ZERO);

        for s in &moved {
            if let Sel::Object(k, id) = *s {
                self.history.touch_tile(doc, k);
                let (abs, pos_xy) = match doc.tiles.get(&k).and_then(|t| t.tile.objects.iter().chain(&t.tile.attach_objects).find(|o| o.id == id)) {
                    Some(o) => (
                        assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false),
                        [o.pos[0], o.pos[1]],
                    ),
                    None => continue,
                };
                let z_adj = if abs {
                    0.0
                } else {
                    let p_new = glam::DVec2::new(tile_origin(k).x + pos_xy[0], tile_origin(k).y + pos_xy[1]);
                    let p_old = from.iter().find(|o| o.sel == Sel::Object(k, id)).map(|o| o.pos).unwrap_or(p_new);
                    let ground_old = doc.ground(p_old);
                    let ground_new = doc.ground(p_new);
                    ground_old - ground_new
                };
                if let Some(o) = doc.object_mut(k, id) {
                    o.pos[2] += z_adj;
                } else if let Some(t) = doc.tiles.get_mut(&k) {
                    if let Some(o) = t.tile.attach_objects.iter_mut().find(|o| o.id == id) {
                        o.pos[2] += z_adj;
                    }
                }
                if let Some(t) = doc.tiles.get_mut(&k) {
                    t.touch_content();
                }
            }
        }

        self.selected = moved.first().copied();
        self.also = moved.into_iter().skip(1).collect();
        self.history.commit();
    }

    /// Candidate snap vertices for an object: origin, mesh vertices, helpers, and bounding box corners if no mesh.
    pub fn object_vertices_for_snap(doc: &Document, assets: &mut Assets, k: TileKey, id: i64) -> Vec<DVec3> {
        let Some(o) = doc.tiles.get(&k).and_then(|t| t.tile.objects.iter().chain(&t.tile.attach_objects).find(|o| o.id == id)) else { return Vec::new() };
        let abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false);
        let world = doc.object_world(k, o, abs);
        let pose = crate::place::Pose::of_object(world, o.rot);
        let mut out = Vec::new();
        out.push(world);

        if let Some(model) = assets.object(&o.file) {
            let mut seen = std::collections::HashSet::new();
            for part in &model.parts {
                for &p in &part.mesh.positions {
                    let key = (
                        (p.x * 200.0).round() as i64,
                        (p.y * 200.0).round() as i64,
                        (p.z * 200.0).round() as i64,
                    );
                    if seen.insert(key) {
                        out.push(world + pose.rot.transform_vector3(p).as_dvec3());
                    }
                }
            }
            for (h, _) in &model.helpers {
                let hp = glam::Vec3::new(h[0], h[1], h[2]);
                out.push(world + pose.rot.transform_vector3(hp).as_dvec3());
            }

            // Only fall back to bounding box corners if no mesh vertices exist
            if seen.is_empty() {
                let (lo, hi) = (model.lo, model.hi);
                for x in [lo.x, hi.x] {
                    for y in [lo.y, hi.y] {
                        for z in [lo.z, hi.z] {
                            out.push(world + pose.rot.transform_vector3(glam::Vec3::new(x, y, z)).as_dvec3());
                        }
                    }
                }
            }
        }
        out
    }

    /// Start edge-to-edge snapping for the selected objects.
    pub fn start_edge_snap(&mut self) {
        let objs: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| match s {
            Sel::Object(k, id) => Some((k, id)),
            _ => None,
        }).collect();
        if objs.is_empty() {
            self.toast(tr("Select an object first to align its edge", "Сначала выберите объект для выравнивания ребра"));
            return;
        }
        self.cancel_vertex_snap();
        self.edge_snap = Some(EdgeSnap {
            objects: objs,
            stage: EdgeSnapStage::PickSource,
            hover: None,
        });
        self.toast(tr("Edge snap: click a source edge on the selected object (Esc to cancel)", "Привязка ребра: выберите исходное ребро на объекте (Esc для отмены)"));
    }

    /// Cancel the active edge-to-edge snapping.
    pub fn cancel_edge_snap(&mut self) {
        if self.edge_snap.take().is_some() {
            self.toast(tr("Edge snap cancelled", "Привязка ребра отменена"));
        }
    }

    /// Find the nearest edge to ray (o, d) on candidate objects or road splines.
    pub fn edge_at_ray(&self, assets: &mut Assets, o: DVec3, d: DVec3, g: Option<DVec3>, target_mode: bool) -> Option<([DVec3; 2], DVec3)> {
        let doc = self.doc.as_ref()?;
        let dir = d.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }

        let max_dist = 500.0;
        let mut best_score = f64::MAX;
        let mut best_edge: Option<([DVec3; 2], DVec3)> = None;

        let snap_objects = self.edge_snap.as_ref().map(|s| s.objects.as_slice()).unwrap_or(&[]);
        let ground_dist = g.map(|hit| (hit - o).length());

        if !target_mode {
            // PickSource: evaluate edges of selected objects
            for &(k, id) in snap_objects {
                let edges = Self::object_edges_for_snap(doc, assets, k, id);
                for e in edges {
                    if let Some((lat, along, p)) = ray_near_edge(o, dir, e[0], e[1]) {
                        if along <= 0.1 || along > max_dist {
                            continue;
                        }
                        let ang = lat / along;
                        if ang > 0.045 {
                            continue;
                        }
                        let score = ang + (along / 100.0) * 0.015;
                        if score < best_score {
                            best_score = score;
                            best_edge = Some((e, p));
                        }
                    }
                }
            }
        } else {
            // PickTarget: evaluate other visible objects and road splines
            let extras = FrameExtras { show_technical: self.show_technical || self.tool == Tool::Logic, hide: self.hide, ..Default::default() };
            let unseen = |m: &crate::assets::ObjectModel| m.technical && !extras.show_technical || crate::render::hidden_layer(m, &extras);

            // 1. Evaluate candidate objects across all tiles
            for (k, t) in doc.tiles.iter() {
                for ob in t.tile.objects.iter().chain(&t.tile.attach_objects) {
                    if snap_objects.iter().any(|(sk, sid)| sk == k && *sid == ob.id) {
                        continue;
                    }
                    let Some(model) = assets.object(&ob.file) else { continue };
                    if unseen(&model) {
                        continue;
                    }
                    let world = doc.object_world(*k, ob, model.abs_height);
                    if (world - o).length() > max_dist + 100.0 {
                        continue;
                    }

                    let edges = Self::object_edges_for_snap(doc, assets, *k, ob.id);
                    for e in edges {
                        if let Some((lat, along, p)) = ray_near_edge(o, dir, e[0], e[1]) {
                            if along <= 0.1 || along > max_dist {
                                continue;
                            }
                            if let Some(gd) = ground_dist {
                                if along > gd + 3.0 && p.z < g.unwrap().z - 0.5 {
                                    continue;
                                }
                            }
                            let ang = lat / along;
                            if ang > 0.045 {
                                continue;
                            }
                            let score = ang + (along / 100.0) * 0.015;
                            if score < best_score {
                                best_score = score;
                                best_edge = Some((e, p));
                            }
                        }
                    }
                }
            }

            // 2. Road splines (centerline and curb edges)
            for (k, t) in doc.tiles.iter() {
                for sp in t.tile.splines.iter().filter(|s| !s.deleted) {
                    let curve = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                    let step = 8.0f64;
                    let n = (sp.length / step).ceil().max(1.0) as usize;
                    let (sx0, sx1) = assets.spline(&sp.file).map(|m| {
                        let (x0, x1, _, _) = m.surface_span();
                        if sp.mirror { (-(x1 as f64), -(x0 as f64)) } else { (x0 as f64, x1 as f64) }
                    }).unwrap_or((0.0, 0.0));
                    let has_width = (sx1 - sx0).abs() > 0.05;

                    for i in 0..n {
                        let s0 = sp.length * i as f64 / n as f64;
                        let s1 = sp.length * (i + 1) as f64 / n as f64;
                        let p0 = curve.point_at(s0);
                        let p1 = curve.point_at(s1);

                        // Centerline segment
                        if let Some((lat, along, p)) = ray_near_edge(o, dir, p0, p1) {
                            if along > 0.1 && along <= max_dist {
                                if let Some(gd) = ground_dist {
                                    if along > gd + 3.0 && p.z < g.unwrap().z - 0.5 {
                                        continue;
                                    }
                                }
                                let ang = lat / along;
                                if ang <= 0.045 {
                                    let score = ang + (along / 100.0) * 0.015;
                                    if score < best_score {
                                        best_score = score;
                                        best_edge = Some(([p0, p1], p));
                                    }
                                }
                            }
                        }

                        if has_width {
                            let h0 = curve.heading_at(s0).to_radians();
                            let h1 = curve.heading_at(s1).to_radians();
                            let r0 = DVec3::new(h0.cos(), -h0.sin(), 0.0);
                            let r1 = DVec3::new(h1.cos(), -h1.sin(), 0.0);
                            let left_0 = p0 + r0 * sx0;
                            let left_1 = p1 + r1 * sx0;
                            let right_0 = p0 + r0 * sx1;
                            let right_1 = p1 + r1 * sx1;

                            if let Some((lat, along, p)) = ray_near_edge(o, dir, left_0, left_1) {
                                if along > 0.1 && along <= max_dist {
                                    if let Some(gd) = ground_dist {
                                        if along > gd + 3.0 && p.z < g.unwrap().z - 0.5 {
                                            continue;
                                        }
                                    }
                                    let ang = lat / along;
                                    if ang <= 0.045 {
                                        let score = ang + (along / 100.0) * 0.015;
                                        if score < best_score {
                                            best_score = score;
                                            best_edge = Some(([left_0, left_1], p));
                                        }
                                    }
                                }
                            }
                            if let Some((lat, along, p)) = ray_near_edge(o, dir, right_0, right_1) {
                                if along > 0.1 && along <= max_dist {
                                    if let Some(gd) = ground_dist {
                                        if along > gd + 3.0 && p.z < g.unwrap().z - 0.5 {
                                            continue;
                                        }
                                    }
                                    let ang = lat / along;
                                    if ang <= 0.045 {
                                        let score = ang + (along / 100.0) * 0.015;
                                        if score < best_score {
                                            best_score = score;
                                            best_edge = Some(([right_0, right_1], p));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        best_edge
    }

    /// Apply edge-to-edge alignment (rotation and translation) to the selected objects.
    pub fn apply_edge_snap(
        &mut self,
        assets: &mut Assets,
        source: [DVec3; 2],
        target: [DVec3; 2],
        target_hit: DVec3,
        shift: bool,
    ) {
        let snap_objects = self.edge_snap.as_ref().map(|s| s.objects.clone()).unwrap_or_default();
        let mut sels = self.selection();
        if sels.is_empty() && !snap_objects.is_empty() {
            sels = snap_objects.iter().map(|&(k, id)| Sel::Object(k, id)).collect();
        }
        if sels.is_empty() {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let from: Vec<crate::selection::Origin> = sels.iter().filter_map(|s| crate::selection::origin_of(doc, *s)).collect();
        if from.is_empty() {
            return;
        }

        let d0 = (target_hit - target[0]).length();
        let d1 = (target_hit - target[1]).length();
        let snap_p = if d0 < 1.0 {
            target[0]
        } else if d1 < 1.0 {
            target[1]
        } else {
            target_hit
        };

        let u_a = (source[1] - source[0]).truncate();
        let u_b = (target[1] - target[0]).truncate();

        let deg = if u_a.length_squared() < 1e-6 || u_b.length_squared() < 1e-6 {
            0.0
        } else {
            let h_a = roads::heading_of(u_a);
            let h_b = roads::heading_of(u_b);
            let diff1 = (h_b - h_a + 540.0).rem_euclid(360.0) - 180.0;
            let diff2 = (h_b + 180.0 - h_a + 540.0).rem_euclid(360.0) - 180.0;
            if diff1.abs() <= diff2.abs() {
                diff1
            } else {
                diff2
            }
        };

        let pivot = source[0].truncate();
        let delta_xy = (snap_p - source[0]).truncate();
        let delta_z = if shift { 0.0 } else { snap_p.z - source[0].z };

        self.history.begin(tr("Snap edge to edge", "Привязка ребра к ребру"));
        let moved = crate::selection::transform(doc, &mut self.history, &from, pivot, deg, delta_xy);

        for s in &moved {
            if let Sel::Object(k, id) = *s {
                self.history.touch_tile(doc, k);
                let (abs, pos_xy) = match doc.tiles.get(&k).and_then(|t| t.tile.objects.iter().chain(&t.tile.attach_objects).find(|o| o.id == id)) {
                    Some(o) => (
                        assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false),
                        [o.pos[0], o.pos[1]],
                    ),
                    None => continue,
                };
                let z_adj = if abs {
                    delta_z
                } else {
                    let p_new = glam::DVec2::new(tile_origin(k).x + pos_xy[0], tile_origin(k).y + pos_xy[1]);
                    let p_old = from.iter().find(|o| o.sel == Sel::Object(k, id)).map(|o| o.pos).unwrap_or(p_new - delta_xy);
                    let ground_old = doc.ground(p_old);
                    let ground_new = doc.ground(p_new);
                    delta_z + (ground_old - ground_new)
                };
                if let Some(o) = doc.object_mut(k, id) {
                    o.parent_id = None;
                    o.pos[2] += z_adj;
                } else if let Some(t) = doc.tiles.get_mut(&k) {
                    if let Some(o) = t.tile.attach_objects.iter_mut().find(|o| o.id == id) {
                        o.parent_id = None;
                        o.pos[2] += z_adj;
                    }
                }
                if let Some(t) = doc.tiles.get_mut(&k) {
                    t.touch_content();
                }
            }
        }

        self.selected = moved.first().copied();
        self.also = moved.into_iter().skip(1).collect();
        self.history.commit();
    }

    /// Candidate snap edges for an object: mesh edges, or 12 bounding box edges if no mesh exists.
    pub fn object_edges_for_snap(doc: &Document, assets: &mut Assets, k: TileKey, id: i64) -> Vec<[DVec3; 2]> {
        let Some(o) = doc.tiles.get(&k).and_then(|t| t.tile.objects.iter().chain(&t.tile.attach_objects).find(|o| o.id == id)) else { return Vec::new() };
        let abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false);
        let world = doc.object_world(k, o, abs);
        let pose = crate::place::Pose::of_object(world, o.rot);
        let mut out = Vec::new();

        if let Some(model) = assets.object(&o.file) {
            // Add mesh edges from all parts
            let mut mesh_edges = Vec::with_capacity(32768);
            let mut seen_edges = std::collections::HashSet::with_capacity(32768);

            for (part_idx, part) in model.parts.iter().enumerate() {
                let pos = &part.mesh.positions;
                let indices = &part.mesh.indices;
                if indices.len() >= 3 {
                    for tri in indices.chunks_exact(3) {
                        let idxs = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                        if idxs[0] < pos.len() && idxs[1] < pos.len() && idxs[2] < pos.len() {
                            let pairs = [(idxs[0], idxs[1]), (idxs[1], idxs[2]), (idxs[2], idxs[0])];
                            for (a, b) in pairs {
                                let key = (part_idx, if a < b { (a, b) } else { (b, a) });
                                if seen_edges.insert(key) {
                                    let pa = world + pose.rot.transform_vector3(pos[a]).as_dvec3();
                                    let pb = world + pose.rot.transform_vector3(pos[b]).as_dvec3();
                                    if (pa - pb).length_squared() > 1e-4 {
                                        mesh_edges.push([pa, pb]);
                                    }
                                }
                                if mesh_edges.len() >= 200_000 {
                                    break;
                                }
                            }
                        }
                        if mesh_edges.len() >= 200_000 {
                            break;
                        }
                    }
                }
                if mesh_edges.len() >= 200_000 {
                    break;
                }
            }

            if !mesh_edges.is_empty() {
                out.extend(mesh_edges);
            } else {
                // Fall back to the 12 bounding box edges ONLY if the model has no triangle mesh
                let (lo, hi) = (model.lo, model.hi);
                let corner = |x: f32, y: f32, z: f32| -> DVec3 {
                    world + pose.rot.transform_vector3(glam::Vec3::new(x, y, z)).as_dvec3()
                };

                let c000 = corner(lo.x, lo.y, lo.z);
                let c100 = corner(hi.x, lo.y, lo.z);
                let c110 = corner(hi.x, hi.y, lo.z);
                let c010 = corner(lo.x, hi.y, lo.z);

                let c001 = corner(lo.x, lo.y, hi.z);
                let c101 = corner(hi.x, lo.y, hi.z);
                let c111 = corner(hi.x, hi.y, hi.z);
                let c011 = corner(lo.x, hi.y, hi.z);

                // 4 bottom edges
                out.push([c000, c100]);
                out.push([c100, c110]);
                out.push([c110, c010]);
                out.push([c010, c000]);

                // 4 top edges
                out.push([c001, c101]);
                out.push([c101, c111]);
                out.push([c111, c011]);
                out.push([c011, c001]);

                // 4 vertical pillar edges
                out.push([c000, c001]);
                out.push([c100, c101]);
                out.push([c110, c111]);
                out.push([c010, c011]);
            }
        }
        out
    }

    /// Take a `[splineAttachement]` record off its road: it becomes a free object where its
    /// first copy stood, keeping its IDCode. A record of several copies becomes one object.
    pub fn detach_attachment(&mut self, k: TileKey, id: i64) -> Result<(), &'static str> {
        let Some(doc) = self.doc.as_ref() else { return Err("") };
        let Some(a) = doc.attachment(k, id).cloned() else {
            return Err(tr("The object is gone", "Объекта уже нет"));
        };
        let Some(first) = selection::attachment_first(doc, k, id) else {
            return Err(tr("It stands on no road", "Он не стоит на дороге"));
        };
        let world = first.pose.pos;
        let tk = crate::doc::tile_of(world.truncate());
        if !doc.tiles.contains_key(&tk) {
            return Err(tr("There is no tile there", "Там нет тайла"));
        }
        let torg = tile_origin(tk);
        let z = world.z - doc.ground(world.truncate());
        let o = MapObject {
            file: a.file.clone(),
            id: a.id,
            pos: [world.x - torg.x, world.y - torg.y, z],
            rot: [crate::selection::attachment_world_rot(doc, k, &a), a.rot[1], a.rot[2]],
            flag: a.strings.len() as i32,
            extra: a.strings.clone(),
            var_parent: a.var_parent,
            rules: a.rules.clone(),
            ..Default::default()
        };
        let Some(doc) = self.doc.as_mut() else { return Err("") };
        self.history.begin(tr("Take off the spline", "Снять со сплайна"));
        self.history.touch_tile(doc, k);
        self.history.touch_tile(doc, tk);
        // (what hangs on its IDCode keeps hanging on it: the free object has the same IDCode)
        if let Some(t) = doc.tiles.get_mut(&k) {
            t.tile.spline_attachments.retain(|x| x.id != id);
            t.touch_content();
        }
        if let Some(t) = doc.tiles.get_mut(&tk) {
            t.tile.objects.push(o);
            t.touch_content();
        }
        self.history.commit();
        self.select(Some(Sel::Object(tk, id)));
        Ok(())
    }

    /// A record's place on its road and the shape of its row, as the properties panel changes
    /// them (one step while a number is dragged).
    pub fn edit_attachment(&mut self, k: TileKey, id: i64, f: impl FnOnce(&mut omsi_map::SplineAttachment)) {
        self.begin_panel_step(tr("Edit object", "Изменение объекта"));
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.touch_tile(doc, k);
        if let Some(a) = doc.attachment_mut(k, id) {
            f(a);
        }
        if let Some(t) = doc.tiles.get_mut(&k) {
            t.touch_content();
        }
    }

    /// Object `id` takes its state from object `parent` (`[varparent]`: a signal head from
    /// its crossing's light program, a stop's display from its stop), or from none.
    pub fn set_var_parent(&mut self, k: TileKey, id: i64, parent: Option<i64>) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(if parent.is_some() { tr("Link to an object", "Связать с объектом") } else { tr("Unlink", "Отвязать") });
        self.history.touch_tile(doc, k);
        if let Some(o) = selection::any_object_mut(doc, k, id) {
            o.var_parent = parent;
        } else if let Some(a) = doc.attachment_mut(k, id) {
            a.var_parent = parent;
        }
        if let Some(t) = doc.tiles.get_mut(&k) {
            t.touch_content();
        }
        self.history.commit();
    }

    /// The object clicked while linking: `id` takes its state from it, unless that would
    /// close a ring (it takes its own state, through others, from `id`).
    pub(super) fn link_to(&mut self, k: TileKey, id: i64, parent: i64) {
        if self.link_rings(id, parent) {
            self.toast(tr("That object already takes its state from this one", "Тот объект сам берёт состояние от этого"));
            return;
        }
        self.set_var_parent(k, id, Some(parent));
        self.toast(tr("Linked", "Связано"));
    }

    /// Whether `id` taking its state from `parent` would close a ring: `parent` already takes
    /// its state, through others, from `id`.
    pub(super) fn link_rings(&self, id: i64, parent: i64) -> bool {
        let Some(doc) = self.doc.as_ref() else { return false };
        let mut at = Some(parent);
        for _ in 0..64 {
            match at {
                Some(p) if p == id => return true,
                Some(p) => at = selection::var_parent_of(doc, p),
                None => break,
            }
        }
        false
    }

    /// Every one of these takes its state from `parent` (`[varparent]`), as one step: a
    /// selection of signal heads on one crossing, of stop displays on one stop. The ones the
    /// link would close a ring on, and `parent` itself, are left as they are.
    pub fn link_many_to(&mut self, many: &[(TileKey, i64)], parent: i64) {
        let take: Vec<(TileKey, i64)> = many.iter().copied().filter(|(_, id)| *id != parent && !self.link_rings(*id, parent)).collect();
        if take.is_empty() {
            self.toast(tr("That object already takes its state from this one", "Тот объект сам берёт состояние от этого"));
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let n = take.len();
        self.history.begin(tr("Link to an object", "Связать с объектом"));
        for (k, id) in take {
            self.history.touch_tile(doc, k);
            if let Some(o) = selection::any_object_mut(doc, k, id) {
                o.var_parent = Some(parent);
            } else if let Some(a) = doc.attachment_mut(k, id) {
                a.var_parent = Some(parent);
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
        self.history.commit();
        self.toast(format!("{} {n}", tr("Linked", "Связано")));
    }

    /// Every one of these forgets the object it takes its state from (`[varparent]`), as one
    /// step.
    pub fn unlink_many(&mut self, many: &[(TileKey, i64)]) {
        let linked: Vec<(TileKey, i64)> = match self.doc.as_ref() {
            Some(doc) => many.iter().copied().filter(|(k, id)| crate::selection::state_holder(doc, *k, *id).and_then(|(_, p, _)| p).is_some()).collect(),
            None => return,
        };
        if linked.is_empty() {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Unlink", "Отвязать"));
        for (k, id) in linked {
            self.history.touch_tile(doc, k);
            if let Some(o) = selection::any_object_mut(doc, k, id) {
                o.var_parent = None;
            } else if let Some(a) = doc.attachment_mut(k, id) {
                a.var_parent = None;
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
        self.history.commit();
    }

    /// Which light of its parent's program a signal head shows (its first label).
    pub fn set_light_index(&mut self, k: TileKey, id: i64, light: usize) {
        self.set_light_indexes(&[(k, id)], light);
    }

    /// The same light, on every one of these heads, as one step.
    pub fn set_light_indexes(&mut self, heads: &[(TileKey, i64)], light: usize) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Signal head's light", "Сигнал светофора"));
        for (k, id) in heads {
            self.history.touch_tile(doc, *k);
            if let Some(o) = selection::any_object_mut(doc, *k, *id) {
                match o.extra.first_mut() {
                    Some(l) => *l = light.to_string(),
                    None => o.extra.push(light.to_string()),
                }
                o.flag = o.flag.max(o.extra.len() as i32);
            } else if let Some(a) = doc.attachment_mut(*k, *id) {
                match a.strings.first_mut() {
                    Some(l) => *l = light.to_string(),
                    None => a.strings.push(light.to_string()),
                }
            }
            if let Some(t) = doc.tiles.get_mut(k) {
                t.touch_content();
            }
        }
        self.history.commit();
    }

    /// The rules of an object's or a spline's paths (one step while a number is dragged).
    pub fn set_rules(&mut self, sel: Sel, rules: Vec<omsi_map::MapRule>) {
        self.begin_panel_step(tr("Path rules", "Правила путей"));
        let Some(doc) = self.doc.as_mut() else { return };
        let k = match sel {
            Sel::Object(k, _) | Sel::Spline(k, _) | Sel::Attached(k, _) => k,
        };
        self.history.touch_tile(doc, k);
        match sel {
            Sel::Object(k, id) => {
                if let Some(o) = selection::any_object_mut(doc, k, id) {
                    o.rules = rules;
                }
            }
            Sel::Spline(k, id) => {
                if let Some(s) = doc.tiles.get_mut(&k).and_then(|t| t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted)) {
                    s.rules = rules;
                }
            }
            Sel::Attached(k, id) => {
                if let Some(a) = doc.attachment_mut(k, id) {
                    a.rules = rules;
                }
            }
        }
        doc.tiles.get_mut(&k).map(|t| t.touch_content());
    }

    /// An object of the map made one of the type `file` (the crossing editor's copy), in one
    /// step of the history.
    pub fn set_object_file(&mut self, k: TileKey, id: i64, file: &str) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Another crossing file", "Другой файл перекрёстка"));
        self.history.touch_tile(doc, k);
        if let Some(o) = selection::any_object_mut(doc, k, id) {
            if o.file != file {
                o.file = file.to_string();
            }
        }
        doc.tiles.get_mut(&k).map(|t| t.touch_content());
        self.history.commit();
    }

    /// The selected objects made ones of the type `file`, where they stand.
    pub fn replace_selected_objects(&mut self, file: &str) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Replace objects", "Замена объектов"));
        for s in &sels {
            if let Sel::Attached(k, id) = *s {
                self.history.touch_tile(doc, k);
                if let Some(a) = doc.attachment_mut(k, id) {
                    a.file = file.to_string();
                }
                doc.tiles.get_mut(&k).map(|t| t.touch_content());
                continue;
            }
            let Sel::Object(k, id) = *s else { continue };
            self.history.touch_tile(doc, k);
            if let Some(o) = selection::any_object_mut(doc, k, id) {
                o.file = file.to_string();
            }
            doc.tiles.get_mut(&k).map(|t| t.touch_content());
        }
        self.history.commit();
    }

    /// Every object (or spline) of the type `from` made one of `to`, in one step. How many.
    pub fn replace_everywhere(&mut self, from: &str, to: &str, splines: bool) -> usize {
        let Some(doc) = self.doc.as_mut() else { return 0 };
        self.history.begin(if splines { tr("Change road type", "Смена типа дороги") } else { tr("Replace objects", "Замена объектов") });
        let mut n = 0;
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            let t = &doc.tiles[&k];
            let here = if splines { t.tile.splines.iter().filter(|s| !s.deleted && s.file.eq_ignore_ascii_case(from)).count() } else { t.tile.objects.iter().chain(t.tile.attach_objects.iter()).filter(|o| o.file.eq_ignore_ascii_case(from)).count() };
            if here == 0 {
                continue;
            }
            self.history.touch_tile(doc, k);
            let t = doc.tiles.get_mut(&k).unwrap();
            if splines {
                for s in t.tile.splines.iter_mut().filter(|s| !s.deleted && s.file.eq_ignore_ascii_case(from)) {
                    s.file = to.to_string();
                }
            } else {
                for o in t.tile.objects.iter_mut().chain(t.tile.attach_objects.iter_mut()).filter(|o| o.file.eq_ignore_ascii_case(from)) {
                    o.file = to.to_string();
                }
            }
            t.touch_content();
            n += here;
        }
        self.history.commit();
        n
    }

    /// Height and gradient at one end of a spline (the properties); the neighbour linked
    /// there follows. Kept open as one step while a number is dragged.
    pub fn set_spline_end(&mut self, k: TileKey, id: i64, at_end: bool, z: Option<f64>, g: Option<f64>) {
        self.heading_drag = None;
        self.heading_shown = None;
        self.begin_panel_step(tr("Edit road", "Изменение дороги"));
        let Some(doc) = self.doc.as_mut() else { return };
        selection::touch_spline(&mut self.history, doc, k, id);
        reshape::set_end(doc, k, id, at_end, z, g);
    }

    /// A road's length and radius by numbers: its start stays. Whatever is linked on after it
    /// moves with the end, turned by however much the end's direction changed, and keeps its
    /// own length, radius and gradients.
    pub(super) fn set_spline_shape(&mut self, _assets: &mut Assets, k: TileKey, id: i64, length: f64, radius: f64) {
        self.heading_drag = None;
        self.heading_shown = None;
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id).cloned() else { return };
        if (s.length - length).abs() < 1e-9 && (s.radius - radius).abs() < 1e-9 {
            return;
        }
        let org = tile_origin(k);
        let old = omsi_geometry::SplineCurve::from_map(&s, org);
        let old_end = old.end_point();
        let old_h = old.heading_at(s.length);
        let mut built = s.clone();
        built.length = length;
        built.radius = radius;
        let c = omsi_geometry::SplineCurve::from_map(&built, org);
        let new_end = c.end_point();
        let new_h = c.heading_at(length);
        self.begin_panel_step(tr("Edit road", "Изменение дороги"));
        let Some(doc) = self.doc.as_mut() else { return };
        selection::touch_spline(&mut self.history, doc, k, id);
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(x) = t.tile.splines.iter_mut().find(|x| x.id == id && !x.deleted) {
                x.length = length;
                x.radius = radius;
            }
            t.touch_content();
        }
        self.relay(id, old_end, old_h, new_end, new_h);
    }

    /// Move the splines linked on after `id` from the joint `from` (leaving at `from_h`) to `to`.
    pub(super) fn relay(&mut self, id: i64, from: DVec3, from_h: f64, to: DVec3, to_h: f64) {
        let Some(doc) = self.doc.as_mut() else { return };
        for (k, sid) in reshape::chain_after(doc, id) {
            selection::touch_spline(&mut self.history, doc, k, sid);
        }
        reshape::shift_chain(doc, id, from, from_h, to, to_h);
    }

    /// Where one end of a spline is, and the heading the road runs there.
    pub(super) fn end_pose(&self, k: TileKey, id: i64, at_end: bool) -> Option<(DVec3, f64)> {
        let s = self.doc.as_ref()?.spline(k, id)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        Some(if at_end { (c.end_point(), c.heading_at(s.length)) } else { (c.point_at(0.0), c.heading_at(0.0)) })
    }

    /// The cut where a spline meets the one before it, as OMSI sets it when that spline is
    /// turned: the previous piece's end and this piece's start.
    pub(super) fn miter_if_one_spline(&mut self) {
        let sels = self.selection();
        let [Sel::Spline(k, id)] = sels[..] else { return };
        self.miter_start(k, id);
    }

    pub(super) fn miter_start(&mut self, k: TileKey, id: i64) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id) else { return };
        let prev_id = s.prev_id;
        if prev_id == 0 {
            return;
        }
        let this_h = s.heading;
        let Some((pk, prev)) = doc.find_spline(prev_id) else { return };
        let arrive = {
            let c = omsi_geometry::SplineCurve::from_map(prev, tile_origin(pk));
            if prev.next_id == id {
                c.heading_at(prev.length)
            } else if prev.prev_id == id {
                roads::norm_deg(c.heading_at(0.0) + 180.0)
            } else {
                return;
            }
        };
        let (skew_end, skew_start) = roads::joint_skew(this_h - arrive);
        let Some(doc) = self.doc.as_mut() else { return };
        selection::touch_spline(&mut self.history, doc, pk, prev_id);
        selection::touch_spline(&mut self.history, doc, k, id);
        if let Some(t) = doc.tiles.get_mut(&pk) {
            if let Some(p) = t.tile.splines.iter_mut().find(|s| s.id == prev_id && !s.deleted) {
                p.skew_end = skew_end;
            }
            t.touch_content();
        }
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
                s.skew_start = skew_start;
            }
            t.touch_content();
        }
    }

    /// A spline's skew at its ends and how it cuts the ground (0: not, 1: under it, 2–4: the
    /// hole held at the end, the start, both: `[spline_terrain_align_2]`).
    pub fn set_spline_extra(&mut self, k: TileKey, id: i64, skew_start: f64, skew_end: f64, ground: u8) {
        self.begin_panel_step(tr("Edit road", "Изменение дороги"));
        let Some(doc) = self.doc.as_mut() else { return };
        selection::touch_spline(&mut self.history, doc, k, id);
        let Some(t) = doc.tiles.get_mut(&k) else { return };
        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
            s.skew_start = skew_start;
            s.skew_end = skew_end;
            s.terrain_align_flag = ground == 1;
            s.terrain_align = (ground >= 2).then_some(ground as f64);
        }
        t.touch_content();
    }

    /// Turn one end of a road so it runs at `heading` (degrees, clockwise from north). The end
    /// stays where it is and the road bends to it. The pieces linked on after that end turn
    /// with it and keep their own length and radius. Each move of the number is fitted from
    /// the road as the drag began.
    pub(super) fn set_spline_heading(&mut self, _assets: &mut Assets, k: TileKey, id: i64, at_end: bool, heading: f64) {
        let continuing = self.panel_step && self.history.is_open() && self.heading_drag.as_ref().is_some_and(|d| d.key == k && d.id == id && d.at_end == at_end);
        if continuing {
            self.restore_heading_drag();
        } else {
            self.heading_drag = None;
        }
        let before = at_end.then(|| self.end_pose(k, id, true)).flatten();
        let Some(doc) = self.doc.as_ref() else { return };
        let turned = reshape::turn_this(doc, k, id, at_end, heading);
        let plan = match turned {
            Ok(p) => p,
            Err(e) => {
                self.toast(e);
                if let Some(plan) = self.heading_drag.as_ref().map(|d| d.last.clone()) {
                    self.begin_panel_step(tr("Edit road", "Изменение дороги"));
                    self.apply_plan(&plan);
                }
                return;
            }
        };
        if plan.pieces.is_empty() {
            return;
        }
        let link = doc.spline(k, id).map(|s| if at_end { s.next_id } else { s.prev_id }).unwrap_or(0);
        if self.heading_drag.is_none() {
            let mut tiles = reshape::tiles_of(doc, &plan);
            if at_end {
                for (tk, _) in reshape::chain_after(doc, id) {
                    tiles.push(tk);
                }
            }
            tiles.sort();
            tiles.dedup();
            let saved: Vec<(TileKey, Vec<omsi_map::MapSpline>)> = tiles.iter().filter_map(|t| doc.tiles.get(t).map(|tile| (*t, tile.tile.splines.clone()))).collect();
            self.heading_drag = Some(HeadingDrag { key: k, id, at_end, tiles: saved, end_id: id, last: plan.clone() });
        }
        self.begin_panel_step(tr("Edit road", "Изменение дороги"));
        self.apply_plan(&plan);
        let end_id = self.heading_piece(k, id, at_end, link);
        if let (true, Some((from, from_h)), Some((to, to_h))) = (at_end, before, self.end_pose(k, end_id, true)) {
            self.relay(end_id, from, from_h, to, to_h);
        }
        if let Some(d) = &mut self.heading_drag {
            d.end_id = end_id;
            d.last = plan;
        }
    }

    /// Put back the roads a heading drag started from.
    pub(super) fn restore_heading_drag(&mut self) {
        let Some(drag) = &self.heading_drag else { return };
        let tiles = drag.tiles.clone();
        let Some(doc) = self.doc.as_mut() else { return };
        for (k, splines) in tiles {
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.tile.splines = splines;
                t.touch_content();
            }
        }
    }

    /// The piece of a bend that now holds the end that was turned (`link`: what was joined
    /// there before the bend was cut into pieces).
    pub(super) fn heading_piece(&self, k: TileKey, id: i64, at_end: bool, link: i64) -> i64 {
        let Some(doc) = self.doc.as_ref() else { return id };
        let mut cur = id;
        for _ in 0..64 {
            let Some(s) = doc.spline(k, cur) else { break };
            let n = if at_end { s.next_id } else { s.prev_id };
            if n == 0 || n == link {
                break;
            }
            let Some((nk, next)) = doc.find_spline(n) else { break };
            if nk != k {
                break;
            }
            let back = if at_end { next.prev_id } else { next.next_id };
            if back != cur {
                break;
            }
            cur = n;
        }
        cur
    }

    /// A road's cant (%) at one end; the road joined there follows.
    pub fn set_spline_cant(&mut self, k: TileKey, id: i64, at_end: bool, cant: f64) {
        self.heading_drag = None;
        self.heading_shown = None;
        self.begin_panel_step(tr("Edit road", "Изменение дороги"));
        let Some(doc) = self.doc.as_mut() else { return };
        selection::touch_spline(&mut self.history, doc, k, id);
        reshape::set_cant(doc, k, id, at_end, cant);
    }
}
