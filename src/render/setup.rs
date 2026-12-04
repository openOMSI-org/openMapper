//! Making the renderer: its pipelines, bind group layouts, samplers and the buffers every
//! frame writes into.

use super::*;

impl Renderer {
    pub fn new(gpu: &Gpu, quality: quality::Quality) -> Renderer {
        let device = &gpu.device;
        let samples = gpu.samples;
        let queue = &gpu.queue;
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                uniform_entry(0),
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison), count: None },
            ],
        });
        let depth_texture = |label: &str, size: u32| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: DEPTH,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let shadow_view = depth_texture("shadow map", quality.shadow_size().max(1));
        // (bound where no shadow is wanted: thumbnails, and the shadow pass itself)
        let no_shadow = depth_texture("no shadow", 1);
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let mk_globals = |shadow: &wgpu::TextureView| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some("globals"), size: std::mem::size_of::<Globals>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("globals"),
                layout: &globals_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: b.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shadow) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&compare) },
                ],
            });
            (b, bg)
        };
        let (globals, globals_bind) = mk_globals(&shadow_view);
        let (thumb_globals, thumb_globals_bind) = mk_globals(&no_shadow);
        let (shadow_globals, shadow_globals_bind) = mk_globals(&no_shadow);
        let tile_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tile"),
            entries: &[uniform_entry(0), texture_entry(1, wgpu::TextureViewDimension::D2Array), sampler_entry(3), texture_entry(4, wgpu::TextureViewDimension::D2), texture_entry(5, wgpu::TextureViewDimension::D2), sampler_entry(6)],
        });
        let ground_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground"),
            entries: &[uniform_entry(0), texture_entry(1, wgpu::TextureViewDimension::D2Array), texture_entry(2, wgpu::TextureViewDimension::D2Array), sampler_entry(3)],
        });
        let mat_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[uniform_entry(0), texture_entry(1, wgpu::TextureViewDimension::D2), texture_entry(2, wgpu::TextureViewDimension::D2), texture_entry(3, wgpu::TextureViewDimension::D2), sampler_entry(4), texture_entry(5, wgpu::TextureViewDimension::D2)],
        });
        let format = gpu.scene_format;
        let terrain_sh = shader(device, "terrain", include_str!("terrain.wgsl"));
        let mesh_sh = shader(device, "mesh", include_str!("mesh.wgsl"));
        let sky_sh = shader(device, "sky", include_str!("sky.wgsl"));
        let overlay_sh = shader(device, "overlay", include_str!("overlay.wgsl"));

        let terrain_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("terrain"), bind_group_layouts: &[Some(&globals_layout), Some(&tile_layout), Some(&ground_layout)], immediate_size: 0 });
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("mesh"), bind_group_layouts: &[Some(&globals_layout), Some(&mat_layout)], immediate_size: 0 });
        let global_only = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("globals only"), bind_group_layouts: &[Some(&globals_layout)], immediate_size: 0 });

        let depth = |write: bool, bias: i32| {
            Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                // (reversed depth: nearer is greater, and a bias towards the eye is positive)
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: bias, slope_scale: if bias != 0 { 1.5 } else { 0.0 }, clamp: 0.0 },
            })
        };
        let blend_alpha = Some(wgpu::BlendState::ALPHA_BLENDING);
        let terrain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&terrain_layout),
            vertex: wgpu::VertexState {
                module: &terrain_sh,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<TerrainVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3] }],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: depth(true, 0),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState { module: &terrain_sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
            multiview_mask: None,
            cache: None,
        });
        let mesh_pipeline_with = |label: &str, fmt: wgpu::TextureFormat, samples: u32, blend: Option<wgpu::BlendState>, write: bool, bias: i32, cull: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&mesh_layout),
                vertex: wgpu::VertexState { module: &mesh_sh, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &mesh_layouts() },
                // (as openOMSI's `one_sided_primitive`: the visible side of an object's face
                // arrives clockwise)
                primitive: wgpu::PrimitiveState { cull_mode: cull.then_some(wgpu::Face::Back), front_face: if cull { wgpu::FrontFace::Cw } else { wgpu::FrontFace::Ccw }, ..Default::default() },
                depth_stencil: depth(write, bias),
                multisample: wgpu::MultisampleState { count: samples, alpha_to_coverage_enabled: false, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module: &mesh_sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: fmt, blend, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mesh_pipeline = |label: &str, fmt: wgpu::TextureFormat, samples: u32, blend: Option<wgpu::BlendState>, write: bool, bias: i32| mesh_pipeline_with(label, fmt, samples, blend, write, bias, false);
        // the sun's view: depth only, sloped faces pushed back against acne
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&mesh_layout),
            vertex: wgpu::VertexState { module: &mesh_sh, entry_point: Some("vs_shadow"), compilation_options: Default::default(), buffers: &mesh_layouts() },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &mesh_sh, entry_point: Some("fs_shadow"), compilation_options: Default::default(), targets: &[] }),
            multiview_mask: None,
            cache: None,
        });
        let thumb_fmt = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mesh_opaque = mesh_pipeline("mesh", format, samples, None, true, 0);
        let mesh_blend = mesh_pipeline("mesh blend", format, samples, blend_alpha, false, 0);
        let mesh_opaque_cull = mesh_pipeline_with("mesh culled", format, samples, None, true, 0, true);
        let mesh_blend_cull = mesh_pipeline_with("mesh blend culled", format, samples, blend_alpha, false, 0, true);
        // the road being drawn: over everything (the ground is shaped to it only once built)
        let ghost_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ghost"),
            layout: Some(&mesh_layout),
            vertex: wgpu::VertexState { module: &mesh_sh, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &mesh_layouts() },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Always), stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState { module: &mesh_sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: blend_alpha, write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let spline_opaque = mesh_pipeline("spline", format, samples, None, true, 0);
        let spline_blend = mesh_pipeline("spline blend", format, samples, blend_alpha, false, 0);
        let spline_opaque_cull = mesh_pipeline_with("spline culled", format, samples, None, true, 0, true);
        let spline_blend_cull = mesh_pipeline_with("spline blend culled", format, samples, blend_alpha, false, 0, true);
        let thumb_opaque = mesh_pipeline("thumb", thumb_fmt, 1, None, true, 0);
        let thumb_blend = mesh_pipeline("thumb blend", thumb_fmt, 1, blend_alpha, false, 0);
        let sky = |fmt: wgpu::TextureFormat, samples: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sky"),
                layout: Some(&global_only),
                vertex: wgpu::VertexState { module: &sky_sh, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module: &sky_sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(fmt.into())] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sky_pipeline = sky(format, samples);
        // (reversed depth: what is nearer has the greater depth)
        let overlay_with = |label: &str, write: bool, compare: wgpu::CompareFunction| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&global_only),
                vertex: wgpu::VertexState {
                    module: &overlay_sh,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<OverlayVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4] }],
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(compare), stencil: Default::default(), bias: Default::default() }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module: &overlay_sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: blend_alpha, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let solid_pipeline = overlay_with("solid", true, wgpu::CompareFunction::GreaterEqual);
        let overlay_depth_pipeline = overlay_with("overlay with depth", false, wgpu::CompareFunction::GreaterEqual);
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&global_only),
            vertex: wgpu::VertexState {
                module: &overlay_sh,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<OverlayVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4] }],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Always), stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState { module: &overlay_sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: blend_alpha, write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });

        // one index list serves every tile (61 × 61 samples, split as OMSI splits its cells)
        let n = TERRAIN_SAMPLES as u32;
        let mut idx: Vec<u32> = Vec::new();
        for j in 0..n - 1 {
            for i in 0..n - 1 {
                let a = j * n + i;
                let b = a + 1;
                let c = a + n;
                let d = c + 1;
                idx.extend_from_slice(&[a, d, c, a, b, d]);
            }
        }
        let terrain_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("terrain ib"), contents: bytemuck::cast_slice(&idx), usage: wgpu::BufferUsages::INDEX });
        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let mask_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mask"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = solid_texture(device, queue, [255, 255, 255, 255], true);
        let flat_normal = solid_texture(device, queue, [128, 128, 255, 255], false);
        let default_orm = solid_texture(device, queue, [255, 200, 0, 255], false);
        let zero_mask = {
            let t = device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("zero mask"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &[0, 0, 0, 0],
            );
            t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
        };
        let uncut = solid_texture(device, queue, [255; 4], false);
        let tree_mesh = upload_mesh(device, &crate::assets::tree_mesh());
        let marker = upload_mesh(device, &marker_mesh());
        let thumb_depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("thumb depth"),
                size: wgpu::Extent3d { width: THUMB, height: THUMB, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        Renderer {
            hide_splines: false,
            globals,
            globals_bind,
            thumb_globals,
            thumb_globals_bind,
            shadow_view,
            shadow_globals,
            shadow_globals_bind,
            shadow_pipeline,
            tile_layout,
            ground_layout,
            mat_layout,
            terrain_pipeline,
            mesh_opaque,
            mesh_blend,
            mesh_opaque_cull,
            mesh_blend_cull,
            spline_opaque,
            ghost_pipeline,
            spline_blend,
            spline_opaque_cull,
            spline_blend_cull,
            thumb_opaque,
            thumb_blend,
            sky_pipeline,
            overlay_pipeline,
            overlay_buf: None,
            solid_pipeline,
            solid_buf: None,
            overlay_depth_pipeline,
            overlay_depth_buf: None,
            terrain_index,
            terrain_index_count: idx.len() as u32,
            tiles: HashMap::new(),
            live: None,
            live_rev: 0,
            ground_bind: None,
            ground_key: String::new(),
            linear,
            mask_sampler,
            imagery: imagery::Imagery::new(gpu),
            white,
            flat_normal,
            default_orm,
            zero_mask,
            uncut,
            textures: HashMap::new(),
            materials: HashMap::new(),
            picture_alpha: HashMap::new(),
            models: HashMap::new(),
            tree_mesh,
            marker,
            instances: None,
            cached_scene: Vec::new(),
            scene_buf: None,
            scene_by_sel: HashMap::new(),
            tile_groups: HashMap::new(),
            asset_epoch: 0,
            assets_seen: (0, 0),
            assets_seen_at: std::time::Instant::now(),
            tinted: Vec::new(),
            resized: Vec::new(),
            resized_orig: HashMap::new(),
            dyn_last: Vec::new(),
            blank: Instance::new(Mat4::IDENTITY, [0.0; 4]),
            warm_pending: true,
            warm_seen_pending: 0,
            warm_seen_arrived: 0,
            scene_complete: false,
            anchor: DVec3::ZERO,
            anchor_for: 0,
            anchored: false,
            display: HashMap::new(),
            roots: Vec::new(),
            batches: Vec::new(),
            ghost_batches: Vec::new(),
            signal_batches: Vec::new(),
            signal_heads: Vec::new(),
            scene_key: 0,
            scene_terrain_key: 0,
            scene_terrain_at: std::time::Instant::now(),
            daytime: None,
            splines: HashMap::new(),
            spline_hashes: HashMap::new(),
            warm_mats: Vec::new(),
            warm_for: 0,
            spline_mats_rev: 0,
            warm_spline_rev: 0,
            warm_done: 0,
            warm_missing: false,
            warm_collect_at: None,
            chunks: HashMap::new(),
            splines_quiet: None,
            cut_quiet: None,
            water_tex: None,
            editor_chunks: HashMap::new(),
            builder: build::Builder::new(),
            ghost_spline_meshes: Vec::new(),
            thumbs: HashMap::new(),
            thumb_depth,
            time: 0.0,
            profile: Default::default(),
            quality,
            gpu_target: None,
        }
    }
}
