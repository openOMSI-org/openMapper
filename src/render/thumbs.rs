//! The catalogue's pictures: an object's model rendered small, a few per frame.

use super::*;

impl Renderer {
    /// Render up to `budget` pictures for the catalogue (objects whose model and textures
    /// are there).
    pub fn render_thumbs(&mut self, gpu: &Gpu, egui_r: &mut egui_wgpu::Renderer, assets: &mut Assets, wanted: &[(String, bool)], budget: usize) {
        let mut done = 0;
        for (rel, is_spline) in wanted {
            if done >= budget {
                break;
            }
            let key = rel.to_lowercase();
            if self.thumbs.contains_key(&key) {
                continue;
            }
            let device = &gpu.device;
            let queue = &gpu.queue;
            // what to draw: (meshes with materials, bounds)
            let (parts, lo, hi): (Vec<(GpuMesh, Vec<Material>)>, Vec3, Vec3) = if *is_spline {
                let Some(m) = assets.spline(rel) else {
                    if matches!(assets.splines.get(&key), Some(crate::assets::Slot::Failed)) {
                        self.thumbs.insert(key, None);
                    }
                    continue;
                };
                let s = MapSpline { file: rel.clone(), length: 14.0, heading: 0.0, ..Default::default() };
                let Some(mesh) = build_spline(&m, &s, DVec2::ZERO) else {
                    self.thumbs.insert(key, None);
                    continue;
                };
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for p in &mesh.positions {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
                (vec![(upload_mesh(device, &mesh), m.materials.clone())], lo, hi)
            } else {
                let Some(m) = assets.object(rel) else {
                    if assets.object_failed(rel) {
                        self.thumbs.insert(key, None);
                    }
                    continue;
                };
                if m.parts.is_empty() {
                    self.thumbs.insert(key, None);
                    continue;
                }
                (m.parts.iter().map(|p| (upload_mesh(device, &p.mesh), p.materials.clone())).collect(), m.lo, m.hi)
            };
            // every texture must be there before the picture is taken
            let mut ready = true;
            for (_, mats) in &parts {
                for mat in mats {
                    if self.material(device, queue, assets, mat).is_none() {
                        ready = false;
                    }
                }
            }
            if !ready {
                continue;
            }
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("thumb"),
                size: wgpu::Extent3d { width: THUMB, height: THUMB, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            // a camera that frames the bounds from the front right, a little from above
            let centre = (lo + hi) * 0.5;
            let radius = ((hi - lo).length() * 0.5).max(0.5);
            let mut cam = Camera::default();
            let target = centre.as_dvec3();
            // (three quarters from the front, from high enough that a flat roof still shows)
            cam.yaw = if *is_spline { 35.0 } else { 215.0 };
            cam.pitch = if *is_spline { 38.0 } else { 24.0 };
            cam.fov_y = 35f32.to_radians();
            let dist = radius as f64 / (cam.fov_y as f64 * 0.5).sin() * 1.02;
            cam.jump_to(target, dist);
            cam.update(10.0);
            // (closer until its corners, as seen, fill the picture: a long low building is
            // small inside the sphere round it)
            let corners: Vec<Vec3> = (0..8).map(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })).collect();
            for _ in 0..4 {
                let vp = cam.proj(1.0) * cam.view();
                let o = cam.origin().as_vec3();
                let (mut mn, mut mx) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
                for c in &corners {
                    let p = vp * (*c - o).extend(1.0);
                    if p.w <= 1e-4 {
                        continue;
                    }
                    let q = glam::Vec2::new(p.x / p.w, p.y / p.w);
                    mn = mn.min(q);
                    mx = mx.max(q);
                }
                if mn.x > mx.x {
                    break;
                }
                // centre what is seen, then fill 90 % of the picture
                let mid = (mn + mx) * 0.5;
                let span = (mx - mn).max_element().max(1e-3);
                let (_, r, u) = { let f = (target - cam.eye()).normalize(); let r = f.cross(DVec3::Z).normalize_or(DVec3::X); (f, r, r.cross(f)) };
                let half_h = cam.distance * (cam.fov_y as f64 * 0.5).tan();
                let shifted = cam.target + r * (mid.x as f64 * half_h) + u * (mid.y as f64 * half_h);
                let d = cam.distance * (span as f64 / 1.8);
                cam.jump_to(shifted, d.max(0.3));
                cam.update(10.0);
            }
            let mut gl = self.globals_for(&cam, 1.0, &FrameExtras::default(), DVec3::ZERO);
            gl.fog[3] = 0.0;
            gl.shadow[0] = 0.0;
            // (a studio light: the key light from over the camera's left shoulder, the shade
            // filled well, so the side shown is lit whatever the map's sun does)
            let toward_eye = (cam.eye() - target).as_vec3().normalize_or(Vec3::Z);
            let left = Vec3::Z.cross(toward_eye).normalize_or(Vec3::X);
            let light = (toward_eye + Vec3::Z * 0.8 + left * 0.5).normalize();
            gl.sun_dir = [light.x, light.y, light.z, 1.0];
            gl.sun_color = [1.5, 1.47, 1.4, 1.0];
            gl.light_b = [0.45, 0.47, 0.52, 0.0];
            gl.light_c = [0.95, 0.95, 0.98, 0.0];
            queue.write_buffer(&self.thumb_globals, 0, bytemuck::bytes_of(&gl));
            let inst = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("thumb inst"), contents: bytemuck::bytes_of(&Instance::new(Mat4::IDENTITY, [0.0; 4])), usage: wgpu::BufferUsages::VERTEX });
            let mut enc = device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("thumb"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.thumb_depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.thumb_globals_bind, &[]);
                pass.set_vertex_buffer(1, inst.slice(..));
                for blend in [false, true] {
                    pass.set_pipeline(if blend { &self.thumb_blend } else { &self.thumb_opaque });
                    for (mesh, mats) in &parts {
                        pass.set_vertex_buffer(0, mesh.vb.slice(..));
                        pass.set_index_buffer(mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
                        for &(first, count, slot) in &mesh.ranges {
                            let Some(m) = mats.get(slot as usize) else { continue };
                            if (m.alpha == Alpha::Blend) != blend {
                                continue;
                            }
                            let Some(bg) = self.materials.get(&mat_key(m)) else { continue };
                            pass.set_bind_group(1, bg, &[]);
                            pass.draw_indexed(first..first + count, 0, 0..1);
                        }
                    }
                }
                let _ = &self.thumb_sky;
            }
            queue.submit([enc.finish()]);
            // OPENMAPPER_THUMBS=<folder>: the pictures saved too (checks without a person at the screen)
            if let Some(dir) = std::env::var_os("OPENMAPPER_THUMBS") {
                let name: String = key.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                if let Ok(img) = read_texture(gpu, &tex) {
                    let _ = img.save(std::path::Path::new(&dir).join(format!("{name}.png")));
                }
            }
            let id = egui_r.register_native_texture(device, &view, wgpu::FilterMode::Linear);
            self.thumbs.insert(key, Some(Thumb { id, _tex: tex }));
            done += 1;
        }
    }
}
