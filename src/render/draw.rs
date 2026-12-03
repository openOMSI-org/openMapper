//! Drawing a frame: the globals, the sun's shadow map, the map itself and the GPU's time
//! for it.

use super::*;

impl Renderer {
    pub(super) fn globals_for(&self, cam: &Camera, aspect: f32, extras: &FrameExtras, anchor: DVec3) -> Globals {
        let vp = cam.proj(aspect) * cam.view();
        let o = cam.origin() - anchor;
        let eye = cam.eye() - cam.origin();
        let day = daylight::light(self.daytime);
        let sun = day.sun;
        let (n, f) = cam.near_far();
        let _ = n;
        let light = light_view(cam, sun, self.quality.shadow_size().max(1), self.quality.shadow_reach().max(40.0));
        let brush = extras.brush.map(|b| [(b.centre.x - anchor.x) as f32, (b.centre.y - anchor.y) as f32, b.radius, 1.0]).unwrap_or([0.0; 4]);
        let ht = extras.highlight_tile.map(|t| [t.0 as f32, t.1 as f32]).unwrap_or([1e9, 1e9]);
        Globals {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            origin: [o.x as f32, o.y as f32, o.z as f32, 0.0],
            eye: [eye.x as f32, eye.y as f32, eye.z as f32, self.time],
            sun_dir: [sun.x, sun.y, sun.z, 0.8],
            sun_color: [day.sun_color[0], day.sun_color[1], day.sun_color[2], 1.0],
            sky_top: [day.sky_top[0], day.sky_top[1], day.sky_top[2], 1.0],
            sky_horizon: [day.sky_horizon[0], day.sky_horizon[1], day.sky_horizon[2], 1.0],
            // (thick enough by the view's reach that its end is not a hard edge)
            fog: [day.fog[0], day.fog[1], day.fog[2], (1.0 / (f * 0.55)).max(1.6 / self.quality.view_distance())],
            brush,
            brush_color: extras.brush.map(|b| b.color).unwrap_or([1.0; 4]),
            grid: [tile_size() as f32, if extras.grid { 1.0 } else { 0.0 }, ht[0], ht[1]],
            light_vp: light.0.to_cols_array_2d(),
            // (z: how much night it is: the lights of objects on)
            shadow: [if self.quality.shadow_size() > 0 && day.shadows { 1.0 } else { 0.0 }, light.1, day.night, 0.0],
            light_b: [day.light_b[0], day.light_b[1], day.light_b[2], 0.0],
            light_c: [day.light_c[0], day.light_c[1], day.light_c[2], 0.0],
        }
    }

    /// The sun's shadow map: the roads and objects round the camera seen from the sun.
    fn draw_shadows(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, gl: &Globals, eye: Vec3) -> u32 {
        let mut sg = *gl;
        sg.view_proj = gl.light_vp;
        gpu.queue.write_buffer(&self.shadow_globals, 0, bytemuck::bytes_of(&sg));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.shadow_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let (Some(dynamic), Some(scene)) = (&self.instances, &self.scene_buf) else { return 0 };
        let f = Frustum::new(Mat4::from_cols_array_2d(&gl.light_vp) * Mat4::from_translation(-Vec4::from(gl.origin).truncate()));
        let mut calls = 0;
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, &self.shadow_globals_bind, &[]);
        pass.set_vertex_buffer(1, dynamic.slice(..));
        // (editor-only splines are not here: an invisible street casts no shadow)
        for c in self.chunks.values().filter(|c| !self.hide_splines && f.sees(&c.bbox)) {
            if let Some(mesh) = &c.mesh {
                calls += draw_mesh(&mut pass, &self.materials, mesh, &c.materials, Some(false), &[c.instance..c.instance + 1], &self.picture_alpha);
            }
        }
        for e in self.splines.values().filter(|e| !e.technical && !e.hidden && !e.in_chunk && f.sees(&e.bbox)) {
            if let Some(mesh) = &e.mesh {
                calls += draw_mesh(&mut pass, &self.materials, mesh, &e.materials, Some(false), &[e.instance..e.instance + 1], &self.picture_alpha);
            }
        }
        pass.set_vertex_buffer(1, scene.slice(..));
        let mut ranges = Vec::new();
        for b in &self.batches {
            if b.model == "\u{0}marker" {
                continue;
            }
            // (what casts a shadow is cut off sooner: a small one's shadow is less than it)
            b.visible(&f, eye, f32::INFINITY, self.quality.detail() * 0.5, &mut ranges);
            if ranges.is_empty() {
                continue;
            }
            if b.tree {
                let tex = b.model.strip_prefix("tree:").map(PathBuf::from);
                let m = Material { texture: tex, color: [1.0; 4], alpha: Alpha::Test, glow: None };
                calls += draw_mesh(&mut pass, &self.materials, &self.tree_mesh, std::slice::from_ref(&m), Some(false), &ranges, &self.picture_alpha);
                continue;
            }
            let Some(Some(model)) = self.models.get(&b.model).filter(|m| m.as_ref().map(|m| !m.technical).unwrap_or(false)) else { continue };
            for (mesh, mats) in &model.parts {
                calls += draw_mesh(&mut pass, &self.materials, mesh, mats, Some(false), &ranges, &self.picture_alpha);
            }
        }
        calls
    }

    /// Draw the map into the frame.
    /// `vp`: the 3D view's rectangle in pixels (x, y, width, height).
    /// What is still being put up (the MCP `shot`'s answer, when it is not complete).
    pub fn progress(&self) -> serde_json::Value {
        serde_json::json!({ "splines_built": self.splines.len(), "building": self.builder.busy(), "scene_complete": self.scene_complete, "materials_pending": self.warm_pending, "pictures_missing": self.warm_missing, "materials": self.materials.len(), "textures": self.textures.len() })
    }

    /// Whether a picture taken now shows everything: the scene cut, the models and their
    /// textures put up (the MCP `shot` waits for it).
    pub fn settled(&self, assets: &crate::assets::Assets) -> bool {
        self.scene_complete && !self.warm_pending && !self.warm_missing && assets.pending == 0
    }

    pub fn draw(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, cam: &Camera, extras: &FrameExtras, vp: [f32; 4]) {
        let aspect = vp[2] / vp[3].max(1.0);
        let gl = self.globals_for(cam, aspect, extras, self.anchor);
        gpu.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&gl));
        let t = std::time::Instant::now();
        let origin = Vec4::from(gl.origin).truncate();
        let eye = origin + Vec4::from(gl.eye).truncate();
        let shadow_calls = if self.quality.shadow_size() > 0 { self.draw_shadows(gpu, encoder, &gl, eye) } else { 0 };
        let far = self.quality.view_distance();
        let in_reach = |b: &Aabb| b.distance(eye) <= far;
        self.profile.count("shadow draws", shadow_calls);
        let f = Frustum::new(Mat4::from_cols_array_2d(&gl.view_proj) * Mat4::from_translation(-origin));
        let mut calls = 0u32;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                // (without edge smoothing straight into the frame)
                view: if gpu.samples > 1 { &gpu.msaa } else { target },
                depth_slice: None,
                resolve_target: (gpu.samples > 1).then_some(target),
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.6, g: 0.7, b: 0.8, a: 1.0 }), store: if gpu.samples > 1 { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store } },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &gpu.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(vp[0], vp[1], vp[2], vp[3], 0.0, 1.0);
        pass.set_bind_group(0, &self.globals_bind, &[]);
        // ground
        if let Some(ground) = &self.ground_bind {
            pass.set_pipeline(&self.terrain_pipeline);
            pass.set_bind_group(2, ground, &[]);
            pass.set_index_buffer(self.terrain_index.slice(..), wgpu::IndexFormat::Uint32);
            for t in self.tiles.values().filter(|t| f.sees(&t.bbox) && in_reach(&t.bbox)) {
                pass.set_bind_group(1, &t.bind, &[]);
                match &t.fitted {
                    Some((vb, ib, n)) => {
                        pass.set_vertex_buffer(0, vb.slice(..));
                        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..*n, 0, 0..1);
                        pass.set_index_buffer(self.terrain_index.slice(..), wgpu::IndexFormat::Uint32);
                    }
                    None => {
                        pass.set_vertex_buffer(0, t.vb.slice(..));
                        pass.draw_indexed(0..self.terrain_index_count, 0, 0..1);
                    }
                }
                calls += 1;
            }
            for t in self.tiles.values().filter(|t| f.sees(&t.bbox) && in_reach(&t.bbox)) {
                if let Some((vb, ib, n)) = &t.walls {
                    pass.set_bind_group(1, &t.bind, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*n, 0, 0..1);
                    calls += 1;
                }
            }
        }
        let (Some(dynamic), Some(scene)) = (&self.instances, &self.scene_buf) else { return };
        // what is in view, the same for both layers
        let mut splines: Vec<(&GpuMesh, &Vec<Material>, u32)> = self.chunks.values().filter(|c| !self.hide_splines && f.sees(&c.bbox) && in_reach(&c.bbox)).filter_map(|c| c.mesh.as_ref().map(|m| (m, &c.materials, c.instance))).collect();
        if editor_splines_shown(extras) && !self.hide_splines {
            splines.extend(self.editor_chunks.values().filter(|c| f.sees(&c.bbox) && in_reach(&c.bbox)).filter_map(|c| c.mesh.as_ref().map(|m| (m, &c.materials, c.instance))));
        }
        splines.extend(self.splines.values().filter(|e| !e.hidden && !e.in_chunk && f.sees(&e.bbox) && in_reach(&e.bbox)).filter_map(|e| e.mesh.as_ref().map(|m| (m, &e.materials, e.instance))));
        let mut visible: Vec<(&Batch, Vec<std::ops::Range<u32>>, bool)> = Vec::new();
        for b in &self.batches {
            let mut ranges = Vec::new();
            b.visible(&f, eye, far, self.quality.detail(), &mut ranges);
            if !ranges.is_empty() {
                visible.push((b, ranges, false));
            }
        }
        for b in &self.ghost_batches {
            visible.push((b, vec![b.first..b.first + b.count], true));
        }
        // (the signal heads' lenses: drawn from the buffer that changes every frame)
        for b in &self.signal_batches {
            let mut ranges = Vec::new();
            b.visible(&f, eye, far, self.quality.detail(), &mut ranges);
            if !ranges.is_empty() {
                visible.push((b, ranges, true));
            }
        }
        let mut instances_drawn = 0;
        let mut spline_calls = 0;
        for (_, r, _) in &visible {
            instances_drawn += r.iter().map(|r| r.len() as u32).sum::<u32>();
        }
        for blend in [false, true] {
            // splines
            pass.set_vertex_buffer(1, dynamic.slice(..));
            let mut spline_set: Option<bool> = None;
            for &(mesh, mats, i) in &splines {
                self.set_spline_pipeline(&mut pass, mesh.one_sided, blend, &mut spline_set);
                let n = draw_mesh(&mut pass, &self.materials, mesh, mats, Some(blend), &[i..i + 1], &self.picture_alpha);
                calls += n;
                spline_calls += n;
            }
            // objects
            let mut culled: Option<bool> = None;
            let mut bound_dynamic = true;
            for (b, ranges, ghost) in &visible {
                if *ghost != bound_dynamic {
                    pass.set_vertex_buffer(1, if *ghost { dynamic.slice(..) } else { scene.slice(..) });
                    bound_dynamic = *ghost;
                }
                if b.model == "\u{0}marker" {
                    if !blend {
                        self.set_object_pipeline(&mut pass, false, blend, &mut culled);
                        let m = marker_material();
                        calls += draw_mesh(&mut pass, &self.materials, &self.marker, std::slice::from_ref(&m), None, ranges, &self.picture_alpha);
                    }
                    continue;
                }
                if b.tree {
                    // (the tree's texture is the batch: "tree:<path>")
                    if !blend {
                        self.set_object_pipeline(&mut pass, false, blend, &mut culled);
                        let tex = b.model.strip_prefix("tree:").map(PathBuf::from);
                        let m = Material { texture: tex, color: [1.0; 4], alpha: Alpha::Test, glow: None };
                        calls += draw_mesh(&mut pass, &self.materials, &self.tree_mesh, std::slice::from_ref(&m), None, ranges, &self.picture_alpha);
                    }
                    continue;
                }
                let Some(Some(model)) = self.models.get(&b.model) else { continue };
                for (mesh, mats) in &model.parts {
                    self.set_object_pipeline(&mut pass, mesh.one_sided, blend, &mut culled);
                    calls += draw_mesh(&mut pass, &self.materials, mesh, mats, Some(blend), ranges, &self.picture_alpha);
                }
            }
            if !blend {
                pass.set_pipeline(&self.sky_pipeline);
                pass.draw(0..3, 0..1);
            }
        }
        // the road being drawn, see-through over the ground
        if !self.ghost_spline_meshes.is_empty() {
            pass.set_pipeline(&self.ghost_pipeline);
            pass.set_vertex_buffer(1, dynamic.slice(..));
            for g in &self.ghost_spline_meshes {
                let Some(mesh) = &g.1 else { continue };
                calls += draw_mesh(&mut pass, &self.materials, mesh, &g.2, None, &[g.3..g.3 + 1], &self.picture_alpha);
            }
        }
        if let Some((b, n)) = &self.solid_buf {
            pass.set_pipeline(&self.solid_pipeline);
            pass.set_vertex_buffer(0, b.slice(..));
            pass.draw(0..*n, 0..1);
        }
        if let Some((b, n)) = &self.overlay_depth_buf {
            pass.set_pipeline(&self.overlay_depth_pipeline);
            pass.set_vertex_buffer(0, b.slice(..));
            pass.draw(0..*n, 0..1);
        }
        if let Some((b, n)) = &self.overlay_buf {
            pass.set_pipeline(&self.overlay_pipeline);
            pass.set_vertex_buffer(0, b.slice(..));
            pass.draw(0..*n, 0..1);
        }
        drop(pass);
        self.profile.count("draws", calls);
        self.profile.count("instances drawn", instances_drawn);
        self.profile.count("spline draws", spline_calls);
        self.profile.add("draw", profile::ms(t));
    }

    /// The GPU's time for the view, drawn once more into a picture of its own and waited
    /// for (`OPENMAPPER_PROFILE=gpu`).
    pub fn time_gpu(&mut self, gpu: &Gpu, cam: &Camera, extras: &FrameExtras, vp: [f32; 4]) {
        let (w, h) = (gpu.config.width, gpu.config.height);
        if self.gpu_target.as_ref().map(|t| (t.width(), t.height()) != (w, h)).unwrap_or(true) {
            self.gpu_target = Some(gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("gpu timing"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: gpu.scene_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }));
        }
        let view = self.gpu_target.as_ref().unwrap().create_view(&Default::default());
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let t = std::time::Instant::now();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.draw(gpu, &mut enc, &view, cam, extras, vp);
        gpu.queue.submit([enc.finish()]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        self.profile.add("gpu view", profile::ms(t));
    }
}
