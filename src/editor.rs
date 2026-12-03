//! The editor: the open map, the tools and what the mouse does with them.

use std::path::Path;
use std::time::Instant;

use glam::{DVec2, DVec3, Vec3};
use omsi_map::{EntryPoint, MapObject, MapSpline, TERRAIN_SAMPLES};

use crate::assets::Assets;
use crate::doc::{tile_of, tile_origin, tile_size, Document, Sel, TileKey};
use crate::history::History;
use crate::i18n::tr;
use crate::library::{Asset, Library};
use crate::render::{object_matrix, Brush, FrameExtras, Ghost, OverlayPoint, NEIGHBOUR_POINTS};
use crate::reshape::{self, Handle};
use crate::roads::{self, Anchor, Seg};
use crate::selection::{self, Origin};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Terrain,
    Paint,
    Roads,
    Objects,
    /// What the game uses but does not show: start points, stops, car parks, AI paths,
    /// sound sources and other helpers.
    Logic,
    Tiles,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Select, Tool::Roads, Tool::Objects, Tool::Logic, Tool::Terrain, Tool::Paint, Tool::Tiles];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => tr("Select", "Выбор"),
            Tool::Terrain => tr("Terrain", "Рельеф"),
            Tool::Paint => tr("Paint", "Покраска"),
            Tool::Roads => tr("Roads", "Дороги"),
            Tool::Objects => tr("Objects", "Объекты"),
            Tool::Logic => tr("Game logic", "Служебное"),
            Tool::Tiles => tr("Tiles", "Тайлы"),
        }
    }

    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            Tool::Select => Icon::Select,
            Tool::Terrain => Icon::Terrain,
            Tool::Paint => Icon::Paint,
            Tool::Roads => Icon::Road,
            Tool::Objects => Icon::Objects,
            Tool::Logic => Icon::Sensors,
            Tool::Tiles => Icon::Tiles,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainMode {
    Raise,
    Lower,
    Smooth,
    Flatten,
    /// Rolls and dips of the natural ground.
    Roughen,
    /// An even slope from where it starts to where it ends, as wide as the brush.
    Ramp,
    /// A lake or a river bed: the ground under the brush dug to `water_depth` under the water's
    /// level (the level of the stroke's start, or the tile's water), water laid on the tiles
    /// it touches.
    Water,
    /// The ground under a spline, as wide as the brush either side, brought to the spline's height.
    AlongSpline,
}

/// How a lake or a river is drawn (the Lake / river mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterShape {
    /// Click the shore round, close it on the first point: the ground inside is dug to a bed.
    Lake,
    /// Click the river's middle line from its source on, finish on the last point (or Enter).
    River,
    /// The brush: dig by hand.
    Brush,
}

impl TerrainMode {
    pub const ALL: [TerrainMode; 8] = [TerrainMode::Raise, TerrainMode::Lower, TerrainMode::Smooth, TerrainMode::Flatten, TerrainMode::Roughen, TerrainMode::Ramp, TerrainMode::Water, TerrainMode::AlongSpline];
    pub fn label(self) -> &'static str {
        match self {
            TerrainMode::Raise => tr("Raise", "Поднять"),
            TerrainMode::Lower => tr("Lower", "Опустить"),
            TerrainMode::Smooth => tr("Smooth", "Сгладить"),
            TerrainMode::Flatten => tr("Flatten", "Выровнять"),
            TerrainMode::Roughen => tr("Roughen", "Неровности"),
            TerrainMode::Ramp => tr("Ramp", "Пандус"),
            TerrainMode::Water => tr("Lake / river", "Озеро / река"),
            TerrainMode::AlongSpline => tr("Along a spline", "По сплайну"),
        }
    }
    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            TerrainMode::Raise => Icon::Raise,
            TerrainMode::Lower => Icon::Lower,
            TerrainMode::Smooth => Icon::Smooth,
            TerrainMode::Flatten => Icon::Flatten,
            TerrainMode::Roughen => Icon::Terrain,
            TerrainMode::Ramp => Icon::Slope,
            TerrainMode::Water => Icon::Water,
            TerrainMode::AlongSpline => Icon::Road,
        }
    }
}

/// Where the knife would cut: the road (tile, id), how far along it and how long it is, the
/// point and the road's way there; `fits` while both pieces would be a metre or longer.
#[derive(Debug, Clone, Copy)]
pub struct CutPreview {
    pub key: TileKey,
    pub id: i64,
    pub at: f64,
    pub length: f64,
    pub pos: DVec3,
    pub dir: DVec2,
    pub fits: bool,
}

/// A short message at the bottom of the screen.
pub struct Toast {
    pub text: String,
    pub at: Instant,
    pub error: bool,
}

/// What the Logic tool places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicMode {
    /// `[entrypoint]`: where the bus appears.
    Start,
    /// `[busstop]` objects.
    Stops,
    /// `[carpark_p]`: where parked cars stand, one by one or in a row along a road.
    Parking,
    /// Invisible splines with lanes for the AI's cars or people.
    Paths,
    /// Sound sources, help arrows and other `[onlyeditor]` helpers.
    Other,
}

impl LogicMode {
    pub const ALL: [LogicMode; 5] = [LogicMode::Start, LogicMode::Stops, LogicMode::Parking, LogicMode::Paths, LogicMode::Other];

    pub fn label(self) -> &'static str {
        match self {
            LogicMode::Start => tr("Start points", "Точки старта"),
            LogicMode::Stops => tr("Bus stops", "Остановки"),
            LogicMode::Parking => tr("Car parks", "Парковки"),
            LogicMode::Paths => tr("AI paths", "Пути ИИ"),
            LogicMode::Other => tr("Other", "Прочее"),
        }
    }

    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            LogicMode::Start => Icon::Flag,
            LogicMode::Stops => Icon::Bus,
            LogicMode::Parking => Icon::Parking,
            LogicMode::Paths => Icon::Route,
            LogicMode::Other => Icon::Sound,
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            LogicMode::Start => tr("Where the bus appears when a drive starts. Put it on a road or in the depot, facing the way to drive.", "Где появляется автобус в начале поездки. Ставьте на дорогу или в депо, лицом по ходу движения."),
            LogicMode::Stops => tr("Where passengers wait. Put it beside the road at the kerb; name it on the right.", "Где ждут пассажиры. Ставьте у бордюра; имя задаётся справа."),
            LogicMode::Parking => tr("Where parked cars stand. Click for one; with a row on, click the start and end of a row along the kerb.", "Где стоят припаркованные машины. Клик: одно место; с рядом: клик в начале и в конце ряда вдоль бордюра."),
            LogicMode::Paths => tr("Lanes the AI's cars or people follow. Draw like a road: it snaps to lane ends (green: joined, red: dead end) and along lanes. A car path runs the way you draw it.", "Полосы, по которым едут машины ИИ или идут люди. Рисуется как дорога: прилипает к концам полос (зелёные: соединены, красные: тупик) и вдоль полос. Путь машин идёт в ту сторону, куда вы его рисуете."),
            LogicMode::Other => tr("Sound sources, help arrows and other helpers the game does not show.", "Источники звука, стрелки-подсказки и прочие помощники, которых не видно в игре."),
        }
    }
}

/// What the Select tool's drag does to the selection: any of it as it comes (Select), or
/// one thing only, by handles drawn on the selection (Move, Rotate, Scale).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Xform {
    Select,
    Move,
    Rotate,
    Scale,
}

impl Xform {
    pub const ALL: [Xform; 4] = [Xform::Select, Xform::Move, Xform::Rotate, Xform::Scale];

    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            Xform::Select => Icon::Select,
            Xform::Move => Icon::Move,
            Xform::Rotate => Icon::Rotate,
            Xform::Scale => Icon::Scale,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Xform::Select => tr("Select", "Выбор"),
            Xform::Move => tr("Move: drag an arrow along X, Y or Z, a square in its plane, the circle over the ground", "Перемещение: тяните стрелку вдоль X, Y или Z, квадрат — в его плоскости, круг — по земле"),
            Xform::Rotate => tr("Rotate: drag a ring to turn about X, Y or Z", "Поворот: тяните кольцо, чтобы вращать вокруг X, Y или Z"),
            Xform::Scale => tr("Scale: drag an arrow to scale along that axis, a square for two, the circle for all three", "Масштаб: тяните стрелку для масштаба по оси, квадрат — по двум, круг — по всем трём"),
        }
    }

    /// The command whose key picks it.
    pub fn cmd(self) -> Option<crate::controls::Cmd> {
        match self {
            Xform::Select => None,
            Xform::Move => Some(crate::controls::Cmd::XformMove),
            Xform::Rotate => Some(crate::controls::Cmd::XformRotate),
            Xform::Scale => Some(crate::controls::Cmd::XformScale),
        }
    }
}

/// What the left mouse button is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    None,
    Brush,
    /// Moving the selection: where it was grabbed; started once the mouse has gone far
    /// enough that it is not a click.
    Move { grab: DVec2, started: bool },
    /// A handle of the Move / Rotate / Scale gizmo held.
    Gizmo { grab: crate::gizmo::Grab, started: bool },
    /// A handle of the gizmo on the vertices, edges or faces of a mesh being edited.
    MeshGizmo { grab: crate::gizmo::Grab, started: bool },
    /// Dragging a grip of the selected spline.
    Reshape(TileKey, i64, Handle),
}

/// How far the mouse must go before a press on the selection moves it (m).
const MOVE_THRESHOLD: f64 = 0.3;

/// Blender's grab (G, in the Blender and OMSI key sets): the selection is taken hold of and
/// follows the pointer until Enter or a click lets it go (Esc or a right click calls it off).
/// X, Y or Z lock it to that axis (the same one again lets it go free); numbers typed say how
/// far it goes.
pub struct Grab {
    /// Where the selection stood when it was taken.
    from: Vec<Origin>,
    /// The height each thing had, for the Z lock.
    z: Vec<(Sel, f64)>,
    /// The road ends whose junctions follow it.
    arms: Vec<(Sel, Vec<selection::Arm>)>,
    /// The point the pointer was at when the grab began, and its place on the screen.
    start: DVec3,
    start_mouse: (f32, f32),
    /// Where the pointer is now (world, and its place on the screen).
    at: DVec3,
    mouse: (f32, f32),
    /// The axis locked to (0, 1, 2; None: the ground plane).
    pub axis: Option<u8>,
    /// A distance typed in: it says where it goes, the pointer no more, until it is cleared.
    typed: String,
    /// How far it has gone from where it was taken (m).
    pub delta: DVec3,
    /// What it was last asked to go (before the grid had its say): a frame that asks for the
    /// same again, as every frame does while the pointer is still, has nothing to move.
    asked: DVec3,
    /// Ctrl and the path number that `asked` was worked out with. Either changing (F9, Ctrl
    /// pressed) asks for the place again even when the pointer has not moved.
    asked_key: Option<(bool, usize)>,
    /// Where what it carries is linked (read once, when it takes hold: reading it again every
    /// frame is walking the whole map for every piece moved).
    links: Option<selection::SplineWhere>,
}

impl Grab {
    /// The axis as it is written: "X", "Y", "Z", or nothing (free on the ground).
    pub fn axis_name(&self) -> &'static str {
        match self.axis {
            Some(0) => "X",
            Some(1) => "Y",
            Some(2) => "Z",
            _ => "",
        }
    }
}

/// The angle of `p` round `c` on the screen, in radians. Screen y runs down, so an angle that
/// grows is a turn clockwise as the map is seen - which is a positive heading.
fn screen_angle(c: (f32, f32), p: (f32, f32)) -> f64 {
    ((p.1 - c.1) as f64).atan2((p.0 - c.0) as f64)
}

/// A rotation taken hold of, as Blender's R does: the selection turns round its middle as the
/// pointer goes round it, Enter or a click keeps the turn, Esc puts it back.
pub struct RotGrab {
    /// Where the selection stood when it was taken, and the turns the roads it holds make (read
    /// once: a junction's arms are not read again for every frame of the drag).
    from: Vec<Origin>,
    arms: Vec<(Sel, Vec<selection::Arm>)>,
    /// The point it turns round.
    pub pivot: DVec2,
    /// Where that point appears on the screen, and the pointer's angle round it when the turn
    /// began. None when the view is not known (a check run): the turn then follows the pointer's
    /// sideways movement.
    pivot_px: Option<(f32, f32)>,
    start_angle: f64,
    start_mouse: (f32, f32),
    /// A turn typed in, in degrees: it says what it is, the pointer no more.
    typed: String,
    /// How far it has turned (degrees, positive clockwise from above).
    pub done: f64,
    /// What it was last asked to turn: a frame that asks the same again has nothing to do.
    asked: f64,
    links: Option<selection::SplineWhere>,
    /// The splines linked on after a single selected spline, where they stood when the turn
    /// began. They swing with it and are not themselves selected.
    tail: Vec<Origin>,
    /// Pitch and bank of each object when the turn began. X adds to the pitch, Y to the bank;
    /// with no axis held, or with Z, only the heading changes, as before.
    tilt: Vec<(Sel, f64, f64)>,
    /// 0: X (pitch), 1: Y (bank), 2: Z (heading). None is Z.
    axis: Option<u8>,
    /// Pitch or bank was written during this turn, so going back to Z has to put them back.
    tilted: bool,
}

impl RotGrab {
    /// The turn as it is written: "12.3°", with what was typed after it.
    pub fn readout(&self) -> String {
        let axis = match self.axis {
            Some(0) => "X ",
            Some(1) => "Y ",
            Some(2) => "Z ",
            _ => "",
        };
        if self.typed.is_empty() {
            format!("{axis}{:.1}°", self.done)
        } else {
            format!("{axis}{:.1}° ({})", self.done, self.typed)
        }
    }
}

/// What the next click in the view is for: reading an asset off the map, or choosing the
/// spline an object stands on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sample {
    Spline,
    Object,
    Either,
    /// The free objects in `Editor::attach_to` go onto the spline that is clicked.
    Attach,
}

/// What a click is waiting to hear: one object, or every free object that was selected.
pub(crate) fn attach_hint(n: usize) -> &'static str {
    if n > 1 {
        tr("Click the spline they should stand on. Each follows that road and keeps its IDCode", "Щёлкните сплайн, на котором они должны стоять. Каждый следует за этой дорогой и сохраняет IDCode")
    } else {
        tr("Click the spline it should stand on. It follows that road and keeps its IDCode", "Щёлкните сплайн, на котором он должен стоять. Он следует за этой дорогой и сохраняет IDCode")
    }
}

/// What stage of vertex-to-vertex snapping is active.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VertexSnapStage {
    /// Select a reference vertex on the selected object.
    PickSource,
    /// Select a target vertex on another object or road end to snap to.
    PickTarget { source: DVec3 },
    /// Select a second reference vertex on the selected object to align rotation.
    PickSource2 { anchor: DVec3 },
    /// Select a second target vertex or direction to align rotation.
    PickTarget2 { anchor: DVec3, source2: DVec3 },
}

/// The state of the vertex-to-vertex snapping tool.
#[derive(Clone, PartialEq, Debug)]
pub struct VertexSnap {
    pub objects: Vec<(TileKey, i64)>,
    pub stage: VertexSnapStage,
    pub hover: Option<DVec3>,
}

/// What stage of edge-to-edge snapping is active.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EdgeSnapStage {
    /// Select a reference edge on the selected object.
    PickSource,
    /// Select a target edge or road segment to align to.
    PickTarget { source: [DVec3; 2] },
}

/// The state of the edge-to-edge snapping tool.
#[derive(Clone, PartialEq, Debug)]
pub struct EdgeSnap {
    pub objects: Vec<(TileKey, i64)>,
    pub stage: EdgeSnapStage,
    pub hover: Option<([DVec3; 2], DVec3)>,
}

pub struct Editor {
    pub doc: Option<Document>,
    pub history: History,
    pub tool: Tool,
    /// Vertex-to-vertex snapping mode for aligning scenery objects.
    pub vertex_snap: Option<VertexSnap>,
    /// Edge-to-edge snapping mode for aligning scenery objects along edges or lines.
    pub edge_snap: Option<EdgeSnap>,
    /// The selection: the one shown in the properties (None: nothing selected, whatever
    /// `also` holds) and the others selected with it.
    pub selected: Option<Sel>,
    pub also: Vec<Sel>,
    pub hover: Option<Sel>,
    /// Everything the aim meets, nearest first. The next click takes the one behind the selection.
    hover_stack: Vec<Sel>,
    /// The grip of the selected spline under the cursor.
    pub hover_handle: Option<Handle>,
    /// The camera is still moving: the cursor follows the ground, and the full pick waits
    /// until the view settles. A city-sized map cannot be searched under the cursor every frame.
    pub hover_ground_only: bool,
    /// The box being dragged out on the screen (window points: where it began, where it is).
    pub select_box: Option<[(f32, f32); 2]>,
    /// What was copied.
    pub clip: Option<crate::clipboard::Clip>,
    /// The crossing whose paths are being edited: its object and the paths as the editor has
    /// them, so the map shows the change before it is saved (and the object's own lanes are
    /// not drawn a second time under them).
    pub crossing_draft: Option<(TileKey, i64, Vec<crate::crossing_edit::Path>)>,
    /// Which of the crossing's paths the window has picked (the first is the one its numbers
    /// are shown for), so the map draws them all picked.
    pub crossing_selected: Vec<usize>,
    /// How far each of the crossing's paths sits above the object's surface (negative: under
    /// it), a path at a time - the window works it out, the map draws a path under the deck in
    /// another colour so it is seen and not guessed at.
    pub crossing_sink: Vec<f32>,
    /// The crossing editor is open: the map is held, so nothing of it is picked or hovered
    /// (an object, a spline, and not the crossing's own object either).
    pub crossing_hold: bool,
    /// The ends of the paths near the crossing being edited, where they were drawn, and the
    /// joint a click on that dot takes. The first is the map's point, so the dot is drawn and
    /// picked exactly where it is seen; the joint is kept in the object's own frame, the one
    /// the crossing's paths are written in, and is taken as it stands.
    pub crossing_nearby: Vec<(DVec3, crate::crossing_edit::Joint)>,
    /// `Complete to a nearby path` is on: each nearby end is two arrows, one each way, and a
    /// click takes the one it lands on. Off, the end is the single outward tick.
    pub crossing_complete: bool,
    /// Where the crossing stood and how it was turned when the last frame was drawn: the same
    /// place the click is judged by, so a green circle is exactly where it was seen.
    pub crossing_world: Option<(DVec3, glam::Mat4)>,
    /// Where the selection stood when a move began.
    move_from: Vec<Origin>,
    /// A reshape being dragged: its plan, or why it cannot be.
    reshape: Option<Result<reshape::Plan, &'static str>>,
    /// What the editor has learnt of the types it edits (models load in the background):
    /// objects' absolute height and spline helpers, splines' half widths (0: not a road one
    /// sees, the ground is left as it is).
    known_helpers: std::collections::HashMap<String, (bool, Vec<[f32; 4]>)>,
    known_half: std::collections::HashMap<String, f64>,
    /// The road ends the junctions being moved hold, and how far the move has gone.
    move_arms: Vec<(Sel, Vec<selection::Arm>)>,
    move_delta: DVec2,
    /// The Select tool's mode: plain selecting, or the Move / Rotate / Scale handles.
    pub xform: Xform,
    /// The view the handles are seen in this frame (camera, its size, the cursor).
    gizmo_view: Option<crate::gizmo::View>,
    /// The selected things when a handle was taken: height (above their ground or
    /// absolute), heading / pitch / bank and world position.
    move_z_from: Vec<f64>,
    move_rot_from: Vec<[f64; 3]>,
    move_world_from: Vec<DVec3>,
    /// The size each object being scaled has come to (its own axes), drawn so until it is let
    /// go; then the app gives them scaled copies of their files.
    pub scale_preview: Vec<(Sel, DVec3)>,
    pub scale_requests: Vec<(Sel, DVec3)>,
    /// What takes its state from an object and what that one takes its from (`[varparent]`),
    /// read from the whole map once and kept until the map or that object changes: the
    /// properties panel asks on every frame of a drag, and walking a map of a hundred
    /// thousand things for it was most of the frame.
    links_cache: Option<(u64, i64, (Option<(TileKey, i64)>, Vec<(TileKey, i64)>))>,
    /// The selected openMapper object's source, and its mesh being edited (Tab).
    pub mesh: Option<crate::meshedit::Session>,
    /// What a drag has come to, for the status bar: metres, degrees or a factor.
    pub xform_value: f64,
    /// How those ends would follow, shown while dragging.
    carry_preview: Vec<reshape::Plan>,
    /// A length and radius typed for a road, put in at the next tick (where the junctions
    /// its neighbour may end at are known).
    pub shape_request: Option<(TileKey, i64, f64, f64)>,
    /// A heading typed for one end of a road, put in at the next tick.
    pub heading_request: Option<(TileKey, i64, bool, f64)>,
    /// The heading a drag is showing, before the road has been bent to it: `(tile, id, at the
    /// end, degrees)`.
    pub heading_shown: Option<(TileKey, i64, bool, f64)>,
    /// The roads as they were when that drag began, so each move of the number is fitted again
    /// from there (fitting twice would cut the road into ever smaller pieces).
    heading_drag: Option<HeadingDrag>,
    /// GPS tracks shown to trace over (world metres; Map > GPS tracks to trace).
    pub trace_lines: Vec<Vec<DVec2>>,
    /// The trolleybus wire in the view, and clicks picking in it (the Trolleybus wire window).
    pub wire: crate::trolley::WireView,
    /// The camera asked to go over this point (a window's "go there").
    pub look_request: Option<DVec2>,
    /// The ground under the selected objects is to be levelled at the next tick.
    pub level_request: bool,
    /// The last click on something with Select, and when (a second soon on a road: its chain).
    last_click: Option<(Sel, Instant)>,
    last_mesh_click: Option<(crate::meshedit::Hit, Instant)>,
    /// openMapper's junctions whose arms changed: their plates are made again before the
    /// open history step is closed (the next tick, which has the models).
    pending_rebuild: Vec<i64>,
    /// New options for a junction being made again, and roads to add to it as arms.
    pending_options: std::collections::HashMap<i64, crate::junction::Options>,
    pending_arms: std::collections::HashMap<i64, Vec<crate::junction::Arm>>,
    /// A road being drawn from or into a junction plate (its IDCode, centre, radius).
    road_plate_start: Option<(i64, DVec3, f64)>,
    road_plate_end: Option<(i64, DVec3, f64)>,
    /// Switches the track being drawn lays where it leaves or joins another track.
    switch_plans: Vec<crate::switches::Plan>,
    /// The turnouts the installation and the mods offer (filled when the library is read).
    pub switch_catalogue: Vec<crate::switches::Candidate>,
    /// A road end being dragged onto a plate.
    reshape_plate: Option<(i64, DVec3, f64)>,
    /// The options of junctions shown in the properties (read from their files).
    pub junction_options: std::collections::HashMap<i64, crate::junction::Options>,
    /// The first IDCode of this session: junction files numbered from it on were made now,
    /// and undo may still need them.
    session_first_id: i64,
    /// How objects are put along roads.
    pub row_params: crate::rows::RowParams,
    /// Numbers typed while a road is drawn: length, radius, heading, rise (m) at its end.
    pub typed_text: [String; 4],
    /// Shift held while drawing: a straight.
    pub straight_lock: bool,
    /// The Logic tool's AI paths are being edited (picked, reshaped, split) rather than drawn.
    pub path_edit: bool,
    /// Ctrl / Cmd is held (a click on a selected AI path puts a point into it). While a grab
    /// runs, it snaps a path of what is held onto a path nearby.
    pub ctrl_held: bool,
    /// Which path of the thing being grabbed Ctrl lays on the path nearby (F9 takes the next).
    /// Kept after the grab, as OMSI's editor does.
    path_snap: usize,
    /// How many paths that thing has (0: it has none, or its file is not loaded yet).
    path_count: usize,
    /// The road drawn is planned again this frame.
    pub replan: bool,
    /// The Roads tool builds roundabouts: a click on the centre, then on the ring (or a
    /// drag out to it).
    pub roundabout: bool,
    /// The Roads tool's bus pocket tool: a click on a road lays a pocket there, until it is
    /// switched off. The road type of the pocket (one made with a pocket lane) and the length
    /// of the bay where it is full width (m).
    pub bus_pocket: bool,
    /// The Roads tool's fork tool: a click on a road's free end splits it in two there
    /// (`crate::fork`), until it is switched off; and how.
    pub fork_tool: bool,
    pub fork: crate::fork::Params,
    /// The custom junctions saved (read when first needed) and whether automatic junctions
    /// use those that fit.
    pub custom_layouts: Option<Vec<crate::cjunction::Layout>>,
    pub use_custom: bool,
    pub pocket_type: Option<String>,
    pub pocket_len: f64,
    /// The taper into and out of a bay: metres of road per metre the width changes, and
    /// whether the two ends are kept alike. Both ends are always tapered (never a step).
    pub pocket_taper_in: f64,
    pub pocket_taper_out: f64,
    pub pocket_alike: bool,
    /// The tapers given as their length in metres (else as a ratio), and those lengths.
    pub pocket_metres: bool,
    pub pocket_in_m: f64,
    pub pocket_out_m: f64,
    /// The width of the bay (m, 0: as the road type has it): a road type made in the road
    /// maker is written again with this pocket lane.
    pub pocket_width: f32,
    /// Shift the bay along the road to where it fits, if the click is too near a road's end
    /// for the tapers.
    pub pocket_fit: bool,
    ring_centre: Option<DVec3>,
    /// Roads keep their height (bridges, embankments): an even gradient from end to end,
    /// the ground left as it is.
    pub keep_height: bool,
    /// The ruler, when on: its first point and, once clicked, its second.
    pub ruler: Option<(Option<DVec3>, Option<DVec3>)>,
    /// The corners of an outline the ruler measures (Shift + clicks; see `ruler_area`).
    pub ruler_area: Vec<DVec3>,
    /// The knife (K): a click on a road cuts it there, until right-click or Esc.
    pub cutting: bool,
    // snapping
    pub snap_grid: bool,
    pub grid_step: f64,
    pub snap_angle: bool,
    /// The angle snapping's step, and what R turns by (degrees).
    pub angle_step: f64,
    /// A spline's end dragged (or a road drawn) onto an object's face takes that face's place
    /// and height: over a bridge's deck, a platform, a ramp or a shed.
    pub snap_surface: bool,
    /// Where the cursor meets the surface of an object this frame (the nearest face it draws).
    pub surface: Option<DVec3>,
    /// The open history step is the properties panel's.
    panel_step: bool,
    pub cursor: Option<DVec3>,
    /// The cursor is over the 3D view (not over a panel).
    pub cursor_in_view: bool,
    // terrain
    pub terrain_mode: TerrainMode,
    pub brush_radius: f32,
    /// How long the move handles may be (metres): the size of the selection, noted while drawing.
    gizmo_cap: std::cell::Cell<f64>,
    pub brush_strength: f32,
    flatten_to: Option<f32>,
    /// The water's level of the stroke going on (Lake / river), and how deep the bed is dug under it (m).
    water_level: Option<f32>,
    /// An AI path's pieces picked together for a move: the piece to pick alone again after it.
    /// The spline whose grip the pointer is on (with `hover_handle`), and the point of an AI path picked
    /// by a press on its grip (Del takes that point out, not the whole path).
    hover_handle_of: Option<(TileKey, i64)>,
    /// A press on a road's own lane while AI paths are edited: the road's pieces and the place, for
    /// the app to make the lanes editable (it has the folders) and pick the one clicked.
    pub lane_detach_request: Option<(Vec<(TileKey, i64)>, DVec2)>,
    path_point: Option<((TileKey, i64), Handle)>,
    /// "Connect to" is waiting for the other end of a path (Esc calls it off).
    path_connect: Option<((TileKey, i64), Handle)>,
    pub water_depth: f32,
    pub water_shape: WaterShape,
    /// A river's width and the banks' reach out from the shore (m).
    pub river_width: f32,
    pub water_bank: f32,
    /// The shore or the middle line clicked so far.
    pub water_pts: Vec<DVec3>,
    /// Flatten to this height rather than to where the drag starts.
    pub flatten_fixed: Option<f32>,
    // paint
    pub paint_layer: usize,
    pub paint_erase: bool,
    // roads
    pub road_type: Option<String>,
    road_start: Option<(Anchor, bool)>,
    road_plan: Option<(Vec<Seg>, f64, f64, Option<Anchor>)>,
    pub follow_ground: bool,
    /// The terrain brush keeps the ground from coming up through a road (off: it edits the
    /// ground under and beside roads as anywhere else).
    pub keep_ground_under_roads: bool,
    /// What is built follows the ground: new roads, paths and tracks take its height along their
    /// way (off: they run level from where they start). Only what is built from now on; what is
    /// there stays as it is.
    pub auto_terrain: bool,
    /// Where a new road meets or crosses another one, cut both and put a junction there.
    pub auto_junctions: bool,
    /// While Auto-Junction is run over the map's own roads: places (a grid of 16 m cells) where
    /// the map's author made a junction of their own (AI paths laid through it), left as they are.
    pub(crate) aj_keep: Option<std::collections::HashSet<(i64, i64)>>,
    /// Roads of different width are joined by a taper (Auto-Adapt).
    pub auto_adapt: bool,
    /// Where a track branches off another, put a switch there (off: the tracks just meet).
    pub auto_switches: bool,
    /// A road drawn near another's end or middle, or a junction piece's helper, joins it
    /// (off: roads are drawn exactly where clicked).
    pub snap_roads: bool,
    /// After a road is built the next one starts at its end (off: each road is drawn with
    /// two fresh clicks).
    pub keep_drawing: bool,
    /// How junctions treat each road type (corners, lights, crossings by themselves).
    pub road_styles: crate::road_maker::Styles,
    /// openOMSI's content folder (junction objects are written there) and the asphalt
    /// texture of their plates.
    pub content_dir: Option<std::path::PathBuf>,
    pub asphalt: Option<std::path::PathBuf>,
    pub road_snap: Option<Anchor>,
    road_snap_file: Option<String>,
    /// A road started from another one takes its type.
    pub inherit_type: bool,
    // objects
    pub object_type: Option<String>,
    pub place_heading: f64,
    pub align_to_road: bool,
    /// Aligned to a road, the object's front is put at the roadside, this far (m) from the
    /// road's edge (else it is only turned).
    pub align_front: bool,
    pub road_setback: f64,
    /// The road point an aligned object was set against (for the guide line).
    align_guide: Option<(DVec3, DVec3)>,
    /// Shift is held (places an object freely, not aligned).
    pub shift_held: bool,
    /// A press on what is selected and a drag of it moves it. False in OMSI 2's and Blender's
    /// key sets, where the move is G alone: a press there only picks (a drag of one piece
    /// never carries the whole selection off, which is what a hand used to those editors
    /// does not expect of a click).
    pub press_drags: bool,
    /// The Objects tool sows plants with a brush (or clears them).
    pub plant_brush: bool,
    pub plant_erase: bool,
    /// Plants no nearer to one another (m).
    pub plant_spacing: f64,
    /// What the brush sows, picked at random (empty: the catalogue's choice).
    pub plant_mix: Vec<String>,
    /// How the ground is painted along the selected roads (their properties).
    pub paint_along: crate::roadpaint::Along,
    /// Roads from OpenStreetMap built even where they run along roads the map has (an
    /// interchange's carriageways and ramps lie close side by side).
    pub osm_keep_overlaps: bool,
    /// Where a ramp of the Terrain tool starts (its first click).
    pub ramp_start: Option<DVec3>,
    /// The plant brush fills (or clears) an outline clicked round instead of painting.
    pub plant_area: bool,
    /// The outline's corners so far (world).
    pub plant_outline: Vec<DVec2>,
    /// The corners of a polygon being clicked out (Objects tool), the polygon maker's settings,
    /// and a finished outline waiting for the app to make the object.
    pub poly_draw: bool,
    pub poly_pts: Vec<DVec3>,
    pub poly_settings: crate::makers::Settings,
    pub poly_request: Option<Vec<DVec3>>,
    /// The camera's distance at the last frame (how near a click must come to a corner).
    view_distance: std::cell::Cell<f64>,
    plant_rng: crate::plants::Rng,
    ghost_pos: Option<(DVec3, f64)>,
    /// A bus stop placed with "both sides": the one across the road (where, heading).
    stop_twin: Option<(DVec3, f64)>,
    /// A bus stop goes on both sides of the road at once.
    pub stop_both_sides: bool,
    /// The junction piece picked in a road's properties, and the search in its list.
    pub junction_piece: Option<String>,
    pub junction_search: String,
    /// The kind of bus stop the Game logic tool places.
    pub stop_kind: crate::stops::StopKind,
    // tiles
    hover_tile: Option<TileKey>,
    /// The tile clicked last with the Tiles tool (its overlay shown in the panel).
    pub picked_tile: Option<TileKey>,
    drag: Drag,
    /// The selection taken hold of by G (Blender's grab): it follows the pointer until Enter,
    /// a click, or Esc.
    pub grab: Option<Grab>,
    /// The selection taken hold of by R (Blender's rotate): it turns round its middle as the
    /// pointer goes round it, until Enter, a click, or Esc.
    pub rot: Option<RotGrab>,
    pub toasts: Vec<Toast>,
    pub show_grid: bool,
    // game logic
    pub logic: LogicMode,
    /// The spline type AI paths are drawn with.
    pub path_type: Option<String>,
    /// The road type while the Logic tool draws AI paths with the road machinery.
    stashed_road: Option<Option<String>>,
    /// Car parks go in a row from one click to the next.
    pub parking_row: bool,
    /// Between car parks in a row (m).
    pub parking_step: f64,
    parking_start: Option<DVec3>,
    /// Things the game does not show are drawn in the view.
    pub show_technical: bool,
    /// Layers hidden in the view, and so not picked either: trees, other objects, splines.
    pub hide: [bool; 3],
    /// The AI's lanes are drawn as arrows (always with the Logic tool).
    pub show_lanes: bool,
    /// The names of bus stops and start points float over them in the view.
    pub show_names: bool,
    /// A window picks things on the map (the Lines window its stops): a click only notes
    /// what is under the cursor and where, nothing is selected or moved.
    pub pick_mode: bool,
    pub picked: Option<(Option<Sel>, Option<DVec3>)>,
    /// An object waiting for the one it takes its state from (`[varparent]`) to be clicked.
    pub link_pick: Option<(TileKey, i64)>,
    /// Every object of a selection waiting for the one they all take their state from: the
    /// same click as `link_pick`, once for the whole selection.
    pub link_pick_many: Option<Vec<(TileKey, i64)>>,
    /// The next click reads an asset off the map, or puts an object onto the spline clicked.
    pub sample: Option<Sample>,
    /// Free objects waiting for the spline they should stand on (`Sample::Attach`).
    pub attach_to: Vec<(TileKey, i64)>,
    /// The dropper was pressed in the asset browser, so that panel is the one that jumps to the asset.
    pub sample_browser: bool,
    /// An asset to scroll to: its path, and whether the browser asked.
    pub reveal: Option<(String, bool)>,
    /// The ray last aimed through the cursor.
    aim: Option<(DVec3, DVec3)>,
    /// The paths of what is selected are numbered in the view (its path rules are open).
    pub path_numbers: Option<Sel>,
}

impl Default for Editor {
    fn default() -> Self {
        Editor {
            doc: None,
            history: History::default(),
            tool: Tool::Select,
            selected: None,
            also: Vec::new(),
            hover: None,
            hover_stack: Vec::new(),
            hover_handle: None,
            hover_ground_only: false,
            select_box: None,
            clip: None,
            crossing_draft: None,
            crossing_selected: Vec::new(),
            crossing_sink: Vec::new(),
            crossing_hold: false,
            crossing_nearby: Vec::new(),
            crossing_complete: false,
            crossing_world: None,
            move_from: Vec::new(),
            press_drags: true,
            reshape: None,
            known_helpers: Default::default(),
            known_half: Default::default(),
            move_arms: Vec::new(),
            move_delta: DVec2::ZERO,
            xform: Xform::Select,
            gizmo_view: None,
            move_z_from: Vec::new(),
            move_rot_from: Vec::new(),
            move_world_from: Vec::new(),
            scale_preview: Vec::new(),
            links_cache: None,
            scale_requests: Vec::new(),
            mesh: None,
            xform_value: 0.0,
            carry_preview: Vec::new(),
            shape_request: None,
            heading_request: None,
            heading_shown: None,
            heading_drag: None,
            trace_lines: Vec::new(),
            wire: Default::default(),
            look_request: None,
            level_request: false,
            last_click: None,
            last_mesh_click: None,
            pending_rebuild: Vec::new(),
            pending_options: Default::default(),
            pending_arms: Default::default(),
            road_plate_start: None,
            road_plate_end: None,
            switch_plans: Vec::new(),
            switch_catalogue: Vec::new(),
            reshape_plate: None,
            junction_options: Default::default(),
            session_first_id: i64::MAX,
            row_params: Default::default(),
            ruler: None,
            ruler_area: Vec::new(),
            cutting: false,
            typed_text: Default::default(),
            straight_lock: false,
            path_edit: false,
            ctrl_held: false,
            path_snap: 0,
            path_count: 0,
            replan: false,
            roundabout: false,
            bus_pocket: false,
            fork_tool: false,
            fork: Default::default(),
            custom_layouts: None,
            use_custom: true,
            pocket_type: None,
            pocket_len: 20.0,
            pocket_taper_in: POCKET_TAPER,
            pocket_taper_out: POCKET_TAPER,
            pocket_alike: true,
            pocket_metres: false,
            pocket_in_m: 18.0,
            pocket_out_m: 18.0,
            pocket_width: 0.0,
            pocket_fit: true,
            ring_centre: None,
            keep_height: false,
            snap_grid: false,
            grid_step: 1.0,
            snap_angle: false,
            angle_step: 15.0,
            snap_surface: false,
            surface: None,
            panel_step: false,
            cursor: None,
            cursor_in_view: false,
            terrain_mode: TerrainMode::Raise,
            brush_radius: 25.0,
            gizmo_cap: std::cell::Cell::new(f64::INFINITY),
            brush_strength: 0.5,
            flatten_to: None,
            water_level: None,
            hover_handle_of: None,
            lane_detach_request: None,
            path_point: None,
            path_connect: None,
            water_depth: 1.5,
            water_shape: WaterShape::Lake,
            river_width: 14.0,
            water_bank: 8.0,
            water_pts: Vec::new(),
            flatten_fixed: None,
            paint_layer: 1,
            paint_erase: false,
            road_type: None,
            road_start: None,
            road_plan: None,
            follow_ground: true,
            keep_ground_under_roads: true,
            auto_junctions: true,
            aj_keep: None,
            auto_adapt: true,
            auto_terrain: true,
            auto_switches: true,
            snap_roads: true,
            keep_drawing: false,
            road_styles: Default::default(),
            content_dir: None,
            asphalt: None,
            road_snap: None,
            road_snap_file: None,
            inherit_type: true,
            object_type: None,
            place_heading: 0.0,
            align_to_road: true,
            align_front: true,
            road_setback: 2.0,
            align_guide: None,
            shift_held: false,
            plant_brush: false,
            plant_erase: false,
            plant_spacing: 6.0,
            plant_mix: Vec::new(),
            paint_along: Default::default(),
            osm_keep_overlaps: false,
            ramp_start: None,
            plant_area: false,
            plant_outline: Vec::new(),
            poly_draw: false,
            poly_pts: Vec::new(),
            poly_settings: crate::makers::Settings::default(),
            poly_request: None,
            view_distance: std::cell::Cell::new(100.0),
            plant_rng: crate::plants::Rng::new(0x5eed),
            ghost_pos: None,
            stop_twin: None,
            stop_both_sides: true,
            stop_kind: Default::default(),
            junction_piece: None,
            junction_search: String::new(),
            hover_tile: None,
            picked_tile: None,
            drag: Drag::None,
            grab: None,
            rot: None,
            toasts: Vec::new(),
            show_grid: true,
            logic: LogicMode::Start,
            path_type: None,
            stashed_road: None,
            parking_row: true,
            parking_step: 5.5,
            parking_start: None,
            show_technical: true,
            hide: [false; 3],
            show_lanes: false,
            show_names: true,
            pick_mode: false,
            picked: None,
            link_pick: None,
            link_pick_many: None,
            sample: None,
            attach_to: Vec::new(),
            sample_browser: false,
            reveal: None,
            aim: None,
            path_numbers: None,
            vertex_snap: None,
            edge_snap: None,
        }
    }
}

const ORANGE: [f32; 4] = [0.96, 0.50, 0.19, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
const GREEN: [f32; 4] = [0.35, 0.85, 0.45, 1.0];
/// Links between objects (`[varparent]`): thin and half transparent, since they say a
/// relationship rather than draw anything.
const LINK: [f32; 4] = [0.3, 0.85, 0.95, 0.45];
/// The face of an object a spline's end would be laid on (surface snapping).
const SURFACE: [f32; 4] = [0.98, 0.84, 0.25, 0.45];

/// The ring on a face a road would lie on, at a quarter of its first size, and only in the roads tool.
fn surface_ring(tool: Tool) -> Option<([f32; 4], f32, f32)> {
    (tool == Tool::Roads).then_some((SURFACE, 0.625, 0.3))
}

/// Where a record of the map stands, for the lines drawn between linked ones: an object, one
/// hanging on another (at its parent's attachment point), or one laid along a road (at its first
/// copy, since a row can place many). None when it is not on the map, or hangs on another - that
/// one is drawn where its parent puts it, and a line to its own bare place would be wrong.
fn record_point(doc: &Document, sel: Sel) -> Option<DVec3> {
    match sel {
        Sel::Object(k, id) => {
            let o = doc.object(k, id)?;
            if o.parent_id.is_some() {
                return None;
            }
            Some(doc.object_world(k, o, false) + DVec3::Z * 0.5)
        }
        Sel::Attached(k, id) => crate::selection::attachment_first(doc, k, id).map(|ro| ro.pose.pos + DVec3::Z * 0.5),
        Sel::Spline(..) => None,
    }
}

/// A record of the map by its IDCode, whichever of the three kinds it is.
fn record_by_id(doc: &Document, id: i64) -> Option<Sel> {
    for (k, t) in &doc.tiles {
        if t.tile.objects.iter().chain(&t.tile.attach_objects).any(|o| o.id == id) {
            return Some(Sel::Object(*k, id));
        }
        if t.tile.spline_attachments.iter().any(|a| a.id == id) {
            return Some(Sel::Attached(*k, id));
        }
    }
    None
}

/// What a record takes its state from (`[varparent]`) and what takes it from this one, with
/// `true` for the one it takes from. Any of the three kinds can be either end: a signal head on
/// a pole laid along a road takes its light from that row.
fn record_links(doc: &Document, sel: Sel) -> Vec<(Sel, bool)> {
    let me = match sel {
        Sel::Object(k, id) | Sel::Attached(k, id) => crate::selection::state_holder(doc, k, id),
        Sel::Spline(..) => None,
    };
    let Some((_, parent, _)) = me else { return Vec::new() };
    let id = match sel {
        Sel::Object(_, i) | Sel::Attached(_, i) => i,
        Sel::Spline(..) => return Vec::new(),
    };
    let mut out = Vec::new();
    if let Some(p) = parent.and_then(|p| record_by_id(doc, p)) {
        out.push((p, true));
    }
    // (`[varparent]` of a record laid along a road is its row's, not one of the objects')
    for (k, t) in &doc.tiles {
        for o in t.tile.objects.iter().chain(&t.tile.attach_objects) {
            if o.var_parent == Some(id) {
                out.push((Sel::Object(*k, o.id), false));
            }
        }
        for a in &t.tile.spline_attachments {
            if a.var_parent == Some(id) {
                out.push((Sel::Attached(*k, a.id), false));
            }
        }
    }
    out
}

/// How big a dot marks a linked record: as big as the record is, not as wide as the view.
fn record_radius(doc: &Document, assets: &mut Assets, sel: Sel) -> f64 {
    let file = match sel {
        Sel::Object(k, id) => doc.object(k, id).map(|o| o.file.clone()),
        Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.file.clone()),
        Sel::Spline(..) => None,
    };
    file.and_then(|f| assets.object(&f)).map(|m| m.radius() as f64 * 0.2).unwrap_or(0.5)
}
/// How far beside a road's own edge the cursor still takes hold of it (m): where a kerb, a
/// pavement or another line is laid along the road.
const EDGE_REACH: f64 = 0.6;
/// A cursor this near (m) a road's edge is on it; further in, it is on the road's surface.
const EDGE_BAND: f64 = 1.0;

/// Where a ray enters a model's own box, seen through `m` (None: it does not pass through it).
///
/// Only a hint, and the crown of a tree: the box is far bigger than what a model draws (a
/// building's courtyard, the space between two wings), so a hit on it is not a hit on the
/// object - see `ray_model`.
fn ray_object_box(origin: glam::Vec3, dir: glam::Vec3, m: &glam::Mat4, lo: glam::Vec3, hi: glam::Vec3) -> Option<f32> {
    let inv = m.inverse();
    let o = inv.transform_point3(origin);
    let d = inv.transform_vector3(dir);
    let mut t0 = 0.0f32;
    let mut t1 = f32::MAX;
    for axis in 0..3 {
        let (o, d) = (o[axis], d[axis]);
        let (lo, hi) = (lo[axis].min(hi[axis]), lo[axis].max(hi[axis]));
        if d.abs() < 1e-9 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let (mut a, mut b) = ((lo - o) / d, (hi - o) / d);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return None;
        }
    }
    (t1 >= 0.0).then_some(t0.max(0.0))
}

/// How far along a ray a model's own drawn faces are met (None: not met at all).
///
/// Three ways, in this order:
/// 1. its meshes, as they are;
/// 2. a tree's crown: a tree is drawn as two crossed cards of a texture, not as a mesh, so the
///    cards themselves are met - not the box round them (a box is a square as wide as the
///    crown, reaching the ground, so it stands in front of the pavement, the kerb, the road and
///    the lamp *round and under* every tree on the map: nothing near a tree could be clicked);
/// 3. a few centimetres to either side of the aim, as wide as a pixel is: a sign's board or a
///    bay's picture seen almost edge-on is met by neither of the two above.
/// Where a ray meets a tree, as it is drawn: two crossed cards `h` tall and `h * r` wide,
/// standing on the object's origin (`assets::tree_mesh`, the mesh the view draws them with).
///
/// A tree's box is a square that wide and reaches the ground: it covered the pavement, the
/// kerb and the road for metres round every trunk, and being nearer than the ground it took
/// the click from them - so on a map lined with trees, "most of it cannot be selected under a
/// tree". The cards are what a person sees, so they are what the aim is met against.
fn ray_tree(ov: glam::Vec3, dv: glam::Vec3, m: &glam::Mat4, h: f32, r: f32, mask: Option<&crate::assets::TreeMask>) -> Option<f64> {
    let w = (h * r * 0.5).max(0.05);
    let corner = |x: f32, y: f32, z: f32| m.transform_point3(glam::Vec3::new(x, y, z));
    let mut best: Option<f32> = None;
    for (ax, ay) in [(-w, 0.0f32), (0.0, -w)] {
        let (bx, by) = (-ax, -ay);
        // (the two triangles as `assets::tree_mesh` lays them out, each with its picture
        // coordinates: the card's left end is u 0, its foot v 1)
        let (a, b, c, d) = (corner(ax, ay, 0.0), corner(bx, by, 0.0), corner(bx, by, h), corner(ax, ay, h));
        let uvs = [(0.0f32, 1.0f32), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)];
        for (tri, uv) in [([0usize, 1, 2], [uvs[0], uvs[1], uvs[2]]), ([0, 2, 3], [uvs[0], uvs[2], uvs[3]])] {
            let corners = [a, b, c, d];
            let Some((t, bu, bv)) = omsi_geometry::ray_triangle_bary(ov, dv, corners[tri[0]], corners[tri[1]], corners[tri[2]]) else { continue };
            if let Some(mask) = mask {
                // (the picture's own shape: a gap between two branches is not a click on the tree)
                let u = uv[0].0 + (uv[1].0 - uv[0].0) * bu + (uv[2].0 - uv[0].0) * bv;
                let v = uv[0].1 + (uv[1].1 - uv[0].1) * bu + (uv[2].1 - uv[0].1) * bv;
                if !mask.solid(u, v) {
                    continue;
                }
            }
            best = Some(best.map(|q| q.min(t)).unwrap_or(t));
        }
    }
    best.map(|t| t as f64)
}

fn ray_model(ov: glam::Vec3, dv: glam::Vec3, m: &glam::Mat4, model: &crate::assets::ObjectModel) -> Option<f64> {
    ray_model_masked(ov, dv, m, model, None)
}

fn ray_model_masked(ov: glam::Vec3, dv: glam::Vec3, m: &glam::Mat4, model: &crate::assets::ObjectModel, mask: Option<&crate::assets::TreeMask>) -> Option<f64> {
    let meshes = |o: glam::Vec3| model.parts.iter().filter_map(|p| omsi_geometry::ray_mesh(o, dv, &p.mesh, m)).reduce(f32::min);
    if let Some(t) = meshes(ov) {
        return Some(t as f64);
    }
    if model.parts.is_empty() {
        return None;
    }
    if let Some((_, _, h, r)) = &model.tree {
        return ray_tree(ov, dv, m, *h, *r, mask);
    }
    if model.parts.is_empty() {
        return None;
    }
    // (the box only says how far away the aim is, so the aim's width there is known)
    let t0 = ray_object_box(ov, dv, m, model.lo, model.hi)?;
    let step = (t0 * 0.0025).clamp(0.01, 0.35);
    // (two directions across the ray)
    let up = if dv.z.abs() > 0.9 { glam::Vec3::X } else { glam::Vec3::Z };
    let a = dv.cross(up).normalize_or_zero() * step;
    let b = dv.cross(a).normalize_or_zero() * step;
    [(a, 1.0), (a, -1.0), (b, 1.0), (b, -1.0), (a, 3.0), (a, -3.0), (b, 3.0), (b, -3.0)]
        .into_iter()
        .filter_map(|(n, k)| meshes(ov + n * k))
        .reduce(f32::min)
        .map(|t| t as f64)
}

/// Where a ray passes a piece of a road: `(how far to the side, how far along)`.
///
/// The piece's own closest point to the ray is taken (the ray is a line, so this is a small
/// closed form), and then its height against the ray's, as the pick measures a road's surface:
/// a slanted aim meets a road's height at a different place than it passes closest to it.
/// Where a ray meets the vertical face a spline standing up from `a` to `b` is drawn as, over the
/// height `top`: `(lat, along)`, the first how far it passes to the side of that face.
///
/// A wall, a fence, a hedge or a railing is a *plane standing on its line*, and a click has to
/// meet that plane between the line and the top - not merely pass near the line. Measured as a
/// distance to the line itself, the tolerance reaches straight up as well as sideways: a
/// railing 1.2 m tall then took every click within a metre and a half *above* it, and the road,
/// the crossing, the pavement and the lamps behind it could not be picked at all. What is to the
/// side is a width; what is above is sky.
fn ray_wall_piece(o: DVec3, d: DVec3, a: DVec3, b: DVec3, top: f64) -> Option<(f64, f64)> {
    let u = b - a;
    let flat_len = (u.truncate()).length();
    if flat_len < 1e-9 {
        return None;
    }
    // (the face's own normal, level: the plane holds the segment and the vertical)
    let nu = DVec3::new(-u.y, u.x, 0.0) / flat_len;
    let den = d.dot(nu);
    let (lat, along) = if den.abs() < 1e-9 {
        // (the aim runs along the face: wherever it comes within a hair of it is the same place)
        ray_near_piece(o, d, a, b)?
    } else {
        let t = (a - o).dot(nu) / den;
        if t <= 0.0 {
            return None;
        }
        let p = o + d * t;
        // (the side: the horizontal distance from the face, with the segment's own direction
        // taken out - a slanted piece is a slanted plane, not a wider one)
        let off = p - a;
        let s = off.dot(u) / u.dot(u);
        if !(-0.05..=1.05).contains(&s) {
            return None;
        }
        let side = off - u * s.clamp(0.0, 1.0);
        (DVec3::new(side.x, side.y, 0.0).length(), t)
    };
    // (how high above its own line the aim meets the face; below the line is the ground under it)
    let p = o + d * along;
    let base = a.z + (b.z - a.z) * (((p - a).dot(u)) / u.dot(u)).clamp(0.0, 1.0);
    let h = p.z - base;
    if h < -0.30 || h > top + 0.05 {
        return None;
    }
    Some((lat, along))
}

/// Where a ray meets the ribbon drawn from `x0` to `x1` metres to the right of the piece
/// `a`..`b` (the same side a profile's x is drawn on). `(how far it falls outside that
/// ribbon, how far along the ray)`; inside, the first is 0. This is the road's, kerb's or
/// marking's own surface, not its centre line: a slanted aim meets the surface where it
/// crosses that height, which is not where it passes the line.
fn ray_on_ribbon(o: DVec3, d: DVec3, a: DVec3, b: DVec3, x0: f64, x1: f64) -> Option<(f64, f64)> {
    let u = b - a;
    let flat = u.truncate();
    let fu = flat.length_squared();
    if fu < 1e-12 {
        return None;
    }
    let right = DVec2::new(flat.y, -flat.x) / fu.sqrt();
    let orel = o - a;
    let flat_o = orel.truncate();
    let flat_d = d.truncate();
    let uz = u.z / fu;
    let coeff = d.z - uz * flat_d.dot(flat);
    let t = if coeff.abs() < 1e-8 {
        // (a level aim along a level road: where it comes nearest the piece)
        let (lat, along) = ray_near_piece(o, d, a, b)?;
        let hit = o + d * along;
        let s = (hit - a).truncate().dot(flat) / fu;
        if !(-0.02..=1.02).contains(&s) {
            return None;
        }
        let _ = lat;
        along
    } else {
        let rhs = uz * flat_o.dot(flat) - orel.z;
        let t = rhs / coeff;
        if t <= 0.0 {
            return None;
        }
        t
    };
    let hit = o + d * t;
    let s = (hit - a).truncate().dot(flat) / fu;
    if !(-0.02..=1.02).contains(&s) {
        return None;
    }
    let on = a + u * s.clamp(0.0, 1.0);
    let lateral = (hit - on).truncate().dot(right);
    let (lo, hi) = (x0.min(x1), x0.max(x1));
    let outside = if lateral < lo { lo - lateral } else if lateral > hi { lateral - hi } else { 0.0 };
    Some((outside, t))
}

fn ray_near_piece(o: DVec3, d: DVec3, a: DVec3, b: DVec3) -> Option<(f64, f64)> {
    let u = b - a;
    let au = u.length_squared();
    let w = a - o;
    let (bu, du, eu) = (u.dot(d), u.dot(w), d.dot(w));
    let mut s = 0.0;
    if au > 1e-12 {
        // (t, the place along the ray, is not needed: only the piece's own place on it)
        let den = bu * bu - au;
        if den.abs() > 1e-12 {
            let t = (bu * du - eu * au) / den;
            s = ((bu * t - du) / au).clamp(0.0, 1.0);
        }
    }
    let p = a + u * s;
    let rel = p - o;
    let along = rel.dot(d);
    if along <= 0.0 {
        return None;
    }
    let lat = (rel - d * along).length();
    let cross = if d.z.abs() > 0.1 { rel.z / d.z } else { along };
    Some((lat, cross))
}

fn ray_near_edge(o: DVec3, d: DVec3, a: DVec3, b: DVec3) -> Option<(f64, f64, DVec3)> {
    let u = b - a;
    let au = u.length_squared();
    let w = a - o;
    let (bu, du, eu) = (u.dot(d), u.dot(w), d.dot(w));
    let mut s = 0.0;
    if au > 1e-12 {
        let den = bu * bu - au;
        if den.abs() > 1e-12 {
            let t = (bu * du - eu * au) / den;
            s = ((bu * t - du) / au).clamp(0.0, 1.0);
        }
    }
    let p = a + u * s;
    let rel = p - o;
    let along = rel.dot(d);
    if along <= 0.1 {
        return None;
    }
    let lat = (rel - d * along).length();
    Some((lat, along, p))
}

/// One drag of an end's heading: the roads as they were, and the last bend that fitted.
struct HeadingDrag {
    key: TileKey,
    id: i64,
    at_end: bool,
    tiles: Vec<(TileKey, Vec<omsi_map::MapSpline>)>,
    /// The piece that holds the turned end now.
    end_id: i64,
    last: reshape::Plan,
}

impl Editor {
    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), at: Instant::now(), error: false });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), at: Instant::now(), error: true });
    }

    pub fn set_tool(&mut self, t: Tool) {
        if self.tool != t {
            self.cancel();
            self.tool = t;
            self.sync_path_type();
            self.leave_selection_for_paths();
        }
    }

    /// The selected roads' own AI lanes made editable: each road gets the copy of its type
    /// without lanes, and each lane becomes an AI path spline of its own (see `lanes_edit`).
    pub fn detach_lanes(&mut self, assets: &mut Assets, roots: &crate::install::Roots) {
        let pieces: Vec<(TileKey, i64)> = self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect();
        let Some(doc) = self.doc.as_ref() else { return };
        let mut free = std::collections::HashMap::new();
        for (k, id) in &pieces {
            let Some(file) = doc.spline(*k, *id).map(|s| s.file.clone()) else { continue };
            if free.contains_key(&file.to_lowercase()) {
                continue;
            }
            let Some(m) = assets.spline(&file) else { continue };
            if m.def.paths.is_empty() || m.is_ai_path() || m.def.paths.iter().any(|p| p.kind == 2) {
                continue;
            }
            match crate::lanes_edit::lane_free_copy(roots, &file) {
                Ok(copy) => {
                    free.insert(file.to_lowercase(), copy);
                }
                Err(e) => {
                    self.error(format!("{e}"));
                    return;
                }
            }
        }
        if free.is_empty() {
            self.toast(tr("These roads have no lanes of their own to take apart (rails stay as they are)", "У этих дорог нет полос, которые можно разобрать (рельсы остаются как есть)"));
            return;
        }
        self.history.begin(tr("Make the lanes editable", "Полосы стали редактируемыми"));
        let doc = self.doc.as_mut().unwrap();
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in keys {
            self.history.touch_tile(doc, k);
        }
        self.history.touch_global(doc);
        let n = crate::lanes_edit::detach(doc, assets, &pieces, &free, "Splines\\Marcel\\invis_street.sli", "Splines\\invis_sidewalk.sli");
        self.history.commit();
        self.show_lanes = true;
        self.toast(format!("{} {n}", tr("Roads whose lanes are now editable:", "Дорог с редактируемыми полосами:")));
    }

    /// The whole map's relief taken away: every tile's ground levelled to the map's mean height
    /// (the picture of a satellite map stays; a map from OpenStreetMap needs none), the roads
    /// and the AI paths laid on it again and the junction plates brought to it; one undo step.
    /// How many roads were laid.
    pub fn flatten_terrain(&mut self) -> usize {
        let Some(doc) = self.doc.as_ref() else { return 0 };
        let (sum, n) = doc.tiles.values().flat_map(|t| t.terrain.heights.iter()).fold((0.0f64, 0usize), |(s, n), h| (s + *h as f64, n + 1));
        if n == 0 {
            return 0;
        }
        let level = (sum / n as f64) as f32;
        let all: Vec<Sel> = doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| Sel::Spline(*k, s.id))).collect();
        self.history.begin(tr("Flatten the terrain", "Выровнять рельеф"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for k in &keys {
            self.history.touch_tile(doc, *k);
        }
        self.history.touch_global(doc);
        let Some(doc) = self.doc.as_mut() else { return 0 };
        for t in doc.tiles.values_mut() {
            t.terrain.heights.iter_mut().for_each(|h| *h = level);
            t.touch_terrain();
        }
        // (the junction plates stand at the ground's height now)
        for t in doc.tiles.values_mut() {
            let mut touched = false;
            for o in t.tile.objects.iter_mut().filter(|o| is_own_junction(&o.file)) {
                o.pos[2] = level as f64;
                touched = true;
            }
            if touched {
                t.touch_content();
            }
        }
        crate::onground::lay(doc, &all);
        self.history.commit();
        all.len()
    }

    /// The AI paths are worked on: what was selected (a building, say) is let go, so the
    /// properties and the dots are the paths'.
    fn leave_selection_for_paths(&mut self) {
        if self.tool == Tool::Logic && self.logic == LogicMode::Paths {
            self.select(None);
        }
    }

    pub fn set_logic(&mut self, m: LogicMode) {
        if self.logic != m {
            self.cancel();
            self.logic = m;
            self.leave_selection_for_paths();
            self.object_type = None;
            self.ghost_pos = None;
            self.sync_path_type();
        }
    }

    /// AI paths are drawn as roads are: while they are, the road machinery's type is the
    /// path's, and the road type waits.
    fn sync_path_type(&mut self) {
        let paths = self.tool == Tool::Logic && self.logic == LogicMode::Paths;
        match (paths, self.stashed_road.is_some()) {
            (true, false) => self.stashed_road = Some(std::mem::replace(&mut self.road_type, self.path_type.clone())),
            (false, true) => self.road_type = self.stashed_road.take().unwrap_or(None),
            _ => {}
        }
    }

    /// Choose the AI path type (while drawing paths, the road machinery takes it at once).
    pub fn set_path_type(&mut self, rel: String) {
        self.path_type = Some(rel.clone());
        if self.stashed_road.is_some() {
            self.road_type = Some(rel);
        }
    }

    /// Drawing AI paths with the Logic tool.
    pub fn drawing_paths(&self) -> bool {
        self.tool == Tool::Logic && self.logic == LogicMode::Paths && !self.path_edit
    }

    /// AI paths are edited: only they can be picked.
    pub fn editing_paths(&self) -> bool {
        self.tool == Tool::Logic && self.logic == LogicMode::Paths && self.path_edit
    }

    /// The tool the mouse works as: the Logic tool draws paths as roads are drawn and
    /// places everything else as objects are placed.
    fn acts_as(&self) -> Tool {
        match self.tool {
            Tool::Logic if self.logic == LogicMode::Paths && self.path_edit => Tool::Select,
            Tool::Logic if self.logic == LogicMode::Paths => Tool::Roads,
            Tool::Logic => Tool::Objects,
            t => t,
        }
    }

    /// Stop what the tool is in the middle of.
    pub fn cancel(&mut self) {
        // (a grab or a turn taken hold of by R is called off: nothing of it stands)
        if self.grab.take().is_some() || self.rot.take().is_some() {
            if let Some(doc) = &mut self.doc {
                self.history.rollback(doc);
            }
        }
        self.road_start = None;
        self.road_plan = None;
        self.parking_start = None;
        self.drag = Drag::None;
        self.reshape = None;
        self.select_box = None;
        self.ring_centre = None;
        self.plant_outline.clear();
        self.poly_draw = false;
        self.poly_pts.clear();
        self.ramp_start = None;
        self.water_pts.clear();
        self.link_pick = None;
        self.link_pick_many = None;
        self.sample = None;
        self.attach_to.clear();
        self.sample_browser = false;
        self.path_connect = None;
        self.cutting = false;
        self.vertex_snap = None;
        self.edge_snap = None;
        if let Some(doc) = &mut self.doc {
            self.history.commit();
            let _ = doc;
        }
    }

    /// Undo the last step. What the tool was in the middle of stops first: it may stand on
    /// what the undo takes away (a road drawn on from the end of the one undone).
    pub fn undo(&mut self) {
        if let Some(m) = self.mesh.as_mut().filter(|m| m.editing) {
            m.undo();
            return;
        }
        self.cancel();
        let groups = self.groups().to_vec();
        if let Some(d) = self.doc.as_mut() {
            self.history.undo(d);
        }
        if self.groups() != groups.as_slice() {
            self.save_groups();
        }
        self.select(None);
    }

    pub fn redo(&mut self) {
        if let Some(m) = self.mesh.as_mut().filter(|m| m.editing) {
            m.redo();
            return;
        }
        self.cancel();
        let groups = self.groups().to_vec();
        if let Some(d) = self.doc.as_mut() {
            self.history.redo(d);
        }
        if self.groups() != groups.as_slice() {
            self.save_groups();
        }
        self.select(None);
    }

    pub fn open(&mut self, doc: Document) {
        self.history.clear();
        self.select(None);
        self.hover = None;
        self.cancel();
        // (what was kept by IDCode belongs to the map that was open)
        self.junction_options.clear();
        self.pending_rebuild.clear();
        self.pending_options.clear();
        self.pending_arms.clear();
        self.paint_layer = if doc.global.ground_textures.len() > 1 { 1 } else { 0 };
        self.session_first_id = doc.global.next_id_code;
        let mut doc = doc;
        doc.groups = crate::mapgroups::load(&doc.dir);
        self.doc = Some(doc);
    }

    /// The map's groups (things a click selects and a drag moves as one).
    pub fn groups(&self) -> &[crate::mapgroups::MapGroup] {
        self.doc.as_ref().map(|d| d.groups.as_slice()).unwrap_or(&[])
    }

    /// A selection grown to the whole of the groups it touches.
    fn with_groups(&self, v: Vec<Sel>) -> Vec<Sel> {
        match self.doc.as_ref() {
            Some(doc) if !doc.groups.is_empty() => crate::mapgroups::expand(doc, &doc.groups, &v),
            _ => v,
        }
    }

    /// The groups changed (one undo step), and written beside the map.
    fn change_groups(&mut self, label: &str, f: impl FnOnce(&mut Vec<crate::mapgroups::MapGroup>)) {
        let Some(doc) = self.doc.as_mut() else { return };
        let before = doc.groups.clone();
        f(&mut doc.groups);
        if doc.groups != before {
            self.history.push_snapshot(label, crate::history::Snapshot { groups: Some(before), ..Default::default() });
            self.save_groups();
        }
    }

    /// The group (its place among the map's) the selection is all of, if it is one.
    pub fn selected_group(&self) -> Option<usize> {
        let sels = self.selection();
        let first = sels.first()?;
        let doc = self.doc.as_ref()?;
        let g = crate::mapgroups::group_of(&doc.groups, crate::mapgroups::id_of(*first))?;
        let all = crate::mapgroups::expand(doc, &doc.groups, &[*first]);
        (all.len() == sels.len() && all.iter().all(|s| sels.contains(s))).then_some(g)
    }

    /// Whether anything selected belongs to a group.
    pub fn selection_grouped(&self) -> bool {
        self.selection().iter().any(|s| crate::mapgroups::group_of(self.groups(), crate::mapgroups::id_of(*s)).is_some())
    }

    /// The selection made a group of its own (taken out of any it was in).
    pub fn group_selection(&mut self) {
        let ids: Vec<i64> = self.selection().iter().map(|s| crate::mapgroups::id_of(*s)).collect();
        if ids.len() < 2 {
            self.toast(tr("Select two things or more to group them", "Выделите два объекта или больше, чтобы сгруппировать"));
            return;
        }
        let name = crate::mapgroups::free_name(self.groups(), tr("Group", "Сгруппировать"));
        let n2 = name.clone();
        self.change_groups(tr("Group", "Сгруппировать"), move |groups| {
            for g in groups.iter_mut() {
                g.ids.retain(|id| !ids.contains(id));
            }
            groups.retain(|g| g.ids.len() >= 2);
            groups.push(crate::mapgroups::MapGroup { name: n2, ids });
        });
        self.toast(format!("{} «{name}»", tr("Grouped:", "Сгруппировано:")));
    }

    /// The groups the selection touches undone (their things stay where they are).
    pub fn ungroup_selection(&mut self) {
        let ids: Vec<i64> = self.selection().iter().map(|s| crate::mapgroups::id_of(*s)).collect();
        let before = self.groups().len();
        self.change_groups(tr("Ungroup", "Разгруппировать"), |groups| groups.retain(|g| !g.ids.iter().any(|id| ids.contains(id))));
        if self.groups().len() != before {
            self.toast(tr("Ungrouped", "Разгруппировано"));
        }
    }

    pub fn rename_group(&mut self, g: usize, name: &str) {
        let name = name.to_string();
        self.change_groups(tr("Rename group", "Имя группы"), move |groups| {
            if let Some(x) = groups.get_mut(g) {
                x.name = name;
            }
        });
    }

    /// Select every thing of a group.
    pub fn select_group(&mut self, g: usize) {
        let Some(doc) = self.doc.as_ref() else { return };
        let v: Vec<Sel> = doc.groups.get(g).map(|x| x.ids.iter().filter_map(|id| crate::mapgroups::sel_of(doc, *id)).collect()).unwrap_or_default();
        self.set_selection(v);
    }

    /// The groups written beside the map at once (they are not part of OMSI 2's files).
    fn save_groups(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return };
        if let Err(e) = crate::mapgroups::save(&doc.dir, &doc.groups) {
            self.error(format!("groups.json: {e}"));
        }
    }

}

/// The free road ends within `reach` of `centre` that face it (the arms a junction plate
/// there had), nearest first.
fn ends_facing(doc: &Document, centre: DVec2, reach: f64) -> Vec<crate::junction::Arm> {
    let mut found: Vec<(f64, crate::junction::Arm)> = Vec::new();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            let c = omsi_geometry::SplineCurve::from_map(s, org);
            for at_end in [false, true] {
                if (if at_end { s.next_id } else { s.prev_id }) != 0 {
                    continue;
                }
                let (p, h) = if at_end { (c.end_point(), c.heading_at(s.length)) } else { (c.point_at(0.0), c.heading_at(0.0) + 180.0) };
                let to = centre - p.truncate();
                let d = to.length();
                let off = ((roads::heading_of(to) - h + 540.0).rem_euclid(360.0) - 180.0).abs();
                if d < reach && (d < 1.0 || off < 35.0) {
                    found.push((d, crate::junction::Arm { key: *k, id: s.id, at_end }));
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|f| f.1).collect()
}

/// A junction openMapper made (and can make again): `Sceneryobjects\openMapper\<map>\junction_<id>.sco`.
/// A junction plate's helper points (x, forward, height, heading out) and whether it stands
/// at a height of its own: from its model, or, for a plate made in this very build and not
/// loaded yet, read from its file.
fn plate_helpers(content: &std::path::Path, assets: &mut Assets, file: &str) -> Option<(bool, Vec<[f32; 4]>)> {
    if let Some(m) = assets.object(file) {
        return Some((m.abs_height, m.helpers.iter().map(|h| h.0).collect()));
    }
    let sco = omsi_scenery::SceneryObject::load(&omsi_cfg::resolve_path(content, file)).ok()?;
    // (OMSI's order: x, height, forward)
    Some((sco.absolute_height(), sco.spline_helpers.iter().map(|h| [h.x, h.z, h.y, h.heading + 180.0]).collect()))
}

pub fn is_own_junction(file: &str) -> bool {
    let f = file.to_lowercase();
    f.contains("\\openmapper\\") && f.contains("junction_")
}

/// A heading to the nearest whole 15 degrees.
pub fn snap_deg(h: f64, step: f64) -> f64 {
    let step = if step > 0.0 { step } else { 15.0 };
    roads::norm_deg((h / step).round() * step)
}

// -------------------------------------------------------------------- selection and editing

impl Editor {
    /// The parent an object takes its state from, and the objects that take theirs from it
    /// (`[varparent]`), both by tile and IDCode. Read from the whole map the first time it is
    /// asked for and kept while the map does not change.
    pub fn links_of(&mut self, id: i64, parent: Option<i64>) -> (Option<(TileKey, i64)>, Vec<(TileKey, i64)>) {
        let Some(doc) = self.doc.as_ref() else { return (None, Vec::new()) };
        let rev = doc.content_rev();
        if let Some((cached_rev, cached_id, got)) = &self.links_cache {
            if *cached_rev == rev && *cached_id == id {
                return got.clone();
            }
        }
        let parent = parent.and_then(|p| {
            doc.tiles.iter().find_map(|(k, t)| {
                let hit = t.tile.objects.iter().chain(&t.tile.attach_objects).any(|o| o.id == p) || t.tile.spline_attachments.iter().any(|a| a.id == p);
                hit.then_some((*k, p))
            })
        });
        let mut children = Vec::new();
        for (k, t) in &doc.tiles {
            for o in t.tile.objects.iter().chain(&t.tile.attach_objects) {
                if o.var_parent == Some(id) {
                    children.push((*k, o.id));
                }
            }
            for a in &t.tile.spline_attachments {
                if a.var_parent == Some(id) {
                    children.push((*k, a.id));
                }
            }
        }
        let got = (parent, children);
        self.links_cache = Some((rev, id, got.clone()));
        got
    }

    /// Everything selected, the one shown in the properties first.
    ///
    /// `also` is kept free of duplicates and of the one shown first (see
    /// [`set_selection`](Self::set_selection)), so this is a copy and nothing more: the windows
    /// and the view read the selection several times a frame, and a selection of a hundred
    /// thousand deduplicated on each read was most of a frame.
    /// The selection grows and the map's picture with it: the minimap can wait.
    pub fn moving(&self) -> bool {
        self.grab.is_some() || self.rot.is_some() || !matches!(self.drag, Drag::None)
    }

    pub fn selection(&self) -> Vec<Sel> {
        let Some(p) = self.selected else { return Vec::new() };
        let mut v: Vec<Sel> = Vec::with_capacity(1 + self.also.len());
        v.push(p);
        v.extend_from_slice(&self.also);
        v
    }

    pub fn is_selected(&self, s: Sel) -> bool {
        self.selected == Some(s) || (self.selected.is_some() && self.also.contains(&s))
    }

    /// Select one thing (or nothing).
    pub fn select(&mut self, s: Option<Sel>) {
        self.selected = s;
        self.path_point = None;
        self.path_connect = None;
        self.also.clear();
    }

    /// `N` outside the roads tool and the AI-path editor: a short spline carried on from the
    /// end of the selected one, as the crossing editor's N carries a path on. The new piece
    /// leaves the way that one arrives, on the same radius, eight to fifteen metres long, and
    /// becomes the selection. False when this key should stay "place a new object".
    pub fn continue_spline(&mut self) -> bool {
        if self.acts_as() == Tool::Roads || self.editing_paths() {
            return false;
        }
        let Some(Sel::Spline(k, id)) = self.selected else { return false };
        let Some(doc) = self.doc.as_ref() else { return false };
        let Some(s) = doc.spline(k, id).cloned() else { return false };
        if s.next_id != 0 {
            self.toast(tr("This end is already joined to something", "Этот конец уже к чему-то присоединён"));
            return true;
        }
        let org = tile_origin(k);
        let curve = omsi_geometry::SplineCurve::from_map(&s, org);
        let start = curve.end_point();
        let heading = roads::norm_deg(curve.heading_at(s.length));
        let length = s.length.clamp(8.0, 15.0);
        let radius = if s.radius.is_finite() { s.radius } else { 0.0 };
        let seg = Seg { start: start.truncate(), heading, length, radius };
        let nk = tile_of(start.truncate());
        if !doc.tiles.contains_key(&nk) {
            self.error(tr("The road leaves the map: add tiles there first", "Дорога выходит за карту: сначала добавьте тайлы"));
            return true;
        }
        let z1 = if self.auto_terrain && !self.keep_height { doc.ground(seg.end()) } else { start.z + curve.slope_at(s.length) * length };
        let grade = (z1 - start.z) / length * 100.0;
        let norg = tile_origin(nk);
        let tex = s.tex_offset + s.length;
        let chain = s.map_chain_offset.map(|c| c + s.length);
        self.history.begin(tr("Build road", "Строительство дороги"));
        let doc = self.doc.as_mut().unwrap();
        self.history.touch_tile(doc, k);
        if nk != k {
            self.history.touch_tile(doc, nk);
        }
        self.history.touch_global(doc);
        let nid = doc.new_id();
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(old) = t.tile.splines.iter_mut().find(|sp| sp.id == id && !sp.deleted) {
                old.next_id = nid;
            }
            t.touch_content();
        }
        let q = MapSpline {
            id: nid,
            prev_id: id,
            next_id: 0,
            pos: [start.x - norg.x, start.y - norg.y, start.z],
            heading,
            length,
            radius,
            grad_start: grade,
            grad_end: grade,
            delta_h: Some(z1 - start.z),
            is_h: true,
            tex_offset: tex,
            map_chain_offset: chain,
            deleted: false,
            ..s
        };
        let t = doc.tiles.get_mut(&nk).unwrap();
        t.tile.splines.push(q);
        t.touch_content();
        self.finish_step();
        self.select(Some(Sel::Spline(nk, nid)));
        true
    }

    pub fn set_selection(&mut self, v: Vec<Sel>) {
        let mut v = v.into_iter();
        self.selected = v.next();
        self.path_point = None;
        self.path_connect = None;
        let rest: Vec<Sel> = v.collect();
        // (deduplicated here once, so every read of the selection is a copy and nothing more:
        // the windows and the view read it several times a frame, and a selection of a
        // hundred thousand deduplicated on each read was most of a frame)
        self.also.clear();
        if rest.len() <= 1 {
            self.also.extend(rest.into_iter().filter(|s| Some(*s) != self.selected));
            return;
        }
        let mut seen: std::collections::HashSet<Sel> = std::collections::HashSet::with_capacity(rest.len());
        if let Some(p) = self.selected {
            seen.insert(p);
        }
        self.also.extend(rest.into_iter().filter(|s| seen.insert(*s)));
    }

    /// As [`set_selection`](Self::set_selection), for a list already free of duplicates and of
    /// the one that goes first (what a drag or a grab carries: it was read from a selection
    /// and moved, so nothing of it is twice).
    pub fn set_selection_unique(&mut self, v: Vec<Sel>) {
        let mut v = v.into_iter();
        self.selected = v.next();
        self.path_point = None;
        self.path_connect = None;
        self.also.clear();
        self.also.extend(v);
    }

    /// Shift-click: in the selection if it was not, out if it was.
    pub fn toggle_selected(&mut self, s: Sel) {
        let mut v = self.selection();
        // (a group comes and goes as one)
        let whole = if self.ctrl_held { vec![s] } else { self.with_groups(vec![s]) };
        if v.contains(&s) {
            v.retain(|x| !whole.contains(x));
        } else {
            for (i, w) in whole.into_iter().enumerate() {
                if !v.contains(&w) {
                    v.insert(i, w);
                }
            }
        }
        self.set_selection(v);
    }

    /// The spline selected alone (its grips are shown).
    pub fn single_spline(&self) -> Option<(TileKey, i64)> {
        match (self.selected, self.also.iter().any(|s| Some(*s) != self.selected)) {
            (Some(Sel::Spline(k, id)), false) => Some((k, id)),
            _ => None,
        }
    }

    /// Where the grips are: a road's three (its two ends and its middle); on an AI path, a grip
    /// at each of its points (the ends and the joints of its pieces) and one in the middle of
    /// each piece, to bend it.
    fn handles(&self) -> Vec<((TileKey, i64), Handle, DVec3)> {
        let Some(doc) = self.doc.as_ref() else { return Vec::new() };
        let pieces: Vec<(TileKey, i64)> = if self.editing_paths() {
            self.selection().into_iter().filter_map(|s| if let Sel::Spline(k, id) = s { Some((k, id)) } else { None }).collect()
        } else {
            self.single_spline().into_iter().collect()
        };
        let mut out = Vec::new();
        for (k, id) in pieces.iter().copied() {
            let Some(s) = doc.spline(k, id) else { continue };
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
            // (a joint is the grip of the piece that ends there)
            let joined_before = self.editing_paths() && s.prev_id != 0 && pieces.iter().any(|p| p.1 == s.prev_id);
            if !joined_before {
                out.push(((k, id), Handle::Start, c.point_at(0.0)));
            }
            out.push(((k, id), Handle::End, c.end_point()));
            out.push(((k, id), Handle::Mid, c.point_at(s.length * 0.5)));
        }
        out
    }

    /// A grip as a ball: its centre and radius. The radius follows the size of the spline
    /// (a kerb's grips are small, a street's larger), but never drops below a few pixels
    /// on the screen, however far the camera is.
    fn grip(&self, assets: &mut Assets, sp: (TileKey, i64), h: Handle, at: DVec3, dist: f64) -> (DVec3, f64) {
        let half = self.doc.as_ref().and_then(|d| d.spline(sp.0, sp.1)).and_then(|s| assets.spline(&s.file)).map(|m| m.half_width as f64).unwrap_or(1.5);
        let r = (half * 0.05).max(dist * 0.0025).clamp(0.05, 1.0);
        let r = if h == Handle::Mid { r * 0.75 } else { r };
        (at + DVec3::Z * (r * 0.5), r)
    }

    /// The grip the ray from `o` along `d` passes through (or just by: a grip takes clicks
    /// well beyond its edge). A point beats the middle of a piece when they lie close.
    fn handle_at_ray(&self, assets: &mut Assets, o: DVec3, d: DVec3) -> Option<((TileKey, i64), Handle)> {
        let dir = d.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        self.handles()
            .into_iter()
            .filter_map(|(sp, h, q)| {
                let t = (q - o).dot(dir);
                if t <= 0.0 {
                    return None;
                }
                let (c, r) = self.grip(assets, sp, h, q, t);
                let off = (c - (o + dir * (c - o).dot(dir))).length();
                (off < r * 1.8).then_some(((sp, h), off / r + if h == Handle::Mid { 0.3 } else { 0.0 }))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(x, _)| x)
    }

    /// Take the picked point out of an AI path: the two pieces that meet there become one (its
    /// shape fitted again between their far ends), or, at an end, the last piece goes.
    fn remove_path_point(&mut self) {
        let Some(((k, id), h)) = self.path_point.take() else { return };
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id).cloned() else { return };
        // (the piece before the point and the one after it)
        let (a, b) = match h {
            Handle::End if s.next_id != 0 => (Some((k, id)), doc.find_spline(s.next_id).map(|(nk, n)| (nk, n.id))),
            Handle::Start if s.prev_id != 0 => (doc.find_spline(s.prev_id).map(|(pk, p)| (pk, p.id)), Some((k, id))),
            Handle::Mid => {
                self.toast(tr("Pick a point (a dot at an end or where pieces meet) to take it out", "Выберите точку (кружок на конце или на стыке кусков), чтобы убрать её"));
                return;
            }
            // an end of the path: its last piece goes, if there is another
            _ => (None, None),
        };
        match (a, b) {
            (Some(a), Some(b)) => {
                let (Some(sa), Some(sb)) = (doc.spline(a.0, a.1).cloned(), doc.spline(b.0, b.1).cloned()) else { return };
                let (ca, cb) = (omsi_geometry::SplineCurve::from_map(&sa, tile_origin(a.0)), omsi_geometry::SplineCurve::from_map(&sb, tile_origin(b.0)));
                let (p0, p1) = (ca.point_at(0.0), cb.end_point());
                let keep0 = sa.prev_id != 0;
                let keep1 = sb.next_id != 0;
                let segs = reshape::fit(
                    reshape::End { pos: p0.truncate(), heading: keep0.then(|| roads::norm_deg(sa.heading)) },
                    reshape::End { pos: p1.truncate(), heading: keep1.then(|| roads::norm_deg(cb.heading_at(sb.length))) },
                )
                .or_else(|| reshape::fit(reshape::End { pos: p0.truncate(), heading: None }, reshape::End { pos: p1.truncate(), heading: None }));
                let Some(segs) = segs else {
                    self.error(tr("That bend is too sharp", "Слишком крутой поворот"));
                    return;
                };
                self.history.begin(tr("Remove a point of the path", "Убрать точку пути"));
                let plan = reshape::Plan { pieces: vec![reshape::Piece { key: a.0, id: a.1, segs, z0: p0.z, z1: p1.z, g0: None, g1: None }] };
                self.apply_plan(&plan);
                if let Some(doc) = self.doc.as_mut() {
                    // (the second piece goes; what followed it follows the first)
                    for t in [a.0, b.0] {
                        self.history.touch_tile(doc, t);
                    }
                    let after = sb.next_id;
                    // (kept before the delete unlinks it, or undo would leave it unlinked)
                    if let Some((nk, _)) = doc.find_spline(after) {
                        self.history.touch_tile(doc, nk);
                    }
                    doc.delete_spline(b.0, b.1);
                    if let Some(t) = doc.tiles.get_mut(&a.0) {
                        if let Some(x) = t.tile.splines.iter_mut().find(|x| x.id == a.1) {
                            x.next_id = after;
                        }
                        t.touch_content();
                    }
                    if after != 0 {
                        if let Some((nk, _)) = doc.find_spline(after) {
                            if let Some(t) = doc.tiles.get_mut(&nk) {
                                for x in t.tile.splines.iter_mut().filter(|x| x.id == after) {
                                    x.prev_id = a.1;
                                }
                                t.touch_content();
                            }
                        }
                    }
                }
                self.history.commit();
                self.select_path_pieces(a.0, a.1);
                self.toast(tr("Point taken out", "Точка убрана"));
            }
            _ => {
                // an end: the piece that ends the path goes, if the path has more than that one
                let linked = if h == Handle::Start { s.next_id != 0 } else { s.prev_id != 0 };
                if !linked {
                    self.toast(tr("A path of one piece: Del with nothing picked deletes it", "Путь из одного куска: Del без выбранной точки удалит его целиком"));
                    return;
                }
                self.history.begin(tr("Remove a point of the path", "Убрать точку пути"));
                if let Some(doc) = self.doc.as_mut() {
                    let (other, other_end) = if h == Handle::Start { (s.next_id, false) } else { (s.prev_id, true) };
                    self.history.touch_tile(doc, k);
                    if let Some((ok, _)) = doc.find_spline(other) {
                        self.history.touch_tile(doc, ok);
                        if let Some(t) = doc.tiles.get_mut(&ok) {
                            for x in t.tile.splines.iter_mut().filter(|x| x.id == other) {
                                if other_end { x.next_id = 0 } else { x.prev_id = 0 }
                            }
                            t.touch_content();
                        }
                        doc.delete_spline(k, id);
                        self.history.commit();
                        self.select_path_pieces(ok, other);
                        return;
                    }
                }
                self.history.commit();
            }
        }
    }

    /// The Move / Rotate / Scale handles of the selection (None: the Select tool's plain
    /// mode, nothing selected, or a single road being moved or scaled, which has grips of its
    /// own for that; it can still be turned).
    pub fn gizmo(&self) -> Option<crate::gizmo::Gizmo> {
        use crate::gizmo::{Gizmo, Mode};
        if let Some(m) = self.mesh.as_ref().filter(|m| m.editing) {
            // (in the edit mode the handles move what is selected, even in plain Select)
            return m.gizmo(match self.xform {
                Xform::Rotate => Mode::Rotate,
                Xform::Scale => Mode::Scale,
                _ => Mode::Move,
            });
        }
        if self.tool != Tool::Select || self.xform == Xform::Select || self.cutting || self.ruler.is_some() {
            return None;
        }
        // (a road selected alone has only the turning handle: read from the selection kept rather
        // than from a copy of it made again - copies of a selection of thousands were most of a frame)
        if self.xform != Xform::Rotate && matches!(self.selected, Some(Sel::Spline(..))) && self.also.iter().all(|s| Some(*s) == self.selected) {
            return None;
        }
        let sels = self.selection();
        if sels.is_empty() {
            return None;
        }
        let doc = self.doc.as_ref()?;
        // (a selection of thousands: its middle read from every so many of them - a reading of
        // each, the whole map walked each frame, was most of a frame)
        let step = (sels.len() / 1024).max(1);
        let pts: Vec<DVec3> = sels.iter().step_by(step).filter_map(|s| self.world_of(doc, *s)).collect();
        if pts.is_empty() {
            return None;
        }
        let middle = pts.iter().sum::<DVec3>() / pts.len() as f64;
        let pivot = if self.xform == Xform::Rotate { road_start(doc, &sels).unwrap_or(middle) } else { middle };
        let mode = match self.xform {
            Xform::Rotate => Mode::Rotate,
            Xform::Scale => Mode::Scale,
            _ => Mode::Move,
        };
        // (one object scales along its own axes; the rest use the world's)
        let axes = match (mode, sels.as_slice()) {
            (Mode::Scale, [Sel::Object(k, id)]) => doc.object(*k, *id).map(|o| glam::DMat3::from_quat(crate::gizmo::object_quat(o.rot))).unwrap_or(glam::DMat3::IDENTITY),
            _ => glam::DMat3::IDENTITY,
        };
        // (a road turns only about the vertical: tilting it is its climb and banking)
        let roads = sels.iter().any(|s| matches!(s, Sel::Spline(..)));
        let allowed = if mode == Mode::Rotate && roads { [false, false, true] } else { [true; 3] };
        Some(Gizmo { mode, pivot, axes, allowed, cap: self.gizmo_cap.get() })
    }

    /// Where a selected thing stands in the world: an object's origin, a road's middle.
    fn world_of(&self, doc: &Document, s: Sel) -> Option<DVec3> {
        match s {
            Sel::Object(k, id) => {
                let o = doc.object(k, id)?;
                let abs = self.known_helpers.get(&o.file.to_lowercase()).map(|h| h.0).unwrap_or(false);
                Some(doc.object_world(k, o, abs))
            }
            Sel::Spline(k, id) => doc.spline(k, id).map(|sp| omsi_geometry::SplineCurve::from_map(sp, tile_origin(k)).point_at(sp.length * 0.5)),
            Sel::Attached(k, id) => selection::attachment_first(doc, k, id).map(|f| f.pose.pos),
        }
    }

    /// The view the handles are picked and dragged in, each frame.
    pub fn set_gizmo_view(&mut self, cam: &crate::camera::Camera, w: f32, h: f32, x: f32, y: f32) {
        self.gizmo_view = Some(crate::gizmo::View { cam: cam.clone(), w: w.max(1.0), h: h.max(1.0), pointer: DVec2::new(x as f64, y as f64) });
    }

    /// A drag let go of without its end (cancelled with Esc).
    pub fn stop_drag(&mut self) {
        self.drag = Drag::None;
    }

    /// What a drag of the handles or a sized operation has come to, for the status bar.
    pub fn drag_readout(&self) -> Option<String> {
        use crate::gizmo::Mode;
        // (the grab: how far it has gone, and the keys that steer it)
        if let Some(g) = &self.grab {
            let axis = match g.axis_name() {
                "" => String::new(),
                a => format!(" {a}"),
            };
            let d = g.delta;
            let path = if self.path_count > 0 {
                format!(" · {} {}", tr("Path", "Путь"), self.path_snap % self.path_count)
            } else {
                String::new()
            };
            return Some(format!(
                "{} {axis} {:.3} m ({:.3}, {:.3}, {:.3}){path} · {} · {}",
                tr("Grab", "Захват"),
                d.length(),
                d.x,
                d.y,
                d.z,
                tr("Ctrl: snap onto a path, F9: the next one", "Ctrl: привязать к пути, F9: следующий"),
                tr("X / Y / Z: lock the axis, numbers: how far, Enter or a click: done, Esc: cancel", "X / Y / Z: закрепить ось, цифры: как далеко, Enter или клик: готово, Esc: отмена")
            ));
        }
        if let Some((kind, v)) = self.mesh.as_ref().and_then(|m| m.modal_value()) {            let what = match kind {
                crate::meshedit::Sizing::Extrude => tr("Extrude", "Выдавливание"),
                crate::meshedit::Sizing::Inset => tr("Inset", "Вставка"),
                crate::meshedit::Sizing::Bevel => tr("Bevel", "Фаска"),
                crate::meshedit::Sizing::LoopCut(_) => tr("Loop cut", "Разрез петлёй"),
            };
            return Some(format!("{what} {v:.3} · {}", tr("click: done, right click / Esc: cancel, wheel: segments", "клик: готово, правый клик / Esc: отмена, колесо: сегменты")));
        }
        // (a turn taken hold of by R: how far it has turned, and the keys that steer it)
        if let Some(g) = &self.rot {
            return Some(format!(
                "{} {} · {} · {}",
                tr("Rotate", "Поворот"),
                g.readout(),
                tr("Shift: tenths of a degree", "Shift: десятые градуса"),
                tr("numbers: a turn in degrees, Enter or a click: done, Esc: cancel", "цифры: поворот в градусах, Enter или клик: готово, Esc: отмена")
            ));
        }
        let mode = match self.drag {
            Drag::Gizmo { grab, started: true } | Drag::MeshGizmo { grab, started: true } => grab.gizmo.mode,
            _ => return None,
        };
        Some(match mode {
            Mode::Move => format!("{} {:.3} m", tr("Move", "Перемещение"), self.xform_value),
            Mode::Rotate => format!("{} {:.1}°", tr("Rotate", "Поворот"), self.xform_value),
            Mode::Scale => format!("{} ×{:.3}", tr("Scale", "Масштаб"), self.xform_value),
        })
    }

    pub fn gizmo_view(&self) -> Option<crate::gizmo::View> {
        self.gizmo_view.clone()
    }

    /// Whether the cursor is on a handle (a press there takes it instead of the map).
    pub fn gizmo_under_cursor(&self) -> bool {
        matches!(self.drag, Drag::Gizmo { .. } | Drag::MeshGizmo { .. }) || matches!((self.gizmo(), &self.gizmo_view), (Some(g), Some(v)) if g.hit(v).is_some())
    }

    fn start_gizmo(&mut self, gz: crate::gizmo::Gizmo, part: crate::gizmo::Part, view: &crate::gizmo::View) {
        let Some(doc) = self.doc.as_ref() else { return };
        let sels = self.selection();
        let mut from: Vec<Origin> = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
        let mut partial = false;
        if gz.mode == crate::gizmo::Mode::Scale {
            let had = from.len();
            from.retain(|o| matches!(o.sel, Sel::Object(..)));
            if from.is_empty() {
                self.toast(tr("Roads are not scaled: change their length and width in their properties", "Дороги не масштабируются: длина и ширина меняются в их свойствах"));
                return;
            }
            partial = from.len() < had;
        }
        self.move_z_from = from.iter().map(|o| match o.sel {
            Sel::Object(k, id) => doc.object(k, id).map(|o| o.pos[2]).unwrap_or(0.0),
            Sel::Spline(k, id) => doc.spline(k, id).map(|s| s.pos[2]).unwrap_or(0.0),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.offset[1]).unwrap_or(0.0),
        })
        .collect();
        self.move_rot_from = from.iter().map(|o| match o.sel {
            Sel::Object(k, id) => doc.object(k, id).map(|o| o.rot).unwrap_or([0.0; 3]),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| a.rot).unwrap_or([0.0; 3]),
            Sel::Spline(..) => [0.0; 3],
        }).collect();
        self.move_world_from = from.iter().map(|o| self.world_of(doc, o.sel).unwrap_or(DVec3::new(o.pos.x, o.pos.y, 0.0))).collect();
        self.move_from = from;
        self.xform_value = 0.0;
        self.drag = Drag::Gizmo { grab: crate::gizmo::Grab::new(gz, part, view), started: false };
        if partial {
            self.toast(tr("Only the objects are scaled, the roads stay", "Масштабируются только объекты, дороги остаются"));
        }
    }

    /// A handle dragged: the selection follows from where it stood when it was taken.
    fn drag_gizmo(&mut self, grab: crate::gizmo::Grab, started: bool) {
        use crate::gizmo::Change;
        let Some(view) = self.gizmo_view.clone() else { return };
        let change = grab.change(&view, self.snap_angle.then_some(self.angle_step));
        if !started {
            if !grab.moved(&view) || self.move_from.is_empty() {
                return;
            }
            self.history.begin(match change {
                Change::Move(_) => tr("Move", "Перемещение"),
                Change::Turn(..) => tr("Rotate", "Поворот"),
                Change::Scale(_) => tr("Scale", "Масштаб"),
            });
            self.drag = Drag::Gizmo { grab, started: true };
            self.move_arms = self.arms_for(&self.selection());
        }
        match change {
            Change::Move(d) => self.gizmo_move(grab.part, d),
            Change::Turn(axis, deg) => self.gizmo_turn(grab.gizmo.pivot, axis, deg),
            Change::Scale(s) => self.gizmo_scale(&grab.gizmo, s),
        }
    }

    fn gizmo_move(&mut self, part: crate::gizmo::Part, d: DVec3) {
        let first = self.move_from[0].pos;
        let mut delta = d.truncate();
        if delta.length() > 1e-9 {
            delta = self.snap_point(first + delta) - first;
            // (the grid may not pull it off the arrow it is held to)
            match part {
                crate::gizmo::Part::Axis(0) => delta.y = 0.0,
                crate::gizmo::Part::Axis(1) => delta.x = 0.0,
                _ => {}
            }
        }
        let dz = if self.snap_grid { (d.z / 0.05).round() * 0.05 } else { d.z };
        let Some(doc) = self.doc.as_mut() else { return };
        let now = selection::transform(doc, &mut self.history, &self.move_from, DVec2::ZERO, 0.0, delta);
        for (i, o) in self.move_from.iter().enumerate() {
            set_height(doc, &mut self.history, o.sel, self.move_z_from[i] + dz);
        }
        let all: Vec<selection::Arm> = self.move_arms.iter().flat_map(|g| g.1.iter().copied()).collect();
        self.carry_preview = selection::carry_plans(doc, &all, DVec2::ZERO, 0.0, delta, 0.0, &|_| false).into_iter().flatten().collect();
        self.move_delta = delta;
        self.xform_value = DVec3::new(delta.x, delta.y, dz).length();
        self.set_selection_unique(now);
    }

    fn gizmo_turn(&mut self, pivot: DVec3, axis: DVec3, deg: f64) {
        let Some(doc) = self.doc.as_mut() else { return };
        // about the vertical: as the Select tool always turned things (roads too)
        if axis.z.abs() > 0.999 {
            let cw = -deg * axis.z.signum();
            let now = selection::transform(doc, &mut self.history, &self.move_from, pivot.truncate(), cw, DVec2::ZERO);
            let all: Vec<selection::Arm> = self.move_arms.iter().flat_map(|g| g.1.iter().copied()).collect();
            self.carry_preview = selection::carry_plans(doc, &all, pivot.truncate(), cw, DVec2::ZERO, 0.0, &|_| false).into_iter().flatten().collect();
            self.xform_value = cw;
            self.set_selection_unique(now);
            return;
        }
        let q = glam::DQuat::from_axis_angle(axis, deg.to_radians());
        let mut now = Vec::new();
        for (i, o) in self.move_from.iter().enumerate() {
            let Sel::Object(_, id) = o.sel else { continue };
            let p = pivot + q * (self.move_world_from[i] - pivot);
            let rot = crate::gizmo::object_rot(q * crate::gizmo::object_quat(self.move_rot_from[i]));
            if let Some(s) = put_object_3d(doc, &mut self.history, id, p, rot, &self.known_helpers) {
                now.push(s);
            }
        }
        self.xform_value = deg;
        self.set_selection_unique(now);
    }

    fn gizmo_scale(&mut self, gz: &crate::gizmo::Gizmo, s: DVec3) {
        let Some(doc) = self.doc.as_mut() else { return };
        let mut now = Vec::new();
        let mut preview = Vec::new();
        for (i, o) in self.move_from.iter().enumerate() {
            let Sel::Object(_, id) = o.sel else { continue };
            // where it stands spreads from the middle along the handles' axes
            let local = gz.axes.transpose() * (self.move_world_from[i] - gz.pivot);
            let p = gz.pivot + gz.axes * (local * s);
            if let Some(sel) = put_object_3d(doc, &mut self.history, id, p, self.move_rot_from[i], &self.known_helpers) {
                now.push(sel);
                // and its own size, along its own axes
                let own = glam::DMat3::from_quat(crate::gizmo::object_quat(self.move_rot_from[i]));
                let world_scale = gz.axes * glam::DMat3::from_diagonal(s) * gz.axes.transpose();
                let f = DVec3::new((world_scale * own.col(0)).length(), (world_scale * own.col(1)).length(), (world_scale * own.col(2)).length());
                preview.push((sel, f));
            }
        }
        self.xform_value = if (s.x - s.y).abs() < 1e-9 && (s.y - s.z).abs() < 1e-9 { s.x } else { s.max_element().max(s.min_element()) };
        self.scale_preview = preview;
        self.set_selection_unique(now);
    }

    /// A handle let go: the roads the selection holds follow it, the ground under roads is
    /// made again, and scaled objects are handed to the app for their files.
    fn finish_gizmo(&mut self, assets: &mut Assets, grab: crate::gizmo::Grab) {
        let sels = self.selection();
        if let Some(doc) = self.doc.as_mut() {
            selection::unlink_outside(doc, &mut self.history, &sels);
        }
        let arms = std::mem::take(&mut self.move_arms);
        match grab.gizmo.mode {
            crate::gizmo::Mode::Move => self.carry(&arms, DVec2::ZERO, 0.0, self.move_delta, 0.0),
            crate::gizmo::Mode::Rotate if matches!(grab.part, crate::gizmo::Part::Ring(2)) => self.carry(&arms, grab.gizmo.pivot.truncate(), self.xform_value, DVec2::ZERO, 0.0),
            _ => {}
        }
        self.ground_to_selection();
        self.rebuild_pending(assets);
        self.scale_requests = std::mem::take(&mut self.scale_preview).into_iter().filter(|(_, f)| (*f - DVec3::ONE).abs().max_element() > 1e-4).collect();
    }

    /// Give the objects a scale dragged out to scaled copies of their types (the step the drag
    /// opened is closed here).
    pub fn apply_scales(&mut self, roots: &crate::install::Roots) {
        if self.scale_requests.is_empty() {
            return;
        }
        let reqs = std::mem::take(&mut self.scale_requests);
        let mut failed = None;
        for (sel, f) in reqs {
            let Sel::Object(_, id) = sel else { continue };
            let Some(doc) = self.doc.as_mut() else { break };
            let Some((k, o)) = selection::object_by_id(doc, id) else { continue };
            // (openMapper's own objects take the size into their meshes, a copy of their own)
            let made = if crate::editable::is_editable(roots, &o.file) { crate::editable::scaled_copy(roots, &o.file, f) } else { crate::scaled::variant(roots, &o.file, f) };
            match made {
                Ok(rel) => {
                    self.history.touch_tile(doc, k);
                    // (the copy has the same height and helpers as what it was made from)
                    if let Some(h) = self.known_helpers.get(&o.file.to_lowercase()).cloned() {
                        self.known_helpers.insert(rel.to_lowercase(), h);
                    }
                    if let Some(ob) = doc.object_mut(k, id) {
                        ob.file = rel;
                    }
                    if let Some(t) = doc.tiles.get_mut(&k) {
                        t.touch_content();
                    }
                }
                Err(e) => failed = Some(e.to_string()),
            }
        }
        self.history.commit();
        if let Some(e) = failed {
            self.error(format!("{}: {e}", tr("Could not scale", "Не удалось масштабировать")));
        }
    }

    /// The Move / Rotate / Scale handles drawn on the selection.
    fn gizmo_extras(&self, x: &mut FrameExtras) {
        let (Some(gz), Some(view)) = (self.gizmo(), self.gizmo_view.as_ref()) else { return };
        let (gz, active) = match self.drag {
            // (while dragging, the handles stay where they were taken)
            Drag::Gizmo { grab, started: true } => (crate::gizmo::Gizmo { pivot: grab.gizmo.pivot + self.drag_offset(&grab), ..grab.gizmo }, Some(grab.part)),
            Drag::Gizmo { grab, .. } => (gz, Some(grab.part)),
            Drag::MeshGizmo { grab, started: true } => (crate::gizmo::Gizmo { pivot: grab.gizmo.pivot, ..gz }, Some(grab.part)),
            Drag::MeshGizmo { grab, .. } => (gz, Some(grab.part)),
            _ => (gz, None),
        };
        let hot = if active.is_none() { gz.hit(view) } else { None };
        gz.draw(view, hot, active, &mut x.overlay);
    }

    /// How far the handles have gone with a move being dragged.
    fn drag_offset(&self, grab: &crate::gizmo::Grab) -> DVec3 {
        match (grab.gizmo.mode, &self.gizmo_view) {
            (crate::gizmo::Mode::Move, Some(view)) => match grab.change(view, None) {
                crate::gizmo::Change::Move(d) => d,
                _ => DVec3::ZERO,
            },
            _ => DVec3::ZERO,
        }
    }

    /// The left button down with the Select tool.
    fn select_press(&mut self, shift: bool) {
        // (whatever the properties had open is done: the view's edit is a step of its own)
        if self.panel_step {
            self.panel_step = false;
            self.history.commit();
        }
        if let (Some(gz), Some(view)) = (self.gizmo(), self.gizmo_view.clone()) {
            if let Some(part) = gz.hit(&view) {
                if self.mesh.as_ref().map(|m| m.editing).unwrap_or(false) {
                    self.drag = Drag::MeshGizmo { grab: crate::gizmo::Grab::new(gz, part, &view), started: false };
                } else {
                    self.start_gizmo(gz, part, &view);
                }
                return;
            }
        }
        if let (Some(m), Some(view)) = (self.mesh.as_mut().filter(|m| m.editing), self.gizmo_view.clone()) {
            // (a press in the edit mode: an operation going on is done, or vertices, edges or
            // faces are picked; a second click soon picks the loop)
            if m.modal_active() {
                m.confirm();
                return;
            }
            let hit = m.pick(&view);
            let double = hit.is_some() && self.last_mesh_click.map(|(h, t)| Some(h) == hit && t.elapsed().as_millis() < 450).unwrap_or(false);
            m.click(hit, shift, double);
            self.last_mesh_click = if double { None } else { hit.map(|h| (h, Instant::now())) };
            return;
        }
        if let (Some(h), Some((k, id))) = (self.hover_handle, self.hover_handle_of) {
            // (on an AI path the grip pressed is the point picked: Del takes it out)
            self.path_point = self.editing_paths().then_some(((k, id), h));
            self.drag = Drag::Reshape(k, id, h);
            self.reshape = None;
            return;
        }
        let Some(mut hit) = self.hover else {
            if !shift {
                self.select(None);
            }
            return;
        };
        // (the aim meets more than one thing: the next plain click takes the one behind the
        // selection, then the next, and then the first again. Either can be picked however
        // close together they are.)
        let behind = self.hover_stack.len() > 1 && !shift && !self.ctrl_held;
        if behind {
            if let Some(i) = self.hover_stack.iter().position(|s| self.is_selected(*s)) {
                hit = self.hover_stack[(i + 1) % self.hover_stack.len()];
            }
        }
        if shift {
            self.toggle_selected(hit);
            return;
        }
        // Ctrl + click on the AI path being edited: a new point there, to drag
        if let (true, true, Sel::Spline(k, id), Some(c)) = (self.editing_paths(), self.ctrl_held, hit, self.cursor) {
            self.split_path_at(k, id, c.truncate());
            return;
        }
        // a double click on a road: the whole road, all its pieces up to where it branches or ends
        let double = self.last_click.map(|(s, t)| s == hit && t.elapsed().as_millis() < 450).unwrap_or(false);
        self.last_click = Some((hit, Instant::now()));
        if let (true, Sel::Spline(k, id)) = (double && !behind, hit) {
            self.last_click = None;
            // (an AI path: a double click puts a point in it, to drag; a road: the whole road)
            if let (true, Some(c)) = (self.editing_paths(), self.cursor) {
                self.split_path_at(k, id, c.truncate());
            } else {
                self.select_chain(k, id);
            }
            return;
        }
        let was_selected = self.is_selected(hit);
        if !self.is_selected(hit) {
            // (a group's thing brings the whole group; Ctrl + click takes it alone)
            let v = if self.ctrl_held { vec![hit] } else { self.with_groups(vec![hit]) };
            self.set_selection(v);
        }
        // an AI path is picked as a whole, each point of it a grip of its own
        if let (true, false, Sel::Spline(k, id)) = (self.editing_paths(), was_selected, hit) {
            self.select_path_pieces(k, id);
        }
        // a press on the selection may become a move of all of it (not in OMSI 2's and
        // Blender's key sets: there the move is G, and a click only picks)
        if let (true, Some(c), Some(doc)) = (self.press_drags, self.cursor, self.doc.as_ref()) {
            let mut sels = self.selection();
            // (the one grabbed leads: the grid holds its place)
            if let Some(i) = sels.iter().position(|s| *s == hit) {
                sels.swap(0, i);
            }
            self.move_from = sels.iter().filter_map(|s| selection::origin_of(doc, *s)).collect();
            self.drag = Drag::Move { grab: c.truncate(), started: false };
        }
    }

    /// The spline and every one linked on from it either way: the road it is a piece of.
    /// An AI path's pieces round `id`: up to 8 each way along it (a long route through a whole
    /// town is not all picked at once, each piece with grips of its own).
    pub fn select_path_pieces(&mut self, k: TileKey, id: i64) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut v = vec![Sel::Spline(k, id)];
        let Some((_, first)) = doc.find_spline(id) else { return };
        for dir in [false, true] {
            let mut cur = first.clone();
            for _ in 0..8 {
                let n = if dir { cur.next_id } else { cur.prev_id };
                let Some((nk, next)) = (n != 0).then(|| doc.find_spline(n)).flatten() else { break };
                if v.contains(&Sel::Spline(nk, n)) {
                    break;
                }
                v.push(Sel::Spline(nk, n));
                cur = next.clone();
            }
        }
        self.set_selection(v);
    }

    pub fn select_chain(&mut self, k: TileKey, id: i64) {
        let Some(doc) = self.doc.as_ref() else { return };
        // (every spline's tile and links read once: each link looked up across the whole map
        // made a double click on a long road of a city take seconds)
        let mut links: std::collections::HashMap<i64, (TileKey, i64, i64)> = std::collections::HashMap::new();
        for (tk, t) in &doc.tiles {
            for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                links.entry(s.id).or_insert((*tk, s.prev_id, s.next_id));
            }
        }
        let mut v = vec![Sel::Spline(k, id)];
        let mut seen = std::collections::HashSet::from([id]);
        let mut todo = vec![id];
        while let Some(cur) = todo.pop() {
            let Some(&(_, prev, next)) = links.get(&cur) else { continue };
            for n in [prev, next] {
                if n != 0 && seen.len() < 5000 && seen.insert(n) {
                    if let Some(&(nk, _, _)) = links.get(&n) {
                        v.push(Sel::Spline(nk, n));
                        todo.push(n);
                    }
                }
            }
        }
        self.set_selection(v);
    }

    /// A point put into an AI path where it is nearest to `p`: the spline is cut there, so
    /// the joint becomes a grip that drags both pieces.
    fn split_path_at(&mut self, k: TileKey, id: i64, p: DVec2) {
        let Some(doc) = self.doc.as_ref() else { return };
        let Some(s) = doc.spline(k, id) else { return };
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        let n = (s.length / 0.5).ceil().max(2.0) as usize;
        let at = (0..=n).map(|i| s.length * i as f64 / n as f64).min_by(|a, b| (c.point_at(*a).truncate() - p).length().total_cmp(&(c.point_at(*b).truncate() - p).length())).unwrap_or(s.length * 0.5);
        // (a point right at an end would leave a piece too short to grab)
        if at < 1.0 || at > s.length - 1.0 {
            self.toast(tr("Too near the end: drag the end's dot instead", "Слишком близко к концу: тяните точку конца"));
            return;
        }
        let next = doc.find_spline(s.next_id).map(|(nk, _)| nk);
        self.history.begin(tr("Add a point to the path", "Точка в пути"));
        let doc = self.doc.as_ref().unwrap();
        self.history.touch_global(doc);
        self.history.touch_tile(doc, k);
        // (the path after it is linked to the new piece instead)
        if let Some(nk) = next {
            self.history.touch_tile(doc, nk);
        }
        self.doc.as_mut().unwrap().split_spline(k, id, at);
        self.history.commit();
        self.select_path_pieces(k, id);
        self.toast(tr("Point added: drag the dot where the pieces meet", "Точка добавлена: тяните кружок на стыке"));
    }

    /// "Connect to" is waiting for the second point.
    pub fn path_connect_on(&self) -> bool {
        self.path_connect.is_some()
    }

    /// Esc: only the connect is called off.
    pub fn take_path_connect(&mut self) -> bool {
        self.path_connect.take().is_some()
    }

    /// The picked path point is one end. The next click on another end joins the two paths
    /// (a gap between them gets a piece of the same type). Clicking the button again calls it off.
    pub fn arm_path_connect(&mut self) {
        if self.path_connect.take().is_some() {
            return;
        }
        let Some((sp, h)) = self.path_point else {
            self.toast(tr("Pick an end point of a path first", "Сначала выберите конечную точку пути"));
            return;
        };
        if h == Handle::Mid || !self.path_end_free(sp, h) {
            self.toast(if h == Handle::Mid {
                tr("Pick an end point of a path first", "Сначала выберите конечную точку пути")
            } else {
                tr("That point is already joined", "Эта точка уже соединена")
            });
            return;
        }
        self.path_connect = Some((sp, h));
    }

    /// Where a path's end is, and the heading of travel there (degrees, the way the piece runs).
    fn path_end_at(&self, sp: (TileKey, i64), h: Handle) -> Option<(DVec3, f64)> {
        let doc = self.doc.as_ref()?;
        let s = doc.spline(sp.0, sp.1)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(sp.0));
        Some(match h {
            Handle::Start => (c.point_at(0.0), c.heading_at(0.0)),
            Handle::End => (c.end_point(), c.heading_at(s.length)),
            Handle::Mid => return None,
        })
    }

    fn path_end_free(&self, sp: (TileKey, i64), h: Handle) -> bool {
        let Some(s) = self.doc.as_ref().and_then(|d| d.spline(sp.0, sp.1)) else { return false };
        match h {
            Handle::Start => s.prev_id == 0,
            Handle::End => s.next_id == 0,
            Handle::Mid => false,
        }
    }

    /// Join two free ends of AI paths so one runs on into the other. A gap gets a piece of the
    /// first path's type. An end that faces the wrong way is turned round first, the whole
    /// path it belongs to with it, so traffic keeps one direction.
    fn connect_path_points(&mut self, a: ((TileKey, i64), Handle), b: ((TileKey, i64), Handle)) {
        if a.1 == Handle::Mid || b.1 == Handle::Mid {
            self.toast(tr("Click an end point of a path", "Щёлкните конечную точку пути"));
            return;
        }
        if a.0 == b.0 && a.1 == b.1 {
            self.toast(tr("Click the other point", "Щёлкните другую точку"));
            return;
        }
        if !self.path_end_free(a.0, a.1) || !self.path_end_free(b.0, b.1) {
            self.toast(tr("That point is already joined", "Эта точка уже соединена"));
            return;
        }
        let Some((pa, ha)) = self.path_end_at(a.0, a.1) else { return };
        let Some((pb, hb)) = self.path_end_at(b.0, b.1) else { return };
        let (chain_a, same, chain_b) = {
            let Some(doc) = self.doc.as_ref() else { return };
            let chain_a = path_chain(doc, a.0.1);
            let same = chain_a.iter().any(|p| p.1 == b.0.1);
            let chain_b = if !same && b.1 == Handle::End { path_chain(doc, b.0.1) } else { Vec::new() };
            (chain_a, same, chain_b)
        };
        // (the piece the new stretch leaves, and the one it arrives at)
        let (from, to, from_pos, to_pos, leave, arrive, turn) = if same {
            let (hk, hid) = chain_a[0];
            let (tk, tid) = *chain_a.last().unwrap();
            let (Some((fp, fl)), Some((tp, ta))) = (self.path_end_at((tk, tid), Handle::End), self.path_end_at((hk, hid), Handle::Start)) else { return };
            ((tk, tid), (hk, hid), fp, tp, fl, ta, Vec::new())
        } else {
            let leave = if a.1 == Handle::End { ha } else { roads::norm_deg(ha + 180.0) };
            let arrive = if b.1 == Handle::Start { hb } else { roads::norm_deg(hb + 180.0) };
            let mut turn = Vec::new();
            if a.1 == Handle::Start {
                turn.extend(chain_a);
            }
            if b.1 == Handle::End {
                turn.extend(chain_b);
            }
            (a.0, b.0, pa, pb, leave, arrive, turn)
        };
        let Some(doc) = self.doc.as_ref() else { return };
        let file = doc.spline(from.0, from.1).map(|s| s.file.clone()).unwrap_or_default();
        let mirror = doc.spline(from.0, from.1).map(|s| s.mirror).unwrap_or(false);
        let gap = (from_pos.truncate() - to_pos.truncate()).length();
        let segs = if gap <= 1.5 {
            Vec::new()
        } else {
            match reshape::fit(reshape::End { pos: from_pos.truncate(), heading: Some(leave) }, reshape::End { pos: to_pos.truncate(), heading: Some(arrive) })
                .or_else(|| reshape::fit(reshape::End { pos: from_pos.truncate(), heading: None }, reshape::End { pos: to_pos.truncate(), heading: None }))
            {
                Some(s) => s,
                None => {
                    self.error(tr("That bend is too sharp", "Слишком крутой поворот"));
                    return;
                }
            }
        };
        for p in &segs {
            if !doc.tiles.contains_key(&tile_of(p.start)) {
                self.toast(tr("There is no tile there", "Там нет клетки"));
                return;
            }
        }
        if turn.iter().any(|(k, id)| chain_has_rows(doc, &[(*k, *id)])) {
            self.error(tr("Remove the rows of objects along it first (they are measured from its start)", "Сначала уберите ряды объектов вдоль неё (они отмеряются от её начала)"));
            return;
        }
        self.history.begin(tr("Connect the path", "Соединить путь"));
        let doc = self.doc.as_ref().unwrap();
        self.history.touch_global(doc);
        let mut tiles: Vec<TileKey> = turn.iter().map(|p| p.0).chain([from.0, to.0]).chain(segs.iter().map(|p| tile_of(p.start))).collect();
        tiles.sort();
        tiles.dedup();
        for k in &tiles {
            self.history.touch_tile(doc, *k);
        }
        let doc = self.doc.as_mut().unwrap();
        if !turn.is_empty() {
            reverse_path(doc, &turn);
        }
        let ids: Vec<i64> = segs.iter().map(|_| doc.new_id()).collect();
        if !segs.is_empty() {
            let profile = even_profile(&segs, from_pos.z, to_pos.z);
            for (i, p) in segs.iter().enumerate() {
                let k = tile_of(p.start);
                let mut sp = piece_spline(&file, p, &profile, i, tile_origin(k));
                sp.id = ids[i];
                sp.prev_id = if i == 0 { from.1 } else { ids[i - 1] };
                sp.next_id = if i + 1 == ids.len() { to.1 } else { ids[i + 1] };
                sp.mirror = mirror;
                let t = doc.tiles.get_mut(&k).unwrap();
                t.tile.splines.push(sp);
                t.touch_content();
            }
        }
        let (next, prev) = if ids.is_empty() { (to.1, from.1) } else { (ids[0], *ids.last().unwrap()) };
        if from.1 == to.1 {
            set_path_link(doc, from.0, from.1, Some(next), Some(prev));
        } else {
            set_path_link(doc, from.0, from.1, Some(next), None);
            set_path_link(doc, to.0, to.1, None, Some(prev));
        }
        self.history.commit();
        self.path_point = None;
        self.select_path_pieces(from.0, from.1);
        self.toast(tr("Path connected", "Путь соединён"));
    }

    /// The button let go after dragging a grip: the new shape goes in.
    fn finish_reshape(&mut self, k: TileKey, id: i64) {
        match self.reshape.take() {
            Some(Ok(plan)) => {
                self.history.begin(tr("Reshape road", "Изменение формы дороги"));
                self.apply_plan(&plan);
                if let Some((jid, centre, r)) = self.reshape_plate.take() {
                    let doc = self.doc.as_mut().unwrap();
                    if let Some(end) = selection::free_end_at(doc, centre.truncate()) {
                        if let Some(arm) = doc.trim(end.0, end.1, end.2, r) {
                            self.pending_arms.entry(jid).or_default().push(crate::junction::Arm { key: arm.0, id: arm.1, at_end: arm.2 });
                            self.pending_rebuild.push(jid);
                        }
                    }
                }
                self.finish_step();
                if self.editing_paths() {
                    self.select_path_pieces(k, id);
                } else {
                    self.select(Some(Sel::Spline(k, id)));
                }
            }
            Some(Err(e)) => self.error(e),
            None => {}
        }
    }

    /// The box dragged on the screen is let go: what is inside it is selected (added to the
    /// selection with `add`). `view`: the 3D view's corner and size in window points.
    pub fn finish_box(&mut self, assets: &mut Assets, cam: &crate::camera::Camera, view: (f32, f32, f32, f32), add: bool) {
        let Some([a, b]) = self.select_box.take() else { return };
        if let (Some(m), Some(gv)) = (self.mesh.as_mut().filter(|m| m.editing), self.gizmo_view.as_ref()) {
            let (vx, vy, _, _) = view;
            if (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0 {
                if !add {
                    m.click(None, false, false);
                }
                return;
            }
            m.box_select(gv, DVec2::new((a.0 - vx) as f64, (a.1 - vy) as f64), DVec2::new((b.0 - vx) as f64, (b.1 - vy) as f64), add);
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        if (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0 {
            return;
        }
        let (vx, vy, w, h) = view;
        let extras = FrameExtras { show_technical: self.show_technical || self.tool == Tool::Logic, hide: self.hide, ..Default::default() };
        let found = selection::in_box(doc, cam, (a.0 - vx, a.1 - vy), (b.0 - vx, b.1 - vy), w, h, |f| assets.object(f).map(|m| m.technical && !extras.show_technical || crate::render::hidden_layer(&m, &extras)).unwrap_or(false), !self.hide[2]);
        let mut v = if add { self.selection() } else { Vec::new() };
        for s in found {
            if !v.contains(&s) {
                v.push(s);
            }
        }
        let v = self.with_groups(v);
        let n = v.len();
        self.set_selection(v);
        if n > 0 {
            self.toast(format!("{} {n}", tr("Selected:", "Выбрано:")));
        }
    }

    /// Everything on the map (Ctrl+A).
    pub fn select_all(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return };
        let v: Vec<Sel> = doc
            .tiles
            .iter()
            .flat_map(|(k, t)| {
                t.tile
                    .objects
                    .iter()
                    .map(move |o| Sel::Object(*k, o.id))
                    .chain(t.tile.spline_attachments.iter().map(move |a| Sel::Attached(*k, a.id)))
                    .chain(t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| Sel::Spline(*k, s.id)))
            })
            .collect();
        self.set_selection(v);
    }

}

/// A shaded ball (the light from above and a little aside), for the grips.
fn ball(out: &mut Vec<OverlayPoint>, c: DVec3, r: f64, color: [f32; 4]) {
    let (rows, cols) = (8, 14);
    let light = DVec3::new(0.35, -0.45, 0.82).normalize();
    let at = |i: usize, j: usize| {
        let (lat, lon) = (std::f64::consts::PI * i as f64 / rows as f64, std::f64::consts::TAU * j as f64 / cols as f64);
        let n = DVec3::new(lat.sin() * lon.cos(), lat.sin() * lon.sin(), lat.cos());
        let k = (0.5 + 0.5 * n.dot(light).max(0.0)) as f32;
        OverlayPoint { pos: c + n * r, color: [color[0] * k, color[1] * k, color[2] * k, 1.0] }
    };
    for i in 0..rows {
        for j in 0..cols {
            let (a, b, c2, d) = (at(i, j), at(i, j + 1), at(i + 1, j), at(i + 1, j + 1));
            out.extend([a, b, c2, b, d, c2]);
        }
    }
}

/// Join two road ends that were cut back for a junction that turned out to have only these
/// two (the others too short to keep): a smooth piece of the first one's road between them.
/// A new junction's options from its roads' styles: lights if any road asks for them, a
/// zebra on every arm if any road does.
/// A spline end as recorded when it was laid: the same if its spline is still there, else the
/// free end lying where it was (its spline was cut back at its other end and made anew).
fn relocate_end(doc: &Document, e: (TileKey, i64, bool), at: Option<(DVec2, f64)>) -> Option<(TileKey, i64, bool)> {
    if doc.spline(e.0, e.1).is_some() {
        return Some(e);
    }
    // (several roads end at one node: the one running the same way there)
    let (at, heading) = at?;
    let same = |h: f64| (roads::norm_deg(h - heading + 180.0) - 180.0).abs() < 3.0;
    for (k, t) in &doc.tiles {
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(*k));
            // (an end is found as the same kind of end: a start stays a start)
            if !e.2 && s.prev_id == 0 && (c.point_at(0.0).truncate() - at).length() < 0.05 && same(c.heading_at(0.0)) {
                return Some((*k, s.id, false));
            }
            if e.2 && s.next_id == 0 && (c.end_point().truncate() - at).length() < 0.05 && same(c.heading_at(s.length)) {
                return Some((*k, s.id, true));
            }
        }
    }
    None
}

/// What a plate made from given road ends is asked to have over the road styles' defaults.
#[derive(Debug, Clone, Default)]
pub struct PlateAsk {
    /// Traffic lights.
    pub lights: Option<bool>,
    /// Zebra crossings on these arms (indices into the ends as given).
    pub crossings: Option<Vec<usize>>,
    /// How far every road is cut back (m; 0: the roads already end where the plate begins).
    pub back: Option<f64>,
    /// How far each road is cut back, one by one in the order of the ends (over `back`).
    pub backs: Option<Vec<f64>>,
}

fn style_options(doc: &Document, styles: &crate::road_maker::Styles, arms: &[crate::junction::Arm], centre: DVec3) -> crate::junction::Options {
    let st: Vec<crate::road_maker::JunctionStyle> = arms.iter().filter_map(|a| doc.spline(a.key, a.id)).map(|s| styles.get(&s.file)).collect();
    let mut o = crate::junction::Options { lights: st.iter().any(|s| s.lights), ..Default::default() };
    if st.iter().any(|s| s.crossings) {
        o.crossings = arm_ends_world(doc, arms).iter().map(|e| roads::heading_of(e.truncate() - centre.truncate())).collect();
    }
    o
}

/// A bus pocket's taper: metres cut back each side per metre the width changes (1:6 over both).
const POCKET_TAPER: f64 = 3.0;

/// How much wider (half width, m) the road of one arm is than the other's, if the roads
/// differ enough to need a taper between them.
fn width_step(doc: &Document, assets: &mut Assets, a: &crate::junction::Arm, b: &crate::junction::Arm) -> Option<f64> {
    // (the drawn extent either side of the road's middle, as the map sees it: a mirrored
    // spline is turned round)
    let extent = |assets: &mut Assets, arm: &crate::junction::Arm| -> Option<(f64, f64)> {
        let s = doc.spline(arm.key, arm.id)?;
        let m = assets.spline(&s.file)?;
        if !(m.joinable() && !m.is_track()) {
            return None;
        }
        let (lo, hi) = crate::pocket::extent(&m).unwrap_or((-m.half_width, m.half_width));
        let (lo, hi) = (lo as f64, hi as f64);
        Some(if s.mirror { (-hi, -lo) } else { (lo, hi) })
    };
    let (ea, eb) = (extent(assets, a)?, extent(assets, b)?);
    let step = (ea.0 - eb.0).abs().max((ea.1 - eb.1).abs());
    (step >= 0.25).then_some(step)
}

/// How far each of two roads of different width is cut back for the plate that tapers from
/// one to the other (a taper of 1:10 on each side).
fn taper_back(step: f64) -> f64 {
    taper_back_by(step, 5.0)
}

fn taper_back_by(step: f64, ratio: f64) -> f64 {
    (step * ratio).clamp(6.0, 30.0)
}

/// How far the road runs from its end `at_end` of spline `id` along its chain, up to a limit
/// far past any taper (m).
pub(crate) fn reach_along(doc: &Document, k: TileKey, id: i64, at_end: bool) -> f64 {
    let (mut cur, mut total) = ((k, id, at_end), 0.0);
    for _ in 0..8 {
        let Some(s) = doc.spline(cur.0, cur.1) else { break };
        total += s.length;
        if total > 60.0 {
            break;
        }
        // (on from the other end of this piece)
        let next = if cur.2 { s.prev_id } else { s.next_id };
        match doc.find_spline(next) {
            Some((nk, n)) => cur = (nk, n.id, n.next_id == cur.1),
            None => break,
        }
    }
    total
}

/// The far end of the chain of splines running on from one end of a spline (`x`: tile, id,
/// that end is its end): how far it runs and where it stops.
fn chain_far_end(doc: &Document, x: (TileKey, i64, bool)) -> Option<(f64, DVec2)> {
    let (mut cur, mut total) = (x, 0.0);
    for _ in 0..16 {
        let s = doc.spline(cur.0, cur.1)?;
        total += s.length;
        let next = if cur.2 { s.prev_id } else { s.next_id };
        match doc.find_spline(next) {
            Some((nk, n)) => cur = (nk, n.id, n.next_id == cur.1),
            None => {
                let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(cur.0));
                return Some((total, if cur.2 { c.point_at(0.0) } else { c.end_point() }.truncate()));
            }
        }
    }
    None
}

/// The shortest piece of road left between two junctions (m): nearer, they are made one. A
/// few metres of road between two plates looked like a junction cut off between two others.
const SHORTEST_BETWEEN_JUNCTIONS: f64 = 10.0;

/// One of openMapper's junctions that the road running on from `x` ends at, when that road
/// would be cut back (`back`) to less than [`SHORTEST_BETWEEN_JUNCTIONS`]: a junction made just
/// beside one made before. Cut back to nothing, the road between them was taken away, and both
/// were left with two arms and made into bends (#152); to a few metres, a sliver of road stood
/// between the two plates.
fn plate_beside(doc: &Document, assets: &mut Assets, content: &Path, x: (TileKey, i64, bool), back: f64) -> Option<(TileKey, i64)> {
    let (len, far) = chain_far_end(doc, x)?;
    if len >= back + SHORTEST_BETWEEN_JUNCTIONS {
        return None;
    }
    for (k, t) in &doc.tiles {
        for o in t.tile.objects.iter().filter(|o| is_own_junction(&o.file)) {
            if (tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1]) - far).length() > 150.0 {
                continue;
            }
            let Some((abs, helpers)) = plate_helpers(content, assets, &o.file) else { continue };
            if selection::helper_points(doc, *k, o.id, abs, &helpers).iter().any(|(p, _)| (p.truncate() - far).length() < 1.5) {
                return Some((*k, o.id));
            }
        }
    }
    None
}

/// Make ready a junction to take in roads meeting just beside it at `at`: its middle moved
/// halfway there, so the old arms and the new lie round it alike. Gives back the arms it
/// holds now (it is found again by them when it is made anew; its helpers move with it).
fn fold_into_plate(doc: &mut Document, assets: &mut Assets, content: &Path, k: TileKey, id: i64, at: DVec3) -> Vec<crate::junction::Arm> {
    let Some(file) = doc.object(k, id).map(|o| o.file.clone()) else { return Vec::new() };
    let Some((abs, helpers)) = plate_helpers(content, assets, &file) else { return Vec::new() };
    let pts = selection::helper_points(doc, k, id, abs, &helpers);
    let mut held: Vec<crate::junction::Arm> = Vec::new();
    for a in selection::arms_of(doc, &pts) {
        if let Some((ak, sid, at_end)) = selection::free_end_at(doc, a.pos.truncate()) {
            if !held.iter().any(|x| x.id == sid && x.at_end == at_end) {
                held.push(crate::junction::Arm { key: ak, id: sid, at_end });
            }
        }
    }
    let org = tile_origin(k);
    if let Some(t) = doc.tiles.get_mut(&k) {
        if let Some(o) = t.tile.objects.iter_mut().find(|o| o.id == id) {
            let mid = (org + DVec2::new(o.pos[0], o.pos[1]) + at.truncate()) * 0.5;
            o.pos[0] = mid.x - org.x;
            o.pos[1] = mid.y - org.y;
        }
        t.touch_content();
    }
    held
}

/// Join the two arms left of a junction: roads of different width get a plate that tapers
/// from the one to the other (as a junction of two roads), else a bend of the first's type.
/// Gives back whether the plate was laid (false: the ends are only joined by a bend).
fn join_two(doc: &mut Document, assets: &mut Assets, adapt: bool, follow: bool, content: &Path, asphalt: Option<&Path>, a: &crate::junction::Arm, b: &crate::junction::Arm) -> bool {
    if adapt && width_step(doc, assets, a, b).is_some() {
        let ends = arm_ends_world(doc, &[*a, *b]);
        if ends.len() == 2 {
            let centre = (ends[0] + ends[1]) * 0.5;
            match crate::junction::make_with(doc, assets, content, asphalt, centre, &[*a, *b], &crate::junction::Options::default()) {
                Ok(_) => {
                    if follow {
                        let reach = crate::junction::reach(doc, assets, centre, &[*a, *b]).max(4.0);
                        conform_disc(doc, centre, reach, &ends);
                    }
                    return true;
                }
                Err(e) => log::warn!("road adapter: {e}"),
            }
        }
    }
    join_arms(doc, a, b);
    false
}

fn join_arms(doc: &mut Document, a: &crate::junction::Arm, b: &crate::junction::Arm) {
    let end = |arm: &crate::junction::Arm| -> Option<(DVec3, f64, String, f64)> {
        let s = doc.spline(arm.key, arm.id)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(arm.key));
        let at = if arm.at_end { s.length } else { 0.0 };
        // heading towards the gap, and the gradient going that way
        let h = if arm.at_end { c.heading_at(at) } else { c.heading_at(at) + 180.0 };
        let g = c.slope_at(at) * 100.0 * if arm.at_end { 1.0 } else { -1.0 };
        Some((c.point_at(at), roads::norm_deg(h), s.file.clone(), g))
    };
    let (Some((pa, ha, file, ga)), Some((pb, hb, _, gb))) = (end(a), end(b)) else { return };
    let Some(segs) = roads::biarc(pa.truncate(), ha, pb.truncate(), roads::norm_deg(hb + 180.0)).or_else(|| roads::straight(pa.truncate(), pb.truncate()).map(|s| vec![s])) else { return };
    let total: f64 = segs.iter().map(|s| s.length).sum::<f64>().max(0.01);
    let mut ids = Vec::new();
    let mut acc = 0.0;
    for sg in &segs {
        let z0 = pa.z + (pb.z - pa.z) * acc / total;
        acc += sg.length;
        let z1 = pa.z + (pb.z - pa.z) * acc / total;
        let k = tile_of(sg.start);
        if !doc.tiles.contains_key(&k) {
            return;
        }
        let id = doc.new_id();
        let org = tile_origin(k);
        let t0 = if ids.is_empty() { ga } else { (z1 - z0) / sg.length.max(0.01) * 100.0 };
        let t1 = if acc >= total - 1e-6 { -gb } else { (z1 - z0) / sg.length.max(0.01) * 100.0 };
        let sp = MapSpline {
            file: file.clone(),
            id,
            pos: [sg.start.x - org.x, sg.start.y - org.y, z0],
            heading: sg.heading,
            length: sg.length,
            radius: sg.radius,
            grad_start: t0,
            grad_end: t1,
            delta_h: Some(z1 - z0),
            is_h: true,
            ..Default::default()
        };
        let t = doc.tiles.get_mut(&k).unwrap();
        t.tile.splines.push(sp);
        t.touch_content();
        ids.push((k, id));
    }
    // link the chain: a's end -> new pieces -> b's end
    let set = |doc: &mut Document, k: TileKey, id: i64, at_end: bool, other: i64| {
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id) {
                if at_end { s.next_id = other } else { s.prev_id = other }
            }
            t.touch_content();
        }
    };
    for (i, (k, id)) in ids.iter().enumerate() {
        let prev = if i == 0 { a.id } else { ids[i - 1].1 };
        let next = if i + 1 == ids.len() { b.id } else { ids[i + 1].1 };
        set(doc, *k, *id, false, prev);
        set(doc, *k, *id, true, next);
    }
    set(doc, a.key, a.id, a.at_end, ids[0].1);
    set(doc, b.key, b.id, b.at_end, ids[ids.len() - 1].1);
}

/// Keep the entry points' records in step with their objects.
/// The angles that tilt an object facing `heading` at `at` to the ground under it: its
/// forward and right axes, as the view turns them, climbing as the ground climbs along them
/// (sampled 2 m either side; the signs found by trying, so they follow OMSI's convention).
pub fn lean_rotation(heading: f64, ground: &dyn Fn(DVec2) -> f64, at: DVec2) -> [f64; 3] {
    let axes = |rot: [f64; 3]| {
        let m = object_matrix(DVec3::ZERO, rot);
        (m.transform_vector3(glam::Vec3::Y).as_dvec3(), m.transform_vector3(glam::Vec3::X).as_dvec3())
    };
    let (f0, r0) = axes([heading, 0.0, 0.0]);
    let grade = |d: DVec3| {
        let d = d.truncate().normalize_or_zero();
        (ground(at + d * 2.0) - ground(at - d * 2.0)) / 4.0
    };
    let (gf, gr) = (grade(f0), grade(r0));
    let (a, b) = (gf.atan().to_degrees(), gr.atan().to_degrees());
    let rise = |v: DVec3| v.z / v.truncate().length().max(1e-9);
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .into_iter()
        .map(|(s1, s2)| [heading, s1 * a, s2 * b])
        .min_by(|x, y| {
            let err = |rot: [f64; 3]| {
                let (f, r) = axes(rot);
                (rise(f) - gf).abs() + (rise(r) - gr).abs()
            };
            err(*x).total_cmp(&err(*y))
        })
        .unwrap()
}

pub fn sync_entry_points(doc: &mut Document) {
    // (nothing names an entry point: the walk of the whole map is not worth making, and a move
    // of a big selection makes it every frame)
    if doc.global.entry_points.is_empty() {
        doc.global_dirty = true;
        return;
    }
    // (each IDCode's place and tile read once: a map of a hundred thousand objects walked for
    // every entry point is what a grab of them answered with)
    let mut at: std::collections::HashMap<i64, (TileKey, usize)> = std::collections::HashMap::new();
    for (k, t) in &doc.tiles {
        for (i, o) in t.tile.objects.iter().enumerate() {
            at.insert(o.id, (*k, i));
        }
    }
    let groups: std::collections::HashMap<TileKey, i32> = doc.order.iter().enumerate().map(|(i, k)| (*k, i as i32)).collect();
    let mut eps = std::mem::take(&mut doc.global.entry_points);
    for e in &mut eps {
        let Some((k, i)) = at.get(&e.object_id).copied() else { continue };
        let Some(o) = doc.tiles.get(&k).and_then(|t| t.tile.objects.get(i)) else { continue };
        e.index = i as i32;
        e.pos = [o.pos[0], o.pos[1], o.pos[2]];
        let h = (o.rot[0] / 2.0).to_radians();
        e.quat = [0.0, h.sin(), 0.0, h.cos()];
        e.group = groups.get(&k).copied().unwrap_or(0);
    }
    doc.global.entry_points = eps;
    doc.global_dirty = true;
}

/// The tiles a sample of the map-wide grid (tile × 60 + i) belongs to along one axis.
fn owners(g: i64, n: i64) -> Vec<i64> {
    if g.rem_euclid(n) == 0 { vec![g.div_euclid(n), g.div_euclid(n) - 1] } else { vec![g.div_euclid(n)] }
}

/// A terrain sample on the map-wide grid.
pub(crate) fn world_sample(doc: &Document, gx: i64, gy: i64, n: i64) -> Option<f32> {
    for tx in owners(gx, n) {
        for ty in owners(gy, n) {
            if let Some(t) = doc.tiles.get(&(tx as i32, ty as i32)) {
                let (i, j) = ((gx - tx * n) as usize, (gy - ty * n) as usize);
                return Some(t.terrain.height_at(i, j));
            }
        }
    }
    None
}

/// The ground under an outline (`lo`..`hi` in the frame of something at `centre` turned
/// `heading`) made `level`, blending into the ground about over 3 m.
fn level_ground(doc: &mut Document, hist: &mut History, centre: DVec2, heading: f64, (lo, hi): (Vec3, Vec3), level: f64) {
    const MARGIN: f64 = 3.0;
    let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
    let n = (TERRAIN_SAMPLES - 1) as i64;
    let inv = object_matrix(DVec3::ZERO, [heading, 0.0, 0.0]).inverse();
    let r = ((hi.x - lo.x).hypot(hi.y - lo.y) as f64) * 0.5 + MARGIN + DVec2::new(((lo.x + hi.x) * 0.5) as f64, ((lo.y + hi.y) * 0.5) as f64).length();
    let (gx0, gx1) = (((centre.x - r) / cell).floor() as i64, ((centre.x + r) / cell).ceil() as i64);
    let (gy0, gy1) = (((centre.y - r) / cell).floor() as i64, ((centre.y + r) / cell).ceil() as i64);
    for gy in gy0..=gy1 {
        for gx in gx0..=gx1 {
            let p = DVec2::new(gx as f64 * cell, gy as f64 * cell) - centre;
            let l = inv.transform_point3(Vec3::new(p.x as f32, p.y as f32, 0.0));
            // how far outside the outline (0 inside)
            let dx = (lo.x - l.x).max(l.x - hi.x).max(0.0) as f64;
            let dy = (lo.y - l.y).max(l.y - hi.y).max(0.0) as f64;
            let out = dx.hypot(dy);
            if out >= MARGIN {
                continue;
            }
            let Some(h) = world_sample(doc, gx, gy, n) else { continue };
            let t = out / MARGIN;
            let w = 1.0 - t * t * (3.0 - 2.0 * t);
            set_world_sample(doc, hist, gx, gy, n, (h as f64 + (level - h as f64) * w) as f32);
        }
    }
}

/// Set a sample of the map-wide grid in every tile that has it (edges are shared).
pub(crate) fn set_world_sample(doc: &mut Document, hist: &mut History, gx: i64, gy: i64, n: i64, h: f32) {
    let txs = owners(gx, n);
    let tys = owners(gy, n);
    for &tx in &txs {
        for &ty in &tys {
            let key = (tx as i32, ty as i32);
            if !doc.tiles.contains_key(&key) {
                continue;
            }
            hist.touch_tile(doc, key);
            let t = doc.tiles.get_mut(&key).unwrap();
            let i = (gx - tx * n) as usize;
            let j = (gy - ty * n) as usize;
            let s = TERRAIN_SAMPLES;
            if i < s && j < s {
                t.terrain.heights[j * s + i] = h;
                t.touch_terrain();
            }
        }
    }
}

/// The heights of a planned road at the joints of its pieces, (height, gradient %): the
/// ground's, smoothed along the road (so it climbs hills instead of cutting through them),
/// from `z0` at the start to `z1` at the end, no steeper than 10 %.
/// An even climb from `z0` to `z1` (a road that keeps its height: a bridge, an embankment).
fn even_profile(pieces: &[Seg], z0: f64, z1: f64) -> Vec<(f64, f64)> {
    let total = roads::total_length(pieces).max(0.1);
    let g = (z1 - z0) / total * 100.0;
    let mut acc = 0.0;
    let mut out = vec![(z0, g)];
    for p in pieces {
        acc += p.length;
        out.push((z0 + (z1 - z0) * acc / total, g));
    }
    out
}

/// The topmost surface under `p`: an object's face, or a road's ribbon (and the reach beside
/// its edge), else the ground. A wall, a fence and an AI path are not a surface.
fn cover_z(doc: &Document, assets: &mut Assets, hide_roads: bool, p: DVec2) -> f64 {
    let ground = doc.ground(p);
    let mut best = ground;
    let origin = DVec3::new(p.x, p.y, ground + 80.0);
    let down = DVec3::new(0.0, 0.0, -1.0);
    let ov = Vec3::ZERO;
    let dv = down.as_vec3();
    let span = tile_size();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        if (org + DVec2::splat(span * 0.5) - p).length() > span {
            continue;
        }
        for ob in &t.tile.objects {
            let Some(model) = assets.object(&ob.file) else { continue };
            if model.parts.is_empty() || model.technical {
                continue;
            }
            let world = doc.object_world(*k, ob, model.abs_height);
            if (world.truncate() - p).length() > model.radius() as f64 + 2.0 {
                continue;
            }
            let m = object_matrix(world - origin, ob.rot);
            if let Some(h) = model.parts.iter().filter_map(|part| omsi_geometry::ray_mesh(ov, dv, &part.mesh, &m)).reduce(f32::min) {
                let z = origin.z + down.z * h as f64;
                if z > best {
                    best = z;
                }
            }
        }
        if hide_roads {
            continue;
        }
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            if (org + DVec2::new(s.pos[0], s.pos[1]) - p).length() > s.length + 40.0 {
                continue;
            }
            let Some(model) = assets.spline(&s.file) else { continue };
            if model.is_ai_path() {
                continue;
            }
            let (sx0, sx1, top, standing) = model.surface_span();
            if standing {
                continue;
            }
            let (x0, x1) = if s.mirror { (-(sx1 as f64), -(sx0 as f64)) } else { (sx0 as f64, sx1 as f64) };
            let Some((along, beside)) = selection::on_spline(s, org, p) else { continue };
            let lo = x0.min(x1) - EDGE_REACH;
            let hi = x0.max(x1) + EDGE_REACH;
            if beside < lo || beside > hi {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(s, org);
            let z = c.point_at(along).z + top as f64;
            if z > best {
                best = z;
            }
        }
    }
    best
}

fn road_profile(pieces: &[Seg], z0: f64, z1: f64, at: &mut dyn FnMut(DVec2) -> f64, limit_slope: bool) -> Vec<(f64, f64)> {
    let mut nodes = vec![0.0];
    let mut where_at = vec![pieces.first().map(|p| p.start).unwrap_or(DVec2::ZERO)];
    for p in pieces {
        nodes.push(nodes.last().unwrap() + p.length);
        where_at.push(p.end());
    }
    let total = *nodes.last().unwrap();
    // the height every 4 m along the road
    let mut samples: Vec<(f64, f64)> = Vec::new();
    let mut acc = 0.0;
    for p in pieces {
        let c = p.curve();
        let n = (p.length / 4.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let s = p.length * i as f64 / n as f64;
            samples.push((acc + s, at(c.point_at(s).truncate())));
        }
        acc += p.length;
    }
    let window = 20.0;
    let mut z: Vec<f64> = nodes
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let near: Vec<f64> = samples.iter().filter(|q| (q.0 - s).abs() <= window).map(|q| q.1).collect();
            if near.is_empty() { at(where_at[i]) } else { near.iter().sum::<f64>() / near.len() as f64 }
        })
        .collect();
    let last = z.len() - 1;
    z[0] = z0;
    z[last] = z1;
    // no steeper than 10 % (a few passes both ways). A surface is followed as steep as it is.
    if limit_slope {
        for _ in 0..4 {
            for i in 1..=last {
                let d = (nodes[i] - nodes[i - 1]).max(0.1) * 0.10;
                if i != last {
                    z[i] = z[i].clamp(z[i - 1] - d, z[i - 1] + d);
                }
            }
            for i in (0..last).rev() {
                let d = (nodes[i + 1] - nodes[i]).max(0.1) * 0.10;
                if i != 0 {
                    z[i] = z[i].clamp(z[i + 1] - d, z[i + 1] + d);
                }
            }
        }
    }
    let _ = total;
    (0..=last)
        .map(|i| {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(last));
            let g = if b > a { (z[b] - z[a]) / (nodes[b] - nodes[a]).max(0.1) * 100.0 } else { 0.0 };
            (z[i], g)
        })
        .collect()
}

/// Piece `i` of a planned road as a `[spline_h]` (its height a smooth cubic between the
/// joints' heights and gradients), tile-local to `org`.
/// Bring a track that goes on beyond a switch round to the switch's straight heel: where
/// it bent away under the (straight) switch it is cut back a little more and joined to the
/// heel by a pair of arcs, tangent at both ends. `end`: the track's spline and whether its
/// end (else its start) is where it stops; `heel`: the heel's place and heading out.
fn rejoin_track(doc: &mut Document, end: (TileKey, i64, bool), heel: (DVec3, f64)) {
    let at = |doc: &Document, e: (TileKey, i64, bool)| -> Option<(DVec3, f64, String)> {
        let s = doc.spline(e.0, e.1)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(e.0));
        // (the heading on along the track, away from the switch)
        Some(if e.2 { (c.end_point(), roads::norm_deg(c.heading_at(s.length) + 180.0), s.file.clone()) } else { (c.point_at(0.0), s.heading, s.file.clone()) })
    };
    let Some((p, h, _)) = at(doc, end) else { return };
    let off = (p.truncate() - heel.0.truncate()).length();
    let turn = (roads::norm_deg(h - heel.1 + 180.0) - 180.0).abs();
    if off < 0.05 && turn < 0.2 {
        return;
    }
    // (room for the arcs to bring it round as gently as a track bends, some 300 m: an S of
    // that radius moves sideways L² / 4R over its length L, and turns L / R)
    const R: f64 = 300.0;
    let room = (4.0 * R * off).sqrt() + R * turn.to_radians();
    let Some(end) = doc.trim(end.0, end.1, end.2, room.clamp(10.0, 150.0)) else { return };
    let Some((q, hq, file)) = at(doc, end) else { return };
    let Some(segs) = roads::biarc(heel.0.truncate(), heel.1, q.truncate(), hq) else { return };
    let pieces = roads::split(&segs, 50.0);
    let profile = even_profile(&pieces, heel.0.z.max(q.z.min(heel.0.z + 5.0)), q.z);
    let ids: Vec<i64> = pieces.iter().map(|_| doc.new_id()).collect();
    for (i, piece) in pieces.iter().enumerate() {
        let k = tile_of(piece.start);
        let Some(t) = doc.tiles.get_mut(&k) else { continue };
        let mut sp = piece_spline(&file, piece, &profile, i, tile_origin(k));
        sp.id = ids[i];
        sp.prev_id = if i > 0 { ids[i - 1] } else { 0 };
        sp.next_id = if i + 1 < ids.len() { ids[i + 1] } else { 0 };
        t.tile.splines.push(sp);
        t.touch_content();
    }
    // the last piece runs on into the track
    let last = *ids.last().unwrap();
    if let Some((k, s)) = doc.find_spline(end.1).map(|(k, s)| (k, s.id)) {
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(sp) = t.tile.splines.iter_mut().find(|x| x.id == s) {
                if end.2 { sp.next_id = last } else { sp.prev_id = last }
            }
            t.touch_content();
        }
        if let Some(pk) = doc.find_spline(last).map(|(k, _)| k) {
            if let Some(sp) = doc.tiles.get_mut(&pk).and_then(|t| t.tile.splines.iter_mut().find(|x| x.id == last)) {
                sp.next_id = s;
            }
        }
    }
}

/// Every piece of the path that holds `id`, from its free start along to its free end.
fn path_chain(doc: &Document, id: i64) -> Vec<(TileKey, i64)> {
    let mut head = id;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5000 {
        if !seen.insert(head) {
            break;
        }
        let Some((_, s)) = doc.find_spline(head) else { break };
        if s.prev_id == 0 || s.prev_id == head {
            break;
        }
        let Some((_, p)) = doc.find_spline(s.prev_id) else { break };
        if p.next_id != head && p.prev_id != head {
            break;
        }
        head = s.prev_id;
    }
    let mut out = Vec::new();
    let mut id = head;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5000 {
        if !seen.insert(id) {
            break;
        }
        let Some((k, s)) = doc.find_spline(id) else { break };
        let next = s.next_id;
        out.push((k, id));
        if next == 0 || next == id {
            break;
        }
        id = next;
    }
    out
}

fn chain_has_rows(doc: &Document, chain: &[(TileKey, i64)]) -> bool {
    chain.iter().any(|(k, id)| {
        let Some(t) = doc.tiles.get(k) else { return false };
        let Some(idx) = t.tile.splines.iter().position(|s| s.id == *id && !s.deleted) else { return false };
        t.tile.spline_attachments.iter().any(|a| a.spline_index == idx as i32)
    })
}

/// Each piece turned round, so the path runs the other way and its links stay a chain.
fn reverse_path(doc: &mut Document, chain: &[(TileKey, i64)]) {
    let snaps: Vec<(TileKey, MapSpline)> = chain
        .iter()
        .filter_map(|(k, id)| {
            let s = doc.spline(*k, *id)?;
            Some((*k, reshape::reversed(s, tile_origin(*k), s.tex_offset)))
        })
        .collect();
    for (k, s) in snaps {
        if let Some(t) = doc.tiles.get_mut(&k) {
            if let Some(x) = t.tile.splines.iter_mut().find(|x| x.id == s.id && !x.deleted) {
                *x = s;
            }
            t.touch_content();
        }
    }
}

fn set_path_link(doc: &mut Document, k: TileKey, id: i64, next: Option<i64>, prev: Option<i64>) {
    if let Some(t) = doc.tiles.get_mut(&k) {
        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
            if let Some(n) = next {
                s.next_id = n;
            }
            if let Some(p) = prev {
                s.prev_id = p;
            }
        }
        t.touch_content();
    }
}

/// A road type whose car lanes keep right: the lanes that run with the road lie right of
/// those that run against it.
fn keeps_right(m: &crate::assets::SplineModel) -> bool {
    let mean = |dir: i32| {
        let xs: Vec<f64> = m.def.paths.iter().filter(|p| p.kind == 0 && p.direction == dir).map(|p| p.start[0] as f64).collect();
        (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
    };
    matches!((mean(0), mean(1)), (Some(with), Some(against)) if with > against)
}

/// What a road type draws lies as far left of its middle as right (so laying it mirrored
/// changes nothing but its lanes' ways).
fn symmetric(m: &crate::assets::SplineModel) -> bool {
    crate::pocket::extent(m).map(|(lo, hi)| (lo + hi).abs() < 0.3).unwrap_or(true)
}

fn piece_spline(rel: &str, p: &Seg, profile: &[(f64, f64)], i: usize, org: DVec2) -> MapSpline {
    let (za, ga) = profile[i];
    let (zb, gb) = profile[i + 1];
    MapSpline {
        file: rel.to_string(),
        pos: [p.start.x - org.x, p.start.y - org.y, za],
        heading: p.heading,
        length: p.length,
        radius: p.radius,
        grad_start: ga,
        grad_end: gb,
        delta_h: Some(zb - za),
        is_h: true,
        ..Default::default()
    }
}

/// Bring the ground to a road: flat under it, blending back to the old ground beside it.
/// The whole road at once (each ground point follows the road's nearest point), so the
/// blend beside one piece never lifts the ground back over the piece next to it.
fn conform_ground(doc: &mut Document, curves: &[omsi_geometry::SplineCurve], half: f64) {
    let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
    let n = (TERRAIN_SAMPLES - 1) as i64;
    let core = half + 0.5;
    let blend = 8.0;
    // (the ground is drawn as triangles between its samples: a sample one cell beside the
    // road, left high on a slope, lifts the triangle it shares with one under the road up
    // through the road's edge. Within a cell's diagonal of the edge the ground is only ever
    // taken down to the road)
    let below = half + cell * std::f64::consts::SQRT_2 + 0.1;
    let reach = (core + blend).max(below);
    let mut pts: Vec<(DVec2, f64)> = Vec::new();
    for c in curves {
        let steps = (c.length / 1.0).ceil().max(2.0) as usize;
        for i in 0..=steps {
            let q = c.point_at(c.length * i as f64 / steps as f64);
            pts.push((q.truncate(), q.z));
        }
    }
    if pts.is_empty() {
        return;
    }
    let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for (q, _) in &pts {
        lo = lo.min(*q);
        hi = hi.max(*q);
    }
    lo -= DVec2::splat(reach);
    hi += DVec2::splat(reach);
    let mut dummy = History::default();
    for gy in (lo.y / cell).floor() as i64..=(hi.y / cell).ceil() as i64 {
        for gx in (lo.x / cell).floor() as i64..=(hi.x / cell).ceil() as i64 {
            let q = DVec2::new(gx as f64 * cell, gy as f64 * cell);
            let (d, z) = pts.iter().map(|(a, z)| ((*a - q).length(), *z)).fold((f64::MAX, 0.0), |b, x| if x.0 < b.0 { x } else { b });
            if d > reach {
                continue;
            }
            let Some(old) = world_sample(doc, gx, gy, n) else { continue };
            let target = z - 0.12;
            let w = if d <= core { 1.0 } else { 1.0 - ((d - core) / blend).clamp(0.0, 1.0) };
            let w = w * w * (3.0 - 2.0 * w);
            let h = old as f64 + (target - old as f64) * w;
            let h = if d <= below { h.min(target) } else { h };
            set_world_sample(doc, &mut dummy, gx, gy, n, h as f32);
        }
    }
}

/// Points along the visible roads within `within` of `c`, every metre: (point, height,
/// half width).
fn road_points_near(doc: &Document, assets: &mut Assets, c: DVec2, within: f64) -> Vec<(DVec2, f64, f64)> {
    let mut out = Vec::new();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            let start = DVec2::new(org.x + s.pos[0], org.y + s.pos[1]);
            if (start - c).length() > s.length + within + 20.0 {
                continue;
            }
            let Some(m) = assets.spline(&s.file) else { continue };
            if !m.joinable() {
                continue;
            }
            let hw = m.half_width as f64;
            let curve = omsi_geometry::SplineCurve::from_map(s, org);
            let steps = s.length.ceil().max(1.0) as usize;
            for i in 0..=steps {
                let q = curve.point_at(s.length * i as f64 / steps as f64);
                if (q.truncate() - c).length() <= within + hw {
                    out.push((q.truncate(), q.z, hw));
                }
            }
        }
    }
    out
}

/// A road selected alone turns about its start, so it stays where the piece before it ends
/// (a wall's next section at a right angle, a corner that closes).
fn road_start(doc: &Document, sels: &[Sel]) -> Option<DVec3> {
    let [Sel::Spline(k, id)] = sels else { return None };
    doc.spline(*k, *id).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(*k)).point_at(0.0))
}

/// The piece before the one spline in `sels`, when the turn is about that spline's start:
/// `(previous tile, previous id, this tile, this id, the previous piece meets this one at its end)`.
fn start_joint(doc: &Document, sels: &[Sel]) -> Option<(TileKey, i64, TileKey, i64, bool)> {
    let [Sel::Spline(k, id)] = sels else { return None };
    let s = doc.spline(*k, *id)?;
    let (pk, prev) = doc.find_spline(s.prev_id)?;
    let at_its_end = prev.next_id == *id;
    if !at_its_end && prev.prev_id != *id {
        return None;
    }
    Some((pk, s.prev_id, *k, *id, at_its_end))
}

/// Put back the link between a spline and the piece it starts from. Turning about the start
/// leaves that joint where it was, so the two stay joined; a turn still drops a link to
/// anything that was not carried round with it.
fn relink_start(doc: &mut Document, hist: &mut crate::history::History, pk: TileKey, pid: i64, k: TileKey, id: i64, at_its_end: bool) {
    selection::touch_spline(hist, doc, pk, pid);
    selection::touch_spline(hist, doc, k, id);
    if let Some(t) = doc.tiles.get_mut(&k) {
        if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == id && !s.deleted) {
            s.prev_id = pid;
        }
        t.touch_content();
    }
    if let Some(t) = doc.tiles.get_mut(&pk) {
        if let Some(p) = t.tile.splines.iter_mut().find(|s| s.id == pid && !s.deleted) {
            if at_its_end { p.next_id = id } else { p.prev_id = id };
        }
        t.touch_content();
    }
}

/// The splines linked on after the one spline in `sels`, where they stand now.
/// Where a road drawn from `from` towards `to` runs into a junction plate round `centre`
/// (its arms reach `r`): the centre when the road is aimed at it, else the point of the road's
/// line nearest the centre, so the road comes in straight, an arm a few metres off the middle.
/// A line that only grazes the plate still goes to the centre.
fn plate_entry(from: DVec2, to: DVec2, centre: DVec2, r: f64) -> DVec2 {
    let d = to - from;
    let len2 = d.length_squared();
    if len2 < 1e-6 {
        return centre;
    }
    let foot = from + d * ((centre - from).dot(d) / len2).max(0.0);
    let off = (foot - centre).length();
    if off < 1.5 || off > r {
        centre
    } else {
        foot
    }
}

fn spline_tail(doc: &Document, sels: &[Sel]) -> Vec<Origin> {
    let Sel::Spline(_, id) = (if sels.len() == 1 { sels[0] } else { return Vec::new() }) else { return Vec::new() };
    reshape::chain_after(doc, id).into_iter().filter_map(|(k, sid)| selection::origin_of(doc, Sel::Spline(k, sid))).collect()
}

/// Pitch and bank of the objects in a selection, as they stand when R takes hold.
fn object_tilt(doc: &Document, sels: &[Sel]) -> Vec<(Sel, f64, f64)> {
    sels.iter()
        .filter_map(|s| match *s {
            Sel::Object(k, id) => doc.object(k, id).map(|o| (*s, o.rot[1], o.rot[2])),
            Sel::Attached(k, id) => doc.attachment(k, id).map(|a| (*s, a.rot[1], a.rot[2])),
            Sel::Spline(_, _) => None,
        })
        .collect()
}

/// The highest the ground sample at `p` may lie without its triangles showing through a
/// road beside it (see `conform_ground`), if a road is that near.
fn ground_cap(roads: &[(DVec2, f64, f64)], p: DVec2, cell: f64) -> Option<f64> {
    roads
        .iter()
        .filter(|(q, _, hw)| (*q - p).length() <= hw + cell * std::f64::consts::SQRT_2 + 0.1)
        .map(|(_, z, _)| z - 0.12)
        .min_by(|a, b| a.total_cmp(b))
}

/// Where the arms of a junction end (world, with their heights).
fn arm_ends_world(doc: &Document, arms: &[crate::junction::Arm]) -> Vec<DVec3> {
    arms.iter()
        .filter_map(|a| {
            let s = doc.spline(a.key, a.id)?;
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(a.key));
            Some(if a.at_end { c.end_point() } else { c.point_at(0.0) })
        })
        .collect()
}

/// Bring the ground under a junction to its plate: within `r` of the centre onto the plane
/// through its arms' ends (a junction on a hill slopes with its roads), blending back to
/// the old ground over the next 8 m.
pub(crate) fn conform_disc(doc: &mut Document, centre: DVec3, r: f64, ends: &[DVec3]) {
    // the plane z = a + b x + c y through the ends (least squares; level at the centre's
    // height if they say nothing)
    let plane = {
        let n = ends.len() as f64;
        let (mx, my, mz) = (ends.iter().map(|p| p.x - centre.x).sum::<f64>() / n.max(1.0), ends.iter().map(|p| p.y - centre.y).sum::<f64>() / n.max(1.0), ends.iter().map(|p| p.z).sum::<f64>() / n.max(1.0));
        let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for p in ends {
            let (x, y, z) = (p.x - centre.x - mx, p.y - centre.y - my, p.z - mz);
            sxx += x * x;
            sxy += x * y;
            syy += y * y;
            sxz += x * z;
            syz += y * z;
        }
        let det = sxx * syy - sxy * sxy;
        let (b, c) = if ends.len() >= 3 && det.abs() > 1e-6 { ((sxz * syy - syz * sxy) / det, (syz * sxx - sxz * sxy) / det) } else { (0.0, 0.0) };
        let mz = if ends.is_empty() { centre.z } else { mz };
        move |q: DVec2| mz + b * (q.x - centre.x - mx) + c * (q.y - centre.y - my)
    };
    let cell = tile_size() / (TERRAIN_SAMPLES - 1) as f64;
    let n = (TERRAIN_SAMPLES - 1) as i64;
    let blend = 8.0;
    let reach = r + blend;
    let c = centre.truncate();
    let mut dummy = History::default();
    for gy in ((c.y - reach) / cell).floor() as i64..=((c.y + reach) / cell).ceil() as i64 {
        for gx in ((c.x - reach) / cell).floor() as i64..=((c.x + reach) / cell).ceil() as i64 {
            let q = DVec2::new(gx as f64 * cell, gy as f64 * cell);
            let d = (q - c).length();
            if d > reach {
                continue;
            }
            let Some(old) = world_sample(doc, gx, gy, n) else { continue };
            let w = if d <= r { 1.0 } else { 1.0 - ((d - r) / blend).clamp(0.0, 1.0) };
            let w = w * w * (3.0 - 2.0 * w);
            let z = plane(q) - 0.12;
            let h = old as f64 + (z - old as f64) * w;
            set_world_sample(doc, &mut dummy, gx, gy, n, h as f32);
        }
    }
}

/// Set a selected thing's height (an object's above its ground, or absolute; a road's
/// start), found by IDCode wherever it is now.
fn set_height(doc: &mut Document, hist: &mut History, s: Sel, z: f64) {
    match s {
        Sel::Object(_, id) => {
            let Some((k, _)) = selection::object_by_id(doc, id) else { return };
            hist.touch_tile(doc, k);
            if let Some(o) = doc.object_mut(k, id) {
                o.pos[2] = z;
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
        Sel::Spline(_, id) => {
            let Some((k, _)) = doc.find_spline(id) else { return };
            selection::touch_spline(hist, doc, k, id);
            if let Some(t) = doc.tiles.get_mut(&k) {
                if let Some(sp) = t.tile.splines.iter_mut().find(|s| s.id == id) {
                    sp.pos[2] = z;
                }
                t.touch_content();
            }
        }
        Sel::Attached(k, id) => {
            hist.touch_tile(doc, k);
            if let Some(a) = doc.attachment_mut(k, id) {
                a.offset[1] = z;
            }
            if let Some(t) = doc.tiles.get_mut(&k) {
                t.touch_content();
            }
        }
    }
}

/// Put an object (by IDCode) at a world point, turned so: its height is kept above the
/// ground there unless its type has an absolute one.
fn put_object_3d(doc: &mut Document, hist: &mut History, id: i64, p: DVec3, rot: [f64; 3], known: &std::collections::HashMap<String, (bool, Vec<[f32; 4]>)>) -> Option<Sel> {
    let (cur, o) = selection::object_by_id(doc, id)?;
    let abs = known.get(&o.file.to_lowercase()).map(|h| h.0).unwrap_or(false);
    hist.touch_tile(doc, cur);
    let target = tile_of(p.truncate());
    if doc.tiles.contains_key(&target) {
        hist.touch_tile(doc, target);
    }
    let placed = selection::place_object_at(doc, cur, id, p.truncate()).unwrap_or(Sel::Object(cur, id));
    let Sel::Object(k, _) = placed else { return None };
    let z = if abs { p.z } else { p.z - doc.ground(p.truncate()) };
    if let Some(ob) = doc.object_mut(k, id) {
        ob.pos[2] = z;
        ob.rot = rot;
    }
    if let Some(t) = doc.tiles.get_mut(&k) {
        t.touch_content();
    }
    Some(placed)
}

/// One crossing path on the map. `pts` are already in the world. The picked one is darker,
/// with its width as a grey band under the line. How many overlay points were added.
fn paint_crossing_path(out: &mut Vec<OverlayPoint>, cam: &crate::camera::Camera, p: &crate::crossing_edit::Path, pts: &[DVec3], lw: f32, lift: DVec3, picked: bool, sink: f64, discs: bool) -> usize {
    let before = out.len();
    // (a path under the deck is not the same as one on it: red, so it is seen without
    // opening its numbers)
    let color = if sink < -0.02 {
        [0.95, 0.32, 0.42, 0.95]
    } else {
        match p.kind() {
            1 => [0.42, 0.74, 0.92, 0.95],
            2 => [0.78, 0.58, 0.84, 0.95],
            _ => [0.98, 0.72, 0.22, 0.95],
        }
    };
    // (the one being edited is a step darker, so it is told from the others without a second
    // bright line on top of it)
    let ribbon_color = if picked { [color[0] * 0.68, color[1] * 0.68, color[2] * 0.68, 1.0] } else { color };
    let lifted: Vec<DVec3> = pts.iter().map(|q| *q + lift).collect();
    // (the picked path shows its own width as a grey band lying on the deck, under its line:
    // what a vehicle would take, not just where it runs)
    if picked {
        band(out, &lifted, p.width() as f64, [0.72, 0.72, 0.75, 0.30]);
    }
    // (one ribbon the whole way: the segments drawn one at a time leave a notch on the
    // outside of every bend)
    ribbon(out, cam, &lifted, lw, ribbon_color);
    // (which way it goes: a flat mark beside the line. A piece shorter than a metre says
    // nothing, and is left out)
    if p.length() >= 1.0 {
        let (along, against) = crate::ui_crossing::path_ways(p.direction());
        chevrons(out, cam, &lifted, lw, (lw as f64 * 5.0).clamp(0.14, 0.48), (cam.distance * 0.09).clamp(9.0, 50.0), along, against, color);
    }
    // (how far off the deck it is: a stem from the middle of the path down, or up, to the
    // surface, so a path floating over it or sunk into it is seen)
    if sink.abs() > 0.05 && let Some(mid) = pts.get(pts.len() / 2) {
        let foot = *mid + lift - DVec3::Z * sink;
        line(out, cam, *mid + lift, foot, lw, [0.95, 0.32, 0.42, 0.8]);
    }
    // (the ends, where they are dragged: only near, or the picked path's own)
    if discs || picked {
        let a = if picked { (lw * 0.95).max(0.028) } else { (lw * 0.62).max(0.018) };
        for at in [pts.first().copied(), pts.last().copied()].into_iter().flatten() {
            disc(out, cam, at + lift, a, color);
        }
    }
    out.len() - before
}

mod shapes;
pub use shapes::*;

/// An asset's default things to place when it is chosen.
pub fn asset_hint(a: &Asset) -> &'static str {
    if a.is_entry_point {
        tr("Start point: where the bus appears in openOMSI", "Точка старта: здесь автобус появляется в openOMSI")
    } else if a.is_bus_stop {
        tr("Bus stop: name it in the panel on the right", "Остановка: задайте имя в панели справа")
    } else {
        ""
    }
}

/// Rolls of the natural ground at `p`: smooth value noise of two sizes (about 40 m and
/// 12 m across), between -1 and 1.
fn rolls(p: DVec2) -> f64 {
    let hash = |x: i64, y: i64| {
        let mut h = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
        h ^= h >> 31;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        (h % 20_001) as f64 / 10_000.0 - 1.0
    };
    let noise = |q: DVec2| {
        let (x0, y0) = (q.x.floor(), q.y.floor());
        let (fx, fy) = (q.x - x0, q.y - y0);
        let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        let (ix, iy) = (x0 as i64, y0 as i64);
        let a = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * sx;
        let b = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * sx;
        a + (b - a) * sy
    };
    noise(p / 40.0) * 0.7 + noise(p / 12.0 + DVec2::splat(17.3)) * 0.3
}

/// The smaller angle between two headings, degrees.
fn heading_apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Every path of the object or road `held`, as it would stand at `pos` / `heading` / `z`
/// (its height as the map stores it): each path's kind and its two ends (point, the heading
/// that points back off the path). A path with no length is left out of the pair and is None.
fn path_ends_at(doc: &Document, assets: &mut Assets, held: &Origin, pos: DVec2, heading: f64, z: f64) -> Option<Vec<Option<(i32, [(DVec3, f64); 2])>>> {
    match held.sel {
        Sel::Spline(k, id) => {
            let s = doc.spline(k, id)?;
            let model = assets.spline(&s.file)?;
            let org = tile_origin(k);
            let mut ghost = s.clone();
            ghost.pos = [pos.x - org.x, pos.y - org.y, z];
            ghost.heading = heading;
            let c = omsi_geometry::SplineCurve::from_map(&ghost, org);
            let mirror = if s.mirror { -1.0 } else { 1.0 };
            Some(model.def.paths.iter().map(|p| {
                let x = p.start[0] as f64 * mirror;
                let pz = p.start[2] as f64;
                let a = c.offset_point(0.0, x, pz);
                let b = c.offset_point(s.length.max(0.0), x, pz);
                let ha = c.heading_at(0.0);
                let hb = c.heading_at(s.length.max(0.0));
                Some((p.kind, [(a, roads::norm_deg(ha + 180.0)), (b, roads::norm_deg(hb))]))
            }).collect())
        }
        Sel::Object(k, id) => {
            let o = doc.object(k, id)?;
            let model = assets.object(&o.file)?;
            let world = if model.abs_height { DVec3::new(pos.x, pos.y, z) } else { DVec3::new(pos.x, pos.y, doc.ground(pos) + z) };
            let pose = crate::place::Pose::of_object(world, [heading, o.rot[1], o.rot[2]]);
            Some(model.paths.iter().map(|p| {
                let c = crate::lanes::object_path_curve(p);
                if c.length <= 0.05 {
                    return None;
                }
                let at = |s: f64| crate::object_paths::world_point(&c, s, &pose, model.deform.as_deref());
                let (a, b) = (at(0.0), at(c.length));
                let step = (c.length * 0.05).clamp(0.05, 1.0);
                let ha = roads::heading_of((at(step) - a).truncate());
                let hb = roads::heading_of((b - at(c.length - step)).truncate());
                (ha.is_finite() && hb.is_finite()).then_some((p.kind, [(a, roads::norm_deg(ha + 180.0)), (b, roads::norm_deg(hb))]))
            }).collect())
        }
        Sel::Attached(..) => None,
    }
}

#[cfg(test)]
mod tests;

// (Editor's methods, by what they do)
mod clicks;
mod clipboard;
mod drawing;
mod frame;
mod grab;
mod junctions;
mod objects;
mod picking;
mod road_edits;
mod terrain;
mod tiles;
mod tools;

mod streets;
pub use streets::*;

#[cfg(test)]
mod slip_tests;
