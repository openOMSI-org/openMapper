//! The crossing as it is drawn: the plan and the 3D view, and what the pointer does on them.

use super::*;

impl CrossingPaths {
    // ------------------------------------------------------------ the view

    pub(super) fn fit_to(&mut self, size: Vec2, sheet: &Sheet) {
        let mut lo = DVec2::splat(f64::MAX);
        let mut hi = DVec2::splat(f64::MIN);
        for p in &sheet.crossing.paths {
            for q in p.points(1.0) {
                lo = lo.min(q.truncate());
                hi = hi.max(q.truncate());
            }
        }
        for h in &sheet.crossing.helpers {
            lo = lo.min(h.local().truncate());
            hi = hi.max(h.local().truncate());
        }
        // (the object itself: a crossing whose roads run far out is framed whole)
        if let Some((_, _, b)) = &self.footprint {
            if b[2] > b[0] && b[3] > b[1] {
                lo = lo.min(DVec2::new(b[0], b[1]));
                hi = hi.max(DVec2::new(b[2], b[3]));
            }
        }
        // (and the nearby ends a new path can be started from, when that mode is on)
        if self.nearby_mode() {
            for j in &self.nearby {
                lo = lo.min(j.pos.truncate());
                hi = hi.max(j.pos.truncate());
            }
        }
        if lo.x > hi.x {
            lo = DVec2::splat(-15.0);
            hi = DVec2::splat(15.0);
        }
        let centre = (lo + hi) / 2.0;
        let span = (hi - lo).max(DVec2::splat(12.0)) * 1.25;
        let s = (size.x as f64 / span.x).min(size.y as f64 / span.y);
        self.centre = centre;
        self.scale = (s as f32).clamp(0.6, 400.0);
    }

    pub(super) fn canvas_ui(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet, ed: &mut Editor, assets: Option<&mut Assets>) {
        let mut assets = assets;
        let size = Vec2::new(ui.available_width().max(320.0), ui.available_height().max(320.0));
        #[cfg(test)]
        {
            self.last_canvas = size;
        }
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if self.fit {
            self.fit = false;
            self.fit_to(rect.size(), sheet);
        }
        // (the lane ends the map's view draws as green circles: the drawing snaps to them the
        // same way, so an end taken in either view lands on the same point. Gathering them
        // runs `lanes::near`, which is not cheap, so the list is kept for a quarter of a
        // second. The window has taken `self.sheet`, so the crossing's own ends are not in
        // this list - those come from `snap_joint`)
        let now = ui.input(|i| i.time);
        if self.snap_pool.as_ref().is_none_or(|(at, _)| now >= *at) {
            self.snap_pool = Some((now + 0.25, self.gather_nearby(ed, assets.as_deref_mut())));
        }
        #[cfg(test)]
        {
            self.last_canvas_rect = Some(rect);
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            let pinch = ui.input(|i| i.zoom_delta());
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            let factor = (1.0 + scroll * 0.0025).max(0.2) * pinch;
            if factor != 1.0 {
                if let Some(h) = resp.hover_pos() {
                    let (scale, centre) = (self.scale, self.centre);
                    let before = DVec2::new(centre.x + (h.x - rect.center().x) as f64 / scale as f64, centre.y - (h.y - rect.center().y) as f64 / scale as f64);
                    self.scale = (self.scale * factor).clamp(0.6, 400.0);
                    let after = DVec2::new(centre.x + (h.x - rect.center().x) as f64 / self.scale as f64, centre.y - (h.y - rect.center().y) as f64 / self.scale as f64);
                    self.centre += before - after;
                }
            }
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.centre -= DVec2::new(d.x as f64, -d.y as f64) / self.scale as f64;
        }
        let (scale, centre) = (self.scale, self.centre);
        let to_screen = move |p: DVec2| Pos2::new(rect.center().x + ((p.x - centre.x) * scale as f64) as f32, rect.center().y - ((p.y - centre.y) * scale as f64) as f32);
        let from_screen = move |q: Pos2| DVec2::new(centre.x + (q.x - rect.center().x) as f64 / scale as f64, centre.y - (q.y - rect.center().y) as f64 / scale as f64);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, pal().view);
        // the object itself, so the crossing is seen under the paths
        {
            if let Some((_, tris, _)) = &self.footprint {
                let mut mesh = egui::Mesh::default();
                for t in tris.chunks_exact(9) {
                    let base = mesh.vertices.len() as u32;
                    for v in 0..3 {
                        let o = v * 3;
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: to_screen(DVec2::new(t[o] as f64, t[o + 1] as f64)),
                            uv: egui::epaint::WHITE_UV,
                            color: Color32::from_rgba_unmultiplied(190, 196, 190, 20),
                        });
                    }
                    mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
                }
                if !mesh.vertices.is_empty() {
                    painter.add(egui::Shape::mesh(mesh));
                }
            }
        }
        // the grid: metres close, tens away
        {
            let step = if scale >= 14.0 { 1.0 } else if scale >= 4.0 { 5.0 } else if scale >= 1.2 { 10.0 } else { 50.0 };
            let (lo, hi) = (from_screen(rect.left_bottom()), from_screen(rect.right_top()));
            let line = |a: DVec2, b: DVec2, zero: bool, major: bool| painter.line_segment([to_screen(a), to_screen(b)], Stroke::new(if zero { 1.5 } else { 1.0 }, Color32::from_white_alpha(if zero { 70 } else if major { 26 } else { 12 })));
            let mut x = (lo.x / step).floor() * step;
            while x <= hi.x {
                line(DVec2::new(x, lo.y), DVec2::new(x, hi.y), x == 0.0, (x / (step * 5.0)).fract().abs() < 1e-6);
                x += step;
            }
            let mut y = (lo.y / step).floor() * step;
            while y <= hi.y {
                line(DVec2::new(lo.x, y), DVec2::new(hi.x, y), y == 0.0, (y / (step * 5.0)).fract().abs() < 1e-6);
                y += step;
            }
        }
        // the object's own frame: x to the right, y (forward) up the page
        painter.line_segment([to_screen(DVec2::new(-3.0, 0.0)), to_screen(DVec2::new(3.0, 0.0))], Stroke::new(1.4, Color32::from_rgb(150, 90, 90)));
        painter.line_segment([to_screen(DVec2::new(0.0, -3.0)), to_screen(DVec2::new(0.0, 3.0))], Stroke::new(1.4, Color32::from_rgb(90, 150, 90)));

        // the paths
        for (i, p) in sheet.crossing.paths.iter().enumerate() {
            let on = self.is_picked(i);
            let base = if on { PICKED } else { kind_color(p.kind()) };
            let pts = p.points(0.5);
            // its edges, so the width is seen
            let half = (p.width() / 2.0).max(0.0);
            let mut left = Vec::with_capacity(pts.len());
            let mut right = Vec::with_capacity(pts.len());
            for (n, q) in pts.iter().enumerate() {
                let t = if n + 1 < pts.len() { pts[n + 1] - *q } else if n > 0 { *q - pts[n - 1] } else { DVec3::Y };
                let t = t.truncate();
                let len = t.length();
                let tangent = if len > 1e-9 { t / len } else { DVec2::Y };
                let normal = DVec2::new(tangent.y, -tangent.x);
                left.push(q.truncate() + normal * half);
                right.push(q.truncate() - normal * half);
            }
            let edge = Stroke::new(0.8, base.gamma_multiply(0.5));
            // (the picked path's own width, as a grey band lying on the deck: what a vehicle
            // would take, not just where it runs)
            if on {
                for n in 0..pts.len().saturating_sub(1) {
                    let quad = vec![to_screen(left[n]), to_screen(right[n]), to_screen(right[n + 1]), to_screen(left[n + 1])];
                    painter.add(egui::Shape::convex_polygon(quad, Color32::from_rgba_unmultiplied(180, 180, 190, 60), Stroke::NONE));
                }
            }
            for w in left.windows(2) {
                painter.line_segment([to_screen(w[0]), to_screen(w[1])], edge);
            }
            for w in right.windows(2) {
                painter.line_segment([to_screen(w[0]), to_screen(w[1])], edge);
            }
            for w in pts.windows(2) {
                painter.line_segment([to_screen(w[0].truncate()), to_screen(w[1].truncate())], Stroke::new(if on { 1.7 } else { 1.1 }, base));
            }
            // the way it goes
            let dir_arrow = |at: DVec2, along: DVec2, color: Color32| {
                let len = along.length();
                if len < 1e-6 {
                    return;
                }
                let d = along / len;
                let n = DVec2::new(-d.y, d.x);
                let tip = at + d * (5.5 / scale as f64);
                painter.add(egui::Shape::convex_polygon(vec![to_screen(tip), to_screen(at + n * (2.0 / scale as f64)), to_screen(at - n * (2.0 / scale as f64))], color, Stroke::NONE));
            };
            // (the way it goes, all along the path: one arrow at the middle is lost on a
            // long path, and a path of a few metres would show none at all)
            {
                let spacing = (46.0 / scale as f64).clamp(1.2, 25.0);
                let (along, against) = path_ways(p.direction());
                let mut acc = spacing * 0.5;
                let mut shown = 0;
                for w in pts.windows(2) {
                    let seg = (w[1] - w[0]).truncate().length();
                    if seg < 1e-9 {
                        continue;
                    }
                    acc += seg;
                    if acc < spacing {
                        continue;
                    }
                    acc = 0.0;
                    let mid = (w[0].truncate() + w[1].truncate()) * 0.5;
                    let d = (w[1] - w[0]).truncate() / seg;
                    if along {
                        dir_arrow(mid, d, base);
                        shown += 1;
                    }
                    if against {
                        dir_arrow(mid, -d, base);
                        shown += 1;
                    }
                }
                if shown == 0 {
                    // (a path shorter than the spacing still says which way it goes)
                    if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
                        let mid = (a.truncate() + b.truncate()) * 0.5;
                        let d = b.truncate() - a.truncate();
                        if along {
                            dir_arrow(mid, d, base);
                        }
                        if against {
                            dir_arrow(mid, -d, base);
                        }
                    }
                }
            }
            // its ends
            for at in [p.start().truncate(), p.end().truncate()] {
                let s = to_screen(at);
                painter.circle_filled(s, if on { 2.8 } else { 2.0 }, if on { HANDLE } else { base });
                painter.circle_stroke(s, 4.0, Stroke::new(0.8, Color32::from_white_alpha(if on { 110 } else { 34 })));
            }
        }
        // the spline helpers: where roads snap on
        for h in &sheet.crossing.helpers {
            let at = to_screen(h.local().truncate());
            painter.circle_stroke(at, 4.4, Stroke::new(1.3, SNAPPED));
            let d = crate::roads::dir(h.heading as f64);
            painter.line_segment([at, to_screen(h.local().truncate() + d * 4.0)], Stroke::new(1.2, SNAPPED));
        }
        // the end being dragged is locked onto another end: shown, so a snap is not a surprise
        if let Some(at) = self.snap_mark {
            painter.circle_stroke(to_screen(at.truncate()), 9.0, Stroke::new(1.6, SNAPPED));
        }
        // a new path is started from one of these: the ends of the paths round the crossing,
        // each with the way it runs away from it
        if self.nearby_mode() {
            let len = (20.0 / scale as f64).clamp(0.35, 1.4);
            let head = |painter: &egui::Painter, at: DVec3, heading: f64, reach: f64| {
                let d = crate::roads::dir(heading);
                let tip = to_screen(at.truncate() + d * reach);
                let base = at.truncate() + d * (reach * 0.22);
                let right = DVec2::new(d.y, -d.x) * (reach * 0.32);
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, to_screen(base + right), to_screen(base - right)],
                    Color32::from_rgb(210, 245, 220),
                    Stroke::NONE,
                ));
            };
            for j in &self.nearby {
                let s = to_screen(j.pos.truncate());
                if !rect.contains(s) {
                    continue;
                }
                painter.circle_stroke(s, 4.2, Stroke::new(1.3, SNAPPED));
                if self.complete_to {
                    // (out at the rim, so the two ways do not lie across the circle as a second one)
                    let out = |h: f64| {
                        let d = crate::roads::dir(h);
                        head(&painter, j.pos + DVec3::new(d.x, d.y, 0.0) * (len * 0.28), h, len * 0.62);
                    };
                    out(j.geom);
                    out(crate::roads::norm_deg(j.geom + 180.0));
                } else {
                    head(&painter, j.pos, j.outward(), len);
                }
            }
        }

        // ---- the mouse
        let ctrl = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
        let at = |pos: Pos2| -> DVec2 { from_screen(pos) };
        // (the picked path's own ends win: a path's end and the next path's start are often the
        // same point - the pieces of a join meet there - so nearest-first picked the neighbour's
        // disc and dragged the wrong path)
        let picked = self.selected;
        let handle = |sheet: &Sheet, pos: Pos2| -> Option<(usize, bool)> { end_at(sheet, picked, pos, &to_screen) };
        let path_at = |sheet: &Sheet, pos: Pos2| -> Option<usize> {
            let mut best: Option<(f32, usize)> = None;
            for (i, p) in sheet.crossing.paths.iter().enumerate() {
                for q in p.points(0.5) {
                    let d = to_screen(q.truncate()).distance(pos);
                    if d <= GRAB && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, i));
                    }
                }
            }
            // (a click on the line already picked keeps it: the paths of a junction run over
            // one another, and picking the one under the pointer would lose the one being
            // worked on)
            if let Some(i) = picked
                && best.is_some_and(|b| b.1 != i)
                && sheet.crossing.paths.get(i).is_some_and(|p| p.points(0.5).iter().any(|q| to_screen(q.truncate()).distance(pos) <= GRAB))
            {
                return Some(i);
            }
            best.map(|b| b.1)
        };
        // (a new path started at a nearby path's end - or the picked one carried on to it: the
        // press itself takes the one nearest the pointer, before anything of the crossing's
        // own paths is looked at - a green circle on top of an end would otherwise be a drag
        // of that end)
        if self.nearby_mode() && resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
            self.took_nearby = false;
            if let Some(o) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                let gap = (20.0 / scale as f64).clamp(0.35, 1.4) * 0.7;
                let pick = if self.complete_to {
                    self.nearby
                        .iter()
                        .copied()
                        .flat_map(|j| crate::crossing_edit::arrival_choices(j.pos, j, gap, j.geom))
                        .map(|(at, q)| (to_screen(at.truncate()).distance(o), q))
                        .filter(|(d, _)| *d <= GRAB + 6.0)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                } else {
                    self.nearby
                        .iter()
                        .copied()
                        .map(|j| (to_screen(j.pos.truncate()).distance(o), j))
                        .filter(|(d, _)| *d <= GRAB + 6.0)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                };
                if let Some((_, j)) = pick {
                    self.with_sheet(sheet, |me| me.take_nearby(j));
                    // (the click this press ends in is the same pick, not a second one: a join
                    // to the end just reached would be laid on top of it)
                    self.took_nearby = true;
                    return;
                }
            }
        }
        // (a new path is laid from where the mouse went down, as a road is laid with the
        // spline tool - taken on the press itself, so the drag starts where it began. On an
        // existing end it starts there, so a path can be carried on out of another)
        if self.draw && resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(o) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                let mut from = at(o);
                let mut z = sheet.crossing.paths.get(self.selected.unwrap_or(0)).map(|p| p.start().z).unwrap_or(0.0);
                self.draw_join = None;
                if let Some(j) = snap_joint(&sheet.crossing, usize::MAX, from, snap_reach(self.scale), ctrl) {
                    from = j.pos.truncate();
                    z = j.pos.z;
                    self.snap_mark = Some(j.pos);
                    self.draw_join = Some(j);
                }
                self.draw_from = Some(from);
                self.draw_from_z = z as f32;
                self.with_sheet(sheet, |me| me.push_undo());
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(pos) = resp.interact_pointer_pos() {
                // (drawing: the press laid a new path's start, so no path of the crossing is
                // taken and dragged)
                self.drag = if self.draw_from.is_some() { None } else { handle(sheet, pos) };
                if self.drag.is_some() {
                    self.snap_mark = None;
                    // (a rotation split into pieces before is done with: the drag moves the
                    // paths as they now are)
                    self.rot_drag = None;
                    self.with_sheet(sheet, |me| me.push_undo());
                }
                if self.drag.is_none() && !self.draw {
                    if let Some(i) = path_at(sheet, pos) {
                        let (add, run) = ui.input(|k| (k.modifiers.command || k.modifiers.ctrl, k.modifiers.shift));
                        self.pick_path(i, add || run, run);
                    }
                }
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some((i, at_end)), Some(pos)) = (self.drag, resp.interact_pointer_pos()) {
                if i < sheet.crossing.paths.len() {
                    let q = at(pos);
                    // (snapping is what the editor does: Ctrl keeps the end where the mouse is.
                    // A snapped end takes the other path's way and rise too, not just its point.
                    // The pool is the lane ends the map's view draws: the drawing takes them
                    // the same way, whichever is nearer, so the two views land on one point)
                    let reach = snap_reach(self.scale);
                    let joint = match self.snap_pool.as_ref() {
                        Some((_, pool)) => snap_any(&sheet.crossing, pool, i, q, reach, ctrl),
                        None => snap_joint(&sheet.crossing, i, q, reach, ctrl),
                    };
                    self.snap_mark = joint.map(|j| j.pos);
                    match joint {
                        Some(j) if at_end => {
                            // (a snapped end: the end goes onto the joint's point, its way and
                            // its rise. One path - nothing is split here; pieces belong to
                            // `Complete to a nearby path`)
                            join_end(&mut sheet.crossing, i, j);
                            self.pick_only(i);
                        }
                        Some(j) => join_start(&mut sheet.crossing, i, j),
                        None => {
                            // (a free end: it follows whatever is under it - the object's own
                            // mesh, or the road or ground of the map - so its height, and the
                            // rise between the two ends, are the deck's)
                            let tris = std::sync::Arc::clone(&self.surface);
                            let hint = self.deck_at(ed, assets, q);
                            move_end_on_surface(&mut sheet.crossing, i, at_end, q, &tris, hint);
                        }
                    }
                }
            }
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            self.drag = None;
            self.snap_mark = None;
        }
        // (let go: the path laid is the crossing's, and it is the one picked)
        if self.draw_from.is_some() && ui.input(|i| i.pointer.any_released()) {
            let release = ui.input(|i| i.pointer.latest_pos()).or(resp.interact_pointer_pos());
            let from_join = self.draw_join.take();
            if let Some(from) = self.draw_from.take() {
                if let Some(pos) = release {
                    let mut q = at(pos);
                    let end_joint = snap_joint(&sheet.crossing, usize::MAX, q, snap_reach(self.scale), ctrl);
                    if let Some(j) = end_joint {
                        q = j.pos.truncate();
                    }
                    if (q - from).length() > 0.25 {
                        let z = self.draw_from_z;
                        let mut p = Path::default();
                        p.set_start(DVec3::new(from.x, from.y, z as f64));
                        p.set_end(DVec3::new(q.x, q.y, z as f64));
                        // (laid out of another path's end: it leaves in that path's way, and
                        // at its rise; laid onto one: it arrives in its way as well)
                        if let Some(j) = from_join {
                            let pieces = match end_joint {
                                Some(e) => connect_segs(from, j.outward(), q, e.through(), self.side),
                                None => forward_segs(from, j.outward(), q, self.side),
                            };
                            let end = match end_joint {
                                Some(e) => PieceEnd::At { z: e.pos.z, slope: e.slope },
                                None => PieceEnd::Surface,
                            };
                            let a = DVec3::new(from.x, from.y, j.pos.z);
                            // (driven the way the path it was laid out of is driven, compared
                            // with the new pieces' own geometry)
                            for mut piece in lay_join(&p, a, j.slope, &pieces, end, false, &self.surface) {
                                piece.v[10] = j.direction_for(piece.heading()) as f32;
                                sheet.crossing.paths.push(piece);
                            }
                            self.pick_only(sheet.crossing.paths.len() - 1);
                            self.reveal = true;
                            return;
                        }
                        if let Some(j) = end_joint {
                            p.fit_end_tangent(j.through());
                            p.set_end_height_and_slope(j.pos.z, j.slope);
                        } else {
                            // (a path drawn on the crossing sits on the deck, one grade)
                            if let Some(z) = self.surface_height(p.start().truncate()) {
                                p.v[2] = z as f32;
                            }
                            if let Some(z) = self.surface_height(p.end().truncate()) {
                                set_end_height(&mut p, z);
                            } else {
                                let z = p.end().z;
                                set_end_height(&mut p, z);
                            }
                        }
                        sheet.crossing.paths.push(p);
                        self.pick_only(sheet.crossing.paths.len() - 1);
                        self.reveal = true;
                    }
                }
            }
        }
        if resp.clicked() && self.drag.is_none() && !self.draw {
            if let Some(pos) = resp.interact_pointer_pos() {
                if self.nearby_mode() {
                    // (a nearby path's end picked: a new path starts there, or the picked one
                    // is carried on to it)
                    let hit = self
                        .nearby
                        .iter()
                        .copied()
                        .filter(|j| to_screen(j.pos.truncate()).distance(pos) <= GRAB + 6.0)
                        .min_by(|a, b| to_screen(a.pos.truncate()).distance(pos).total_cmp(&to_screen(b.pos.truncate()).distance(pos)));
                    if std::mem::take(&mut self.took_nearby) {
                        // (the press took it already)
                    } else if let Some(j) = hit {
                        self.with_sheet(sheet, |me| me.take_nearby(j));
                    }
                } else if let Some(i) = path_at(sheet, pos) {
                    // (Ctrl adds to the pick and Shift takes a run, as a list does)
                    let (add, run) = ui.input(|k| (k.modifiers.command || k.modifiers.ctrl, k.modifiers.shift));
                    self.pick_path(i, add || run, run);
                }
            }
        }
        if resp.hovered() {
            if let Some(pos) = resp.hover_pos() {
                if handle(sheet, pos).is_some() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                } else if self.draw || self.nearby_mode() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                }
            }
        }
        // the path being laid: from where it was pressed to where the mouse is
        if let Some(from) = self.draw_from {
            if let Some(pos) = resp.hover_pos().or(resp.interact_pointer_pos()) {
                let to = at(pos);
                let half = (Path::default().width() / 2.0) as f32 * scale;
                let d = to - from;
                let n = if d.length() > 1e-9 { DVec2::new(d.y, -d.x).normalize() * half as f64 } else { DVec2::new(0.0, half as f64) };
                let quad = vec![to_screen(from + n), to_screen(to + n), to_screen(to - n), to_screen(from - n)];
                painter.add(egui::Shape::convex_polygon(quad, PICKED.gamma_multiply(0.25), Stroke::new(1.2, PICKED)));
                painter.circle_filled(to_screen(from), 3.5, PICKED);
                painter.circle_filled(to_screen(to), 3.5, PICKED);
            }
        }
        // the picked path's ends, again, over everything: these are what is dragged
        if let Some(i) = self.selected.filter(|i| *i < sheet.crossing.paths.len()) {
            let p = &sheet.crossing.paths[i];
            for at in [p.start().truncate(), p.end().truncate()] {
                painter.circle_stroke(to_screen(at), 9.0, Stroke::new(1.6, PICKED));
            }
        }
    }
}
