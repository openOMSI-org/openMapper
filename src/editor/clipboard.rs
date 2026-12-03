//! The clipboard, and typed numbers for a panel step.

use super::*;

impl Editor {
    // ------------------------------------------------------------ clipboard

    /// Copy the selection; returns how many things were copied.
    pub fn copy(&mut self, lib: &Library) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let clip = crate::clipboard::copy(doc, &self.selection(), |f| lib.find(f).map(|a| a.abs_height).unwrap_or(false));
        let n = clip.len();
        if n > 0 {
            self.clip = Some(clip);
            self.toast(format!("{} {n}", tr("Copied:", "Скопировано:")));
        }
        n
    }

    /// Something was copied (to paste).
    pub fn has_clip(&self) -> bool {
        self.clip.is_some()
    }

    pub fn cut(&mut self, lib: &Library) {
        if self.copy(lib) > 0 {
            self.delete_selected();
        }
    }

    /// Paste what was copied round the cursor (without one, a little beside where it was).
    pub fn paste(&mut self, lib: &Library) {
        let Some(clip) = self.clip.clone() else {
            self.toast(tr("Nothing copied yet", "Ещё ничего не скопировано"));
            return;
        };
        let at = match self.cursor {
            Some(c) => self.snap_point(c.truncate()),
            None => clip.at.truncate() + DVec2::splat(5.0),
        };
        self.paste_clip(&clip, at, tr("Paste", "Вставка"), lib);
    }

    /// Copy the selection and put the copy down beside it (the clipboard stays as it was).
    pub fn duplicate(&mut self, lib: &Library) {
        let Some(doc) = self.doc.as_ref() else { return };
        let clip = crate::clipboard::copy(doc, &self.selection(), |f| lib.find(f).map(|a| a.abs_height).unwrap_or(false));
        if clip.is_empty() {
            return;
        }
        let step = if self.snap_grid { self.grid_step.max(1.0) * (4.0 / self.grid_step.max(1.0)).ceil() } else { 4.0 };
        let at = clip.at.truncate() + DVec2::splat(step);
        self.paste_clip(&clip, at, tr("Duplicate", "Дублирование"), lib);
    }

    /// The ground under each selected object made level with its foot (where it stands at its
    /// middle), its outline and 3 m round it blending into the ground about. How many.
    pub fn level_under_objects(&mut self, assets: &mut Assets) -> usize {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let mut done = 0;
        self.history.begin(tr("Level the ground", "Выравнивание земли"));
        for s in &sels {
            let Sel::Object(k, id) = *s else { continue };
            let Some(o) = doc.object(k, id).cloned() else { continue };
            let Some(model) = assets.object(&o.file) else { continue };
            if model.tree.is_some() {
                continue;
            }
            let centre = tile_origin(k) + DVec2::new(o.pos[0], o.pos[1]);
            let level = if model.abs_height { o.pos[2] } else { doc.ground(centre) as f64 };
            level_ground(doc, &mut self.history, centre, o.rot[0], (model.lo, model.hi), level);
            done += 1;
        }
        self.history.commit();
        done
    }

    /// The selected objects turned the way the nearest road runs where it passes them (within
    /// 60 m; the heading a row along that road would give them). How many were turned.
    pub fn align_to_roads(&mut self) -> usize {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let mut turns: Vec<(TileKey, i64, f64)> = Vec::new();
        for s in &sels {
            let Sel::Object(k, id) = *s else { continue };
            let Some(o) = doc.object(k, id) else { continue };
            let p = tile_origin(k) + DVec2::new(o.pos[0], o.pos[1]);
            let mut best: Option<(f64, f64)> = None;
            for (sk, t) in &doc.tiles {
                let org = tile_origin(*sk);
                for sp in t.tile.splines.iter().filter(|x| !x.deleted) {
                    let start = org + DVec2::new(sp.pos[0], sp.pos[1]);
                    if (start - p).length() > sp.length + 60.0 {
                        continue;
                    }
                    let c = omsi_geometry::SplineCurve::from_map(sp, org);
                    let n = (sp.length.ceil() as usize).clamp(2, 2000);
                    for i in 0..=n {
                        let at = sp.length * i as f64 / n as f64;
                        let d = (c.point_at(at).truncate() - p).length();
                        if d < 60.0 && best.map(|b| d < b.0).unwrap_or(true) {
                            best = Some((d, c.heading_at(at)));
                        }
                    }
                }
            }
            if let Some((_, h)) = best {
                turns.push((k, id, roads::norm_deg(h)));
            }
        }
        if turns.is_empty() {
            return 0;
        }
        self.history.begin(tr("Turn objects", "Поворот объектов"));
        for (k, id, h) in &turns {
            self.history.touch_tile(doc, *k);
            if let Some(o) = doc.object_mut(*k, *id) {
                o.rot[0] = *h;
            }
            doc.tiles.get_mut(k).map(|t| t.touch_content());
        }
        self.history.commit();
        turns.len()
    }

    /// `n` copies of the selection in a row, each `step` (m) on from the one before and its
    /// objects turned `turn` degrees more (a fence, a row of houses, an avenue), in one step.
    /// All of them are selected.
    /// The selection copied `n` times a `step` on (each turned `turn` more), in `rows`
    /// rows a `row_step` apart (a grid: an orchard, a car park), one undo step.
    pub fn array(&mut self, lib: &Library, n: usize, step: DVec2, turn: f64, rows: usize, row_step: DVec2) {
        let sels = self.selection();
        let Some(doc) = self.doc.as_mut() else { return };
        let clip = crate::clipboard::copy(doc, &sels, |f| lib.find(f).map(|a| a.abs_height).unwrap_or(false));
        let rows = rows.max(1);
        if clip.is_empty() || (n == 0 && rows < 2) || (step.length() < 0.01 && turn.abs() < 1e-6 && rows < 2) {
            return;
        }
        self.history.begin(tr("Copies in a row", "Копии в ряд"));
        self.history.touch_global(doc);
        let mut all = sels.clone();
        let mut lost = 0;
        // (the original is the first of the first row)
        let places: Vec<(usize, DVec2)> = (0..rows).flat_map(|r| (0..=n).map(move |i| (i, row_step * r as f64 + step * i as f64))).filter(|(i, _)| *i > 0 || rows > 1).filter(|p| p.1.length() > 1e-9 || p.0 > 0).take(2000).collect();
        for (i, off) in places {
            let at2 = clip.at.truncate() + off;
            for k in crate::clipboard::tiles_touched(doc, &clip, at2) {
                self.history.touch_tile(doc, k);
            }
            let at = DVec3::new(at2.x, at2.y, doc.ground(at2));
            let got = crate::clipboard::paste(doc, &clip, at);
            lost += clip.len() - got.len();
            for s in &got {
                if let Sel::Object(k, id) = *s {
                    if let Some(o) = doc.object_mut(k, id) {
                        o.rot[0] = crate::roads::norm_deg(o.rot[0] + turn * i as f64);
                    }
                }
            }
            all.extend(got);
        }
        self.history.commit();
        if lost > 0 {
            self.toast(format!("{} {lost}", tr("Left out (off the map):", "Пропущено (за картой):")));
        }
        self.set_selection(all);
    }

    pub(super) fn paste_clip(&mut self, clip: &crate::clipboard::Clip, at: DVec2, label: &str, lib: &Library) {
        let Some(doc) = self.doc.as_mut() else { return };
        let tiles = crate::clipboard::tiles_touched(doc, clip, at);
        if tiles.is_empty() {
            self.error(tr("There is no tile here: add one with the Tiles tool", "Здесь нет тайла: добавьте его инструментом «Тайлы»"));
            return;
        }
        self.history.begin(label);
        for k in tiles {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        let at = DVec3::new(at.x, at.y, doc.ground(at));
        let got = crate::clipboard::paste(doc, clip, at);
        // the ground comes to the roads pasted (the catalogue knows their widths)
        let roads: Vec<(TileKey, i64)> = got.iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((*k, *id)) } else { None }).collect();
        self.ground_to(&roads, &|f| lib.find(f).filter(|a| matches!(a.category, crate::library::Category::Roads | crate::library::Category::Tracks)).map(|a| a.half_width as f64).unwrap_or(0.0));
        self.history.commit();
        let n = got.len();
        if n < clip.len() {
            self.toast(format!("{} {n} / {}", tr("Pasted (the rest is off the map):", "Вставлено (остальное за картой):"), clip.len()));
        }
        self.set_selection(got);
    }

    // ------------------------------------------------------------ numbers

    /// A number in the properties changes: one step for as long as it is dragged or typed.
    pub fn begin_panel_step(&mut self, label: &str) {
        if !(self.panel_step && self.history.is_open()) {
            self.history.begin(label);
            self.panel_step = true;
        }
    }

    /// The properties' step ends once no number is being dragged or typed (a step the view
    /// opened, such as a move, is left alone).
    pub fn end_panel_step_if_idle(&mut self, ctx: &egui::Context) {
        if self.panel_step && self.drag == Drag::None && !ctx.egui_is_using_pointer() && !ctx.egui_wants_keyboard_input() {
            self.panel_step = false;
            // (the end that was turned may now be a later piece of the bend: show that one)
            if let Some(d) = self.heading_drag.take() {
                if d.end_id != d.id {
                    self.select(Some(Sel::Spline(d.key, d.end_id)));
                }
            }
            self.heading_shown = None;
            self.history.commit();
        }
    }
}
