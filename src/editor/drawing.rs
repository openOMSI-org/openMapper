//! What the editor draws over the view.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- drawing

    /// The brush, ghosts and lines this frame shows.
    /// The points junction objects offer roads to join them (their `[splinehelper]`s).
    pub(super) fn helper_anchors(&self, assets: &mut Assets, centre: DVec2, radius: f64) -> Vec<DVec3> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        for (k, t) in &doc.tiles {
            if !roads::tile_near(tile_origin(*k), tile_size(), centre, radius + roads::HELPER_REACH) {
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
                    out.push(world + m.transform_point3(Vec3::new(h[0], h[1], h[2])).as_dvec3());
                }
            }
        }
        out
    }

    /// The camera distance the neighbour paths were last gathered with.
    pub fn note_view_distance(&self, distance: f64) {
        self.view_distance.set(distance);
    }

    /// How far from the crossing its neighbour paths are gathered and drawn, from the
    /// distance [`Editor::note_view_distance`] last recorded.
    pub fn neighbour_reach(&self) -> f64 {
        crate::lanes::neighbour_reach(self.view_distance.get())
    }

    pub fn extras(&self, cam: &crate::camera::Camera, assets: &mut Assets) -> FrameExtras {
        self.view_distance.set(cam.distance);
        let mut x = FrameExtras { grid: self.show_grid, selected: self.selected, selected_more: self.selection().into_iter().skip(1).collect(), hover: self.hover, ..Default::default() };
        let Some(doc) = self.doc.as_ref() else { return x };
        let w = (cam.distance * 0.004).clamp(0.08, 6.0) as f32;
        // (the dots that mark places on the ground are small: they are there to be seen, not to cover)
        let dw = w * 0.4;
        x.show_technical = self.show_technical || self.tool == Tool::Logic;
        x.lanes_drawn = self.tool == Tool::Logic || self.show_lanes;
        x.hide = self.hide;
        self.preset_extras(&mut x, cam, assets);
        // (the crossing being edited draws its own paths below, not the file's)
        let draft = self.crossing_draft.as_ref().map(|d| (d.0, d.1));
        // the AI's lanes: arrows the way traffic goes, ends green where joined, red where not
        // (thin and small: a lane is a line on the road, not a road of its own)
        if self.tool == Tool::Logic || self.show_lanes {
            let r = (cam.distance * 2.5).clamp(100.0, 3500.0);
            let (lanes, ends) = crate::lanes::near(doc, assets, cam.target.truncate(), r);
            let lw = (cam.distance * 0.00048).clamp(0.012, 0.42) as f32;
            for l in lanes.iter().filter(|l| !(draft.is_some() && l.object == draft)) {
                let color = match l.kind {
                    0 => [1.0, 0.78, 0.2, 0.9],
                    2 => [0.85, 0.5, 1.0, 0.9],
                    _ => [0.35, 0.8, 1.0, 0.9],
                };
                let lift = DVec3::Z * 0.15;
                let lifted: Vec<DVec3> = l.pts.iter().map(|q| *q + lift).collect();
                for s in lifted.windows(2) {
                    line(&mut x.overlay, cam, s[0], s[1], lw, color);
                }
                // (a flat mark beside the lane, not a chevron standing on it)
                let (along, against) = crate::ui_crossing::path_ways(l.direction);
                chevrons(&mut x.overlay, cam, &lifted, lw, (lw as f64 * 5.0).clamp(0.16, 0.55), (cam.distance * 0.08).clamp(8.0, 48.0), along, against, color);
            }
            for e in &ends {
                disc(&mut x.overlay, cam, e.pos + DVec3::Z * 0.2, (lw * 0.85).max(0.03), if e.linked { [0.35, 0.85, 0.45, 0.95] } else { [0.95, 0.25, 0.2, 0.95] });
            }
        }
        // the crossing being edited: its paths as the window has them, on the map itself
        if let Some((k, id, paths)) = self.crossing_draft.as_ref().map(|(k, id, p)| (*k, *id, p)) {
            if let Some(o) = doc.object(k, id) {
                let abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(true);
                let world = doc.object_world(k, o, abs);
                let m = crate::render::object_matrix(DVec3::ZERO, o.rot);
                let lift = DVec3::Z * 0.25;
                // (thin: the paths of a junction are many, and a wide line hides the road
                // under it)
                let lw = (cam.distance * 0.00028).clamp(0.007, 0.18) as f32;
                let picked = self.crossing_selected.clone();
                let is_picked_idx = |i: usize| picked.contains(&i);
                let count = paths.len();
                // (every path of the object, not only those near the camera. A reach and a
                // point budget used to drop the rest, and turning the view brought them back.
                // A straight line still takes a point a metre, a bend as many as its radius
                // needs: the coarse step of a big junction turned every arc into an elbow)
                let step = 0.5;
                let max_turn = 6.0;
                let mut drawn = 0usize;
                // (the picked paths are drawn after the neighbour lanes, so a lane on the same
                // line cannot cover the one being edited)
                for i in (0..count).filter(|&i| !is_picked_idx(i)) {
                    let p = &paths[i];
                    let pts: Vec<DVec3> = p.points_by_turn(step, max_turn).into_iter().map(|q| world + m.transform_point3(q.as_vec3()).as_dvec3()).collect();
                    let sink = self.crossing_sink.get(i).copied().unwrap_or(0.0) as f64;
                    drawn += paint_crossing_path(&mut x.overlay, cam, p, &pts, lw, lift, false, sink, true);
                }
                static OVERLAY_LOG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                if OVERLAY_LOG.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 120 == 0 {
                    log::trace!("crossing path overlay: {count} paths, {drawn} points, step {step} m");
                }
            }
            // (the paths of everything around it - other objects' and the roads' own lanes -
            // paler and lower: the crossing is seen in place among its neighbours, and its
            // own paths are what stand out)
            if !(self.tool == Tool::Logic || self.show_lanes) {
                if let Some(o) = doc.object(k, id) {
                    let _abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(true);
                    let centre = cam.target.truncate();
                    let radius = crate::lanes::neighbour_reach(cam.distance).max(500.0);
                    // (thin and pale: they are the crossing's surroundings, not what is edited)
                    let lw = (cam.distance * 0.00045).clamp(0.02, 0.35) as f32;
                    let lift = DVec3::Z * 0.25;
                    let (lanes, _) = crate::lanes::near(doc, assets, centre, radius);
                    // (nearest first: a long spline used to fill the buffer before the roads
                    // that actually meet the crossing were drawn)
                    let mut ranked: Vec<(f64, &crate::lanes::Lane)> = Vec::new();
                    for l in lanes.iter().filter(|l| l.object != Some((k, id))) {
                        if let Some((_, _, d)) = crate::lanes::visible_span(&l.pts, centre, radius) {
                            ranked.push((d, l));
                        }
                    }
                    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let mut drawn = 0usize;
                    let mut shown = 0usize;
                    for (_, l) in &ranked {
                        if drawn > NEIGHBOUR_POINTS {
                            break;
                        }
                        let Some((lo, hi, _)) = crate::lanes::visible_span(&l.pts, centre, radius) else { continue };
                        shown += 1;
                        let color = match (l.kind, l.spline.is_some()) {
                            (1, _) => [0.35, 0.85, 1.0, 0.9],
                            (2, _) => [0.85, 0.55, 1.0, 0.9],
                            // (a road's lane is a little paler than another object's)
                            (_, true) => [0.38, 0.90, 0.48, 0.85],
                            _ => [0.38, 0.98, 0.48, 0.95],
                        };
                        // (only the part inside the reach, and not every sample: a kilometre
                        // of road sampled every 3 m used up the buffer on its own)
                        let mut visible = Vec::new();
                        let mut i = lo;
                        while i < hi {
                            if drawn > NEIGHBOUR_POINTS {
                                break;
                            }
                            let mut j = i + 1;
                            while j < hi && (l.pts[j].truncate() - l.pts[i].truncate()).length() < 5.0 {
                                j += 1;
                            }
                            if visible.is_empty() {
                                visible.push(l.pts[i] + lift);
                            }
                            visible.push(l.pts[j] + lift);
                            i = j;
                        }
                        // (one ribbon, so a bend of the lane has no notch either)
                        if visible.len() >= 2 {
                            ribbon(&mut x.overlay, cam, &visible, lw, color);
                            drawn += visible.len().saturating_sub(1) * 6;
                        }
                        // (which way it goes, as the crossing's own paths do: a lane joined
                        // to the crossing has to be driven the right way round)
                        if !visible.is_empty() && drawn < NEIGHBOUR_POINTS {
                            let (along, against) = crate::ui_crossing::path_ways(l.direction);
                            let n = chevrons(&mut x.overlay, cam, &visible, lw, (lw as f64 * 5.0).clamp(0.12, 0.40), (cam.distance * 0.09).clamp(9.0, 50.0), along, against, color);
                            drawn += n * 3;
                        }
                        // (their real ends, when the end itself is in reach: a clip of the
                        // line is not an end, and is not a green circle. An end that already
                        // has the nearby-path mark is left: that mark is the circle, and a
                        // second one here was another layer on top of it)
                        for at in [l.pts.first().copied(), l.pts.last().copied()].into_iter().flatten() {
                            if (at.truncate() - centre).length() > radius || drawn > NEIGHBOUR_POINTS {
                                continue;
                            }
                            if self.crossing_nearby.iter().any(|(p, _)| (p.truncate() - at.truncate()).length() < 0.6) {
                                continue;
                            }
                            drawn += 60;
                            disc(&mut x.overlay, cam, at + lift, (lw * 0.7).max(0.016), color);
                        }
                    }
                    log::trace!("crossing neighbours: {shown} of {} paths within {radius} m", ranked.len());
                }
            }
            // (after the neighbours, which are drawn on top of everything before them: a lane
            // that runs on the picked path covered it, and only turning the view, which
            // swings a camera-facing ribbon, let it show again)
            if let Some(o) = doc.object(k, id) {
                let abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(true);
                let world = doc.object_world(k, o, abs);
                let m = crate::render::object_matrix(DVec3::ZERO, o.rot);
                let lift = DVec3::Z * 0.25;
                let lw = (cam.distance * 0.00028).clamp(0.007, 0.18) as f32;
                let count = paths.len();
                let step = 0.5;
                let max_turn = 6.0;
                for i in self.crossing_selected.iter().copied().filter(|&i| i < count) {
                    let p = &paths[i];
                    let pts: Vec<DVec3> = p.points_by_turn(step, max_turn).into_iter().map(|q| world + m.transform_point3(q.as_vec3()).as_dvec3()).collect();
                    let sink = self.crossing_sink.get(i).copied().unwrap_or(0.0) as f64;
                    paint_crossing_path(&mut x.overlay, cam, p, &pts, lw, lift, true, sink, true);
                }
            }
            // (one mark for both modes: a green disc is the end, and an arrow grows out of
            // it for the way. Starting has the one way a new path leaves; completing has the
            // two ways it may arrive, opposite each other)
            let len = crate::crossing_edit::end_mark_len(cam.distance);
            let green = [0.36, 0.95, 0.45, 1.0];
            let head = [0.86, 1.0, 0.9, 1.0];
            let frame = self.crossing_world.as_ref().map(|(_, m)| *m).unwrap_or(glam::Mat4::IDENTITY);
            for (pos, j) in &self.crossing_nearby {
                let lift = DVec3::Z * 0.4;
                let at = *pos + lift;
                disc(&mut x.overlay, cam, at, (len * 0.28) as f32, green);
                // (the joint's headings are the object's: the arrow is on the map, so they
                // are turned by the same matrix the yellow path is. Completing's two ways
                // start at the rim: both drawn from the middle covered the circle and read
                // as a second mark on top of it)
                let ways = if self.crossing_complete {
                    [crate::crossing_edit::heading_in_frame(j.geom, &frame), crate::crossing_edit::heading_in_frame(j.geom + 180.0, &frame)]
                } else {
                    [crate::crossing_edit::heading_in_frame(j.outward(), &frame), 0.0]
                };
                let n = if self.crossing_complete { 2 } else { 1 };
                for h in ways.into_iter().take(n) {
                    let origin = if self.crossing_complete {
                        let d = crate::roads::dir(h);
                        at + DVec3::new(d.x, d.y, 0.0) * (len * 0.28)
                    } else {
                        at
                    };
                    arrowhead(&mut x.overlay, origin, h, if self.crossing_complete { len * 0.62 } else { len }, head);
                }
            }
        }
        // an AI path has nothing to see: the picked and the hovered one drawn as lines
        // (a selection of thousands has no lines to show - the tint says what is picked, and
        // every one of them would be looked up in the assets for a path that is not drawn)
        {
            let editing = self.editing_paths();
            let sels = self.selection();
            let shown: Vec<Sel> = if editing || sels.len() <= 512 { sels } else { sels.into_iter().take(512).collect() };
            for (sel, color) in shown.into_iter().map(|s| (s, ORANGE)).chain(self.hover.map(|h| (h, WHITE))) {
                let Sel::Spline(k, id) = sel else { continue };
                let Some(s) = doc.spline(k, id) else { continue };
                if !editing && !assets.spline(&s.file).map(|m| m.is_ai_path()).unwrap_or(false) {
                    continue;
                }
                let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
                let n = (s.length / 1.0).ceil().max(2.0) as usize;
                let pts: Vec<DVec3> = (0..=n).map(|i| c.point_at(s.length * i as f64 / n as f64) + DVec3::Z * 0.25).collect();
                for p in pts.windows(2) {
                    line(&mut x.overlay, cam, p[0], p[1], w * 0.6, color);
                }
            }
        }
        // a row of car parks being laid out
        if let (Some(a), Some(c), Tool::Logic) = (self.parking_start, self.cursor, self.tool) {
            line(&mut x.overlay, cam, a + DVec3::Z * 0.3, c + DVec3::Z * 0.3, w, ORANGE);
            let d = (c - a).truncate();
            let len = d.length();
            if len > 0.5 {
                let n = (len / self.parking_step).floor() as usize + 1;
                for i in 0..n {
                    let t = if n > 1 { i as f64 / (n - 1) as f64 } else { 0.0 };
                    disc(&mut x.overlay, cam, a + (c - a) * t + DVec3::Z * 0.3, dw * 2.5, ORANGE);
                }
            }
        }
        // a lake's shore or a river's middle line clicked so far, on to the cursor
        if self.tool == Tool::Terrain && self.terrain_mode == TerrainMode::Water && self.water_shape != WaterShape::Brush && !self.water_pts.is_empty() {
            let blue = [0.35, 0.65, 1.0, 1.0];
            let lift = DVec3::Z * 0.4;
            let mut pts: Vec<DVec3> = self.water_pts.clone();
            if let (Some(c), true) = (self.cursor, self.cursor_in_view) {
                pts.push(c);
            }
            for p in pts.windows(2) {
                line(&mut x.overlay, cam, p[0] + lift, p[1] + lift, w, blue);
                if self.water_shape == WaterShape::River {
                    let d = (p[1] - p[0]).truncate();
                    let side = DVec2::new(-d.y, d.x).normalize_or_zero() * self.river_width as f64 * 0.5;
                    let o = DVec3::new(side.x, side.y, 0.0);
                    for s in [o, -o] {
                        line(&mut x.overlay, cam, p[0] + s + lift, p[1] + s + lift, w * 0.5, [1.0, 1.0, 1.0, 0.6]);
                    }
                }
            }
            if self.water_shape == WaterShape::Lake && pts.len() >= 3 {
                line(&mut x.overlay, cam, pts[pts.len() - 1] + lift, pts[0] + lift, w * 0.5, [0.35, 0.65, 1.0, 0.5]);
            }
            for p in &self.water_pts {
                disc(&mut x.overlay, cam, *p + lift, dw * 3.0, blue);
            }
        }
        // a ramp being laid out: its middle and its edges, from its start to the cursor
        if let (Some(a), Some(c), true) = (self.ramp_start, self.cursor, self.tool == Tool::Terrain && self.terrain_mode == TerrainMode::Ramp) {
            let d = (c - a).truncate();
            let side = DVec2::new(-d.y, d.x).normalize_or_zero() * self.brush_radius as f64 * 0.6;
            let lift = DVec3::Z * 0.4;
            line(&mut x.overlay, cam, a + lift, c + lift, w, ORANGE);
            for s in [side, -side] {
                let o = DVec3::new(s.x, s.y, 0.0);
                line(&mut x.overlay, cam, a + o + lift, c + o + lift, w * 0.5, [1.0, 1.0, 1.0, 0.6]);
            }
            disc(&mut x.overlay, cam, a + lift, dw * 3.0, ORANGE);
        }
        if let (true, Some(wire)) = (self.wire.show, doc.traffic.trolley.as_ref()) {
            crate::trolley::draw(&mut x, cam, wire, &self.wire, w, dw);
        }
        // GPS tracks to trace, in magenta on the ground
        for t in &self.trace_lines {
            let on = |p: DVec2| DVec3::new(p.x, p.y, doc.ground(p) + 0.4);
            for seg in t.windows(2) {
                let n = ((seg[1] - seg[0]).length() / 6.0).ceil().clamp(1.0, 50.0) as usize;
                for i in 0..n {
                    line(&mut x.overlay, cam, on(seg[0].lerp(seg[1], i as f64 / n as f64)), on(seg[0].lerp(seg[1], (i + 1) as f64 / n as f64)), w * 0.8, [0.95, 0.3, 0.85, 0.9]);
                }
            }
        }
        // a plant outline being clicked round, closed to the cursor
        if self.tool == Tool::Objects && self.plant_brush && self.plant_area {
            let color = if self.plant_erase { [1.0, 0.4, 0.4, 1.0] } else { [0.45, 0.9, 0.45, 1.0] };
            let on = |p: DVec2| DVec3::new(p.x, p.y, doc.ground(p) + 0.3);
            let mut pts: Vec<DVec2> = self.plant_outline.clone();
            if let (Some(c), true) = (self.cursor, self.cursor_in_view) {
                pts.push(c.truncate());
            }
            // (every 4 m on the ground, so the line lies over hills)
            let edge = |x: &mut FrameExtras, a: DVec2, b: DVec2, width: f32, color: [f32; 4]| {
                let n = ((b - a).length() / 4.0).ceil().max(1.0) as usize;
                for i in 0..n {
                    line(&mut x.overlay, cam, on(a.lerp(b, i as f64 / n as f64)), on(a.lerp(b, (i + 1) as f64 / n as f64)), width, color);
                }
            };
            for seg in pts.windows(2) {
                edge(&mut x, seg[0], seg[1], w, color);
            }
            if pts.len() >= 3 {
                edge(&mut x, pts[pts.len() - 1], pts[0], w * 0.6, [color[0], color[1], color[2], 0.5]);
            }
            for (i, p) in self.plant_outline.iter().enumerate() {
                disc(&mut x.overlay, cam, on(*p), dw * if i == 0 { 4.0 } else { 2.5 }, color);
            }
        }
        // a polygon being clicked out, closed to the cursor
        if self.tool == Tool::Objects && self.poly_draw {
            let color = [0.4, 0.8, 1.0, 1.0];
            let up = DVec3::new(0.0, 0.0, 0.1);
            let mut pts: Vec<DVec3> = self.poly_pts.clone();
            if let (Some(c), true) = (self.poly_corner(), self.cursor_in_view) {
                pts.push(c);
            }
            for seg in pts.windows(2) {
                line(&mut x.overlay, cam, seg[0] + up, seg[1] + up, w, color);
            }
            if pts.len() >= 3 {
                line(&mut x.overlay, cam, pts[pts.len() - 1] + up, pts[0] + up, w * 0.6, [color[0], color[1], color[2], 0.5]);
            }
            for (i, p) in self.poly_pts.iter().enumerate() {
                disc(&mut x.overlay, cam, *p + up, dw * if i == 0 { 4.0 } else { 2.5 }, color);
            }
        }
        match self.acts_as() {
            Tool::Objects if self.tool == Tool::Objects && self.plant_brush && self.plant_area => {}
            Tool::Objects if self.tool == Tool::Objects && self.plant_brush && self.cursor_in_view => {
                if let Some(c) = self.cursor {
                    let color = if self.plant_erase { [1.0, 0.4, 0.4, 1.0] } else { [0.45, 0.9, 0.45, 1.0] };
                    x.brush = Some(Brush { centre: c.truncate(), radius: self.brush_radius, color });
                }
            }
            Tool::Terrain | Tool::Paint if self.cursor_in_view => {
                if let Some(c) = self.cursor {
                    let color = match (self.tool, self.terrain_mode, self.paint_erase) {
                        (Tool::Terrain, TerrainMode::Lower | TerrainMode::Water, _) => [0.35, 0.65, 1.0, 1.0],
                        (Tool::Paint, _, true) => [1.0, 0.4, 0.4, 1.0],
                        _ => [1.0, 1.0, 1.0, 1.0],
                    };
                    x.brush = Some(Brush { centre: c.truncate(), radius: self.brush_radius, color });
                }
            }
            Tool::Roads => {
                // a bus bay where it would go
                if self.bus_pocket && !self.drawing_paths() {
                    self.bay_extras(&mut x, cam, w);
                }
                // the switches the track being drawn lays
                for p in &self.switch_plans {
                    let o = DVec3::new(p.origin.x, p.origin.y, doc.ground(p.origin.truncate()));
                    x.ghosts.push(Ghost { rel: p.rel.clone(), world: o, rot: [p.heading, 0.0, 0.0], tint: [0.35, 0.85, 0.45, 0.4] });
                }
                // a roundabout being laid out: its ring
                if let (Some((c, r)), Some(rel)) = (self.ring_radius(), &self.road_type) {
                    for sg in crate::roundabout::ring(c.truncate(), r, doc.global.left_hand_traffic) {
                        let mut s = piece_spline(rel, &sg, &[(c.z, 0.0), (c.z, 0.0)], 0, DVec2::ZERO);
                        s.pos[2] += 0.05;
                        x.ghost_splines.push((rel.clone(), s, [0.35, 0.85, 0.45, 0.3]));
                    }
                    disc(&mut x.overlay, cam, c, dw * 3.0, GREEN);
                }
                if let Some(rel) = &self.road_type {
                    if let Some((segs, z0, z1, _)) = &self.road_plan {
                        let pieces = roads::split(segs, 50.0);
                        let total = roads::total_length(&pieces).max(0.1);
                        let _ = total;
                        let profile = self.road_heights(assets, doc, &pieces, *z0, *z1);
                        for (i, p) in pieces.iter().enumerate() {
                            let mut s = piece_spline(rel, p, &profile, i, DVec2::ZERO);
                            // (the guide is the road's own height, surface included, not the ground under it)
                            let shown = omsi_geometry::SplineCurve::from_map(&s, DVec2::ZERO);
                            let n = (p.length / 2.0).ceil().max(1.0) as usize;
                            for j in 0..n {
                                let a = shown.point_at(s.length * j as f64 / n as f64);
                                let b = shown.point_at(s.length * (j + 1) as f64 / n as f64);
                                line(&mut x.overlay, cam, a + DVec3::Z * 0.3, b + DVec3::Z * 0.3, w * 0.6, [1.0, 1.0, 1.0, 0.5]);
                            }
                            s.pos[2] += 0.02;
                            x.ghost_splines.push((rel.clone(), s, [0.35, 0.85, 0.45, 0.25]));
                        }
                        if total > 1.0 {
                            let _ = total;
                        }
                    }
                }
                if let Some((s, _)) = &self.road_start {
                    disc(&mut x.overlay, cam, s.pos, dw * 1.5, GREEN);
                }
                // free ends near the camera, so the user sees where roads connect (not those
                // that already join a junction object). Not the whole map: a map of tens of
                // thousands of splines was a curve and a dot for every one of them, every frame.
                let focus = self.cursor.filter(|_| self.cursor_in_view).map(|c| c.truncate()).unwrap_or_else(|| cam.target.truncate());
                let reach = roads::end_marks_reach(cam.distance);
                let joined = if self.drawing_paths() { Vec::new() } else { self.helper_anchors(assets, focus, reach) };
                let free = |p: DVec3| !joined.iter().any(|j| (j.truncate() - p.truncate()).length() < 0.6);
                for (k, t) in doc.tiles.iter().filter(|_| !self.drawing_paths()) {
                    let org = tile_origin(*k);
                    for s in t.tile.splines.iter().filter(|s| !s.deleted && (s.prev_id == 0 || s.next_id == 0)) {
                        let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
                        if !roads::can_reach(start, s.length, focus, reach) {
                            continue;
                        }
                        let c = omsi_geometry::SplineCurve::from_map(s, org);
                        // (a kerb's end is marked where it is drawn, where the tool catches it)
                        let mid = assets.spline(&s.file).map(|m| crate::end_snap::profile_middle(&m, s.mirror)).unwrap_or(0.0);
                        let seen = |q: DVec3, along: f64| crate::end_snap::catch(q, along, along, mid, 0.0, true, true).0;
                        if s.prev_id == 0 {
                            let a = c.point_at(0.0);
                            if (a.truncate() - focus).length() <= reach && free(a) {
                                disc(&mut x.overlay, cam, seen(a, s.heading), dw * 2.0, [1.0, 1.0, 1.0, 0.6]);
                            }
                        }
                        if s.next_id == 0 {
                            let b = c.end_point();
                            if (b.truncate() - focus).length() <= reach && free(b) {
                                disc(&mut x.overlay, cam, seen(b, c.heading_at(s.length)), dw * 2.0, [1.0, 1.0, 1.0, 0.6]);
                            }
                        }
                    }
                }
                if let Some(a) = &self.road_snap {
                    disc(&mut x.overlay, cam, a.pos, dw * 1.5, ORANGE);
                    let d = roads::dir(a.heading);
                    line(&mut x.overlay, cam, a.pos, a.pos + DVec3::new(d.x, d.y, 0.0) * (w as f64 * 5.0), w, ORANGE);
                } else if let (Some(c), true) = (self.cursor, self.cursor_in_view) {
                    disc(&mut x.overlay, cam, c, dw * 2.0, WHITE);
                }
            }
            Tool::Objects => {
                // the points a junction piece or a road can be joined at, near the cursor
                if let (Some(c), true) = (self.cursor, self.cursor_in_view) {
                    for a in self.free_road_ends(&mut *assets, c.truncate(), (cam.distance * 0.6).clamp(30.0, 200.0)) {
                        disc(&mut x.overlay, cam, a.pos + DVec3::Z * 0.2, dw * 2.0, [1.0, 1.0, 1.0, 0.7]);
                    }
                }
                if let (Some((p, h)), Some(rel)) = (self.ghost_pos, &self.object_type) {
                    if self.cursor_in_view {
                        let ok = doc.tiles.contains_key(&tile_of(p.truncate()));
                        x.ghosts.push(Ghost { rel: rel.clone(), world: p, rot: [h, 0.0, 0.0], tint: if ok { [0.35, 0.85, 0.45, 0.35] } else { [1.0, 0.3, 0.3, 0.5] } });
                        if let Some((p2, h2)) = self.stop_twin {
                            x.ghosts.push(Ghost { rel: rel.clone(), world: p2, rot: [h2, 0.0, 0.0], tint: [0.35, 0.85, 0.45, 0.25] });
                        }
                        // an arrow for the front
                        let d = roads::dir(h);
                        line(&mut x.overlay, cam, p + DVec3::Z * 0.3, p + DVec3::new(d.x * 6.0, d.y * 6.0, 0.3), w, GREEN);
                        // set against a road: the road's edge it keeps its distance from
                        if let Some((edge, at)) = self.align_guide {
                            line(&mut x.overlay, cam, edge + DVec3::Z * 0.3, at + DVec3::Z * 0.3, w * 0.5, WHITE);
                            disc(&mut x.overlay, cam, edge + DVec3::Z * 0.3, w * 1.5, ORANGE);
                        }
                    }
                }
            }
            Tool::Tiles => {
                x.highlight_tile = self.hover_tile;
                let ts = tile_size();
                for k in &self.tile_marks {
                    if !doc.tiles.contains_key(k) {
                        continue;
                    }
                    let o = tile_origin(*k);
                    let h = doc.ground(o + DVec2::splat(ts * 0.5)) + 0.5;
                    let pts = [DVec3::new(o.x, o.y, h), DVec3::new(o.x + ts, o.y, h), DVec3::new(o.x + ts, o.y + ts, h), DVec3::new(o.x, o.y + ts, h)];
                    for i in 0..4 {
                        line(&mut x.overlay, cam, pts[i], pts[(i + 1) % 4], w * 2.5, [0.35, 0.8, 1.0, 1.0]);
                    }
                }
                if let Some(k) = self.hover_tile {
                    if !doc.tiles.contains_key(&k) {
                        let o = tile_origin(k);
                        let ts = tile_size();
                        let pts = [DVec3::new(o.x, o.y, 0.0), DVec3::new(o.x + ts, o.y, 0.0), DVec3::new(o.x + ts, o.y + ts, 0.0), DVec3::new(o.x, o.y + ts, 0.0)];
                        for i in 0..4 {
                            line(&mut x.overlay, cam, pts[i], pts[(i + 1) % 4], w * 2.0, GREEN);
                        }
                    }
                }
                // the outline of every tile that may be added
                for k in doc.tiles.keys() {
                    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                        let n = (k.0 + dx, k.1 + dy);
                        if doc.tiles.contains_key(&n) {
                            continue;
                        }
                        let o = tile_origin(n);
                        let ts = tile_size();
                        let h = doc.ground(tile_origin(*k) + DVec2::splat(ts * 0.5));
                        let c = DVec3::new(o.x + ts * 0.5, o.y + ts * 0.5, h);
                        disc(&mut x.overlay, cam, c, w * 6.0, [1.0, 1.0, 1.0, 0.35]);
                    }
                }
            }
            _ => {}
        }
        self.selection_extras(&mut x, cam, w, assets);
        x.resized = self.scale_preview.clone();
        x.resized.extend(self.view_marks.hidden.iter().map(|s| (*s, DVec3::ZERO)));
        if let (Some(m), Some(view)) = (self.mesh.as_ref().filter(|m| m.editing), self.gizmo_view.as_ref()) {
            m.extras(view, &mut x);
            if !m.tex_preview || m.xray {
                x.resized.push((m.inst, DVec3::ZERO));
            }
            x.hover = None;
        }
        self.shape_extras(&mut x);
        self.gizmo_extras(&mut x);
        // the grid things snap to, round the cursor (fading out), while snapping is on
        if let (true, Some(c)) = (self.snap_grid, self.cursor) {
            let step = self.grid_step.max(0.1);
            // (no more lines than a few dozen on the screen: a fine step seen from afar shows
            // every so many)
            let every = ((cam.distance * 0.02) / step).ceil().max(1.0);
            let cell = step * every;
            let n = 12i32;
            let base = DVec2::new((c.x / cell).round() * cell, (c.y / cell).round() * cell);
            let reach = cell * n as f64;
            for i in -n..=n {
                for (along_x, off) in [(true, i as f64 * cell), (false, i as f64 * cell)] {
                    // (each line in pieces, so it lies on the ground)
                    for j in -n..n {
                        let (s0, s1) = (j as f64 * cell, (j + 1) as f64 * cell);
                        let (p0, p1) = if along_x { (base + DVec2::new(s0, off), base + DVec2::new(s1, off)) } else { (base + DVec2::new(off, s0), base + DVec2::new(off, s1)) };
                        let fade = 1.0 - ((p0 + p1) * 0.5 - c.truncate()).length() / reach;
                        if fade <= 0.0 {
                            continue;
                        }
                        let z0 = doc.ground(p0) + 0.15;
                        let z1 = doc.ground(p1) + 0.15;
                        line(&mut x.overlay, cam, DVec3::new(p0.x, p0.y, z0), DVec3::new(p1.x, p1.y, z1), w * 0.35, [1.0, 1.0, 1.0, 0.35 * fade as f32]);
                    }
                }
            }
        }
        // the knife: a line across the road where a click cuts it
        if let Some(c) = self.cut_preview() {
            let half = doc.spline(c.key, c.id).and_then(|s| assets.spline(&s.file)).map(|m| m.half_width as f64).unwrap_or(4.0).max(1.5) + 0.5;
            let side = DVec3::new(c.dir.y, -c.dir.x, 0.0) * half;
            let lift = DVec3::Z * 0.4;
            let col = if c.fits { [1.0, 0.25, 0.2, 1.0] } else { [0.6, 0.6, 0.6, 1.0] };
            line(&mut x.overlay, cam, c.pos - side + lift, c.pos + side + lift, w * 1.5, col);
            disc(&mut x.overlay, cam, c.pos + lift, w * 2.5, col);
        }
        if let Some((a, b)) = self.ruler_line() {
            let lift = DVec3::Z * 0.5;
            line(&mut x.overlay, cam, a + lift, b + lift, w, [1.0, 0.85, 0.2, 1.0]);
            for p in [a, b] {
                disc(&mut x.overlay, cam, p + lift, w * 2.5, [1.0, 0.85, 0.2, 1.0]);
            }
        }
        crate::ruler_area::draw(&mut x, cam, self, w);
        if let Some(snap) = &self.vertex_snap {
            let ball_r = (cam.distance * 0.0025).clamp(0.03, 0.35);
            let disc_r = (ball_r * 1.6) as f32;
            let line_w = (cam.distance * 0.0012).clamp(0.02, 0.2) as f32;
            match snap.stage {
                VertexSnapStage::PickSource => {
                    for &(k, id) in &snap.objects {
                        let verts = Self::object_vertices_for_snap(doc, assets, k, id);
                        let dot_r = (cam.distance * 0.001).clamp(0.012, 0.08);
                        for p in verts {
                            ball(&mut x.overlay, p, dot_r, [1.0, 0.45, 0.45, 0.7]);
                        }
                    }
                    if let Some(hover) = snap.hover {
                        ball(&mut x.overlay, hover, ball_r, [1.0, 0.2, 0.2, 1.0]);
                        disc(&mut x.overlay, cam, hover, disc_r, [1.0, 0.85, 0.2, 0.6]);
                    }
                }
                VertexSnapStage::PickTarget { source } => {
                    ball(&mut x.overlay, source, ball_r, [1.0, 0.2, 0.2, 1.0]);
                    if let Some(hover) = snap.hover {
                        ball(&mut x.overlay, hover, ball_r, [0.2, 0.95, 0.35, 1.0]);
                        disc(&mut x.overlay, cam, hover, disc_r, [0.2, 0.95, 0.35, 0.6]);
                        line(&mut x.overlay, cam, source, hover, line_w, [1.0, 0.85, 0.2, 0.95]);
                    }
                }
                VertexSnapStage::PickSource2 { anchor } => {
                    // Anchor marker (distinct blue/cyan ball)
                    ball(&mut x.overlay, anchor, ball_r * 1.2, [0.1, 0.65, 1.0, 1.0]);
                    disc(&mut x.overlay, cam, anchor, disc_r * 1.2, [0.1, 0.65, 1.0, 0.5]);

                    for &(k, id) in &snap.objects {
                        let verts = Self::object_vertices_for_snap(doc, assets, k, id);
                        let dot_r = (cam.distance * 0.001).clamp(0.012, 0.08);
                        for p in verts {
                            if (p - anchor).length() > 0.02 {
                                ball(&mut x.overlay, p, dot_r, [1.0, 0.6, 0.2, 0.7]);
                            }
                        }
                    }
                    if let Some(hover) = snap.hover {
                        ball(&mut x.overlay, hover, ball_r, [1.0, 0.4, 0.1, 1.0]);
                        disc(&mut x.overlay, cam, hover, disc_r, [1.0, 0.8, 0.2, 0.6]);
                        line(&mut x.overlay, cam, anchor, hover, line_w * 1.2, [1.0, 0.7, 0.1, 0.9]);
                    }
                }
                VertexSnapStage::PickTarget2 { anchor, source2 } => {
                    // Baseline (anchor to source2)
                    ball(&mut x.overlay, anchor, ball_r * 1.2, [0.1, 0.65, 1.0, 1.0]);
                    ball(&mut x.overlay, source2, ball_r, [1.0, 0.4, 0.1, 1.0]);
                    line(&mut x.overlay, cam, anchor, source2, line_w * 1.2, [1.0, 0.6, 0.1, 0.85]);

                    if let Some(hover) = snap.hover {
                        ball(&mut x.overlay, hover, ball_r, [0.2, 0.95, 0.35, 1.0]);
                        disc(&mut x.overlay, cam, hover, disc_r, [0.2, 0.95, 0.35, 0.6]);
                        line(&mut x.overlay, cam, anchor, hover, line_w * 1.4, [0.2, 0.95, 0.35, 0.95]);
                    }
                }
            }
        }
        if let Some(snap) = &self.edge_snap {
            let line_w = (cam.distance * 0.002).clamp(0.04, 0.4) as f32;
            let dot_r = (cam.distance * 0.0016).clamp(0.02, 0.16);
            match snap.stage {
                EdgeSnapStage::PickSource => {
                    for &(k, id) in &snap.objects {
                        let edges = Self::object_edges_for_snap(doc, assets, k, id);
                        for e in edges {
                            line(&mut x.overlay, cam, e[0], e[1], (line_w * 0.4).max(0.02), [1.0, 0.65, 0.2, 0.4]);
                        }
                    }
                    if let Some((e, hit)) = snap.hover {
                        line(&mut x.overlay, cam, e[0], e[1], line_w * 1.8, [1.0, 0.5, 0.1, 1.0]);
                        ball(&mut x.overlay, e[0], dot_r, [1.0, 0.8, 0.2, 1.0]);
                        ball(&mut x.overlay, e[1], dot_r, [1.0, 0.8, 0.2, 1.0]);
                        disc(&mut x.overlay, cam, hit, (dot_r * 1.5) as f32, [1.0, 1.0, 0.3, 0.8]);
                    }
                }
                EdgeSnapStage::PickTarget { source } => {
                    line(&mut x.overlay, cam, source[0], source[1], line_w * 1.5, [1.0, 0.5, 0.1, 1.0]);
                    ball(&mut x.overlay, source[0], dot_r, [1.0, 0.8, 0.2, 1.0]);
                    ball(&mut x.overlay, source[1], dot_r, [1.0, 0.8, 0.2, 1.0]);

                    if let Some((e, hit)) = snap.hover {
                        line(&mut x.overlay, cam, e[0], e[1], line_w * 1.8, [0.2, 0.95, 0.35, 1.0]);
                        ball(&mut x.overlay, e[0], dot_r, [0.2, 0.95, 0.35, 0.8]);
                        ball(&mut x.overlay, e[1], dot_r, [0.2, 0.95, 0.35, 0.8]);
                        ball(&mut x.overlay, hit, dot_r * 1.2, [0.2, 1.0, 0.5, 1.0]);
                        line(&mut x.overlay, cam, source[0], hit, line_w * 0.8, [1.0, 0.85, 0.2, 0.9]);
                    }
                }
            }
        }
        x
    }
}
