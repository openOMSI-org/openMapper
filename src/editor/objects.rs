//! Objects: placing, moving and taking them away.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- objects

    pub(super) fn plan_object(&mut self, assets: &mut Assets, lib: &Library) {
        self.ghost_pos = None;
        self.stop_twin = None;
        self.align_guide = None;
        if self.tool == Tool::Objects && self.plant_brush {
            return;
        }
        let (Some(c), Some(rel)) = (self.cursor, self.object_type.clone()) else { return };
        let mut heading = self.place_heading;
        let mut pos = c;
        if self.snap_grid {
            let q = self.snap_point(c.truncate());
            pos = DVec3::new(q.x, q.y, self.doc.as_ref().map(|d| d.ground(q)).unwrap_or(c.z));
        }
        // a start point, a car park or a bus stop stands in the traffic's way on its side of
        // the road: a start point on the lane itself, a car park and a stop at the kerb
        let (entry, park, stop) = lib.find(&rel).map(|a| (a.is_entry_point, a.is_car_park, a.is_bus_stop)).unwrap_or((false, false, false));
        if self.align_to_road && !self.shift_held && (entry || park || stop) {
            if let Some(doc) = self.doc.as_ref() {
                let lht = doc.global.left_hand_traffic;
                let (lanes, _) = crate::lanes::near(doc, assets, c.truncate(), 25.0);
                let best = lanes.iter().filter(|l| l.kind == 0).filter_map(|l| l.nearest(c.truncate()).map(|n| (n, l.direction))).filter(|(n, _)| n.2 < 12.0).min_by(|a, b| a.0 .2.total_cmp(&b.0 .2));
                if let Some(((q, h, _, _), dir)) = best {
                    let flow = if dir == 1 { roads::norm_deg(h + 180.0) } else { h };
                    // (the kerb: right of the traffic where it keeps right)
                    let kerb = roads::right(flow) * if lht { -1.0 } else { 1.0 };
                    let at = if entry { q.truncate() } else if park { q.truncate() + kerb * 2.6 } else { q.truncate() + kerb * 3.2 };
                    let z = doc.ground(at);
                    let pos = DVec3::new(at.x, at.y, z);
                    self.align_guide = Some((DVec3::new(q.x, q.y, z), pos));
                    self.ghost_pos = Some((pos, roads::norm_deg(flow + self.place_heading)));
                    // the stop across the road: at the kerb of the nearest lane going the
                    // other way
                    if stop && self.stop_both_sides {
                        let back = |h: f64| ((h - flow + 540.0).rem_euclid(360.0) - 180.0).abs() > 135.0;
                        let twin = lanes
                            .iter()
                            .filter(|l| l.kind == 0 && l.direction != 2)
                            .filter_map(|l| l.nearest(q.truncate()).map(|n| (n, if l.direction == 1 { roads::norm_deg(n.1 + 180.0) } else { n.1 })))
                            .filter(|((_, _, d, _), f)| *d > 0.5 && *d < 15.0 && back(*f))
                            .min_by(|a, b| a.0 .2.total_cmp(&b.0 .2));
                        if let Some(((q2, _, _, _), flow2)) = twin {
                            let kerb2 = roads::right(flow2) * if lht { -1.0 } else { 1.0 };
                            let at2 = q2.truncate() + kerb2 * 3.2;
                            self.stop_twin = Some((DVec3::new(at2.x, at2.y, doc.ground(at2)), roads::norm_deg(flow2 + self.place_heading)));
                        }
                    }
                    return;
                }
            }
        }
        // (Shift held: put it down freely)
        let model = assets.object(&rel);
        // (a model brought in from a file stands where it is put: it was not made for a road)
        let imported = rel.to_lowercase().contains("\\imported\\");
        let free = self.shift_held || imported || model.as_ref().map(|m| m.tree.is_some() || m.technical).unwrap_or(false);
        // a junction or crossing piece (spline helpers) clicks onto the road ends near it:
        // turned and moved so one of its helpers meets an end, facing along it
        if let (true, false, Some(m)) = (self.align_to_road, free, model.as_ref().filter(|m| !m.helpers.is_empty())) {
            let reach = m.radius() as f64 + 12.0;
            let mut best: Option<(f64, DVec3, f64, DVec3)> = None;
            for e in self.free_road_ends(assets, c.truncate(), reach) {
                for (h, _) in &m.helpers {
                    let turn = roads::norm_deg(e.heading + 180.0 - h[3] as f64);
                    let off = object_matrix(DVec3::ZERO, [turn, 0.0, 0.0]).transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3();
                    let at = e.pos - DVec3::new(off.x, off.y, 0.0);
                    let d = (at.truncate() - c.truncate()).length();
                    if d < reach && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, at, turn, e.pos));
                    }
                }
            }
            if let Some((_, at, turn, end)) = best {
                let z = self.doc.as_ref().map(|d| d.ground(at.truncate())).unwrap_or(c.z);
                let pos = DVec3::new(at.x, at.y, z);
                self.align_guide = Some((end, pos));
                self.ghost_pos = Some((pos, roads::norm_deg(turn + self.place_heading)));
                return;
            }
        }
        // on the road itself (the cursor within a road's width): it stands there, at the
        // road's height, and aligned it runs along the road; no setback pushes it off the road
        let on_road = if free && !imported { None } else { self.road_under(assets, c.truncate()) };
        if let (true, Some((h, _))) = (self.align_to_road && !free, on_road) {
            heading = roads::norm_deg(h + self.place_heading);
        }
        if self.align_to_road && !free && on_road.is_none() {
            // its depth decides how far from a road it still belongs to it
            let depth = model.as_ref().map(|m| (m.hi.y - m.lo.y) as f64).unwrap_or(10.0);
            if let Some((q, h, n, hw, _)) = self.nearest_road(assets, c.truncate(), depth + 25.0) {
                // stand facing the road; the user's turns are added
                heading = roads::norm_deg(h + self.place_heading);
                if self.align_front && self.place_heading.rem_euclid(360.0) < 1e-6 {
                    // the front (+y) at the setback from the road's edge
                    let front = model.as_ref().map(|m| m.hi.y as f64).unwrap_or(0.0);
                    let at = q + n * (hw + self.road_setback + front);
                    // (along the road the cursor decides; across it the setback)
                    pos = DVec3::new(at.x, at.y, self.doc.as_ref().map(|d| d.ground(at)).unwrap_or(c.z));
                    let edge = q + n * hw;
                    let z = self.doc.as_ref().map(|d| d.ground(edge)).unwrap_or(c.z);
                    self.align_guide = Some((DVec3::new(edge.x, edge.y, z), pos));
                }
            }
        }
        if let Some((_, z)) = on_road {
            // (the road's own height: a bridge or an embankment is not the ground under it)
            pos.z = z;
        } else if assets.object(&rel).map(|m| m.abs_height).unwrap_or(false) {
            pos.z = c.z;
        }
        self.ghost_pos = Some((pos, self.snap_heading(heading)));
    }

    /// When `p` lies on a road's surface: the way the road runs there and its height.
    pub(super) fn road_under(&self, assets: &mut Assets, p: DVec2) -> Option<(f64, f64)> {
        let doc = self.doc.as_ref()?;
        let mut best: Option<(f64, f64, f64)> = None;
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                if (DVec2::new(org.x + s.pos[0], org.y + s.pos[1]) - p).length() > s.length + 20.0 {
                    continue;
                }
                let Some(m) = assets.spline(&s.file) else { continue };
                if !m.joinable() {
                    continue;
                }
                let hw = m.half_width as f64;
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let n = (s.length / 0.5).ceil().max(2.0) as usize;
                for i in 0..=n {
                    let at = s.length * i as f64 / n as f64;
                    let q = c.point_at(at);
                    let d = (q.truncate() - p).length();
                    if d < hw && best.map(|b| d < b.2).unwrap_or(true) {
                        best = Some((c.heading_at(at), q.z, d));
                    }
                }
            }
        }
        best.map(|b| (b.0, b.1))
    }

    /// The free ends of visible roads within `within` m of `p` (as anchors: heading out of
    /// the road).
    pub(super) fn free_road_ends(&self, assets: &mut Assets, p: DVec2, within: f64) -> Vec<Anchor> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        // (every spline end near: a helper one of them is at is already used)
        let mut taken: Vec<DVec3> = Vec::new();
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                // (an end more than a metre from a helper is not what `taken` is for)
                if !roads::can_reach(start, s.length, p, within + 1.0) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                taken.push(c.point_at(0.0));
                taken.push(c.end_point());
            }
        }
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted && (s.prev_id == 0 || s.next_id == 0)) {
                if !roads::can_reach(DVec2::new(org.x + s.pos[0], org.y + s.pos[1]), s.length, p, within) {
                    continue;
                }
                if !assets.spline(&s.file).map(|m| m.joinable()).unwrap_or(false) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                if s.prev_id == 0 && (c.point_at(0.0).truncate() - p).length() < within {
                    out.push(Anchor { pos: c.point_at(0.0), heading: roads::norm_deg(s.heading + 180.0), spline: Some((*k, s.id, false)), ..Default::default() });
                }
                if s.next_id == 0 && (c.end_point().truncate() - p).length() < within {
                    out.push(Anchor { pos: c.end_point(), heading: roads::norm_deg(c.heading_at(s.length)), spline: Some((*k, s.id, true)), ..Default::default() });
                }
            }
            // the helper points of junction pieces already on the map (not those a road
            // already ends at): a piece can be set against another piece too
            if !roads::tile_near(org, tile_size(), p, within + roads::HELPER_REACH) {
                continue;
            }
            for o in &t.tile.objects {
                let Some(model) = assets.object(&o.file) else { continue };
                if model.helpers.is_empty() {
                    continue;
                }
                let world = doc.object_world(*k, o, model.abs_height);
                let m = object_matrix(DVec3::ZERO, o.rot);
                for (h, _) in &model.helpers {
                    let q = world + m.transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3();
                    if (q.truncate() - p).length() < within && !taken.iter().any(|t| (t.truncate() - q.truncate()).length() < 1.0) {
                        out.push(Anchor { pos: q, heading: roads::norm_deg(h[3] as f64 + o.rot[0]), ..Default::default() });
                    }
                }
            }
        }
        out
    }

    /// The visible road nearest to `p` within `within` m: the point on its centre line, the
    /// heading that faces it, the unit way from the road towards `p`, its half width, and how
    /// far along the road that point is.
    pub(super) fn nearest_road(&self, assets: &mut Assets, p: DVec2, within: f64) -> Option<(DVec2, f64, DVec2, f64, f64)> {
        let doc = self.doc.as_ref()?;
        let mut best: Option<(DVec2, f64, DVec2, f64, f64, f64)> = None;
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                if (start - p).length() > s.length + within {
                    continue;
                }
                let Some(m) = assets.spline(&s.file) else { continue };
                if !m.joinable() {
                    continue;
                }
                let hw = m.half_width as f64;
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let n = (s.length / 1.0).ceil().max(2.0) as usize;
                for i in 0..=n {
                    let at = s.length * i as f64 / n as f64;
                    let q = c.point_at(at).truncate();
                    let d = (q - p).length();
                    if d < within + hw && best.map(|b| d < b.4).unwrap_or(true) {
                        let h = c.heading_at(at);
                        let right = roads::right(h);
                        let side = if (p - q).dot(right) > 0.0 { 1.0 } else { -1.0 };
                        // face the road: the object's front (+y) towards the centre line
                        let face = roads::norm_deg(h + if side > 0.0 { 270.0 } else { 90.0 });
                        best = Some((q, face, right * side, hw, d, at));
                    }
                }
            }
        }
        best.map(|b| (b.0, b.1, b.2, b.3, b.5))
    }


    /// Put the junction piece `piece` onto an end of road `id` (`at_end`: its far end, else
    /// its start): turned and moved so the piece's helper that takes this road type (else its
    /// first) meets the end, facing along it. `Err` says why not.
    pub fn junction_at_end(&mut self, assets: &mut Assets, lib: &Library, k: TileKey, id: i64, at_end: bool, piece: &str) -> Result<(), &'static str> {
        let Some(doc) = self.doc.as_ref() else { return Err("") };
        let Some(s) = doc.tiles.get(&k).and_then(|t| t.tile.splines.iter().find(|s| s.id == id && !s.deleted)) else { return Err(tr("The road is gone", "Дороги уже нет")) };
        if (at_end && s.next_id != 0) || (!at_end && s.prev_id != 0) {
            return Err(tr("This end is already joined to something", "Этот конец уже к чему-то присоединён"));
        }
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        let (end, heading) = if at_end { (c.end_point(), roads::norm_deg(c.heading_at(s.length))) } else { (c.point_at(0.0), roads::norm_deg(s.heading + 180.0)) };
        let road_file = s.file.replace('/', "\\").to_lowercase();
        let Some(model) = assets.object_wait(piece, 3000) else { return Err(tr("The junction piece could not be read", "Не удалось прочитать перекрёсток")) };
        if model.helpers.is_empty() {
            return Err(tr("This object has no places for roads to join", "У этого объекта нет мест для присоединения дорог"));
        }
        let h = model.helpers.iter().find(|h| h.1.replace('/', "\\").to_lowercase() == road_file).unwrap_or(&model.helpers[0]).0;
        let abs = model.abs_height;
        let turn = roads::norm_deg(heading + 180.0 - h[3] as f64);
        let off = object_matrix(DVec3::ZERO, [turn, 0.0, 0.0]).transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3();
        let at = end - off;
        let z = if abs { at.z } else { at.z.max(doc.ground(at.truncate())) };
        self.object_type = Some(piece.to_string());
        self.ghost_pos = Some((DVec3::new(at.x, at.y, z), turn));
        let _ = self.place_object(lib, false);
        Ok(())
    }

    /// Place the object chosen at the cursor now (dropped from the asset browser).
    pub fn place_now(&mut self, assets: &mut Assets, lib: &Library) {
        self.plan_object(assets, lib);
        let _ = self.place_object(lib, false);
    }

    /// OMSI 2's editor's N: put the object chosen in the catalogue at the cursor and go into
    /// move mode for it, as that editor does.
    pub fn new_object(&mut self, lib: &Library) {
        if self.object_type.is_none() {
            self.toast(tr("Pick an object in the catalogue first", "Сначала выберите объект в каталоге"));
            return;
        }
        match self.cursor {
            // (the object goes where the cursor is, turned the way the last one was)
            Some(c) => {
                let heading = self.ghost_pos.map(|g| g.1).unwrap_or(0.0);
                self.ghost_pos = Some((c, heading));
            }
            None => {
                self.toast(tr("Point at the ground where the object is to stand", "Укажите на землю, где должен стоять объект"));
                return;
            }
        }
        if let Some(sel) = self.place_object(lib, false) {
            self.set_tool(Tool::Select);
            self.xform = Xform::Move;
            self.select(Some(sel));
        }
    }

    pub(super) fn place_object(&mut self, lib: &Library, keep: bool) -> Option<Sel> {
        let _ = keep;
        let (Some((pos, heading)), Some(rel)) = (self.ghost_pos, self.object_type.clone()) else {
            if self.object_type.is_none() {
                self.toast(tr("Pick an object in the catalogue first", "Сначала выберите объект в каталоге"));
            }
            return None;
        };
        let asset = lib.find(&rel).cloned();
        let Some(doc) = self.doc.as_mut() else { return None };
        let k = tile_of(pos.truncate());
        if !doc.tiles.contains_key(&k) {
            self.error(tr("There is no tile here: add one with the Tiles tool", "Здесь нет тайла: добавьте его инструментом «Тайлы»"));
            return None;
        }
        self.history.begin(tr("Place object", "Установка объекта"));
        self.history.touch_tile(doc, k);
        self.history.touch_global(doc);
        let id = doc.new_id();
        let org = tile_origin(k);
        let abs = asset.as_ref().map(|a| a.abs_height).unwrap_or(false);
        let mut o = MapObject {
            file: rel.clone(),
            id,
            // (height above the ground, which an object on a raised road needs)
            pos: [pos.x - org.x, pos.y - org.y, if abs { pos.z } else { let up = pos.z - doc.ground(pos.truncate()); if up.abs() > 0.05 { up } else { 0.0 } }],
            rot: [heading, 0.0, 0.0],
            ..Default::default()
        };
        // (a tree, a bush or grass is turned a random way and made a little bigger or smaller,
        // as OMSI 2's editor does: a row of one kind does not look copied. The sizes are a few
        // steps, as each is a copy of the type's own)
        let plant = asset.as_ref().map(|a| a.category == crate::library::Category::Trees).unwrap_or(false);
        let mut grown = 1.0;
        if plant {
            o.rot[0] = self.plant_rng.next() * 360.0;
            grown = [0.8, 0.9, 1.0, 1.1, 1.2][(self.plant_rng.next() * 5.0) as usize % 5];
        }
        let is_stop = asset.as_ref().map(|a| a.is_bus_stop).unwrap_or(false);
        if is_stop {
            // (a name no stop far from here has: stops put down one after another are not
            // all "New stop")
            let name = crate::stops::unique_name(&crate::stops::all(doc), None, tr("New stop", "Новая остановка"), pos.truncate());
            o.extra = crate::stops::StopSettings::new_strings(&name, self.stop_kind);
            o.flag = 7;
        }
        let is_entry = asset.as_ref().map(|a| a.is_entry_point).unwrap_or(false);
        // a signal head takes its light from the nearest crossing with a light program
        let mut linked_to: Option<String> = None;
        if asset.as_ref().map(|a| a.light_head).unwrap_or(false) {
            let here = pos.truncate();
            let near = doc.tiles.iter().flat_map(|(tk, t)| t.tile.objects.iter().map(move |x| (tile_origin(*tk) + DVec2::new(x.pos[0], x.pos[1]), x))).filter_map(|(p, x)| lib.find(&x.file).filter(|a| a.light_program).map(|a| ((p - here).length(), x.id, a.name.clone()))).filter(|c| c.0 < 40.0).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, pid, name)) = near {
                o.var_parent = Some(pid);
                if o.extra.is_empty() {
                    o.extra = vec!["0".into()];
                    o.flag = 1;
                }
                linked_to = Some(name);
            }
        }
        let t = doc.tiles.get_mut(&k).unwrap();
        t.tile.objects.push(o.clone());
        t.touch_content();
        // its twin across the road, of the same name
        if let (true, Some((p2, h2))) = (is_stop, self.stop_twin) {
            let k2 = tile_of(p2.truncate());
            if doc.tiles.contains_key(&k2) {
                self.history.touch_tile(doc, k2);
                let org2 = tile_origin(k2);
                let twin = MapObject { id: doc.new_id(), pos: [p2.x - org2.x, p2.y - org2.y, if abs { p2.z } else { 0.0 }], rot: [h2, 0.0, 0.0], ..o };
                let t2 = doc.tiles.get_mut(&k2).unwrap();
                t2.tile.objects.push(twin);
                t2.touch_content();
            }
        }
        if is_entry {
            let name = format!("{} {}", tr("Start", "Старт"), doc.global.entry_points.len() + 1);
            doc.global.entry_points.push(EntryPoint { object_id: id, name, ..Default::default() });
            sync_entry_points(doc);
        }
        if (grown - 1.0f64).abs() > 1e-6 {
            // (the step stays open: `apply_scales` makes the copy and closes it)
            self.scale_requests.push((Sel::Object(k, id), DVec3::splat(grown)));
        } else {
            self.history.commit();
        }
        if let Some(n) = linked_to {
            self.toast(format!("{} «{n}»: {}", tr("Linked to", "Связан с"), tr("choose its light in its properties", "сигнал выберите в его свойствах")));
        }
        // (the tool goes on placing: the caller chooses whether to take what was put)
        Some(Sel::Object(k, id))
    }

    /// Plants of `mix` put at `spots` (OpenStreetMap's trees and woods), each a random one
    /// turned a random way, none on a road nor outside the map; one undo step. How many.
    pub fn plant_osm(&mut self, spots: &[DVec2], mix: &[String]) -> usize {
        self.plant_spots(spots, mix, tr("Trees from OpenStreetMap", "Деревья из OpenStreetMap"))
    }

    /// Plants put at `spots` (drawn from `mix`, turned at random), none on a road nor off
    /// the map; one undo step. How many were put.
    pub(super) fn plant_spots(&mut self, spots: &[DVec2], mix: &[String], label: &'static str) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        if mix.is_empty() {
            return 0;
        }
        // the roads, every 3 m with how far from them is clear, in 20 m cells
        let cell = |p: DVec2| ((p.x / 20.0).floor() as i64, (p.y / 20.0).floor() as i64);
        let mut roads: std::collections::HashMap<(i64, i64), Vec<(DVec2, f64)>> = Default::default();
        for (k, t) in &doc.tiles {
            for sp in t.tile.splines.iter().filter(|s| !s.deleted) {
                let clear = self.known_half.get(&sp.file.to_lowercase()).copied().unwrap_or(4.0) + 2.0;
                let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                let n = (sp.length / 3.0).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let q = c.point_at(sp.length * i as f64 / n as f64).truncate();
                    roads.entry(cell(q)).or_default().push((q, clear));
                }
            }
        }
        let on_road = |p: DVec2| {
            let (cx, cy) = cell(p);
            (cx - 1..=cx + 1).any(|x| (cy - 1..=cy + 1).any(|y| roads.get(&(x, y)).map(|v| v.iter().any(|(q, r)| (*q - p).length() < *r)).unwrap_or(false)))
        };
        self.history.begin(label);
        let mut n = 0;
        for p in spots {
            let k = tile_of(*p);
            let Some(doc) = self.doc.as_mut() else { break };
            if !doc.tiles.contains_key(&k) || on_road(*p) {
                continue;
            }
            self.history.touch_tile(doc, k);
            let id = doc.new_id();
            let org = tile_origin(k);
            let file = mix[(self.plant_rng.next() * mix.len() as f64) as usize % mix.len()].clone();
            let o = MapObject { file, id, pos: [p.x - org.x, p.y - org.y, 0.0], rot: [self.plant_rng.next() * 360.0, 0.0, 0.0], ..Default::default() };
            let t = doc.tiles.get_mut(&k).unwrap();
            t.tile.objects.push(o);
            t.touch_content();
            n += 1;
        }
        if n == 0 {
            self.history.cancel();
        } else {
            self.history.touch_global(self.doc.as_ref().unwrap());
            self.history.commit();
        }
        n
    }

    /// The plant outline clicked so far: closed and filled with the mix (or cleared of
    /// plants with the brush on Clear), one undo step. How many were planted or taken away.
    pub fn finish_plant_outline(&mut self, assets: &mut Assets) -> usize {
        let poly = std::mem::take(&mut self.plant_outline);
        if poly.len() < 3 {
            return 0;
        }
        let mix: Vec<String> = if self.plant_mix.is_empty() { self.object_type.iter().cloned().collect() } else { self.plant_mix.clone() };
        let Some(doc) = self.doc.as_mut() else { return 0 };
        if self.plant_erase {
            self.history.begin(tr("Clear plants", "Убрать растения"));
            let n = crate::plants::clear_inside(doc, &mut self.history, assets, &poly, &mix);
            if n == 0 {
                self.history.cancel();
            } else {
                self.history.commit();
            }
            return n;
        }
        if mix.is_empty() {
            return 0;
        }
        let taken = crate::plants::plants_round(doc, assets, &poly, self.plant_spacing, &mix);
        let spots = crate::plants::fill_spots(&poly, &taken, self.plant_spacing, &mut self.plant_rng);
        self.plant_spots(&spots, &mix, tr("Plant an area", "Посадка на участке"))
    }

    /// How near (m) a click must come to an outline's first corner to close it: some
    /// pixels on the screen.
    /// Where a polygon's next corner goes: on the face or the road edge under the cursor when
    /// surface snapping is on, else on the ground.
    pub(super) fn poly_corner(&self) -> Option<DVec3> {
        match (self.snap_surface, self.surface) {
            (true, Some(q)) => Some(q),
            _ => self.cursor,
        }
    }

    /// The corners clicked so far become the polygon the app makes (three are needed).
    pub(super) fn finish_polygon(&mut self) {
        if self.poly_pts.len() < 3 {
            self.toast(tr("A polygon needs three corners", "Для многоугольника нужны три угла"));
            return;
        }
        // (the mode stays on for the next one: Esc with no corners left ends it)
        self.poly_request = Some(std::mem::take(&mut self.poly_pts));
    }

    pub(super) fn close_radius(&self) -> f64 {
        (self.view_distance.get() * 0.015).clamp(1.0, 40.0)
    }

    /// How many plants the outline being clicked would take (for the hint).
    pub fn plant_outline_estimate(&self) -> Option<usize> {
        let poly = &self.plant_outline;
        if poly.len() < 3 || self.plant_erase {
            return None;
        }
        let area = (0..poly.len()).map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()])).sum::<f64>().abs() * 0.5;
        Some((area * 0.6 / (self.plant_spacing * self.plant_spacing)).round() as usize)
    }

    /// Buildings from OpenStreetMap: each outline filled with the model of `pool` whose
    /// ground plan comes nearest (a random one of those about as near), its front to the
    /// nearest road within 40 m; an outline no model fits, or one on a road, is left out.
    /// One undo step; how many were put.
    pub fn place_osm_buildings(&mut self, assets: &mut Assets, outlines: &[(Vec<DVec2>, f64, bool)], pool: &[String]) -> usize {
        // the pool's models (their ground plans)
        let t0 = Instant::now();
        let mut sizes: Vec<(String, f64, f64, DVec2, f64)> = Vec::new();
        let mut waiting: Vec<&String> = pool.iter().collect();
        while !waiting.is_empty() && t0.elapsed().as_secs() < 60 {
            assets.poll();
            waiting.retain(|rel| match assets.object(rel) {
                Some(m) => {
                    let (w, d) = ((m.hi.x - m.lo.x) as f64, (m.hi.y - m.lo.y) as f64);
                    // (trees, technical helpers and flat things are no buildings)
                    if m.tree.is_none() && !m.technical && w > 2.0 && d > 2.0 && m.hi.z - m.lo.z > 2.5 {
                        sizes.push(((*rel).clone(), w, d, DVec2::new(((m.lo.x + m.hi.x) * 0.5) as f64, ((m.lo.y + m.hi.y) * 0.5) as f64), (m.hi.z - m.lo.z) as f64));
                    }
                    false
                }
                None => !assets.object_failed(rel),
            });
            if !waiting.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let Some(doc) = self.doc.as_ref() else { return 0 };
        if sizes.is_empty() {
            return 0;
        }
        // the roads, every 2 m with their heading and half width, in 20 m cells
        let cell = |p: DVec2| ((p.x / 20.0).floor() as i64, (p.y / 20.0).floor() as i64);
        let mut roads_at: std::collections::HashMap<(i64, i64), Vec<(DVec2, f64, f64)>> = Default::default();
        for (k, t) in &doc.tiles {
            for sp in t.tile.splines.iter().filter(|s| !s.deleted) {
                let Some(m) = assets.spline(&sp.file) else { continue };
                if !m.joinable() {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                let n = (sp.length / 2.0).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let at = sp.length * i as f64 / n as f64;
                    let q = c.point_at(at).truncate();
                    roads_at.entry(cell(q)).or_default().push((q, c.heading_at(at), m.half_width as f64));
                }
            }
        }
        let nearest = |p: DVec2, within: f64| -> Option<(DVec2, f64, f64)> {
            let (cx, cy) = cell(p);
            let r = (within / 20.0).ceil() as i64;
            let mut best: Option<((DVec2, f64, f64), f64)> = None;
            for x in cx - r..=cx + r {
                for y in cy - r..=cy + r {
                    for q in roads_at.get(&(x, y)).into_iter().flatten() {
                        let d = (q.0 - p).length();
                        if d < within && best.map(|b| d < b.1).unwrap_or(true) {
                            best = Some((*q, d));
                        }
                    }
                }
            }
            best.map(|b| b.0)
        };
        self.history.begin(tr("Buildings from OpenStreetMap", "Здания из OpenStreetMap"));
        let mut n = 0;
        for (poly, height, known) in outlines {
            if poly.len() < 4 {
                continue;
            }
            let c0 = poly.iter().copied().sum::<DVec2>() / poly.len() as f64;
            // front to the nearest road (none: along its longest side); on a road: none
            let heading = match nearest(c0, 40.0) {
                Some((q, h, hw)) => {
                    if (q - c0).length() < hw + 1.0 {
                        continue;
                    }
                    let side = if (c0 - q).dot(roads::right(h)) > 0.0 { 270.0 } else { 90.0 };
                    roads::norm_deg(h + side)
                }
                None => crate::osm_buildings::own_heading(poly),
            };
            let (c, w, d) = crate::osm_buildings::footprint(poly, heading);
            let fits: Vec<(f64, &(String, f64, f64, DVec2, f64))> = sizes.iter().filter_map(|m| crate::osm_buildings::misfit((m.1, m.2, m.4), (w, d, *height), *known).map(|e| (e, m))).collect();
            let Some(best) = fits.iter().map(|f| f.0).min_by(|a, b| a.total_cmp(b)) else { continue };
            let near: Vec<_> = fits.iter().filter(|f| f.0 <= best + 0.12).collect();
            let pick = near[(self.plant_rng.next() * near.len() as f64) as usize % near.len()].1;
            // (the model's own middle on the outline's)
            let at = c - roads::right(heading) * pick.3.x - roads::dir(heading) * pick.3.y;
            let k = tile_of(at);
            let Some(doc) = self.doc.as_mut() else { break };
            if !doc.tiles.contains_key(&k) {
                continue;
            }
            self.history.touch_tile(doc, k);
            let id = doc.new_id();
            let org = tile_origin(k);
            let o = MapObject { file: pick.0.clone(), id, pos: [at.x - org.x, at.y - org.y, 0.0], rot: [heading, 0.0, 0.0], ..Default::default() };
            let t = doc.tiles.get_mut(&k).unwrap();
            t.tile.objects.push(o);
            t.touch_content();
            n += 1;
        }
        if n == 0 {
            self.history.cancel();
        } else {
            self.history.touch_global(self.doc.as_ref().unwrap());
            self.history.commit();
        }
        n
    }

    /// Stops put down where OpenStreetMap has them (`(where, name)`), each at the kerb of
    /// the lane nearest to it as a stop placed by hand stands; one with no lane within 25 m,
    /// or a stop the map has within 10 m, is left out. One undo step; how many were put.
    pub fn place_osm_stops(&mut self, assets: &mut Assets, stops: &[(DVec2, String)], rel: &str) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let lht = doc.global.left_hand_traffic;
        // where the map's stops stand (the ones put here count too)
        let mut stood: Vec<DVec2> = doc.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().filter(|o| o.extra.len() >= 4 && o.flag == 7).map(move |o| tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1]))).collect();
        self.history.begin(tr("Stops from OpenStreetMap", "Остановки из OpenStreetMap"));
        let mut n = 0;
        for (p, name) in stops {
            let Some(doc) = self.doc.as_ref() else { break };
            let (lanes, _) = crate::lanes::near(doc, assets, *p, 25.0);
            let best = lanes.iter().filter(|l| l.kind == 0).filter_map(|l| l.nearest(*p).map(|q| (q, l.direction))).filter(|(q, _)| q.2 < 25.0).min_by(|a, b| a.0 .2.total_cmp(&b.0 .2));
            let Some(((q, h, _, _), dir)) = best else {
                log::debug!("osm stop {name} at {p:?}: no lane near ({} lanes)", lanes.len());
                continue;
            };
            let flow = if dir == 1 { roads::norm_deg(h + 180.0) } else { h };
            let kerb = roads::right(flow) * if lht { -1.0 } else { 1.0 };
            let at = q.truncate() + kerb * 3.2;
            if stood.iter().any(|s| (*s - at).length() < 10.0) {
                continue;
            }
            let k = tile_of(at);
            let Some(doc) = self.doc.as_mut() else { break };
            if !doc.tiles.contains_key(&k) {
                continue;
            }
            self.history.touch_tile(doc, k);
            let id = doc.new_id();
            let org = tile_origin(k);
            let label = if name.trim().is_empty() { tr("Stop", "Остановка").to_string() } else { name.trim().to_string() };
            let o = MapObject { file: rel.to_string(), id, pos: [at.x - org.x, at.y - org.y, 0.0], rot: [flow, 0.0, 0.0], extra: crate::stops::StopSettings::new_strings(&label, Default::default()), flag: 7, ..Default::default() };
            let t = doc.tiles.get_mut(&k).unwrap();
            t.tile.objects.push(o);
            t.touch_content();
            stood.push(at);
            n += 1;
        }
        if n == 0 {
            self.history.cancel();
        } else {
            self.history.touch_global(self.doc.as_ref().unwrap());
            self.history.commit();
        }
        n
    }

    /// A car park click with rows on: the first click starts a row, the second fills it to
    /// there with car parks every `parking_step` metres, standing along it.
    pub(super) fn parking_click(&mut self, assets: &mut Assets, lib: &Library) {
        let Some(c) = self.cursor else { return };
        if self.object_type.is_none() {
            self.toast(tr("Pick a car park in the list first", "Сначала выберите парковку в списке"));
            return;
        }
        let Some(a) = self.parking_start.take() else {
            self.parking_start = Some(c);
            return;
        };
        let d = (c - a).truncate();
        let len = d.length();
        if len < 0.5 {
            self.parking_start = Some(c);
            return;
        }
        // (a car's front along the row; the user's turns are added)
        let heading = roads::norm_deg(roads::heading_of(d) + self.place_heading);
        let n = (len / self.parking_step).floor() as usize + 1;
        let step = if n > 1 { len / (n - 1) as f64 } else { 0.0 };
        let dir = d / len;
        let rel = self.object_type.clone().unwrap();
        let abs = assets.object(&rel).map(|m| m.abs_height).unwrap_or(false);
        self.history.begin(tr("Place car parks", "Установка парковок"));
        let auto_terrain = self.auto_terrain;
        let mut placed = 0;
        for i in 0..n {
            let p = a.truncate() + dir * step * i as f64;
            let Some(doc) = self.doc.as_mut() else { return };
            let k = tile_of(p);
            if !doc.tiles.contains_key(&k) {
                continue;
            }
            self.history.touch_tile(doc, k);
            let org = tile_origin(k);
            let id = doc.new_id();
            let z = if abs && auto_terrain { doc.ground(p) } else { 0.0 };
            let t = doc.tiles.get_mut(&k).unwrap();
            t.tile.objects.push(MapObject { file: rel.clone(), id, pos: [p.x - org.x, p.y - org.y, z], rot: [heading, 0.0, 0.0], ..Default::default() });
            t.touch_content();
            placed += 1;
        }
        self.history.commit();
        let _ = lib;
        self.toast(format!("{} {placed}", tr("Car parks placed:", "Парковок поставлено:")));
    }
}
