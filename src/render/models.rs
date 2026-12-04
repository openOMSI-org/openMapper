//! Materials and models put up on the GPU: an object's model (with its labels' text, its
//! signal lenses) and the bind group of each material, made when first drawn.

use super::*;

impl Renderer {
    /// A material's bind group (None while its texture loads).
    pub(super) fn material(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, assets: &mut Assets, m: &Material) -> Option<&wgpu::BindGroup> {
        // (a picture that cannot be read: the part is drawn in its colour, not left out;
        // the glow one at night the same way, one that cannot be read: no glow)
        let readable = m.texture.as_ref().filter(|p| !assets.texture_failed(p)).cloned();
        let glow_path = m.glow.as_ref().filter(|g| !assets.texture_failed(&g.0)).map(|g| g.0.clone());
        // (the pictures are read before the mode is chosen: the picture itself decides it. A
        // cut-out one — every texel clear or solid, only the antialiased outline between — is
        // what the parked buses and vans of the maps are painted on)
        if let Some(p) = &readable {
            if !self.textures.contains_key(p) {
                let img = assets.texture(p)?;
                let mode = crate::models::alpha_of_pixels(img.image.rgba.chunks_exact(4).map(|q| q[3]));
                let alpha = match mode {
                    0 => Alpha::Opaque,
                    1 => Alpha::Test,
                    _ => Alpha::Blend,
                };
                self.picture_alpha.insert(p.clone(), alpha);
                let albedo = upload_image(device, queue, &img.image, true);
                let normal = img.normal.as_ref().map(|n| upload_image(device, queue, n, false));
                let orm = img.orm.as_ref().map(|n| upload_image(device, queue, n, false));
                self.textures.insert(p.clone(), GpuTexture { albedo, normal, orm, flags: img.pbr_flags });
            }
        }
        if let Some(p) = &glow_path {
            if !self.textures.contains_key(p) {
                let img = assets.texture(p)?;
                let albedo = upload_image(device, queue, &img.image, true);
                self.textures.insert(p.clone(), GpuTexture { albedo, normal: None, orm: None, flags: [0.0; 4] });
            }
        }
        // (a `[matl_alpha] 2` slot showing a picture that is opaque or cut out is drawn that
        // way, as Omsi.exe draws it: its solid part writes depth, so what is drawn after it
        // cannot come over the paint)
        let alpha = effective_alpha(m, &self.picture_alpha);
        let key = mat_key_with(m, alpha);
        if !self.materials.contains_key(&key) {
            let mut flags = [0.0f32; 4];
            let mut has_tex = 0.0;
            if readable.is_some() {
                has_tex = 1.0;
            }
            let t = readable.as_ref().and_then(|p| self.textures.get(p));
            if let Some(t) = t {
                flags = t.flags;
                if t.normal.is_none() {
                    flags[0] = 0.0;
                }
                if t.orm.is_none() {
                    flags[1] = 0.0;
                    flags[2] = 0.0;
                    flags[3] = 0.0;
                }
            }
            // (a blended colour keeps its own opacity: the water without a picture)
            let color = if has_tex > 0.0 { [1.0, 1.0, 1.0, m.color[3].max(0.0)] } else { [m.color[0], m.color[1], m.color[2], if alpha == Alpha::Blend { m.color[3] } else { 1.0 }] };
            let glow_mode = match glow_path.as_ref().filter(|p| self.textures.contains_key(*p)) {
                Some(_) => match m.glow.as_ref().map(|g| g.1) {
                    Some(true) => 1.0,
                    _ => 2.0,
                },
                None => 0.0,
            };
            let u = MatUniform { color, mode: [key.alpha as f32, has_tex, 1.0, glow_mode], pbr: flags };
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("material"), contents: bytemuck::bytes_of(&u), usage: wgpu::BufferUsages::UNIFORM });
            let albedo = t.map(|t| &t.albedo).unwrap_or(&self.white);
            let normal = t.and_then(|t| t.normal.as_ref()).unwrap_or(&self.flat_normal);
            let orm = t.and_then(|t| t.orm.as_ref()).unwrap_or(&self.default_orm);
            let glow = glow_path.as_ref().and_then(|p| self.textures.get(p)).map(|t| &t.albedo).unwrap_or(&self.white);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material"),
                layout: &self.mat_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(albedo) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(normal) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(orm) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.linear) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(glow) },
                ],
            });
            self.materials.insert(key.clone(), bg);
        }
        self.materials.get(&key)
    }

    pub(super) fn model(&mut self, device: &wgpu::Device, key: &str, m: &ObjectModel) {
        if self.models.contains_key(key) {
            return;
        }
        // (a signal head's lenses wait for the crossing's program: dark until then)
        let parts = m.parts.iter().filter(|p| p.lamp().is_none()).map(|p| (upload_mesh(device, &p.mesh), p.materials.clone())).collect::<Vec<_>>();
        self.models.insert(key.to_string(), Some(GpuModel { parts, technical: m.technical || m.editor_parts }));
    }

    /// The model as an object with these labels shows it: one with text textures gets a
    /// copy of its own per text, the text drawn into those slots, and one whose label picks a
    /// picture (`[matl_freetex]`) gets the picture it names. Returns the model's key.
    pub(super) fn model_with_labels(&mut self, device: &wgpu::Device, key: &str, m: &ObjectModel, labels: &[String], assets: &Assets) -> String {
        if m.texts.is_empty() || m.parts.iter().all(|p| p.texts.is_empty()) {
            // (no text: a picture picked by a label is still a model of its own per picture)
            if m.parts.iter().all(|p| p.freetex.is_empty()) {
                self.model(device, key, m);
                return key.to_string();
            }
        }
        let shown: Vec<&str> = m.texts.iter().map(|tt| crate::texts::label_of(tt).and_then(|i| labels.get(i)).map(String::as_str).unwrap_or("")).collect();
        // (the pictures the map's labels pick, resolved once per label value)
        let picked: Vec<(&str, Option<PathBuf>)> = m
            .parts
            .iter()
            .flat_map(|p| p.freetex.iter())
            .filter_map(|&(_, i)| labels.get(i).map(String::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|name| (name, assets.freetex_texture(key, name))))
            .collect();
        let key = if picked.is_empty() {
            format!("{key}\u{1}{}", shown.join("\u{1}"))
        } else {
            format!("{key}\u{1}{}\u{2}{}", shown.join("\u{1}"), picked.iter().map(|(n, _)| *n).collect::<Vec<_>>().join("\u{1}"))
        };
        if !self.models.contains_key(&key) {
            // (a signal head's lenses wait for the crossing's program: dark until then)
            let parts = m
                .parts
                .iter()
                .filter(|p| p.lamp().is_none())
                .map(|p| {
                    let mut mats = p.materials.clone();
                    for &(slot, t) in &p.texts {
                        if let Some(mat) = mats.get_mut(slot) {
                            mat.texture = Some(crate::texts::path(&m.texts[t], shown[t]));
                            // (the text's ground is clear: only the letters show)
                            if mat.alpha == Alpha::Opaque {
                                mat.alpha = Alpha::Blend;
                            }
                            mat.color[3] = 1.0;
                        }
                    }
                    // (a slot whose picture the placement's label names: the picture replaces
                    // the slot's own; an empty label or one naming nothing leaves it, as in
                    // Omsi.exe)
                    for &(slot, i) in &p.freetex {
                        let Some(name) = labels.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) else { continue };
                        let Some(path) = picked.iter().find(|(n, _)| *n == name).and_then(|(_, p)| p.clone()) else {
                            log::debug!("freetex: \"{name}\" is nowhere near {key}");
                            continue;
                        };
                        if let Some(mat) = mats.get_mut(slot) {
                            mat.texture = Some(path);
                        }
                    }
                    (upload_mesh(device, &p.mesh), mats)
                })
                .collect();
            self.models.insert(key.clone(), Some(GpuModel { parts, technical: m.technical || m.editor_parts }));
        }
        key
    }

    /// One lens of a signal head as a model of its own, keyed by its place among the head's
    /// parts: the frame that lights it draws the instance, the head's body being drawn with the
    /// map's objects (its lens meshes have no text of their own, so the head's labels need not
    /// be laid over them).
    pub(super) fn lens_model(&mut self, device: &wgpu::Device, key: &str, m: &ObjectModel, part: usize) -> String {
        let key = format!("{key}\u{3}{part}");
        if !self.models.contains_key(&key) {
            let parts = m.parts.get(part).map(|p| vec![(upload_mesh(device, &p.mesh), p.materials.clone())]).unwrap_or_default();
            self.models.insert(key.clone(), Some(GpuModel { parts, technical: m.technical || m.editor_parts }));
            // (a lamp's own picture and glow are warmed before it is drawn)
            self.warm_pending = true;
        }
        key
    }

    /// The map's signal heads, their programs and the models their lenses are cut from,
    /// gathered when the scene is made over (the lenses themselves are lit every frame, as the
    /// clock runs the programs).
    pub(super) fn gather_heads(&mut self, device: &wgpu::Device, doc: &Document, assets: &mut Assets, disp: &[(TileKey, Arc<omsi_map::Tile>)], extras: &FrameExtras, anchor: DVec3) -> Vec<Head> {
        let mut heads = Vec::new();
        let rows = crate::place::row_index(doc);
        for (k, t) in disp {
            let mut parents: HashMap<i64, (Pose, Arc<ObjectModel>)> = HashMap::new();
            for o in &t.objects {
                let Some(model) = assets.object(&o.file) else { continue };
                let pose = Pose::of_object(doc.object_world(*k, o, model.abs_height), o.rot);
                if let Some(h) = self.head_of(device, doc, assets, *k, o, pose.matrix_from(anchor), model.clone(), extras) {
                    heads.push(h);
                }
                parents.insert(o.id, (pose, model));
            }
            // (a head laid along a road: the same program lights it, at each copy)
            let org = tile_origin(*k);
            for a in t.spline_attachments.iter().filter(|_| !extras.hide[1]) {
                let Some(model) = assets.object(&a.file) else { continue };
                if !model.light_head {
                    continue;
                }
                let o = omsi_map::MapObject { file: a.file.clone(), id: a.id, extra: a.strings.clone(), var_parent: a.var_parent, ..Default::default() };
                for ro in crate::place::row_objects(a, &t.splines, org, &rows) {
                    if let Some(mut h) = self.head_of(device, doc, assets, *k, &o, ro.pose.matrix_from(anchor), model.clone(), extras) {
                        h.sel = Sel::Attached(*k, a.id);
                        heads.push(h);
                    }
                }
            }
            // (a head hanging on a pole of its tile, as its body is drawn)
            for o in &t.attach_objects {
                let Some(model) = assets.object(&o.file) else { continue };
                let Some((parent, pmodel)) = o.parent_id.and_then(|p| parents.get(&p)).cloned() else { continue };
                let attach = pmodel.attachments.get(o.attach_index).copied().unwrap_or(Mat4::IDENTITY);
                let pose = parent.attached(&attach, omsi_geometry::map_rotation(o.rot));
                if let Some(h) = self.head_of(device, doc, assets, *k, o, pose.matrix_from(anchor), model, extras) {
                    heads.push(h);
                }
            }
        }
        heads
    }

    /// A signal head, where it stands and the model its lenses are cut from: None for an
    /// object that is no head, or one the view leaves out.
    #[allow(clippy::too_many_arguments)]
    fn head_of(&mut self, device: &wgpu::Device, doc: &Document, assets: &mut Assets, k: TileKey, o: &omsi_map::MapObject, mat: Mat4, model: Arc<ObjectModel>, extras: &FrameExtras) -> Option<Head> {
        if !model.light_head || model.technical && !extras.show_technical || hidden_layer(&model, extras) {
            return None;
        }
        let key = self.model_with_labels(device, &o.file.to_lowercase(), &model, &o.extra, assets);
        let scale = mat.x_axis.truncate().length().max(mat.y_axis.truncate().length()).max(mat.z_axis.truncate().length());
        let program = o.var_parent.and_then(|p| crate::selection::file_by_id(doc, p)).and_then(|f| assets.object(&f));
        let light = o.extra.first().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        let radius = (model.centre().length() + model.radius()) * scale;
        Some(Head { key, model, program, light, mat, radius, sel: Sel::Object(k, o.id) })
    }
}
