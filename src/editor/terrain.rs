//! Terrain and ground painting.

use super::*;

impl Editor {
    // ---------------------------------------------------------------- terrain and paint

    /// The spline under `p`, within `within` metres of its line.
    pub(super) fn spline_under(&self, p: DVec2, within: f64) -> Option<(TileKey, i64)> {
        let doc = self.doc.as_ref()?;
        let mut best: Option<(f64, TileKey, i64)> = None;
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted && s.length > 1e-3) {
                let Some((along, _)) = selection::on_spline(s, org, p) else { continue };
                let c = omsi_geometry::SplineCurve::from_map(s, org);
                let d = (c.point_at(along).truncate() - p).length();
                if d <= within && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, *k, s.id));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// A spline and the pieces joined on from either end, so one click covers the whole road.
    pub(super) fn spline_chain(doc: &Document, k: TileKey, id: i64) -> Vec<(TileKey, i64)> {
        let mut out = vec![(k, id)];
        let walk = |forward: bool, out: &mut Vec<(TileKey, i64)>| {
            let mut cur = (k, id);
            for _ in 0..500 {
                let Some(s) = doc.spline(cur.0, cur.1) else { break };
                let n = if forward { s.next_id } else { s.prev_id };
                if n == 0 { break; }
                let Some((nk, _)) = doc.find_spline(n) else { break };
                if out.iter().any(|x| *x == (nk, n)) { break; }
                if forward { out.push((nk, n)); } else { out.insert(0, (nk, n)); }
                cur = (nk, n);
            }
        };
        walk(false, &mut out);
        walk(true, &mut out);
        out
    }

    /// A click in Along a spline: the spline under the cursor, with the pieces joined to it.
    pub(super) fn align_spline_click(&mut self) {
        let Some(c) = self.cursor else { return };
        let within = (self.brush_radius as f64).max(8.0);
        let Some((k, id)) = self.spline_under(c.truncate(), within) else {
            self.toast(tr("No spline under the cursor", "Под курсором нет сплайна"));
            return;
        };
        let which = self.doc.as_ref().map(|d| Self::spline_chain(d, k, id)).unwrap_or_default();
        self.align_ground_to(&which);
    }

    /// Bring the ground to these splines, flat under each for the brush's radius either side,
    /// blending back to the old ground beside that. One undo step. Tells how many were done.
    pub fn align_ground_to(&mut self, which: &[(TileKey, i64)]) -> usize {
        let half = self.brush_radius as f64;
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let curves: Vec<omsi_geometry::SplineCurve> = which.iter().filter_map(|(k, id)| {
            let s = doc.spline(*k, *id).filter(|s| !s.deleted && s.length > 1e-3)?;
            Some(omsi_geometry::SplineCurve::from_map(s, tile_origin(*k)))
        }).collect();
        if curves.is_empty() || half <= 0.0 {
            return 0;
        }
        self.history.begin(tr("Align ground to splines", "Земля по сплайнам"));
        let pts: Vec<DVec2> = curves.iter().flat_map(|c| {
            let n = (c.length / 4.0).ceil().max(1.0) as usize;
            (0..=n).map(move |i| c.point_at(c.length * i as f64 / n as f64).truncate())
        }).collect();
        self.touch_around(&pts, half + 12.0);
        let Some(doc) = self.doc.as_mut() else { return 0 };
        conform_ground(doc, &curves, half);
        self.history.commit();
        self.toast(tr("The ground follows the spline", "Земля повторяет сплайн"));
        curves.len()
    }

    pub(crate) fn brush_terrain(&mut self, assets: &mut Assets, c: DVec2, dt: f64) {
        let r = self.brush_radius as f64;
        let mode = self.terrain_mode;
        let cover = if mode == TerrainMode::ToSurface { self.surface_cover(assets, c, r) } else { crate::ed_surface::SurfaceCover::default() };
        let Some(doc) = self.doc.as_mut() else { return };
        // the roads near the brush: the ground is not raised up through them (the surface
        // brush fits the ground under them on purpose)
        let cap_roads = self.keep_ground_under_roads && matches!(mode, TerrainMode::Raise | TerrainMode::Smooth | TerrainMode::Flatten | TerrainMode::Roughen);
        let roads = if cap_roads { road_points_near(doc, assets, c, r + 15.0) } else { Vec::new() };
        let strength = self.brush_strength as f64;
        let flat = self.flatten_to.unwrap_or(0.0) as f64;
        let surface_offset = self.surface_offset as f64;
        let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
        let n = (TERRAIN_SAMPLES - 1) as i64;
        let (gx0, gx1) = (((c.x - r) / cell).floor() as i64, ((c.x + r) / cell).ceil() as i64);
        let (gy0, gy1) = (((c.y - r) / cell).floor() as i64, ((c.y + r) / cell).ceil() as i64);
        // read first (smoothing needs the neighbours as they were)
        let mut changes: Vec<(i64, i64, f32)> = Vec::new();
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                let p = DVec2::new(gx as f64 * cell, gy as f64 * cell);
                let d = (p - c).length();
                if d > r {
                    continue;
                }
                let w = {
                    let x = 1.0 - (d / r) * (d / r);
                    x * x
                };
                let Some(h) = world_sample(doc, gx, gy, n) else { continue };
                let h = h as f64;
                let nh = match mode {
                    TerrainMode::Raise => h + strength * 12.0 * dt * w,
                    TerrainMode::Lower => h - strength * 12.0 * dt * w,
                    TerrainMode::Smooth => {
                        let mut s = 0.0;
                        let mut k = 0.0;
                        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                            if let Some(v) = world_sample(doc, gx + dx, gy + dy, n) {
                                s += v as f64;
                                k += 1.0;
                            }
                        }
                        if k > 0.0 { h + (s / k - h) * (strength * 6.0 * dt * w).min(1.0) } else { h }
                    }
                    TerrainMode::Flatten => h + (flat - h) * (strength * 8.0 * dt * w).min(1.0),
                    // (towards a fixed pattern of rolls, the same wherever the brush goes, so
                    // holding it longer shapes them more and does not make noise of noise)
                    TerrainMode::Roughen => h + rolls(p) * strength * 3.0 * dt * w,
                    // (clicked from end to end, not brushed)
                    TerrainMode::Ramp | TerrainMode::AlongSpline => h,
                    TerrainMode::ToSurface => crate::ed_surface::lowest_surface(&cover, p, h, surface_offset).map(|z| z - 0.12 + surface_offset).unwrap_or(h),
                    // (dug towards the bed, never filled; the banks ease out with the brush's rim)
                    TerrainMode::Water => {
                        let bed = self.water_level.unwrap_or(0.0) as f64 - self.water_depth as f64;
                        if h > bed { h + (bed - h) * (strength * 8.0 * dt * w).min(1.0) } else { h }
                    }
                };
                changes.push((gx, gy, nh as f32));
            }
        }
        for (gx, gy, h) in changes {
            let old = world_sample(doc, gx, gy, n).unwrap_or(h);
            let p = DVec2::new(gx as f64 * cell, gy as f64 * cell);
            let h = if !cap_roads {
                h
            } else {
                match ground_cap(&roads, p, cell) {
                    // (never above the road; ground that already was stays as it is)
                    Some(cap) => (h as f64).min(cap.max(old as f64)) as f32,
                    None => h,
                }
            };
            if (h - old).abs() > 1e-5 {
                set_world_sample(doc, &mut self.history, gx, gy, n, h);
            }
        }
        if mode == TerrainMode::Water {
            if let Some(level) = self.water_level {
                // (the tiles under the brush that have no water get it, at the lake's level)
                let mut keys = std::collections::BTreeSet::new();
                for p in [c, c + DVec2::new(r, 0.0), c - DVec2::new(r, 0.0), c + DVec2::new(0.0, r), c - DVec2::new(0.0, r)] {
                    keys.insert(tile_of(p));
                }
                for k in keys {
                    if doc.tiles.get(&k).map(|t| t.water.is_none()).unwrap_or(false) {
                        self.history.touch_tile(doc, k);
                        if let Some(t) = doc.tiles.get_mut(&k) {
                            t.water = Some([level; 4]);
                            t.touch_content();
                        }
                    }
                }
            }
        }
    }

    /// The lake or river clicked out (`water_pts`) dug into the ground: a bed `water_depth` under the water's
    /// level with banks that ease out over `water_bank` metres, and water laid on the tiles it
    /// dug into. The level is a little under the lowest point clicked (or the water the tile has).
    /// One undo step.
    pub fn make_water(&mut self) -> bool {
        let pts = std::mem::take(&mut self.water_pts);
        let lake = self.water_shape == WaterShape::Lake;
        if pts.len() < if lake { 3 } else { 2 } {
            return false;
        }
        let (depth, bank, half) = (self.water_depth as f64, (self.water_bank as f64).max(1.0), self.river_width as f64 / 2.0);
        let Some(doc) = self.doc.as_mut() else { return false };
        let poly: Vec<DVec2> = pts.iter().map(|p| p.truncate()).collect();
        let existing = doc.tiles.get(&tile_of(poly[0])).and_then(|t| t.water).map(|w| w.iter().sum::<f32>() / 4.0);
        let level = existing.map(|l| l as f64).unwrap_or_else(|| pts.iter().map(|p| p.z).fold(f64::MAX, f64::min) - 0.3);
        let edges = if lake { poly.len() } else { poly.len() - 1 };
        let dist = |p: DVec2| -> f64 {
            (0..edges)
                .map(|i| {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    let ab = b - a;
                    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                    (p - (a + ab * t)).length()
                })
                .fold(f64::MAX, f64::min)
        };
        // (negative inside the water)
        let signed = |p: DVec2| -> f64 {
            if !lake {
                return dist(p) - half;
            }
            let mut inside = false;
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                    inside = !inside;
                }
            }
            if inside { -dist(p) } else { dist(p) }
        };
        let ease = |x: f64| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let edge = if lake { bank } else { bank.min(half.max(1.0)) };
        let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
        let n = (TERRAIN_SAMPLES - 1) as i64;
        let reach = if lake { 0.0 } else { half } + bank + cell;
        let lo = poly.iter().fold(DVec2::splat(f64::MAX), |a, p| a.min(*p)) - DVec2::splat(reach);
        let hi = poly.iter().fold(DVec2::splat(f64::MIN), |a, p| a.max(*p)) + DVec2::splat(reach);
        self.history.begin(if lake { tr("Lake", "Озеро") } else { tr("River", "Река") });
        let mut changes: Vec<(i64, i64, f32)> = Vec::new();
        let mut wet = std::collections::BTreeSet::new();
        for gy in (lo.y / cell).floor() as i64..=(hi.y / cell).ceil() as i64 {
            for gx in (lo.x / cell).floor() as i64..=(hi.x / cell).ceil() as i64 {
                let p = DVec2::new(gx as f64 * cell, gy as f64 * cell);
                let sd = signed(p);
                if sd > bank {
                    continue;
                }
                let Some(h) = world_sample(doc, gx, gy, n) else { continue };
                let h = h as f64;
                // (ground is only taken down: a bed under the water, a bank sloping to the shore)
                let target = if sd <= 0.0 {
                    wet.insert(tile_of(p));
                    level - depth * ease(-sd / edge)
                } else if h > level {
                    level + (h - level) * ease(sd / bank)
                } else {
                    h
                };
                if target < h {
                    changes.push((gx, gy, target as f32));
                }
            }
        }
        for (gx, gy, h) in changes {
            set_world_sample(doc, &mut self.history, gx, gy, n, h);
        }
        for k in wet {
            if doc.tiles.get(&k).map(|t| t.water.is_none()).unwrap_or(false) {
                self.history.touch_tile(doc, k);
                if let Some(t) = doc.tiles.get_mut(&k) {
                    t.water = Some([level as f32; 4]);
                    t.touch_content();
                }
            }
        }
        self.history.commit();
        self.toast(format!("{} {:.1} m", tr("Water level:", "Уровень воды:"), level));
        true
    }

    /// The ground from `a` to `b` made one even slope from the height at `a` to that at
    /// `b`, as wide as the brush (fully within 60 % of its radius, easing out to its rim);
    /// one undo step. Its gradient (%).
    pub fn ramp(&mut self, a: DVec3, b: DVec3) -> f64 {
        let Some(doc) = self.doc.as_mut() else { return 0.0 };
        let r = self.brush_radius as f64;
        let core = r * 0.6;
        let (a2, b2) = (a.truncate(), b.truncate());
        let len = (b2 - a2).length();
        let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
        let n = (TERRAIN_SAMPLES - 1) as i64;
        let (lo, hi) = (a2.min(b2) - DVec2::splat(r), a2.max(b2) + DVec2::splat(r));
        self.history.begin(tr("Ramp", "Пандус"));
        let mut changes: Vec<(i64, i64, f32)> = Vec::new();
        for gy in (lo.y / cell).floor() as i64..=(hi.y / cell).ceil() as i64 {
            for gx in (lo.x / cell).floor() as i64..=(hi.x / cell).ceil() as i64 {
                let p = DVec2::new(gx as f64 * cell, gy as f64 * cell);
                let t = if len > 1e-6 { ((p - a2).dot(b2 - a2) / (len * len)).clamp(0.0, 1.0) } else { 0.0 };
                let d = (p - (a2 + (b2 - a2) * t)).length();
                if d > r {
                    continue;
                }
                let Some(h) = world_sample(doc, gx, gy, n) else { continue };
                let target = a.z + (b.z - a.z) * t;
                let w = if d <= core {
                    1.0
                } else {
                    let x = 1.0 - (d - core) / (r - core);
                    x * x * (3.0 - 2.0 * x)
                };
                changes.push((gx, gy, (h as f64 + (target - h as f64) * w) as f32));
            }
        }
        for (gx, gy, h) in changes {
            set_world_sample(doc, &mut self.history, gx, gy, n, h);
        }
        self.history.commit();
        if len > 1e-6 { (b.z - a.z) / len * 100.0 } else { 0.0 }
    }

    /// The plant brush held over `c` for `dt` seconds.
    pub(super) fn brush_plants(&mut self, assets: &mut Assets, c: DVec2, dt: f64) {
        let mix: Vec<String> = if self.plant_mix.is_empty() { self.object_type.iter().cloned().collect() } else { self.plant_mix.clone() };
        let r = self.brush_radius as f64;
        let Some(doc) = self.doc.as_mut() else { return };
        if self.plant_erase {
            crate::plants::clear(doc, &mut self.history, assets, c, r, &mix);
            return;
        }
        if mix.is_empty() {
            self.toast(tr("Pick a tree in the catalogue (or add some to the mix) first", "Сначала выберите дерево в каталоге (или добавьте в смесь)"));
            return;
        }
        // (about as many tries a second as the circle holds plants: it fills in a moment)
        let room = std::f64::consts::PI * r * r / (self.plant_spacing * self.plant_spacing);
        let tries = (room * dt * 3.0).ceil().clamp(1.0, 200.0) as usize;
        crate::plants::sow(doc, &mut self.history, assets, c, r, self.plant_spacing, &mix, &mut self.plant_rng, tries);
    }

    pub(super) fn brush_paint(&mut self, c: DVec2, dt: f64) {
        let Some(doc) = self.doc.as_mut() else { return };
        doc.sync_mask_slots();
        let layers = doc.global.ground_textures.len();
        if layers < 2 && self.paint_layer > 0 {
            return;
        }
        let r = self.brush_radius as f64;
        let k = (self.brush_strength as f64 * 6.0 * dt).min(1.0);
        let layer = self.paint_layer.min(layers.saturating_sub(1));
        let erase = self.paint_erase;
        let ts = tile_size();
        let t0 = tile_of(c - DVec2::splat(r));
        let t1 = tile_of(c + DVec2::splat(r));
        for ty in t0.1..=t1.1 {
            for tx in t0.0..=t1.0 {
                let key = (tx, ty);
                if !doc.tiles.contains_key(&key) {
                    continue;
                }
                self.history.touch_tile(doc, key);
                let org = tile_origin(key);
                let sizes: Vec<usize> = doc.global.ground_textures.iter().map(crate::doc::mask_size).collect();
                let t = doc.tiles.get_mut(&key).unwrap();
                let mut touched = false;
                for li in 1..layers {
                    // the layer painted goes up; the ones above it go down so it shows
                    let up = li == layer && !erase;
                    let down = (li == layer && erase) || (li > layer && !erase);
                    if !up && !down {
                        continue;
                    }
                    let size = sizes[li];
                    let texel = ts / size as f64;
                    let (x0, x1) = ((((c.x - r - org.x) / texel).floor()).max(0.0) as usize, (((c.x + r - org.x) / texel).ceil()).min(size as f64) as usize);
                    let (y0w, y1w) = ((c.y - r - org.y) / texel, (c.y + r - org.y) / texel);
                    if x1 <= x0 {
                        continue;
                    }
                    let mask = t.masks[li].get_or_insert_with(|| vec![0u8; size * size]);
                    if mask.len() != size * size {
                        *mask = vec![0u8; size * size];
                    }
                    for yi in (y0w.floor().max(0.0) as usize)..(y1w.ceil().min(size as f64) as usize) {
                        for xi in x0..x1 {
                            let p = DVec2::new(org.x + (xi as f64 + 0.5) * texel, org.y + (yi as f64 + 0.5) * texel);
                            let d = (p - c).length();
                            if d > r {
                                continue;
                            }
                            let w = (1.0 - d / r).clamp(0.0, 1.0).powf(0.7) * k;
                            // (row 0 is the north edge)
                            let row = size - 1 - yi;
                            let a = &mut mask[row * size + xi];
                            let v = *a as f64;
                            let nv = if up { v + (255.0 - v) * w } else { v - v * w };
                            *a = nv.round().clamp(0.0, 255.0) as u8;
                            touched = true;
                        }
                    }
                }
                // painting the base ground: everything above it goes down (done above when
                // layer == 0: every layer counts as "above")
                if touched {
                    t.touch_masks();
                }
            }
        }
    }
}
