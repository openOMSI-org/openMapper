//! Drawing the map: the ground of every tile (with its painted layers), the splines and the
//! scenery objects with their materials and PBR maps, the sky, and the editor's overlays.
//! Also renders the little pictures of the asset catalogue.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, Mat4, Vec3, Vec4};
use omsi_geometry::{MeshData, SplineCurve};
use omsi_map::{MapSpline, TERRAIN_SAMPLES};
use wgpu::util::DeviceExt;

use crate::assets::{Alpha, Assets, Material, ObjectModel, SplineModel};
use crate::camera::Camera;
use crate::doc::{tile_origin, tile_size, Document, Sel, TileKey};
use crate::place::Pose;
use crate::gpu::{Gpu, DEPTH};

mod build;
mod cull;
mod draw;
mod ground;
mod models;
mod setup;
mod sync;
mod thumbs;
pub mod daylight;
pub mod imagery;
pub mod profile;
pub mod quality;
pub mod traffic_lights;

use cull::{Aabb, Frustum};

const COMMON: &str = include_str!("common.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    origin: [f32; 4],
    eye: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    fog: [f32; 4],
    brush: [f32; 4],
    brush_color: [f32; 4],
    grid: [f32; 4],
    light_vp: [[f32; 4]; 4],
    shadow: [f32; 4],
    light_b: [f32; 4],
    light_c: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TerrainVertex {
    pos: [f32; 3],
    normal: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    m: [[f32; 4]; 4],
    tint: [f32; 4],
    params: [f32; 4],
}

/// Tints of what is selected and what is under the mouse.
// (a selected thing glows orange: a negative alpha asks mesh.wgsl for the rim light)
const SELECTED: [f32; 4] = [0.98, 0.52, 0.16, -1.0];
const HOVERED: [f32; 4] = [1.0, 1.0, 1.0, 0.2];

/// Surface codes of the depth pull (see mesh.wgsl).
const SURF_SPLINE: f32 = 1.0;
/// The IDCode a tile's water is kept under among the splines' meshes (no spline has it).
const WATER: i64 = i64::MIN;
const SURF_OBJECT: f32 = 1.25;

impl Instance {
    pub fn new(m: Mat4, tint: [f32; 4]) -> Instance {
        Instance { m: m.to_cols_array_2d(), tint, params: [0.0; 4] }
    }

    pub fn surface(mut self, code: f32) -> Instance {
        self.params[0] = code;
        self
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OverlayVertex {
    pos: [f32; 3],
    color: [f32; 4],
}

/// A point of the editor's overlay (world metres).
#[derive(Clone, Copy)]
pub struct OverlayPoint {
    pub pos: DVec3,
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MatUniform {
    color: [f32; 4],
    mode: [f32; 4],
    pbr: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TileUniform {
    origin: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GroundUniform {
    layers: [[f32; 4]; GROUND_LAYERS],
    count: [f32; 4],
}

/// Ground layers the terrain shader draws (the base and up to 63 painted ones; OMSI maps such
/// as Bad Hügelsdorf paint well past the eighth). Keep `terrain.wgsl`'s `Ground` the same size.
const GROUND_LAYERS: usize = 64;

/// The brush circle drawn on the ground.
#[derive(Clone, Copy)]
pub struct Brush {
    pub centre: DVec2,
    pub radius: f32,
    pub color: [f32; 4],
}

/// An object shown that is not (yet) on the map: what the tool is about to place.
pub struct Ghost {
    pub rel: String,
    pub world: DVec3,
    pub rot: [f64; 3],
    pub tint: [f32; 4],
}

/// How many overlay points the paths round the crossing may take: the whole map's lanes were
/// once drawn, and the buffer outgrew what the graphics card takes (the game stopped with a
/// wgpu validation error).
pub const NEIGHBOUR_POINTS: usize = 480_000;

/// The most points any overlay may have (a quarter of the 256 MB buffer the smallest cards
/// allow).
const OVERLAY_POINTS: usize = 2_000_000;

/// What a frame shows besides the map.
#[derive(Default)]
pub struct FrameExtras {
    pub brush: Option<Brush>,
    pub grid: bool,
    pub overlay: Vec<OverlayPoint>,
    pub ghosts: Vec<Ghost>,
    /// Splines being drawn: (type, curve in world coordinates).
    pub ghost_splines: Vec<(String, MapSpline, [f32; 4])>,
    pub selected: Option<Sel>,
    /// Selected together with `selected`.
    pub selected_more: std::collections::HashSet<Sel>,
    pub hover: Option<Sel>,
    pub highlight_tile: Option<TileKey>,
    /// Draw what the game does not show (start points, car parks, AI paths, helpers).
    pub show_technical: bool,
    /// openMapper draws the AI's lanes as lines (the Logic tool, View > lanes): the strips of
    /// the invisible AI-path splines would only double them, so they are left out (#66).
    pub lanes_drawn: bool,
    /// Layers left out of the view: trees, other objects, splines (View menu).
    pub hide: [bool; 3],
    /// Objects drawn at another size along their own axes (a scale being dragged); zero
    /// hides one (an object whose mesh is being edited is drawn by the edit view).
    pub resized: Vec<(Sel, DVec3)>,
    /// Triangles drawn solid among the map (hidden by what is in front, hiding what is
    /// behind): a mesh being edited.
    pub solid: Vec<OverlayPoint>,
    /// Like `overlay`, but hidden by what is in front: its edges and vertices.
    pub overlay_depth: Vec<OverlayPoint>,
}

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    ranges: Vec<(u32, u32, u32)>,
    /// Drawn as the game draws it: the back of a face shows nothing (an object's mesh, not a
    /// road or an overlay).
    one_sided: bool,
}

struct GpuTile {
    vb: wgpu::Buffer,
    uniform: wgpu::Buffer,
    /// Its own paint masks, made when it has paint (else the shared blank one: a tile of
    /// plain ground costs the GPU its terrain alone, so a map of thousands of tiles fits).
    /// One page holds four layers' masks (`r g b a`, layers 1-4, 5-8, …): as many pages as its
    /// highest painted layer needs.
    masks: Option<(wgpu::Texture, u32)>,
    /// Where the ground is cut away under roads (alpha 0), `CUT` texels a side; its own only
    /// while something is cut (else the shared uncut one).
    cut: Option<wgpu::Texture>,
    cut_key: u64,
    /// Latest cut hash requested/wanted for this tile: stale background cuts are discarded.
    want_cut_key: u64,
    bind: wgpu::BindGroup,
    terrain_rev: u64,
    /// When this tile's terrain was last edited interactively, so heavy background `make_cut`
    /// waits until brushing pauses while `vb` renders smoothly at 60 FPS.
    terrain_edited_at: Option<std::time::Instant>,
    mask_rev: u64,
    /// The ground's walls down from the rims of its holes to the roads' edges (vertices,
    /// indices, index count; openOMSI's `terrain_hole_walls`).
    walls: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    /// Its ground fitted to the aligned splines lying in troughs, drawn instead of the grid
    /// (the same).
    fitted: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    /// What its uniform holds now.
    uniform_now: [f32; 8],
    /// Its paint masks' and ground cut's views (the bind group is made again with them
    /// when its imagery changes) and the imagery's revision bound.
    views: [wgpu::TextureView; 2],
    imagery_rev: u64,
    /// Its box relative to the render anchor.
    bbox: Aabb,
}

/// Texels a side of a tile's ground cut (openOMSI's surface raster).
const CUT: usize = 512;
/// How near the ground a surface must lie for the ground under it to be cut (openOMSI's
/// default `OMSI_SURFACE_FLUSH`).
const FLUSH: f32 = 0.12;

struct GpuTexture {
    albedo: wgpu::TextureView,
    normal: Option<wgpu::TextureView>,
    orm: Option<wgpu::TextureView>,
    flags: [f32; 4],
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MatKey {
    texture: Option<PathBuf>,
    glow: Option<(PathBuf, bool)>,
    alpha: u8,
    color: [u8; 4],
}

struct GpuModel {
    parts: Vec<(GpuMesh, Vec<Material>)>,
    /// Not seen in the game: casts no shadow.
    technical: bool,
}

struct Batch {
    model: String,
    tree: bool,
    first: u32,
    count: u32,
    /// The batch's instances by place on the map (a tile's worth each), so what lies out of
    /// view or too far off for its size can be left out.
    runs: Vec<Run>,
}

struct Run {
    first: u32,
    count: u32,
    bounds: Aabb,
    /// The largest of its instances (m).
    radius: f32,
}

/// An instance waiting to be put in a batch: its bounding radius and what selects it.
#[derive(Clone)]
struct Pending {
    inst: Instance,
    radius: f32,
    sel: Option<Sel>,
}

/// A signal head of the map, kept between the frames that make the scene over: the program it
/// takes its state from (`[varparent]`) and the model its lenses are cut from, so that what is
/// lit is worked out each frame without walking the tiles.
struct Head {
    /// The base model's key (its labels resolved), for its lenses' own models.
    key: String,
    model: Arc<ObjectModel>,
    program: Option<Arc<ObjectModel>>,
    /// The light of the program it shows: its first label (`[stringvarnamelist]`), which
    /// openMapper writes as the light's place; none names the first.
    light: usize,
    /// Where it stands, relative to the render anchor.
    mat: Mat4,
    radius: f32,
    sel: Sel,
}

type Groups = HashMap<String, (bool, Vec<Pending>)>;

impl Batch {
    /// One batch that is always drawn whole (the ghosts).
    fn whole(model: String, tree: bool, first: u32, count: u32) -> Batch {
        Batch { model, tree, first, count, runs: vec![Run { first, count, bounds: Aabb::ALL, radius: 1e6 }] }
    }

    /// The instance ranges worth drawing (neighbouring runs drawn as one).
    fn visible(&self, f: &Frustum, eye: Vec3, far: f32, radii: f32, out: &mut Vec<std::ops::Range<u32>>) {
        out.clear();
        for r in &self.runs {
            if !f.sees(&r.bounds) || !cull::near_enough(&r.bounds, r.radius, eye, radii) || r.bounds.distance(eye) > far {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.end == r.first => last.end = r.first + r.count,
                _ => out.push(r.first..r.first + r.count),
            }
        }
    }
}

struct SplineEntry {
    hash: u64,
    mesh: Option<GpuMesh>,
    /// The mesh on the CPU (relative to its tile's corner) and its bounds there, for the
    /// ground cut; whether it cuts the ground, and whether it carries traffic.
    cpu: Option<Arc<MeshData>>,
    bounds: [f32; 4],
    /// Its box relative to the render anchor.
    bbox: Aabb,
    cuts: bool,
    drivable: bool,
    /// Not seen in the game (an AI path, `[onlyeditor]`): casts no shadow.
    technical: bool,
    /// Left out of the view this frame (what the game does not show, hidden).
    hidden: bool,
    /// Its `[spline_terrain_align]` outlines (world x, y).
    outlines: Vec<Vec<DVec2>>,
    /// The same with the heights of the road's edge (world), for the ground's walls.
    rims: Vec<Vec<DVec3>>,
    /// The ground fitted under it where it lies in a trough (openOMSI's), instead of its hole.
    trough: Option<Arc<build::Trough>>,
    materials: Vec<Material>,
    instance: u32,
    /// Drawn as part of its tile's chunk (then it has no mesh of its own on the GPU).
    in_chunk: bool,
}

/// A tile's splines in one mesh, a draw per material: thousands of splines become a few
/// hundred draws. The selected and hovered spline (tinted) stays out and is drawn on its
/// own. Editor-only splines (no shadow) go in a second chunk, not this one.
struct Chunk {
    /// The splines in it (IDCode, revision hash).
    members: HashMap<i64, u64>,
    mesh: Option<GpuMesh>,
    materials: Vec<Material>,
    bbox: Aabb,
    instance: u32,
}

pub struct Thumb {
    pub id: egui::TextureId,
    _tex: wgpu::Texture,
}

pub const THUMB: u32 = 112;

pub struct Renderer {
    /// The hour the view is lit at (View menu; None: openOMSI's plain day).
    pub daytime: Option<daylight::Daytime>,
    /// The splines are left out of the view (FrameExtras::hide).
    hide_splines: bool,
    globals: wgpu::Buffer,
    globals_bind: wgpu::BindGroup,
    thumb_globals: wgpu::Buffer,
    thumb_globals_bind: wgpu::BindGroup,
    /// The sun's shadow map, and the globals the pass that draws it uses (its camera is
    /// the sun; no shadow map bound while it is drawn into).
    shadow_view: wgpu::TextureView,
    shadow_globals: wgpu::Buffer,
    shadow_globals_bind: wgpu::BindGroup,
    shadow_pipeline: wgpu::RenderPipeline,
    tile_layout: wgpu::BindGroupLayout,
    ground_layout: wgpu::BindGroupLayout,
    mat_layout: wgpu::BindGroupLayout,
    terrain_pipeline: wgpu::RenderPipeline,
    mesh_opaque: wgpu::RenderPipeline,
    mesh_blend: wgpu::RenderPipeline,
    /// The same with the back faces culled, as the game draws an object's mesh (text on a sign
    /// reads the one way round, a window modelled once per side shows one glass).
    mesh_opaque_cull: wgpu::RenderPipeline,
    mesh_blend_cull: wgpu::RenderPipeline,
    spline_opaque: wgpu::RenderPipeline,
    ghost_pipeline: wgpu::RenderPipeline,
    spline_blend: wgpu::RenderPipeline,
    /// The same with the back faces culled, as the game draws a spline (see
    /// `omsi_geometry::build_spline_mesh`: every profile face is oriented, and a fence or
    /// guard rail is two faces a couple of centimetres apart, one per side, which drawn from
    /// both sides fight in the depth buffer and flicker as the camera moves).
    spline_opaque_cull: wgpu::RenderPipeline,
    spline_blend_cull: wgpu::RenderPipeline,
    thumb_opaque: wgpu::RenderPipeline,
    thumb_blend: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    overlay_buf: Option<(wgpu::Buffer, u32)>,
    solid_pipeline: wgpu::RenderPipeline,
    solid_buf: Option<(wgpu::Buffer, u32)>,
    overlay_depth_pipeline: wgpu::RenderPipeline,
    overlay_depth_buf: Option<(wgpu::Buffer, u32)>,
    terrain_index: wgpu::Buffer,
    terrain_index_count: u32,
    tiles: HashMap<TileKey, GpuTile>,
    /// The tiles drawn when only a window of the map is loaded (None: all of them), and a
    /// number that changes with the set.
    live: Option<std::collections::HashSet<TileKey>>,
    live_rev: u64,
    ground_bind: Option<wgpu::BindGroup>,
    ground_key: String,
    linear: wgpu::Sampler,
    mask_sampler: wgpu::Sampler,
    /// Pictures over single tiles' ground (`src/geo`).
    pub imagery: imagery::Imagery,
    white: wgpu::TextureView,
    flat_normal: wgpu::TextureView,
    default_orm: wgpu::TextureView,
    zero_mask: wgpu::TextureView,
    /// Nothing cut from the ground (every texel opaque), for the tiles with no cut of their own.
    uncut: wgpu::TextureView,
    textures: HashMap<PathBuf, GpuTexture>,
    materials: HashMap<MatKey, wgpu::BindGroup>,
    /// How each picture's transparency really is (opaque, cut out, fading), read from the
    /// picture itself. A `[matl_alpha] 2` slot showing one is drawn the way the picture says
    /// rather than blended, so that its solid part writes depth and what is drawn after it
    /// cannot come over it; Omsi.exe writes depth there too (its ZWRITEENABLE is cleared by
    /// `[matl_noZwrite]` alone). The rule travels with the content, not with a model's name.
    picture_alpha: HashMap<PathBuf, Alpha>,
    models: HashMap<String, Option<GpuModel>>,
    tree_mesh: GpuMesh,
    marker: GpuMesh,
    instances: Option<wgpu::Buffer>,
    /// The map's object instances (their own buffer: sent when the map changes, a few of
    /// them when the selection's tint does).
    cached_scene: Vec<Instance>,
    scene_buf: Option<wgpu::Buffer>,
    scene_by_sel: HashMap<Sel, Vec<u32>>,
    /// Each tile's object instances (by what they were made from).
    tile_groups: HashMap<TileKey, (u64, Groups)>,
    /// Counts up when models have come in since the tiles last looked.
    asset_epoch: u64,
    assets_seen: (usize, usize),
    assets_seen_at: std::time::Instant,
    tinted: Vec<(Sel, [f32; 4])>,
    /// Instances drawn resized, and their matrices as built.
    resized: Vec<(Sel, DVec3)>,
    resized_orig: HashMap<u32, [[f32; 4]; 4]>,
    /// The splines' and ghosts' instances as last sent.
    dyn_last: Vec<Instance>,
    blank: Instance,
    /// Materials may be missing (new things to draw, textures still coming).
    warm_pending: bool,
    warm_seen_pending: usize,
    warm_seen_arrived: u64,
    /// The point everything is drawn relative to (a tile corner of the map).
    anchor: DVec3,
    anchor_for: u64,
    /// The anchor is set (0, 0 is one too: a new map lies round the origin).
    anchored: bool,
    /// Each tile with its chrono patches laid over, by content revision.
    display: HashMap<TileKey, (u64, Arc<omsi_map::Tile>)>,
    /// Folders ground textures are looked for in besides the map's own.
    pub roots: Vec<PathBuf>,
    batches: Vec<Batch>,
    ghost_batches: Vec<Batch>,
    /// The lenses lit at the signal heads, drawn from the buffer that changes every frame.
    signal_batches: Vec<Batch>,
    /// The map's signal heads, gathered when the scene is made over.
    signal_heads: Vec<Head>,
    scene_key: u64,
    scene_terrain_key: u64,
    scene_terrain_at: std::time::Instant,
    splines: HashMap<(TileKey, i64), SplineEntry>,
    /// Each tile's splines' hashes, and the tile revision they were worked out for (hashing a
    /// spline lowercases its file's name, so a map of thousands was an allocation each, each
    /// frame).
    spline_hashes: HashMap<TileKey, (u64, std::sync::Arc<Vec<u64>>)>,
    /// The scene's materials, once each, and the scene they were collected for.
    warm_mats: Vec<Material>,
    warm_for: u64,
    /// Counts spline meshes come in with a material the view has not put up yet, and the count
    /// the list was collected at: they come from the builder's threads after the scene's key
    /// has settled (a map whose files are read quickly is keyed, and its list collected, before
    /// its roads are built), and a list collected before them left their materials out - the
    /// tile's chunk was drawn without them, the roads missing from the view.
    spline_mats_rev: u64,
    warm_spline_rev: u64,
    /// How far the walk over them has gone.
    warm_done: usize,
    /// Whether the last walk met one that could not be put up yet (its picture still loading).
    warm_missing: bool,
    /// Whether the last sync left every tile's splines, cuts and objects up to date.
    pub scene_complete: bool,
    /// When the list was last collected.
    warm_collect_at: Option<std::time::Instant>,
    chunks: HashMap<TileKey, Chunk>,
    /// What the splines' instances were made for (`splines_stamp`), the instances, and whether
    /// every spline was built then.
    splines_quiet: Option<(u64, Vec<Instance>, bool)>,
    /// What the ground cut was last found up to date for.
    cut_quiet: Option<u64>,
    /// The map's water picture, and the map it was looked for in.
    water_tex: Option<((std::path::PathBuf, u64), Option<std::path::PathBuf>)>,
    /// `[onlyeditor]` splines of a tile in one mesh. Drawn with the roads when "what the game
    /// does not show" is on, and never into the shadow map.
    editor_chunks: HashMap<TileKey, Chunk>,
    /// Builds the splines' meshes off the main thread.
    builder: build::Builder,
    ghost_spline_meshes: Vec<(u64, Option<GpuMesh>, Vec<Material>, u32)>,
    /// Thumbnails of the catalogue by asset path (lower case); None: tried, nothing to show.
    pub thumbs: HashMap<String, Option<Thumb>>,
    thumb_depth: wgpu::TextureView,
    pub time: f32,
    /// Timings for `OPENMAPPER_PROFILE`.
    pub profile: profile::Profile,
    pub quality: quality::Quality,
    gpu_target: Option<wgpu::Texture>,
}

fn shader(device: &wgpu::Device, name: &str, src: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(name), source: wgpu::ShaderSource::Wgsl(format!("{COMMON}\n{src}").into()) })
}

fn texture_entry(binding: u32, dim: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false },
        count: None,
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }
}

fn solid_texture(device: &wgpu::Device, queue: &wgpu::Queue, rgba: [u8; 4], srgb: bool) -> wgpu::TextureView {
    let t = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("solid"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &rgba,
    );
    t.create_view(&Default::default())
}

/// Upload a picture with its mip chain.
fn upload_image(device: &wgpu::Device, queue: &wgpu::Queue, img: &omsi_texture::Image, srgb: bool) -> wgpu::TextureView {
    let mut levels = vec![img.clone()];
    while levels.last().map(|l| l.width > 1 || l.height > 1).unwrap_or(false) && levels.len() < 12 {
        let next = crate::assets::half(levels.last().unwrap());
        levels.push(next);
    }
    let format = if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("texture"),
        size: wgpu::Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (i, l) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: i as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &l.rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * l.width), rows_per_image: Some(l.height) },
            wgpu::Extent3d { width: l.width, height: l.height, depth_or_array_layers: 1 },
        );
    }
    tex.create_view(&Default::default())
}

/// A tile's bind group: its uniform, paint masks, ground cut and imagery.
fn tile_bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, uniform: &wgpu::Buffer, views: &[wgpu::TextureView; 2], mask_sampler: &wgpu::Sampler, imagery: &imagery::Imagery, k: TileKey) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tile"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[0]) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(mask_sampler) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&views[1]) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(imagery.view(k).0) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&imagery.sampler) },
        ],
    })
}

fn upload_mesh(device: &wgpu::Device, m: &MeshData) -> GpuMesh {
    let verts: Vec<MeshVertex> = (0..m.positions.len())
        .map(|i| MeshVertex {
            pos: m.positions[i].to_array(),
            normal: m.normals.get(i).copied().unwrap_or(Vec3::Z).to_array(),
            uv: m.uvs.get(i).map(|u| u.to_array()).unwrap_or([0.0, 0.0]),
        })
        .collect();
    let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("mesh vb"), contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
    let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("mesh ib"), contents: bytemuck::cast_slice(&m.indices), usage: wgpu::BufferUsages::INDEX });
    GpuMesh { vb, ib, ranges: m.ranges.clone(), one_sided: m.one_sided }
}

fn mesh_layouts() -> [wgpu::VertexBufferLayout<'static>; 2] {
    const V: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
    const I: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
    [
        wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<MeshVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &V },
        wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Instance>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &I },
    ]
}

fn hash_of<T: std::hash::Hash>(v: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// The order a selection is taken in for tinting: a thing's kind, then its tile, then its
/// IDCode (a key of numbers, not of names made for each).
fn sel_order(s: Sel) -> (u8, i32, i32, i64) {
    match s {
        Sel::Object(k, id) => (0, k.0, k.1, id),
        Sel::Spline(k, id) => (1, k.0, k.1, id),
        Sel::Attached(k, id) => (2, k.0, k.1, id),
    }
}

fn spline_hash(s: &MapSpline, origin: DVec2) -> u64 {
    let nums = [s.pos[0], s.pos[1], s.pos[2], s.heading, s.length, s.radius, s.grad_start, s.grad_end, s.delta_h.unwrap_or(-1e9), s.cant_start, s.cant_end, s.skew_start, s.skew_end, s.tex_offset, origin.x, origin.y];
    let bits: Vec<u64> = nums.iter().map(|v| v.to_bits()).collect();
    hash_of(&(s.file.to_lowercase(), bits, s.mirror, s.terrain_align.map(f64::to_bits), s.terrain_align_flag))
}

/// The matrix that puts a map object where it stands.
pub fn object_matrix(world: DVec3, rot: [f64; 3]) -> Mat4 {
    Mat4::from_translation(world.as_vec3()) * omsi_geometry::object_rotation(omsi_geometry::map_rotation(rot))
}

/// Which of a set of four pipelines a mesh is drawn with: back faces are culled when the mesh
/// is one-sided, and blended ones go in the pass that does not write depth.
///
/// A spline's faces are oriented for one side (`omsi_geometry::build_spline_mesh` turns its
/// indices to the content meshes' clockwise front and sets `one_sided`), and a fence or guard
/// rail is two faces a couple of centimetres apart, one per side: drawn from both sides they
/// fight in the depth buffer and flicker as the camera moves. Object meshes have been drawn
/// from one side since they were first read; splines were not.
fn pipeline_index(one_sided: bool, blend: bool) -> usize {
    match (one_sided, blend) {
        (false, false) => 0,
        (false, true) => 1,
        (true, false) => 2,
        (true, true) => 3,
    }
}

impl Renderer {
    /// The pipeline an object's mesh is drawn with, set only when it changes.
    fn set_object_pipeline<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, one_sided: bool, blend: bool, set: &mut Option<bool>) {
        if *set == Some(one_sided) {
            return;
        }
        *set = Some(one_sided);
        pass.set_pipeline([&self.mesh_opaque, &self.mesh_blend, &self.mesh_opaque_cull, &self.mesh_blend_cull][pipeline_index(one_sided, blend)]);
    }

    /// The pipeline a spline or junction plate is drawn with, set only when it changes. The
    /// same rule as an object's, for the reason in `pipeline_index`.
    fn set_spline_pipeline<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, one_sided: bool, blend: bool, set: &mut Option<bool>) {
        if *set == Some(one_sided) {
            return;
        }
        *set = Some(one_sided);
        pass.set_pipeline([&self.spline_opaque, &self.spline_blend, &self.spline_opaque_cull, &self.spline_blend_cull][pipeline_index(one_sided, blend)]);
    }

    /// The graphics memory ran out: everything held on the GPU that is made again from the
    /// document and the content when it is needed is let go (the ground, the roads, the models
    /// and their textures), and the next frames build what is in view.
    fn free_memory(&mut self) {
        log::warn!("graphics memory ran out: letting go of the map's graphics ({} tiles, {} models, {} textures)", self.tiles.len(), self.models.len(), self.textures.len());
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
        self.textures.clear();
        self.picture_alpha.clear();
        self.materials.clear();
        self.models.clear();
        self.anchored = false;
    }

    /// Forget the map (another one is opened).
    pub fn reset_map(&mut self) {
        self.profile.opened = Some(std::time::Instant::now());
        self.tiles.clear();
        self.splines.clear();
        self.chunks.clear();
        self.editor_chunks.clear();
        self.builder.reset();
        self.splines_quiet = None;
        self.cut_quiet = None;
        self.display.clear();
        self.anchor = DVec3::ZERO;
        self.anchored = false;
        self.ground_key.clear();
        self.ground_bind = None;
        self.scene_key = 0;
        self.scene_terrain_key = 0;
        self.tile_groups.clear();
        self.signal_heads.clear();
        self.signal_batches.clear();
    }

    /// Forget one object's model and the pictures in its folder (its files were written
    /// anew): they are made again when it is next drawn.
    pub fn forget_model(&mut self, rel: &str, dir: &std::path::Path) {
        let k = rel.to_lowercase();
        let labelled = format!("{k}\u{1}");
        let lens = format!("{k}\u{3}");
        self.models.retain(|key, _| *key != k && !key.starts_with(&labelled) && !key.starts_with(&lens));
        self.textures.retain(|p, _| !p.starts_with(dir));
        self.materials.retain(|m, _| !m.texture.as_ref().map(|t| t.starts_with(dir)).unwrap_or(false) && !m.glow.as_ref().map(|g| g.0.starts_with(dir)).unwrap_or(false));
        self.thumbs.remove(&k);
        self.asset_epoch += 1;
        self.tile_groups.clear();
    }

    /// Forget loaded models (files changed on disk).
    pub fn reset_models(&mut self) {
        self.models.clear();
        self.materials.clear();
        // (a texture's PBR maps may have been made or taken away)
        self.textures.clear();
        self.picture_alpha.clear();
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

/// Whether the scene's materials' list, collected for (scene key, spline materials count), is
/// to be collected again now that they are what the second pair says.
fn warm_list_stale(collected: (u64, u64), now: (u64, u64)) -> bool {
    collected != now
}

/// Whether any of `mats` has no bind group in `have` yet (keyed by the mode it is drawn with).
fn brings_new_material<V>(have: &HashMap<MatKey, V>, pictures: &HashMap<PathBuf, Alpha>, mats: &[Material]) -> bool {
    mats.iter().any(|m| !have.contains_key(&mat_key_with(m, effective_alpha(m, pictures))))
}

/// Draw a mesh's parts whose material is ready (`blend`: only the blended ones, or only the
/// others; None: all), once for each range of instances. Returns the draw calls made.
fn draw_mesh(pass: &mut wgpu::RenderPass, materials: &HashMap<MatKey, wgpu::BindGroup>, mesh: &GpuMesh, mats: &[Material], blend: Option<bool>, ranges: &[std::ops::Range<u32>], pictures: &HashMap<PathBuf, Alpha>) -> u32 {
    let mut calls = 0;
    let mut bound = false;
    for &(first, count, slot) in &mesh.ranges {
        let Some(m) = mats.get(slot as usize) else { continue };
        // (a picture that is not blended is drawn in the pass that writes depth)
        let alpha = effective_alpha(m, pictures);
        if blend.map(|b| (alpha == Alpha::Blend) != b).unwrap_or(false) {
            continue;
        }
        let Some(bg) = materials.get(&mat_key_with(m, alpha)) else { continue };
        if !bound {
            pass.set_vertex_buffer(0, mesh.vb.slice(..));
            pass.set_index_buffer(mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            bound = true;
        }
        pass.set_bind_group(1, bg, &[]);
        for r in ranges {
            pass.draw_indexed(first..first + count, 0, r.clone());
            calls += 1;
        }
    }
    calls
}

/// Meshes (in the same frame) as one, its triangles grouped by material.
///
/// The grouping uses the mode each material is really drawn with (see `effective_alpha`), not
/// the one its slot says: `draw_mesh` looks a merged part up by that key, so grouping by the
/// slot's own would leave a part whose picture changed the mode out of the bind groups and it
/// would not be drawn at all.
fn merge_meshes(parts: &[(&MeshData, &[Material], Aabb)], pictures: &HashMap<PathBuf, Alpha>) -> (MeshData, Vec<Material>, Aabb) {
    // (one-sided only when every part is: they are drawn with one pipeline, and drawing a
    // two-sided part from one side would leave it half missing. A tile's chunk merges the
    // splines drawn near it, and every spline the geometry crate builds is one-sided - which
    // this lost, begun from `MeshData::default()`, so the merged splines were the ones still
    // drawn from both sides)
    let mut out = MeshData { one_sided: !parts.is_empty() && parts.iter().all(|(m, _, _)| m.one_sided), ..Default::default() };
    let mut materials: Vec<Material> = Vec::new();
    let mut keys: Vec<MatKey> = Vec::new();
    let mut by_mat: Vec<Vec<u32>> = Vec::new();
    let mut bbox = Aabb::EMPTY;
    for (m, mats, b) in parts {
        bbox.lo = bbox.lo.min(b.lo);
        bbox.hi = bbox.hi.max(b.hi);
        let base = out.positions.len() as u32;
        out.positions.extend_from_slice(&m.positions);
        out.normals.extend((0..m.positions.len()).map(|i| m.normals.get(i).copied().unwrap_or(Vec3::Z)));
        out.uvs.extend((0..m.positions.len()).map(|i| m.uvs.get(i).copied().unwrap_or(glam::Vec2::ZERO)));
        for &(first, count, slot) in &m.ranges {
            let Some(mat) = mats.get(slot as usize) else { continue };
            let key = mat_key_with(mat, effective_alpha(mat, pictures));
            let i = match keys.iter().position(|k| *k == key) {
                Some(i) => i,
                None => {
                    keys.push(key);
                    materials.push(mat.clone());
                    by_mat.push(Vec::new());
                    keys.len() - 1
                }
            };
            let Some(tris) = m.indices.get(first as usize..(first + count) as usize) else { continue };
            by_mat[i].extend(tris.iter().map(|v| v + base));
        }
    }
    for (slot, tris) in by_mat.into_iter().enumerate() {
        out.ranges.push((out.indices.len() as u32, tris.len() as u32, slot as u32));
        out.indices.extend(tris);
    }
    (out, materials, bbox)
}

fn mat_key(m: &Material) -> MatKey {
    mat_key_with(m, m.alpha)
}

/// The key of a material drawn with this alpha mode (the mode is part of it).
fn mat_key_with(m: &Material, alpha: Alpha) -> MatKey {
    MatKey {
        texture: m.texture.clone(),
        glow: m.glow.clone(),
        alpha: match alpha {
            Alpha::Opaque => 0,
            Alpha::Test => 1,
            Alpha::Blend => 2,
        },
        color: m.color.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8),
    }
}

/// How a material is really drawn: a `[matl_alpha] 2` slot that has nothing to fade by is drawn
/// as an opaque one, so that it writes depth.
///
/// Omsi.exe's blend writes depth there — its ZWRITEENABLE is cleared by `[matl_noZwrite]` alone
/// — which is why a sign panel or a road marking stays whole there, while a slot drawn as a
/// no-write blend here was eaten in bands by the surfaces drawn after it (the road, the terrain,
/// the markings), coming back as the camera moved. That is what a panel shows as the wide
/// pale band in a gantry's face.
///
/// A slot has nothing to fade by when its picture has no transparency at all — no alpha channel,
/// or 255 throughout, as many sign and marking textures are — and then blending it draws exactly
/// what drawing it opaque draws, only without the depth. A picture with a real fade stays blended
/// (glass, a soft shadow, a feathered border). So does a slot with a tint of its own
/// (`[matl] … alpha`), which is how a glass panel gets its look from a picture that is opaque.
///
/// A cut-out picture (every texel clear or solid, the antialiased outline between) is drawn cut
/// out instead: the same texels are discarded as blending discarded, and the solid part writes
/// depth.
fn effective_alpha(m: &Material, pictures: &HashMap<PathBuf, Alpha>) -> Alpha {
    if m.alpha != Alpha::Blend {
        // (a slot saying opaque or cut out is drawn as it says, as it always was)
        return m.alpha;
    }
    // (the blend is the only thing that fades a slot by its colour's alpha: leave it be)
    if m.color[3] < 0.98 {
        return Alpha::Blend;
    }
    let Some(p) = m.texture.as_ref() else {
        // (a colour with no picture: the water, which fades by its own alpha)
        return Alpha::Blend;
    };
    match pictures.get(p) {
        // (a picture that is missing from the content: bare, as Omsi.exe leaves it)
        None => Alpha::Opaque,
        Some(Alpha::Opaque) => Alpha::Opaque,
        Some(Alpha::Test) => Alpha::Test,
        Some(Alpha::Blend) => Alpha::Blend,
    }
}

fn marker_material() -> Material {
    Material { texture: None, color: [0.95, 0.45, 0.2, 1.0], alpha: Alpha::Opaque, glow: None }
}

/// A small upright diamond for objects that have nothing to draw.
fn marker_mesh() -> MeshData {
    let mut m = MeshData::default();
    let top = Vec3::new(0.0, 0.0, 2.0);
    let bottom = Vec3::new(0.0, 0.0, 0.0);
    let mid = [Vec3::new(0.6, 0.0, 1.0), Vec3::new(0.0, 0.6, 1.0), Vec3::new(-0.6, 0.0, 1.0), Vec3::new(0.0, -0.6, 1.0)];
    for i in 0..4 {
        let a = mid[i];
        let b = mid[(i + 1) % 4];
        for tip in [top, bottom] {
            let base = m.positions.len() as u32;
            let n = (a - tip).cross(b - tip).normalize();
            m.positions.extend([tip, a, b]);
            m.normals.extend([n; 3]);
            m.uvs.extend([glam::Vec2::ZERO; 3]);
            m.indices.extend([base, base + 1, base + 2]);
        }
    }
    m.ranges.push((0, m.indices.len() as u32, 0));
    m
}

/// The object is in a layer left out of the view (trees, or the other objects; what the
/// game does not show goes by its own switch).
pub fn hidden_layer(model: &ObjectModel, extras: &FrameExtras) -> bool {
    !model.technical && if model.tree.is_some() || model.is_tree { extras.hide[0] } else { extras.hide[1] }
}

/// The spline is left out of the view: `[onlyeditor]` ones - invisible streets, AI paths,
/// flight paths - are what Omsi.exe's editor draws and the game does not, so they go by the
/// same switch as the rest of "what the game does not show". They are no different from a
/// road once that switch is on: `invis_street.sli` has a profile (a 3 m strip of
/// `helper_path_cars_1.bmp`), and exactly that strip is what the editor shows.
pub fn spline_hidden(technical: bool, extras: &FrameExtras) -> bool {
    technical && !editor_splines_shown(extras) || extras.hide[2]
}

/// The `[onlyeditor]` splines' strips are drawn: what the game does not show is on, and the
/// lanes are not drawn as lines already.
pub fn editor_splines_shown(extras: &FrameExtras) -> bool {
    extras.show_technical && !extras.lanes_drawn
}

/// Which merged mesh a spline belongs in.
/// `None`: drawn on its own (nothing built yet, or picked, so it can be tinted).
/// `Some(false)`: the tile's roads, which cast a shadow.
/// `Some(true)`: the tile's editor-only splines. One mesh for the tile, drawn only while
/// "what the game does not show" is on, and never into the shadow map.
pub fn spline_batch(technical: bool, picked: bool, has_mesh: bool) -> Option<bool> {
    if !has_mesh || picked { None } else { Some(technical) }
}

/// (`editor`: the meshes seen in the editor only are drawn too)
fn push_object(groups: &mut Groups, key: &str, model: &Arc<ObjectModel>, label: Option<&String>, m: Mat4, tint: [f32; 4], sel: Option<Sel>, editor: bool) {
    if !m.is_finite() {
        return;
    }
    let scale = m.x_axis.truncate().length().max(m.y_axis.truncate().length()).max(m.z_axis.truncate().length());
    if let Some((dirs, tex, h, r)) = &model.tree {
        // a tree's texture may be named by its first label
        let name = label.filter(|l| !l.trim().is_empty()).unwrap_or(tex);
        let refs: Vec<&std::path::Path> = dirs.iter().map(PathBuf::as_path).collect();
        if let Some(p) = omsi_texture::find_texture(name, &refs) {
            let card = Mat4::from_scale(Vec3::new(h * r, h * r, *h));
            let radius = h * r.max(1.0) * scale;
            groups.entry(format!("tree:{}", p.display())).or_insert_with(|| (true, Vec::new())).1.push(Pending { inst: Instance::new(m * card, tint), radius, sel });
        }
    }
    if model.editor_parts && !editor && model.tree.is_some() {
        return;
    }
    if model.parts.is_empty() {
        if model.tree.is_none() {
            groups.entry("\u{0}marker".into()).or_default().1.push(Pending { inst: Instance::new(m, tint), radius: 2.0 * scale, sel });
        }
        return;
    }
    let inst = Instance::new(m, tint);
    let radius = (model.centre().length() + model.radius()) * scale;
    groups.entry(key.to_string()).or_default().1.push(Pending { inst: if model.surface { inst.surface(SURF_OBJECT) } else { inst }, radius, sel });
}

/// Batches (one per model, in a fixed order) from the instances gathered, numbered from
/// `base`; each batch's instances sorted by tile into runs. Also where each selectable
/// object's instances went.
fn flatten(groups: Groups, base: u32) -> (Vec<Instance>, Vec<Batch>, HashMap<Sel, Vec<u32>>) {
    let mut instances = Vec::new();
    let mut batches = Vec::new();
    let mut by_sel: HashMap<Sel, Vec<u32>> = HashMap::new();
    let mut sorted: Vec<_> = groups.into_iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let ts = tile_size() as f32;
    let cell = |p: &Pending| ((p.inst.m[3][0] / ts).floor() as i32, (p.inst.m[3][1] / ts).floor() as i32);
    for (model, (tree, mut list)) in sorted {
        list.sort_by_key(cell);
        let first = base + instances.len() as u32;
        let mut runs: Vec<Run> = Vec::new();
        let mut last = None;
        for p in list {
            let i = base + instances.len() as u32;
            let c = cell(&p);
            if last != Some(c) {
                runs.push(Run { first: i, count: 0, bounds: Aabb::EMPTY, radius: 0.0 });
                last = Some(c);
            }
            let r = runs.last_mut().unwrap();
            r.count += 1;
            r.radius = r.radius.max(p.radius);
            r.bounds.add_sphere(Vec3::new(p.inst.m[3][0], p.inst.m[3][1], p.inst.m[3][2]), p.radius);
            if let Some(s) = p.sel {
                by_sel.entry(s).or_default().push(i);
            }
            instances.push(p.inst);
        }
        let count = base + instances.len() as u32 - first;
        batches.push(Batch { model, tree, first, count, runs });
    }
    (instances, batches, by_sel)
}

/// A spline's mesh, positions relative to `origin` (a tile's corner).
pub fn build_spline(model: &SplineModel, s: &MapSpline, origin: DVec2) -> Option<MeshData> {
    // (a broken record - no length, one of thousands of kilometres, a number that is no
    // number - is left out rather than built)
    let sane = |v: f64| v.is_finite() && v.abs() < 1e7;
    if !(s.length > 0.0 && s.length < 20_000.0) || !s.pos.iter().chain([&s.heading, &s.radius, &s.grad_start, &s.grad_end]).all(|v| sane(*v)) {
        return None;
    }
    let curve = SplineCurve::from_map(s, origin);
    let m = omsi_geometry::build_spline_mesh(&model.def, &curve, s.mirror, DVec3::new(origin.x, origin.y, 0.0));
    (!m.is_empty()).then_some(m)
}

/// Shrink or stretch a picture to `size` × `size`.
fn resize(img: &omsi_texture::Image, size: u32) -> omsi_texture::Image {
    let Some(buf) = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()) else {
        return img.clone();
    };
    let r = image::imageops::resize(&buf, size, size, image::imageops::FilterType::Triangle);
    omsi_texture::Image { width: size, height: size, rgba: r.into_raw(), has_alpha: img.has_alpha }
}

/// The vertices of a tile's ground (tile-local positions; normals across the tile edges).
fn terrain_vertices(doc: &Document, k: TileKey) -> Vec<TerrainVertex> {
    let t = &doc.tiles[&k];
    let n = TERRAIN_SAMPLES;
    let cell = tile_size() as f32 / (n - 1) as f32;
    let h = |i: i32, j: i32| -> f32 {
        if i >= 0 && j >= 0 && (i as usize) < n && (j as usize) < n {
            return t.terrain.height_at(i as usize, j as usize);
        }
        // across the edge: the neighbour's sample, else the nearest own one
        let (dx, ix) = if i < 0 { (-1, i + n as i32 - 1) } else if i as usize >= n { (1, i - n as i32 + 1) } else { (0, i) };
        let (dy, jy) = if j < 0 { (-1, j + n as i32 - 1) } else if j as usize >= n { (1, j - n as i32 + 1) } else { (0, j) };
        if let Some(nb) = doc.tiles.get(&(k.0 + dx, k.1 + dy)) {
            return nb.terrain.height_at(ix.clamp(0, n as i32 - 1) as usize, jy.clamp(0, n as i32 - 1) as usize);
        }
        t.terrain.height_at(i.clamp(0, n as i32 - 1) as usize, j.clamp(0, n as i32 - 1) as usize)
    };
    let mut out = Vec::with_capacity(n * n);
    for j in 0..n as i32 {
        for i in 0..n as i32 {
            let z = h(i, j);
            let dzdx = (h(i + 1, j) - h(i - 1, j)) / (2.0 * cell);
            let dzdy = (h(i, j + 1) - h(i, j - 1)) / (2.0 * cell);
            let nrm = Vec3::new(-dzdx, -dzdy, 1.0).normalize();
            out.push(TerrainVertex { pos: [i as f32 * cell, j as f32 * cell, z], normal: nrm.to_array() });
        }
    }
    out
}

/// An RGBA8 texture read back from the GPU.
fn read_texture(gpu: &Gpu, tex: &wgpu::Texture) -> anyhow::Result<image::RgbaImage> {
    let (w, h) = (tex.width(), tex.height());
    let row = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range();
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        let r = &data[(y * row) as usize..][..(w * 4) as usize];
        for x in 0..w {
            let p = &r[(x * 4) as usize..][..4];
            img.put_pixel(x, y, image::Rgba([p[0], p[1], p[2], p[3]]));
        }
    }
    Ok(img)
}

/// The sun's view of the scene round where the camera looks (relative to the render origin),
/// and the size of a shadow map texel there (m). The window follows the camera in whole
/// texels, so the shadows' edges do not crawl as it moves.
fn light_view(cam: &Camera, sun: Vec3, size: u32, reach: f32) -> (Mat4, f32) {
    let centre = (cam.smooth_target_now() - cam.origin()).as_vec3();
    let half = (cam.smooth_distance_now() as f32 * 1.4).clamp(40.0, reach);
    let up = if sun.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    let view = Mat4::look_at_rh(sun, Vec3::ZERO, up);
    let c = view.transform_point3(centre);
    let texel = 2.0 * half / size as f32;
    let (x, y) = ((c.x / texel).round() * texel, (c.y / texel).round() * texel);
    // (deep enough for anything standing up to a few hundred metres above the ground)
    let depth = half * 2.0 + 600.0;
    let proj = Mat4::orthographic_rh(x - half, x + half, y - half, y + half, -c.z - depth, -c.z + depth);
    (proj * view, texel)
}

#[cfg(test)]
mod tests;
