//! The window and its frame: input to the camera and the editor, the interface, drawing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use glam::{DVec2, DVec3};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use crate::controls::{Cmd, Keymap, Preset};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::assets::Assets;
use crate::camera::Camera;
use crate::doc::{tile_origin, tile_size, Document, Sel};
use crate::editor::{Editor, Tool};
use crate::gpu::Gpu;
use crate::i18n::{self, tr};
use crate::install::{self, Prefs, Roots};
use crate::library::Library;
use crate::render::Renderer;
use crate::ui::{self, Action, UiState};

#[path = "app_mesh.rs"]
pub(crate) mod mesh;
#[path = "app_shape.rs"]
mod shape;
pub use mesh::bring_picture;

struct Gfx {
    window: Arc<Window>,
    gpu: Gpu,
    renderer: Renderer,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
}

#[derive(Default)]
struct Mouse {
    pos: (f32, f32),
    left: bool,
    right: bool,
    middle: bool,
    right_moved: f32,
    /// Where the left button went down.
    press: (f32, f32),
    /// Left button dragging the map (pressed on empty ground with the Select tool).
    grab: bool,
    /// Left button with Option / Alt held: turns the camera (for a trackpad).
    alt_orbit: bool,
    /// The world point a drag of the map holds under the cursor.
    grab_anchor: Option<DVec3>,
    over_ui: bool,
    moved: bool,
    /// The cursor is held and hidden while the right button looks round, and the turn comes
    /// from the mouse's own motion (not from where the cursor is, which jumps at the screen's edge).
    look_raw: bool,
    /// The mouse's motion since the last frame, applied once there.
    look_acc: (f64, f64),
}

#[derive(Default)]
struct Keys {
    /// The arrow keys: up, left, down, right (they move over the map in any camera style).
    arrows: [bool; 4],
    /// How long the flying keys have been held (s).
    fly_held: f64,
    w: bool,
    a: bool,
    s: bool,
    d: bool,
    q: bool,
    e: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
}

pub struct App {
    gfx: Option<Gfx>,
    prefs: Prefs,
    roots: Option<Roots>,
    assets: Option<Assets>,
    lib: Library,
    /// Watches the content folders: new and changed objects, splines and textures are read
    /// again by themselves.
    hot: Option<crate::hot::Watcher>,
    ed: Editor,
    /// Whether the selected object's type is openMapper's own (asked once per type).
    mesh_known: Option<(String, bool)>,
    /// OPENMAPPER_EDIT, done once the selected object's source is open.
    hook_edit: Option<String>,
    /// The tilt and heading the camera had before the plan view took over.
    pre_2d: Option<(f64, f64)>,
    /// A cursor held on the ground for a picture (OPENMAPPER_KNIFE), whatever the mouse does.
    pinned_cursor: Option<DVec3>,
    cam: Camera,
    /// The place the loaded window of tiles was last centred on (tile streaming on). It follows
    /// the camera, one tile at a time.
    stream_at: Option<DVec2>,
    /// When the last input came: a window nobody touches redraws slower.
    last_input: Instant,
    /// The tiles loaded now, and what they were made from.
    stream_set: Option<(Option<std::collections::HashSet<crate::doc::TileKey>>, (usize, u64, u64))>,
    ui: UiState,
    mouse: Mouse,
    keys: Keys,
    last: Instant,
    swatches: HashMap<String, egui::TextureHandle>,
    drive: crate::drive::Drive,
    texture_files: Vec<String>,
    /// The ground textures being looked for (on a thread of its own: a big installation's
    /// folders took long enough to freeze the window).
    texture_scan: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    /// The maps of the installation, listed on a thread of their own at the start.
    maps_scan: Option<std::sync::mpsc::Receiver<Vec<install::MapEntry>>>,
    /// How many assets the switch catalogue was made from (made again when the library changes).
    switches_for: usize,
    game: Option<PathBuf>,
    /// Open this map once the window is there (the command line).
    open_at_start: Option<PathBuf>,
    quit: bool,
    /// The 3D view between the panels (points).
    view: egui::Rect,
    frames: u64,
    /// `OPENMAPPER_SHOT=file.png`: save the window's picture after that many frames and end.
    shot: Option<(PathBuf, u64)>,
    autosave: crate::doc::autosave::Timer,
    /// Ctrl+S writing the map on its own thread: the view keeps drawing until it finishes.
    save_flight: Option<std::sync::mpsc::Receiver<anyhow::Result<crate::doc::save::SaveStamp>>>,
    /// An autosave left by a session that did not end normally, offered back.
    recover: Option<crate::doc::autosave::Meta>,
    /// The open map kept in step with its files on disk.
    sync: crate::ui_sync::MapSync,
    /// The Lines window.
    tt: crate::ui_timetable::TimetableUi,
    /// The Traffic and AI window.
    traffic: crate::ui_traffic::TrafficUi,
    pbr: crate::ui_pbr::PbrWindow,
    road_types: crate::ui_roads::RoadTypes,
    spline_ed: crate::ui_spline::SplineEditor,
    cj: crate::ui_cjunction::ComplexJunctions,
    crossing: crate::ui_crossing::CrossingPaths,
    scripts: crate::ui_script::ScriptsUi,
    map_settings: crate::ui_mapsettings::MapSettings,
    calendar: crate::ui_calendar::CalendarWindow,
    signals: crate::ui_signals::SignalWindow,
    trolley: crate::ui_trolley::TrolleyWindow,
    chrono: crate::ui_chrono::ChronoWindow,
    /// The Satellite and terrain window and the overlay on the ground.
    geo: crate::ui_geo::GeoUi,
    osm: crate::ui_osm::OsmUi,
    /// Map > GPS tracks to trace.
    trace: crate::ui_trace::TraceWindow,
    /// The import dialog of models, pictures and drawings.
    importer: crate::import3d::dialog::Importer,
    /// Map > Check in openOMSI.
    gamecheck: crate::gamecheck::GameCheck,
    /// Getting started.
    guide: crate::ui_guide::Guide,
    /// File > Multiplayer: the session, when there is one.
    collab: crate::collab::Collab,
    updater: crate::updater::Updater,
    /// A full-size picture of the view is taken this frame (View menu, F12).
    snapshot: bool,
    snapshot_done: bool,
    /// An action the user allowed to drop unsaved changes is being carried out.
    unguarded: bool,
}

/// The object's own yaw in the world (degrees), as the matrix its frame is drawn with has it.
fn object_yaw(m: &glam::Mat4) -> f64 {
    let f = m.transform_vector3(DVec3::Y.as_vec3()).as_dvec3().truncate();
    if f.length() < 1e-6 {
        0.0
    } else {
        crate::roads::heading_of(f)
    }
}

/// A joint gathered in the map's frame, written in the crossing object's: where it is, and the
/// way it runs, turned by the object's own yaw. The paths of the file are kept in the object's
/// frame, and a joint left in the map's is ten million metres from them - taken as it stands,
/// it makes a join out there (a radius of millions, a length past the file's limit).
fn joint_in_object(j: crate::crossing_edit::Joint, world: DVec3, m: &glam::Mat4) -> crate::crossing_edit::Joint {
    let local = m.inverse().transform_point3((j.pos - world).as_vec3()).as_dvec3();
    crate::crossing_edit::Joint {
        pos: local,
        heading: crate::roads::norm_deg(j.heading - object_yaw(m)),
        slope: j.slope,
        flow: j.flow,
        dir: j.dir,
        travel: crate::roads::norm_deg(j.travel - object_yaw(m)),
        geom: crate::roads::norm_deg(j.geom - object_yaw(m)),
        kind: j.kind,
    }
}

/// The joints as the map draws them: each one's point in the world, and the joint itself left
/// as it is. That split is the whole point - the dot is the map's, the joint is the object's
/// (the frame the crossing's paths are written in), and a joint converted a second time lands
/// millions of metres away and answers no click at all.
fn nearby_on_map(joints: &[crate::crossing_edit::Joint], world: DVec3, m: &glam::Mat4) -> Vec<(DVec3, crate::crossing_edit::Joint)> {
    joints.iter().map(|j| (world + m.transform_point3(j.pos.as_vec3()).as_dvec3(), *j)).collect()
}

/// The green circles actually drawn. Every end of the crossing's own paths is kept: a reach
/// and a cap used to drop the far ones, and turning the view brought them back. Neighbours
/// stay the nearest, and only those within `reach` of the view.
fn cull_nearby(items: Vec<(DVec3, crate::crossing_edit::Joint)>, own: usize, centre: DVec2, reach: f64, cap: usize) -> Vec<(DVec3, crate::crossing_edit::Joint)> {
    let mut mine = Vec::new();
    let mut ext = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if i < own {
            mine.push(item);
            continue;
        }
        let d = (item.0.truncate() - centre).length();
        if d <= reach {
            ext.push((d, item));
        }
    }
    ext.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = mine;
    out.extend(ext.into_iter().take(cap).map(|(_, j)| j));
    out
}

impl App {
    pub fn new(open: Option<PathBuf>) -> App {
        let prefs = Prefs::load();
        // (OPENMAPPER_LANG=en|ru: checks of either language without a person at the screen)
        i18n::set(i18n::from_code(&std::env::var("OPENMAPPER_LANG").unwrap_or_else(|_| prefs.language.clone())));
        let mut app = App {
            gfx: None,
            prefs,
            roots: None,
            assets: None,
            lib: Library::default(),
            hot: None,
            mesh_known: None,
            hook_edit: None,
            pre_2d: None,
            ed: Editor::default(),
            pinned_cursor: None,
            cam: Camera::default(),
            stream_at: None,
            last_input: Instant::now(),
            stream_set: None,
            ui: UiState::default(),
            mouse: Mouse::default(),
            keys: Keys::default(),
            last: Instant::now(),
            swatches: HashMap::new(),
            drive: Default::default(),
            texture_files: Vec::new(),
            texture_scan: None,
            maps_scan: None,
            switches_for: 0,
            game: install::find_game(),
            open_at_start: open,
            quit: false,
            view: egui::Rect::NOTHING,
            frames: 0,
            tt: crate::ui_timetable::TimetableUi::new(),
            traffic: Default::default(),
            pbr: Default::default(),
            road_types: Default::default(),
            spline_ed: Default::default(),
            cj: Default::default(),
            crossing: Default::default(),
            scripts: Default::default(),
            map_settings: Default::default(),
            calendar: Default::default(),
            signals: Default::default(),
            trolley: Default::default(),
            chrono: Default::default(),
            geo: Default::default(),
            osm: Default::default(),
            trace: Default::default(),
            importer: Default::default(),
            gamecheck: Default::default(),
            guide: Default::default(),
            collab: Default::default(),
            updater: crate::updater::Updater::new(),
            snapshot: false,
            snapshot_done: false,
            unguarded: false,
            shot: std::env::var_os("OPENMAPPER_SHOT").map(|p| (PathBuf::from(p), std::env::var("OPENMAPPER_SHOT_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(90))),
            autosave: Default::default(),
            save_flight: None,
            recover: None,
            sync: Default::default(),
        };
        crate::logging::stage("looking for OMSI 2 and the content");
        app.setup_roots();
        // OPENMAPPER_NEWMAP: the New map dialog open at the start (checks without a person at the screen)
        if std::env::var_os("OPENMAPPER_NEWMAP").is_some() {
            app.ui.new_map = Some(Default::default());
        }
        // OPENMAPPER_TIME="5,12.5": the view's clock running at 5x from 12:30 (checks of the
        // speeds without a person at the screen, as OPENMAPPER_SHOT is)
        if let Some(v) = std::env::var_os("OPENMAPPER_TIME") {
            let s = v.to_string_lossy();
            let mut parts = s.split(',');
            let speed = parts.next().and_then(|p| p.trim().parse::<f32>().ok());
            let hour = parts.next().and_then(|p| p.trim().parse::<f32>().ok());
            if let Some(speed) = speed.filter(|s| s.is_finite() && *s > 0.0) {
                app.ui.time_speed = speed;
            }
            if let Some(hour) = hour.filter(|h| h.is_finite()) {
                app.ui.daytime = Some(hour.rem_euclid(24.0));
                app.ui.time_flows = true;
            }
        }
        // OPENMAPPER_SPLINE=<file.sli>: the spline editor open on it (checks without a person
        // at the screen)
        if let Some(p) = std::env::var_os("OPENMAPPER_SPLINE") {
            app.spline_ed.open_path(std::path::Path::new(&p));
        }
        // OPENMAPPER_MULTIPLAYER: File > Multiplayer open at the start
        app.ed.apply_snap_settings(app.prefs.snap);
        app.ed.apply_plant_settings(&app.prefs.plant);
        app.collab.open = std::env::var_os("OPENMAPPER_MULTIPLAYER").is_some();
        // OPENMAPPER_HELP=1: Help > Controls open (checks of the keys without a person at the
        // screen); OPENMAPPER_KEYS=mapper|omsi|blender: that set of keys (and OMSI 2's mouse)
        if let Ok(k) = std::env::var("OPENMAPPER_KEYS") {
            app.prefs.omsi_controls = k == "omsi";
            app.prefs.keys_set = k;
        }
        if std::env::var_os("OPENMAPPER_HELP").is_some() {
            app.ui.help_open = true;
            app.ui.settings_tab = 3;
        }
        app
    }

    fn setup_roots(&mut self) {
        let Some(omsi) = install::find_omsi_root(&self.prefs) else {
            log::warn!("no OMSI 2 installation found");
            return;
        };
        log::info!("OMSI 2: {}", omsi.display());
        let roots = Roots::new(omsi);
        self.assets = Some(Assets::new(roots.omsi.clone(), roots.content.clone()));
        self.lib.start_scan(&roots);
        // (every map's global.cfg is read to name it: a long list on a slow disk is not waited for)
        let (tx, rx) = std::sync::mpsc::channel();
        let listed = roots.clone();
        std::thread::spawn(move || {
            let _ = tx.send(install::list_maps(&listed));
        });
        self.maps_scan = Some(rx);
        self.ui.favourites = self.prefs.favourites.clone();
        self.ui.recent_assets = self.prefs.recent_assets.clone();
        self.ui.rule_presets = self.prefs.rule_presets.clone();
        self.scan_textures(&roots);
        self.ed.content_dir = Some(roots.content.clone());
        self.ed.road_styles = crate::road_maker::Styles::load(&roots.content);
        self.ed.asphalt = crate::junction::asphalt_texture(&roots.omsi);
        // (a picture taken by a script, or a check of the spline editor, offers no autosave: it
        // would cover the view, and is left for the person to answer next time)
        self.recover = if std::env::var_os("OPENMAPPER_SHOT").is_some() || std::env::var_os("OPENMAPPER_SPLINE").is_some() { None } else { crate::doc::autosave::pending(&roots.content) };
        if let Some(g) = &mut self.gfx {
            g.renderer.roots = vec![roots.content.clone(), roots.omsi.clone()];
        }
        // (not in the screenshot and check runs: nothing there waits for a change)
        self.hot = if self.shot.is_none() { Some(crate::hot::Watcher::start(roots.content.clone(), roots.omsi.clone())) } else { None };
        self.roots = Some(roots);
    }

    fn init_gfx(&mut self, el: &ActiveEventLoop) -> anyhow::Result<()> {
        let mut attrs = Window::default_attributes().with_title("openMapper").with_inner_size(winit::dpi::LogicalSize::new(std::env::var("OPENMAPPER_WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(1440.0), 900.0)).with_min_inner_size(winit::dpi::LogicalSize::new(900.0, 600.0)).with_window_icon(winit::window::Icon::from_rgba(crate::icon::rgba(64), 64, 64).ok());
        // (a screenshot run stays on top: a window under another gets no frames to take)
        if self.shot.is_some() {
            attrs = attrs.with_window_level(winit::window::WindowLevel::AlwaysOnTop).with_active(false);
        }
        crate::logging::stage("creating the window");
        let window = Arc::new(el.create_window(attrs)?);
        crate::logging::stage("starting the graphics card");
        self.cam.tune = self.prefs.cam_tune.sane();
        self.cam.fly_speed = self.cam.tune.fly_speed;
        let mut gpu = Gpu::new(window.clone(), crate::gpu::Api::of(&self.prefs.graphics_api))?;
        crate::logging::stage("first frames");
        let quality = crate::render::quality::Quality::from_code(&self.prefs.graphics);
        gpu.set_samples(quality.samples());
        let mut renderer = Renderer::new(&gpu, quality);
        if let Some(r) = &self.roots {
            renderer.roots = vec![r.content.clone(), r.omsi.clone()];
        }
        let egui_ctx = egui::Context::default();
        // (not for a picture of the window: it must not depend on how the last run left it)
        if std::env::var_os("OPENMAPPER_SHOT").is_none() {
            install::load_ui_memory(&egui_ctx);
        }
        ui::style(&egui_ctx);
        // OPENMAPPER_THEME=dark|light|system: that theme for this run (checks of both)
        crate::theme::Choice::from_code(&std::env::var("OPENMAPPER_THEME").unwrap_or_else(|_| self.prefs.theme.clone())).apply(&egui_ctx);
        if self.prefs.ui_scale > 0.0 {
            egui_ctx.set_zoom_factor(self.prefs.ui_scale.clamp(0.5, 2.0));
        }
        // OPENMAPPER_UI_SCALE=<factor>: the interface this size (a long panel whole in a check)
        if let Some(z) = std::env::var("OPENMAPPER_UI_SCALE").ok().and_then(|z| z.parse::<f32>().ok()) {
            egui_ctx.set_zoom_factor(z.clamp(0.5, 2.0));
        }
        let egui_state = egui_winit::State::new(egui_ctx.clone(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), window.theme(), Some(gpu.device.limits().max_texture_dimension_2d as usize));
        let egui_renderer = egui_wgpu::Renderer::new(&gpu.device, gpu.config.format, egui_wgpu::RendererOptions { msaa_samples: 1, depth_stencil_format: None, dithering: true, predictable_texture_filtering: false });
        log::info!("graphics: {}", gpu.adapter_name);
        self.gfx = Some(Gfx { window, gpu, renderer, egui_ctx, egui_state, egui_renderer });
        if let Some(p) = self.open_at_start.take() {
            self.open_map(&p);
        }
        Ok(())
    }

}

/// The textures a map's ground can be painted with: the installation's and the content
/// folder's `Texture` folders (pictures only).
/// How far a point of the window is from a line on the screen: the nearest point of the
/// segment `a`–`b` (a click between two samples of a path still lands on it).
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let len2 = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if len2 < 1e-9 { 0.0 } else { ((ap.0 * ab.0 + ap.1 * ab.1) / len2).clamp(0.0, 1.0) };
    let q = (a.0 + ab.0 * t, a.1 + ab.1 * t);
    ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt()
}

fn ground_texture_files(roots: &Roots) -> Vec<String> {
    // the installation's ground textures first; then those of the objects and splines
    // (ballast, cobbles, slabs: maps paint with them too, Spandau with `Schotter.bmp`)
    let mut out: Vec<String> = Vec::new();
    let mut more: Vec<String> = Vec::new();
    let image = |p: &Path| {
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let lower = p.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
        // (night maps, light maps, normal and PBR maps are not ground)
        matches!(ext.as_str(), "bmp" | "dds" | "jpg" | "png" | "tga") && !lower.contains("_night") && !lower.contains("_lm") && !lower.ends_with("_nn") && !lower.contains("_normal")
    };
    let add = |list: &mut Vec<String>, rel: String| {
        if !list.iter().any(|o| o.eq_ignore_ascii_case(&rel)) {
            list.push(rel);
        }
    };
    // every `texture` folder below a folder, as paths relative to the root
    fn texture_dirs(dir: &Path, rel: &str, out: &mut Vec<(PathBuf, String)>, depth: usize) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let r = format!("{rel}\\{name}");
            if name.eq_ignore_ascii_case("texture") {
                out.push((p, r));
            } else if depth < 6 {
                texture_dirs(&p, &r, out, depth + 1);
            }
        }
    }
    for r in roots.all() {
        let Ok(rd) = std::fs::read_dir(r) else { continue };
        for e in rd.flatten() {
            let top = e.file_name().to_string_lossy().to_string();
            if !e.path().is_dir() {
                continue;
            }
            let mut dirs = Vec::new();
            if top.eq_ignore_ascii_case("texture") {
                dirs.push((e.path(), "Texture".to_string()));
            } else if top.eq_ignore_ascii_case("sceneryobjects") || top.eq_ignore_ascii_case("splines") {
                texture_dirs(&e.path(), &top, &mut dirs, 0);
            } else {
                continue;
            }
            let main = top.eq_ignore_ascii_case("texture");
            for (dir, rel) in dirs {
                let Ok(files) = std::fs::read_dir(&dir) else { continue };
                for f in files.flatten() {
                    if image(&f.path()) {
                        let r = format!("{rel}\\{}", f.file_name().to_string_lossy());
                        if main { add(&mut out, r) } else { add(&mut more, r) }
                    }
                }
            }
        }
    }
    out.sort_by_key(|s| s.to_lowercase());
    more.sort_by_key(|s| s.to_lowercase());
    out.extend(more);
    out
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_none() {
            if let Err(e) = self.init_gfx(el) {
                log::error!("could not open the window: {e:#}");
                let _ = rfd::MessageDialog::new().set_title("openMapper").set_description(format!("{}\n\n{e:#}", tr("The graphics could not be started.", "Не удалось запустить графику."))).set_level(rfd::MessageLevel::Error).show();
                el.exit();
            }
        }
        el.set_control_flow(ControlFlow::Poll);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(g) = self.gfx.as_mut() else { return };
        // (a screenshot run takes no input: keys typed into another window must not reach it)
        if self.shot.is_some() && matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } | WindowEvent::Ime(_)) {
            return;
        }
        if !matches!(event, WindowEvent::RedrawRequested | WindowEvent::Occluded(_)) {
            self.last_input = Instant::now();
        }
        let resp = g.egui_state.on_window_event(&g.window, &event);
        // (the interface's points, not the window's: the menu scale sets how many pixels one is, and
        // the viewport and the pointer are measured in the same ones)
        let scale = g.egui_ctx.pixels_per_point();
        match event {
            WindowEvent::CloseRequested => {
                self.do_action(Action::Quit, el);
            }
            WindowEvent::Resized(s) => g.gpu.resize(s.width, s.height),
            WindowEvent::RedrawRequested => {
                self.frame(el);
            }
            WindowEvent::ModifiersChanged(m) => {
                self.keys.shift = m.state().shift_key();
                // (Shift while drawing a road: a straight)
                self.ed.straight_lock = self.keys.shift;
                self.ed.replan = true;
                self.keys.ctrl = m.state().control_key() || m.state().super_key();
                self.ed.ctrl_held = self.keys.ctrl;
                self.ed.shift_held = self.keys.shift;
                let alt = m.state().alt_key();
                // (Alt / Option goes down: the camera will orbit round the point under the cursor;
                // Unity orbits round the point looked at)
                if alt && !self.keys.alt && !self.mouse.over_ui && !self.fly_style() {
                    if let Some(c) = self.ed.cursor {
                        self.cam.set_pivot(c);
                    }
                }
                self.keys.alt = alt;
            }
            WindowEvent::Focused(_) => {
                // (keys and buttons let go of in another window, after Alt + Tab, never come
                // up here: the camera would fly on by itself. Whatever was held is let go of)
                self.keys = Keys::default();
                self.ed.ctrl_held = false;
                self.ed.shift_held = false;
                self.ed.straight_lock = false;
                self.mouse.right = false;
                self.mouse.middle = false;
                self.mouse.grab = false;
                self.mouse.alt_orbit = false;
                self.mouse.grab_anchor = None;
                self.mouse.look_acc = (0.0, 0.0);
                if self.mouse.look_raw {
                    self.mouse.look_raw = false;
                    let _ = g.window.set_cursor_grab(winit::window::CursorGrabMode::None);
                    g.window.set_cursor_visible(true);
                }
            }
            // (a key the system says is down as the window gets the focus: not one pressed
            // here, and one stuck down in Windows would fly the camera at every start)
            WindowEvent::KeyboardInput { event, is_synthetic: true, .. } if event.state == ElementState::Pressed => {}
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                let code = match event.physical_key {
                    PhysicalKey::Code(c) => Some(c),
                    _ => None,
                };
                let mut typing = g.egui_ctx.egui_wants_keyboard_input();
                // (Ctrl/Cmd + Z, Y: the map's undo even from a text field, which lets go of
                // the keyboard; its own text undo would only undo half of the edit)
                // (a script's code editor keeps its own undo)
                if typing && pressed && self.keys.ctrl && matches!(code, Some(KeyCode::KeyZ) | Some(KeyCode::KeyY) | Some(KeyCode::KeyD)) && !crate::ui_code::has_focus(&g.egui_ctx) {
                    g.egui_ctx.memory_mut(|m| m.stop_text_input());
                    typing = false;
                }
                if !typing || !pressed {
                    self.key(code, &event.logical_key, pressed, el);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = (position.x as f32 / scale, position.y as f32 / scale);
                let (dx, dy) = (p.0 - self.mouse.pos.0, p.1 - self.mouse.pos.1);
                self.mouse.pos = p;
                self.mouse.moved = true;
                if let Some(b) = &mut self.ed.select_box {
                    b[1] = p;
                }
                // (a path's end of the crossing being edited, taken on the map: it follows)
                if self.crossing.map_dragging().is_some() {
                    self.crossing_drag_end();
                }
                let h = self.view.height().max(1.0);
                let unity = self.fly_style();
                if self.mouse.right {
                    // (Unity: the eye looks round, Alt + right drag zooms; map style: the view
                    // turns round the point the button went down on, the map following the hand)
                    if self.ui.view_2d {
                        self.cam.pan_screen(dx, dy, h);
                    } else if self.prefs.omsi_controls {
                        // (OMSI 2's editor: held and moved down zooms in, up zooms out)
                        self.cam.zoom(dy * 0.04, self.ed.cursor);
                    } else if unity && self.keys.alt {
                        self.cam.dolly((dx - dy) * 0.02);
                    } else if !self.mouse.look_raw {
                        self.cam.look_pixels(dx, dy);
                    }
                    self.mouse.right_moved += dx.abs() + dy.abs();
                } else if self.mouse.alt_orbit {
                    self.cam.orbit_pixels(if unity { dx } else { -dx }, dy);
                }
                if self.mouse.middle {
                    if self.prefs.omsi_controls && !self.ui.view_2d {
                        // (OMSI 2's editor: the middle button turns the view)
                        self.cam.orbit_pixels(-dx, dy);
                    } else {
                        self.cam.pan_screen(dx, dy, h);
                    }
                } else if self.mouse.grab {
                    match (self.mouse.grab_anchor, self.view_ray()) {
                        (Some(a), Some((o, d))) => self.cam.grab(a, o, d),
                        _ => self.cam.pan_pixels(dx, dy, h),
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                // (the 3D view is an egui panel too, so egui calls every click its own: whether
                // the mouse is over the view is what counts)
                let _ = resp.consumed;
                let over_ui = self.mouse.over_ui;
                match button {
                    MouseButton::Left => {
                        if pressed && !over_ui {
                            self.fresh_hover();
                        }
                        if pressed && !over_ui && self.crossing_pick_on_map() {
                            // (an end of the crossing's paths, taken on the map: the drag
                            // moves it, and no tool of the map does anything with the click)
                        } else if pressed && !over_ui && self.ed.grab.is_some() {
                            // (a click lets the grab go, as Blender's does)
                            self.ed.grab_confirm();
                        } else if pressed && !over_ui && self.ed.rot_dragging() {
                            // (and a click keeps a turn, as Blender's does)
                            self.ed.rot_confirm();
                        } else if pressed && !over_ui && self.crossing_holds() {
                            // (the crossing editor holds the map while it is open: nothing on
                            // it is picked and nothing is moved - no object, no spline, and
                            // not the crossing's own object either. Dragging still pans, so
                            // the crossing can be looked at from another place)
                            if self.keys.alt {
                                self.mouse.alt_orbit = true;
                            } else {
                                self.mouse.grab = true;
                                self.mouse.grab_anchor = self.grab_point();
                            }
                        } else if pressed && !over_ui {
                            // (a handle of the Move / Rotate / Scale gizmo is taken, wherever it is)
                            let on_gizmo = self.ed.gizmo_under_cursor();
                            if self.keys.alt {
                                // Option + drag: turn the camera
                                self.mouse.alt_orbit = true;
                            } else if self.ed.vertex_snap.is_some() || self.ed.edge_snap.is_some() {
                                self.mouse.left = true;
                                self.mouse.press = self.mouse.pos;
                                if let (Some((o, d)), Some(assets)) = (self.view_ray(), self.assets.as_mut()) {
                                    self.ed.hover_ray(assets, &self.lib, o, d);
                                }
                                if let Some(assets) = self.assets.as_mut() {
                                    self.ed.left_press(assets, &self.lib, self.keys.shift);
                                }
                                if self.ed.vertex_snap.is_some() || self.ed.edge_snap.is_some() {
                                    if let (Some((o, d)), Some(assets)) = (self.view_ray(), self.assets.as_mut()) {
                                        self.ed.hover_ray(assets, &self.lib, o, d);
                                    }
                                }
                            } else if self.ed.shape_editing() || self.ed.shape_drawing() {
                                // (a custom shape's vertices: a press on a vertex, an edge or a
                                // handle, a Ctrl+click putting a vertex in, or a vertex of an
                                // outline being clicked out, is the editor's; else a box)
                                let picks = on_gizmo || self.keys.ctrl || self.ed.shape_drawing() || self.ed.shape.as_ref().is_some_and(|s| s.hover.is_some());
                                if picks {
                                    self.mouse.left = true;
                                    self.mouse.press = self.mouse.pos;
                                    if let Some(assets) = self.assets.as_mut() {
                                        self.ed.left_press(assets, &self.lib, self.keys.shift);
                                    }
                                } else {
                                    self.ed.select_box = Some([self.mouse.pos, self.mouse.pos]);
                                }
                            } else if self.ed.mesh.as_ref().map(|m| m.editing).unwrap_or(false) {
                                // (the edit mode: a press picks or takes a handle; on nothing it
                                // draws a box)
                                let picks = on_gizmo || self.ed.mesh.as_ref().map(|m| m.modal_active() || m.hover.is_some()).unwrap_or(false);
                                if picks {
                                    self.mouse.left = true;
                                    self.mouse.press = self.mouse.pos;
                                    if let Some(assets) = self.assets.as_mut() {
                                        self.ed.left_press(assets, &self.lib, self.keys.shift);
                                    }
                                } else {
                                    self.ed.select_box = Some([self.mouse.pos, self.mouse.pos]);
                                }
                            } else if self.ed.placing().is_some() && !on_gizmo {
                                // (a preset from the toolbox goes down where its ghost is)
                                if let Some(assets) = self.assets.as_mut() {
                                    self.ed.left_press(assets, &self.lib, self.keys.shift);
                                }
                            } else if on_gizmo {
                                self.mouse.left = true;
                                self.mouse.press = self.mouse.pos;
                                if let Some(assets) = self.assets.as_mut() {
                                    self.ed.left_press(assets, &self.lib, self.keys.shift);
                                }
                            } else if self.ed.tool == Tool::Select && self.ed.hover.is_none() && self.ed.ruler.is_none() && (self.keys.shift || self.keys.ctrl || self.fly_style()) {
                                // (Unity: a drag on nothing draws a selection box)
                                // Shift / Ctrl + drag on empty ground: a selection box
                                self.ed.select_box = Some([self.mouse.pos, self.mouse.pos]);
                            } else if self.ed.tool == Tool::Select && self.ed.hover.is_none() && self.ed.ruler.is_none() {
                                // drag the map by its empty ground
                                self.mouse.grab = true;
                                self.mouse.grab_anchor = self.grab_point();
                                self.ed.select(None);
                            } else {
                                self.mouse.left = true;
                                self.mouse.press = self.mouse.pos;
                                if let Some(assets) = self.assets.as_mut() {
                                    self.ed.left_press(assets, &self.lib, self.keys.shift);
                                }
                            }
                        } else if !pressed {
                            // (the end of the crossing's path is let go where it stands)
                            self.crossing.let_go();
                            if self.ed.select_box.is_some() {
                                let v = self.view;
                                if let Some(assets) = self.assets.as_mut() {
                                    self.ed.finish_box(assets, &self.cam, (v.min.x, v.min.y, v.width(), v.height()), self.keys.shift);
                                }
                                self.ed.select_box = None;
                            }
                            if self.mouse.left {
                                let (dx, dy) = (self.mouse.pos.0 - self.mouse.press.0, self.mouse.pos.1 - self.mouse.press.1);
                                let dragged = dx * dx + dy * dy > 12.0 * 12.0;
                                if let Some(assets) = self.assets.as_mut() {
                                    self.ed.left_release(assets, &self.lib, dragged);
                                }
                            }
                            self.mouse.left = false;
                            self.mouse.grab = false;
                            self.mouse.alt_orbit = false;
                            self.mouse.grab_anchor = None;
                        }
                    }
                    MouseButton::Right => {
                        if pressed && !over_ui && self.ed.grab.is_some() {
                            // (a right click calls the grab off, as Blender's does)
                            self.ed.grab_cancel();
                        } else if pressed && !over_ui && self.ed.rot_dragging() {
                            // (a right click calls a turn off too)
                            self.ed.rot_cancel();
                        } else if pressed && !over_ui {
                            self.mouse.right = true;
                            self.mouse.right_moved = 0.0;
                            self.mouse.look_acc = (0.0, 0.0);
                            if !self.ui.view_2d && !self.keys.alt && !self.prefs.omsi_controls {
                                let ok = g.window.set_cursor_grab(winit::window::CursorGrabMode::Locked).or_else(|_| g.window.set_cursor_grab(winit::window::CursorGrabMode::Confined)).is_ok();
                                if ok {
                                    g.window.set_cursor_visible(false);
                                }
                                self.mouse.look_raw = ok;
                            }
                        } else if !pressed && self.mouse.right {
                            self.mouse.right = false;
                            if self.mouse.look_raw {
                                self.mouse.look_raw = false;
                                let _ = g.window.set_cursor_grab(winit::window::CursorGrabMode::None);
                                g.window.set_cursor_visible(true);
                                let _ = g.window.set_cursor_position(winit::dpi::PhysicalPosition::new((self.mouse.pos.0 * scale) as f64, (self.mouse.pos.1 * scale) as f64));
                            }
                            // (the crossing editor holds the map: no right-click menu of it,
                            // and nothing of the map is picked by one)
                            if self.mouse.right_moved < 5.0 {
                                self.fresh_hover();
                            }
                            let menu = !self.crossing_holds() && self.mouse.right_moved < 5.0 && self.ed.right_click();
                            if self.crossing_holds() {
                                // (nothing)
                            } else if menu && self.prefs.omsi_controls && !self.keys.shift {
                                // (OMSI 2's editor: a right click on the ground goes there; Shift opens the menu)
                                if let Some(c) = self.ed.cursor {
                                    let d = self.cam.distance;
                                    self.cam.jump_to(c, d);
                                }
                            } else if menu {
                                self.ui.view_menu = Some(crate::ui_menu::ViewMenu { at: egui::pos2(self.mouse.pos.0, self.mouse.pos.1), ground: self.ed.cursor, hit: self.ed.hover });
                            }
                        }
                    }
                    MouseButton::Middle => {
                        self.mouse.middle = pressed && !over_ui;
                        self.mouse.grab_anchor = if self.mouse.middle { self.grab_point() } else { None };
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.mouse.over_ui {
                    return;
                }
                // (a bevel or loop cut going on: the wheel sets its segments or cuts)
                if let Some(m) = self.ed.mesh.as_mut().filter(|m| m.modal_active()) {
                    let y = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => (p.y / 30.0) as f32,
                    };
                    if y.abs() >= 0.5 {
                        m.modal_count(y.signum() as i32);
                    }
                    return;
                }
                let steps = match delta {
                    // (flying: the wheel sets the speed)
                    MouseScrollDelta::LineDelta(_, y) if self.mouse.right => {
                        self.cam.fly_faster(y);
                        self.prefs.cam_tune.fly_speed = self.cam.fly_speed;
                        self.ed.toast(format!("{} {:.0} m/s", tr("Flying speed", "Скорость полёта"), self.cam.fly_speed));
                        return;
                    }
                    MouseScrollDelta::LineDelta(_, y) if self.fly_style() && !self.keys.ctrl && !(self.keys.shift && (matches!(self.ed.tool, Tool::Terrain | Tool::Paint) || (self.ed.tool == Tool::Objects && self.ed.plant_brush))) => {
                        // Unity: the wheel moves towards the point looked at, at once
                        self.cam.dolly(y);
                        return;
                    }
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // a trackpad: two fingers move the map (Option + two fingers turn it),
                    // pinching zooms
                    MouseScrollDelta::PixelDelta(p) => {
                        let (dx, dy) = (p.x as f32 / scale, p.y as f32 / scale);
                        if self.keys.alt {
                            self.cam.orbit_pixels(-dx, -dy);
                        } else if self.fly_style() && !self.keys.ctrl && !self.keys.shift {
                            // Unity on a trackpad: two fingers up and down zoom, sideways pan
                            self.cam.dolly(dy * 0.04);
                            self.cam.pan_screen(dx, 0.0, self.view.height().max(1.0));
                        } else if self.keys.ctrl {
                            self.ed.rotate(dy as f64 * 0.5);
                        } else if self.keys.shift && (matches!(self.ed.tool, Tool::Terrain | Tool::Paint) || (self.ed.tool == Tool::Objects && self.ed.plant_brush)) {
                            self.ed.brush_radius = (self.ed.brush_radius * 1.01f32.powf(dy)).clamp(3.0, 150.0);
                        } else {
                            // (the ground under the cursor moves with the fingers)
                            let v = self.view;
                            let (px, py) = (self.mouse.pos.0 - v.min.x, self.mouse.pos.1 - v.min.y);
                            match self.grab_point() {
                                Some(a) if v.is_positive() => {
                                    let (o, d) = self.cam.ray(px + dx, py + dy, v.width(), v.height());
                                    self.cam.grab(a, o, d);
                                }
                                _ => self.cam.pan_pixels(-dx, -dy, v.height().max(1.0)),
                            }
                        }
                        return;
                    }
                };
                if self.keys.ctrl {
                    self.ed.rotate(steps as f64 * 15.0);
                } else if self.keys.shift && (matches!(self.ed.tool, Tool::Terrain | Tool::Paint) || (self.ed.tool == Tool::Objects && self.ed.plant_brush)) {
                    self.ed.brush_radius = (self.ed.brush_radius * 1.1f32.powf(steps)).clamp(3.0, 150.0);
                } else {
                    self.cam.zoom(steps, self.ed.cursor);
                }
            }
            WindowEvent::PinchGesture { delta, .. } => {
                if !self.mouse.over_ui {
                    if self.fly_style() {
                        self.cam.dolly(delta as f32 * 9.0);
                    } else {
                        self.cam.zoom(delta as f32 * 9.0, self.ed.cursor);
                    }
                }
            }
            WindowEvent::RotationGesture { delta, .. } => {
                if !self.mouse.over_ui {
                    self.cam.orbit_pixels(-delta / 0.35, 0.0);
                }
            }
            WindowEvent::DroppedFile(p) => {
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                // (a GPS track: to trace; a picture dropped with the Tiles tool on: the clicked
                // tile's own picture)
                if ["gpx", "kml", "geojson"].contains(&ext.as_str()) && self.ed.doc.is_some() {
                    self.trace.add_file(&p);
                    self.trace.open = true;
                } else if self.ed.tool != Tool::Tiles || !self.geo.drop_picture(&p, &mut self.ed) {
                    self.import(vec![p]);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: winit::event::DeviceId, event: winit::event::DeviceEvent) {
        if let winit::event::DeviceEvent::MouseMotion { delta } = event {
            if self.mouse.right && self.mouse.look_raw {
                self.mouse.look_acc.0 += delta.0;
                self.mouse.look_acc.1 += delta.1;
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // (nobody at the mouse or keys, the view still: a few frames a second are enough)
        self.poll_save();
        let idle = self.save_flight.is_none() && self.last_input.elapsed().as_secs_f32() > 3.0 && !self.cam.is_moving() && !self.lib.scanning && self.assets.as_ref().map(|a| a.pending == 0).unwrap_or(true) && self.shot.is_none() && !crate::render::profile::enabled();
        if idle {
            if self.last.elapsed().as_millis() >= 50 {
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
            }
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + std::time::Duration::from_millis(50)));
            return;
        }
        el.set_control_flow(ControlFlow::Poll);
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
        // (a hidden window gets no redraws: the screenshot and profiling runs go on anyway)
        if self.shot.is_some() || crate::render::profile::enabled() {
            if self.last.elapsed().as_millis() > 250 {
                self.frame(el);
            }
            // (a timer, so the event loop wakes even when the system lets it sleep)
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + std::time::Duration::from_millis(5)));
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        let _ = self.quit;
        // (a normal end: the changes were saved or dropped when asked; an autosave still
        // offered and not answered stays for the next start)
        if let (Some(r), None) = (&self.roots, &self.recover) {
            crate::doc::autosave::clear(&r.content);
        }
        self.prefs.save();
        if let (Some(g), None) = (&self.gfx, std::env::var_os("OPENMAPPER_SHOT")) {
            install::save_ui_memory(&g.egui_ctx);
        }
    }
}

/// The most tiles loaded at a time with tile streaming on.
const STREAM_TILES: usize = 100;

/// How many tiles a window of streaming holds, as the settings say (0: the usual 100).
fn stream_count(setting: u32) -> usize {
    if setting == 0 { STREAM_TILES } else { setting.clamp(4, 2000) as usize }
}

/// Where the camera itself stands, on the map. Turning the view swings the point looked at
/// and leaves the eye where it is; tiles and aerial photos follow the eye, not that point.
pub(crate) fn camera_on_map(cam: &Camera) -> DVec2 {
    let e = cam.wanted_eye();
    DVec2::new(e.x, e.y)
}

/// The tiles to load, when that changed: the nearest `count` to where the camera stands, so
/// they lie in a circle round the eye and move when the eye does. Turning the view does not
/// move the eye, so the tiles under it stay. The window recentres when the eye enters
/// another tile. `Some((None, _))`: everything (streaming off, or a map that small).
fn stream_window(doc: &Document, on: bool, count: usize, at: &mut Option<DVec2>, cam: &Camera, seen: Option<(usize, u64, u64)>) -> Option<(Option<std::collections::HashSet<crate::doc::TileKey>>, (usize, u64, u64))> {
    if on {
        let cam_at = camera_on_map(cam);
        let moved = at.map(|p| crate::doc::tile_of(p) != crate::doc::tile_of(cam_at)).unwrap_or(true);
        if moved {
            *at = Some(cam_at);
        }
    }
    let centre = if on { at.unwrap_or_else(|| camera_on_map(cam)) } else { *at = None; DVec2::ZERO };
    let stamp = if on { (doc.tiles.len() + count * 1_000_000_000, centre.x.to_bits(), centre.y.to_bits()) } else { (0, 0, 0) };
    if seen == Some(stamp) {
        return None;
    }
    if !on || doc.tiles.len() <= count {
        return Some((None, stamp));
    }
    let half = DVec2::splat(tile_size() * 0.5);
    let mut near: Vec<(f64, crate::doc::TileKey)> = doc.tiles.keys().map(|k| ((tile_origin(*k) + half - centre).length_squared(), *k)).collect();
    near.select_nth_unstable_by(count, |a, b| a.0.total_cmp(&b.0));
    Some((Some(near[..count].iter().map(|n| n.1).collect()), stamp))
}

/// Write the window's picture to a PNG (the screenshot mode).
/// Show a file in the system's file manager.
pub(crate) fn reveal(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(p).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
}

/// A copy of a map in the content folder under a free folder name ("<folder> copy", …), its
/// name marked as a copy; where its global.cfg is.
fn copy_map(roots: &Roots, cfg: &Path) -> anyhow::Result<PathBuf> {
    let src = cfg.parent().ok_or_else(|| anyhow::anyhow!("no folder"))?;
    let folder = src.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "Map".into());
    let maps = roots.content.join("maps");
    let free = (1..).map(|i| if i == 1 { format!("{folder} {}", tr("copy", "копия")) } else { format!("{folder} {} {i}", tr("copy", "копия")) }).find(|n| !maps.join(n).exists()).unwrap();
    let mut doc = Document::load(roots, cfg, |_| {})?;
    doc.dir = maps.join(&free);
    doc.source = Some(src.to_path_buf());
    let name = if doc.global.friendly_name.is_empty() { doc.global.name.clone() } else { doc.global.friendly_name.clone() };
    doc.global.friendly_name = format!("{name} ({})", tr("copy", "копия"));
    doc.global_dirty = true;
    crate::doc::save(&mut doc)?;
    Ok(doc.dir.join("global.cfg"))
}

/// A content folder map's folder moved into `openMapper\bin\maps` (never the installation's).
fn bin_map(content: &Path, cfg: &Path) -> anyhow::Result<()> {
    let dir = cfg.parent().ok_or_else(|| anyhow::anyhow!("no folder"))?;
    anyhow::ensure!(dir.starts_with(content.join("maps")) && dir.is_dir(), "{}", tr("Only maps of the content folder can be moved", "Переносить можно только карты папки контента"));
    let bin = content.join("openMapper").join("bin").join("maps");
    std::fs::create_dir_all(&bin)?;
    let name = dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let to = (1..).map(|i| if i == 1 { bin.join(&name) } else { bin.join(format!("{name} {i}")) }).find(|p| !p.exists()).unwrap();
    std::fs::rename(dir, to)?;
    Ok(())
}

/// Move a content folder asset's file into `openMapper\bin` (same place below it), so it
/// can be put back by hand. Only ever the content folder's own files.
fn bin_asset(content: &Path, rel: &str) -> anyhow::Result<()> {
    let p = omsi_cfg::resolve_path(content, rel);
    anyhow::ensure!(p.starts_with(content) && p.is_file(), "{}", tr("Only assets of the content folder can be deleted", "Удалять можно только ассеты папки контента"));
    let to = content.join("openMapper").join("bin").join(p.strip_prefix(content)?);
    std::fs::create_dir_all(to.parent().unwrap())?;
    std::fs::rename(&p, &to)?;
    Ok(())
}

/// The texture files a road type is drawn with, each once.
fn spline_textures(assets: &mut Assets, rel: &str) -> Vec<PathBuf> {
    let Some(m) = assets.spline(rel) else { return Vec::new() };
    let mut out: Vec<PathBuf> = Vec::new();
    for t in m.materials.iter().filter_map(|mat| mat.texture.clone()) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The texture files an object's model is drawn with, each once.
fn object_textures(assets: &mut Assets, rel: &str) -> Vec<PathBuf> {
    let Some(m) = assets.object(rel) else { return Vec::new() };
    let mut out: Vec<PathBuf> = Vec::new();
    for t in m.parts.iter().flat_map(|p| p.materials.iter()).filter_map(|mat| mat.texture.clone()) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

fn save_shot(gpu: &Gpu, tex: &wgpu::Texture, path: &Path) -> anyhow::Result<()> {
    read_frame(gpu, tex)?.save(path)?;
    Ok(())
}

/// OMSI's map picture: 370 × 280, the middle of the view cut to that shape.
fn save_map_picture(img: image::RgbaImage, crop: [u32; 4], path: &Path) -> anyhow::Result<()> {
    let (w, h) = (crop[2].min(img.width().saturating_sub(crop[0])), crop[3].min(img.height().saturating_sub(crop[1])));
    anyhow::ensure!(w > 8 && h > 8, "the view is too small");
    let (pw, ph) = (370u32, 280u32);
    let (cw, ch) = if w * ph > h * pw { (h * pw / ph, h) } else { (w, w * ph / pw) };
    let (x, y) = (crop[0] + (w - cw) / 2, crop[1] + (h - ch) / 2);
    let cut = image::imageops::crop_imm(&img, x, y, cw, ch).to_image();
    let small = image::imageops::resize(&cut, pw, ph, image::imageops::FilterType::Triangle);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    image::DynamicImage::ImageRgba8(small).to_rgb8().save_with_format(path, image::ImageFormat::Jpeg)?;
    Ok(())
}

/// The window's picture as it was drawn.
pub(crate) fn read_frame(gpu: &Gpu, tex: &wgpu::Texture) -> anyhow::Result<image::RgbaImage> {
    let (w, h) = (tex.width(), tex.height());
    let row = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("shot"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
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
    let bgra = matches!(tex.format().remove_srgb_suffix(), wgpu::TextureFormat::Bgra8Unorm);
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * row + x * 4) as usize;
            let p = &data[i..i + 4];
            let px = if bgra { [p[2], p[1], p[0], 255] } else { [p[0], p[1], p[2], 255] };
            img.put_pixel(x, y, image::Rgba(px));
        }
    }
    Ok(img)
}

// (App's methods, by what they do)
mod actions;
mod frame;
mod input;

#[cfg(test)]
mod tests;
