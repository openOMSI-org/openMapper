//! Junctions and the ground under them.

use super::*;

impl Editor {
    // ------------------------------------------------------------ junctions and ground

    /// Learn the types of what is selected, as their models come in.
    pub(super) fn learn(&mut self, assets: &mut Assets) {
        let Some(doc) = self.doc.as_ref() else { return };
        let sels = self.selection();
        if sels.len() > 5000 {
            return;
        }
        let mut splines: Vec<String> = Vec::new();
        for s in &sels {
            match *s {
                Sel::Object(k, id) => {
                    let Some(o) = doc.object(k, id) else { continue };
                    let key = o.file.to_lowercase();
                    if !self.known_helpers.contains_key(&key) {
                        if let Some(m) = assets.object(&o.file) {
                            self.known_helpers.insert(key.clone(), (m.abs_height, m.helpers.iter().map(|h| h.0).collect()));
                        }
                    }
                    // (and the roads it holds)
                    if let Some((abs, h)) = self.known_helpers.get(&key).filter(|h| !h.1.is_empty()) {
                        for a in selection::arms_of(doc, &selection::helper_points(doc, k, id, *abs, h)) {
                            if let Some((ak, aid, _)) = selection::free_end_at(doc, a.pos.truncate()) {
                                if let Some(sp) = doc.spline(ak, aid) {
                                    splines.push(sp.file.clone());
                                }
                            }
                        }
                    }
                }
                Sel::Attached(k, id) => {
                    let Some(a) = doc.attachment(k, id) else { continue };
                    let key = a.file.to_lowercase();
                    if !self.known_helpers.contains_key(&key) {
                        if let Some(m) = assets.object(&a.file) {
                            self.known_helpers.insert(key.clone(), (m.abs_height, m.helpers.iter().map(|h| h.0).collect()));
                        }
                    }
                    // (the road it stands on)
                    if let Some(t) = doc.tiles.get(&k) {
                        if let Some(sp) = t.tile.splines.get(a.spline_index.max(0) as usize) {
                            splines.push(sp.file.clone());
                        }
                    }
                }
                Sel::Spline(k, id) => {
                    if let Some(sp) = doc.spline(k, id) {
                        splines.push(sp.file.clone());
                        // (and the junctions at its ends, which a delete makes again)
                        let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(k));
                        let ends = [c.point_at(0.0).truncate(), c.end_point().truncate()];
                        for (jk, t) in &doc.tiles {
                            for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file)) {
                                let key = o.file.to_lowercase();
                                if self.known_helpers.contains_key(&key) {
                                    continue;
                                }
                                let at = tile_origin(*jk) + DVec2::new(o.pos[0], o.pos[1]);
                                if ends.iter().any(|e| (*e - at).length() < 80.0) {
                                    if let Some(m) = assets.object(&o.file) {
                                        self.known_helpers.insert(key, (m.abs_height, m.helpers.iter().map(|h| h.0).collect()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for f in splines {
            let key = f.to_lowercase();
            if !self.known_half.contains_key(&key) {
                if let Some(m) = assets.spline(&f) {
                    self.known_half.insert(key, if m.joinable() { m.half_width as f64 } else { 0.0 });
                }
            }
        }
    }

    /// Half the width of a spline type the ground is brought to (0: left alone).
    pub(super) fn half_of(&self, file: &str) -> f64 {
        self.known_half.get(&file.to_lowercase()).copied().unwrap_or(0.0)
    }

    /// The road ends the selected junctions hold (not those of roads selected with them,
    /// which move along).
    pub(crate) fn arms_for(&self, sels: &[Sel]) -> Vec<(Sel, Vec<selection::Arm>)> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let ids: Vec<i64> = sels.iter().filter_map(|s| if let Sel::Spline(_, id) = s { Some(*id) } else { None }).collect();
        let mut out = Vec::new();
        for s in sels {
            let Sel::Object(k, id) = *s else { continue };
            let Some(o) = doc.object(k, id) else { continue };
            let Some((abs, h)) = self.known_helpers.get(&o.file.to_lowercase()).filter(|h| !h.1.is_empty()) else { continue };
            let arms: Vec<selection::Arm> = selection::arms_of(doc, &selection::helper_points(doc, k, id, *abs, h))
                .into_iter()
                .filter(|a| selection::free_end_at(doc, a.pos.truncate()).map(|e| !ids.contains(&e.1)).unwrap_or(false))
                .collect();
            if !arms.is_empty() {
                out.push((*s, arms));
            }
        }
        out
    }

    /// The roads junctions hold follow them (turned by `deg` round `pivot`, shifted by
    /// `delta`, raised by `dz`), and the ground comes to the junctions' plates. Inside an open
    /// history step.
    pub(crate) fn carry(&mut self, groups: &[(Sel, Vec<selection::Arm>)], pivot: DVec2, deg: f64, delta: DVec2, dz: f64) {
        let mut failed = 0;
        for (_, arms) in groups {
            for a in arms {
                // (one at a time against the map as it now is: two arms may be one road)
                let plan = self.doc.as_ref().and_then(|d| selection::carry_plans(d, &[*a], pivot, deg, delta, dz, &|_| false).pop());
                match plan {
                    Some(Ok(p)) => self.apply_plan(&p),
                    Some(Err(_)) => failed += 1,
                    None => {}
                }
            }
        }
        if self.follow_ground && (delta.length() > 1e-6 || deg.abs() > 1e-9 || dz.abs() > 1e-9) {
            for (sel, arms) in groups {
                let Sel::Object(_, id) = *sel else { continue };
                let Some(doc) = self.doc.as_mut() else { return };
                let Some((k, o)) = doc.tiles.iter().find_map(|(k, t)| t.tile.objects.iter().find(|o| o.id == id).map(|o| (*k, o.clone()))) else { continue };
                let abs = self.known_helpers.get(&o.file.to_lowercase()).map(|h| h.0).unwrap_or(false);
                let centre = doc.object_world(k, &o, abs);
                let ends: Vec<DVec3> = arms.iter().map(|a| (selection::turn_point(a.pos.truncate(), pivot, deg) + delta).extend(a.pos.z + dz)).collect();
                let r = ends.iter().map(|e| (e.truncate() - centre.truncate()).length()).fold(3.0, f64::max) * 1.05;
                self.touch_around(&[centre.truncate()], r + 9.0);
                let Some(doc) = self.doc.as_mut() else { return };
                conform_disc(doc, centre, r, &ends);
            }
        }
        if delta.length() > 1e-6 || deg.abs() > 1e-9 || dz.abs() > 1e-9 {
            for (sel, _) in groups {
                if let Sel::Object(_, id) = *sel {
                    if self.doc.as_ref().and_then(|d| d.tiles.values().find_map(|t| t.tile.objects.iter().find(|o| o.id == id))).map(|o| is_own_junction(&o.file)).unwrap_or(false) {
                        self.pending_rebuild.push(id);
                    }
                }
            }
        }
        if failed > 0 {
            self.error(format!("{} {failed}", tr("Roads that could not follow the junction (too sharp a bend):", "Дороги, которые не смогли последовать за перекрёстком (слишком крутой изгиб):")));
        }
    }

    /// Close the open step, unless junction plates are still to be made again in it (the
    /// next tick does that and closes it).
    pub(crate) fn finish_step(&mut self) {
        if self.pending_rebuild.is_empty() {
            self.history.commit();
        }
    }

    /// openMapper's junctions (known ones) holding an end of a spline in `sels`, not
    /// themselves among them.
    pub(super) fn junctions_at_ends(&self, sels: &[Sel]) -> Vec<i64> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let mut ends: Vec<DVec2> = Vec::new();
        for s in sels {
            if let Sel::Spline(k, id) = *s {
                if let Some(sp) = doc.spline(k, id) {
                    let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(k));
                    ends.extend([c.point_at(0.0).truncate(), c.end_point().truncate()]);
                }
            }
        }
        let mut out = Vec::new();
        for (k, t) in &doc.tiles {
            for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file) && !sels.contains(&Sel::Object(*k, o.id))) {
                let Some((abs, h)) = self.known_helpers.get(&o.file.to_lowercase()) else { continue };
                let pts = selection::helper_points(doc, *k, o.id, *abs, h);
                if pts.iter().any(|(p, _)| ends.iter().any(|e| (*e - p.truncate()).length() < 0.6)) {
                    out.push(o.id);
                }
            }
        }
        out
    }

    /// openMapper's junction plate a point lies on: (its IDCode, centre, radius out to its
    /// arms' ends).
    pub(super) fn plate_at(&self, assets: &mut Assets, p: DVec2) -> Option<(i64, DVec3, f64)> {
        let doc = self.doc.as_ref()?;
        for (k, t) in &doc.tiles {
            for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file)) {
                let at = tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1]);
                if (at - p).length() > 80.0 {
                    continue;
                }
                let Some(m) = assets.object(&o.file) else { continue };
                let r = m.helpers.iter().map(|h| DVec2::new(h.0[0] as f64, h.0[1] as f64).length()).fold(0.0, f64::max);
                // (its middle, or anywhere on the plate itself: a corner reaches past the
                // arms' ends)
                let local = object_matrix(DVec3::ZERO, o.rot).inverse().transform_point3(Vec3::new((p.x - at.x) as f32, (p.y - at.y) as f32, 0.0));
                let on_plate = local.x >= m.lo.x && local.x <= m.hi.x && local.y >= m.lo.y && local.y <= m.hi.y;
                if r > 0.0 && ((at - p).length() < r * 0.85 || on_plate) {
                    return Some((o.id, doc.object_world(*k, o, m.abs_height), r));
                }
            }
        }
        None
    }

    /// The headings out of a junction of the roads it holds (its known helpers).
    pub fn junction_arms(&self, k: TileKey, id: i64) -> Vec<f64> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let Some(o) = doc.object(k, id) else { return Vec::new() };
        let Some((abs, h)) = self.known_helpers.get(&o.file.to_lowercase()) else { return Vec::new() };
        selection::arms_of(doc, &selection::helper_points(doc, k, id, *abs, h)).iter().map(|a| a.out).collect()
    }

    /// Change a junction's lights and crossings: it is made again with them.
    pub fn set_junction_options(&mut self, id: i64, opts: crate::junction::Options) {
        if self.doc.is_none() {
            return;
        }
        self.history.begin(tr("Edit junction", "Изменение перекрёстка"));
        self.junction_options.insert(id, opts.clone());
        self.pending_options.insert(id, opts);
        self.pending_rebuild.push(id);
    }

    /// After a save: the junction files of this map that nothing uses any more (not a tile,
    /// not a tile undo or redo may bring back, not an earlier version kept by a save, and not
    /// one made in this session) are deleted.
    /// Returns how many went.
    pub fn clean_junction_files(&self) -> usize {
        let (Some(doc), Some(content)) = (self.doc.as_ref(), self.content_dir.as_ref()) else { return 0 };
        let mut used: std::collections::HashSet<String> = doc
            .tiles
            .values()
            .flat_map(|t| t.tile.objects.iter().chain(t.chrono.iter().flat_map(|c| c.objects.iter())))
            .map(|o| o.file.as_str())
            // (and those undo or redo can bring back)
            .chain(self.history.object_files())
            .filter(|f| is_own_junction(f))
            .map(|f| f.to_lowercase())
            .collect();
        // (and those the earlier versions kept by saves name: going back to one brings them back)
        for b in crate::doc::safe::backups(&doc.dir) {
            for e in std::fs::read_dir(&b).into_iter().flatten().flatten() {
                if !e.file_name().to_string_lossy().to_lowercase().ends_with(".map") {
                    continue;
                }
                let Ok(bytes) = std::fs::read(e.path()) else { continue };
                used.extend(omsi_cfg::decode_text(&bytes).lines().map(str::trim).filter(|l| is_own_junction(l)).map(str::to_lowercase));
            }
        }
        let folder: String = doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "map".into()).chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let dir = crate::doc::safe::own_path(content, &format!("Sceneryobjects\\openMapper\\{folder}"));
        crate::junction::remove_unused(&dir, &folder, &used, self.session_first_id)
    }

    /// One of openMapper's junction plates made again at the next tick (its file lost: the
    /// map moved without it); false if it is not on the map.
    pub fn remake_junction(&mut self, id: i64) -> bool {
        let Some(doc) = self.doc.as_ref() else { return false };
        if !doc.tiles.values().any(|t| t.tile.objects.iter().any(|o| o.id == id && is_own_junction(&o.file))) {
            return false;
        }
        self.history.begin(tr("Make the junction again", "Перекрёсток заново"));
        self.pending_rebuild.push(id);
        true
    }

    /// Every junction plate of openMapper's made again at the next tick, for the roads it has
    /// now (with the newest asphalt and kerbs); one undo step. How many.
    pub fn remake_all_junctions(&mut self) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let ids: Vec<i64> = doc.tiles.values().flat_map(|t| t.tile.objects.iter().filter(|o| is_own_junction(&o.file)).map(|o| o.id)).collect();
        if !ids.is_empty() {
            self.history.begin(tr("Make the junctions again", "Перестроить перекрёстки"));
            self.pending_rebuild.extend(ids.iter().copied());
        }
        ids.len()
    }

    /// Make the queued junctions' plates again for the arms they have now.
    pub(super) fn rebuild_pending(&mut self, assets: &mut Assets) {
        let ids = std::mem::take(&mut self.pending_rebuild);
        for id in ids {
            self.rebuild_junction(assets, id);
        }
    }

    /// One of openMapper's junctions made again in place for the roads now ending at its
    /// helper points: three or more, a new plate; two, a smooth joint between them; fewer,
    /// nothing. Inside an open history step.
    pub(super) fn rebuild_junction(&mut self, assets: &mut Assets, id: i64) {
        let Some(content) = self.content_dir.clone() else { return };
        let asphalt = self.asphalt.clone();
        let adapt = self.auto_adapt;
        let follow = self.follow_ground;
        let was_selected = self.selection().iter().any(|s| matches!(s, Sel::Object(_, x) if *x == id));
        let Some(doc) = self.doc.as_mut() else { return };
        let Some((jk, o)) = doc.tiles.iter().find_map(|(k, t)| t.tile.objects.iter().find(|o| o.id == id).map(|o| (*k, o.clone()))) else { return };
        let mut arms: Vec<crate::junction::Arm> = Vec::new();
        // (a plate whose file is gone, a map moved without them: the roads that end facing
        // its middle are its arms; it stood at its own height)
        let abs = match plate_helpers(&content, assets, &o.file) {
            Some((abs, helpers)) => {
                let pts = selection::helper_points(doc, jk, id, abs, &helpers);
                for a in selection::arms_of(doc, &pts) {
                    if let Some((k, sid, at_end)) = selection::free_end_at(doc, a.pos.truncate()) {
                        if !arms.iter().any(|x| x.id == sid && x.at_end == at_end) {
                            arms.push(crate::junction::Arm { key: k, id: sid, at_end });
                        }
                    }
                }
                abs
            }
            None if is_own_junction(&o.file) => {
                arms = ends_facing(doc, tile_origin(jk) + DVec2::new(o.pos[0], o.pos[1]), 30.0);
                true
            }
            None => return,
        };
        for a in self.pending_arms.remove(&id).unwrap_or_default() {
            if doc.spline(a.key, a.id).is_some() && !arms.iter().any(|x| x.id == a.id && x.at_end == a.at_end) {
                arms.push(a);
            }
        }
        let opts = self.pending_options.remove(&id).unwrap_or_else(|| crate::junction::Options::read(&omsi_cfg::resolve_path(&content, &o.file)));
        let centre = doc.object_world(jk, &o, abs);
        self.history.touch_tile(doc, jk);
        for a in &arms {
            self.history.touch_tile(doc, a.key);
        }
        // (and every tile round it: the new pieces, the signal poles and the ground brought
        // level go on the tiles they stand on, not only where the plate and its arms start)
        let reach = crate::junction::reach(doc, assets, centre, &arms) + 20.0;
        let (lo, hi) = (tile_of(centre.truncate() - DVec2::splat(reach)), tile_of(centre.truncate() + DVec2::splat(reach)));
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                if doc.tiles.contains_key(&(x, y)) {
                    self.history.touch_tile(doc, (x, y));
                }
            }
        }
        self.history.touch_global(doc);
        // its signal heads go with it (new ones are put up for the new plate)
        for (k, c) in crate::junction::children(doc, id) {
            self.history.touch_tile(doc, k);
            doc.delete_object(k, c);
        }
        doc.delete_object(jk, id);
        self.junction_options.remove(&id);
        // (roads joined to it at sharp angles: cut back further, for the corners between them
        // to be rounded off round their footways)
        // (a few times over: an arm cut back can bring the kerb lines of its other corner to
        // meet inside the plate, where before they met beyond it)
        for _ in 0..(if arms.len() >= 3 { 4 } else { 0 }) {
            let extra = crate::junction::corner_room(doc, assets, &arms, 30.0);
            let mut cut = false;
            for (a, e) in arms.iter_mut().zip(extra) {
                let e = e.min(reach_along(doc, a.key, a.id, a.at_end) - 3.0);
                if e > 0.05 {
                    if let Some(x) = doc.trim(a.key, a.id, a.at_end, e) {
                        *a = crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 };
                        cut = true;
                    }
                }
            }
            if !cut {
                break;
            }
        }
        match arms.len() {
            n if n >= 3 => match crate::junction::make_with(doc, assets, &content, asphalt.as_deref(), centre, &arms, &opts) {
                Ok(new) => {
                    if was_selected {
                        let k = doc.tiles.iter().find(|(_, t)| t.tile.objects.iter().any(|o| o.id == new)).map(|(k, _)| *k).unwrap_or(jk);
                        let v: Vec<Sel> = self.selection().into_iter().map(|s| if s == Sel::Object(jk, id) { Sel::Object(k, new) } else { s }).collect();
                        self.set_selection(v);
                    }
                }
                Err(e) => {
                    // (the plate as it was, rather than none)
                    log::warn!("junction: {e}");
                    if let Some(t) = doc.tiles.get_mut(&jk) {
                        t.tile.objects.push(o);
                        t.touch_content();
                    }
                }
            },
            2 => {
                join_two(doc, assets, adapt, follow, &content, asphalt.as_deref(), &arms[0], &arms[1]);
                if was_selected {
                    self.select(None);
                }
            }
            _ => {
                if was_selected {
                    self.select(None);
                }
            }
        }
    }

    /// Keep every tile within `reach` of the points before the ground there changes.
    pub(crate) fn touch_around(&mut self, pts: &[DVec2], reach: f64) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut keys: Vec<TileKey> = Vec::new();
        for p in pts {
            let (a, b) = (tile_of(*p - DVec2::splat(reach)), tile_of(*p + DVec2::splat(reach)));
            for x in a.0..=b.0 {
                for y in a.1..=b.1 {
                    if doc.tiles.contains_key(&(x, y)) && !keys.contains(&(x, y)) {
                        keys.push((x, y));
                    }
                }
            }
        }
        for k in keys {
            self.history.touch_tile(doc, k);
        }
    }

    /// Put a reshape into the map, the ground following it. Inside an open history step.
    pub(super) fn apply_plan(&mut self, plan: &reshape::Plan) {
        let Some(doc) = self.doc.as_ref() else { return };
        for t in reshape::tiles_of(doc, plan) {
            self.history.touch_tile(doc, t);
        }
        self.history.touch_global(doc);
        let half = plan.pieces.first().and_then(|p| doc.spline(p.key, p.id)).map(|s| self.half_of(&s.file)).unwrap_or(0.0);
        let curves: Vec<omsi_geometry::SplineCurve> = reshape::preview(doc, plan).iter().map(|s| omsi_geometry::SplineCurve::from_map(s, DVec2::ZERO)).collect();
        let follow = self.follow_ground && half > 0.0;
        if follow {
            let pts: Vec<DVec2> = curves.iter().flat_map(|c| (0..=8).map(move |i| c.point_at(c.length * i as f64 / 8.0).truncate())).collect();
            self.touch_around(&pts, half + 12.0);
        }
        let Some(doc) = self.doc.as_mut() else { return };
        reshape::apply(doc, plan);
        if follow {
            conform_ground(doc, &curves, half);
        }
    }

    /// Bring the ground to roads ("Shape the ground" on), each type with its own width
    /// (`half`: 0 leaves one alone). Inside an open history step.
    pub(super) fn ground_to(&mut self, splines: &[(TileKey, i64)], half: &dyn Fn(&str) -> f64) {
        if !self.follow_ground {
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        let mut groups: Vec<(f64, Vec<omsi_geometry::SplineCurve>)> = Vec::new();
        for (k, id) in splines {
            let Some(s) = doc.spline(*k, *id) else { continue };
            let h = half(&s.file);
            if h <= 0.0 {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(*k));
            match groups.iter_mut().find(|g| (g.0 - h).abs() < 1e-6) {
                Some(g) => g.1.push(c),
                None => groups.push((h, vec![c])),
            }
        }
        for (h, curves) in groups {
            let pts: Vec<DVec2> = curves.iter().flat_map(|c| (0..=8).map(move |i| c.point_at(c.length * i as f64 / 8.0).truncate())).collect();
            self.touch_around(&pts, h + 12.0);
            let Some(doc) = self.doc.as_mut() else { return };
            conform_ground(doc, &curves, h);
        }
    }

    /// The ground to the selected roads (after they moved or turned).
    pub(super) fn ground_to_selection(&mut self) {
        let roads: Vec<(TileKey, i64)> = self.selection().iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((*k, *id)) } else { None }).collect();
        let known = self.known_half.clone();
        self.ground_to(&roads, &|f| known.get(&f.to_lowercase()).copied().unwrap_or(0.0));
    }
}
