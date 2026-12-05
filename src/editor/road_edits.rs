//! Roads: drawing, joining and shaping splines.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- roads

    /// A free end near `p` for a spline that is not joined into a road (a footpath, a fence, a
    /// cable). Another of that kind is linked on, so the two run on as one; a road's end is the
    /// place only, and the road keeps its own link.
    pub(super) fn snap_end_point(&self, assets: &mut Assets, p: DVec2, within: f64) -> Option<(Anchor, Option<String>)> {
        let doc = self.doc.as_ref()?;
        let mut best: Option<(f64, Anchor, String)> = None;
        // (the end of a spline without AI paths is caught where it is drawn: `end_snap`)
        let new_mid = self.road_type.as_deref().and_then(|r| assets.spline(r)).map(|m| crate::end_snap::profile_middle(&m, false)).unwrap_or(0.0);
        let starting = self.road_start.is_none();
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                // (a kerb is seen up to some metres beside its line)
                if !roads::can_reach(start, s.length, p, within + 10.0) {
                    continue;
                }
                let m = assets.spline(&s.file);
                if m.as_ref().map(|m| m.def.only_editor).unwrap_or(false) {
                    continue;
                }
                let end_mid = m.as_ref().map(|m| crate::end_snap::profile_middle(m, s.mirror)).unwrap_or(0.0);
                let link = m.as_ref().map(|m| !m.joinable()).unwrap_or(false);
                let same = self.road_type.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(&s.file));
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                for (free, at_end, q, heading, along) in [
                    (s.prev_id == 0, false, c.point_at(0.0), roads::norm_deg(s.heading + 180.0), s.heading),
                    (s.next_id == 0, true, c.end_point(), roads::norm_deg(c.heading_at(s.length)), c.heading_at(s.length)),
                ] {
                    if !free {
                        continue;
                    }
                    let (seen, pos) = crate::end_snap::catch(q, along, heading, end_mid, new_mid, starting, same);
                    let d = (seen.truncate() - p).length();
                    if d < within && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                        // (linked only where the two lines meet: another kerb put beside the
                        // line keeps the end's way, not its link)
                        let spline = (link && (pos - q).length() < 0.01).then_some((*k, s.id, at_end));
                        best = Some((d, Anchor { pos, heading, spline, ..Default::default() }, s.file.clone()));
                    }
                }
            }
        }
        best.map(|b| (b.1, Some(b.2)))
    }

    /// Free spline ends and junction connectors near a point.
    /// (and the spline type that is there, which a road started from it goes on with)
    pub(super) fn snap_anchor(&self, assets: &mut Assets, p: DVec2, within: f64) -> Option<(Anchor, Option<String>)> {
        let doc = self.doc.as_ref()?;
        // over a junction's plate: the plate itself is the place (a road starts from its
        // middle, as a new arm, or runs into it), not the road ends and middles at its edge
        if !self.drawing_paths() && !self.drawing_track(assets) && self.plate_at(assets, p).is_some() {
            return None;
        }
        let mut best: Option<(f64, Anchor, Option<String>)> = None;
        let mut consider = |d: f64, a: Anchor, file: &str| {
            if d < within && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, a, (!file.trim().is_empty()).then(|| file.to_string())));
            }
        };
        // (a track joins tracks, a road roads: rails and asphalt only cross)
        let track = self.drawing_track(assets);
        // the connectors of openMapper's own junctions: a road's end at one is an arm of the
        // junction, not a loose end to go on from (a new road from there is drawn out of the
        // plate itself, as a new arm)
        let mut plate_edges: Vec<DVec2> = Vec::new();
        for (k, t) in &doc.tiles {
            if !roads::tile_near(tile_origin(*k), tile_size(), p, within + roads::HELPER_REACH) {
                continue;
            }
            for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file)) {
                let Some(model) = assets.object(&o.file) else { continue };
                let world = doc.object_world(*k, o, model.abs_height);
                let m = object_matrix(DVec3::ZERO, o.rot);
                plate_edges.extend(model.helpers.iter().map(|(h, _)| (world + m.transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3()).truncate()));
            }
        }
        let at_plate = |q: DVec3| !track && plate_edges.iter().any(|e| (*e - q.truncate()).length() < 3.0);
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                if !roads::can_reach(start, s.length, p, within + 5.0) {
                    continue;
                }
                if assets.spline(&s.file).map(|m| !m.joinable() || m.is_track() != track).unwrap_or(true) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                if s.prev_id == 0 && !at_plate(c.point_at(0.0)) {
                    let a = c.point_at(0.0);
                    consider((a.truncate() - p).length(), Anchor { pos: a, heading: roads::norm_deg(s.heading + 180.0), spline: Some((*k, s.id, false)), ..Default::default() }, &s.file);
                }
                if s.next_id == 0 && !at_plate(c.end_point()) {
                    let e = c.end_point();
                    consider((e.truncate() - p).length(), Anchor { pos: e, heading: roads::norm_deg(c.heading_at(s.length)), spline: Some((*k, s.id, true)), ..Default::default() }, &s.file);
                }
            }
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
                for (h, file) in &model.helpers {
                    // (h[3]: the way out of the junction, in the object's frame)
                    let q = world + m.transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3();
                    let d = (q.truncate() - p).length();
                    // (a connector a road already ends at is taken: a new road does not start
                    // there, on top of that road)
                    if d < within && self.spline_end_at(assets, q.truncate()) {
                        continue;
                    }
                    consider(d, Anchor { pos: q, heading: roads::norm_deg(h[3] as f64 + o.rot[0]), ..Default::default() }, file);
                }
            }
        }
        if best.is_some() {
            return best.map(|b| (b.1, b.2));
        }
        // no end near: a point in the middle of a road (the road is cut there). A track's
        // middle is joined only by a switch: with Auto-Switch off, tracks meet at ends only.
        if track && !self.auto_switches {
            return None;
        }
        let mut mid: Option<(f64, Anchor, String)> = None;
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                if (start - p).length() > s.length + 40.0 {
                    continue;
                }
                let Some(m) = assets.spline(&s.file) else { continue };
                // (only roads one sees: not a fence, a footpath, or the invisible AI splines
                // under a map's roads; and of the family drawn)
                if !m.joinable() || m.is_track() != track {
                    continue;
                }
                let hw = m.half_width as f64;
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let n = (s.length / 1.0).ceil().max(2.0) as usize;
                for i in 1..n {
                    let at = s.length * i as f64 / n as f64;
                    // (right at a joint of two splines too: the cut goes just inside one)
                    if at < 0.6 || at > s.length - 0.6 {
                        continue;
                    }
                    let q = c.point_at(at);
                    let d = (q.truncate() - p).length();
                    if d < hw + 2.0 && mid.as_ref().map(|b| d < b.0).unwrap_or(true) {
                        mid = Some((d, Anchor { pos: q, heading: roads::norm_deg(c.heading_at(at) + 90.0), mid: Some((*k, s.id, at, hw)), ..Default::default() }, s.file.clone()));
                    }
                }
            }
        }
        if let Some(m) = mid {
            return Some((m.1, Some(m.2)));
        }
        // nothing a road joins: the ends of the other splines one sees (a kerb, a wall, a
        // footpath) are still places to start from, the point only, nothing joined to it
        let mut end: Option<(f64, Anchor, String)> = None;
        // (a kerb's end is caught where it is drawn, the middle of its profile: `end_snap`)
        let new_mid = self.road_type.as_deref().and_then(|r| assets.spline(r)).map(|m| crate::end_snap::profile_middle(&m, false)).unwrap_or(0.0);
        let starting = self.road_start.is_none();
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                // (a kerb is seen up to some metres beside its line)
                if (start - p).length() > s.length + within + 10.0 {
                    continue;
                }
                let Some(m) = assets.spline(&s.file) else { continue };
                let end_mid = crate::end_snap::profile_middle(&m, s.mirror);
                if m.joinable() || m.def.only_editor || m.is_track() != track {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                for (q, heading, along) in [(c.point_at(0.0), roads::norm_deg(s.heading + 180.0), s.heading), (c.end_point(), roads::norm_deg(c.heading_at(s.length)), c.heading_at(s.length))] {
                    let (seen, pos) = crate::end_snap::catch(q, along, heading, end_mid, new_mid, starting, false);
                    let d = (seen.truncate() - p).length();
                    if d < within && end.as_ref().map(|b| d < b.0).unwrap_or(true) {
                        end = Some((d, Anchor { pos, heading, spline: None, mid: None }, s.file.clone()));
                    }
                }
            }
        }
        end.map(|m| (m.1, Some(m.2)))
    }

    /// A road's end (either) lies within a metre of `p`.
    pub(super) fn spline_end_at(&self, assets: &mut Assets, p: DVec2) -> bool {
        let Some(doc) = self.doc.as_ref() else { return false };
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                if !roads::can_reach(start, s.length, p, 2.0) || assets.spline(&s.file).map(|m| !m.joinable()).unwrap_or(true) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                if (c.point_at(0.0).truncate() - p).length() < 1.0 || (c.end_point().truncate() - p).length() < 1.0 {
                    return true;
                }
            }
        }
        false
    }

    /// The road drawn is joined to what is near: its ends take the ends of roads and the places
    /// of junction pieces, a junction plate takes it as an arm, junctions are made where it meets
    /// roads. Not for a cable, a fence or a wall (nothing drives on them), not with the option
    /// off and not while Ctrl is held.
    pub(super) fn joins(&self, assets: &mut Assets) -> bool {
        if !self.snap_roads || self.ctrl_held {
            return false;
        }
        self.drawing_paths() || self.road_type.as_deref().and_then(|r| assets.spline(r)).map(|m| m.joinable()).unwrap_or(true)
    }

    /// The type being drawn is a track (rails meet in switches, not junctions).
    pub(super) fn drawing_track(&self, assets: &mut Assets) -> bool {
        !self.drawing_paths() && self.road_type.as_deref().and_then(|r| assets.spline(r)).map(|m| m.is_track()).unwrap_or(false)
    }

    /// A switch with its toe at `toe`, opening towards `heading`, its branch to the left or
    /// right: the plan and its diverging heel (place, heading out of the switch). None while
    /// the switch's model loads, or where the installation has none.
    pub(super) fn switch_plan(&self, assets: &mut Assets, toe: DVec3, heading: f64, left: bool) -> Option<(crate::switches::Plan, (DVec3, f64))> {
        if !self.auto_switches {
            return None;
        }
        let track = self.road_type.as_deref()?;
        let rel = self.best_switch(assets, track, left);
        let model = assets.object(&rel)?;
        let shape = crate::switches::Shape::of(&model)?;
        let (mut pos, out) = shape.world(shape.branch, toe, heading);
        pos.z = self.doc.as_ref().map(|d| d.ground(pos.truncate())).unwrap_or(toe.z);
        let plan = crate::switches::Plan { rel, toe, heading, length: shape.length(), origin: shape.origin(toe, heading), turned: shape.turned };
        Some((plan, (pos, out)))
    }

    /// The switch that looks most like the track (the one whose model shares the most of
    /// its textures; while the models load, the stock one for its kind).
    pub(super) fn best_switch(&self, assets: &mut Assets, track: &str, left: bool) -> String {
        let name = |p: &std::path::PathBuf| p.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
        let track_tex: Vec<String> = assets.spline(track).map(|m| m.materials.iter().filter_map(|t| t.texture.as_ref().map(name)).collect()).unwrap_or_default();
        let mut best: Option<(i32, String)> = None;
        for c in self.switch_catalogue.iter().filter(|c| c.left == left) {
            let Some(m) = assets.object(&c.rel) else { continue };
            let tex: Vec<String> = m.parts.iter().flat_map(|p| p.materials.iter()).filter_map(|t| t.texture.as_ref().map(name)).collect();
            let score = crate::switches::fit(track, &track_tex, &c.rel, &tex);
            if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, c.rel.clone()));
            }
        }
        best.map(|b| b.1).unwrap_or_else(|| crate::switches::object_for(track, left))
    }

    /// The way a spline runs at a point in its middle (degrees).
    pub(super) fn heading_in(&self, mid: ((i32, i32), i64, f64, f64)) -> Option<f64> {
        let (k, id, at, _) = mid;
        let s = self.doc.as_ref()?.spline(k, id)?;
        Some(omsi_geometry::SplineCurve::from_map(s, tile_origin(k)).heading_at(at))
    }

    /// The kind of lane the AI path type carries (0 cars, 1 people).
    pub(super) fn path_kind(&self, assets: &mut Assets) -> i32 {
        self.path_type.as_deref().and_then(|r| assets.spline(r)).and_then(|m| m.def.paths.first().map(|p| p.kind)).unwrap_or(0)
    }

    /// Where an AI path may start (`starting`) or end near a point: a lane end of its kind
    /// that traffic leaves by (to start) or comes in by (to end), else a point along a lane,
    /// heading the way its traffic goes.
    pub(super) fn snap_lane(&self, assets: &mut Assets, p: DVec2, starting: bool) -> Option<(Anchor, Option<String>)> {
        let kind = self.path_kind(assets);
        self.snap_lane_kind(assets, p, starting, kind)
    }

    /// The lane of `kind` near a point to join: its end, else a place along it.
    pub(super) fn snap_lane_kind(&self, assets: &mut Assets, p: DVec2, starting: bool, kind: i32) -> Option<(Anchor, Option<String>)> {
        let doc = self.doc.as_ref()?;
        let (lanes, ends) = crate::lanes::near(doc, assets, p, 80.0);
        let file = self.path_type.clone();
        let end = ends
            .iter()
            .filter(|e| e.kind == kind && if starting { e.exit } else { e.entry })
            .map(|e| ((e.pos.truncate() - p).length(), e))
            .filter(|(d, _)| *d < 4.0)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, e)) = end {
            return Some((Anchor { pos: e.pos, heading: e.heading, ..Default::default() }, file));
        }
        let along = lanes
            .iter()
            .filter(|l| l.kind == kind)
            .filter_map(|l| l.nearest(p).map(|n| (n, l.direction, l.spline)))
            .filter(|((_, _, d, _), _, _)| *d < 2.0)
            .min_by(|a, b| a.0 .2.total_cmp(&b.0 .2));
        along.map(|((q, h, _, at), dir, sp)| {
            let flow = if dir == 1 { h + 180.0 } else { h };
            // (on a spline's lane: the spline is cut there when the path is built, so the lane
            // has an end there for the path to join - openOMSI joins lanes only end to end)
            let mid = sp.zip(at).filter(|((_, _, len), at)| *at > 0.6 && *at < len - 0.6).map(|((k, id, _), at)| (k, id, at, 0.0));
            (Anchor { pos: q, heading: roads::norm_deg(if starting { flow } else { flow + 180.0 }), mid, ..Default::default() }, file)
        })
    }

    /// A path starts at a lane end of its own kind: near the end of a footway lane the path type
    /// becomes the footpath, near a street lane's the street.
    pub(super) fn follow_lane_kind(&mut self, assets: &mut Assets, p: DVec2) {
        // (a train's path stays one: a road's lane may well end beside a track)
        if self.path_kind(assets) == 2 {
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        let (_, ends) = crate::lanes::near(doc, assets, p, 12.0);
        let near = ends.iter().filter(|e| e.kind < 2 && (e.pos.truncate() - p).length() < 3.0).min_by(|a, b| (a.pos.truncate() - p).length().total_cmp(&(b.pos.truncate() - p).length()));
        let Some(kind) = near.map(|e| e.kind) else { return };
        if kind != self.path_kind(assets) {
            self.set_path_type((if kind == 1 { "Splines\\invis_sidewalk.sli" } else { "Splines\\Marcel\\invis_street.sli" }).to_string());
        }
    }

    /// The road lane (not an AI path of its own) under the cursor while AI paths are edited: the
    /// road's pieces to make editable, and where it was clicked.
    pub(super) fn road_lane_under_cursor(&self, assets: &mut Assets) -> Option<(Vec<(TileKey, i64)>, DVec2)> {
        let doc = self.doc.as_ref()?;
        let p = self.cursor?.truncate();
        let (lanes, _) = crate::lanes::near(doc, assets, p, 12.0);
        let hit = lanes.iter().filter(|l| l.kind < 2 && l.spline.is_some()).filter_map(|l| l.nearest(p).map(|n| (n.2, l.spline.unwrap()))).filter(|(d, _)| *d < 1.2).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let (k, id, _) = hit.1;
        let file = doc.spline(k, id)?.file.clone();
        if assets.spline(&file).map(|m| m.is_ai_path()).unwrap_or(true) {
            return None;
        }
        // (the road's pieces along it, up to 40 each way: a lane goes on through them)
        let mut pieces = vec![(k, id)];
        for dir in [false, true] {
            let mut cur = doc.spline(k, id)?.clone();
            for _ in 0..40 {
                let n = if dir { cur.next_id } else { cur.prev_id };
                let Some((nk, next)) = (n != 0).then(|| doc.find_spline(n)).flatten() else { break };
                if !next.file.eq_ignore_ascii_case(&file) || pieces.contains(&(nk, n)) {
                    break;
                }
                pieces.push((nk, n));
                cur = next.clone();
            }
        }
        Some((pieces, p))
    }

    /// The AI path nearest to a point picked, with the pieces round it.
    pub fn pick_ai_path_near(&mut self, assets: &mut Assets, p: DVec2) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut best: Option<(f64, TileKey, i64)> = None;
        for (k, t) in &doc.tiles {
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                if !assets.spline(&s.file).map(|m| m.is_ai_path()).unwrap_or(false) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(*k));
                let n = (s.length / 1.0).ceil().max(2.0) as usize;
                for i in 0..=n {
                    let d = (c.point_at(s.length * i as f64 / n as f64).truncate() - p).length();
                    if d < 2.0 && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, *k, s.id));
                    }
                }
            }
        }
        if let Some((_, k, id)) = best {
            self.select_path_pieces(k, id);
        }
    }

    pub(super) fn plan_road(&mut self, assets: &mut Assets) {
        self.road_plan = None;
        self.bay_plan = None;
        if self.bus_pocket && !self.drawing_paths() {
            return self.plan_bay(assets);
        }
        let Some(c) = self.cursor else { return };
        // (an end pulls the cursor only from close by: aimed at a road a little way from its
        // end, the road is joined there, not bent round to the end)
        if self.drawing_paths() && self.road_start.is_none() {
            self.follow_lane_kind(assets, c.truncate());
        }
        let joins = self.joins(assets);
        // (a cable, a fence or a footpath is not joined into a road, but with the option on its
        // end still goes to a free end near the cursor: another of its own kind is linked, a
        // road's end is only the place)
        let found = if self.drawing_paths() {
            self.snap_lane(assets, c.truncate(), self.road_start.is_none())
        } else if joins {
            self.snap_anchor(assets, c.truncate(), 5.0)
        } else if self.snap_roads && !self.ctrl_held {
            self.snap_end_point(assets, c.truncate(), 5.0)
        } else {
            None
        };
        self.road_snap_file = found.as_ref().and_then(|f| f.1.clone());
        let snap = found.map(|f| f.0);
        // (the start end itself is not a target)
        let snap = snap.filter(|a| self.road_start.as_ref().map(|(s, _)| (s.pos - a.pos).length() > 1.0).unwrap_or(true));
        self.road_snap = snap;
        let Some((mut start, fixed)) = self.road_start else { return };
        // (the face of an object under the cursor: a road laid over a bridge's deck, a platform
        // or a ramp takes its height there, and the face its edge. A road end or a junction it
        // is to join comes first.)
        let surface = (self.snap_surface && snap.is_none()).then_some(self.surface).flatten();
        // (not joined into the road: the end is the place the new one is drawn to. One of its
        // own kind keeps that end's direction and is linked; a road's end does not, so the new
        // one is not bent round onto the road and does not take the road's link)
        // (a kerb's end that is not linked, the new one put beside its line, keeps its way)
        let onto_road = self.road_snap_file.as_deref().and_then(|f| assets.spline(f)).map(|m| m.joinable()).unwrap_or(true);
        let laid_on = snap.filter(|_| !joins && !self.drawing_paths() && onto_road && snap.is_some_and(|a| a.spline.is_none()));
        let mut target = if let Some(a) = laid_on {
            a.pos.truncate()
        } else {
            match (snap.is_some(), surface) {
                (true, _) => c.truncate(),
                (false, Some(q)) => q.truncate(),
                (false, None) => self.snap_point(c.truncate()),
            }
        };
        // a straight from a free start: its heading to whole steps
        if !fixed && snap.is_none() && surface.is_none() && self.snap_angle {
            let d = target - start.pos.truncate();
            target = start.pos.truncate() + roads::dir(snap_deg(roads::heading_of(d), self.angle_step)) * d.length();
        }
        let mut end_anchor = if laid_on.is_some() { None } else { snap };
        // into a junction plate: it is cut back to the edge and becomes an arm. Aimed at the
        // middle, to its centre; aimed a few metres beside it, straight on where it is aimed,
        // an arm of its own off the middle: streets that meet a road a little apart are not
        // bent round into one crossing (#142)
        self.road_plate_end = None;
        if snap.is_none() && !self.drawing_paths() && joins {
            if let Some(p) = self.plate_at(assets, c.truncate()) {
                target = plate_entry(start.pos.truncate(), c.truncate(), p.1.truncate(), p.2);
                self.road_plate_end = Some(p);
            }
        }
        // tracks branch off and run into one another as switches: along the track, not
        // across it
        let track = self.drawing_track(assets);
        let mut fixed = fixed;
        self.switch_plans.clear();
        if track {
            if let Some(h) = start.mid.and_then(|m| self.heading_in(m)) {
                // (the way along the track that leans towards where the new one goes, and the
                // side it goes off to)
                let towards = target - start.pos.truncate();
                let travel = if roads::dir(h).dot(towards) >= 0.0 { h } else { roads::norm_deg(h + 180.0) };
                let left = towards.dot(roads::right(travel)) < 0.0;
                match self.switch_plan(assets, start.pos, travel, left) {
                    // a switch: the new track leaves from its diverging heel
                    Some((plan, (pos, heading))) => {
                        start.pos = pos;
                        start.heading = heading;
                        self.switch_plans.push(plan);
                    }
                    None => start.heading = travel,
                }
                fixed = true;
            }
            if let Some(a) = snap.filter(|a| a.mid.is_some()) {
                if let Some(h) = self.heading_in(a.mid.unwrap()) {
                    // a switch whose heels face the new track: it arrives at the diverging one
                    let from = start.pos.truncate() - a.pos.truncate();
                    let open = if roads::dir(h).dot(from) >= 0.0 { h } else { roads::norm_deg(h + 180.0) };
                    let left = from.dot(roads::right(open)) < 0.0;
                    match self.switch_plan(assets, a.pos, open, left) {
                        Some((plan, (pos, heading))) => {
                            target = pos.truncate();
                            end_anchor = Some(Anchor { pos, heading, ..Default::default() });
                            self.switch_plans.push(plan);
                        }
                        None => {
                            target = a.pos.truncate();
                            end_anchor = Some(Anchor { pos: a.pos, heading: open, ..Default::default() });
                        }
                    }
                }
            }
        }
        // joining a road in its middle: the new road meets its edge, coming straight at it
        if let Some(a) = snap.filter(|a| a.mid.is_some() && !self.drawing_paths() && !track) {
            let (_, _, _, hw) = a.mid.unwrap();
            let from = start.pos.truncate();
            let d = (a.pos.truncate() - from).normalize_or_zero();
            // (a junction is made at the centre line; without one the road stops at the edge)
            target = if self.auto_junctions { a.pos.truncate() } else { a.pos.truncate() - d * hw };
            end_anchor = None;
        }
        // leaving a road from its middle: from its centre line (a junction) or its edge
        if let (Some((_, _, _, hw)), false, false, false) = (start.mid, self.auto_junctions, self.drawing_paths(), track) {
            let d = (target - start.pos.truncate()).normalize_or_zero();
            start.pos += DVec3::new(d.x, d.y, 0.0) * hw;
        }
        let typed = self.typed();
        let z0 = start.pos.z;
        // numbers typed or the straight lock: the road is drawn by them, not to what the
        // cursor is near
        if (typed.any() || self.straight_lock) && !self.drawing_paths() {
            let Some(segs) = crate::draw::plan(start.pos.truncate(), fixed.then_some(start.heading), self.snap_point(c.truncate()), &typed, self.straight_lock) else { return };
            self.road_snap = None;
            let end = segs.last().unwrap().end();
            let z1 = if self.keep_height { z0 + self.typed_rise() } else if !self.auto_terrain { z0 } else { self.doc.as_ref().map(|d| d.ground(end)).unwrap_or(c.z) };
            self.road_plan = Some((segs, z0, z1, None));
            return;
        }
        // (a cursor on the plane far beyond the map, looking at the horizon: no road there)
        let Some(segs) = roads::plan(&start, fixed, target, end_anchor.as_ref()).filter(|s| roads::total_length(s) <= crate::draw::MAX_LENGTH) else { return };
        let z1 = match snap {
            _ if self.road_plate_end.is_some() => self.road_plate_end.unwrap().1.z,
            Some(a) => a.pos.z,
            None if surface.is_some() => surface.unwrap().z,
            None if self.keep_height => z0 + self.typed_rise(),
            None if !self.auto_terrain => z0,
            None => c.z,
        };
        self.road_plan = Some((segs, z0, z1, snap));
    }

    pub(super) fn road_click(&mut self, assets: &mut Assets, lib: &Library) {
        let Some(rel) = self.road_type.clone() else {
            self.toast(tr("Pick a road type in the catalogue first", "Сначала выберите тип дороги в каталоге"));
            return;
        };
        let Some(c) = self.cursor else { return };
        if self.road_start.is_none() {
            // a road started from another one goes on with its type
            if self.inherit_type && !self.drawing_paths() {
                if let (Some(_), Some(f)) = (self.road_snap, self.road_snap_file.clone()) {
                    if lib.find(&f).is_some() && assets.spline(&f).is_some() {
                        self.road_type = Some(f);
                    }
                }
            }
            match self.road_snap {
                // (from the middle of a road the heading is free)
                Some(a) if a.mid.is_some() && !self.drawing_paths() => self.road_start = Some((a, false)),
                Some(a) => self.road_start = Some((a, true)),
                None => {
                    // from inside a junction plate: from its centre, as a new arm of it
                    self.road_plate_start = if self.joins(assets) { self.plate_at(assets, c.truncate()) } else { None };
                    // (on a face of an object: the road starts on it, at its height)
                    let on_face = (self.snap_surface && self.road_plate_start.is_none()).then_some(self.surface).flatten();
                    let (q, z) = match on_face {
                        Some(q) => (q.truncate(), q.z),
                        None => {
                            let q = self.snap_point(c.truncate());
                            (q, self.doc.as_ref().map(|d| d.ground(q)).unwrap_or(c.z))
                        }
                    };
                    let pos = self.road_plate_start.map(|p| p.1).unwrap_or(DVec3::new(q.x, q.y, z));
                    self.road_start = Some((Anchor { pos, ..Default::default() }, false));
                }
            }
            return;
        }
        let Some((segs, z0, z1, end)) = self.road_plan.clone() else {
            self.error(tr("That bend is too sharp", "Слишком крутой поворот"));
            return;
        };
        let (start, _) = self.road_start.unwrap();
        let half = assets.spline(&rel).map(|m| m.half_width).unwrap_or(4.0);
        // a road met in its middle is cut in two there: the joint is where a junction goes
        let mids: Vec<_> = [start.mid, end.and_then(|e| e.mid)].into_iter().flatten().collect();
        let end_link = end.filter(|e| e.mid.is_none());
        let start_link = if start.mid.is_some() { Anchor { spline: None, ..start } } else { start };
        let made = self.build_road(assets, &rel, &segs, z0, z1, start_link, end_link, half as f64);
        let mut last = made.as_ref().and_then(|m| m.last().copied());
        if let Some(made) = &made {
            if self.drawing_track(assets) {
                // a switch: the track met is cut where the new one leaves or joins it, so the
                // rails' lanes have ends there for trains to choose between
                let plans = std::mem::take(&mut self.switch_plans);
                let switched = !plans.is_empty();
                if let Some(doc) = self.doc.as_mut() {
                    if plans.is_empty() {
                        for (k, id, at, _) in mids {
                            doc.split_spline(k, id, at);
                        }
                    }
                    // the switch objects, the main track taken out under them; where the main
                    // track bends, it is brought round to the switch's straight heel again
                    for p in &plans {
                        let Some(laid) = crate::switches::lay(doc, p) else { continue };
                        if let (Some(r), Some(shape)) = (laid.rejoin, assets.object(&p.rel).and_then(|m| crate::switches::Shape::of(&m))) {
                            let heel = shape.world(shape.straight, p.toe, p.heading);
                            rejoin_track(doc, r, heel);
                        }
                    }
                }
                if switched {
                    self.toast(tr("Switch made", "Стрелка создана"));
                }
            } else if self.auto_junctions && !self.drawing_paths() && self.joins(assets) {
                let start_mid = start.mid.map(|m| (m, start.pos));
                let end_mid = end.and_then(|e| e.mid.map(|m| (m, e.pos)));
                let n = self.make_junctions(assets, made, half as f64, start_mid, end_mid);
                if n > 0 {
                    self.toast(format!("{} {n}", tr("Junctions made:", "Перекрёстков создано:")));
                }
                if self.auto_adapt {
                    self.adapt_joints(assets, [start.spline, end.and_then(|e| e.spline)].into_iter().flatten().collect());
                }
                // drawing goes on from the road's end, if a junction has not taken it
                last = last.filter(|l| self.doc.as_ref().map(|d| d.spline(l.0, l.1).is_some()).unwrap_or(false));
            } else if let Some(doc) = self.doc.as_mut() {
                for (k, id, at, _) in mids {
                    doc.split_spline(k, id, at);
                }
            }
            // a road from or into a junction plate: cut back to its edge, an arm of it
            let plates = [(self.road_plate_start.take(), made.first().copied(), false), (self.road_plate_end.take(), made.last().copied(), true)];
            for (plate, end, at_end) in plates {
                let (Some((jid, _, r)), Some((k, sid))) = (plate, end) else { continue };
                let Some(doc) = self.doc.as_mut() else { break };
                if let Some(arm) = doc.trim(k, sid, at_end, r) {
                    self.pending_arms.entry(jid).or_default().push(crate::junction::Arm { key: arm.0, id: arm.1, at_end: arm.2 });
                    self.pending_rebuild.push(jid);
                    if at_end {
                        last = None;
                    }
                }
            }
            self.finish_step();
        }
        let made = if end.is_none() { last } else { made.and_then(|m| m.last().copied()) };
        let _ = lib;
        match (made, end) {
            (Some(last), None) if self.keep_drawing => {
                // go on from the end just made
                let (k, id) = last;
                let doc = self.doc.as_ref().unwrap();
                if let Some(s) = doc.spline(k, id) {
                    let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
                    self.road_start = Some((Anchor { pos: c.end_point(), heading: roads::norm_deg(c.heading_at(s.length)), spline: Some((k, id, true)), ..Default::default() }, true));
                }
            }
            _ => {
                self.road_start = None;
            }
        }
        self.road_plan = None;
    }

    /// Where a road was drawn on from the end of another of a different width (`ends`: the
    /// old road's ends, as (tile, id, at its end)), cut both back and lay a plate between
    /// them that tapers from one width to the other.
    pub(super) fn adapt_joints(&mut self, assets: &mut Assets, ends: Vec<(TileKey, i64, bool)>) {
        self.adapt_joints_by(assets, ends, 5.0);
    }

    /// [`Editor::adapt_joints`] with the taper `ratio` as metres cut back per metre of
    /// difference in half width (5: 1:10 over both sides; a bus pocket's is steeper).
    pub(super) fn adapt_joints_by(&mut self, assets: &mut Assets, ends: Vec<(TileKey, i64, bool)>, ratio: f64) -> usize {
        let (Some(content), asphalt) = (self.content_dir.clone(), self.asphalt.clone()) else { return 0 };
        let follow = self.follow_ground;
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let mut made = 0;
        for (k, id, at_end) in ends {
            let Some(s) = doc.spline(k, id) else { continue };
            let next = if at_end { s.next_id } else { s.prev_id };
            let Some((nk, n)) = doc.find_spline(next).map(|(nk, n)| (nk, n.clone())) else { continue };
            let n_end = n.next_id == id && n.prev_id != id;
            let (a, b) = (crate::junction::Arm { key: k, id, at_end }, crate::junction::Arm { key: nk, id: n.id, at_end: n_end });
            let Some(step) = width_step(doc, assets, &a, &b) else { continue };
            let back = taper_back_by(step, ratio);
            // (a road too short for the taper stays joined as it is)
            if reach_along(doc, k, id, at_end) < back + 1.0 || reach_along(doc, nk, n.id, n_end) < back + 1.0 {
                continue;
            }
            self.history.touch_tile(doc, k);
            self.history.touch_tile(doc, nk);
            self.history.touch_global(doc);
            let arms: Vec<crate::junction::Arm> = [(k, id, at_end), (nk, n.id, n_end)].into_iter().filter_map(|(k, id, e)| doc.trim(k, id, e, back)).map(|x| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }).collect();
            // (counted only where the plate was laid: a bare bend is no taper)
            if arms.len() == 2 && join_two(doc, assets, true, follow, &content, asphalt.as_deref(), &arms[0], &arms[1]) {
                made += 1;
            }
        }
        made
    }

    /// Make the splines of a planned road. Returns the last one.
    pub(super) fn build_road(&mut self, assets: &mut Assets, rel: &str, segs: &[Seg], z0: f64, z1: f64, start: Anchor, end: Option<Anchor>, half: f64) -> Option<Vec<(TileKey, i64)>> {
        let doc = self.doc.as_mut()?;
        let pieces = roads::split(segs, 50.0);
        for p in &pieces {
            if !doc.tiles.contains_key(&tile_of(p.start)) {
                self.error(tr("The road leaves the map: add tiles there first", "Дорога выходит за карту: сначала добавьте тайлы"));
                return None;
            }
        }
        self.history.begin(tr("Build road", "Строительство дороги"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        self.lay_road(assets, rel, &pieces, z0, z1, start, end, half)
    }

    /// The splines of a road, cut into pieces (`roads::split`), put into the map, linked to
    /// what its ends meet; inside an open step that keeps every tile.
    pub(crate) fn lay_road(&mut self, assets: &mut Assets, rel: &str, pieces: &[Seg], z0: f64, z1: f64, start: Anchor, end: Option<Anchor>, half: f64) -> Option<Vec<(TileKey, i64)>> {
        self.lay_road_with(assets, rel, pieces, z0, z1, start, end, half, None)
    }

    /// As `lay_road`, with the heights and grades at the joints given (a designed profile: the
    /// ground is then not brought to the road, the road keeps its own heights).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lay_road_with(&mut self, assets: &mut Assets, rel: &str, pieces: &[Seg], z0: f64, z1: f64, start: Anchor, end: Option<Anchor>, half: f64, given: Option<Vec<(f64, f64)>>) -> Option<Vec<(TileKey, i64)>> {
        let pieces = pieces.to_vec();
        let designed = given.is_some();
        // (the heights before the map is borrowed to be written: with Surface on, the whole
        // road takes the surface under it, not only its two ends)
        let profile = match given {
            Some(p) if p.len() == pieces.len() + 1 => p,
            _ => {
                let doc = self.doc.as_ref()?;
                self.road_heights(assets, doc, &pieces, z0, z1)
            }
        };
        // (on a left-hand map a road whose lanes keep right is laid mirrored, which turns its
        // lanes round; drawn on from a road of the same type it goes on as that one is)
        let keeps_left_map = self.doc.as_ref().map(|d| d.global.left_hand_traffic).unwrap_or(false);
        let mirror = {
            let from_start = start.spline.and_then(|(k, id, _)| self.doc.as_ref()?.spline(k, id)).filter(|s| s.file.eq_ignore_ascii_case(rel)).map(|s| s.mirror);
            from_start.unwrap_or_else(|| keeps_left_map && assets.spline(rel).map(|m| keeps_right(&m) && symmetric(&m)).unwrap_or(false))
        };
        let doc = self.doc.as_mut()?;
        let mut made: Vec<(TileKey, i64)> = Vec::new();
        let ids: Vec<i64> = pieces.iter().map(|_| doc.new_id()).collect();
        let mut curves = Vec::new();
        let mut chain = 0.0;
        for (i, p) in pieces.iter().enumerate() {
            // (a piece cut at the map's north or east edge starts on the line between a tile
            // and the one beyond it, which the map may not have: the tile it runs into then)
            let mut k = tile_of(p.start);
            if !doc.tiles.contains_key(&k) {
                let (s, c) = p.heading.to_radians().sin_cos();
                k = tile_of(p.start + DVec2::new(s, c) * (p.length * 0.5).min(0.5));
            }
            if !doc.tiles.contains_key(&k) {
                continue;
            }
            let org = tile_origin(k);
            let sp = piece_spline(rel, p, &profile, i, org);
            let sp = MapSpline {
                id: ids[i],
                prev_id: if i > 0 { ids[i - 1] } else { 0 },
                next_id: if i + 1 < ids.len() { ids[i + 1] } else { 0 },
                // (textures run on across the joints)
                tex_offset: chain,
                map_chain_offset: Some(chain),
                mirror,
                ..sp
            };
            chain += p.length;
            curves.push(omsi_geometry::SplineCurve::from_map(&sp, org));
            let Some(t) = doc.tiles.get_mut(&k) else { continue };
            t.tile.splines.push(sp);
            t.touch_content();
            made.push((k, ids[i]));
        }
        // link the ends to what they meet (whether it is still there with that end free: a
        // one-sided link would point at nothing)
        let link = |doc: &mut Document, at: Option<(TileKey, i64, bool)>, mine: i64| -> bool {
            let mut linked = false;
            if let Some((k, id, at_end)) = at {
                if let Some(t) = doc.tiles.get_mut(&k) {
                    if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
                        if at_end && s.next_id == 0 {
                            s.next_id = mine;
                            linked = true;
                        } else if !at_end && s.prev_id == 0 {
                            s.prev_id = mine;
                            linked = true;
                        }
                    }
                    t.touch_content();
                }
            }
            linked
        };
        if let Some((k, id, at_end)) = start.spline {
            let first = made[0];
            // (drawn on from a road, the new road's chain goes on from that road's, as the game
            // walks it along the links: counted from 0, a row near its start lay before its
            // spline and was drawn neither by the game nor here, #131)
            let from = doc.spline(k, id).map(|s| if at_end { crate::place::chain_offset_of(doc, s) + s.length } else { s.length }).unwrap_or(0.0);
            if link(doc, start.spline, first.1) {
                if let Some(t) = doc.tiles.get_mut(&first.0) {
                    if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == first.1) {
                        s.prev_id = id;
                    }
                }
                for &(mk, mid) in &made {
                    if let Some(s) = doc.tiles.get_mut(&mk).and_then(|t| t.tile.splines.iter_mut().find(|s| s.id == mid)) {
                        s.map_chain_offset = s.map_chain_offset.map(|o| o + from);
                    }
                }
            }
        }
        if let Some(e) = end {
            if let Some((_, id, _)) = e.spline {
                let last = *made.last().unwrap();
                if link(doc, e.spline, last.1) {
                    if let Some(t) = doc.tiles.get_mut(&last.0) {
                        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == last.1) {
                            s.next_id = id;
                        }
                    }
                    // (drawn into a road's start: that road's chain goes on from the new one's,
                    // or the rows put on it are refused by the game, #155)
                    if let Some((ek, _, false)) = e.spline {
                        for (k, sid, to) in crate::rows::chain_carried_on(doc, last, ek, id) {
                            self.history.touch_tile(doc, k);
                            crate::rows::set_chain_offset(doc, k, sid, to);
                        }
                    }
                }
            }
        }
        // (a road laid on a surface keeps that surface: the ground under it is not raised up to it)
        if !designed && self.follow_ground && self.auto_terrain && !self.keep_height && !self.snap_surface && !(self.tool == Tool::Logic) {
            conform_ground(doc, &curves, half);
        }
        // (the step stays open: the caller may cut the road it joined, in the same step)
        Some(made)
    }

    /// Heights at the joints of a planned road. With Surface on, each joint takes the face or
    /// the road under it (the ground only where there is neither), and may be as steep as that
    /// surface. Otherwise the ground, no steeper than 10 %.
    pub(super) fn road_heights(&self, assets: &mut Assets, doc: &Document, pieces: &[Seg], z0: f64, z1: f64) -> Vec<(f64, f64)> {
        if self.keep_height || !self.auto_terrain {
            even_profile(pieces, z0, z1)
        } else if self.snap_surface {
            let hide = self.hide[2];
            road_profile(pieces, z0, z1, &mut |p| cover_z(doc, assets, hide, p), false)
        } else {
            road_profile(pieces, z0, z1, &mut |p| doc.ground(p), true)
        }
    }

    /// Roads from OpenStreetMap built as if drawn one after the other (in `osm::roads`'
    /// order; a one-way road with `oneway`'s type when there is one): each joins the roads it meets with junctions, or goes on from a road end in
    /// line with it; one undo step. A road lying mostly on a road the map had is left out
    /// (built before). Gives back how many roads and junctions were made.
    pub fn build_osm(&mut self, assets: &mut Assets, list: &[crate::osm::Road], types: &[(crate::osm::Class, String)], oneway: Option<&str>) -> (usize, usize) {
        // (the types' widths and kinds first, and the map's own roads': junctions are made
        // only with roads whose kind is known)
        let t0 = Instant::now();
        let mut files: Vec<String> = types.iter().map(|t| t.1.clone()).chain(oneway.map(str::to_string)).collect();
        if let Some(doc) = self.doc.as_ref() {
            let mut seen = std::collections::HashSet::new();
            files.extend(doc.tiles.values().flat_map(|t| t.tile.splines.iter().filter(|s| !s.deleted).map(|s| s.file.clone())).filter(|f| seen.insert(f.to_lowercase())));
        }
        for t in &files {
            while assets.spline(t).is_none() && !assets.spline_failed(t) && t0.elapsed().as_secs() < 20 {
                assets.poll();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        // (and the switches' models, where tracks branch: their shape places the new track)
        if self.auto_switches && list.iter().any(|r| r.class.is_track()) {
            let rels: Vec<String> = self.switch_catalogue.iter().map(|c| c.rel.clone()).collect();
            for r in &rels {
                while assets.object(r).is_none() && !assets.object_failed(r) && t0.elapsed().as_secs() < 25 {
                    assets.poll();
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
        let Some(doc) = self.doc.as_ref() else { return (0, 0) };
        // where the map's roads run, every 3 m in 10 m cells
        let cell = |p: DVec2| ((p.x / 10.0).floor() as i64, (p.y / 10.0).floor() as i64);
        let mut had: std::collections::HashMap<(i64, i64), Vec<DVec2>> = Default::default();
        for (k, t) in &doc.tiles {
            for sp in t.tile.splines.iter().filter(|s| !s.deleted) {
                let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                let n = (sp.length / 3.0).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let q = c.point_at(sp.length * i as f64 / n as f64).truncate();
                    had.entry(cell(q)).or_default().push(q);
                }
            }
        }
        let near_old = |p: DVec2| {
            let (cx, cy) = cell(p);
            (cx - 1..=cx + 1).any(|x| (cy - 1..=cy + 1).any(|y| had.get(&(x, y)).map(|v| v.iter().any(|q| (*q - p).length() < 4.0)).unwrap_or(false)))
        };
        self.history.begin(tr("Roads from OpenStreetMap", "Дороги из OpenStreetMap"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        let was = self.road_type.clone();
        let (mut built, mut junctions, mut switches, mut joined_plates) = (0, 0, 0, 0);
        let mut ends_made: Vec<Option<(TileKey, i64, bool)>> = Vec::new();
        for r in list {
            let Some(rel) = types.iter().find(|t| t.0 == r.class).map(|t| t.1.clone()) else { continue };
            let track = r.class.is_track();
            let rel = match oneway {
                Some(o) if r.oneway && !track => o.to_string(),
                _ => rel,
            };
            let Some(model) = assets.spline(&rel) else { continue };
            let half = model.half_width as f64;
            let mut segs = crate::osm::segments(&r.points, r.class);
            if segs.is_empty() {
                continue;
            }
            let samples: Vec<DVec2> = segs.iter().flat_map(|s| {
                let c = s.curve();
                let n = (s.length / 5.0).ceil().max(1.0) as usize;
                (0..=n).map(move |i| c.point_at(s.length * i as f64 / n as f64).truncate())
            }).collect();
            // (a tram's track lies on its street: only roads are checked so)
            if !track && !self.osm_keep_overlaps && samples.iter().filter(|p| near_old(**p)).count() * 2 > samples.len() {
                continue;
            }
            self.road_type = Some(rel.clone());
            let (p0, p1) = (segs[0].start, segs.last().unwrap().end());
            // (a track may meet another's middle only where a switch is made)
            let mid_ok = |a: &Anchor| !track || a.mid.is_none() || self.auto_switches;
            // an end in a junction plate already there: run to its centre, an arm of it
            let plate0 = if track || !self.auto_junctions { None } else { self.plate_at(assets, p0) };
            let plate1 = if track || !self.auto_junctions { None } else { self.plate_at(assets, p1) };
            let a0 = if plate0.is_some() { None } else { self.snap_anchor(assets, p0, 3.0).map(|a| a.0).filter(mid_ok) };
            let a1 = if plate1.is_some() { None } else { self.snap_anchor(assets, p1, 3.0).map(|a| a.0).filter(|a| a.spline.map(|s| Some(s) != a0.and_then(|b| b.spline)).unwrap_or(true)).filter(mid_ok) };
            if let Some(p) = plate0 {
                if let Some(sg) = roads::straight(p.1.truncate(), p0) {
                    segs.insert(0, sg);
                }
            }
            if let Some(p) = plate1 {
                segs.extend(roads::straight(p1, p.1.truncate()));
            }
            // a track branching off another one or joining it: a switch there (Auto-Switch),
            // the new track starting from (or running into) its diverging heel
            let mut plans: Vec<crate::switches::Plan> = Vec::new();
            let mut track_mids: Vec<((i32, i32), i64, f64, f64)> = Vec::new();
            let mut start_heel: Option<Anchor> = None;
            let mut end_heel: Option<Anchor> = None;
            if track {
                if let Some(a) = a0.filter(|a| a.mid.is_some()) {
                    let m = a.mid.unwrap();
                    if let Some(h) = self.heading_in(m) {
                        let towards = segs[0].curve().point_at(segs[0].length.min(10.0)).truncate() - a.pos.truncate();
                        let travel = if roads::dir(h).dot(towards) >= 0.0 { h } else { roads::norm_deg(h + 180.0) };
                        let left = towards.dot(roads::right(travel)) < 0.0;
                        match self.switch_plan(assets, a.pos, travel, left) {
                            Some((plan, (pos, heading))) => {
                                start_heel = Some(Anchor { pos, heading, ..Default::default() });
                                plans.push(plan);
                            }
                            None => track_mids.push(m),
                        }
                    }
                }
                if let Some(a) = a1.filter(|a| a.mid.is_some()) {
                    let m = a.mid.unwrap();
                    if let Some(h) = self.heading_in(m) {
                        let last = segs.last().unwrap();
                        let from = last.curve().point_at((last.length - 10.0).max(0.0)).truncate() - a.pos.truncate();
                        let open = if roads::dir(h).dot(from) >= 0.0 { h } else { roads::norm_deg(h + 180.0) };
                        let left = from.dot(roads::right(open)) < 0.0;
                        match self.switch_plan(assets, a.pos, open, left) {
                            Some((plan, (pos, heading))) => {
                                end_heel = Some(Anchor { pos, heading, ..Default::default() });
                                plans.push(plan);
                            }
                            None => track_mids.push(m),
                        }
                    }
                }
                // the OSM line between the switch and where it parts from the old track gives
                // way to a curve from the heel
                if start_heel.is_some() || end_heel.is_some() {
                    let mut pts: Vec<DVec2> = r.points.clone();
                    if let (Some(h), Some(a)) = (start_heel, a0) {
                        let reach = (h.pos.truncate() - a.pos.truncate()).length() + 4.0;
                        while pts.len() > 2 && (pts[0] - a.pos.truncate()).length() < reach {
                            pts.remove(0);
                        }
                    }
                    if let (Some(h), Some(a)) = (end_heel, a1) {
                        let reach = (h.pos.truncate() - a.pos.truncate()).length() + 4.0;
                        while pts.len() > 2 && (pts[pts.len() - 1] - a.pos.truncate()).length() < reach {
                            pts.pop();
                        }
                    }
                    let mut mid_segs = crate::osm::segments(&pts, r.class);
                    if mid_segs.is_empty() {
                        mid_segs = roads::straight(pts[0], pts[pts.len() - 1]).into_iter().collect();
                    }
                    let mut all = Vec::new();
                    if let Some(h) = start_heel {
                        all.extend(roads::plan(&h, true, mid_segs[0].start, None).unwrap_or_default());
                    }
                    all.extend(mid_segs);
                    if let Some(h) = end_heel {
                        let last = *all.last().unwrap();
                        let from = Anchor { pos: DVec3::new(last.end().x, last.end().y, 0.0), heading: last.curve().heading_at(last.length), ..Default::default() };
                        all.extend(roads::plan(&from, true, h.pos.truncate(), Some(&h)).unwrap_or_default());
                    }
                    if !all.is_empty() {
                        segs = all;
                    }
                }
            }
            // (into a road's middle: from its centre line exactly)
            if let Some(a) = a0.filter(|a| a.mid.is_some() && !(track && start_heel.is_some())) {
                if let Some(s) = roads::straight(a.pos.truncate(), segs[0].start) {
                    segs.insert(0, s);
                }
            }
            if let Some(a) = a1.filter(|a| a.mid.is_some() && !(track && end_heel.is_some())) {
                let e = segs.last().unwrap().end();
                segs.extend(roads::straight(e, a.pos.truncate()));
            }
            let h0 = segs[0].heading;
            let h1 = segs.last().map(|s| s.curve().heading_at(s.length)).unwrap_or(0.0);
            // a road end met in line with it: going on from it (else beside it, unjoined)
            let in_line = |a: f64, b: f64| (roads::norm_deg(a - b + 180.0) - 180.0).abs() < 25.0;
            let start_link = match a0 {
                Some(a) if a.mid.is_none() && in_line(a.heading, h0) => a,
                _ => Anchor { pos: DVec3::new(segs[0].start.x, segs[0].start.y, 0.0), heading: h0, ..Default::default() },
            };
            let end_link = a1.filter(|a| a.mid.is_none() && in_line(a.heading + 180.0, h1));
            let auto_terrain = self.auto_terrain;
            let Some(doc) = self.doc.as_ref() else { break };
            let q0 = segs[0].start;
            let q1 = segs.last().unwrap().end();
            let z0 = start_heel.map(|h| h.pos.z).or(plate0.map(|p| p.1.z)).or(a0.map(|a| a.pos.z)).unwrap_or_else(|| doc.ground(q0));
            let z1 = end_heel.map(|h| h.pos.z).or(plate1.map(|p| p.1.z)).or(a1.map(|a| a.pos.z)).unwrap_or_else(|| if auto_terrain { doc.ground(q1) } else { z0 });
            if segs.iter().any(|s| !doc.tiles.contains_key(&tile_of(s.start)) || !doc.tiles.contains_key(&tile_of(s.end()))) {
                continue;
            }
            let pieces = roads::split(&segs, 50.0);
            let Some(made) = self.lay_road(assets, &rel, &pieces, z0, z1, start_link, end_link, half) else { continue };
            built += 1;
            ends_made.push(made.first().map(|m| (m.0, m.1, false)));
            ends_made.push(made.last().map(|m| (m.0, m.1, true)));
            if track {
                // the switches laid, the old track taken out under them; or the old track cut
                // where the new one meets it
                if let Some(doc) = self.doc.as_mut() {
                    for (k, id, at, _) in track_mids {
                        doc.split_spline(k, id, at);
                    }
                    for p in &plans {
                        let Some(laid) = crate::switches::lay(doc, p) else { continue };
                        if let (Some(r), Some(shape)) = (laid.rejoin, assets.object(&p.rel).and_then(|m| crate::switches::Shape::of(&m))) {
                            let heel = shape.world(shape.straight, p.toe, p.heading);
                            rejoin_track(doc, r, heel);
                        }
                        switches += 1;
                    }
                }
            } else if self.auto_junctions {
                let start_mid = a0.and_then(|a| a.mid.map(|m| (m, a.pos)));
                let end_mid = a1.and_then(|a| a.mid.map(|m| (m, a.pos)));
                junctions += self.make_junctions(assets, &made, half, start_mid, end_mid);
                // into a plate there before: cut back to its edge and joined to it
                for (plate, end, at_end) in [(plate0, made.first().copied(), false), (plate1, made.last().copied(), true)] {
                    let (Some((jid, _, r)), Some((k, sid))) = (plate, end) else { continue };
                    let Some(doc) = self.doc.as_mut() else { break };
                    if let Some(arm) = doc.trim(k, sid, at_end, r) {
                        self.pending_arms.entry(jid).or_default().push(crate::junction::Arm { key: arm.0, id: arm.1, at_end: arm.2 });
                        self.rebuild_junction(assets, jid);
                        joined_plates += 1;
                    }
                }
            }
        }
        // where streets end at one node (OSM splits its ways at crossings): a junction there
        if self.auto_junctions {
            junctions += self.junctions_at_nodes(assets, &ends_made.into_iter().flatten().collect::<Vec<_>>());
        }
        if switches > 0 || joined_plates > 0 {
            log::info!("osm: {switches} switches, {joined_plates} roads joined to junctions there before");
        }
        self.road_type = was;
        self.finish_step();
        log::info!("osm: {built} of {} roads built, {junctions} junctions", list.len());
        (built, junctions)
    }

    /// Junctions where three or more road ends meet (or two at an angle), as OpenStreetMap's
    /// ways end at the crossings it splits them at: each end cut back and the plate made in
    /// the middle. `ends` are the ends of the roads just built; the free ends of others near
    /// them count too. How many junctions were made.
    pub(super) fn junctions_at_nodes(&mut self, assets: &mut Assets, ends: &[(TileKey, i64, bool)]) -> usize {
        let (Some(content), asphalt) = (self.content_dir.clone(), self.asphalt.clone()) else { return 0 };
        let styles = self.road_styles.clone();
        let follow = self.follow_ground;
        let adapt = self.auto_adapt;
        let mut made = 0;
        // every free end of a road one sees and joins (tracks meet in switches)
        let free = |doc: &Document, assets: &mut Assets| -> Vec<(TileKey, i64, bool, DVec3, f64, f64)> {
            let mut v = Vec::new();
            for (k, t) in &doc.tiles {
                for sp in t.tile.splines.iter().filter(|s| !s.deleted) {
                    let Some(m) = assets.spline(&sp.file) else { continue };
                    if !m.joinable() || m.is_track() {
                        continue;
                    }
                    let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(*k));
                    if sp.prev_id == 0 {
                        v.push((*k, sp.id, false, c.point_at(0.0), c.heading_at(0.0), m.half_width as f64));
                    }
                    if sp.next_id == 0 {
                        v.push((*k, sp.id, true, c.end_point(), roads::norm_deg(c.heading_at(sp.length) + 180.0), m.half_width as f64));
                    }
                }
            }
            v
        };
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let all = free(doc, assets);
        let seeds: Vec<DVec2> = ends.iter().filter_map(|(k, id, at_end)| all.iter().find(|e| e.0 == *k && e.1 == *id && e.2 == *at_end).map(|e| e.3.truncate())).collect();
        let mut used = vec![false; all.len()];
        let mut clusters: Vec<Vec<usize>> = Vec::new();
        for s in seeds {
            let near: Vec<usize> = (0..all.len()).filter(|&i| !used[i] && (all[i].3.truncate() - s).length() < 3.0).collect();
            if near.len() < 2 {
                continue;
            }
            for &i in &near {
                used[i] = true;
            }
            clusters.push(near);
        }
        for c in clusters {
            // (two ends in line are one road going on: they are joined, not made a junction)
            let headings: Vec<f64> = c.iter().map(|&i| all[i].4).collect();
            let sharpest = headings.iter().enumerate().flat_map(|(i, a)| headings.iter().skip(i + 1).map(move |b| (roads::norm_deg(a - b + 180.0) - 180.0).abs())).fold(180.0f64, f64::min);
            let centre = c.iter().map(|&i| all[i].3).sum::<DVec3>() / c.len() as f64;
            if self.plate_at(assets, centre.truncate()).is_some() {
                continue;
            }
            let halves: Vec<f64> = c.iter().map(|&i| all[i].5).collect();
            let corner = c.iter().filter_map(|&i| self.doc.as_ref().and_then(|d| d.spline(all[i].0, all[i].1)).map(|s| styles.get(&s.file).corner)).fold(1.0f64, f64::max).clamp(0.5, 3.0);
            let r = crate::junction::radius_at(&halves, sharpest.max(20.0)) * corner;
            let Some(doc) = self.doc.as_mut() else { break };
            if c.len() == 2 {
                // two streets at a corner: both cut back and joined by a bend (in line they go
                // on as they are; folded back on each other they stay apart)
                // (roads of different width are joined by a taper, in line or not)
                let step = (halves[0] - halves[1]).abs();
                let tapered = adapt && step >= 0.25 && sharpest >= 30.0;
                if tapered || (30.0..165.0).contains(&sharpest) {
                    let back = if tapered { taper_back(step) } else { halves.iter().cloned().fold(3.0, f64::max) + 2.0 };
                    let arms: Vec<crate::junction::Arm> = c.iter().filter_map(|&i| doc.trim(all[i].0, all[i].1, all[i].2, back)).map(|x| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }).collect();
                    if arms.len() == 2 {
                        join_two(doc, assets, adapt, follow, &content, asphalt.as_deref(), &arms[0], &arms[1]);
                    }
                }
                continue;
            }
            // (each cut back as far as its corners ask, and clear of the other roads' roadways)
            let back = crate::junction::cut_back(doc, assets, &c.iter().map(|&i| Some((all[i].0, all[i].1, all[i].2))).collect::<Vec<_>>(), r);
            let arms: Vec<crate::junction::Arm> = c.iter().zip(&back).filter_map(|(&i, b)| doc.trim(all[i].0, all[i].1, all[i].2, *b)).map(|x| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }).collect();
            if arms.len() < 3 {
                continue;
            }
            let opts = style_options(doc, &styles, &arms, centre);
            match crate::junction::make_with(doc, assets, &content, asphalt.as_deref(), centre, &arms, &opts) {
                Ok(_) => {
                    made += 1;
                    if follow {
                        let e = arm_ends_world(doc, &arms);
                        let reach = crate::junction::reach(doc, assets, centre, &arms).max(back.iter().cloned().fold(r, f64::max) * 1.1);
                        conform_disc(doc, centre, reach, &e);
                    }
                }
                Err(e) => log::warn!("junction at a node: {e}"),
            }
        }
        log::info!("osm: {made} junctions where streets end at one node");
        made
    }

    /// Cut the roads where a newly built road `made` crosses one or meets one's middle, and
    /// fill each meeting point with a junction object.
    pub(super) fn make_junctions(&mut self, assets: &mut Assets, made: &[(TileKey, i64)], half: f64, start_mid: Option<(((i32, i32), i64, f64, f64), DVec3)>, end_mid: Option<(((i32, i32), i64, f64, f64), DVec3)>) -> usize {
        self.make_junctions_with(assets, made, half, start_mid, end_mid, true)
    }

    /// As `make_junctions`; `orphans`: the junctions that lost an arm are made again here (a
    /// run over many roads does that once, at its end).
    pub(super) fn make_junctions_with(&mut self, assets: &mut Assets, made: &[(TileKey, i64)], half: f64, start_mid: Option<(((i32, i32), i64, f64, f64), DVec3)>, end_mid: Option<(((i32, i32), i64, f64, f64), DVec3)>, orphans: bool) -> usize {
        let (Some(content), asphalt) = (self.content_dir.clone(), self.asphalt.clone()) else { return 0 };
        let follow = self.follow_ground;
        let adapt = self.auto_adapt;
        let customs: Vec<crate::cjunction::Layout> = if self.use_custom { self.custom_layouts().to_vec() } else { Vec::new() };
        let styles = self.road_styles.clone();
        let mine_style = self.road_type.as_deref().map(|r| styles.get(r)).unwrap_or_default();
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let mut count = 0;
        // the new road's splines (their IDCodes change as they are cut)
        let mut mine: Vec<i64> = made.iter().map(|m| m.1).collect();
        let first = made.first().copied();
        let last = made.last().copied();
        // the ends that meet a road's middle (T junctions), first: their roads are cut there
        for (mid, end, pos) in [(end_mid, last, true), (start_mid, first, false)].into_iter().filter_map(|(m, e, at_end)| Some((m?, e?, at_end))) {
            let (((k, id, at, hw), centre), (nk, nid), at_end) = (mid, end, pos);
            // (a road run in at a slant needs more room for its sharp corner)
            let angle = {
                let h1 = doc.spline(k, id).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(k)).heading_at(at)).unwrap_or(0.0);
                let h2 = doc.spline(nk, nid).map(|s| { let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(nk)); c.heading_at(if at_end { s.length } else { 0.0 }) }).unwrap_or(h1 + 90.0);
                h1 - h2
            };
            let other = doc.spline(k, id).map(|s| styles.get(&s.file)).unwrap_or_default();
            let r = crate::junction::radius_at(&[hw, half], angle) * mine_style.corner.max(other.corner).clamp(0.5, 3.0);
            let (p, q) = doc.cut_at(k, id, at);
            // a custom junction drawn for roads meeting like these takes the place of the plate
            if let Some(used) = crate::ed_cjunction::apply_custom(doc, assets, &customs, &[p, q, Some((nk, nid, at_end))], centre, follow) {
                if let Some(c) = used[2] {
                    mine.push(c.1);
                }
                count += 1;
                continue;
            }
            // (each cut back as far as its corners ask, and clear of the other roads' roadways:
            // the road run in stops at the kerb of a wide one whatever the corner style)
            let back = crate::junction::cut_back(doc, assets, &[p, q, Some((nk, nid, at_end))], r);
            // (a side of the road too short to be left between this junction and one made
            // before: the road run in joins that one, an arm off its middle)
            if let Some(n) = (0..2).find(|&n| [p, q][n].is_some_and(|x| plate_beside(doc, assets, &content, x, back[n]).is_some())) {
                let x = [p, q][n].unwrap();
                let (jk, jid) = plate_beside(doc, assets, &content, x, back[n]).unwrap();
                self.history.touch_tile(doc, jk);
                let held = fold_into_plate(doc, assets, &content, jk, jid, centre);
                let _ = doc.trim(x.0, x.1, x.2, chain_far_end(doc, x).map(|e| e.0).unwrap_or(0.0) + 1.0);
                let other = [p, q][1 - n].and_then(|y| doc.trim(y.0, y.1, y.2, back[1 - n]));
                let mine_arm = doc.trim(nk, nid, at_end, back[2]);
                if let Some(c) = mine_arm {
                    mine.push(c.1);
                }
                let arms = self.pending_arms.entry(jid).or_default();
                arms.extend(held);
                arms.extend([other, mine_arm].into_iter().flatten().map(|x| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }));
                self.pending_rebuild.push(jid);
                count += 1;
                continue;
            }
            let arms = [p.and_then(|p| doc.trim(p.0, p.1, p.2, back[0])), q.and_then(|q| doc.trim(q.0, q.1, q.2, back[1])), doc.trim(nk, nid, at_end, back[2])];
            log::debug!("T junction at {at:.1} on {id} (r {r:.1}, cut back {back:.1?}): arms {:?}", arms);
            for x in arms.iter().flatten() {
                if let Some(sp) = doc.spline(x.0, x.1) {
                    let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(x.0));
                    let e = if x.2 { c.end_point() } else { c.point_at(0.0) };
                    log::debug!("  arm spline {} ({}): junction end at ({:.1}, {:.1}) = {:.1} m from the centre", x.1, sp.file, e.x, e.y, (e.truncate() - centre.truncate()).length());
                }
            }
            if let Some(c) = arms[2] {
                mine.push(c.1);
            }
            let arms: Vec<crate::junction::Arm> = arms.iter().flatten().map(|x| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }).collect();
            if arms.len() >= 3 {
                let opts = style_options(doc, &styles, &arms, centre);
                match crate::junction::make_with(doc, assets, &content, asphalt.as_deref(), centre, &arms, &opts) {
                    Ok(_) => {
                        count += 1;
                        if follow {
                            let ends = arm_ends_world(doc, &arms);
                            let reach = crate::junction::reach(doc, assets, centre, &arms).max(back.iter().cloned().fold(r, f64::max) * 1.1);
                            conform_disc(doc, centre, reach, &ends);
                        }
                    }
                    Err(e) => log::warn!("junction: {e}"),
                }
            } else if arms.len() == 2 {
                join_two(doc, assets, adapt, follow, &content, asphalt.as_deref(), &arms[0], &arms[1]);
            }
        }
        // where the new road crosses another one (X junctions), one after the other
        let mut skip: Vec<(i64, i64)> = Vec::new();
        for _ in 0..24 {
            let ours: Vec<(TileKey, MapSpline)> = doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().filter(|s| !s.deleted && mine.contains(&s.id)).map(move |s| (*k, s.clone()))).collect();
            let mut found = None;
            'search: for (k1, s1) in &ours {
                let c1 = omsi_geometry::SplineCurve::from_map(s1, tile_origin(*k1));
                let p1 = crate::junction::polyline(&c1);
                for (k2, t) in &doc.tiles {
                    // (only the tiles this piece can reach)
                    if !roads::tile_near(tile_origin(*k2), tile_size(), c1.start.truncate(), s1.length + 60.0) {
                        continue;
                    }
                    for s2 in t.tile.splines.iter().filter(|s| !s.deleted && !ours.iter().any(|o| o.1.id == s.id)) {
                        if skip.contains(&(s1.id, s2.id)) {
                            continue;
                        }
                        let org = tile_origin(*k2);
                        let start = DVec2::new(org.x + s2.pos[0], org.y + s2.pos[1]);
                        if (start - c1.start.truncate()).length() > s1.length + s2.length + 10.0 {
                            continue;
                        }
                        let Some(m) = assets.spline(&s2.file) else { continue };
                        // (a road over a track is a level crossing: both go on as they are; so is a
                        // road whose style makes no junctions)
                        if !m.joinable() || m.is_track() || !mine_style.junctions || !styles.get(&s2.file).junctions {
                            continue;
                        }
                        let c2 = omsi_geometry::SplineCurve::from_map(s2, org);
                        let linked = s1.prev_id == s2.id || s1.next_id == s2.id || s2.prev_id == s1.id || s2.next_id == s1.id;
                        let joints: Vec<DVec2> = [c1.point_at(0.0), c1.end_point()].into_iter().map(|p| p.truncate()).filter(|p| [c2.point_at(0.0), c2.end_point()].iter().any(|q| (q.truncate() - *p).length() < 1.0)).collect();
                        log::trace!("candidate {} ({:.0},{:.0}) x {} ({:.0},{:.0})", s1.id, c1.start.x, c1.start.y, s2.id, c2.start.x, c2.start.y);
                        for (pt, a1, a2) in crate::junction::crossings(&p1, &crate::junction::polyline(&c2)) {
                            let (z1, z2) = (c1.point_at(a1).z, c2.point_at(a2).z);
                            log::debug!("crossing {} x {} at ({:.1}, {:.1}): z {z1:.2} / {z2:.2}, {a2:.1} of {:.1}", s1.id, s2.id, pt.x, pt.y, s2.length);
                            // (well above or below: a bridge, not a junction; and not at a
                            // spline's very end, where roads are only linked)
                            if (z1 - z2).abs() > 2.5 {
                                skip.push((s1.id, s2.id));
                                continue;
                            }
                            if linked && joints.iter().any(|j| (*j - pt).length() < 1.5) {
                                continue;
                            }
                            // (over the map's own roads: an author's junction is left, and so is a
                            // crossing at under 30°, where one road runs into the other alongside)
                            if let Some(keep) = &self.aj_keep {
                                let cut = (roads::norm_deg(c1.heading_at(a1) - c2.heading_at(a2) + 180.0) - 180.0).abs();
                                let cut = cut.min(180.0 - cut);
                                if aj_kept(keep, pt) || cut < 30.0 {
                                    skip.push((s1.id, s2.id));
                                    continue;
                                }
                            }
                            found = Some((*k1, s1.id, a1, *k2, s2.id, a2, DVec3::new(pt.x, pt.y, z2), m.half_width as f64));
                            break 'search;
                        }
                    }
                }
            }
            log::debug!("junctions: {} splines of the new road, found {:?}", ours.len(), found.map(|f| (f.1, f.4)));
            let Some((k1, id1, a1, k2, id2, a2, centre, hw2)) = found else { break };
            // (a sharp crossing needs more room for its corners)
            let angle = {
                let h1 = doc.spline(k1, id1).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(k1)).heading_at(a1)).unwrap_or(0.0);
                let h2 = doc.spline(k2, id2).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(k2)).heading_at(a2)).unwrap_or(90.0);
                h1 - h2
            };
            let other = doc.spline(k2, id2).map(|s| styles.get(&s.file)).unwrap_or_default();
            let r = crate::junction::radius_at(&[half, hw2], angle) * mine_style.corner.max(other.corner).clamp(0.5, 3.0);
            // both roads cut there (at a joint, the splines meeting there are the sides)
            let (p1, q1) = doc.cut_at(k1, id1, a1);
            for x in [p1, q1].iter().flatten() {
                mine.push(x.1);
            }
            let (p2, q2) = doc.cut_at(k2, id2, a2);
            if let Some(used) = crate::ed_cjunction::apply_custom(doc, assets, &customs, &[p1, q1, p2, q2], centre, follow) {
                for a in used.iter().take(2).flatten() {
                    mine.push(a.1);
                }
                skip.push((id1, id2));
                count += 1;
                continue;
            }
            // (each cut back as far as its corners ask, and clear of the other road's roadway)
            let back = crate::junction::cut_back(doc, assets, &[p1, q1, p2, q2], r);
            // (the same where it crosses a road just beside a junction made before)
            if let Some(n) = (2..4).find(|&n| [p1, q1, p2, q2][n].is_some_and(|x| plate_beside(doc, assets, &content, x, back[n]).is_some())) {
                let sides = [p1, q1, p2, q2];
                let x = sides[n].unwrap();
                let (jk, jid) = plate_beside(doc, assets, &content, x, back[n]).unwrap();
                self.history.touch_tile(doc, jk);
                let held = fold_into_plate(doc, assets, &content, jk, jid, centre);
                let _ = doc.trim(x.0, x.1, x.2, chain_far_end(doc, x).map(|e| e.0).unwrap_or(0.0) + 1.0);
                let kept: Vec<(usize, (TileKey, i64, bool))> = (0..4).filter(|&m| m != n).filter_map(|m| sides[m].and_then(|y| doc.trim(y.0, y.1, y.2, back[m])).map(|y| (m, y))).collect();
                for (_, a) in kept.iter().filter(|(m, _)| *m < 2) {
                    mine.push(a.1);
                }
                skip.push((id1, id2));
                let arms = self.pending_arms.entry(jid).or_default();
                arms.extend(held);
                arms.extend(kept.into_iter().map(|(_, x)| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }));
                self.pending_rebuild.push(jid);
                count += 1;
                continue;
            }
            let arms = [p1.and_then(|x| doc.trim(x.0, x.1, x.2, back[0])), q1.and_then(|x| doc.trim(x.0, x.1, x.2, back[1])), p2.and_then(|x| doc.trim(x.0, x.1, x.2, back[2])), q2.and_then(|x| doc.trim(x.0, x.1, x.2, back[3]))];
            for a in arms.iter().take(2).flatten() {
                mine.push(a.1);
            }
            skip.push((id1, id2));
            let arms: Vec<crate::junction::Arm> = arms.iter().flatten().map(|x| crate::junction::Arm { key: x.0, id: x.1, at_end: x.2 }).collect();
            if arms.len() >= 3 {
                let opts = style_options(doc, &styles, &arms, centre);
                match crate::junction::make_with(doc, assets, &content, asphalt.as_deref(), centre, &arms, &opts) {
                    Ok(_) => {
                        count += 1;
                        if follow {
                            let ends = arm_ends_world(doc, &arms);
                            let reach = crate::junction::reach(doc, assets, centre, &arms).max(back.iter().cloned().fold(r, f64::max) * 1.1);
                            conform_disc(doc, centre, reach, &ends);
                        }
                    }
                    Err(e) => log::warn!("junction: {e}"),
                }
            } else if arms.len() == 2 {
                // (the rest were stubs too short to keep: a bend, not a junction)
                join_two(doc, assets, adapt, follow, &content, asphalt.as_deref(), &arms[0], &arms[1]);
            }
        }
        // a junction made before whose arm road this one trimmed away (a short road between
        // the two): made again for the roads it still holds, or a joint of two
        if !orphans {
            return count;
        }
        for id in self.orphaned_junctions(assets) {
            log::debug!("junction {id} lost an arm: made again");
            self.rebuild_junction(assets, id);
        }
        count
    }

    /// Auto-junction over the roads already on the map, as if each had just been drawn with
    /// the Roads tool and Auto-Junction on: an end of it run into another road's middle is a T
    /// junction, a place where it crosses another road an X junction (a road 2.5 m above or
    /// below is a bridge, left as it is; an end at a junction object's connector is joined
    /// already). In a circle, or the whole map. One undo step. (roads gone over, junctions made)
    pub fn auto_junctions_on_map(&mut self, assets: &mut Assets, area: Option<(DVec2, f64)>) -> (usize, usize) {
        let Some(doc) = self.doc.as_ref() else { return (0, 0) };
        self.history.begin(tr("Junctions where the roads meet", "Перекрёстки, где дороги встречаются"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in &keys {
            self.history.touch_tile(doc, *k);
        }
        let inside = |p: DVec2| area.map(|(c, r)| (p - c).length() <= r).unwrap_or(true);
        // the author's own junctions: where AI paths (splines with lanes and nothing drawn) run,
        // the place is made already; every 16 m cell within 12 m of one is left as it is
        let mut keep: std::collections::HashSet<(i64, i64)> = Default::default();
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for sp in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 0.1) {
                if !assets.spline(&sp.file).map(|m| m.is_ai_path()).unwrap_or(false) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(sp, org);
                let n = (sp.length / 4.0).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let q = c.point_at(sp.length * i as f64 / n as f64).truncate();
                    for dx in -12..=12 {
                        for dy in -12..=12 {
                            if dx * dx + dy * dy > 144 || dx % 4 != 0 || dy % 4 != 0 {
                                continue;
                            }
                            let r = q + DVec2::new(dx as f64, dy as f64);
                            keep.insert(((r.x / 16.0).floor() as i64, (r.y / 16.0).floor() as i64));
                        }
                    }
                }
            }
        }
        // the roads: chains of linked road splines, each by one of its pieces (the pieces are
        // cut and renamed as the junctions are made: a chain is found again from any piece left)
        let mut seeds: Vec<Vec<(TileKey, i64)>> = Vec::new();
        {
            let mut links: std::collections::HashMap<i64, (i64, i64, TileKey)> = Default::default();
            let mut road: Vec<i64> = Vec::new();
            for (k, t) in &doc.tiles {
                let org = tile_origin(*k);
                for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 0.1) {
                    let Some(m) = assets.spline(&s.file) else { continue };
                    if !m.joinable() || m.is_track() || !inside(DVec2::new(org.x + s.pos[0], org.y + s.pos[1])) {
                        continue;
                    }
                    links.insert(s.id, (s.prev_id, s.next_id, *k));
                    road.push(s.id);
                }
            }
            let mut seen: std::collections::HashSet<i64> = Default::default();
            for id in road {
                if !seen.insert(id) {
                    continue;
                }
                let mut chain = vec![(links[&id].2, id)];
                for dir in [0, 1] {
                    let mut cur = id;
                    for _ in 0..2000 {
                        let Some(&(p, n, _)) = links.get(&cur) else { break };
                        let next = if dir == 0 { p } else { n };
                        if next == 0 || !links.contains_key(&next) || !seen.insert(next) {
                            break;
                        }
                        chain.push((links[&next].2, next));
                        cur = next;
                    }
                }
                seeds.push(chain);
            }
        }
        let (mut roads_done, mut made) = (0, 0);
        let was = self.road_type.clone();
        self.aj_keep = Some(keep);
        for seed in seeds {
            let Some(doc) = self.doc.as_ref() else { break };
            // (a piece of it still there, and its whole chain from there, in order)
            let Some((k0, s0)) = seed.iter().find_map(|(k, id)| find_near(doc, Some(*k), *id, false)) else { continue };
            let mut chain: Vec<(TileKey, i64)> = vec![(k0, s0.id)];
            let (mut back_k, mut back) = (k0, s0.clone());
            for _ in 0..2000 {
                if back.prev_id == 0 {
                    break;
                }
                let Some((k, p)) = find_near(doc, Some(back_k), back.prev_id, true) else { break };
                if chain.iter().any(|c| c.1 == p.id) {
                    break;
                }
                chain.insert(0, (k, p.id));
                (back_k, back) = (k, p.clone());
            }
            let (mut fwd_k, mut fwd) = (k0, s0.clone());
            for _ in 0..2000 {
                if fwd.next_id == 0 {
                    break;
                }
                let Some((k, n)) = find_near(doc, Some(fwd_k), fwd.next_id, true) else { break };
                if chain.iter().any(|c| c.1 == n.id) {
                    break;
                }
                chain.push((k, n.id));
                (fwd_k, fwd) = (k, n.clone());
            }
            let file = s0.file.clone();
            let Some(model) = assets.spline(&file) else { continue };
            let half = model.half_width as f64;
            // its free ends that run into another road's middle
            let (first, last) = (chain[0], *chain.last().unwrap());
            let ids: Vec<i64> = chain.iter().map(|c| c.1).collect();
            let start_mid = if back.prev_id == 0 { self.road_middle_at(assets, first, false, &ids) } else { None };
            let end_mid = if fwd.next_id == 0 { self.road_middle_at(assets, last, true, &ids) } else { None };
            self.road_type = Some(file);
            made += self.make_junctions_with(assets, &chain, half, start_mid, end_mid, false);
            roads_done += 1;
        }
        self.road_type = was;
        self.aj_keep = None;
        for id in self.orphaned_junctions(assets) {
            self.rebuild_junction(assets, id);
        }
        self.history.commit();
        (roads_done, made)
    }

    /// Where a road's free end (`at_end` of spline `e`) runs into another road's middle: that
    /// road's spline, how far along it, its half width, and the point on its line. None when the
    /// end is at a junction object's connector, near the other road's own end, or 2.5 m above
    /// or below it.
    pub(super) fn road_middle_at(&self, assets: &mut Assets, e: (TileKey, i64), at_end: bool, own: &[i64]) -> Option<(((i32, i32), i64, f64, f64), DVec3)> {
        let doc = self.doc.as_ref()?;
        let sp = doc.spline(e.0, e.1)?;
        let c = omsi_geometry::SplineCurve::from_map(sp, tile_origin(e.0));
        let p3 = if at_end { c.end_point() } else { c.point_at(0.0) };
        let p = p3.truncate();
        if self.aj_keep.as_ref().map(|k| aj_kept(k, p)).unwrap_or(false) {
            return None;
        }
        let out = if at_end { c.heading_at(sp.length) } else { roads::norm_deg(c.heading_at(0.0) + 180.0) };
        // (an end at a junction object's connector is an arm of it already)
        for dx in -1..=1 {
            for dy in -1..=1 {
                let k = (e.0 .0 + dx, e.0 .1 + dy);
                let Some(t) = doc.tiles.get(&k) else { continue };
                for o in &t.tile.objects {
                    let Some(model) = assets.object(&o.file) else { continue };
                    if model.helpers.is_empty() {
                        continue;
                    }
                    let world = doc.object_world(k, o, model.abs_height);
                    let m = object_matrix(DVec3::ZERO, o.rot);
                    if model.helpers.iter().any(|(h, _)| ((world + m.transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3()).truncate() - p).length() < 2.0) {
                        return None;
                    }
                }
            }
        }
        let mut best: Option<(f64, ((i32, i32), i64, f64, f64), DVec3)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                let k = (e.0 .0 + dx, e.0 .1 + dy);
                let Some(t) = doc.tiles.get(&k) else { continue };
                let org = tile_origin(k);
                for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 2.0 && !own.contains(&s.id)) {
                    if s.prev_id == e.1 || s.next_id == e.1 || sp.prev_id == s.id || sp.next_id == s.id {
                        continue;
                    }
                    let Some(m) = assets.spline(&s.file) else { continue };
                    if !m.joinable() || m.is_track() {
                        continue;
                    }
                    let hw = m.half_width as f64;
                    let Some((along, _)) = selection::on_spline(s, org, p) else { continue };
                    if along < 1.0 || along > s.length - 1.0 {
                        continue;
                    }
                    let oc = omsi_geometry::SplineCurve::from_map(s, org);
                    let q = oc.point_at(along);
                    let d = (q.truncate() - p).length();
                    if d > hw + 1.0 || (q.z - p3.z).abs() > 2.5 {
                        continue;
                    }
                    // (run in alongside, at under 30°: a slip road meeting the road, not a T)
                    let cut = (roads::norm_deg(out - oc.heading_at(along) + 180.0) - 180.0).abs();
                    if cut.min(180.0 - cut) < 30.0 {
                        continue;
                    }
                    if best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, (k, s.id, along, hw), q));
                    }
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// openMapper's junctions with an arm no road ends at any more.
    pub(super) fn orphaned_junctions(&self, assets: &mut Assets) -> Vec<i64> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        for (k, t) in &doc.tiles {
            for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file)) {
                let Some((abs, helpers)) = self.content_dir.as_deref().and_then(|c| plate_helpers(c, assets, &o.file)) else { continue };
                let pts = selection::helper_points(doc, *k, o.id, abs, &helpers);
                // (a helper for each way along an arm: one place per arm)
                let mut places: Vec<DVec2> = Vec::new();
                for (p, _) in &pts {
                    if !places.iter().any(|q| (*q - p.truncate()).length() < 1.5) {
                        places.push(p.truncate());
                    }
                }
                let held = places.iter().filter(|q| pts.iter().filter(|(p, _)| (p.truncate() - **q).length() < 1.5).any(|(p, _)| selection::free_end_at(doc, p.truncate()).is_some())).count();
                if held < places.len() {
                    out.push(o.id);
                }
            }
        }
        out
    }
}
