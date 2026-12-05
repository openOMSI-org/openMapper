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

    /// What the tool does with the mouse, in a line (the status bar, while nothing else is said).
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => tr("Click a thing to change it on the right; Shift+click adds more, Shift+drag on the ground a box", "Кликните объект, чтобы изменить его справа; Shift+клик добавляет ещё, Shift+перетаскивание по земле выделяет рамкой"),
            Tool::Roads => tr("Pick a road type, click where the road starts and where it goes; right-click or Esc stops", "Выберите тип дороги, кликните, где дорога начинается и куда идёт; правый клик или Esc завершает"),
            Tool::Objects => tr("Pick an object in the catalogue and click on the map to place it", "Выберите объект в каталоге и кликните по карте, чтобы поставить его"),
            Tool::Logic => tr("Choose on the left what to place, then click on the map", "Выберите слева, что поставить, затем кликните по карте"),
            Tool::Terrain => tr("Drag on the ground to shape it; the brush and its size are in the panel on the left", "Ведите по земле, чтобы менять рельеф; кисть и её размер на панели слева"),
            Tool::Paint => tr("Pick a ground texture on the left and drag on the ground to paint it", "Выберите текстуру земли слева и ведите по земле, чтобы красить"),
            Tool::Tiles => tr("Click beside the map to add a tile; click a tile for its water and imagery", "Кликните рядом с картой, чтобы добавить тайл; клик по тайлу: его вода и снимки"),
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
    /// The ground under the brush, brought to just under the lowest object or spline that covers
    /// each spot. A spot nothing covers is left as it is, and the ground is never left above them.
    ToSurface,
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
    pub const ALL: [TerrainMode; 9] = [TerrainMode::Raise, TerrainMode::Lower, TerrainMode::Smooth, TerrainMode::Flatten, TerrainMode::Roughen, TerrainMode::Ramp, TerrainMode::Water, TerrainMode::AlongSpline, TerrainMode::ToSurface];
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
            TerrainMode::ToSurface => tr("To the surface", "К поверхности"),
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
            TerrainMode::ToSurface => Icon::Cube,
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
            Xform::Move => tr("Move: drag an arrow along X, Y or Z, a square in its plane, the circle over the ground", "Перемещение: тяните стрелку вдоль X, Y или Z, квадрат: в его плоскости, круг: по земле"),
            Xform::Rotate => tr("Rotate: drag a ring to turn about X, Y or Z", "Поворот: тяните кольцо, чтобы вращать вокруг X, Y или Z"),
            Xform::Scale => tr("Scale: drag an arrow to scale along that axis, a square for two, the circle for all three", "Масштаб: тяните стрелку для масштаба по оси, квадрат: по двум, круг: по всем трём"),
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
    /// Select a target vertex on another object, or on a spline's profile, to snap to.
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
    /// Select a target edge, on an object or along a spline's profile, to align to.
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
    /// A preset from the toolbox being put down (`preset_tool`).
    pub placing: Option<preset_tool::Placing>,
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
    /// The selected custom shape, and its vertices being edited (Tab).
    pub shape: Option<crate::shape_edit::Session>,
    /// A custom shape's outline (or a hole in one) being clicked out on the map, and a new
    /// shape's outline for the app to make.
    pub shape_draw: Option<crate::shape_edit::Draw>,
    pub shape_new: Option<Vec<DVec3>>,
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
    /// The Roads tool's bus bay tool: over a road it shows the bay on the cursor's side, a
    /// click lays it there, until it is switched off (`editor/bay_tool.rs`).
    pub bus_pocket: bool,
    /// The Roads tool's fork tool: a click on a road's free end splits it in two there
    /// (`crate::fork`), until it is switched off; and how.
    pub fork_tool: bool,
    pub fork: crate::fork::Params,
    /// The bay's stop: how long the stretch a bus stands in is (m).
    pub pocket_len: f64,
    /// The tapers into and out of a bay along the road (m), and whether the two are alike.
    pub pocket_alike: bool,
    pub pocket_in_m: f64,
    pub pocket_out_m: f64,
    /// How far the kerb moves out (m).
    pub pocket_width: f32,
    /// Shift the bay along the road to where it fits, if the click is too near a road's end
    /// for the tapers.
    pub pocket_fit: bool,
    /// A dashed line between the lane and the bay, and a bus stop in it.
    pub pocket_marks: bool,
    pub pocket_stop: bool,
    /// The bay under the cursor; the road types of bays made (by road type, side and depth);
    /// the marking's type.
    bay_plan: Option<Result<bay_tool::BayPlan, String>>,
    bay_types: std::collections::HashMap<String, Result<bay_tool::BayTypes, String>>,
    bay_mark: Option<String>,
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
    /// Extra vertical offset (m) added to the `ToSurface` baseline (0.12 m below the surface);
    /// default is 0.0.
    pub surface_offset: f32,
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
    /// Tiles chosen for export (click one, Shift+click adds or takes one away).
    pub tile_marks: Vec<TileKey>,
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
    /// Things the right-click menu hid or locked for the session (`ctx_menu`).
    pub view_marks: menu_ops::ViewMarks,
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
            placing: None,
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
            shape: None,
            shape_draw: None,
            shape_new: None,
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
            pocket_len: 20.0,
            pocket_alike: true,
            pocket_in_m: 15.0,
            pocket_out_m: 15.0,
            pocket_width: 3.0,
            pocket_fit: true,
            pocket_marks: false,
            pocket_stop: false,
            bay_plan: None,
            bay_types: std::collections::HashMap::new(),
            bay_mark: None,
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
            surface_offset: 0.0,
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
            tile_marks: Vec::new(),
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
            view_marks: Default::default(),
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

pub(crate) fn ray_model(ov: glam::Vec3, dv: glam::Vec3, m: &glam::Mat4, model: &crate::assets::ObjectModel) -> Option<f64> {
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

/// How well a point sits on a ray: smaller is closer to the aim. None when it is behind the
/// eye, too far, off to the side, or hidden under the ground the ray already met.
fn ray_point_score(o: DVec3, dir: DVec3, p: DVec3, max_dist: f64, ground: Option<DVec3>) -> Option<f64> {
    let to = p - o;
    let t = to.dot(dir);
    if t <= 0.1 || t > max_dist {
        return None;
    }
    if let Some(g) = ground {
        if t > (g - o).length() + 3.0 && p.z < g.z - 0.5 {
            return None;
        }
    }
    let ang = (to - dir * t).length() / t;
    if ang >= 0.045 {
        return None;
    }
    Some(ray_aim_score(ang, t))
}

/// What the aim prefers: the point closest to the ray wins. Distance only breaks a tie, so a
/// road that merely crosses the view in front of an object does not take the snap from it.
fn ray_aim_score(ang: f64, along: f64) -> f64 {
    ang + along * 1.0e-5
}

/// A spline passes near the ray (a few samples of its line), so its profile is worth walking.
fn spline_near_ray(curve: &omsi_geometry::SplineCurve, length: f64, o: DVec3, dir: DVec3, max_dist: f64) -> bool {
    if length <= 1e-3 {
        return false;
    }
    (0..=4).any(|i| {
        let p = curve.point_at(length * i as f64 / 4.0);
        let to = p - o;
        let t = to.dot(dir);
        t > -30.0 && t < max_dist + 40.0 && (to - dir * t.max(0.0)).length() < 80.0
    })
}

/// One drawn ribbon of a spline, station by station, each station the profile points there.
/// The centre line is always one ribbon. A type with no profile also gets its two edges.
pub(crate) fn spline_profiles(sp: &MapSpline, origin: DVec2, model: Option<&crate::assets::SplineModel>) -> Vec<Vec<Vec<DVec3>>> {
    if sp.length <= 1e-3 {
        return Vec::new();
    }
    let mut curve = omsi_geometry::SplineCurve::from_map(sp, origin);
    let mirror = if sp.mirror { -1.0 } else { 1.0 };
    let mut ribs: Vec<Vec<(f64, f64)>> = Vec::new();
    let n = if let Some(m) = model {
        curve = curve.with_sli(&m.def);
        for p in m.def.profiles.iter().filter(|p| p.points.len() >= 2) {
            ribs.push(p.points.iter().map(|q| (q.x as f64 * mirror, q.z as f64)).collect());
        }
        omsi_geometry::spline_station_count(&m.def, &curve).clamp(1, 48)
    } else {
        (sp.length / 8.0).ceil().clamp(1.0, 48.0) as usize
    };
    if ribs.is_empty() {
        if let Some(m) = model {
            let (x0, x1, _, _) = m.surface_span();
            let (x0, x1) = if sp.mirror { (-(x1 as f64), -(x0 as f64)) } else { (x0 as f64, x1 as f64) };
            if (x1 - x0).abs() > 0.05 {
                ribs.push(vec![(x0, 0.0), (x1, 0.0)]);
            }
        }
    }
    ribs.push(vec![(0.0, 0.0)]);
    ribs.into_iter()
        .map(|rib| {
            (0..=n)
                .map(|i| {
                    let s = curve.length * i as f64 / n as f64;
                    rib.iter().map(|(x, z)| omsi_geometry::skewed_point(&curve, s, *x, *z).0).collect()
                })
                .collect()
        })
        .collect()
}

pub(crate) fn ray_near_edge(o: DVec3, d: DVec3, a: DVec3, b: DVec3) -> Option<(f64, f64, DVec3)> {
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
        self.placing = None;
        if let Some(doc) = &mut self.doc {
            self.history.commit();
            let _ = doc;
        }
    }

    /// Undo the last step. What the tool was in the middle of stops first: it may stand on
    /// what the undo takes away (a road drawn on from the end of the one undone).
    pub fn undo(&mut self) {
        if let Some(s) = self.shape.as_mut().filter(|s| s.editing) {
            s.undo();
            return;
        }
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
        if let Some(s) = self.shape.as_mut().filter(|s| s.editing) {
            s.redo();
            return;
        }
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
        self.view_marks.clear();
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

mod editing;
mod helpers;
pub use helpers::*;
mod shapes;
pub use shapes::*;

#[cfg(test)]
mod tests;

// (Editor's methods, by what they do)
mod bay_tool;
mod clicks;
mod custom_shape;
mod clipboard;
mod drawing;
mod frame;
mod grab;
mod junctions;
mod objects;
mod picking;
pub mod preset_tool;
mod ring;
mod road_edits;
mod terrain;
mod tiles;
mod tools;
pub mod menu_ops;

mod streets;
pub use streets::*;

#[cfg(test)]
mod slip_tests;
#[cfg(test)]
mod junction_views;
