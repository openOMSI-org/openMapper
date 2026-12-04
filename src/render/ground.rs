//! The ground: its cut under roads, its painted layers, and the materials warmed a few at a
//! time so a big scene never holds a frame up.

use super::*;

impl Renderer {
    /// The ground cut of the tiles whose roads, surfaces or ground changed, made on the
    /// builder's threads. Whether every tile's cut is up to date.
    pub(super) fn cut_ground(&mut self, gpu: &Gpu, doc: &Document, assets: &mut Assets, disp: &[(TileKey, Arc<omsi_map::Tile>)]) -> bool {
        let ts = tile_size();
        let mut complete = true;
        let start = std::time::Instant::now();
        let by_key: HashMap<TileKey, &Arc<omsi_map::Tile>> = disp.iter().map(|(k, t)| (*k, t)).collect();
        let keys: Vec<TileKey> = self.tiles.keys().copied().collect();
        for key in keys {
            // what the cut depends on: this tile's and its neighbours' contents, its ground, and
            // how many of their splines and objects are ready
            let mut parts: Vec<u64> = Vec::new();
            let mut ready = 0u64;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let n = (key.0 + dx, key.1 + dy);
                    if let Some(t) = doc.tiles.get(&n) {
                        parts.push(t.content_rev);
                    }
                    if let Some(t) = by_key.get(&n) {
                        ready += t.splines.iter().filter(|s| self.splines.get(&(n, s.id)).map(|e| e.cpu.is_some()).unwrap_or(false)).count() as u64;
                    }
                }
            }
            parts.push(doc.tiles.get(&key).map(|t| t.terrain_rev).unwrap_or(0));
            parts.push(ready);
            parts.push(assets.objects.len() as u64 - assets.pending.min(assets.objects.len()) as u64);
            let h = hash_of(&parts);
            if let Some(g) = self.tiles.get_mut(&key) {
                g.want_cut_key = h;
                if g.cut_key == h {
                    g.terrain_edited_at = None;
                    continue;
                }
                if g.terrain_edited_at.is_some_and(|at| at.elapsed().as_millis() < 250) {
                    complete = false;
                    continue;
                }
            } else {
                continue;
            }
            complete = false;
            // (what is asked for is gathered here: a few milliseconds' worth a frame)
            if self.builder.cut_pending(key) || start.elapsed().as_millis() > 4 {
                continue;
            }
            if let Some(g) = self.tiles.get_mut(&key) {
                g.terrain_edited_at = None;
            }
            // what the cut is made of (on the builder's threads)
            let (x0, y0) = (key.0 as f64 * ts, key.1 as f64 * ts);
            let (x1, y1) = (x0 + ts, y0 + ts);
            let outside = |b: [f64; 4]| b[2] < x0 || b[0] > x1 || b[3] < y0 || b[1] > y1;
            let neighbours = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].into_iter().filter_map(|(dx, dy)| doc.tiles.get(&(key.0 + dx, key.1 + dy)).map(|t| (t.terrain.clone(), DVec2::new(dx as f64 * ts, dy as f64 * ts)))).collect();
            let mut input = build::CutInput { key, hash: h, splines: Vec::new(), objects: Vec::new(), terrain: doc.tiles.get(&key).map(|t| t.terrain.clone()), neighbours };
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let n = (key.0 + dx, key.1 + dy);
                    let Some(t) = by_key.get(&n) else { continue };
                    let org = tile_origin(n);
                    for s in t.splines.iter().filter(|s| !s.deleted) {
                        let Some(e) = self.splines.get(&(n, s.id)) else { continue };
                        let Some(m) = &e.cpu else { continue };
                        let b = [org.x + e.bounds[0] as f64, org.y + e.bounds[1] as f64, org.x + e.bounds[2] as f64, org.y + e.bounds[3] as f64];
                        if !e.cuts || outside(b) {
                            continue;
                        }
                        input.splines.push(build::CutSpline { mesh: m.clone(), org, drivable: e.drivable, outlines: e.outlines.clone(), rims: e.rims.clone(), trough: e.trough.clone() });
                    }
                    // surface objects (junction plates, car parks) and [terrainhole] cutters
                    for o in &t.objects {
                        let Some(model) = assets.object(&o.file) else { continue };
                        if !model.surface && model.holes.is_empty() {
                            continue;
                        }
                        let pose = Pose::of_object(doc.object_world(n, o, model.abs_height), o.rot);
                        let r = model.radius() as f64 + 5.0;
                        if outside([pose.pos.x - r, pose.pos.y - r, pose.pos.x + r, pose.pos.y + r]) {
                            continue;
                        }
                        let ground = |x: f64, y: f64| doc.height_at(DVec2::new(x, y)).map(f64::from);
                        let buried = model.holes.iter().map(|h| build::hole_is_buried(h, &pose, ground)).collect();
                        input.objects.push((model, pose, buried));
                    }
                }
            }
            self.builder.request_cut(input);
        }
        // the cuts that are done
        for (key, h, cut) in self.builder.take_cuts() {
            let Some(g) = self.tiles.get_mut(&key) else { continue };
            if g.want_cut_key != 0 && g.want_cut_key != h {
                continue;
            }
            let upload = |m: MeshData, label: &str| {
                let verts: Vec<TerrainVertex> = m.positions.iter().zip(&m.normals).map(|(p, n)| TerrainVertex { pos: p.to_array(), normal: n.to_array() }).collect();
                let vb = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
                let ib = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytemuck::cast_slice(&m.indices), usage: wgpu::BufferUsages::INDEX });
                (vb, ib, m.indices.len() as u32)
            };
            g.walls = cut.walls.map(|m| upload(m, "walls"));
            g.fitted = cut.fitted.filter(|m| !m.indices.is_empty()).map(|m| upload(m, "fitted ground"));
            g.cut_key = h;
            // (nothing cut: the shared uncut ground; a texture of its own only where roads
            // or plates take the ground away)
            if cut.rgba.iter().all(|&b| b == 255) {
                if g.cut.take().is_some() {
                    g.views[1] = self.uncut.clone();
                    g.bind = tile_bind(&gpu.device, &self.tile_layout, &g.uniform, &g.views, &self.mask_sampler, &self.imagery, key);
                }
                continue;
            }
            if g.cut.is_none() {
                let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("cut"),
                    size: wgpu::Extent3d { width: CUT as u32, height: CUT as u32, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                g.views[1] = tex.create_view(&Default::default());
                g.cut = Some(tex);
                g.bind = tile_bind(&gpu.device, &self.tile_layout, &g.uniform, &g.views, &self.mask_sampler, &self.imagery, key);
            }
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: g.cut.as_ref().unwrap(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &cut.rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * CUT as u32), rows_per_image: Some(CUT as u32) },
                wgpu::Extent3d { width: CUT as u32, height: CUT as u32, depth_or_array_layers: 1 },
            );
        }
        complete
    }

    /// Whether some are still missing.
    ///
    /// What the scene draws is collected once and kept, and the walk over it carries on where
    /// the last frame's twenty milliseconds ran out: collected anew and started again from the
    /// first material in every frame, a scene whose materials take longer than that to look at
    /// never got through them at all - it spent the twenty milliseconds and began again, every
    /// frame, for ever.
    pub(super) fn warm_materials(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, assets: &mut Assets) -> bool {
        // (a map still streaming in gives a new scene key nearly every frame: collected again
        // that often, the list itself cost more than uploading what was in it. Spline meshes
        // bringing materials not put up yet make it stale too: they do not change the key)
        let stale = warm_list_stale((self.warm_for, self.warm_spline_rev), (self.scene_key, self.spline_mats_rev));
        let waited = self.warm_collect_at.map(|t| t.elapsed().as_millis() > 500).unwrap_or(true);
        // (collected again only once the walk through the list has finished: starting it over
        // half way threw away the work, and a map that is still streaming gives a new scene key
        // nearly every frame, so it was started over in every frame and never got through)
        let finished = self.warm_done >= self.warm_mats.len();
        if self.warm_mats.is_empty() || (stale && finished && waited) {
            self.warm_mats = self.scene_materials();
            self.warm_for = self.scene_key;
            self.warm_spline_rev = self.spline_mats_rev;
            self.warm_collect_at = Some(std::time::Instant::now());
            self.warm_done = 0;
            self.warm_missing = false;
        } else if finished && self.warm_missing && !stale {
            // (called again when pictures arrived: a walk that missed some goes again for them)
            self.warm_done = 0;
            self.warm_missing = false;
        }
        let mats = std::mem::take(&mut self.warm_mats);
        let start = std::time::Instant::now();
        let mut i = self.warm_done;
        while i < mats.len() {
            // (uploading textures is spread over frames)
            if start.elapsed().as_millis() > 20 {
                break;
            }
            self.warm_missing |= self.material(device, queue, assets, &mats[i]).is_none();
            i += 1;
        }
        let more = i < mats.len();
        self.warm_mats = mats;
        self.warm_done = i;
        // (a scene changed since the list was made is asked about again until it is collected)
        more || warm_list_stale((self.warm_for, self.warm_spline_rev), (self.scene_key, self.spline_mats_rev))
    }

    /// A spline mesh is coming in: if it brings a material the view has not put up yet, the
    /// materials' list is to be collected again (see `spline_mats_rev`).
    pub(super) fn note_spline_materials(&mut self, mats: &[Material]) {
        if brings_new_material(&self.materials, &self.picture_alpha, mats) {
            self.spline_mats_rev += 1;
        }
    }

    /// Every material the scene draws, once each.
    fn scene_materials(&self) -> Vec<Material> {
        let mut mats: Vec<Material> = Vec::new();
        mats.push(marker_material());
        for b in self.batches.iter().chain(self.ghost_batches.iter()).chain(self.signal_batches.iter()) {
            if let Some(p) = b.model.strip_prefix("tree:") {
                mats.push(Material { texture: Some(PathBuf::from(p)), color: [1.0; 4], alpha: Alpha::Test, glow: None });
            }
            if let Some(Some(m)) = self.models.get(&b.model) {
                for (_, ms) in &m.parts {
                    mats.extend(ms.iter().cloned());
                }
            }
        }
        for e in self.splines.values() {
            mats.extend(e.materials.iter().cloned());
        }
        for c in self.chunks.values().chain(self.editor_chunks.values()) {
            mats.extend(c.materials.iter().cloned());
        }
        for g in &self.ghost_spline_meshes {
            mats.extend(g.2.iter().cloned());
        }
        // (told apart by what they name rather than by a key made for each: a map of thousands
        // of splines went through a pair of strings apiece, every time this ran)
        let mut out: Vec<Material> = Vec::with_capacity(mats.len());
        let mut seen = std::collections::HashSet::with_capacity(mats.len());
        for m in &mats {
            let key = (m.texture.as_deref(), m.glow.as_ref().map(|g| g.0.as_path()), m.alpha as u8, m.color.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
            if seen.insert(key) {
                out.push(m.clone());
            }
        }
        out
    }

    pub(super) fn sync_ground(&mut self, gpu: &Gpu, doc: &Document, assets: &mut Assets) {
        let mut roots = vec![doc.dir.clone(), doc.source.clone().unwrap_or_default()];
        roots.extend(self.roots.iter().cloned());
        // (a season's picture first: `Texture\Winter\gras.bmp` for `Texture\gras.bmp`)
        let seasons = omsi_texture::season_folders();
        let find = |rel: &str| -> Option<PathBuf> {
            let (dir, file) = rel.rsplit_once(['\\', '/']).unwrap_or(("", rel));
            let seasonal = seasons.iter().map(|s| if dir.is_empty() { format!("{s}\\{file}") } else { format!("{dir}\\{s}\\{file}") });
            for rel in seasonal.chain(std::iter::once(rel.to_string())) {
                for r in &roots {
                    if r.as_os_str().is_empty() {
                        continue;
                    }
                    let p = omsi_cfg::resolve_path(r, &rel);
                    if omsi_cfg::vfs::is_file(&p) {
                        return Some(p);
                    }
                }
            }
            None
        };
        let layers: Vec<_> = doc.global.ground_textures.iter().take(GROUND_LAYERS).collect();
        let mut key = seasons.join("|");
        let mut imgs = Vec::new();
        for g in &layers {
            let a = find(&g.texture).and_then(|p| assets.texture(&p));
            let d = find(&g.detail_texture).and_then(|p| assets.texture(&p));
            key.push_str(&format!("{}|{}|{}|{}|{:?};", g.texture, g.detail_texture, a.is_some(), d.is_some(), g.params));
            imgs.push((a, d, g.repeats(), g.detail_repeats()));
        }
        if key == self.ground_key && self.ground_bind.is_some() {
            return;
        }
        self.ground_key = key;
        let device = &gpu.device;
        let queue = &gpu.queue;
        let n = imgs.len().max(1) as u32;
        let mk_array = |size: u32, pick: &dyn Fn(usize) -> Option<omsi_texture::Image>, fallback: [u8; 4]| {
            let mips = (size as f32).log2() as u32 + 1;
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ground"),
                size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: n },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            for layer in 0..n {
                let img = pick(layer as usize).map(|i| resize(&i, size)).unwrap_or_else(|| omsi_texture::Image { width: size, height: size, rgba: fallback.iter().copied().cycle().take((size * size * 4) as usize).collect(), has_alpha: false });
                let mut level = img;
                for mip in 0..mips {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: mip, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All },
                        &level.rgba,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * level.width), rows_per_image: Some(level.height) },
                        wgpu::Extent3d { width: level.width, height: level.height, depth_or_array_layers: 1 },
                    );
                    level = crate::assets::half(&level);
                }
            }
            tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
        };
        let tex = mk_array(512, &|i| imgs.get(i).and_then(|x| x.0.as_ref()).map(|t| t.image.clone()), [96, 120, 70, 255]);
        let det = mk_array(256, &|i| imgs.get(i).and_then(|x| x.1.as_ref()).map(|t| t.image.clone()), [255, 255, 255, 255]);
        let mut u = GroundUniform { layers: [[1.0, 1.0, 0.0, 0.0]; GROUND_LAYERS], count: [imgs.len() as f32, 0.0, 0.0, 0.0] };
        for (i, x) in imgs.iter().enumerate() {
            u.layers[i] = [x.2, x.3, 0.0, 0.0];
        }
        let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("ground"), contents: bytemuck::bytes_of(&u), usage: wgpu::BufferUsages::UNIFORM });
        self.ground_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground"),
            layout: &self.ground_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&det) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.linear) },
            ],
        }));
    }
}
