//! Tiles: adding and taking them away.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- tiles

    pub(super) fn tile_click(&mut self, shift: bool) {
        let Some(k) = self.hover_tile else { return };
        let Some(doc) = self.doc.as_mut() else { return };
        if doc.tiles.contains_key(&k) {
            self.picked_tile = Some(k);
            if shift {
                if let Some(i) = self.tile_marks.iter().position(|t| *t == k) {
                    self.tile_marks.remove(i);
                } else {
                    self.tile_marks.push(k);
                }
            } else {
                self.tile_marks.clear();
                self.tile_marks.push(k);
            }
            let n = self.tile_marks.len();
            self.toast(format!("{} {n}. {}", tr("Tiles chosen:", "Тайлов выбрано:"), tr("Shift+click adds another. Right-click removes a tile from the map.", "Shift+клик добавляет ещё. Правый клик удаляет тайл с карты.")));
            return;
        }
        let near = doc.tiles.is_empty() || [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| doc.tiles.contains_key(&(k.0 + dx, k.1 + dy)));
        if !near {
            self.error(tr("New tiles go next to the map", "Новые тайлы добавляются рядом с картой"));
            return;
        }
        self.history.begin(tr("Add tile", "Добавление тайла"));
        self.history.touch_tile(doc, k);
        self.history.touch_global(doc);
        doc.add_tile(k);
        self.history.commit();
        self.picked_tile = Some(k);
    }

    /// A tile's water: on at a height (all four corners), or off. Kept open as one step
    /// while the number is dragged.
    pub fn set_water(&mut self, k: TileKey, level: Option<f32>) {
        self.begin_panel_step(tr("Water", "Вода"));
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.touch_tile(doc, k);
        if let Some(t) = doc.tiles.get_mut(&k) {
            t.water = level.map(|h| [h; 4]);
            t.touch_content();
        }
    }

    /// A ground layer's paint detail (its masks `2^p` texels a side), every tile's mask of it
    /// made again at that size; one undo step.
    pub fn set_paint_detail(&mut self, layer: usize, p: f32) {
        let Some(doc) = self.doc.as_mut() else { return };
        if layer == 0 || layer >= doc.global.ground_textures.len() {
            return;
        }
        let from = crate::doc::mask_size(&doc.global.ground_textures[layer]);
        self.history.begin(tr("Paint detail", "Детальность покраски"));
        self.history.touch_global(doc);
        doc.global.ground_textures[layer].params[0] = p;
        let to = crate::doc::mask_size(&doc.global.ground_textures[layer]);
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            if doc.tiles[&k].masks.get(layer).map(|m| m.is_some()).unwrap_or(false) {
                self.history.touch_tile(doc, k);
                let t = doc.tiles.get_mut(&k).unwrap();
                if let Some(m) = t.masks[layer].as_mut() {
                    *m = crate::doc::resample_mask(m, from, to);
                }
                t.touch_masks();
            }
        }
        doc.global_dirty = true;
        doc.global_rev = crate::doc::next_rev();
        self.history.commit();
    }

    /// A painted ground layer moved one place on (`over`: after the next, drawn over it) or
    /// back, its painting on every tile going with it; the base ground stays first. One undo
    /// step.
    pub fn move_ground_layer(&mut self, layer: usize, over: bool) {
        let Some(doc) = self.doc.as_mut() else { return };
        let other = if over { layer + 1 } else { layer.wrapping_sub(1) };
        let n = doc.global.ground_textures.len();
        if layer == 0 || other == 0 || layer >= n || other >= n {
            return;
        }
        self.history.begin(tr("Ground layer order", "Порядок слоёв земли"));
        self.history.touch_global(doc);
        doc.global.ground_textures.swap(layer, other);
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            // (every tile is written again: its mask files are named by the layers' places)
            self.history.touch_tile(doc, k);
            let t = doc.tiles.get_mut(&k).unwrap();
            t.masks.resize(n, None);
            t.masks.swap(layer, other);
            t.touch_masks();
        }
        doc.global_dirty = true;
        doc.global_rev = crate::doc::next_rev();
        self.history.commit();
        self.paint_layer = other;
    }

    /// A ground layer's texture, or its detail texture (the fine grain over it, seen close
    /// up), changed; its painting stays. One undo step.
    pub fn set_ground_texture(&mut self, layer: usize, detail: bool, rel: &str) {
        let Some(doc) = self.doc.as_mut() else { return };
        if layer >= doc.global.ground_textures.len() {
            return;
        }
        self.history.begin(if detail { tr("Detail texture", "Детальная текстура") } else { tr("Ground texture", "Текстура земли") });
        self.history.touch_global(doc);
        let g = &mut doc.global.ground_textures[layer];
        if detail {
            g.detail_texture = rel.to_string();
        } else {
            g.texture = rel.to_string();
        }
        doc.global_dirty = true;
        doc.global_rev = crate::doc::next_rev();
        self.history.commit();
    }

    /// Whether the game lights a tile's ground from the lamps on and round it at night
    /// (`[variable_terrainlightmap]`: it bakes the tile's light map when it loads it).
    pub fn set_tile_lamplight(&mut self, k: TileKey, on: bool) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Lamp light on the ground", "Свет фонарей на земле"));
        self.history.touch_tile(doc, k);
        if let Some(t) = doc.tiles.get_mut(&k) {
            t.tile.variable_terrain_lightmap = on;
            t.touch_content();
        }
        self.history.commit();
    }

    /// A ring of new tiles round the whole map (corners too), in one step. How many.
    pub fn grow_map(&mut self) -> usize {
        let Some(doc) = self.doc.as_mut() else { return 0 };
        let mut new: Vec<TileKey> = Vec::new();
        for k in doc.tiles.keys() {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let n = (k.0 + dx, k.1 + dy);
                    if !doc.tiles.contains_key(&n) && !new.contains(&n) {
                        new.push(n);
                    }
                }
            }
        }
        new.sort();
        self.history.begin(tr("Add tiles", "Добавление тайлов"));
        self.history.touch_global(doc);
        // (side neighbours first: a corner tile takes its edges' heights from them)
        new.sort_by_key(|k| std::cmp::Reverse([(-1, 0), (1, 0), (0, -1), (0, 1)].iter().filter(|(dx, dy)| doc.tiles.contains_key(&(k.0 + dx, k.1 + dy))).count()));
        for k in &new {
            self.history.touch_tile(doc, *k);
            doc.add_tile(*k);
        }
        self.history.commit();
        new.len()
    }

    pub(super) fn remove_tile(&mut self, k: TileKey) {
        let Some(doc) = self.doc.as_mut() else { return };
        if !doc.tiles.contains_key(&k) {
            return;
        }
        if doc.tiles.len() == 1 {
            self.error(tr("A map needs at least one tile", "На карте должен остаться хотя бы один тайл"));
            return;
        }
        self.history.begin(tr("Remove tile", "Удаление тайла"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for t in keys {
            self.history.touch_tile(doc, t);
        }
        self.history.touch_global(doc);
        doc.remove_tile(k);
        self.tile_marks.retain(|t| *t != k);
        if self.picked_tile == Some(k) {
            self.picked_tile = None;
        }
        self.history.commit();
        if self.selection().iter().any(|s| matches!(s, Sel::Object(t, _) | Sel::Spline(t, _) | Sel::Attached(t, _) if *t == k)) {
            self.select(None);
        }
    }
}
