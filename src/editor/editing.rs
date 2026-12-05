//! Selection and editing: what is picked, the gizmo that moves it, and editing AI paths'
//! points and links.

use super::*;

impl Editor {
    /// The parent an object takes its state from, and the objects that take theirs from it
    /// (`[varparent]`), both by tile and IDCode. Read from the whole map the first time it is
    /// asked for and kept while the map does not change.
    pub fn links_of(&mut self, id: i64, parent: Option<i64>) -> (Option<(TileKey, i64)>, Vec<(TileKey, i64)>) {
        let Some(doc) = self.doc.as_ref() else { return (None, Vec::new()) };
        let rev = doc.content_rev();
        if let Some((cached_rev, cached_id, got)) = &self.links_cache {
            if *cached_rev == rev && *cached_id == id {
                return got.clone();
            }
        }
        let parent = parent.and_then(|p| {
            doc.tiles.iter().find_map(|(k, t)| {
                let hit = t.tile.objects.iter().chain(&t.tile.attach_objects).any(|o| o.id == p) || t.tile.spline_attachments.iter().any(|a| a.id == p);
                hit.then_some((*k, p))
            })
        });
        let mut children = Vec::new();
        for (k, t) in &doc.tiles {
            for o in t.tile.objects.iter().chain(&t.tile.attach_objects) {
                if o.var_parent == Some(id) {
                    children.push((*k, o.id));
                }
            }
            for a in &t.tile.spline_attachments {
                if a.var_parent == Some(id) {
                    children.push((*k, a.id));
                }
            }
        }
        let got = (parent, children);
        self.links_cache = Some((rev, id, got.clone()));
        got
    }

    /// Everything selected, the one shown in the properties first.
    ///
    /// `also` is kept free of duplicates and of the one shown first (see
    /// [`set_selection`](Self::set_selection)), so this is a copy and nothing more: the windows
    /// and the view read the selection several times a frame, and a selection of a hundred
    /// thousand deduplicated on each read was most of a frame.
    /// The selection grows and the map's picture with it: the minimap can wait.
    pub fn moving(&self) -> bool {
        self.grab.is_some() || self.rot.is_some() || !matches!(self.drag, Drag::None)
    }

    pub fn selection(&self) -> Vec<Sel> {
        let Some(p) = self.selected else { return Vec::new() };
        let mut v: Vec<Sel> = Vec::with_capacity(1 + self.also.len());
        v.push(p);
        v.extend_from_slice(&self.also);
        v
    }

    pub fn is_selected(&self, s: Sel) -> bool {
        self.selected == Some(s) || (self.selected.is_some() && self.also.contains(&s))
    }

    /// Select one thing (or nothing).
    pub fn select(&mut self, s: Option<Sel>) {
        self.selected = s;
        self.path_point = None;
        self.path_connect = None;
        self.also.clear();
    }

    /// `N` outside the roads tool and the AI-path editor: a short spline carried on from the
    /// end of the selected one, as the crossing editor's N carries a path on. The new piece
    /// leaves the way that one arrives, on the same radius, eight to fifteen metres long, and
    /// becomes the selection. False when this key should stay "place a new object".
    pub fn continue_spline(&mut self) -> bool {
        if self.acts_as() == Tool::Roads || self.editing_paths() {
            return false;
        }
        let Some(Sel::Spline(k, id)) = self.selected else { return false };
        let Some(doc) = self.doc.as_ref() else { return false };
        let Some(s) = doc.spline(k, id).cloned() else { return false };
        if s.next_id != 0 {
            self.toast(tr("This end is already joined to something", "Этот конец уже к чему-то присоединён"));
            return true;
        }
        let org = tile_origin(k);
        let curve = omsi_geometry::SplineCurve::from_map(&s, org);
        let start = curve.end_point();
        let heading = roads::norm_deg(curve.heading_at(s.length));
        let length = s.length.clamp(8.0, 15.0);
        let radius = if s.radius.is_finite() { s.radius } else { 0.0 };
        let seg = Seg { start: start.truncate(), heading, length, radius };
        let nk = tile_of(start.truncate());
        if !doc.tiles.contains_key(&nk) {
            self.error(tr("The road leaves the map: add tiles there first", "Дорога выходит за карту: сначала добавьте тайлы"));
            return true;
        }
        let z1 = if self.auto_terrain && !self.keep_height { doc.ground(seg.end()) } else { start.z + curve.slope_at(s.length) * length };
        let grade = (z1 - start.z) / length * 100.0;
        let norg = tile_origin(nk);
        let tex = s.tex_offset + s.length;
        let chain = s.map_chain_offset.map(|c| c + s.length);
        self.history.begin(tr("Build road", "Строительство дороги"));
        let doc = self.doc.as_mut().unwrap();
        self.history.touch_tile(doc, k);
        if nk != k {
            self.history.touch_tile(doc, nk);
        }
        self.history.touch_global(doc);
        let nid = doc.new_id();
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(old) = t.tile.splines.iter_mut().find(|sp| sp.id == id && !sp.deleted) {
                old.next_id = nid;
            }
            t.touch_content();
        }
        let q = MapSpline {
            id: nid,
            prev_id: id,
            next_id: 0,
            pos: [start.x - norg.x, start.y - norg.y, start.z],
            heading,
            length,
            radius,
            grad_start: grade,
            grad_end: grade,
            delta_h: Some(z1 - start.z),
            is_h: true,
            tex_offset: tex,
            map_chain_offset: chain,
            deleted: false,
            ..s
        };
        let t = doc.tiles.get_mut(&nk).unwrap();
        t.tile.splines.push(q);
        t.touch_content();
        self.finish_step();
        self.select(Some(Sel::Spline(nk, nid)));
        true
    }

    pub fn set_selection(&mut self, v: Vec<Sel>) {
        let mut v = v.into_iter();
        self.selected = v.next();
        self.path_point = None;
        self.path_connect = None;
        let rest: Vec<Sel> = v.collect();
        // (deduplicated here once, so every read of the selection is a copy and nothing more:
        // the windows and the view read it several times a frame, and a selection of a
        // hundred thousand deduplicated on each read was most of a frame)
        self.also.clear();
        if rest.len() <= 1 {
            self.also.extend(rest.into_iter().filter(|s| Some(*s) != self.selected));
            return;
        }
        let mut seen: std::collections::HashSet<Sel> = std::collections::HashSet::with_capacity(rest.len());
        if let Some(p) = self.selected {
            seen.insert(p);
        }
        self.also.extend(rest.into_iter().filter(|s| seen.insert(*s)));
    }

    /// As [`set_selection`](Self::set_selection), for a list already free of duplicates and of
    /// the one that goes first (what a drag or a grab carries: it was read from a selection
    /// and moved, so nothing of it is twice).
    pub fn set_selection_unique(&mut self, v: Vec<Sel>) {
        let mut v = v.into_iter();
        self.selected = v.next();
        self.path_point = None;
        self.path_connect = None;
        self.also.clear();
        self.also.extend(v);
    }

    /// Shift-click: in the selection if it was not, out if it was.
    pub fn toggle_selected(&mut self, s: Sel) {
        let mut v = self.selection();
        // (a group comes and goes as one)
        let whole = if self.ctrl_held { vec![s] } else { self.with_groups(vec![s]) };
        if v.contains(&s) {
            v.retain(|x| !whole.contains(x));
        } else {
            for (i, w) in whole.into_iter().enumerate() {
                if !v.contains(&w) {
                    v.insert(i, w);
                }
            }
        }
        self.set_selection(v);
    }

    /// The spline selected alone (its grips are shown).
    pub fn single_spline(&self) -> Option<(TileKey, i64)> {
        match (self.selected, self.also.iter().any(|s| Some(*s) != self.selected)) {
            (Some(Sel::Spline(k, id)), false) => Some((k, id)),
            _ => None,
        }
    }

    /// Where the grips are: a road's three (its two ends and its middle); on an AI path, a grip
    /// at each of its points (the ends and the joints of its pieces) and one in the middle of
    /// each piece, to bend it.
    pub(super) fn handles(&self) -> Vec<((TileKey, i64), Handle, DVec3)> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let pieces: Vec<(TileKey, i64)> = if self.editing_paths() {
            self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect()
        } else {
            self.single_spline().into_iter().collect()
        };
        let mut out = Vec::new();
        for (k, id) in pieces.iter().copied() {
            let Some(s) = doc.spline(k, id) else { continue };
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
            // (a joint is the grip of the piece that ends there)
            let joined_before = self.editing_paths() && s.prev_id != 0 && pieces.iter().any(|p| p.1 == s.prev_id);
            if !joined_before {
                out.push(((k, id), Handle::Start, c.point_at(0.0)));
            }
            out.push(((k, id), Handle::End, c.end_point()));
            out.push(((k, id), Handle::Mid, c.point_at(s.length * 0.5)));
        }
        out
    }

    /// A grip as a ball: its centre and radius. The radius follows the size of the spline
    /// (a kerb's grips are small, a street's larger), but never drops below a few pixels
    /// on the screen, however far the camera is.
    pub(super) fn grip(&self, assets: &mut Assets, sp: (TileKey, i64), h: Handle, at: DVec3, dist: f64) -> (DVec3, f64) {
        let half = self.doc.as_ref().and_then(|d| d.spline(sp.0, sp.1)).and_then(|s| assets.spline(&s.file)).map(|m| m.half_width as f64).unwrap_or(1.5);
        let r = (half * 0.05).max(dist * 0.0025).clamp(0.05, 1.0);
        let r = if h == Handle::Mid { r * 0.75 } else { r };
        (at + DVec3::Z * (r * 0.5), r)
    }

    /// The grip the ray from `o` along `d` passes through (or just by: a grip takes clicks
    /// well beyond its edge). A point beats the middle of a piece when they lie close.
    pub(super) fn handle_at_ray(&self, assets: &mut Assets, o: DVec3, d: DVec3) -> Option<((TileKey, i64), Handle)> {
        let dir = d.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        self.handles()
            .into_iter()
            .filter_map(|(sp, h, q)| {
                let t = (q - o).dot(dir);
                if t <= 0.0 {
                    return None;
                }
                let (c, r) = self.grip(assets, sp, h, q, t);
                let off = (c - (o + dir * (c - o).dot(dir))).length();
                (off < r * 1.8).then_some(((sp, h), off / r + if h == Handle::Mid { 0.3 } else { 0.0 }))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(x, _)| x)
    }

    /// Take the picked point out of an AI path: the two pieces that meet there become one (its
    /// shape fitted again between their far ends), or, at an end, the last piece goes.
    pub(super) fn remove_path_point(&mut self) {
        let Some(((k, id), h)) = self.path_point.take() else { return };
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id).cloned() else { return };
        // (the piece before the point and the one after it)
        let (a, b) = match h {
            Handle::End if s.next_id != 0 => (Some((k, id)), doc.find_spline(s.next_id).map(|(nk, n)| (nk, n.id))),
            Handle::Start if s.prev_id != 0 => (doc.find_spline(s.prev_id).map(|(pk, p)| (pk, p.id)), Some((k, id))),
            Handle::Mid => {
                self.toast(tr("Pick a point (a dot at an end or where pieces meet) to take it out", "Выберите точку (кружок на конце или на стыке кусков), чтобы убрать её"));
                return;
            }
            // an end of the path: its last piece goes, if there is another
            _ => (None, None),
        };
        match (a, b) {
            (Some(a), Some(b)) => {
                let (Some(sa), Some(sb)) = (doc.spline(a.0, a.1).cloned(), doc.spline(b.0, b.1).cloned()) else { return };
                let (ca, cb) = (omsi_geometry::SplineCurve::from_map(&sa, tile_origin(a.0)), omsi_geometry::SplineCurve::from_map(&sb, tile_origin(b.0)));
                let (p0, p1) = (ca.point_at(0.0), cb.end_point());
                let keep0 = sa.prev_id != 0;
                let keep1 = sb.next_id != 0;
                let segs = reshape::fit(
                    reshape::End { pos: p0.truncate(), heading: keep0.then(|| roads::norm_deg(sa.heading)) },
                    reshape::End { pos: p1.truncate(), heading: keep1.then(|| roads::norm_deg(cb.heading_at(sb.length))) },
                )
                .or_else(|| reshape::fit(reshape::End { pos: p0.truncate(), heading: None }, reshape::End { pos: p1.truncate(), heading: None }));
                let Some(segs) = segs else {
                    self.error(tr("That bend is too sharp", "Слишком крутой поворот"));
                    return;
                };
                self.history.begin(tr("Remove a point of the path", "Убрать точку пути"));
                let plan = reshape::Plan { pieces: vec![reshape::Piece { key: a.0, id: a.1, segs, z0: p0.z, z1: p1.z, g0: None, g1: None }] };
                self.apply_plan(&plan);
                if let Some(doc) = self.doc.as_mut() {
                    // (the second piece goes; what followed it follows the first)
                    for t in [a.0, b.0] {
                        self.history.touch_tile(doc, t);
                    }
                    let after = sb.next_id;
                    // (kept before the delete unlinks it, or undo would leave it unlinked)
                    if let Some((nk, _)) = doc.find_spline(after) {
                        self.history.touch_tile(doc, nk);
                    }
                    doc.delete_spline(b.0, b.1);
                    if let Some(t) = doc.tiles.get_mut(&a.0) {
                        if let Some(x) = t.tile.splines.iter_mut().find(|x| x.id == a.1) {
                            x.next_id = after;
                        }
                        t.touch_content();
                    }
                    if after != 0 {
                        if let Some((nk, _)) = doc.find_spline(after) {
                            if let Some(t) = doc.tiles.get_mut(&nk) {
                                for x in t.tile.splines.iter_mut().filter(|x| x.id == after) {
                                    x.prev_id = a.1;
                                }
                                t.touch_content();
                            }
                        }
                    }
                }
                self.history.commit();
                self.select_path_pieces(a.0, a.1);
                self.toast(tr("Point taken out", "Точка убрана"));
            }
            _ => {
                // an end: the piece that ends the path goes, if the path has more than that one
                let linked = if h == Handle::Start { s.next_id != 0 } else { s.prev_id != 0 };
                if !linked {
                    self.toast(tr("A path of one piece: Del with nothing picked deletes it", "Путь из одного куска: Del без выбранной точки удалит его целиком"));
                    return;
                }
                self.history.begin(tr("Remove a point of the path", "Убрать точку пути"));
                if let Some(doc) = self.doc.as_mut() {
                    let (other, other_end) = if h == Handle::Start { (s.next_id, false) } else { (s.prev_id, true) };
                    self.history.touch_tile(doc, k);
                    if let Some((ok, _)) = doc.find_spline(other) {
                        self.history.touch_tile(doc, ok);
                        if let Some(t) = doc.tiles.get_mut(&ok) {
                            for x in t.tile.splines.iter_mut().filter(|x| x.id == other) {
                                if other_end { x.next_id = 0 } else { x.prev_id = 0 }
                            }
                            t.touch_content();
                        }
                        doc.delete_spline(k, id);
                        self.history.commit();
                        self.select_path_pieces(ok, other);
                        return;
                    }
                }
                self.history.commit();
            }
        }
    }

    /// The Move / Rotate / Scale handles of the selection (None: the Select tool's plain
    /// mode, nothing selected, or a single road being moved or scaled, which has grips of its
    /// own for that; it can still be turned).
    pub fn gizmo(&self) -> Option<crate::gizmo::Gizmo> {
        use crate::gizmo::{Gizmo, Mode};
        if let Some(g) = self.shape_gizmo() {
            return g;
        }
        if let Some(m) = self.mesh.as_ref().filter(|m| m.editing) {
            // (in the edit mode the handles move what is selected, even in plain Select)
            return m.gizmo(match self.xform {
                Xform::Rotate => Mode::Rotate,
                Xform::Scale => Mode::Scale,
                _ => Mode::Move,
            });
        }
        if self.tool != Tool::Select || self.xform == Xform::Select || self.cutting || self.ruler.is_some() {
            return None;
        }
        // (a road selected alone has only the turning handle: read from the selection kept rather
        // than from a copy of it made again - copies of a selection of thousands were most of a frame)
        if self.xform != Xform::Rotate && matches!(self.selected, Some(Sel::Spline(..))) && self.also.iter().all(|s| Some(*s) == self.selected) {
            return None;
        }
        let sels = self.selection();
        if sels.is_empty() {
            return None;
        }
        let doc = self.doc.as_ref()?;
        // (a selection of thousands: its middle read from every so many of them - a reading of
        // each, the whole map walked each frame, was most of a frame)
        let step = (sels.len() / 1024).max(1);
        let pts: Vec<DVec3> = sels.iter().step_by(step).filter_map(|s| self.world_of(doc, *s)).collect();
        if pts.is_empty() {
            return None;
        }
        let middle = pts.iter().sum::<DVec3>() / pts.len() as f64;
        let pivot = if self.xform == Xform::Rotate { road_start(doc, &sels).unwrap_or(middle) } else { middle };
        let mode = match self.xform {
            Xform::Rotate => Mode::Rotate,
            Xform::Scale => Mode::Scale,
            _ => Mode::Move,
        };
        // (one object scales along its own axes; the rest use the world's)
        let axes = match (mode, sels.as_slice()) {
            (Mode::Scale, [Sel::Object(k, id)]) => doc.object(*k, *id).map(|o| glam::DMat3::from_quat(crate::gizmo::object_quat(o.rot))).unwrap_or(glam::DMat3::IDENTITY),
            _ => glam::DMat3::IDENTITY,
        };
        // (a road turns only about the vertical: tilting it is its climb and banking)
        let roads = sels.iter().any(|s| matches!(s, Sel::Spline(..)));
        let allowed = if mode == Mode::Rotate && roads { [false, false, true] } else { [true; 3] };
        Some(Gizmo { mode, pivot, axes, allowed, cap: self.gizmo_cap.get() })
    }

    /// Where a selected thing stands in the world: an object's origin, a road's middle.
    fn world_of(&self, doc: &Document, s: Sel) -> Option<DVec3> {
        match s {
            Sel::Object(k, id) => {
                let o = doc.object(k, id)?;
                let abs = self.known_helpers.get(&o.file.to_lowercase()).map(|h| h.0).unwrap_or(false);
                Some(doc.object_world(k, o, abs))
            }
            Sel::Spline(k, id) => doc.spline(k, id).map(|sp| omsi_geometry::SplineCurve::from_map(sp, tile_origin(k)).point_at(sp.length * 0.5)),
            Sel::Attached(k, id) => selection::attachment_first(doc, k, id).map(|f| f.pose.pos),
        }
    }

    /// The view the handles are picked and dragged in, each frame.
    pub fn set_gizmo_view(&mut self, cam: &crate::camera::Camera, w: f32, h: f32, x: f32, y: f32) {
        self.gizmo_view = Some(crate::gizmo::View { cam: cam.clone(), w: w.max(1.0), h: h.max(1.0), pointer: DVec2::new(x as f64, y as f64) });
    }

    /// A drag let go of without its end (cancelled with Esc).
    pub fn stop_drag(&mut self) {
        self.drag = Drag::None;
    }

    /// What a drag of the handles or a sized operation has come to, for the status bar.
    pub fn drag_readout(&self) -> Option<String> {
        use crate::gizmo::Mode;
        // (the grab: how far it has gone, and the keys that steer it)
        if let Some(g) = &self.grab {
            let axis = match g.axis_name() {
                "" => String::new(),
                a => format!(" {a}"),
            };
            let d = g.delta;
            let path = if self.path_count > 0 {
                format!(" · {} {}", tr("Path", "Путь"), self.path_snap % self.path_count)
            } else {
                String::new()
            };
            return Some(format!(
                "{} {axis} {:.3} m ({:.3}, {:.3}, {:.3}){path} · {} · {}",
                tr("Grab", "Захват"),
                d.length(),
                d.x,
                d.y,
                d.z,
                tr("Ctrl: snap onto a path, F9: the next one", "Ctrl: привязать к пути, F9: следующий"),
                tr("X / Y / Z: lock the axis, numbers: how far, Enter or a click: done, Esc: cancel", "X / Y / Z: закрепить ось, цифры: как далеко, Enter или клик: готово, Esc: отмена")
            ));
        }
        if let Some((kind, v)) = self.mesh.as_ref().and_then(|m| m.modal_value()) {            let what = match kind {
                crate::meshedit::Sizing::Extrude => tr("Extrude", "Выдавливание"),
                crate::meshedit::Sizing::Inset => tr("Inset", "Вставка"),
                crate::meshedit::Sizing::Bevel => tr("Bevel", "Фаска"),
                crate::meshedit::Sizing::LoopCut(_) => tr("Loop cut", "Разрез петлёй"),
            };
            return Some(format!("{what} {v:.3} · {}", tr("click: done, right click / Esc: cancel, wheel: segments", "клик: готово, правый клик / Esc: отмена, колесо: сегменты")));
        }
        // (a turn taken hold of by R: how far it has turned, and the keys that steer it)
        if let Some(g) = &self.rot {
            return Some(format!(
                "{} {} · {} · {}",
                tr("Rotate", "Поворот"),
                g.readout(),
                tr("Shift: tenths of a degree", "Shift: десятые градуса"),
                tr("numbers: a turn in degrees, Enter or a click: done, Esc: cancel", "цифры: поворот в градусах, Enter или клик: готово, Esc: отмена")
            ));
        }
        let mode = match self.drag {
            Drag::Gizmo { grab, started: true } | Drag::MeshGizmo { grab, started: true } => grab.gizmo.mode,
            _ => return None,
        };
        Some(match mode {
            Mode::Move => format!("{} {:.3} m", tr("Move", "Перемещение"), self.xform_value),
            Mode::Rotate => format!("{} {:.1}°", tr("Rotate", "Поворот"), self.xform_value),
            Mode::Scale => format!("{} ×{:.3}", tr("Scale", "Масштаб"), self.xform_value),
        })
    }

    pub fn gizmo_view(&self) -> Option<crate::gizmo::View> {
        self.gizmo_view.clone()
    }

    /// Whether the cursor is on a handle (a press there takes it instead of the map).
    pub fn gizmo_under_cursor(&self) -> bool {
        matches!(self.drag, Drag::Gizmo { .. } | Drag::MeshGizmo { .. }) || matches!((self.gizmo(), &self.gizmo_view), (Some(g), Some(v)) if g.hit(v).is_some())
    }

    fn start_gizmo(&mut self, gz: crate::gizmo::Gizmo, part: crate::gizmo::Part, view: &crate::gizmo::View) {
        let Some(doc) = self.doc.as_ref() else { return };
        let sels = self.selection();
        let mut from: Vec<Origin> = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
        let mut partial = false;
        if gz.mode == crate::gizmo::Mode::Scale {
            let had = from.len();
            from.retain(|o| matches!(o.sel, Sel::Object(..)));
            if from.is_empty() {
                self.toast(tr("Roads are not scaled: change their length and width in their properties", "Дороги не масштабируются: длина и ширина меняются в их свойствах"));
                return;
            }
            partial = from.len() < had;
        }
        self.move_z_from = from.iter().map(|o| match o.sel {
            Sel::Object(k, id) => doc.object(k, id).map(|o| o.pos[2]).unwrap_or(0.0),
            Sel::Spline(k, id) => doc.spline(k, id).map(|s| s.pos[2]).unwrap_or(0.0),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.offset[1]).unwrap_or(0.0),
        })
        .collect();
        self.move_rot_from = from.iter().map(|o| match o.sel {
            Sel::Object(k, id) => doc.object(k, id).map(|o| o.rot).unwrap_or([0.0; 3]),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.rot).unwrap_or([0.0; 3]),
            Sel::Spline(..) => [0.0; 3],
        }).collect();
        self.move_world_from = from.iter().map(|o| self.world_of(doc, o.sel).unwrap_or(DVec3::new(o.pos.x, o.pos.y, 0.0))).collect();
        self.move_from = from;
        self.xform_value = 0.0;
        self.drag = Drag::Gizmo { grab: crate::gizmo::Grab::new(gz, part, view), started: false };
        if partial {
            self.toast(tr("Only the objects are scaled, the roads stay", "Масштабируются только объекты, дороги остаются"));
        }
    }

    /// A handle dragged: the selection follows from where it stood when it was taken.
    pub(super) fn drag_gizmo(&mut self, grab: crate::gizmo::Grab, started: bool) {
        use crate::gizmo::Change;
        let Some(view) = self.gizmo_view.clone() else { return };
        let change = grab.change(&view, self.snap_angle.then_some(self.angle_step));
        if !started {
            if !grab.moved(&view) || self.move_from.is_empty() {
                return;
            }
            self.history.begin(match change {
                Change::Move(_) => tr("Move", "Перемещение"),
                Change::Turn(..) => tr("Rotate", "Поворот"),
                Change::Scale(_) => tr("Scale", "Масштаб"),
            });
            self.drag = Drag::Gizmo { grab, started: true };
            self.move_arms = self.arms_for(&self.selection());
        }
        match change {
            Change::Move(d) => self.gizmo_move(grab.part, d),
            Change::Turn(axis, deg) => self.gizmo_turn(grab.gizmo.pivot, axis, deg),
            Change::Scale(s) => self.gizmo_scale(&grab.gizmo, s),
        }
    }

    fn gizmo_move(&mut self, part: crate::gizmo::Part, d: DVec3) {
        let first = self.move_from[0].pos;
        let mut delta = d.truncate();
        if delta.length() > 1e-9 {
            delta = self.snap_point(first + delta) - first;
            // (the grid may not pull it off the arrow it is held to)
            match part {
                crate::gizmo::Part::Axis(0) => delta.y = 0.0,
                crate::gizmo::Part::Axis(1) => delta.x = 0.0,
                _ => {}
            }
        }
        let dz = if self.snap_grid { (d.z / 0.05).round() * 0.05 } else { d.z };
        let Some(doc) = self.doc.as_mut() else { return };
        let now = selection::transform(doc, &mut self.history, &self.move_from, DVec2::ZERO, 0.0, delta);
        for (i, o) in self.move_from.iter().enumerate() {
            set_height(doc, &mut self.history, o.sel, self.move_z_from[i] + dz);
        }
        let all: Vec<selection::Arm> = self.move_arms.iter().flat_map(|g| g.1.iter().copied()).collect();
        self.carry_preview = selection::carry_plans(doc, &all, DVec2::ZERO, 0.0, delta, 0.0, &|_| false).into_iter().flatten().collect();
        self.move_delta = delta;
        self.xform_value = DVec3::new(delta.x, delta.y, dz).length();
        self.set_selection_unique(now);
    }

    fn gizmo_turn(&mut self, pivot: DVec3, axis: DVec3, deg: f64) {
        let Some(doc) = self.doc.as_mut() else { return };
        // about the vertical: as the Select tool always turned things (roads too)
        if axis.z.abs() > 0.999 {
            let cw = -deg * axis.z.signum();
            let now = selection::transform(doc, &mut self.history, &self.move_from, pivot.truncate(), cw, DVec2::ZERO);
            let all: Vec<selection::Arm> = self.move_arms.iter().flat_map(|g| g.1.iter().copied()).collect();
            self.carry_preview = selection::carry_plans(doc, &all, pivot.truncate(), cw, DVec2::ZERO, 0.0, &|_| false).into_iter().flatten().collect();
            self.xform_value = cw;
            self.set_selection_unique(now);
            return;
        }
        let q = glam::DQuat::from_axis_angle(axis, deg.to_radians());
        let mut now = Vec::new();
        for (i, o) in self.move_from.iter().enumerate() {
            let Sel::Object(_, id) = o.sel else { continue };
            let p = pivot + q * (self.move_world_from[i] - pivot);
            let rot = crate::gizmo::object_rot(q * crate::gizmo::object_quat(self.move_rot_from[i]));
            if let Some(s) = put_object_3d(doc, &mut self.history, id, p, rot, &self.known_helpers) {
                now.push(s);
            }
        }
        self.xform_value = deg;
        self.set_selection_unique(now);
    }

    fn gizmo_scale(&mut self, gz: &crate::gizmo::Gizmo, s: DVec3) {
        let Some(doc) = self.doc.as_mut() else { return };
        let mut now = Vec::new();
        let mut preview = Vec::new();
        for (i, o) in self.move_from.iter().enumerate() {
            let Sel::Object(_, id) = o.sel else { continue };
            // where it stands spreads from the middle along the handles' axes
            let local = gz.axes.transpose() * (self.move_world_from[i] - gz.pivot);
            let p = gz.pivot + gz.axes * (local * s);
            if let Some(sel) = put_object_3d(doc, &mut self.history, id, p, self.move_rot_from[i], &self.known_helpers) {
                now.push(sel);
                // and its own size, along its own axes
                let own = glam::DMat3::from_quat(crate::gizmo::object_quat(self.move_rot_from[i]));
                let world_scale = gz.axes * glam::DMat3::from_diagonal(s) * gz.axes.transpose();
                let f = DVec3::new((world_scale * own.col(0)).length(), (world_scale * own.col(1)).length(), (world_scale * own.col(2)).length());
                preview.push((sel, f));
            }
        }
        self.xform_value = if (s.x - s.y).abs() < 1e-9 && (s.y - s.z).abs() < 1e-9 { s.x } else { s.max_element().max(s.min_element()) };
        self.scale_preview = preview;
        self.set_selection_unique(now);
    }

    /// A handle let go: the roads the selection holds follow it, the ground under roads is
    /// made again, and scaled objects are handed to the app for their files.
    pub(super) fn finish_gizmo(&mut self, assets: &mut Assets, grab: crate::gizmo::Grab) {
        let sels = self.selection();
        if let Some(doc) = self.doc.as_mut() {
            selection::unlink_outside(doc, &mut self.history, &sels);
        }
        let arms = std::mem::take(&mut self.move_arms);
        match grab.gizmo.mode {
            crate::gizmo::Mode::Move => self.carry(&arms, DVec2::ZERO, 0.0, self.move_delta, 0.0),
            crate::gizmo::Mode::Rotate if matches!(grab.part, crate::gizmo::Part::Ring(2)) => self.carry(&arms, grab.gizmo.pivot.truncate(), self.xform_value, DVec2::ZERO, 0.0),
            _ => {}
        }
        self.ground_to_selection();
        self.rebuild_pending(assets);
        self.scale_requests = std::mem::take(&mut self.scale_preview).into_iter().filter(|(_, f)| (*f - DVec3::ONE).abs().max_element() > 1e-4).collect();
    }

    /// Give the objects a scale dragged out to scaled copies of their types (the step the drag
    /// opened is closed here).
    pub fn apply_scales(&mut self, roots: &crate::install::Roots) {
        if self.scale_requests.is_empty() {
            return;
        }
        let reqs = std::mem::take(&mut self.scale_requests);
        let mut failed = None;
        for (sel, f) in reqs {
            let Sel::Object(_, id) = sel else { continue };
            let Some(doc) = self.doc.as_mut() else { break };
            let Some((k, o)) = selection::object_by_id(doc, id) else { continue };
            // (openMapper's own objects take the size into their meshes, a copy of their own)
            let made = if crate::editable::is_editable(roots, &o.file) { crate::editable::scaled_copy(roots, &o.file, f) } else { crate::scaled::variant(roots, &o.file, f) };
            match made {
                Ok(rel) => {
                    self.history.touch_tile(doc, k);
                    // (the copy has the same height and helpers as what it was made from)
                    if let Some(h) = self.known_helpers.get(&o.file.to_lowercase()).cloned() {
                        self.known_helpers.insert(rel.to_lowercase(), h);
                    }
                    if let Some(ob) = doc.object_mut(k, id) {
                        ob.file = rel;
                    }
                    if let Some(t) = doc.tiles.get_mut(&k) {
                        t.touch_content();
                    }
                }
                Err(e) => failed = Some(e.to_string()),
            }
        }
        self.history.commit();
        if let Some(e) = failed {
            self.error(format!("{}: {e}", tr("Could not scale", "Не удалось масштабировать")));
        }
    }

    /// The Move / Rotate / Scale handles drawn on the selection.
    pub(super) fn gizmo_extras(&self, x: &mut FrameExtras) {
        let (Some(gz), Some(view)) = (self.gizmo(), self.gizmo_view.as_ref()) else { return };
        let (gz, active) = match self.drag {
            // (while dragging, the handles stay where they were taken)
            Drag::Gizmo { grab, started: true } => (crate::gizmo::Gizmo { pivot: grab.gizmo.pivot + self.drag_offset(&grab), ..grab.gizmo }, Some(grab.part)),
            Drag::Gizmo { grab, .. } => (gz, Some(grab.part)),
            Drag::MeshGizmo { grab, started: true } => (crate::gizmo::Gizmo { pivot: grab.gizmo.pivot, ..gz }, Some(grab.part)),
            Drag::MeshGizmo { grab, .. } => (gz, Some(grab.part)),
            _ => (gz, None),
        };
        let hot = if active.is_none() { gz.hit(view) } else { None };
        gz.draw(view, hot, active, &mut x.overlay);
    }

    /// How far the handles have gone with a move being dragged.
    fn drag_offset(&self, grab: &crate::gizmo::Grab) -> DVec3 {
        match (grab.gizmo.mode, &self.gizmo_view) {
            (crate::gizmo::Mode::Move, Some(view)) => match grab.change(view, None) {
                crate::gizmo::Change::Move(d) => d,
                _ => DVec3::ZERO,
            },
            _ => DVec3::ZERO,
        }
    }

    /// The left button down with the Select tool.
    pub(super) fn select_press(&mut self, shift: bool) {
        // (whatever the properties had open is done: the view's edit is a step of its own)
        if self.panel_step {
            self.panel_step = false;
            self.history.commit();
        }
        if let (Some(gz), Some(view)) = (self.gizmo(), self.gizmo_view.clone()) {
            if let Some(part) = gz.hit(&view) {
                if self.mesh.as_ref().map(|m| m.editing).unwrap_or(false) || self.shape_editing() {
                    self.drag = Drag::MeshGizmo { grab: crate::gizmo::Grab::new(gz, part, &view), started: false };
                } else {
                    self.start_gizmo(gz, part, &view);
                }
                return;
            }
        }
        if self.shape_press(shift) {
            return;
        }
        if let (Some(m), Some(view)) = (self.mesh.as_mut().filter(|m| m.editing), self.gizmo_view.clone()) {
            // (a press in the edit mode: an operation going on is done, or vertices, edges or
            // faces are picked; a second click soon picks the loop)
            if m.modal_active() {
                m.confirm();
                return;
            }
            let hit = m.pick(&view);
            let double = hit.is_some() && self.last_mesh_click.map(|(h, t)| Some(h) == hit && t.elapsed().as_millis() < 450).unwrap_or(false);
            m.click(hit, shift, double);
            self.last_mesh_click = if double { None } else { hit.map(|h| (h, Instant::now())) };
            return;
        }
        if let (Some(h), Some((k, id))) = (self.hover_handle, self.hover_handle_of) {
            // (on an AI path the grip pressed is the point picked: Del takes it out)
            self.path_point = self.editing_paths().then_some(((k, id), h));
            self.drag = Drag::Reshape(k, id, h);
            self.reshape = None;
            return;
        }
        let Some(mut hit) = self.hover else {
            if !shift {
                self.select(None);
            }
            return;
        };
        // (the aim meets more than one thing: the next plain click takes the one behind the
        // selection, then the next, and then the first again. Either can be picked however
        // close together they are.)
        let behind = self.hover_stack.len() > 1 && !shift && !self.ctrl_held;
        if behind {
            if let Some(i) = self.hover_stack.iter().position(|s| self.is_selected(*s)) {
                hit = self.hover_stack[(i + 1) % self.hover_stack.len()];
            }
        }
        if shift {
            self.toggle_selected(hit);
            return;
        }
        // Ctrl + click on the AI path being edited: a new point there, to drag
        if let (true, true, Sel::Spline(k, id), Some(c)) = (self.editing_paths(), self.ctrl_held, hit, self.cursor) {
            self.split_path_at(k, id, c.truncate());
            return;
        }
        // a double click on a road: the whole road, all its pieces up to where it branches or ends
        let double = self.last_click.map(|(s, t)| s == hit && t.elapsed().as_millis() < 450).unwrap_or(false);
        self.last_click = Some((hit, Instant::now()));
        if let (true, Sel::Spline(k, id)) = (double && !behind, hit) {
            self.last_click = None;
            // (an AI path: a double click puts a point in it, to drag; a road: the whole road)
            if let (true, Some(c)) = (self.editing_paths(), self.cursor) {
                self.split_path_at(k, id, c.truncate());
            } else {
                self.select_chain(k, id);
            }
            return;
        }
        let was_selected = self.is_selected(hit);
        if !self.is_selected(hit) {
            // (a group's thing brings the whole group; Ctrl + click takes it alone)
            let v = if self.ctrl_held { vec![hit] } else { self.with_groups(vec![hit]) };
            self.set_selection(v);
        }
        // an AI path is picked as a whole, each point of it a grip of its own
        if let (true, false, Sel::Spline(k, id)) = (self.editing_paths(), was_selected, hit) {
            self.select_path_pieces(k, id);
        }
        // a press on the selection may become a move of all of it (not in OMSI 2's and
        // Blender's key sets: there the move is G, and a click only picks)
        if let (true, Some(c), Some(doc)) = (self.press_drags, self.cursor, self.doc.as_ref()) {
            let mut sels = self.selection();
            // (the one grabbed leads: the grid holds its place)
            if let Some(i) = sels.iter().position(|s| *s == hit) {
                sels.swap(0, i);
            }
            self.move_from = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
            self.drag = Drag::Move { grab: c.truncate(), started: false };
        }
    }

    /// The spline and every one linked on from it either way: the road it is a piece of.
    /// An AI path's pieces round `id`: up to 8 each way along it (a long route through a whole
    /// town is not all picked at once, each piece with grips of its own).
    pub fn select_path_pieces(&mut self, k: TileKey, id: i64) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut v = vec![Sel::Spline(k, id)];
        let Some((_, first)) = doc.find_spline(id) else { return };
        for dir in [false, true] {
            let mut cur = first.clone();
            for _ in 0..8 {
                let n = if dir { cur.next_id } else { cur.prev_id };
                let Some((nk, next)) = (n != 0).then(|| doc.find_spline(n)).flatten() else { break };
                if v.contains(&Sel::Spline(nk, n)) {
                    break;
                }
                v.push(Sel::Spline(nk, n));
                cur = next.clone();
            }
        }
        self.set_selection(v);
    }

    pub fn select_chain(&mut self, k: TileKey, id: i64) {
        let Some(doc) = self.doc.as_ref() else { return };
        // (every spline's tile and links read once: each link looked up across the whole map
        // made a double click on a long road of a city take seconds)
        let mut links: std::collections::HashMap<i64, (TileKey, i64, i64)> = std::collections::HashMap::new();
        for (tk, t) in &doc.tiles {
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                links.entry(s.id).or_insert((*tk, s.prev_id, s.next_id));
            }
        }
        let mut v = vec![Sel::Spline(k, id)];
        let mut seen = std::collections::HashSet::from([id]);
        let mut todo = vec![id];
        while let Some(cur) = todo.pop() {
            let Some(&(_, prev, next)) = links.get(&cur) else { continue };
            for n in [prev, next] {
                if n != 0 && seen.len() < 5000 && seen.insert(n) {
                    if let Some(&(nk, _, _)) = links.get(&n) {
                        v.push(Sel::Spline(nk, n));
                        todo.push(n);
                    }
                }
            }
        }
        self.set_selection(v);
    }

    /// A point put into an AI path where it is nearest to `p`: the spline is cut there, so
    /// the joint becomes a grip that drags both pieces.
    pub(super) fn split_path_at(&mut self, k: TileKey, id: i64, p: DVec2) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id) else { return };
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        let n = (s.length / 0.5).ceil().max(2.0) as usize;
        let at = (0..=n).map(|i| s.length * i as f64 / n as f64).min_by(|a, b| (c.point_at(*a).truncate() - p).length().total_cmp(&(c.point_at(*b).truncate() - p).length())).unwrap_or(s.length * 0.5);
        // (a point right at an end would leave a piece too short to grab)
        if at < 1.0 || at > s.length - 1.0 {
            self.toast(tr("Too near the end: drag the end's dot instead", "Слишком близко к концу: тяните точку конца"));
            return;
        }
        let next = doc.find_spline(s.next_id).map(|(nk, _)| nk);
        self.history.begin(tr("Add a point to the path", "Точка в пути"));
        let doc = self.doc.as_ref().unwrap();
        self.history.touch_global(doc);
        self.history.touch_tile(doc, k);
        // (the path after it is linked to the new piece instead)
        if let Some(nk) = next {
            self.history.touch_tile(doc, nk);
        }
        self.doc.as_mut().unwrap().split_spline(k, id, at);
        self.history.commit();
        self.select_path_pieces(k, id);
        self.toast(tr("Point added: drag the dot where the pieces meet", "Точка добавлена: тяните кружок на стыке"));
    }

    /// "Connect to" is waiting for the second point.
    pub fn path_connect_on(&self) -> bool {
        self.path_connect.is_some()
    }

    /// Esc: only the connect is called off.
    pub fn take_path_connect(&mut self) -> bool {
        self.path_connect.take().is_some()
    }

    /// The picked path point is one end. The next click on another end joins the two paths
    /// (a gap between them gets a piece of the same type). Clicking the button again calls it off.
    pub fn arm_path_connect(&mut self) {
        if self.path_connect.take().is_some() {
            return;
        }
        let Some((sp, h)) = self.path_point else {
            self.toast(tr("Pick an end point of a path first", "Сначала выберите конечную точку пути"));
            return;
        };
        if h == Handle::Mid || !self.path_end_free(sp, h) {
            self.toast(if h == Handle::Mid {
                tr("Pick an end point of a path first", "Сначала выберите конечную точку пути")
            } else {
                tr("That point is already joined", "Эта точка уже соединена")
            });
            return;
        }
        self.path_connect = Some((sp, h));
    }

    /// Where a path's end is, and the heading of travel there (degrees, the way the piece runs).
    fn path_end_at(&self, sp: (TileKey, i64), h: Handle) -> Option<(DVec3, f64)> {
        let doc = self.doc.as_ref()?;
        let s = doc.spline(sp.0, sp.1)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(sp.0));
        Some(match h {
            Handle::Start => (c.point_at(0.0), c.heading_at(0.0)),
            Handle::End => (c.end_point(), c.heading_at(s.length)),
            Handle::Mid => return None,
        })
    }

    fn path_end_free(&self, sp: (TileKey, i64), h: Handle) -> bool {
        let Some(s) = self.doc.as_ref().and_then(|d| d.spline(sp.0, sp.1)) else { return false };
        match h {
            Handle::Start => s.prev_id == 0,
            Handle::End => s.next_id == 0,
            Handle::Mid => false,
        }
    }

    /// Join two free ends of AI paths so one runs on into the other. A gap gets a piece of the
    /// first path's type. An end that faces the wrong way is turned round first, the whole
    /// path it belongs to with it, so traffic keeps one direction.
    pub(super) fn connect_path_points(&mut self, a: ((TileKey, i64), Handle), b: ((TileKey, i64), Handle)) {
        if a.1 == Handle::Mid || b.1 == Handle::Mid {
            self.toast(tr("Click an end point of a path", "Щёлкните конечную точку пути"));
            return;
        }
        if a.0 == b.0 && a.1 == b.1 {
            self.toast(tr("Click the other point", "Щёлкните другую точку"));
            return;
        }
        if !self.path_end_free(a.0, a.1) || !self.path_end_free(b.0, b.1) {
            self.toast(tr("That point is already joined", "Эта точка уже соединена"));
            return;
        }
        let Some((pa, ha)) = self.path_end_at(a.0, a.1) else { return };
        let Some((pb, hb)) = self.path_end_at(b.0, b.1) else { return };
        let (chain_a, same, chain_b) = {
            let Some(doc) = self.doc.as_ref() else { return };
            let chain_a = path_chain(doc, a.0.1);
            let same = chain_a.iter().any(|p| p.1 == b.0.1);
            let chain_b = if !same && b.1 == Handle::End { path_chain(doc, b.0.1) } else { Vec::new() };
            (chain_a, same, chain_b)
        };
        // (the piece the new stretch leaves, and the one it arrives at)
        let (from, to, from_pos, to_pos, leave, arrive, turn) = if same {
            let (hk, hid) = chain_a[0];
            let (tk, tid) = *chain_a.last().unwrap();
            let (Some((fp, fl)), Some((tp, ta))) = (self.path_end_at((tk, tid), Handle::End), self.path_end_at((hk, hid), Handle::Start)) else { return };
            ((tk, tid), (hk, hid), fp, tp, fl, ta, Vec::new())
        } else {
            let leave = if a.1 == Handle::End { ha } else { roads::norm_deg(ha + 180.0) };
            let arrive = if b.1 == Handle::Start { hb } else { roads::norm_deg(hb + 180.0) };
            let mut turn = Vec::new();
            if a.1 == Handle::Start {
                turn.extend(chain_a);
            }
            if b.1 == Handle::End {
                turn.extend(chain_b);
            }
            (a.0, b.0, pa, pb, leave, arrive, turn)
        };
        let Some(doc) = self.doc.as_ref() else { return };
        let file = doc.spline(from.0, from.1).map(|s| s.file.clone()).unwrap_or_default();
        let mirror = doc.spline(from.0, from.1).map(|s| s.mirror).unwrap_or(false);
        let gap = (from_pos.truncate() - to_pos.truncate()).length();
        let segs = if gap <= 1.5 {
            Vec::new()
        } else {
            match reshape::fit(reshape::End { pos: from_pos.truncate(), heading: Some(leave) }, reshape::End { pos: to_pos.truncate(), heading: Some(arrive) })
                .or_else(|| reshape::fit(reshape::End { pos: from_pos.truncate(), heading: None }, reshape::End { pos: to_pos.truncate(), heading: None }))
            {
                Some(s) => s,
                None => {
                    self.error(tr("That bend is too sharp", "Слишком крутой поворот"));
                    return;
                }
            }
        };
        for p in &segs {
            if !doc.tiles.contains_key(&tile_of(p.start)) {
                self.toast(tr("There is no tile there", "Там нет клетки"));
                return;
            }
        }
        if turn.iter().any(|(k, id)| chain_has_rows(doc, &[(*k, *id)])) {
            self.error(tr("Remove the rows of objects along it first (they are measured from its start)", "Сначала уберите ряды объектов вдоль неё (они отмеряются от её начала)"));
            return;
        }
        self.history.begin(tr("Connect the path", "Соединить путь"));
        let doc = self.doc.as_ref().unwrap();
        self.history.touch_global(doc);
        let mut tiles: Vec<TileKey> = turn.iter().map(|p| p.0).chain([from.0, to.0]).chain(segs.iter().map(|p| tile_of(p.start))).collect();
        tiles.sort();
        tiles.dedup();
        for k in &tiles {
            self.history.touch_tile(doc, *k);
        }
        let doc = self.doc.as_mut().unwrap();
        if !turn.is_empty() {
            reverse_path(doc, &turn);
        }
        let ids: Vec<i64> = segs.iter().map(|_| doc.new_id()).collect();
        if !segs.is_empty() {
            let profile = even_profile(&segs, from_pos.z, to_pos.z);
            for (i, p) in segs.iter().enumerate() {
                let k = tile_of(p.start);
                let mut sp = piece_spline(&file, p, &profile, i, tile_origin(k));
                sp.id = ids[i];
                sp.prev_id = if i == 0 { from.1 } else { ids[i - 1] };
                sp.next_id = if i + 1 == ids.len() { to.1 } else { ids[i + 1] };
                sp.mirror = mirror;
                let t = doc.tiles.get_mut(&k).unwrap();
                t.tile.splines.push(sp);
                t.touch_content();
            }
        }
        let (next, prev) = if ids.is_empty() { (to.1, from.1) } else { (ids[0], *ids.last().unwrap()) };
        if from.1 == to.1 {
            set_path_link(doc, from.0, from.1, Some(next), Some(prev));
        } else {
            set_path_link(doc, from.0, from.1, Some(next), None);
            set_path_link(doc, to.0, to.1, None, Some(prev));
        }
        self.history.commit();
        self.path_point = None;
        self.select_path_pieces(from.0, from.1);
        self.toast(tr("Path connected", "Путь соединён"));
    }

    /// The button let go after dragging a grip: the new shape goes in.
    pub(super) fn finish_reshape(&mut self, k: TileKey, id: i64) {
        match self.reshape.take() {
            Some(Ok(plan)) => {
                self.history.begin(tr("Reshape road", "Изменение формы дороги"));
                self.apply_plan(&plan);
                if let Some((jid, centre, r)) = self.reshape_plate.take() {
                    let doc = self.doc.as_mut().unwrap();
                    if let Some(end) = selection::free_end_at(doc, centre.truncate()) {
                        if let Some(arm) = doc.trim(end.0, end.1, end.2, r) {
                            self.pending_arms.entry(jid).or_default().push(crate::junction::Arm { key: arm.0, id: arm.1, at_end: arm.2 });
                            self.pending_rebuild.push(jid);
                        }
                    }
                }
                self.finish_step();
                if self.editing_paths() {
                    self.select_path_pieces(k, id);
                } else {
                    self.select(Some(Sel::Spline(k, id)));
                }
            }
            Some(Err(e)) => self.error(e),
            None => {}
        }
    }

    /// The box dragged on the screen is let go: what is inside it is selected (added to the
    /// selection with `add`). `view`: the 3D view's corner and size in window points.
    pub fn finish_box(&mut self, assets: &mut Assets, cam: &crate::camera::Camera, view: (f32, f32, f32, f32), add: bool) {
        let Some([a, b]) = self.select_box.take() else { return };
        if self.shape_box(a, b, (view.0, view.1), add) {
            return;
        }
        if let (Some(m), Some(gv)) = (self.mesh.as_mut().filter(|m| m.editing), self.gizmo_view.as_ref()) {
            let (vx, vy, _, _) = view;
            if (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0 {
                if !add {
                    m.click(None, false, false);
                }
                return;
            }
            m.box_select(gv, DVec2::new((a.0 - vx) as f64, (a.1 - vy) as f64), DVec2::new((b.0 - vx) as f64, (b.1 - vy) as f64), add);
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        if (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0 {
            return;
        }
        let (vx, vy, w, h) = view;
        let extras = FrameExtras { show_technical: self.show_technical || self.tool == Tool::Logic, hide: self.hide, ..Default::default() };
        let found = selection::in_box(doc, cam, (a.0 - vx, a.1 - vy), (b.0 - vx, b.1 - vy), w, h, |f| assets.object(f).map(|m| m.technical && !extras.show_technical || crate::render::hidden_layer(&m, &extras)).unwrap_or(false), !self.hide[2]);
        let mut v = if add { self.selection() } else { Vec::new() };
        for s in found.into_iter().filter(|s| !self.view_marks.skips(*s)) {
            if !v.contains(&s) {
                v.push(s);
            }
        }
        let v = self.with_groups(v);
        let n = v.len();
        self.set_selection(v);
        if n > 0 {
            self.toast(format!("{} {n}", tr("Selected:", "Выбрано:")));
        }
    }

    /// Everything on the map (Ctrl+A).
    pub fn select_all(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return };
        let v: Vec<Sel> = doc
            .tiles
            .iter()
            .flat_map(|(k, t)| {
                t.tile
                    .objects
                    .iter()
                    .map(move |o| Sel::Object(*k, o.id))
                    .chain(t.tile.spline_attachments.iter().map(move |a| Sel::Attached(*k, a.id)))
                    .chain(t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| Sel::Spline(*k, s.id)))
            })
            .collect();
        self.set_selection(v);
    }

}
