//! Bringing the GPU copy of the map up to date with the document every frame: the tiles
//! in view, their objects' instances and the splines' merged chunks.

use super::*;

impl Renderer {
    /// Draw only these tiles (None: all). The others lose their graphics at once; they are
    /// built again when they come back.
    pub fn set_live(&mut self, live: Option<std::collections::HashSet<TileKey>>) {
        if self.live != live {
            self.live = live;
            self.live_rev += 1;
        }
    }

    /// Bring the GPU copy of the map up to date with the document.
    pub fn sync(&mut self, gpu: &Gpu, doc: &Document, assets: &mut Assets, extras: &FrameExtras, cam: &Camera) {
        let device = &gpu.device;
        let queue = &gpu.queue;
        if crate::gpu::take_out_of_memory() {
            self.free_memory();
        }
        // the map's anchor: a tile corner in its middle (everything on the GPU is relative to it)
        if self.anchor_for != doc.global_rev || !self.anchored {
            let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
            if let Some(mid) = keys.get(keys.len() / 2) {
                let o = tile_origin(*mid);
                if !self.anchored || (DVec3::new(o.x, o.y, 0.0) - self.anchor).length() > 20_000.0 {
                    self.anchored = true;
                    self.anchor = DVec3::new(o.x, o.y, 0.0);
                    self.tiles.clear();
                    self.splines.clear();
                    self.chunks.clear();
                    self.editor_chunks.clear();
                    self.builder.reset();
                    self.splines_quiet = None;
                    self.cut_quiet = None;
                    self.scene_key = 0;
                    self.scene_terrain_key = 0;
                    self.tile_groups.clear();
                }
            }
            self.anchor_for = doc.global_rev;
        }
        let anchor = self.anchor;
        let t_sync = std::time::Instant::now();
        self.sync_ground(gpu, doc, assets);
        let mut t = std::time::Instant::now();
        // tiles
        let live = self.live.clone();
        let is_live = |k: &TileKey| live.as_ref().map(|l| l.contains(k)).unwrap_or(true);
        self.tiles.retain(|k, _| doc.tiles.contains_key(k) && is_live(k));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().filter(|k| is_live(k)).collect();
        for k in keys {
            let t = &doc.tiles[&k];
            let need_new = !self.tiles.contains_key(&k);
            if need_new {
                let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("tile vb"), size: (TERRAIN_SAMPLES * TERRAIN_SAMPLES * std::mem::size_of::<TerrainVertex>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("tile u"), size: std::mem::size_of::<TileUniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let views = [self.zero_mask.clone(), self.uncut.clone()];
                let bind = tile_bind(device, &self.tile_layout, &uniform, &views, &self.mask_sampler, &self.imagery, k);
                let imagery_rev = self.imagery.view(k).1;
                self.tiles.insert(k, GpuTile { vb, uniform, masks: None, cut: None, cut_key: 0, want_cut_key: 0, bind, terrain_rev: 0, terrain_edited_at: None, mask_rev: 0, walls: None, fitted: None, uniform_now: [f32::NAN; 8], views, imagery_rev, bbox: Aabb::ALL });
            }
            let gt = self.tiles.get_mut(&k).unwrap();
            if gt.imagery_rev != self.imagery.view(k).1 {
                gt.imagery_rev = self.imagery.view(k).1;
                gt.bind = tile_bind(device, &self.tile_layout, &gt.uniform, &gt.views, &self.mask_sampler, &self.imagery, k);
            }
            let o = tile_origin(k) - anchor.truncate();
            let selected = extras.highlight_tile == Some(k);
            let u = TileUniform { origin: [o.x as f32, o.y as f32, 0.0, 0.0], flags: [if selected { 1.0 } else { 0.0 }, self.imagery.opacity(k), 0.0, 0.0] };
            let now: [f32; 8] = bytemuck::cast(u);
            if bytemuck::cast::<_, [u32; 8]>(now) != bytemuck::cast::<_, [u32; 8]>(gt.uniform_now) {
                gt.uniform_now = now;
                queue.write_buffer(&gt.uniform, 0, bytemuck::bytes_of(&u));
            }
            if gt.terrain_rev != t.terrain_rev {
                let edited = gt.terrain_rev != 0;
                gt.terrain_rev = t.terrain_rev;
                let verts = terrain_vertices(doc, k);
                let (zl, zh) = verts.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v.pos[2]), h.max(v.pos[2])));
                let ts = tile_size() as f32;
                gt.bbox = Aabb { lo: Vec3::new(o.x as f32, o.y as f32, zl - 10.0), hi: Vec3::new(o.x as f32 + ts, o.y as f32 + ts, zh + 10.0) };
                queue.write_buffer(&gt.vb, 0, bytemuck::cast_slice(&verts));
                if edited {
                    // Render the live heightfield (`vb`) immediately at 60 FPS while sculpting
                    // instead of freezing on the stale background-built `fitted` mesh.
                    gt.fitted = None;
                    gt.walls = None;
                    gt.terrain_edited_at = Some(std::time::Instant::now());
                    self.cut_quiet = None;
                }
            }
            if gt.mask_rev != t.mask_rev {
                gt.mask_rev = t.mask_rev;
                let top = (1..GROUND_LAYERS.min(doc.global.ground_textures.len())).rev().find(|&layer| matches!(t.masks.get(layer), Some(Some(_))));
                match top {
                    None => {
                        // (no paint: the shared blank mask)
                        if gt.masks.take().is_some() {
                            gt.views[0] = self.zero_mask.clone();
                            gt.bind = tile_bind(device, &self.tile_layout, &gt.uniform, &gt.views, &self.mask_sampler, &self.imagery, k);
                        }
                    }
                    Some(top) => {
                        let pages = (top as u32 - 1) / 4 + 1;
                        if gt.masks.as_ref().map(|m| m.1) != Some(pages) {
                            let tex = device.create_texture(&wgpu::TextureDescriptor {
                                label: Some("mask"),
                                size: wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: pages },
                                mip_level_count: 1,
                                sample_count: 1,
                                dimension: wgpu::TextureDimension::D2,
                                format: wgpu::TextureFormat::Rgba8Unorm,
                                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                                view_formats: &[],
                            });
                            gt.views[0] = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
                            gt.masks = Some((tex, pages));
                            gt.bind = tile_bind(device, &self.tile_layout, &gt.uniform, &gt.views, &self.mask_sampler, &self.imagery, k);
                        }
                        let tex = &gt.masks.as_ref().unwrap().0;
                        for page in 0..pages {
                            let mut data = vec![0u8; 256 * 256 * 4];
                            for ch in 0..4 {
                                let layer = 1 + page as usize * 4 + ch;
                                let (Some(Some(m)), Some(g)) = (t.masks.get(layer), doc.global.ground_textures.get(layer)) else { continue };
                                let size = crate::doc::mask_size(g);
                                for y in 0..256 {
                                    for x in 0..256 {
                                        data[(y * 256 + x) * 4 + ch] = m[(y * size / 256) * size + x * size / 256];
                                    }
                                }
                            }
                            queue.write_texture(
                                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: page }, aspect: wgpu::TextureAspect::All },
                                &data,
                                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256 * 4), rows_per_image: Some(256) },
                                wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
                            );
                        }
                    }
                }
            }
        }

        self.profile.add("sync.tiles", profile::ms(t));
        t = std::time::Instant::now();
        // every tile as the game shows it (chrono patches laid over)
        self.display.retain(|k, _| doc.tiles.contains_key(k) && is_live(k));
        for (k, t) in doc.tiles.iter().filter(|(k, _)| is_live(k)) {
            if self.display.get(k).map(|d| d.0 != t.content_rev).unwrap_or(true) {
                self.display.insert(*k, (t.content_rev, Arc::new(t.display(k.1).into_owned())));
            }
        }
        let disp: Vec<(TileKey, Arc<omsi_map::Tile>)> = self.display.iter().map(|(k, v)| (*k, v.1.clone())).collect();
        // objects: instance lists are made again when anything about them changed (not
        // when only the selection or the hover moves: those just tint a few instances)
        // (while models come in, the tiles look again a few times a second, not each frame)
        let assets_now = (assets.objects.len(), assets.pending);
        if assets_now != self.assets_seen && (assets.pending == 0 || self.assets_seen_at.elapsed().as_millis() > 400) {
            self.assets_seen = assets_now;
            self.assets_seen_at = std::time::Instant::now();
            self.asset_epoch += 1;
        }
        let mut key_parts: Vec<u64> = doc.tiles.iter().filter(|(k, _)| is_live(k)).map(|(_, t)| t.content_rev).collect();
        key_parts.push(self.live_rev);
        key_parts.push(extras.show_technical as u64);
        key_parts.push(extras.lanes_drawn as u64);
        key_parts.extend(extras.hide.map(|h| h as u64));
        self.hide_splines = extras.hide[2];
        key_parts.push(self.asset_epoch);
        let key = hash_of(&key_parts);
        let terrain_key = hash_of(&doc.tiles.iter().filter(|(k, _)| is_live(k)).map(|(_, t)| t.terrain_rev).collect::<Vec<u64>>());
        let terrain_dirty = terrain_key != self.scene_terrain_key;
        let rebuild_scene = key != self.scene_key || (terrain_dirty && (self.scene_terrain_key == 0 || self.scene_terrain_at.elapsed().as_millis() >= 150));
        if rebuild_scene {
            self.scene_key = key;
            self.scene_terrain_key = terrain_key;
            self.scene_terrain_at = std::time::Instant::now();
            // each tile's instances are kept, and made again only when it changed
            self.tile_groups.retain(|k, _| doc.tiles.contains_key(k) && is_live(k));
            let rows = crate::place::row_index(doc);
            for (k, t) in &disp {
                let Some(td) = doc.tiles.get(k) else { continue };
                // (its rows run on into the tiles around: laid out again when their chains change)
                let tkey = hash_of(&[td.content_rev, td.terrain_rev, extras.show_technical as u64, self.asset_epoch, extras.hide[0] as u64, extras.hide[1] as u64, crate::place::rows_beyond(doc, *k)]);
                if self.tile_groups.get(k).map(|g| g.0 == tkey).unwrap_or(false) {
                    continue;
                }
                let mut groups: Groups = HashMap::new();
                // what [attachObj] records may hang on: (pose, model) by IDCode
                let mut parents: HashMap<i64, (Pose, Arc<ObjectModel>)> = HashMap::new();
                for o in &t.objects {
                    let rel_key = o.file.to_lowercase();
                    let Some(model) = assets.object(&o.file) else { continue };
                    if model.technical && !extras.show_technical || hidden_layer(&model, extras) {
                        continue;
                    }
                    let key = self.model_with_labels(device, &rel_key, &model, &o.extra, assets);
                    let world = doc.object_world(*k, o, model.abs_height);
                    let pose = Pose::of_object(world, o.rot);
                    // (one standing on the ground outside its own tile is never seen in OMSI or
                    // openOMSI: its height is looked for on that tile's ground only)
                    let edge = tile_size() + 1e-3;
                    let inside = (-1e-3..=edge).contains(&o.pos[0]) && (-1e-3..=edge).contains(&o.pos[1]);
                    if model.abs_height || inside {
                        push_object(&mut groups, &key, &model, o.extra.first(), pose.matrix_from(anchor), [0.0; 4], Some(Sel::Object(*k, o.id)), extras.show_technical);
                    }
                    parents.insert(o.id, (pose, model));
                }
                // the rows along the splines (lamps, posts, parking bays, roadside trees)
                let org = tile_origin(*k);
                for a in &t.spline_attachments {
                    let Some(model) = assets.object(&a.file) else { continue };
                    if model.technical && !extras.show_technical || hidden_layer(&model, extras) {
                        continue;
                    }
                    let rel_key = self.model_with_labels(device, &a.file.to_lowercase(), &model, &a.strings, assets);
                    let objs = crate::place::row_objects(a, &t.splines, org, &rows);
                    let first = objs.iter().map(|o| o.index).min();
                    // (each record is a thing of its own: clicking one of its copies picks it,
                    // and they take its tint - selected or hovered - as an object does)
                    let own = Some(Sel::Attached(*k, a.id));
                    for ro in &objs {
                        if a.repeater.is_none() && Some(ro.index) == first {
                            parents.entry(a.id).or_insert((ro.pose, model.clone()));
                        }
                        push_object(&mut groups, &rel_key, &model, a.strings.first(), ro.pose.matrix_from(anchor), [0.0; 4], own, extras.show_technical);
                    }
                }
                // objects hanging on others (signs on posts, lamps on masts)
                for o in &t.attach_objects {
                    let Some(model) = assets.object(&o.file) else { continue };
                    if hidden_layer(&model, extras) {
                        continue;
                    }
                    let Some((parent, pmodel)) = o.parent_id.and_then(|p| parents.get(&p)).cloned() else { continue };
                    let rel_key = self.model_with_labels(device, &o.file.to_lowercase(), &model, &o.extra, assets);
                    let attach = pmodel.attachments.get(o.attach_index).copied().unwrap_or(Mat4::IDENTITY);
                    let pose = parent.attached(&attach, omsi_geometry::map_rotation(o.rot));
                    push_object(&mut groups, &rel_key, &model, o.extra.first(), pose.matrix_from(anchor), [0.0; 4], Some(Sel::Object(*k, o.id)), extras.show_technical);
                    parents.insert(o.id, (pose, model));
                }
                self.tile_groups.insert(*k, (tkey, groups));
            }
            let mut groups: Groups = HashMap::new();
            for (_, g) in self.tile_groups.values() {
                for (model, (tree, list)) in g {
                    let e = groups.entry(model.clone()).or_insert_with(|| (*tree, Vec::new()));
                    e.1.extend(list.iter().cloned());
                }
            }
            let (instances, batches, by_sel) = flatten(groups, 0);
            self.batches = batches;
            self.scene_by_sel = by_sel;
            self.cached_scene = instances;
            // (the signal heads, for the frames that light their lenses: they are found again
            // here, with everything else that is made over, not every frame)
            let heads = self.gather_heads(device, doc, assets, &disp, extras, anchor);
            self.signal_heads = heads;
            self.tinted.clear();
            self.resized.clear();
            self.resized_orig.clear();
            self.warm_pending = true;
            // (one instance at least: a buffer may not be empty)
            let bytes: &[u8] = if self.cached_scene.is_empty() { bytemuck::bytes_of(&self.blank) } else { bytemuck::cast_slice(&self.cached_scene) };
            let fits = self.scene_buf.as_ref().map(|b| b.size() >= bytes.len() as u64).unwrap_or(false);
            if !fits {
                self.scene_buf = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some("scene instances"), size: (bytes.len() as u64 * 5 / 4).max(4096), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
            }
            queue.write_buffer(self.scene_buf.as_ref().unwrap(), 0, bytes);
        }
        // the selected and the hovered object: their instances tinted in place
        let mut want: Vec<(Sel, [f32; 4])> = Vec::new();
        if let Some(s) = extras.selected {
            want.push((s, SELECTED));
        }
        let mut more: Vec<Sel> = extras.selected_more.iter().copied().filter(|s| Some(*s) != extras.selected).collect();
        // (in a fixed order, that the same selection compares equal frame after frame: by
        // numbers, not by a name made for each, which a selection of thousands would pay for
        // every frame)
        more.sort_unstable_by_key(|s| sel_order(*s));
        want.extend(more.into_iter().map(|s| (s, SELECTED)));
        if let Some(s) = extras.hover.filter(|h| Some(*h) != extras.selected && !extras.selected_more.contains(h)) {
            want.push((s, HOVERED));
        }
        if want != self.tinted {
            let old = std::mem::take(&mut self.tinted);
            let size = std::mem::size_of::<Instance>() as u64;
            let set = |sel: Sel, tint: [f32; 4], scene: &mut Vec<Instance>| {
                for &i in self.scene_by_sel.get(&sel).into_iter().flatten() {
                    let inst = &mut scene[i as usize];
                    inst.tint = tint;
                    if let Some(b) = &self.scene_buf {
                        queue.write_buffer(b, i as u64 * size, bytemuck::bytes_of(inst));
                    }
                }
            };
            for (s, _) in &old {
                set(*s, [0.0; 4], &mut self.cached_scene);
            }
            for (s, t) in &want {
                set(*s, *t, &mut self.cached_scene);
            }
            self.tinted = want;
        }
        if extras.resized != self.resized {
            let size = std::mem::size_of::<Instance>() as u64;
            for (i, m) in std::mem::take(&mut self.resized_orig) {
                let inst = &mut self.cached_scene[i as usize];
                inst.m = m;
                if let Some(b) = &self.scene_buf {
                    queue.write_buffer(b, i as u64 * size, bytemuck::bytes_of(inst));
                }
            }
            for (sel, f) in &extras.resized {
                for &i in self.scene_by_sel.get(sel).into_iter().flatten() {
                    let inst = &mut self.cached_scene[i as usize];
                    self.resized_orig.entry(i).or_insert(inst.m);
                    for (c, k) in [f.x, f.y, f.z].into_iter().enumerate() {
                        for r in 0..4 {
                            inst.m[c][r] *= k as f32;
                        }
                    }
                    if let Some(b) = &self.scene_buf {
                        queue.write_buffer(b, i as u64 * size, bytemuck::bytes_of(inst));
                    }
                }
            }
            self.resized = extras.resized.clone();
        }
        let _ = cam;
        self.profile.add("sync.objects", profile::ms(t));
        t = std::time::Instant::now();

        // splines
        // (nothing they hang on changed since the last frame - the map in view, the selection,
        // what was built and what came in - and the last frame's instances are this one's: the
        // walk over every spline in view, and the look round every tile for its ground cut, took
        // a third of an idle frame on a city)
        let taken = self.builder.take();
        let picked = extras.selected_more.iter().fold(extras.selected_more.len() as u64, |a, s| a.wrapping_add(hash_of(s)));
        let stamp = self.splines_stamp(extras, assets, picked, anchor);
        let quiet = taken.is_empty() && self.builder.busy() == 0 && self.splines_quiet.as_ref().is_some_and(|q| q.0 == stamp);
        let (spline_instances, mut complete) = if let (true, Some(q)) = (quiet, &self.splines_quiet) {
            (q.1.clone(), q.2)
        } else {
            let mut alive: Vec<(TileKey, i64)> = Vec::new();
            let mut complete = assets.pending == 0;
            for (key, e) in taken {
                self.note_spline_materials(&e.materials);
                self.splines.insert(key, e);
                self.warm_pending = true;
            }
            let start = std::time::Instant::now();
            let mut spline_instances: Vec<Instance> = Vec::new();
            // (each tile's splines' hashes, made again only when the tile changed)
            for (k, t) in &disp {
                let rev = self.display.get(k).map(|d| d.0).unwrap_or(0);
                if self.spline_hashes.get(k).map(|(r, _)| *r != rev).unwrap_or(true) {
                    let org = tile_origin(*k);
                    let v: Vec<u64> = t.splines.iter().map(|s| spline_hash(s, org)).collect();
                    self.spline_hashes.insert(*k, (rev, std::sync::Arc::new(v)));
                }
            }
            self.spline_hashes.retain(|k, _| self.display.contains_key(k));
            for (k, t) in &disp {
                let org = tile_origin(*k);
                let corner = Vec3::new((org.x - anchor.x) as f32, (org.y - anchor.y) as f32, 0.0);
                let hashes = self.spline_hashes.get(k).map(|(_, v)| v.clone()).unwrap_or_default();
                for (i, s) in t.splines.iter().enumerate().filter(|(_, s)| !s.deleted && !s.file.trim().is_empty()) {
                    alive.push((*k, s.id));
                    let h = hashes.get(i).copied().unwrap_or_else(|| spline_hash(s, org));
                    let sel = Some(Sel::Spline(*k, s.id));
                    let tint = if extras.selected == sel || extras.selected_more.contains(&Sel::Spline(*k, s.id)) {
                        SELECTED
                    } else if extras.hover == sel {
                        HOVERED
                    } else {
                        [0.0; 4]
                    };
                    let entry_ok = self.splines.get(&(*k, s.id)).map(|e| e.hash == h).unwrap_or(false);
                    if !entry_ok {
                        let Some(model) = assets.spline(&s.file) else { continue };
                        // (what is being edited is built at once, so it follows the mouse; the
                        // rest on the builder's threads)
                        let editing = extras.selected == sel || extras.selected_more.contains(&Sel::Spline(*k, s.id));
                        if editing && start.elapsed().as_millis() < 25 {
                            self.builder.forget(&(*k, s.id));
                            let e = build::make_entry(&model, s, org, corner, h);
                            self.note_spline_materials(&e.materials);
                            self.splines.insert((*k, s.id), e);
                            self.warm_pending = true;
                        } else {
                            self.builder.request((*k, s.id), h, model, s, org, corner);
                            complete = false;
                        }
                    }
                    if let Some(e) = self.splines.get_mut(&(*k, s.id)) {
                        e.hidden = spline_hidden(e.technical, extras);
                        e.instance = spline_instances.len() as u32;
                        spline_instances.push(Instance::new(Mat4::from_translation(corner), tint).surface(SURF_SPLINE));
                    }
                }
            }
            // each tile's water: one quad at its four corner heights, blended over the ground
            // (an ordinary instance, not a surface: openOMSI's reason, the banks must win)
            // (looked for on disk once for the map, not in every frame)
            let water_key = (doc.dir.clone(), doc.global_rev);
            if self.water_tex.as_ref().is_none_or(|w| w.0 != water_key) {
                let found = ["texture/water.tga", "Texture/water.tga"].iter().map(|r| doc.dir.join(r)).chain(doc.source.iter().map(|s| s.join("texture").join("water.tga"))).find(|p| p.is_file());
                self.water_tex = Some((water_key, found));
            }
            let water_tex = self.water_tex.as_ref().and_then(|w| w.1.clone());
            for (k, td) in doc.tiles.iter().filter(|(k, _)| is_live(k)) {
                let Some(w) = td.water else { continue };
                let key = (*k, WATER);
                alive.push(key);
                let org = tile_origin(*k);
                let corner = Vec3::new((org.x - anchor.x) as f32, (org.y - anchor.y) as f32, 0.0);
                let h = hash_of(&(w.map(f32::to_bits), org.x.to_bits(), org.y.to_bits(), &water_tex));
                if self.splines.get(&key).map(|e| e.hash != h).unwrap_or(true) {
                    let t = tile_size() as f32;
                    let mut m = MeshData::default();
                    for (i, (x, y)) in [(0.0, 0.0), (t, 0.0), (0.0, t), (t, t)].into_iter().enumerate() {
                        m.positions.push(Vec3::new(x, y, w[i]));
                        m.normals.push(Vec3::Z);
                        m.uvs.push(glam::Vec2::new(x / 40.0, y / 40.0));
                    }
                    m.indices.extend_from_slice(&[0, 1, 2, 2, 1, 3]);
                    m.ranges.push((0, 6, 0));
                    let mut bbox = Aabb::EMPTY;
                    m.positions.iter().for_each(|p| bbox.add_sphere(*p + corner, 0.0));
                    let material = Material { texture: water_tex.clone(), color: [0.22, 0.38, 0.45, 0.72], alpha: Alpha::Blend, glow: None };
                    let mesh = Some(upload_mesh(device, &m));
                    self.splines.insert(key, SplineEntry { hash: h, mesh, cpu: None, bounds: [0.0, 0.0, t, t], bbox, cuts: false, drivable: false, technical: true, hidden: false, outlines: Vec::new(), rims: Vec::new(), trough: None, materials: vec![material], instance: 0, in_chunk: false });
                    self.warm_pending = true;
                }
                if let Some(e) = self.splines.get_mut(&key) {
                    e.instance = spline_instances.len() as u32;
                    spline_instances.push(Instance::new(Mat4::from_translation(corner), [0.0; 4]));
                }
            }
            if self.splines.len() > alive.len() {
                let set: std::collections::HashSet<_> = alive.into_iter().collect();
                self.splines.retain(|k, _| set.contains(k));
            }
            complete &= self.builder.busy() == 0;
            self.profile.count("splines building", self.builder.busy() as u32);
            self.sync_chunks(device, &disp, extras, &mut spline_instances, anchor);
            let stamp = self.splines_stamp(extras, assets, picked, anchor);
            self.splines_quiet = Some((stamp, spline_instances.clone(), complete));
            (spline_instances, complete)
        };

        self.profile.add("sync.splines", profile::ms(t));
        t = std::time::Instant::now();
        // (the cut is looked at again only when something it hangs on may have changed, or the
        // last look left one to make)
        let cut_stamp = hash_of(&(stamp, doc.content_rev(), terrain_key, assets.objects.len(), assets.pending, self.tiles.len()));
        if !(quiet && self.cut_quiet == Some(cut_stamp)) {
            let done = self.cut_ground(gpu, doc, assets, &disp);
            self.cut_quiet = done.then_some(cut_stamp);
            complete &= done;
        }
        if terrain_key != self.scene_terrain_key {
            complete = false;
        }
        self.scene_complete = complete;
        if complete {
            self.profile.ready();
        }
        self.profile.add("sync.cut", profile::ms(t));
        t = std::time::Instant::now();

        // ghosts: objects about to be placed and roads being drawn
        let mut ghost_groups: Groups = HashMap::new();
        for g in &extras.ghosts {
            let key = g.rel.to_lowercase();
            if let Some(model) = assets.object(&g.rel) {
                self.model(device, &key, &model);
                push_object(&mut ghost_groups, &key, &model, None, object_matrix(g.world - anchor, g.rot), g.tint, None, true);
            } else if assets.object_failed(&g.rel) {
                ghost_groups.entry("\u{0}marker".into()).or_default().1.push(Pending { inst: Instance::new(object_matrix(g.world - anchor, g.rot), g.tint), radius: 2.0, sel: None });
            }
        }
        if !self.ghost_spline_meshes.is_empty() || !extras.ghost_splines.is_empty() || !ghost_groups.is_empty() {
            self.warm_pending = true;
        }
        self.ghost_spline_meshes.clear();
        let mut ghost_spline_instances = Vec::new();
        for (rel, s, tint) in &extras.ghost_splines {
            let Some(model) = assets.spline(rel) else { continue };
            let mut s = s.clone();
            s.pos[0] -= anchor.x;
            s.pos[1] -= anchor.y;
            let mesh = build_spline(&model, &s, DVec2::ZERO);
            ghost_spline_instances.push(Instance::new(Mat4::IDENTITY, *tint).surface(SURF_SPLINE));
            self.ghost_spline_meshes.push((0, mesh.map(|m| upload_mesh(device, &m)), model.materials.clone(), 0));
        }

        // what changes from frame to frame (splines, ghosts) in a buffer of its own: the
        // map's objects stay where they are
        let mut all = spline_instances;
        let ghost_spline_base = all.len() as u32;
        for (i, g) in self.ghost_spline_meshes.iter_mut().enumerate() {
            g.3 = ghost_spline_base + i as u32;
        }
        all.extend(ghost_spline_instances);
        let (ghosts, ghost_batches, _) = flatten(ghost_groups, all.len() as u32);
        self.ghost_batches = ghost_batches.into_iter().map(|b| Batch::whole(b.model, b.tree, b.first, b.count)).collect();
        all.extend(ghosts);
        // the signal heads' lenses: one instance for each lamp the crossing's program has lit
        // (a program's phases are seconds of the game's own time, so they run on the editor's
        // clock whatever hour the view is lit at; the lenses are models of their own, the
        // heads' bodies drawn with the map's objects, and they are put here rather than among
        // the tiles because what is lit changes with the clock, not with the map)
        let mut lenses: Vec<(String, Arc<ObjectModel>, Mat4, Option<Sel>, f32, [f32; 4], usize)> = Vec::new();
        for h in &self.signal_heads {
            // (a head Omsi.exe cannot link to a crossing - no `[varparent]`, one that leads
            // nowhere, a light with no phases - shows phase 0: red, as the game leaves it)
            let state = match &h.program {
                Some(p) => match p.lights.get(h.light) {
                    Some(light) if !light.phases.is_empty() => traffic_lights::state_at(&light.phases, p.cycle, self.time),
                    _ => traffic_lights::UNLINKED_STATE,
                },
                None => traffic_lights::UNLINKED_STATE,
            };
            let lit = traffic_lights::Lit::of_state(state);
            if lit.is_dark() {
                continue;
            }
            let tint = if extras.selected == Some(h.sel) || extras.selected_more.contains(&h.sel) {
                SELECTED
            } else if extras.hover == Some(h.sel) {
                HOVERED
            } else {
                [0.0; 4]
            };
            // (a head being resized in the view takes its lenses with it)
            let mut mat = h.mat;
            if let Some((_, f)) = extras.resized.iter().find(|(s, _)| *s == h.sel) {
                for (c, k) in [f.x, f.y, f.z].into_iter().enumerate() {
                    *mat.col_mut(c) *= k as f32;
                }
            }
            for (i, p) in h.model.parts.iter().enumerate() {
                if p.lamp().map(|lamp| lit.shows(lamp)).unwrap_or(false) {
                    lenses.push((h.key.clone(), h.model.clone(), mat, Some(h.sel), h.radius, tint, i));
                }
            }
        }
        let mut lens_groups: Groups = HashMap::new();
        for (key, model, mat, sel, radius, tint, part) in lenses {
            let key = self.lens_model(device, &key, &model, part);
            lens_groups.entry(key).or_default().1.push(Pending { inst: Instance::new(mat, tint), radius, sel });
        }
        let (lens_instances, lens_batches, _) = flatten(lens_groups, all.len() as u32);
        self.signal_batches = lens_batches;
        all.extend(lens_instances);
        if all.is_empty() {
            all.push(self.blank);
        }
        // (unchanged since the last frame: nothing to send)
        if bytemuck::cast_slice::<Instance, u8>(&all) != bytemuck::cast_slice::<Instance, u8>(&self.dyn_last) {
            let bytes: &[u8] = bytemuck::cast_slice(&all);
            let fits = self.instances.as_ref().map(|b| b.size() >= bytes.len() as u64).unwrap_or(false);
            if !fits {
                self.instances = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some("instances"), size: (bytes.len() as u64 * 3 / 2).max(4096), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
            }
            queue.write_buffer(self.instances.as_ref().unwrap(), 0, bytes);
            self.dyn_last = all;
        }

        // overlays
        // (whatever the frame asks for, the buffer has to fit what the graphics card takes: a
        // runaway list used to end the program with a validation error, so it is cut here and
        // said in the log)
        let cap = (device.limits().max_buffer_size as usize / std::mem::size_of::<OverlayVertex>()).min(OVERLAY_POINTS);
        let upload = |list: &[OverlayPoint], label: &str| -> Option<(wgpu::Buffer, u32)> {
            if list.is_empty() {
                return None;
            }
            let list = if list.len() > cap {
                log::warn!("{label}: {} points is more than the graphics card takes; drawing {cap}", list.len());
                &list[..cap]
            } else {
                list
            };
            let verts: Vec<OverlayVertex> = list.iter().map(|p| OverlayVertex { pos: (p.pos - anchor).as_vec3().to_array(), color: p.color }).collect();
            let b = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
            Some((b, list.len() as u32))
        };
        self.overlay_buf = upload(&extras.overlay, "overlay");
        self.solid_buf = upload(&extras.solid, "solid");
        self.overlay_depth_buf = upload(&extras.overlay_depth, "overlay with depth");
        self.profile.add("sync.upload", profile::ms(t));
        t = std::time::Instant::now();
        // materials of everything that will be drawn (when something new is there to draw)
        // (again when pictures arrived since a walk that missed some: one may come in between
        // two frames, leaving the number still loading as it was)
        if self.warm_pending || assets.pending != self.warm_seen_pending || (self.warm_missing && assets.textures_arrived != self.warm_seen_arrived) {
            self.warm_seen_pending = assets.pending;
            self.warm_seen_arrived = assets.textures_arrived;
            self.warm_pending = self.warm_materials(device, queue, assets);
        }
        self.profile.add("sync.materials", profile::ms(t));
        self.profile.add("sync", profile::ms(t_sync));
    }

    /// Bring the tiles' spline chunks up to date: one whose splines changed is made again at
    /// once (an old one would show the old roads); new ones and ones with splines to add a
    /// few per frame, those splines drawn on their own until then.
    fn sync_chunks(&mut self, device: &wgpu::Device, disp: &[(TileKey, Arc<omsi_map::Tile>)], extras: &FrameExtras, instances: &mut Vec<Instance>, anchor: DVec3) {
        let start = std::time::Instant::now();
        let keep: std::collections::HashSet<TileKey> = disp.iter().map(|d| d.0).collect();
        self.chunks.retain(|k, _| keep.contains(k));
        self.editor_chunks.retain(|k, _| keep.contains(k));
        for (k, t) in disp {
            let org = tile_origin(*k);
            // what belongs in each batch (roads cast a shadow; editor-only splines do not)
            let mut members: HashMap<i64, u64> = HashMap::new();
            let mut editor_members: HashMap<i64, u64> = HashMap::new();
            for s in t.splines.iter().filter(|s| !s.deleted) {
                let Some(e) = self.splines.get(&(*k, s.id)) else { continue };
                let sel = Sel::Spline(*k, s.id);
                let picked = extras.selected == Some(sel) || extras.hover == Some(sel) || extras.selected_more.contains(&sel);
                match spline_batch(e.technical, picked, e.cpu.is_some()) {
                    Some(false) => {
                        members.insert(s.id, e.hash);
                    }
                    Some(true) => {
                        editor_members.insert(s.id, e.hash);
                    }
                    None => {}
                }
            }
            self.refresh_chunk(device, *k, members, false, start);
            self.refresh_chunk(device, *k, editor_members, true, start);
            for s in t.splines.iter().filter(|s| !s.deleted) {
                let road = self.chunks.get(k).and_then(|c| c.members.get(&s.id).copied());
                let editor = self.editor_chunks.get(k).and_then(|c| c.members.get(&s.id).copied());
                let Some(e) = self.splines.get_mut(&(*k, s.id)) else { continue };
                e.in_chunk = road == Some(e.hash) || editor == Some(e.hash);
                if e.in_chunk {
                    e.mesh = None;
                } else if e.mesh.is_none() {
                    e.mesh = e.cpu.as_deref().map(|m| upload_mesh(device, m));
                }
            }
            let at = Instance::new(Mat4::from_translation(Vec3::new((org.x - anchor.x) as f32, (org.y - anchor.y) as f32, 0.0)), [0.0; 4]).surface(SURF_SPLINE);
            if let Some(c) = self.chunks.get_mut(k) {
                c.instance = instances.len() as u32;
                instances.push(at);
            }
            if self.editor_chunks.get(k).map(|c| c.mesh.is_some()).unwrap_or(false) {
                let n = instances.len() as u32;
                self.editor_chunks.get_mut(k).unwrap().instance = n;
                instances.push(at);
            }
        }
    }

    /// Rebuild one tile's merged spline mesh when its members changed. `editor`: the
    /// `[onlyeditor]` batch.
    fn refresh_chunk(&mut self, device: &wgpu::Device, key: TileKey, members: HashMap<i64, u64>, editor: bool, start: std::time::Instant) {
        let (stale, grown) = {
            let chunks = if editor { &self.editor_chunks } else { &self.chunks };
            match chunks.get(&key) {
                Some(c) => (c.members.iter().any(|(id, h)| members.get(id) != Some(h)), members.len() > c.members.len()),
                None => (false, !members.is_empty()),
            }
        };
        // (stale: a spline in it changed or went; else only new ones came, which can wait)
        if !(stale || (grown && start.elapsed().as_millis() < 8)) {
            return;
        }
        let mut ids: Vec<i64> = members.keys().copied().collect();
        ids.sort_unstable();
        let (mesh, materials, bbox) = {
            let parts: Vec<(&MeshData, &[Material], Aabb)> = ids.iter().filter_map(|id| self.splines.get(&(key, *id))).filter_map(|e| e.cpu.as_deref().map(|m| (m, e.materials.as_slice(), e.bbox))).collect();
            merge_meshes(&parts, &self.picture_alpha)
        };
        let mesh = (!mesh.indices.is_empty()).then(|| upload_mesh(device, &mesh));
        let chunks = if editor { &mut self.editor_chunks } else { &mut self.chunks };
        chunks.insert(key, Chunk { members, mesh, materials, bbox, instance: 0 });
    }

    /// What the splines' instances hang on, besides the scene's key: the selection (`picked`
    /// is the extra picks' hash), what is built and loaded, where the map is anchored.
    fn splines_stamp(&self, extras: &FrameExtras, assets: &Assets, picked: u64, anchor: DVec3) -> u64 {
        hash_of(&(self.scene_key, extras.selected, extras.hover, picked, self.splines.len(), self.chunks.len(), self.editor_chunks.len(), assets.splines.len(), assets.pending, anchor.x.to_bits(), anchor.y.to_bits()))
    }
}
