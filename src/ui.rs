//! The interface, laid out like a desktop editor: a menu bar, a toolbar, the tool's panel
//! on the left (catalogue, brushes, layers), the properties of what is selected on the
//! right, a status bar at the bottom, and the 3D view in the middle. Dialogs are plain
//! windows. Help for whatever the mouse is over goes to the status bar.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{Align, Color32, CornerRadius, Frame, Id, Layout, Margin, RichText, Sense, Stroke, Vec2};

use crate::doc::Sel;
use crate::editor::{Editor, LogicMode, Sample, TerrainMode, Tool, WaterShape};
use crate::i18n::{self, tr, Lang};
use crate::icons::{self, Icon};
use crate::install::{MapEntry, Prefs};
use crate::library::{Category, Kind, Library};
use crate::render::Thumb;
use crate::theme::{self, pal};


/// `s` cut to `max` characters with an ellipsis: a button holding a long name would widen its panel.
pub(crate) fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// `s` cut short to what fits the width left, less `reserve` points (about 7 a character).
pub(crate) fn fit(ui: &egui::Ui, s: &str, reserve: f32) -> String {
    short(s, ((ui.available_width() - reserve) / 7.0).max(8.0) as usize)
}

/// A label that breaks anywhere to fit the panel: a long name or path without spaces would
/// otherwise push the panel wider than its range and break the layout.
pub(crate) fn long_label(ui: &mut egui::Ui, text: &str, style: egui::TextStyle, color: Color32) -> egui::Response {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), style.resolve(ui.style()), color, ui.available_width());
    job.wrap.break_anywhere = true;
    ui.add(egui::Label::new(job).wrap())
}

/// What the interface asks the application to do.
pub enum Action {
    BindKey(crate::controls::Cmd, Option<crate::controls::Chord>),
    ResetKeys,
    NewMap { folder: String, friendly: String, size: i32, options: crate::ui_newmap::NewMapOptions },
    Open(PathBuf),
    OpenDialog,
    Save,
    Close,
    /// A new object of one of the shapes (`primitives::ALL`), to put on the map.
    CreatePrimitive(usize),
    /// The Scripts window.
    Scripts,
    /// A script for the selected object's type: Lua (openOMSI) or OMSI 2's `.osc`.
    ScriptObject { lua: bool },
    /// A junction piece (its file) put onto the free end of a road: tile, id, far end or start.
    JunctionAtEnd(crate::doc::TileKey, i64, bool, String),
    /// Something done to openMapper's own objects (edit mode, join, booleans, export...).
    Mesh(crate::ui_mesh::MeshAction),
    Shape(crate::ui_shape::ShapeAction),
    Play,
    /// A test drive from the start point nearest the view (false), or the view itself seen
    /// in openOMSI with a free camera (true).
    PlayHere(bool),
    /// A test drive in OMSI 2 itself (the map and what it needs copied into its folder).
    PlayOriginal,
    /// Start a test drive as the Test drive window asked.
    DriveStart(crate::drive::Request),
    /// A keyboard command, chosen in the command search instead of pressed.
    RunCmd(crate::controls::Cmd),
    /// Paste at this ground point (the view's menu).
    PasteAt(Option<glam::DVec3>),
    /// The groups kept for other maps.
    SavedGroups,
    Undo,
    Redo,
    Import,
    ChooseOmsi,
    SetLang(Lang),
    /// Place this object at the cursor (a picture dropped from the asset browser).
    PlaceAsset(String),
    /// Show an asset's file in the system's file manager.
    RevealAsset(String),
    /// Move an asset of the content folder into openMapper's bin.
    DeleteAsset(String),
    /// Welcome list: a map's folder shown in the file manager (its global.cfg).
    RevealMap(PathBuf),
    /// Welcome list: a copy of a map made in the content folder under a new name.
    CopyMap(PathBuf),
    /// Welcome list: a content folder map moved into openMapper's bin.
    BinMap(PathBuf),
    /// The Road types window (road maker, junction styles).
    RoadTypes,
    /// The native `.sli` Spline Editor window (optionally opening a specific spline rel path).
    SplineEditor(Option<String>),
    /// A `.sli` spline was saved on disk by the Spline Editor: reload it in the map view.
    SplineSaved(PathBuf),
    /// Reload the spline library and pick this saved `.sli` immediately in the Roads tool.
    SplineUseOnMap(PathBuf),
    /// The complex junction editor window.
    ComplexJunctions,
    /// The crossing path editor window on the picked object (or a crossing picked there).
    CrossingPaths,
    /// Put the crossing being edited in the middle of the map's view, close enough that its
    /// paths fill it.
    CrossingFrame,
    /// The crossing editor saved an object: its rel path is now what the map names. Only that
    /// object's model is read again - the catalogue and the other models stay as they are.
    CrossingSaved(String),
    /// A complex junction drawing put on the map as splines, turned by so many degrees.
    PlaceComplex(Box<crate::cjunction::Layout>, f64),
    /// A drawing written as a custom junction (an object, and a layout for automatic junctions).
    SaveCustomJunction(Box<crate::cjunction::Layout>),
    /// A drawing written as a plain scenery object (an object of the catalogue).
    SaveComplexObject(Box<crate::cjunction::Layout>),
    /// The PBR window on an object's textures.
    PbrForObject(String),
    /// The PBR window on a road type's textures.
    PbrForSpline(String),
    /// The selected roads' lanes made into AI paths of their own.
    DetachLanes,
    /// Objects and splines of the tiles chosen with the Tiles tool, written as one OBJ.
    ExportTiles,
    /// The Logic tool's AI paths drawn as rail lanes, from the openMapper spline made for it.
    RailPathType,
    /// The relief of the whole map taken away, roads and paths laid on the flat ground.
    FlattenTerrain,
    /// The PBR window on a picture chosen from disk.
    PbrMaker,
    /// Content files changed (maps made, imported): read the catalogue and models again,
    /// then say so.
    ReloadContent(String),
    /// A material of an imported object made opaque, cut out or blended: the object's file,
    /// its mesh, the material's texture and use number, the alpha.
    SetAlpha(String, usize, String, i32, u8),
    /// How the mouse moves the camera ("map" or "fly").
    SetCamera(String),
    SetCamTune(crate::camera::Tuning),
    SetGraphicsApi(crate::gpu::Api),
    SetOmsiControls(bool),
    /// The set of keys to start from (openMapper's, OMSI 2's editor's or Blender's).
    SetKeySet(crate::controls::Preset),
    SetTileStreaming(bool),
    /// How many tiles the streaming window holds (it is switched on too).
    SetStreamTiles(u32),
    /// The interface's zoom (1 = as the system has it).
    SetScale(f32),
    /// The interface's colours.
    SetTheme(theme::Choice),
    FocusSelection,
    /// Star a catalogue entry or take its star away.
    ToggleFavourite(String),
    /// The sets of path rules kept under a name, as they are now (saved in the preferences).
    RulePresets(Vec<crate::path_rules::Preset>),
    /// A catalogue entry was chosen (for the recently used list).
    UsedAsset(String),
    /// The 3D view becomes the map's picture (`picture.jpg`).
    ImportMapPicture,
    /// A picture of the view, full size, into the Pictures folder.
    ViewPicture,
    /// The map settings window (money, tickets, years, depot, seasons).
    MapSettings,
    /// The calendar and place window (holidays, time zone, summer time, number plates).
    Calendar,
    /// The signal routes window (railway signals and the track they protect).
    SignalRoutes,
    /// The trolleybus wire window (openOMSI's `trolley.txt`).
    Trolley,
    /// The chrono scenarios window (the map over the years).
    Chrono,
    /// The Lines window opened.
    OpenLines,
    /// The Traffic and AI window opened.
    OpenTraffic,
    /// The Traffic and AI window opened on the depot files.
    Depots,
    /// The map opens with the camera as it is now (`[mapcam]`).
    SetMapCamera,
    Copy,
    Cut,
    Paste,
    Duplicate,
    SelectAll,
    /// Build the road drawn so far.
    BuildRoad,
    /// Tilt selected objects to match the nearest object or spline surface underneath.
    LeanToSurface,
    /// Move the camera over this point (the overview map).
    LookAt(glam::DVec2),
    AddGroundTexture(String),
    /// A ground layer's texture (or its detail texture: true) changed.
    SetGroundTexture(usize, bool, String),
    /// Open or close the Lines window.
    Timetable,
    /// Put the map's folder back as it was before the save kept in this backup (and the
    /// later ones), then open it again.
    RestoreBackup(PathBuf),
    /// File > Reload from disk: the map read again from its files.
    ReloadFromDisk,
    /// Read the open map in again by itself when its files change on disk (or not).
    SetMapWatch(bool),
    /// Read the catalogue and the models in again by themselves when their files change (or not).
    SetContentWatch(bool),
    /// Open or close the Traffic and AI window.
    Traffic,
    /// Open or close the Satellite and terrain window.
    Geo,
    /// Open or close Roads from OpenStreetMap.
    Osm,
    /// View > Season: the textures of a season (`None`: summer's).
    SetSeason(Option<&'static str>),
    /// View > Graphics quality.
    SetGraphics(crate::render::quality::Quality),
    /// Open or close the Getting started guide.
    Guide,
    /// Open or close File > Multiplayer.
    Multiplayer,
    /// Open File > History and branches.
    MapHistory,
    /// Help > Updates.
    Updates,
    /// Map > Tiles from another map (the maps to choose from are listed first).
    MergeTiles,
    /// Open or close GPS tracks to trace.
    Trace,
    /// Save and run the map in openOMSI offscreen with its checks.
    GameCheck,
    /// Save the map and pack it into a .zip to share.
    Export,
    /// A plan of the map as an SVG picture.
    ExportPlan,
    /// Do it without asking about unsaved changes.
    Force(Box<Action>),
    /// Save, then do it; nothing more if the save fails.
    SaveThen(Box<Action>),
    Quit,
}

/// State of the interface that lives between frames.
pub struct UiState {
    pub search: String,
    /// The plan view: looking straight down, north up, the tilt and the turn held.
    pub view_2d: bool,
    /// What a bake of an openMapper object makes; whether booleans keep their cutters; the
    /// UV editor open; the lamps of a signal head to make.
    pub bake: crate::ui_mesh::BakeChoice,
    pub keep_cutters: bool,
    pub uv_open: bool,
    /// The pictures of an edited object's materials.
    pub mesh_pics: crate::ui_tex::TexCache,
    pub uv: crate::ui_uv::UvEditor,
    pub signal_lamps: Vec<crate::editable::Lamp>,
    pub makers: crate::makers::Settings,
    /// Scaling an object in the properties keeps its proportions.
    pub scale_uniform: bool,
    /// Saved views (View menu, Ctrl+1…9).
    pub views: crate::ui_views::Views,
    /// Search for a command (Ctrl+K).
    pub palette: crate::ui_palette::Palette,
    /// Map > Tiles from another map.
    pub merge: crate::ui_merge::MergeWindow,
    pub object_cat: Option<Category>,
    pub spline_cat: Option<Category>,
    pub new_map: Option<crate::ui_newmap::NewMapForm>,
    pub help_open: bool,
    /// The command whose key is being chosen (the next key pressed becomes it).
    pub key_capture: Option<crate::controls::Cmd>,
    /// The words the key list in Settings is cut down to.
    pub key_filter: String,
    /// The tab of the Settings window.
    pub settings_tab: u8,
    pub about_open: bool,
    pub texture_picker: Option<String>,
    /// What the texture picker chooses for: a ground layer's texture or detail texture
    /// (layer, detail), or (None) a new layer.
    pub texture_pick_for: Option<(usize, bool)>,
    pub maps: Vec<MapEntry>,
    /// Waiting for an answer about unsaved changes before doing this.
    pub confirm: Option<Action>,
    /// Help for what the mouse is over, shown in the status bar.
    pub status_help: Option<String>,
    pub welcome_pick: Option<PathBuf>,
    pub minimap: crate::ui_minimap::Minimap,
    pub assets: crate::ui_assets::AssetBrowser,
    pub check: crate::check::Checker,
    pub find: crate::ui_find::Find,
    pub groups: crate::ui_groups::Groups,
    /// The window of the map's earlier versions (backups of its saves).
    pub versions_open: bool,
    /// File > History and branches.
    pub vcs: crate::ui_vcs::VcsWindow,
    /// The window of the edits made (undo and redo by a click).
    pub history_open: bool,
    /// The preferences' starred and recently used assets, for the catalogue.
    pub favourites: Vec<String>,
    pub recent_assets: Vec<String>,
    /// The preferences' sets of path rules kept under a name.
    pub rule_presets: Vec<crate::path_rules::Preset>,
    /// The selected object's file and whether its textures' PBR maps were made here.
    pub pbr_made: Option<(String, bool)>,
    /// The selected object's model, for its properties.
    pub obj_info: Option<ObjInfo>,
    /// The lights of the program the selected object's `[varparent]` runs (its file, the
    /// lights' names), for a signal head's properties.
    pub parent_lights: Option<(String, Vec<String>)>,
    /// The map's `picture.jpg` as shown in the map's properties, with its file time.
    map_picture: Option<(PathBuf, Option<std::time::SystemTime>, Option<egui::TextureHandle>)>,
    /// When the picture's file was last looked at (once a second: a file system call a frame
    /// is wasted while nothing changes).
    map_picture_looked: Option<std::time::Instant>,
    /// The satellite overlay as the View menu and the Tiles tool show it.
    pub geo: crate::ui_geo::Bridge,
    /// The Objects tab of the Select panel: everything on the map by folder.
    pub outliner: crate::ui_outliner::Outliner,
    /// The view's right-click menu, while it is open.
    pub view_menu: Option<crate::ui_menu::ViewMenu>,
    /// The Terrain tool's height map export and import.
    pub heightmap: crate::heightmap::HeightMapUi,
    /// The Paint tool's rule by slope and height.
    pub autopaint: crate::autopaint::Rule,
    /// The hour the view is lit at (View menu; None: plain day as openOMSI's).
    pub daytime: Option<f32>,
    /// Whether that hour runs on while the editor is open (View menu).
    pub time_flows: bool,
    /// How many times faster than the normal run both clocks go (View menu; for testing:
    /// 1 is the minute-a-second day and the lamps' own seconds).
    pub time_speed: f32,
    /// The season the view shows (View menu; None: summer).
    pub season: Option<&'static str>,
    /// The maps' pictures on the welcome screen, small (None: the map has none).
    welcome_pictures: HashMap<PathBuf, Option<egui::TextureHandle>>,
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            search: String::new(),
            view_2d: false,
            bake: Default::default(),
            keep_cutters: false,
            uv_open: false,
            mesh_pics: Default::default(),
            uv: Default::default(),
            signal_lamps: vec![crate::editable::Lamp::Red, crate::editable::Lamp::Yellow, crate::editable::Lamp::Green],
            makers: Default::default(),
            scale_uniform: true,
            views: Default::default(),
            palette: Default::default(),
            merge: Default::default(),
            object_cat: None,
            spline_cat: None,
            new_map: None,
            help_open: false,
            key_capture: None,
            key_filter: String::new(),
            settings_tab: 0,
            about_open: false,
            texture_picker: None,
            texture_pick_for: None,
            maps: Vec::new(),
            confirm: None,
            status_help: None,
            welcome_pick: None,
            minimap: crate::ui_minimap::Minimap::new(),
            assets: Default::default(),
            check: Default::default(),
            find: Default::default(),
            groups: Default::default(),
            versions_open: false,
            vcs: Default::default(),
            history_open: false,
            favourites: Vec::new(),
            rule_presets: Vec::new(),
            recent_assets: Vec::new(),
            pbr_made: None,
            obj_info: None,
            parent_lights: None,
            map_picture: None,
            map_picture_looked: None,
            geo: Default::default(),
            outliner: Default::default(),
            view_menu: None,
            heightmap: Default::default(),
            autopaint: Default::default(),
            daytime: None,
            time_flows: false,
            time_speed: 1.0,
            season: None,
            welcome_pictures: HashMap::new(),
        }
    }
}

/// One mesh of a model.
#[derive(Clone)]
pub struct PieceInfo {
    pub triangles: usize,
    /// Each material: its texture's name, which use of that texture it is, and its alpha (0
    /// opaque, 1 cut out, 2 blended).
    pub materials: Vec<(String, i32, u8)>,
}

/// What the properties show of a selected object's model.
#[derive(Clone)]
pub struct ObjInfo {
    pub file: String,
    pub size: [f32; 3],
    pub triangles: usize,
    /// Its textures' names and whether they have PBR maps.
    pub textures: Vec<(String, bool)>,
    /// What its labels mean (empty: it reads none; an empty name: unnamed).
    pub labels: Vec<String>,
    /// Its meshes, as the file had them, with the transparency of their materials.
    pub pieces: Vec<PieceInfo>,
    /// How many paths (lanes) it has.
    pub paths: usize,
    /// How many points it has to hang other objects on (`[new_attachment]`).
    pub attach_points: usize,
    /// Its traffic light program's lights (a crossing).
    pub lights: Vec<String>,
    /// A signal head showing one light of its parent's program.
    pub light_head: bool,
}

/// Facts for the status bar.
#[derive(Default)]
pub struct Status {
    pub cursor: Option<glam::DVec3>,
    pub loading: usize,
    pub gpu: String,
    pub cam: Option<crate::ui_minimap::CamView>,
}

pub fn style(ctx: &egui::Context) {
    ctx.set_fonts(icons::fonts());
    for (t, p) in [(egui::Theme::Dark, &theme::DARK), (egui::Theme::Light, &theme::LIGHT)] {
        ctx.set_visuals_of(t, visuals(p));
        ctx.style_mut_of(t, |s| {
            s.spacing.item_spacing = Vec2::new(6.0, 4.0);
            s.spacing.button_padding = Vec2::new(7.0, 3.0);
            s.spacing.interact_size = Vec2::new(36.0, 22.0);
            s.spacing.slider_width = 150.0;
            s.spacing.menu_margin = Margin::same(4);
            s.spacing.window_margin = Margin::same(10);
            use egui::{FontId, TextStyle};
            s.text_styles.insert(TextStyle::Body, FontId::proportional(13.0));
            s.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
            s.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));
            s.text_styles.insert(TextStyle::Heading, FontId::proportional(16.0));
            s.interaction.tooltip_delay = 10.0;
        });
    }
}

/// egui's look made from one of the palettes.
fn visuals(p: &theme::Palette) -> egui::Visuals {
    let mut v = if p.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = p.panel;
    v.window_fill = p.window;
    v.faint_bg_color = p.row_alt;
    v.extreme_bg_color = p.field;
    v.text_edit_bg_color = Some(p.field);
    v.code_bg_color = p.bar;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(3);
    // (a light window needs a wider, fainter shadow to lift off the panels)
    v.window_shadow = egui::Shadow { offset: [0, 4], blur: if p.light { 16 } else { 12 }, spread: 0, color: p.shadow };
    v.popup_shadow = egui::Shadow { offset: [0, 2], blur: if p.light { 8 } else { 6 }, spread: 0, color: p.shadow };
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.selection_text);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.separator);
    v.widgets.inactive.bg_fill = p.widget;
    v.widgets.inactive.weak_bg_fill = p.button;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.widget_stroke);
    v.widgets.hovered.weak_bg_fill = p.button_hover;
    v.widgets.hovered.bg_fill = p.widget_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.widget_stroke_hover);
    v.widgets.active.weak_bg_fill = p.widget_active;
    v.widgets.active.bg_fill = p.widget_active;
    if p.light {
        v.widgets.open.weak_bg_fill = p.widget_active;
        v.widgets.noninteractive.fg_stroke.color = p.text;
        v.widgets.inactive.fg_stroke.color = p.text;
        v.widgets.hovered.fg_stroke.color = p.text_strong;
        v.widgets.active.fg_stroke.color = p.text_strong;
        v.widgets.open.fg_stroke.color = p.text_strong;
        v.widgets.active.bg_stroke = Stroke::new(1.0, p.widget_stroke_hover);
    }
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(3);
    }
    v
}

/// Note help for the status bar when the mouse is over `r`.
fn help(st: &mut UiState, r: &egui::Response, text: impl Into<String>) {
    if r.hovered() {
        st.status_help = Some(text.into());
    }
}

/// A flat toolbar button with an icon; `on` draws it pressed.
fn tool_button(ui: &mut egui::Ui, icon: Icon, on: bool, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if (on || resp.is_pointer_button_down_on()) && enabled {
        pal().pressed
    } else if resp.hovered() && enabled {
        pal().hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(3), fill);
    if on {
        ui.painter().rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, pal().pressed_stroke), egui::StrokeKind::Inside);
        ui.painter().line_segment([rect.left_bottom() + Vec2::new(4.0, -1.5), rect.right_bottom() + Vec2::new(-4.0, -1.5)], Stroke::new(2.0, pal().accent));
    }
    let fg = if !enabled {
        pal().text_off
    } else if on {
        pal().text_strong
    } else {
        pal().text
    };
    icons::paint(ui.painter(), icon, rect.center(), 20.0, fg);
    resp
}

/// An icon button without a frame, its hint on hover (the small ones in lists' rows).
pub(crate) fn small_button(ui: &mut egui::Ui, icon: Icon, hint: &str) -> bool {
    ui.add(egui::Button::new(icon.text(16.0)).frame(false).min_size(Vec2::new(20.0, 20.0))).on_hover_text(hint).clicked()
}

/// A check box kept to one line (in tables and rows); whether it was clicked.
pub(crate) fn check_line(ui: &mut egui::Ui, on: bool, text: &str) -> bool {
    let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
    let size = Vec2::new(24.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let vis = ui.style().interact(&resp);
    let col = if on { pal().accent } else { vis.fg_stroke.color };
    icons::paint(ui.painter(), if on { Icon::CheckOn } else { Icon::CheckOff }, egui::pos2(rect.left() + 9.0, rect.center().y), 20.0, col);
    ui.painter().galley(egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5), galley, vis.text_color());
    resp.clicked()
}

/// A check box drawn with Material Symbols' own boxes (egui's are drawn with lines).
pub(crate) fn check(ui: &mut egui::Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let mut resp = boxed_label(ui, text, if *on { Icon::CheckOn } else { Icon::CheckOff }, *on);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// A radio button drawn with Material Symbols' own circles.
fn radio(ui: &mut egui::Ui, on: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    boxed_label(ui, text, if on { Icon::RadioOn } else { Icon::RadioOff }, on)
}

/// A box or circle and its text. A long text wraps in the panel as egui's own labels do
/// instead of widening it; the box stays by its first line.
fn boxed_label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, icon_of: Icon, on: bool) -> egui::Response {
    let (icon, gap) = (18.0, 6.0);
    let galley = text.into().into_galley(ui, Some(ui.wrap_mode()), (ui.available_width() - icon - gap).max(40.0), egui::TextStyle::Button);
    let size = Vec2::new(icon + gap + galley.size().x, galley.size().y.max(icon + 2.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let vis = ui.style().interact(&resp);
    let col = if on { pal().accent } else { vis.fg_stroke.color };
    let lines = galley.rows.len().max(1) as f32;
    let (mid, top) = if lines > 1.0 {
        let row = galley.size().y / lines;
        (rect.top() + row * 0.5, rect.top())
    } else {
        (rect.center().y, rect.center().y - galley.size().y * 0.5)
    };
    icons::paint(ui.painter(), icon_of, egui::pos2(rect.left() + icon * 0.5, mid), icon + 2.0, col);
    let text_color = vis.text_color();
    ui.painter().galley(egui::pos2(rect.left() + icon + gap, top), galley, text_color);
    resp
}

/// The open / closed arrow of a collapsing group, as Material Symbols draws it.
fn group_icon(ui: &mut egui::Ui, openness: f32, resp: &egui::Response) {
    let col = ui.style().interact(resp).fg_stroke.color;
    icons::paint(ui.painter(), if openness > 0.5 { Icon::ExpandMore } else { Icon::ChevronRight }, resp.rect.center(), 18.0, col);
}

/// The drop-down arrow of a combo box, as Material Symbols draws it.
fn combo_icon(ui: &egui::Ui, rect: egui::Rect, vis: &egui::style::WidgetVisuals, _open: bool) {
    icons::paint(ui.painter(), Icon::ExpandMore, rect.center(), 18.0, vis.fg_stroke.color);
}

pub(crate) fn section(ui: &mut egui::Ui, icon: Icon, title: &str) {
    Frame::new().fill(pal().header).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(icon.text(14.0).color(pal().text_dim));
            ui.label(RichText::new(title.to_uppercase()).small().strong().color(pal().text));
        });
    });
}

fn panel_frame() -> Frame {
    Frame::new().fill(pal().panel).inner_margin(Margin::ZERO).stroke(Stroke::new(1.0, pal().border))
}

fn menu_item(ui: &mut egui::Ui, icon: Icon, text: &str, shortcut: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(icons::labelled(icon, text)).shortcut_text(shortcut)).clicked()
}

fn lang_menu(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    ui.menu_button(icons::labelled(Icon::Translate, tr("Language", "Язык")), |ui| {
        egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
            for lg in i18n::LANGUAGES {
                if radio(ui, i18n::get() == lg.lang, lg.name).clicked() {
                    actions.push(Action::SetLang(lg.lang));
                }
            }
        });
    });
    ui.menu_button(icons::labelled(Icon::TextSize, tr("Interface size", "Размер интерфейса")), |ui| {
        let now = ui.ctx().zoom_factor();
        for z in [0.8f32, 0.9, 1.0, 1.1, 1.25, 1.5] {
            if radio(ui, (now - z).abs() < 0.01, format!("{:.0} %", z * 100.0)).clicked() {
                actions.push(Action::SetScale(z));
            }
        }
    });
    ui.menu_button(icons::labelled(Icon::Contrast, tr("Theme", "Тема")), |ui| theme_choice(ui, actions));
}

/// The three themes as radio buttons (View > Theme, the settings, the welcome card).
fn theme_choice(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let now = theme::Choice::current(ui.ctx());
    for c in theme::Choice::ALL {
        if radio(ui, now == c, c.name()).clicked() && now != c {
            actions.push(Action::SetTheme(c));
        }
    }
}

// (the interface's parts)
mod dialogs;
mod editor_view;
mod left_panel;
mod right_panel;
mod welcome;
pub use dialogs::*;
pub use editor_view::*;
use left_panel::*;
pub(crate) use right_panel::*;
pub use welcome::*;

#[cfg(test)]
mod tests;
