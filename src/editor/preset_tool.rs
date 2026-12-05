//! A preset from the toolbox being put down: its ghost follows the cursor on the ground,
//! R / Shift+R or Ctrl+wheel turn it, a free end of its splines is caught by a road end it
//! comes near (Shift: put it freely), a click puts it down in one step and links its free
//! ends to the road ends they meet. Esc or a right click ends it.

use super::*;
use crate::presets::{self, place};

/// The preset being put down.
pub struct Placing {
    /// The preset's id in the toolbox.
    pub id: String,
    pub meta: presets::Meta,
    /// What it holds, laid round (0, 0).
    pub tile: omsi_map::Tile,
    /// How far it is turned (degrees, clockwise).
    pub turn: f64,
    /// The files it uses that this install does not have.
    pub missing: Vec<String>,
    /// Put down without what uses those files (else they go in all the same, as markers).
    pub leave_out_missing: bool,
    /// Put down once (it was dragged out of the toolbox), not as often as clicked.
    pub once: bool,
    ends: Vec<place::End>,
    radius: f64,
}

impl Placing {
    pub fn new(id: &str, meta: presets::Meta, tile: omsi_map::Tile, missing: Vec<String>) -> Placing {
        let ends = place::free_ends(&tile);
        let radius = place::radius(&tile);
        Placing { id: id.to_string(), meta, tile, turn: 0.0, missing, leave_out_missing: false, once: false, ends, radius }
    }

    /// What is put down: without what this install lacks, when that was asked for.
    pub fn content(&self) -> omsi_map::Tile {
        let mut t = self.tile.clone();
        if self.leave_out_missing && !self.missing.is_empty() {
            let gone = |f: &str| self.missing.iter().any(|m| m.eq_ignore_ascii_case(f));
            t.objects.retain(|o| !gone(&o.file));
            t.attach_objects.retain(|o| !gone(&o.file));
            t.spline_attachments.retain(|a| !gone(&a.file));
            // (a spline stays in the list, marked gone: its rows name it by its place there)
            for s in t.splines.iter_mut().filter(|s| gone(&s.file)) {
                s.deleted = true;
            }
            place::own_links_only(&mut t);
        }
        t
    }
}

impl Editor {
    /// Start putting a preset down (what the current tool was doing is let go).
    pub fn start_placing(&mut self, p: Placing) {
        self.set_tool(Tool::Select);
        self.cancel();
        let name = p.meta.name.clone();
        let missing = p.missing.len();
        self.placing = Some(p);
        if missing > 0 {
            self.toast(format!("«{name}»: {} {missing}", tr("files missing on this install:", "файлов нет в этой установке:")));
        } else {
            self.toast(format!("«{name}»: {}", tr("click to put it down; R or Ctrl+wheel turns it, Shift puts it freely, Esc ends", "кликните, чтобы поставить; R или Ctrl+колесо поворачивает, Shift ставит свободно, Esc завершает")));
        }
    }

    /// The preset being put down, if one is.
    pub fn placing(&self) -> Option<&Placing> {
        self.placing.as_ref()
    }

    /// Where the preset would go now: at the cursor (on the grid when it snaps), or caught by
    /// a road end one of its free ends comes near.
    pub(super) fn preset_pose(&self) -> Option<place::Pose> {
        let p = self.placing.as_ref()?;
        let doc = self.doc.as_ref()?;
        let c = self.cursor?;
        let at = if self.snap_grid { self.snap_point(c.truncate()) } else { c.truncate() };
        let turn = p.turn;
        // (a piece left out for its missing file catches nothing)
        let gone = |e: &&place::End| p.leave_out_missing && p.tile.splines.get(e.index).is_some_and(|s| p.missing.iter().any(|m| m.eq_ignore_ascii_case(&s.file)));
        let ends: Vec<place::End> = p.ends.iter().filter(|e| !gone(e)).cloned().collect();
        if !self.shift_held && !ends.is_empty() {
            let catches: Vec<(DVec3, f64)> = place::map_free_ends(doc, at, p.radius + place::REACH, &Default::default()).into_iter().map(|e| (e.0, e.1)).collect();
            if let Some(pose) = place::catch(&ends, at, turn, &catches) {
                return Some(pose);
            }
        }
        Some(place::Pose { at: DVec3::new(at.x, at.y, doc.ground(at)), turn, caught: None })
    }

    /// The preset's ghost where it would go.
    pub(super) fn preset_extras(&self, x: &mut FrameExtras, cam: &crate::camera::Camera, assets: &mut Assets) {
        let (Some(p), Some(doc), Some(pose)) = (self.placing.as_ref(), self.doc.as_ref(), self.preset_pose()) else { return };
        let t = place::turned(&p.content(), pose.turn);
        let tint = if place::lands(doc, &t, pose.at.truncate()) { [0.35, 0.85, 0.45, 0.4] } else { [1.0, 0.3, 0.3, 0.5] };
        // (a big preset shows its first few hundred things: the ghost is made every frame)
        for o in t.objects.iter().take(400) {
            let at = pose.at.truncate() + DVec2::new(o.pos[0], o.pos[1]);
            let abs = assets.object(&o.file).map(|m| m.abs_height).unwrap_or(false);
            let z = if abs { pose.at.z + o.pos[2] } else { doc.ground(at) + o.pos[2] };
            x.ghosts.push(Ghost { rel: o.file.clone(), world: DVec3::new(at.x, at.y, z), rot: o.rot, tint });
        }
        for s in t.splines.iter().filter(|s| !s.deleted).take(150) {
            let mut g = s.clone();
            g.pos = [pose.at.x + s.pos[0], pose.at.y + s.pos[1], pose.at.z + s.pos[2] + 0.03];
            x.ghost_splines.push((s.file.clone(), g, [tint[0], tint[1], tint[2], 0.3]));
        }
        if let Some(q) = pose.caught {
            disc(&mut x.overlay, cam, q, 0.8, GREEN);
        }
    }

    /// The preset dragged out of the toolbox let go over the view: put down where its ghost is.
    pub fn drop_preset(&mut self, lib: &Library) {
        self.place_preset(lib);
        self.placing = None;
    }

    /// Put the preset down where its ghost is, in one step; what was put down is selected.
    pub(super) fn place_preset(&mut self, lib: &Library) {
        let (Some(p), Some(pose)) = (self.placing.as_ref(), self.preset_pose()) else { return };
        let name = p.meta.name.clone();
        let once = p.once;
        let t = place::turned(&p.content(), pose.turn);
        let clip = presets::clip_of(&t, &p.meta, |f| lib.find(f).map(|a| a.abs_height).unwrap_or(false));
        let Some(doc) = self.doc.as_mut() else { return };
        let tiles = crate::clipboard::tiles_touched(doc, &clip, pose.at.truncate());
        if tiles.is_empty() || clip.is_empty() {
            self.error(tr("There is no tile here: add one with the Tiles tool", "Здесь нет тайла: добавьте его инструментом «Тайлы»"));
            return;
        }
        self.history.begin(&format!("{} «{name}»", tr("Place preset", "Установка пресета")));
        for k in tiles {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        let got = crate::clipboard::paste(doc, &clip, pose.at);
        let roads: Vec<(TileKey, i64)> = got.iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((*k, *id)) } else { None }).collect();
        let joints = place::link_free_ends(doc, &mut self.history, &roads);
        // the ground comes to the roads put down (the catalogue knows their widths)
        self.ground_to(&roads, &|f| lib.find(f).filter(|a| matches!(a.category, crate::library::Category::Roads | crate::library::Category::Tracks)).map(|a| a.half_width as f64).unwrap_or(0.0));
        self.history.commit();
        let n = got.len();
        let mut msg = format!("«{name}»: {} {n}", tr("put down:", "поставлено:"));
        if n < clip.len() {
            msg += &format!(" / {} ({})", clip.len(), tr("the rest is off the map", "остальное за картой"));
        }
        if joints > 0 {
            msg += &format!(", {} {joints}", tr("joined to roads:", "присоединено к дорогам:"));
        }
        self.toast(msg);
        self.set_selection(got);
        if once {
            self.placing = None;
        }
    }
}
