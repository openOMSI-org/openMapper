//! What the view's right-click menu ([`crate::ctx_menu`]) does that no panel did before:
//! things hidden or locked for the session, a road straightened, the ground levelled round a
//! point, a tile added where the click was, an object put where the click was.

use super::*;

/// Things left out of the view (hidden) or out of reach of clicks and boxes (locked) until the
/// map is closed. Nothing of it is written into the map.
#[derive(Debug, Clone, Default)]
pub struct ViewMarks {
    pub hidden: std::collections::HashSet<Sel>,
    pub locked: std::collections::HashSet<Sel>,
}

impl ViewMarks {
    /// A click or a box in the view passes it by.
    pub fn skips(&self, s: Sel) -> bool {
        self.hidden.contains(&s) || self.locked.contains(&s)
    }

    pub fn clear(&mut self) {
        self.hidden.clear();
        self.locked.clear();
    }
}

/// A map axis a selection is lined up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    East,
    North,
}

/// How far round the levelled circle the ground blends back into what it was (m).
pub const LEVEL_BLEND: f64 = 6.0;

impl Editor {
    /// The selected objects drawn no more and passed by by clicks, until shown again or the
    /// map is closed. Roads stay (only objects can be left out of the view). How many.
    pub fn hide_selected(&mut self) -> usize {
        let v: Vec<Sel> = self.selection().into_iter().filter(|s| !matches!(s, Sel::Spline(..))).collect();
        let n = v.len();
        self.view_marks.hidden.extend(v);
        if n > 0 {
            self.select(None);
        }
        n
    }

    /// The selection out of reach of clicks and boxes: it can no more be picked or moved by
    /// mistake. How many.
    pub fn lock_selected(&mut self) -> usize {
        let v = self.selection();
        let n = v.len();
        self.view_marks.locked.extend(v);
        if n > 0 {
            self.select(None);
        }
        n
    }

    /// Everything hidden shown again (and selected, to be seen). How many.
    pub fn show_hidden(&mut self) -> usize {
        let v: Vec<Sel> = std::mem::take(&mut self.view_marks.hidden).into_iter().filter(|s| self.thing_exists(*s)).collect();
        let n = v.len();
        self.set_selection(v);
        n
    }

    /// Everything locked within reach again (and selected). How many.
    pub fn unlock_all(&mut self) -> usize {
        let v: Vec<Sel> = std::mem::take(&mut self.view_marks.locked).into_iter().filter(|s| self.thing_exists(*s)).collect();
        let n = v.len();
        self.set_selection(v);
        n
    }

    fn thing_exists(&self, s: Sel) -> bool {
        let Some(doc) = self.doc.as_ref() else { return false };
        match s {
            Sel::Object(k, id) => selection::any_object(doc, k, id).is_some(),
            Sel::Spline(k, id) => doc.spline(k, id).is_some(),
            Sel::Attached(k, id) => doc.attachment(k, id).is_some(),
        }
    }

    /// Every thing of `s`'s type on `s`'s tile selected. How many.
    pub fn select_alike_on_tile(&mut self, s: Sel) -> usize {
        let (Sel::Object(k, _) | Sel::Spline(k, _) | Sel::Attached(k, _)) = s;
        self.select_alike(s);
        let v: Vec<Sel> = self.selection().into_iter().filter(|x| matches!(x, Sel::Object(t, _) | Sel::Spline(t, _) | Sel::Attached(t, _) if *t == k)).collect();
        let n = v.len();
        self.set_selection(v);
        n
    }

    /// The piece before this one, if it runs on into this one: joined with it as
    /// [`join_with_next`](Self::join_with_next) joins a piece with the next.
    pub fn joinable_previous(&self, k: TileKey, id: i64) -> Option<(TileKey, i64)> {
        let doc = self.doc.as_ref()?;
        let s = doc.spline(k, id)?;
        let (pk, p) = doc.find_spline(s.prev_id).filter(|_| s.prev_id != 0)?;
        (p.next_id == id).then_some((pk, p.id))
    }

    /// The road a straight line between its two ends: it keeps its ends, heights and type;
    /// a joined neighbour keeps its own shape (a bend may be left at the joint).
    pub fn straighten(&mut self, k: TileKey, id: i64) -> Result<(), &'static str> {
        let doc = self.doc.as_ref().ok_or("")?;
        let s = doc.spline(k, id).ok_or("")?;
        if s.radius == 0.0 {
            return Err(tr("It is straight already", "Он уже прямой"));
        }
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        let (a, b) = (c.point_at(0.0), c.end_point());
        let seg = roads::straight(a.truncate(), b.truncate()).ok_or(tr("Its ends are too close together", "Его концы слишком близко"))?;
        let plan = reshape::Plan { pieces: vec![reshape::Piece { key: k, id, segs: vec![seg], z0: a.z, z1: b.z, g0: None, g1: None }] };
        self.history.begin(tr("Straighten", "Выпрямить"));
        self.apply_plan(&plan);
        self.finish_step();
        Ok(())
    }

    /// The ground within `r` of `p` made level at its height there, blending back to what it
    /// was over [`LEVEL_BLEND`] metres. One step. How many ground points moved.
    pub fn level_round(&mut self, p: DVec2, r: f64) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let z = doc.ground(p);
        self.history.begin(tr("Level the ground here", "Выровнять землю здесь"));
        self.touch_around(&[p], r + LEVEL_BLEND);
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
        let n = (TERRAIN_SAMPLES - 1) as i64;
        let reach = r + LEVEL_BLEND;
        // (the tiles were touched above: the samples are written past the history)
        let mut dummy = History::default();
        let mut moved = 0;
        for gy in ((p.y - reach) / cell).floor() as i64..=((p.y + reach) / cell).ceil() as i64 {
            for gx in ((p.x - reach) / cell).floor() as i64..=((p.x + reach) / cell).ceil() as i64 {
                let q = DVec2::new(gx as f64 * cell, gy as f64 * cell);
                let d = (q - p).length();
                if d > reach {
                    continue;
                }
                let Some(old) = world_sample(doc, gx, gy, n) else { continue };
                let w = if d <= r { 1.0 } else { 1.0 - ((d - r) / LEVEL_BLEND).clamp(0.0, 1.0) };
                let w = w * w * (3.0 - 2.0 * w);
                let h = old as f64 + (z - old as f64) * w;
                if (h - old as f64).abs() > 1e-4 {
                    set_world_sample(doc, &mut dummy, gx, gy, n, h as f32);
                    moved += 1;
                }
            }
        }
        self.history.commit();
        moved
    }

    /// Whether a tile could be added where `p` is: none there yet, and one beside it.
    pub fn tile_addable(&self, p: DVec2) -> Result<TileKey, &'static str> {
        let doc = self.doc.as_ref().ok_or("")?;
        let k = tile_of(p);
        if doc.tiles.contains_key(&k) {
            return Err(tr("There is a tile here already", "Здесь уже есть тайл"));
        }
        let near = doc.tiles.is_empty() || [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| doc.tiles.contains_key(&(k.0 + dx, k.1 + dy)));
        if !near {
            return Err(tr("New tiles go next to the map", "Новые тайлы добавляются рядом с картой"));
        }
        Ok(k)
    }

    /// A tile added where `p` is (as a click of the Tiles tool beside the map does).
    pub fn add_tile_at(&mut self, p: DVec2) -> Result<TileKey, &'static str> {
        let k = self.tile_addable(p)?;
        let doc = self.doc.as_mut().ok_or("")?;
        self.history.begin(tr("Add tile", "Добавление тайла"));
        self.history.touch_tile(doc, k);
        self.history.touch_global(doc);
        doc.add_tile(k);
        self.history.commit();
        self.picked_tile = Some(k);
        Ok(k)
    }

    /// Tile `k` taken off the map (as a right click of the Tiles tool does).
    pub fn remove_tile_key(&mut self, k: TileKey) {
        self.remove_tile(k);
    }

    /// Tile `k` picked as the Tiles tool picks one (its water and imagery on the right, the
    /// one exported).
    pub fn pick_tile(&mut self, k: TileKey) {
        self.picked_tile = Some(k);
        self.tile_marks = vec![k];
    }

    /// The object `rel` put at `p`, turned as the last one placed, and selected.
    pub fn place_at(&mut self, lib: &Library, rel: &str, p: DVec3) -> Option<Sel> {
        let z = self.doc.as_ref().map(|d| d.ground(p.truncate())).unwrap_or(p.z);
        self.object_type = Some(rel.to_string());
        self.ghost_pos = Some((DVec3::new(p.x, p.y, z), self.place_heading));
        let s = self.place_object(lib, false);
        self.ghost_pos = None;
        if let Some(s) = s {
            self.select(Some(s));
        }
        s
    }

    /// A bus bay laid on the road at `p`, on the side `p` is on, with the Roads tool's bay
    /// settings (as a click of the bay tool there).
    pub fn bay_at(&mut self, assets: &mut Assets, lib: &Library, p: DVec3) {
        self.cursor = Some(p);
        self.bay_click(assets, lib);
    }

    /// The selected objects turned to face north and stood upright. One step. How many.
    pub fn reset_rotation(&mut self) -> usize {
        let sels: Vec<Sel> = self.selection().into_iter().filter(|s| matches!(s, Sel::Object(..))).collect();
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let turned: Vec<(Sel, [f64; 3])> = sels.iter().filter_map(|s| if let Sel::Object(k, id) = *s { selection::any_object(doc, k, id).map(|o| (*s, o.rot)) } else { None }).filter(|(_, r)| r.iter().any(|a| a.abs() > 1e-9)).collect();
        if turned.is_empty() {
            return 0;
        }
        let mark = self.history.mark();
        if turned.iter().any(|(_, r)| r[1].abs() > 1e-9 || r[2].abs() > 1e-9) {
            self.lean_objects(false);
        }
        // (each turned round its own place: a junction's roads turn with it)
        for (s, r) in &turned {
            if r[0].abs() > 1e-9 {
                self.set_selection(vec![*s]);
                let h = self.selection().first().and_then(|s| self.doc.as_ref().and_then(|d| selection::origin_of(d, *s))).map(|o| o.heading).unwrap_or(r[0]);
                let snap = std::mem::replace(&mut self.snap_angle, false);
                self.rotate(-h);
                self.snap_angle = snap;
            }
        }
        self.history.merge_since(mark, tr("Reset rotation", "Сбросить поворот"));
        let n = turned.len();
        let back: Vec<Sel> = sels.iter().filter(|s| self.thing_exists(**s)).copied().collect();
        self.set_selection(back);
        n
    }

    /// The selected objects that are scaled copies (`name~sX_Y_Z.sco`) back to the object
    /// they were made from. One step. How many.
    pub fn reset_scale(&mut self) -> usize {
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let mut n = 0;
        self.history.begin(tr("Reset scale", "Сбросить масштаб"));
        for s in self.selected.into_iter().chain(self.also.iter().copied()) {
            let Sel::Object(k, id) = s else { continue };
            let Some(file) = selection::any_object(doc, k, id).map(|o| o.file.clone()) else { continue };
            let (base, f) = crate::scaled::base_of(&file);
            if (f - DVec3::ONE).abs().max_element() < 1e-6 {
                continue;
            }
            self.history.touch_tile(doc, k);
            if let Some(o) = selection::any_object_mut(doc, k, id) {
                o.file = base;
                n += 1;
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
        self.history.commit();
        n
    }

    /// The selection moved onto one line across the map: each takes the east (or north) of
    /// the one shown in the properties. One step. How many moved.
    pub fn align_selection(&mut self, axis: Axis) -> usize {
        let sels = self.selection();
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let Some(first) = sels.first().and_then(|s| selection::origin_of(doc, *s)) else { return 0 };
        let from: Vec<Origin> = sels.iter().skip(1).filter_map(|s| selection::origin_of(doc, *s)).collect();
        let label = match axis {
            Axis::East => tr("Same east", "Одинаковый восток"),
            Axis::North => tr("Same north", "Одинаковый север"),
        };
        self.history.begin(label);
        let mut now = vec![first.sel];
        let mut moved = 0;
        for o in from {
            let delta = match axis {
                Axis::East => DVec2::new(first.pos.x - o.pos.x, 0.0),
                Axis::North => DVec2::new(0.0, first.pos.y - o.pos.y),
            };
            if delta.length() < 1e-6 {
                now.push(o.sel);
                continue;
            }
            let arms = self.arms_for(&[o.sel]);
            let Some(doc) = self.doc.as_mut() else { break };
            now.extend(selection::transform(doc, &mut self.history, &[o], DVec2::ZERO, 0.0, delta));
            self.carry(&arms, DVec2::ZERO, 0.0, delta, 0.0);
            moved += 1;
        }
        self.set_selection(now);
        self.finish_step();
        moved
    }

    /// The selected free objects put onto the road nearest each, as rows of one
    /// (`[splineAttachement]`): they follow the road from then on. How many.
    pub fn attach_selected_to_road(&mut self, lib: &Library) -> Result<usize, &'static str> {
        let free = self.free_selected();
        if free.is_empty() {
            return Err(tr("Only a free object can go onto a road", "На дорогу можно поставить только свободный объект"));
        }
        let n = free.len();
        self.attach_objects_onto(lib, &free, None)?;
        Ok(n)
    }
}
