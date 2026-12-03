//! The crossing path editor: the `[path]`s of a crossing object of the map, drawn from above
//! and edited - where they start and end, how wide, how steep, which way, which light they
//! wait at, which paths they block - then written back into a copy of the object.
//!
//! It does not build a crossing (the complex junction editor does): it changes one that is
//! already on the map, as OMSI 2's own `OmsiObjEditP` does, without touching the original
//! `.sco` in the installation.

use egui::{Color32, Pos2, RichText, Sense, Stroke, Vec2};
use glam::{DVec2, DVec3};

use crate::assets::Assets;
use crate::crossing_edit::{self, outward_flow, Crossing, Helper, Joint, Path, Sheet, TURN_LEFT, TURN_NONE, TURN_RIGHT};
use crate::doc::Sel;
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::library::Library;
use crate::theme::{self, pal};

// (drawn on the editor's dark map; `theme::readable` makes them text on the panels)
const STREET: Color32 = Color32::from_rgb(232, 190, 96);
const FOOTWAY: Color32 = Color32::from_rgb(104, 184, 224);
const RAIL: Color32 = Color32::from_rgb(196, 148, 208);
const PICKED: Color32 = Color32::from_rgb(255, 148, 40);
const HANDLE: Color32 = Color32::from_rgb(238, 238, 238);
const SNAPPED: Color32 = Color32::from_rgb(96, 208, 128);

/// How near a click must be to an end to take it (pixels).
const GRAB: f32 = 9.0;

/// The end a click at `pos` takes: the nearest within [`GRAB`] pixels of it. The picked path's
/// own ends win over the rest - the end of one piece and the start of the next are one point at
/// every join, so nearest-first took the neighbour's disc and dragged the wrong path.
fn end_at(sheet: &Sheet, picked: Option<usize>, pos: Pos2, to_screen: &dyn Fn(DVec2) -> Pos2) -> Option<(usize, bool)> {
    let mut best: Option<(f32, usize, bool)> = None;
    let consider = |i: usize, at_end: bool, q: DVec3, best: &mut Option<(f32, usize, bool)>| {
        let d = to_screen(q.truncate()).distance(pos);
        if d <= GRAB && best.map(|b| d < b.0).unwrap_or(true) {
            *best = Some((d, i, at_end));
        }
    };
    if let Some(i) = picked
        && let Some(p) = sheet.crossing.paths.get(i)
    {
        consider(i, true, p.end(), &mut best);
        consider(i, false, p.start(), &mut best);
        if let Some(b) = best {
            return Some((b.1, b.2));
        }
    }
    for (i, p) in sheet.crossing.paths.iter().enumerate() {
        if Some(i) == picked {
            continue;
        }
        consider(i, true, p.end(), &mut best);
        consider(i, false, p.start(), &mut best);
    }
    best.map(|b| (b.1, b.2))
}

/// The crossing path editor's window and its state.
pub struct CrossingPaths {
    pub open: bool,
    /// The object being edited.
    target: Option<Sel>,
    /// The map it was opened on, and the `.sco` the object named then.
    map_dir: std::path::PathBuf,
    from_rel: String,
    /// The `.sco` the map names, and where it is.
    rel: String,
    abs: std::path::PathBuf,
    /// The bytes it was read from: the code page it is written back in.
    bytes: Vec<u8>,
    sheet: Option<Sheet>,
    /// The crossing as it was when opened (Revert).
    seen: Crossing,
    /// The path being edited, and the end being dragged of it.
    selected: Option<usize>,
    /// The other paths picked besides `selected` (Ctrl+click in the list or on the map, Shift
    /// for a run of them). What a junction's paths share - kind, width, turn signal, light,
    /// keeping the junction clear - can then be set on all of them at once.
    multi: Vec<usize>,
    /// Where a Shift+click measures its run from: the pick it came after.
    anchor: Option<usize>,
    drag: Option<(usize, bool)>,
    /// The canvas: pixels per metre, and the point of the object at its centre.
    scale: f32,
    centre: DVec2,
    fit: bool,
    /// The object's own mesh, laid under the paths so the crossing itself is seen: the rel it
    /// was read for, its triangles (x, y, z in the object's frame, three to a triangle), and
    /// the extent of them.
    footprint: Option<(String, Vec<f32>, [f64; 4])>,
    /// `Draw`: a path is laid by dragging from one point to another, as a road is laid.
    draw: bool,
    /// Where such a path starts while the mouse is down, and the height it starts at (an end
    /// it was taken from has one).
    draw_from: Option<DVec2>,
    draw_from_z: f32,
    /// The end the drawn path started from, when it was taken onto one: the new path is laid
    /// in that path's way, at its rise.
    draw_join: Option<Joint>,
    /// A new path is being started from a nearby path's end: the next click on one (in the
    /// drawing or on the map) makes it. Its ends are `nearby`.
    from_nearby: bool,
    /// The picked path is being carried on to a nearby path's end: the next click on one makes
    /// the piece or pieces that join them, the picked path itself left as it is.
    complete_to: bool,
    /// The ends of the paths around the crossing - other objects' and the roads' own lanes -
    /// with the way each runs away from it, while `from_nearby` is on.
    nearby: Vec<Joint>,
    /// How many of `nearby` are this crossing's own ends (they come first). The rest belong
    /// to other objects and to the roads.
    nearby_own: usize,
    /// `nearby` is kept until this clock time, and was gathered for this reach and path
    /// count. Gathering walks every lane around the crossing; doing it every frame is what
    /// made the two nearby-path modes stall.
    nearby_until: f64,
    nearby_key: (i32, usize, usize),
    /// The end of a path taken with the mouse on the map (the object in 3D).
    map_drag: Option<(usize, bool)>,
    /// The height (world) the map drag keeps the ray on: the end's own height when it was
    /// taken, so the point stays under the cursor instead of sliding on the object's ground.
    map_drag_plane: Option<f64>,
    /// A drag of the start or end rotation, so the pieces it splits into can be rebuilt
    /// from the path as the drag began.
    rot_drag: Option<RotGesture>,
    /// The press in the drawing took a nearby end: the click it ends in takes nothing more.
    took_nearby: bool,
    /// The way round a join is made when either would do (automatic, or always left or right).
    side: Side,
    /// The object's mesh, unthinned, so a new path can sit on the surface. The drawing uses
    /// [`CrossingPaths::footprint`], which is thinned.
    surface: std::sync::Arc<Vec<f32>>,
    surface_for: String,
    /// A coarse 2D grid over `surface`, so sampling a point tests the triangles near it
    /// rather than all of them (a 787-path object is sampled hundreds of times a second).
    surface_grid: Option<SurfaceGrid>,
    /// How far each path sits above the surface (negative: under it), a path at a time, and
    /// when it was last worked out: the mesh is sampled at each path's middle, so this is done
    /// a few times a second at most, never every frame.
    sink: Vec<f32>,
    sink_at: f64,
    /// `Connect the roads` was pressed: the work needs the assets, so it is done after the
    /// window, where they are still at hand.
    link_now: bool,
    /// What the last `Connect the roads` did, a road end at a time: whether it was linked, and
    /// how, so a road that openOMSI will not join is said rather than silently missed.
    link_report: Vec<LinkNote>,
    /// The next path whose sink is worked out: the work is spread over frames, so hundreds of
    /// paths do not all sample the mesh in one.
    sink_next: usize,
    /// A path was picked on the map: the list is scrolled to it where it is out of sight.
    reveal: bool,
    /// Where the end being dragged has snapped to, in the object's frame, so the drawing can
    /// show it (None: not snapped).
    snap_mark: Option<DVec3>,
    /// The ends near the crossing that the 3D view draws - the roads' own lanes, and other
    /// objects' paths - with when they were gathered. The drawing snaps to them as the map
    /// does, and `lanes::near` is not cheap, so the list is kept for a quarter of a second
    /// rather than gathered every frame.
    snap_pool: Option<(f64, Vec<Joint>)>,
    /// The paths are shown on the map itself (the object in 3D) rather than drawn from above:
    /// the window keeps the properties, and the map keeps the crossing.
    view_3d: bool,
    /// The map's view is put on the crossing on the next frame (`Show on the map`).
    frame_on_map: bool,
    /// The file this window writes is already a copy the editor made (so it writes in place).
    copied: bool,
    /// How saving writes the file: in the object's own file (a `.bak` keeps the old one), or
    /// into a copy of the object of its own.
    save_mode: SaveMode,
    /// The window's close button was pressed with changes in it: the question is on screen
    /// (Save and close, Close without saving, Cancel).
    ask_close: bool,
    /// The undo and redo of the crossing's own edits, and the state the last record was taken
    /// of (the file is not in the map's history: it is not the map that changes).
    undo: Vec<Crossing>,
    redo: Vec<Crossing>,
    mark: Crossing,
    /// When the last record was taken (seconds of the interface's clock), so a drag of a
    /// number's arrows is one step, not thirty.
    last_push: f64,
    message: Option<(String, bool)>,
    /// The page shown: the paths, or the traffic light program (as OMSI's two editors).
    tab: Tab,
    /// The light and the phase picked in the light program, and the block edge being dragged.
    light: Option<usize>,
    phase: Option<usize>,
    edge: Option<(usize, usize)>,
    /// Pixels a second takes on the timeline.
    sec_px: f32,
    /// Whether the timeline follows the window's width (the whole cycle in view).
    sec_fit: bool,
    /// Crossing objects of the map, to pick from when nothing is selected.
    candidates: Vec<((i32, i32), i64, String)>,
    /// The room the drawing side was given, so a test can say it is not squeezed out.
    #[cfg(test)]
    last_canvas: Vec2,
    /// Where the drawing was laid out, so a test can press in it.
    #[cfg(test)]
    last_canvas_rect: Option<egui::Rect>,
    /// Where the picked path's numbers and the path list begin, so a test can say which comes
    /// first.
    #[cfg(test)]
    last_numbers_y: Option<f32>,
    #[cfg(test)]
    last_list_y: Option<f32>,
    /// Where the timeline was drawn, so a test can click a block in it.
    #[cfg(test)]
    last_timeline: Option<egui::Rect>,
    /// Where the window itself was drawn, so a test can say its body is not collapsed.
    #[cfg(test)]
    last_window: Option<egui::Rect>,
}

impl Default for CrossingPaths {
    fn default() -> Self {
        CrossingPaths {
            open: false,
            target: None,
            rel: String::new(),
            abs: Default::default(),
            bytes: Vec::new(),
            sheet: None,
            seen: Crossing::default(),
            map_dir: Default::default(),
            from_rel: String::new(),
            selected: None,
            multi: Vec::new(),
            anchor: None,
            drag: None,
            scale: 14.0,
            centre: DVec2::ZERO,
            fit: true,
            footprint: None,
            draw: false,
            draw_from: None,
            draw_from_z: 0.0,
            draw_join: None,
            from_nearby: false,
            complete_to: false,
            nearby: Vec::new(),
            nearby_own: 0,
            nearby_until: 0.0,
            nearby_key: (0, 0, usize::MAX),
            map_drag: None,
            map_drag_plane: None,
            rot_drag: None,
            took_nearby: false,
            side: Side::Auto,
            surface: std::sync::Arc::new(Vec::new()),
            surface_for: String::new(),
            surface_grid: None,
            sink: Vec::new(),
            sink_at: 0.0,
            link_now: false,
            link_report: Vec::new(),
            sink_next: 0,
            reveal: false,
            snap_mark: None,
            snap_pool: None,
            view_3d: false,
            frame_on_map: false,
            copied: false,
            save_mode: SaveMode::InPlace,
            ask_close: false,
            undo: Vec::new(),
            redo: Vec::new(),
            mark: Crossing::default(),
            last_push: 0.0,
            message: None,
            tab: Tab::Paths,
            light: None,
            phase: None,
            edge: None,
            sec_px: 14.0,
            sec_fit: true,
            candidates: Vec::new(),
            #[cfg(test)]
            last_canvas: Vec2::ZERO,
            #[cfg(test)]
            last_canvas_rect: None,
            #[cfg(test)]
            last_numbers_y: None,
            #[cfg(test)]
            last_list_y: None,
            #[cfg(test)]
            last_timeline: None,
            #[cfg(test)]
            last_window: None,
        }
    }
}

mod laying;
use laying::*;
mod view;

fn kind_color(kind: i32) -> Color32 {
    match kind {
        1 => FOOTWAY,
        2 => RAIL,
        _ => STREET,
    }
}

/// Which ways traffic may go on a path: along it (start to end) and/or against it. 0 is along,
/// 1 against, 2 both ways.
pub(crate) fn path_ways(direction: i32) -> (bool, bool) {
    match direction {
        1 => (false, true),
        2 => (true, true),
        _ => (true, false),
    }
}

fn kind_name(kind: i32) -> &'static str {
    match kind {
        1 => tr("Footway", "Тротуар"),
        2 => tr("Rail", "Рельсы"),
        _ => tr("Street", "Проезжая часть"),
    }
}

fn direction_name(d: i32) -> &'static str {
    match d {
        1 => tr("Against", "Против"),
        2 => tr("Both ways", "В обе стороны"),
        _ => tr("Along", "По направлению"),
    }
}

fn turn_name(t: i32) -> &'static str {
    match t {
        TURN_LEFT => tr("Left", "Налево"),
        TURN_RIGHT => tr("Right", "Направо"),
        _ => tr("None", "Нет"),
    }
}

/// What a `[phase]`'s state shows (the game's own groups).
fn aspect_name(state: i32) -> &'static str {
    match state {
        0..=2 => tr("Red", "Красный"),
        3..=5 => tr("Red and yellow", "Красный и жёлтый"),
        6 | 7 => tr("Green", "Зелёный"),
        8 => tr("Green and yellow", "Зелёный и жёлтый"),
        9..=11 => tr("Yellow", "Жёлтый"),
        _ => tr("Off", "Выключен"),
    }
}

/// The state's colour, as the crossing editor's timeline shows it.
fn aspect_color(state: i32) -> Color32 {
    match state {
        0..=2 => Color32::from_rgb(198, 56, 56),
        3..=5 => Color32::from_rgb(210, 146, 52),
        6 | 7 => Color32::from_rgb(62, 150, 74),
        8 => Color32::from_rgb(142, 168, 58),
        9..=11 => Color32::from_rgb(206, 192, 62),
        _ => Color32::from_rgb(70, 72, 70),
    }
}

/// The state as the game's own table writes it (`R` red, `Ro` red and yellow, `G` green,
/// `G+Y` green and yellow, `Y` yellow, `A` off, `B` blinking and `+A` with an arrow).
fn aspect_symbol(state: i32) -> &'static str {
    match state {
        0 => "R",
        1 => "R+B",
        2 => "R+P",
        3 => "Ro",
        4 => "Ro+B",
        5 => "Ro+P",
        6 => "G",
        7 => "G+B",
        8 => "G+Y",
        9 => "Y",
        10 => "Y+B",
        11 => "Y+P",
        _ => "A",
    }
}

/// Which page of the window is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Paths,
    Lights,
}

/// How Save writes the crossing: into the object's own `.sco` (keeping the old one as a
/// `.bak` beside it), or into a copy of the object the editor makes of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveMode {
    InPlace,
    Copy,
}

/// The timeline's room: what the row names take on the left, and the second marks on top.
const GUTTER: f32 = 118.0;
const HEAD: f32 = 18.0;
const ROW_H: f32 = 19.0;

fn unsaved_text() -> &'static str {
    tr("There are unsaved changes here: Save or Revert first", "Здесь есть несохранённые правки: сначала сохраните или отмените их")
}

impl CrossingPaths {
    /// Whether there are edits here not saved yet (they live in the window alone: the map
    /// itself is not marked changed by them).
    pub fn unsaved(&self) -> bool {
        self.sheet.as_ref().is_some_and(|s| s.crossing != self.seen)
    }

    /// The map is about to be left (closed, another opened, the program ended). False when
    /// there are edits here not saved: the window asks about them first, and the map stays.
    pub fn may_leave_map(&mut self) -> bool {
        if !self.unsaved() {
            return true;
        }
        self.open = true;
        self.ask_close = true;
        false
    }

    /// The map the crossing was opened on is gone: the window goes with it (left open, it
    /// would show that crossing's paths over whatever object of the next map has its tile and
    /// IDCode, and work on that object).
    pub fn map_gone(&mut self) {
        self.discard();
    }

    /// Whether the paths are shown - and worked on - on the map itself: the crossing object in
    /// 3D, with the paths laid over it.
    pub fn on_map(&self) -> bool {
        self.open && self.view_3d && self.tab == Tab::Paths && self.sheet.is_some()
    }

    /// The object the crossing belongs to.
    pub fn object(&self) -> Option<Sel> {
        self.target
    }

    /// The path picked here (the map draws it picked too, when the paths are shown there).
    #[cfg(test)]
    pub fn picked(&self) -> Option<usize> {
        self.selected
    }

    /// Every path picked: the first one, then the others added with Ctrl+click. The list and the
    /// map draw them all, and the shared properties can be set on all of them at once.
    pub fn selection(&self) -> Vec<usize> {
        let Some(first) = self.selected else { return Vec::new() };
        let mut out = Vec::with_capacity(self.multi.len() + 1);
        out.push(first);
        for i in &self.multi {
            if !out.contains(i) {
                out.push(*i);
            }
        }
        out
    }

    /// Whether path `i` is one of the picked ones.
    fn is_picked(&self, i: usize) -> bool {
        self.selected == Some(i) || self.multi.contains(&i)
    }

    /// Pick path `i`. `add`: keep what was picked (Ctrl+click toggles it); `run`: take everything
    /// from the pick before it up to `i` (Shift+click, as a file list does).
    fn pick_path(&mut self, i: usize, add: bool, run: bool) {
        if run && let Some(from) = self.anchor.or(self.selected) {
            let (lo, hi) = if from <= i { (from, i) } else { (i, from) };
            self.selected = Some(i);
            self.multi = (lo..=hi).filter(|q| *q != i).collect();
            return;
        }
        if add {
            if self.selected == Some(i) {
                // (the one being edited cannot simply be unpicked: another takes its place)
                let next = self.multi.first().copied();
                self.selected = next;
                self.multi.retain(|q| *q != i && Some(*q) != next);
            } else if self.multi.contains(&i) {
                self.multi.retain(|q| *q != i);
            } else {
                self.multi.push(i);
            }
            self.anchor = Some(i);
            return;
        }
        self.selected = Some(i);
        self.multi.clear();
        self.anchor = Some(i);
    }

    /// One path picked again, the others dropped: what a structural change leaves behind.
    fn pick_only(&mut self, i: usize) {
        self.selected = Some(i);
        self.multi.clear();
        self.anchor = Some(i);
    }

    /// Run `f` with the sheet back in `self`. The window draws with the sheet taken out of
    /// `self`, to hand it to the drawing beside `&mut self`, and what reads `self.sheet` from
    /// there - an undo step, the bin, a join to a nearby end - would find nothing.
    fn with_sheet<R>(&mut self, sheet: &mut Sheet, f: impl FnOnce(&mut Self) -> R) -> R {
        self.sheet = Some(sheet.clone());
        let r = f(self);
        if let Some(s) = self.sheet.take() {
            *sheet = s;
        }
        r
    }

    /// One of the two nearby-path modes is on (what the drawing asks: the sheet is out of
    /// `self` while it draws).
    fn nearby_mode(&self) -> bool {
        self.open && (self.from_nearby || self.complete_to)
    }

    /// Forget what was being done to the crossing that was open: the picks, a drag, a rotation
    /// being split into pieces. Another crossing - or this one put back as it was - has other
    /// paths under those indices.
    fn forget_gestures(&mut self) {
        self.multi.clear();
        self.anchor = self.selected;
        self.drag = None;
        self.map_drag = None;
        self.map_drag_plane = None;
        self.draw_from = None;
        self.edge = None;
        self.rot_drag = None;
        self.took_nearby = false;
    }

    /// A click on the map picks a path: false when nothing of the crossing is at that point.
    /// `add` keeps what was picked (Ctrl), as clicking a list row does.
    pub fn select_on_map(&mut self, hit: Option<usize>, add: bool) -> bool {
        let Some(i) = hit else { return false };
        if !self.on_map() || self.sheet.as_ref().is_none_or(|s| i >= s.crossing.paths.len()) {
            return false;
        }
        self.pick_path(i, add, false);
        self.reveal = true;
        true
    }

    /// The paths' sampled points in the object's own frame, a path at a time, for taking one
    /// with the mouse on the map.
    pub fn map_paths(&self) -> Vec<(usize, Vec<DVec3>)> {
        let Some(sheet) = self.sheet.as_ref() else { return Vec::new() };
        sheet.crossing.paths.iter().enumerate().map(|(i, p)| (i, p.points(0.5))).collect()
    }

    /// Path `i`'s end (`at_end`) as a joint: where it is, and the way this path runs away from
    /// it, so another path put there meets it smoothly rather than only at the point.
    pub fn joint_at(&self, i: usize, at_end: bool) -> Option<Joint> {
        let sheet = self.sheet.as_ref()?;
        let p = sheet.crossing.paths.get(i)?;
        let c = p.curve();
        let (pos, heading, slope) = if at_end {
            (p.end(), crate::roads::norm_deg(c.heading_at(c.length.max(0.0)) + 180.0), p.slope_end())
        } else {
            (p.start(), crate::roads::norm_deg(c.heading_at(0.0)), p.slope_start())
        };
        let geom = if at_end { c.heading_at(c.length.max(0.0)) } else { c.heading_at(0.0) };
        Some(Joint { pos, heading, slope, flow: outward_flow(p.direction(), at_end), dir: p.direction(), travel: p.travel_at(at_end), geom, kind: p.kind() })
    }

    // ---------------------------------------------------------------- undo

    /// Record the crossing as it was, before a change: what Ctrl+Z goes back to. Taking the
    /// record twice with nothing changed between adds nothing.
    pub fn push_undo(&mut self) {
        let Some(sheet) = self.sheet.as_ref() else { return };
        let before = sheet.crossing.clone();
        if self.undo.last() != Some(&before) {
            self.undo.push(before.clone());
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.mark = before;
    }

    /// A record of the crossing as it is now, when it has changed and no drag is under way:
    /// a burst of changes to one number is one step, not thirty.
    fn checkpoint(&mut self, now: f64) {
        if self.drag.is_some() || self.map_drag.is_some() || self.draw_from.is_some() || self.edge.is_some() {
            return;
        }
        let Some(sheet) = self.sheet.as_ref() else { return };
        let after = sheet.crossing.clone();
        if after == self.mark {
            return;
        }
        if now - self.last_push < 0.7 {
            // (the same burst: the state before it is already recorded, only the mark moves)
            self.mark = after;
            return;
        }
        let before = std::mem::replace(&mut self.mark, after);
        if self.undo.last() != Some(&before) {
            self.undo.push(before);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_push = now;
    }

    /// Ctrl+Z: the crossing goes back a step. False when there is nothing to go back to (the
    /// key does nothing more then: the map is held while a crossing is open).
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        let Some(sheet) = self.sheet.as_ref() else { return false };
        self.redo.push(sheet.crossing.clone());
        if let Some(sheet) = self.sheet.as_mut() {
            sheet.crossing = prev.clone();
        }
        self.mark = prev;
        self.last_push = 0.0;
        self.fix_picks();
        true
    }

    /// Ctrl+Y: a step taken back is taken again.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        if let Some(sheet) = self.sheet.as_mut() {
            self.undo.push(sheet.crossing.clone());
            sheet.crossing = next.clone();
        }
        self.mark = next;
        self.last_push = 0.0;
        self.fix_picks();
        true
    }

    /// `N`: a path carried on from the picked one, as the "+" button adds it. False when
    /// there is no crossing open to add it to.
    pub fn continue_path(&mut self) -> bool {
        let count = self.sheet.as_ref().map(|s| s.crossing.paths.len()).unwrap_or(0);
        if count == 0 && self.selected.is_none() {
            return false;
        }
        self.push_undo();
        let at = {
            let Some(sheet) = self.sheet.as_mut() else { return false };
            continue_path(&mut sheet.crossing, self.selected)
        };
        // (the new end sits on the deck; both slopes become that one grade)
        let z = at.and_then(|i| {
            let end = self.sheet.as_ref()?.crossing.paths.get(i)?.end().truncate();
            self.surface_height(end)
        });
        if let (Some(i), Some(z)) = (at, z) {
            if let Some(p) = self.sheet.as_mut().and_then(|s| s.crossing.paths.get_mut(i)) {
                set_end_height(p, z);
            }
        }
        if let Some(i) = at {
            self.pick_only(i);
        }
        self.reveal = true;
        true
    }

    /// Whether the next click on a nearby path's end is to start a new path there, or to carry
    /// the picked one on to it.
    pub fn wants_nearby(&self) -> bool {
        self.open && (self.from_nearby || self.complete_to) && self.sheet.is_some()
    }

    /// Whether the picked path is the one being carried on to a nearby end.
    pub fn completing(&self) -> bool {
        self.complete_to && self.open && self.sheet.is_some()
    }

    /// The click on a nearby end, doing whichever of the two modes is on.
    pub fn take_nearby(&mut self, j: Joint) -> Option<usize> {
        if self.complete_to {
            self.complete_to_joint(j)
        } else {
            self.start_from_joint(j)
        }
    }

    /// `Complete to`: carry the picked path on to a nearby path's end. The picked path is not
    /// touched - its end, its way there and its rise stay as they are - and the pieces that
    /// join it to the other end are added after it.
    ///
    /// One piece only when one arc can leave in the picked path's way and arrive in the
    /// other's; otherwise the join is several forward pieces, rather than turning the picked
    /// path's way out of its end to make a single piece fit.
    pub fn complete_to_joint(&mut self, j: Joint) -> Option<usize> {
        if !self.completing() {
            return None;
        }
        let Some(i) = self.selected else { return None };
        let surface = std::sync::Arc::clone(&self.surface);
        let Some(sheet) = self.sheet.as_ref() else { return None };
        let p = sheet.crossing.paths.get(i)?.clone();
        let c = p.curve();
        let a = p.end();
        // (the way the picked path runs on past its end, and the rise it has there)
        let h_a = crate::roads::norm_deg(c.heading_at(c.length.max(0.0)));
        let s_a = p.slope_end();
        let b = j.pos;
        // (the way the join has to arrive: along the other path's own geometry at that end,
        // which is exactly the rotate its start/end row shows. `heading` is into the body, so
        // at a path's end it is the other way round - arriving on it left the last piece 180°
        // out)
        let h_b = crate::roads::norm_deg(j.geom);
        let s_b = j.slope;
        let delta = b.truncate() - a.truncate();
        let chord = delta.length();
        if chord > FAR_JOIN {
            return None;
        }
        // (the end is already at the joint - within a hand's reach: nothing to lay between them.
        // The picked path's end is put on the joint instead of leaving the click doing nothing,
        // which is what a dot right beside the end looked like: it did not answer at all)
        if chord < 0.25 {
            self.push_undo();
            let Some(sheet) = self.sheet.as_mut() else { return None };
            join_end(&mut sheet.crossing, i, j);
            self.reveal = true;
            return Some(i);
        }
        let phi = crate::roads::heading_of(delta);
        let same = |x: f64, y: f64| ((x - y).rem_euclid(360.0)).min((y - x).rem_euclid(360.0)) < 1.0;
        let mut template = p.clone();
        template.blocks.clear();
        template.crossing_problem = false;
        // (several pieces as soon as one arc cannot meet both ways: the picked path's way out
        // of its end is not turned to make a single piece fit)
        let segs = if same(h_a, phi) && same(h_a, h_b) {
            vec![crate::roads::Seg { start: a.truncate(), heading: h_a, length: chord, radius: 0.0 }]
        } else {
            connect_segs(a.truncate(), h_a, b.truncate(), h_b, self.side)
        };
        // (a join that could not be planned at all is still closed with one straight to the
        // point: a click that answers with nothing at all is worse than a plain piece)
        let segs = if segs.is_empty() {
            vec![crate::roads::Seg { start: a.truncate(), heading: phi, length: chord, radius: 0.0 }]
        } else {
            segs
        };
        let mut made = lay_join(&template, a, s_a, &segs, PieceEnd::At { z: b.z, slope: s_b }, false, &surface);
        // (the join is checked on what came out, not trusted: a last piece a few degrees or a
        // couple of centimetres off does not line up with the next segment's rotate, and that
        // is what a misaligned crossing is. A retry forces the arrival - a biarc has an answer
        // for any pair of ends - and if even that misses, nothing is added: one piece fewer is
        // better than a line that does not meet the one it joins)
        let lands = |q: &Path| -> bool {
            let c = q.curve();
            let h = c.heading_at(c.length.max(0.0));
            ang_delta(h, h_b).abs() <= 0.5 && (q.end().z - b.z).abs() <= 0.02
        };
        if made.last().is_none_or(|q| !lands(q)) {
            let miss = made.last().map(|q| {
                let c = q.curve();
                (ang_delta(c.heading_at(c.length.max(0.0)), h_b), q.end().z - b.z)
            });
            log::debug!("complete to: the join missed by {miss:?} (degrees, metres); forcing its arrival");
            let forced = forced_join(a.truncate(), h_a, b.truncate(), h_b, self.side)
                .or_else(|| forced_join(a.truncate(), h_a, b.truncate(), h_b, Side::Auto));
            if let Some(forced) = forced {
                made = lay_join(&template, a, s_a, &forced, PieceEnd::At { z: b.z, slope: s_b }, false, &surface);
            }
            if made.last().is_none_or(|q| !lands(q)) {
                log::debug!("complete to: nothing arrives on {h_b:.1}° and {:.2} m; the crossing is left as it was", b.z);
                return None;
            }
        }
        self.push_undo();
        let Some(sheet) = self.sheet.as_mut() else { return None };
        let mut last = None;
        for q in made {
            sheet.crossing.paths.push(q);
            last = Some(sheet.crossing.paths.len() - 1);
        }
        if let Some(i) = last {
            self.pick_only(i);
        }
        self.reveal = true;
        // (the mode stays on, and its green ends stay drawn: carrying several paths on is the
        // usual thing, and the circles vanishing after the first join looked like a fault)
        self.from_nearby = false;
        last
    }

    /// The nearby ends a new path can be started from, in the object's own frame.
    pub fn neighbours(&self) -> &[Joint] {
        &self.nearby
    }

    /// How many of [`CrossingPaths::neighbours`] are this crossing's own ends. They are the
    /// first ones; the rest are other objects and the roads.
    pub fn nearby_own(&self) -> usize {
        self.nearby_own.min(self.nearby.len())
    }

    /// Turn the picking of a nearby end on and off (`Start from a nearby path`).
    pub fn set_from_nearby(&mut self, on: bool) {
        self.from_nearby = on;
        if on {
            self.complete_to = false;
        }
        if !on {
            self.nearby.clear();
            self.nearby_own = 0;
        } else {
            // (the drawing is brought to take them in: they lie further out than the crossing)
            self.fit = true;
            self.nearby_until = 0.0;
        }
    }

    /// The way round a join is to be made: automatic, or always left or right.
    pub fn set_side(&mut self, side: Side) {
        self.side = side;
    }

    /// Which way round joins are made here.
    #[cfg(test)]
    pub fn side(&self) -> Side {
        self.side
    }

    /// The height of whatever a point of the object's frame sits on: the object's own mesh
    /// where it has one, else the road or ground of the map under it (the top of the nearest
    /// lane's points). This is what a dragged end is seated on, so a path dragged off the
    /// object still lies on the road rather than floating where its height was.
    pub fn deck_at(&self, ed: &mut Editor, mut assets: Option<&mut Assets>, local: DVec2) -> Option<f64> {
        if let Some(z) = self.surface_height(local) {
            return Some(z);
        }
        let Sel::Object(k, id) = self.target? else { return None };
        let doc = ed.doc.as_ref()?;
        let o = doc.object(k, id)?;
        let file = o.file.clone();
        let abs = assets.as_deref_mut().and_then(|a| a.object(&file)).map(|m| m.abs_height).unwrap_or(true);
        let world = doc.object_world(k, o, abs);
        let m = crate::render::object_matrix(DVec3::ZERO, o.rot);
        let at = world + m.transform_point3(DVec3::new(local.x, local.y, 0.0).as_vec3()).as_dvec3();
        let mut z = None;
        if let Some(assets) = assets {
            let (lanes, _) = crate::lanes::near_skipping(doc, assets, at.truncate(), 8.0, Some((k, id)));
            for l in &lanes {
                for p in &l.pts {
                    if (p.truncate() - at.truncate()).length() <= 5.0 {
                        // (the highest lane there: where a wheel would rest)
                        z = Some(z.map_or(p.z, |b: f64| b.max(p.z)));
                    }
                }
            }
        }
        let z = z.unwrap_or_else(|| doc.ground(at.truncate()));
        let back = m.inverse().transform_point3((DVec3::new(at.x, at.y, z) - world).as_vec3());
        Some(back.z as f64)
    }

    /// Delete the picked paths, as the list's bin does. True when at least one was taken out
    /// (one step back for Ctrl+Z, the pick moved to a path that is still there).
    pub fn delete_picked(&mut self) -> bool {
        let Some(sheet) = self.sheet.as_ref() else { return false };
        let n = sheet.crossing.paths.len();
        let mut gone: Vec<usize> = self.selection().into_iter().filter(|i| *i < n).collect();
        if gone.is_empty() {
            return false;
        }
        gone.sort_unstable();
        self.push_undo();
        let Some(sheet) = self.sheet.as_mut() else { return false };
        // (from the back, so the indices still to come do not shift under the cut)
        for i in gone.iter().rev() {
            sheet.crossing.remove_path(*i);
        }
        let left = sheet.crossing.paths.len();
        self.selected = if left == 0 { None } else { Some(gone[0].min(left - 1)) };
        self.multi.clear();
        self.anchor = self.selected;
        self.drag = None;
        self.rot_drag = None;
        true
    }

    /// Cut the picked path in two at its middle, as the map's roads are cut: each half can then
    /// be turned and given a rotate of its own. True when a path was cut (the second piece is
    /// the one picked afterwards). Only one path at a time: two halves of several paths at once
    /// would be a jumble of indices for nothing.
    pub fn split_picked(&mut self) -> bool {
        if !self.multi.is_empty() {
            return false;
        }
        let Some(i) = self.selected else { return false };
        let Some(sheet) = self.sheet.as_ref() else { return false };
        // (nothing is recorded until the cut is known to be possible: a path too short to split
        // would otherwise leave an empty step for Ctrl+Z)
        if !sheet.crossing.paths.get(i).is_some_and(|p| p.length() > 0.2) {
            return false;
        }
        self.push_undo();
        let Some(sheet) = self.sheet.as_mut() else { return false };
        let Some(at) = split_path(&mut sheet.crossing, i, 0.5) else { return false };
        self.pick_only(at);
        self.reveal = true;
        self.drag = None;
        self.rot_drag = None;
        true
    }

    /// `Connect the roads`: line the crossing's ends up with the road lanes round it, so
    /// openOMSI joins them. Its rule is geometric - same kind, within [`LINK_TOLERANCE`]
    /// horizontally, [`LINK_RISE`] in height and [`LINK_ANGLE`] of heading - and it never reads
    /// `[splinehelper]`, so the helper points alone do not make a road drive through.
    ///
    /// True when at least one road end was linked; what happened to every one of them is kept
    /// in `link_report` for the panel.
    pub fn link_roads(&mut self, ed: &mut Editor, mut assets: Option<&mut Assets>) -> bool {
        let Some(Sel::Object(k, id)) = self.target else { return false };
        let Some(doc) = ed.doc.as_ref() else { return false };
        let Some(o) = doc.object(k, id) else { return false };
        let (file, rot) = (o.file.clone(), o.rot);
        let abs = assets.as_deref_mut().and_then(|a| a.object(&file)).map(|m| m.abs_height).unwrap_or(true);
        let world = doc.object_world(k, o, abs);
        let m = crate::render::object_matrix(DVec3::ZERO, rot);
        // (the roads come up to the crossing's edge: a lane further out than this is passing
        // it, not ending at it)
        let reach = (self.span() * 0.6 + 50.0).clamp(40.0, 3500.0);
        let Some(assets) = assets else { return false };
        let (lanes, ends) = crate::lanes::near_skipping(doc, assets, world.truncate(), reach, Some((k, id)));
        let roads = road_lane_ends(&lanes, &ends, world, &m, rot[0], doc);
        if roads.is_empty() {
            self.link_report.clear();
            return false;
        }
        let tris = std::sync::Arc::clone(&self.surface);
        let side = self.side;
        self.push_undo();
        let notes = {
            let Some(sheet) = self.sheet.as_mut() else { return false };
            let notes = link_crossing(&mut sheet.crossing, &roads, &tris, side);
            // (a `[splinehelper]` on each link, naming the road there: the game snaps its
            // splines onto the object by it. openOMSI does not read it at all - its lanes meet
            // by geometry - so this is written for the game, and one is only added where
            // there is not already one)
            for n in &notes {
                let Some(h) = helper_for(n) else { continue };
                if sheet.crossing.helpers.iter().any(|q| (q.local().truncate() - h.local().truncate()).length() < 0.5) {
                    continue;
                }
                sheet.crossing.helpers.push(h);
            }
            notes
        };
        let ok = notes.iter().any(|n| n.ok);
        self.link_report = notes;
        self.from_nearby = false;
        self.complete_to = false;
        self.nearby.clear();
        self.nearby_own = 0;
        ok
    }

    /// Turn `Complete to a nearby path` on and off.
    pub fn set_complete_to(&mut self, on: bool) {
        self.complete_to = on;
        if on {
            self.from_nearby = false;
            self.fit = true;
        }
        if !on {
            self.nearby.clear();
            self.nearby_own = 0;
        } else {
            self.nearby_until = 0.0;
        }
    }

    /// The nearby ends a new path can be started from, gathered from the lanes round the
    /// crossing (other objects', and the roads' own).
    /// The ends of the paths near the crossing - other objects', and the roads' own lanes -
    /// with the way each runs away from it, all in the object's own frame (which is what the
    /// drawing and a new path are written in).
    fn gather_nearby(&self, ed: &mut Editor, assets: Option<&mut Assets>) -> Vec<Joint> {
        let mut out = Vec::new();
        // (the crossing's own ends first, and on their own: they need no assets, and when the
        // assets were not at hand the whole list came back empty - the green circles vanished)
        if let Some(sheet) = self.sheet.as_ref() {
            for (i, _q) in sheet.crossing.paths.iter().enumerate() {
                if Some(i) == self.selected {
                    continue;
                }
                if let Some(j) = self.joint_at(i, true) {
                    out.push(j);
                }
                if let Some(j) = self.joint_at(i, false) {
                    out.push(j);
                }
            }
        }
        let (Some(Sel::Object(k, id)), Some(doc), Some(assets)) = (self.target, ed.doc.as_ref(), assets) else { return out };
        let Some(o) = doc.object(k, id) else { return out };
        let (file, rot) = (o.file.clone(), o.rot);
        let abs = assets.object(&file).map(|m| m.abs_height).unwrap_or(true);
        let world = doc.object_world(k, o, abs);
        let m = crate::render::object_matrix(DVec3::ZERO, rot);
        let inv = m.inverse();
        // (the same reach the 3D view draws: a shorter one left green circles on the map
        // that no click could take, because they were never in this list)
        let mut max_ext: f64 = 0.0;
        if let Some(sheet) = self.sheet.as_ref() {
            for p in &sheet.crossing.paths {
                max_ext = max_ext.max(p.start().truncate().length()).max(p.end().truncate().length());
            }
        }
        if let Some((_, _, b)) = &self.footprint {
            max_ext = max_ext.max(b[0].abs().max(b[2].abs()).max(b[1].abs().max(b[3].abs())));
        }
        let reach = ed.neighbour_reach().max(max_ext + 300.0).clamp(300.0, 3500.0);
        // (ends only: the lines between them are already drawn, and laying every one out
        // again just to find its two ends was the stall)
        let tips = crate::lanes::tips_skipping(doc, assets, world.truncate(), reach, Some((k, id)));
        for t in &tips {
            let along = t.along;
            let len = along.truncate().length().max(1e-6);
            let local = inv.transform_point3((t.pos - world).as_vec3()).as_dvec3();
            // (the object's turn is taken out of the lane's headings, the path being
            // written in the object's frame)
            let geom = crate::roads::norm_deg(crate::roads::heading_of(along.truncate()) - rot[0]);
            // (into the lane's own body from this end, as the crossing's own ends have it.
            // At the far end the geometry runs out of the lane, so heading is turned about)
            let heading = if t.at_end { crate::roads::norm_deg(geom + 180.0) } else { geom };
            let travel = if t.direction == 1 { crate::roads::norm_deg(geom + 180.0) } else { geom };
            out.push(Joint { pos: local, heading, slope: along.z / len, flow: crate::crossing_edit::outward_flow(t.direction, t.at_end), dir: t.direction, travel, geom, kind: t.kind });
        }
        log::trace!("crossing nearby: {} ends within {reach} m", out.len());
        out
    }

    /// Start a new path from a nearby path's end: it leaves in that path's way, at its rise,
    /// ten metres long (its numbers are there to be changed after). Its traffic direction is
    /// set from the way the other path is driven, compared with the new path's own geometry, so
    /// it points the same way the lane does rather than backwards.
    pub fn start_from_joint(&mut self, j: Joint) -> Option<usize> {
        if !self.wants_nearby() {
            return None;
        }
        // (a joint in another frame - the map's rather than the object's - is not one to start
        // from: no crossing is ten kilometres across)
        if !j.pos.is_finite() || j.pos.truncate().length() > FAR_JOIN {
            log::warn!("start from a joint {:.0} m from the object: left alone", j.pos.truncate().length());
            return None;
        }
        self.push_undo();
        let mut p = Path::default();
        p.v[0] = j.pos.x as f32;
        p.v[1] = j.pos.y as f32;
        p.v[2] = j.pos.z as f32;
        p.v[3] = j.outward() as f32;
        p.v[4] = 0.0;
        p.v[5] = 10.0;
        p.v[6] = j.slope as f32;
        p.v[7] = j.slope as f32;
        p.v[10] = j.direction_for(j.outward()) as f32;
        // (the same kind as the path it leaves: a footway started from a footway, not a street)
        p.v[8] = j.kind as f32;
        let at = {
            let Some(sheet) = self.sheet.as_mut() else { return None };
            sheet.crossing.paths.push(p);
            sheet.crossing.paths.len() - 1
        };
        let z = self.sheet.as_ref().and_then(|s| s.crossing.paths.get(at)).and_then(|p| self.surface_height(p.end().truncate()));
        if let Some(z) = z {
            if let Some(p) = self.sheet.as_mut().and_then(|s| s.crossing.paths.get_mut(at)) {
                set_end_height(p, z);
            }
        }
        self.pick_only(at);
        self.reveal = true;
        self.from_nearby = false;
        self.nearby.clear();
        self.nearby_own = 0;
        self.nearby_until = 0.0;
        Some(at)
    }

    /// The picks that a step back may have taken the ground from (a path or light number
    /// past the end).
    fn fix_picks(&mut self) {
        let Some(sheet) = self.sheet.as_ref() else { return };
        let (paths, lights) = (sheet.crossing.paths.len(), sheet.crossing.lights.len());
        if self.selected.is_some_and(|i| i >= paths) {
            self.selected = paths.checked_sub(1);
        }
        // (the extra picks follow whatever the sheet has now: a path that is no longer there
        // cannot stay picked)
        let before = self.multi.len();
        self.multi.retain(|i| *i < paths);
        if self.multi.len() != before {
            self.anchor = self.selected;
        }
        if self.light.is_some_and(|i| i >= lights) {
            self.light = lights.checked_sub(1);
            self.phase = None;
        }
        if let (Some(l), Some(p)) = (self.light, self.phase) {
            if sheet.crossing.lights.get(l).is_none_or(|x| p >= x.phases.len()) {
                self.phase = None;
            }
        }
        if self.anchor.is_some_and(|a| a >= paths) {
            self.anchor = self.selected;
        }
        self.drag = None;
        self.map_drag = None;
        self.map_drag_plane = None;
        self.draw_from = None;
        self.edge = None;
        // (a rotation being split into pieces names the path it began on: after an undo that
        // may be another path, and putting its pieces back would take real paths away)
        self.rot_drag = None;
    }

    /// How far the paths reach, in metres: the width of the view that frames them all.
    pub fn span(&self) -> f64 {
        let ends = self.map_ends();
        let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for (_, _, p) in &ends {
            lo = lo.min(p.truncate());
            hi = hi.max(p.truncate());
        }
        if let Some((_, _, b)) = &self.footprint {
            if b[2] > b[0] && b[3] > b[1] {
                lo = lo.min(DVec2::new(b[0], b[1]));
                hi = hi.max(DVec2::new(b[2], b[3]));
            }
        }
        if lo.x > hi.x {
            return 30.0;
        }
        (hi - lo).length().clamp(6.0, 4000.0)
    }

    /// The ends of the paths, three numbers each in the object's own frame (x, y, z and
    /// whether it is the far end), for taking one with the mouse on the map.
    pub fn map_ends(&self) -> Vec<(usize, bool, DVec3)> {
        let Some(sheet) = self.sheet.as_ref() else { return Vec::new() };
        sheet
            .crossing
            .paths
            .iter()
            .enumerate()
            .flat_map(|(i, p)| [(i, true, p.end()), (i, false, p.start())])
            .collect()
    }

    /// Take the end of a path the map's click found, to drag it there: false when there is
    /// nothing of that path to take.
    pub fn take_map_end(&mut self, hit: Option<(usize, bool)>) -> bool {
        let Some((i, at_end)) = hit else { return false };
        if !self.on_map() || self.sheet.as_ref().is_none_or(|s| i >= s.crossing.paths.len()) {
            return false;
        }
        self.pick_only(i);
        self.map_drag = Some((i, at_end));
        self.rot_drag = None;
        // (a new grab is judged on this end's own height, not the one a previous drag locked)
        self.map_drag_plane = None;
        true
    }

    /// The world height a map drag keeps the cursor's ray on. The first call locks it.
    pub fn map_drag_plane(&mut self, z: f64) -> f64 {
        *self.map_drag_plane.get_or_insert(z)
    }

    /// The end the map is dragging, and that it is let go.
    pub fn map_dragging(&self) -> Option<(usize, bool)> {
        self.map_drag
    }

    pub fn let_go(&mut self) {
        self.map_drag = None;
        self.map_drag_plane = None;
    }

    /// Drag the end the map took to this point of the object's frame, as the drawing in the
    /// window does. `joint` is the end it has snapped onto, when it has.
    ///
    /// This only ever moves the one path: an end is not split into pieces to reach a point.
    /// Pieces belong to a join (`Complete to a nearby path`), where a path has to leave in one
    /// way and arrive in another. A drag that split instead piled pieces on top of each other
    /// and turned little circles.
    pub fn drag_map_end(&mut self, at: DVec3, joint: Option<Joint>, hint: Option<f64>) -> bool {
        let Some((i, at_end)) = self.map_drag else { return false };
        if self.sheet.as_ref().is_none_or(|s| i >= s.crossing.paths.len()) {
            self.map_drag = None;
            self.map_drag_plane = None;
            return false;
        }
        let tris = std::sync::Arc::clone(&self.surface);
        let Some(sheet) = self.sheet.as_mut() else { return false };
        match joint {
            Some(j) if at_end => join_end(&mut sheet.crossing, i, j),
            Some(j) => join_start(&mut sheet.crossing, i, j),
            None => move_end_on_surface(&mut sheet.crossing, i, at_end, at.truncate(), &tris, hint),
        }
        true
    }

    /// Open on the selected object, or on a crossing picked from the map's list.
    pub fn request(&mut self, ed: &mut Editor, roots: &Roots, lib: &Library) {
        // (what is being edited is not dropped for another object, nor read again from the
        // file when the same one is asked for: that dropped the edits and their undo)
        if self.unsaved() {
            self.open = true;
            if !matches!((ed.selected, self.target), (Some(a), Some(b)) if a == b) {
                self.message = Some((unsaved_text().into(), true));
            }
            return;
        }
        self.sheet = None;
        if let Some(Sel::Object(k, id)) = ed.selected {
            if self.open_on(ed, roots, k, id) {
                self.open = true;
                return;
            }
        }
        self.candidates.clear();
        if let Some(doc) = ed.doc.as_ref() {
            for (k, t) in &doc.tiles {
                for o in &t.tile.objects {
                    if self.candidates.len() >= 300 {
                        break;
                    }
                    // (only an object with `[path]`s is a crossing: the catalogue puts every
                    // signal head and every light program in Junctions, and none of those has
                    // a path of its own - the list was mostly red lights)
                    if is_crossing(lib, &o.file) {
                        self.candidates.push((*k, o.id, o.file.clone()));
                    }
                }
            }
        }
        self.open = true;
        log::info!("crossing editor: {} crossings on the map to pick from", self.candidates.len());
        if self.message.is_none() {
            self.message = Some((tr("Select a crossing object, or pick one of these", "Выберите объект перекрёстка или возьмите один из этих").into(), false));
        }
    }

    /// Which page the window shows when it opens (checks of the light program's page).
    pub fn open_page(&mut self, lights: bool) {
        self.tab = if lights { Tab::Lights } else { Tab::Paths };
    }

    /// Show the paths on the map itself, framed on the crossing (a check run of the 3D view).
    pub fn show_on_map(&mut self) {
        self.tab = Tab::Paths;
        self.view_3d = true;
        self.frame_on_map = true;
    }

    /// Whether a crossing is open (a check run says so before it asks for the map's list).
    pub fn has_sheet(&self) -> bool {
        self.sheet.is_some()
    }

    /// Close the window and drop what is in it: the file stays as it was (nothing was written
    /// until Save). The next opening reads it again.
    fn discard(&mut self) {
        if let Some(sheet) = self.sheet.as_mut() {
            sheet.crossing = self.seen.clone();
        }
        self.ask_close = false;
        self.open = false;
        self.sheet = None;
        self.message = None;
        self.selected = None;
        self.forget_gestures();
        self.footprint = None;
        self.snap_pool = None;
    }

    /// Open the first crossing of the map's own list (a check run, with no one to pick one).
    pub fn open_first_candidate(&mut self, ed: &mut Editor, roots: &Roots) -> bool {
        let Some((k, id)) = self.candidates.first().map(|(k, id, _)| (*k, *id)) else { return false };
        self.open_on(ed, roots, k, id)
    }

    /// Read the object's `.sco` for editing. False (and a message) when it cannot be read, or
    /// when its paths are in a file of their own. An object with no path at all opens with an
    /// empty list: the first one is drawn or started there.
    fn open_on(&mut self, ed: &Editor, roots: &Roots, k: (i32, i32), id: i64) -> bool {
        let Some(doc) = ed.doc.as_ref() else { return false };
        let Some(o) = doc.object(k, id) else { return false };
        let rel = o.file.clone();
        if let Some(why) = crossing_edit::why_not(roots, &rel) {
            log::info!("crossing editor: {rel} cannot be edited: {why}");
            self.message = Some((format!("{}: {}", &rel, why), true));
            self.sheet = None;
            return false;
        }
        match crossing_edit::open(roots, &rel) {
            Ok((abs, bytes, sheet)) => {
                self.copied = sidecar(&abs).is_file();
                self.target = Some(Sel::Object(k, id));
                // (another object's ends are not this one's: the pool is gathered afresh)
                self.snap_pool = None;
                self.map_dir = doc.dir.clone();
                self.from_rel = rel.clone();
                self.rel = rel;
                self.abs = abs;
                self.bytes = bytes;
                self.seen = sheet.crossing.clone();
                self.selected = (!sheet.crossing.paths.is_empty()).then_some(0);
                self.mark = sheet.crossing.clone();
                self.undo.clear();
                self.redo.clear();
                self.last_push = 0.0;
                self.save_mode = SaveMode::InPlace;
                self.sheet = Some(sheet);
                self.fit = true;
                self.forget_gestures();
                self.footprint = None;
                self.message = None;
                // (nor is what was said of the last one, or a mode armed on it: the next click
                // would else start or finish a path on this one)
                self.link_report.clear();
                self.from_nearby = false;
                self.complete_to = false;
                self.nearby.clear();
                self.sink.clear();
                self.sink_next = 0;
                true
            }
            Err(e) => {
                log::info!("crossing editor: {rel} cannot be read: {e}");
                self.message = Some((e.to_string(), true));
                self.sheet = None;
                false
            }
        }
    }

    /// The window.
    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor, lib: &Library, roots: Option<&Roots>, assets: Option<&mut Assets>, actions: &mut Vec<crate::ui::Action>) {
        let _ = lib;
        if !self.open {
            if ed.crossing_draft.is_some() {
                ed.crossing_draft = None;
            }
            if !ed.crossing_selected.is_empty() {
                ed.crossing_selected.clear();
            }
            ed.crossing_sink.clear();
            return;
        }
        // (a change to the crossing is a step of its own undo: taken here, before the window
        // draws, so what a drag turned into is one record)
        self.checkpoint(ctx.input(|i| i.time));
        let mut open = self.open;
        if self.sheet.is_some() {
            // the map shows the paths as they are here, not as the file still has them
            if let (Some(Sel::Object(k, id)), Some(sheet)) = (self.target, self.sheet.as_ref()) {
                ed.crossing_draft = Some((k, id, sheet.crossing.paths.clone()));
                // (how far each path sits off the deck, so the map can colour a path that is
                // under it. The mesh is sampled at each path's middle: a few times a second,
                // never every frame)
                let now = ctx.input(|i| i.time);
                if now >= self.sink_at && !self.surface.is_empty() {
                    self.sink_at = now + 0.25;
                    let n = sheet.crossing.paths.len();
                    if self.sink.len() != n {
                        self.sink.resize(n, 0.0);
                        self.sink_next = 0;
                    }
                    // (about 150 paths a tick: 787 of them sampled at once was a stall, and
                    // each sample used to walk every triangle of the mesh)
                    let budget = n.min(150);
                    let mut tests = 0usize;
                    for _ in 0..budget {
                        if n == 0 {
                            break;
                        }
                        let idx = self.sink_next % n;
                        self.sink_next = (self.sink_next + 1) % n;
                        let c = sheet.crossing.paths[idx].curve();
                        let mid = c.point_at(c.length.max(0.0) * 0.5);
                        let (z, t) = match &self.surface_grid {
                            Some(g) => g.z_tests(&self.surface, mid.truncate()),
                            None => (surface_z(&self.surface, mid.truncate()), self.surface.len() / 9),
                        };
                        tests += t;
                        self.sink[idx] = match z {
                            Some(z) => (mid.z - z) as f32,
                            None => 0.0,
                        };
                    }
                    log::trace!("crossing sink: {budget} of {n} paths sampled, {tests} triangles tested");
                }
            }
            ed.crossing_selected = self.selection();
            ed.crossing_sink.clone_from(&self.sink);
        } else {
            ed.crossing_draft = None;
            ed.crossing_selected.clear();
        }
        let screen = ctx.content_rect();
        // (the paths laid on the map itself: the window keeps the properties at the screen's
        // right edge, so the crossing - the object in 3D - is what is seen and worked on)
        let beside = self.view_3d && self.tab == Tab::Paths;
        // (never larger than the screen: at 1366 x 768 and 150 % there are some 910 x 512
        // points, and the window's least size had its bottom - the drawing, or the side
        // panel's last rows - out of reach)
        let fit = (screen.size() - Vec2::new(16.0, 44.0)).max(Vec2::splat(240.0));
        let low = (fit.y - 150.0).clamp(160.0, 400.0);
        let size = if beside { Vec2::new(400.0f32.min(fit.x), (screen.height() - 90.0).max(420.0).min(fit.y)) } else { Vec2::new(1000.0, 660.0).min(fit) };
        // (in the middle of the screen, as the crossing editor's own window is)
        let pos = if beside { Pos2::new(screen.right() - size.x - 10.0, screen.top() + 34.0) } else { screen.center() - size * 0.5 };
        let mut save = false;
        let mut revert = false;
        let mut assets = assets;
        // (the object's own mesh, read here rather than in the drawing: a drag on the map has
        // to follow the surface even when the crossing is not drawn from above)
        self.load_mesh(assets.as_deref_mut());
        // (a new path started from a nearby path: its ends are gathered here, so the drawing
        // and the map both know what can be clicked. Kept for a short while: gathering them
        // walks every lane around the crossing, and doing that every frame stalled the view)
        if self.wants_nearby() && self.sheet.is_some() {
            let now = ctx.input(|i| i.time);
            let npaths = self.sheet.as_ref().map(|s| s.crossing.paths.len()).unwrap_or(0);
            let key = ((ed.neighbour_reach() * 10.0).round() as i32, npaths, self.selected.unwrap_or(usize::MAX));
            if now >= self.nearby_until || key != self.nearby_key {
                let found = self.gather_nearby(ed, assets.as_deref_mut());
                let own = self.sheet.as_ref().map(|s| s.crossing.paths.len().saturating_sub(usize::from(self.selected.is_some())) * 2).unwrap_or(0);
                self.nearby_own = own.min(found.len());
                self.nearby = found;
                self.nearby_until = now + 0.5;
                self.nearby_key = key;
            }
        } else if !self.nearby.is_empty() {
            self.nearby.clear();
            self.nearby_own = 0;
        }
        // (each page named as the crossing editor's own window names it)
        let title = match self.tab {
            Tab::Paths => icons::labelled(Icon::Crossing, tr("Crossing editor", "Редактор перекрёстка")),
            Tab::Lights => icons::labelled(Icon::Traffic, tr("Traffic lights", "Светофоры")),
        };
        let mut window = egui::Window::new(title)
            .id(egui::Id::new("crossing paths window"))
            .open(&mut open)
            .default_pos(pos)
            .default_size(size)
            .resizable(!beside);
        window = if beside { window.current_pos(pos).fixed_size(size) } else { window.min_size(Vec2::new(880.0, 540.0).min(fit)).max_size(fit) };
        let shown = window
            .show(ctx, |ui| {
                // (a scroll area takes the layout of the ui it is made in, so each half gets
                // its own top-down layout: put straight into the row below, the left side
                // would lay its labels out sideways and push the view off the window)
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                // (the content is held to the width the window has: no minimum taken from the
                // available width, which made the window grow a little every frame, and no
                // ceiling of its own, which let a long hint run on and pulled the window out
                // to that width)
                let room = if beside { (size.x - 16.0).max(320.0) } else { ui.available_width().clamp(320.0, 1200.0) };
                ui.set_max_width(room);
                ui.set_min_height(low);
                let Some(mut sheet) = self.sheet.take() else {
                    self.no_target(ui, ed, roots, lib);
                    return;
                };
                self.head(ui, &sheet, &mut save, &mut revert, roots);                ui.separator();
                let body = if beside {
                    Vec2::new(ui.available_width().max(320.0), ui.available_height().max(low))
                } else {
                    Vec2::new(ui.available_width().max(800.0f32.min(fit.x - 24.0)), ui.available_height().max(low))
                };
                match self.tab {
                    Tab::Paths if beside => {
                        // (the panel's whole height scrolls: the numbers of the picked path -
                        // its radius and length among them - are always within reach)
                        egui::ScrollArea::vertical().id_salt("crossing 3d side").auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_max_width(340.0);
                            ui.set_min_width(340.0);
                            ui.horizontal(|ui| {
                                if ui.button(icons::labelled(Icon::Map, tr("Back to 2D", "К 2D"))).on_hover_text(tr("Draw the crossing from above, in the window, and lay paths there", "Рисовать перекрёсток сверху, в окне, и проводить пути там")).clicked() {
                                    self.view_3d = false;
                                }
                                if ui.button(icons::labelled(Icon::Fit, tr("Frame", "Вписать"))).on_hover_text(tr("Put the crossing in the middle of the map's view", "Поставить перекрёсток в середину вида карты")).clicked() {
                                    self.frame_on_map = true;
                                }
                            });
                            ui.label(RichText::new(tr("Click a path on the map to pick it. Drag an end there to move it: it snaps to another path's end - the crossing's own or a nearby object's - and Ctrl keeps it free. A snapped end takes that path's way and rise, so the two meet smoothly", "Щёлкните путь на карте, чтобы выбрать его. Тяните конец — он притягивается к концу другого пути (своего или соседнего объекта), с Ctrl — свободно. Притянутый конец принимает направление и уклон того пути, так что они сходятся плавно")).small().color(pal().text_dim));
                            ui.label(RichText::new(tr("Nearby paths are drawn paler: another object's, and the roads' own lanes. An end can be joined to theirs, but they are not changed from here", "Ближние пути нарисованы бледнее: чужих объектов и полосы самих дорог. К их концу можно присоединиться, но отсюда они не меняются")).small().color(pal().text_dim));
                            ui.separator();
                            self.paths_side(ui, ed, &mut sheet);
                        });
                    }
                    Tab::Paths => self.paths_body(ui, ed, &mut sheet, body, assets.as_deref_mut()),
                    Tab::Lights => self.lights_body(ui, ed, &mut sheet, body),
                }
                self.sheet = Some(sheet);
            });
        #[cfg(test)]
        if let Some(s) = &shown {
            self.last_window = Some(s.response.rect);
        }
        #[cfg(not(test))]
        let _ = &shown;
        // (the roads round the crossing: the lanes come from the map, so this is done here,
        // where the assets are still at hand, rather than inside the window)
        if self.link_now {
            self.link_now = false;
            self.link_roads(ed, assets.as_deref_mut());
        }
        // (the crossing put in the middle of the map's view: the object itself, in 3D)
        if self.frame_on_map {
            self.frame_on_map = false;
            actions.push(crate::ui::Action::CrossingFrame);
        }
        // (closed with edits in it: they are not dropped without a word - the question is
        // put below, and the window stays open until it is answered)
        if !open && self.unsaved() {
            open = true;
            self.ask_close = true;
        }
        self.open = open;
        if !self.open {
            self.discard();
            ed.crossing_draft = None;
            ed.crossing_selected.clear();
        } else if self.ask_close {
            // (asked: Save and close / Close without saving / Cancel)
            let mut answer: Option<bool> = None;
            let screen = ctx.content_rect();
            egui::Window::new(icons::labelled(Icon::Crossing, tr("Close the crossing editor", "Закрыть редактор перекрёстка")))
                .id(egui::Id::new("crossing close question"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_max_width((screen.width() * 0.5).clamp(280.0, 460.0));
                    ui.label(RichText::new(tr("There are changes here that are not saved yet. Save them before closing?", "Здесь есть несохранённые правки. Сохранить их перед закрытием?")).strong());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(icons::labelled(Icon::Save, tr("Save and close", "Сохранить и закрыть"))).clicked() {
                            answer = Some(true);
                        }
                        if ui.button(icons::labelled(Icon::Close, tr("Close without saving", "Закрыть без сохранения"))).clicked() {
                            answer = Some(false);
                        }
                        if ui.button(tr("Cancel", "Отмена")).clicked() {
                            self.ask_close = false;
                        }
                    });
                });
            match answer {
                Some(true) => {
                    // (saving may fail - a read-only file, no installation chosen: then the
                    // window stays open, with the reason on it)
                    if let (Some(roots), Some(assets)) = (roots, assets.as_deref_mut()) {
                        self.save(ed, roots, assets, actions);
                    }
                    self.ask_close = false;
                    if !self.unsaved() {
                        self.open = false;
                        self.discard();
                        ed.crossing_draft = None;
                        ed.crossing_selected.clear();
                    }
                }
                // (the file is as it was: the changes are dropped with the window)
                Some(false) => {
                    self.discard();
                    ed.crossing_draft = None;
                    ed.crossing_selected.clear();
                }
                None => {}
            }
        }
        if revert {
            if let Some(sheet) = self.sheet.as_mut() {
                sheet.crossing = self.seen.clone();
            }
            self.forget_gestures();
            self.fix_picks();
            self.message = Some((tr("Back to how it was opened", "Обратно к состоянию при открытии").into(), false));
        }
        if save {
            if let (Some(roots), Some(assets)) = (roots, assets.as_deref_mut()) {
                self.save(ed, roots, assets, actions);
            }
        }
    }

    /// Above both pages: what is open, the two pages, and saving - as the crossing editor's
    /// own title bar carries them.
    fn head(&mut self, ui: &mut egui::Ui, sheet: &Sheet, save: &mut bool, revert: &mut bool, roots: Option<&Roots>) {
        let name = std::path::Path::new(&self.rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.rel.clone());
        let copied = self.copied;
        // (beside the map the head is laid in rows: a single row of it would widen the panel
        // over the crossing it is there to leave seen)
        let side = self.view_3d && self.tab == Tab::Paths;
        let paths = format!("{} ({})", tr("Paths", "Пути"), sheet.crossing.paths.len());
        let lights = format!("{} ({})", tr("Traffic lights", "Светофоры"), sheet.crossing.lights.len());
        let in_place = self.save_mode == SaveMode::InPlace;
        let save_label = if in_place {
            tr("Save", "Сохранить")
        } else if copied {
            tr("Save", "Сохранить")
        } else {
            tr("Save as a copy", "Сохранить копию")
        };
        let save_hint = if in_place {
            tr("Write the paths into the object's own file; the file as it stood is kept as a .bak beside it", "Записать пути в собственный файл объекта; прежний файл сохраняется рядом как .bak")
        } else if copied {
            tr("Write the paths into openMapper's copy of the object", "Записать пути в копию объекта openMapper")
        } else {
            tr("The object's folder is copied into openMapper's, the paths written there, and the map's object pointed at it: the original file is not touched", "Папка объекта копируется в openMapper, пути пишутся туда, объект карты начинает ссылаться на неё: исходный файл не трогается")
        };
        let revert_hint = tr("Back to how the object was when it was opened (the file is not touched)", "Обратно к тому, каким объект был при открытии (файл не трогается)");
        // (how it saves, and the backups it has made: the crossing editor's own "Save as")
        let menu = |ui: &mut egui::Ui, me: &mut CrossingPaths| {
            ui.menu_button("…", |ui| {
                let in_place = me.save_mode == SaveMode::InPlace;
                if ui.selectable_label(in_place, tr("In the object's own file (a .bak keeps the old one)", "В собственном файле объекта (старый — в .bak)")).on_hover_text(tr("The map's object already names this file: the paths are written into it, and the file as it stood is kept beside it as its .bak", "Объект карты уже ссылается на этот файл: пути пишутся в него, прежний сохраняется рядом как .bak")).clicked() {
                    me.save_mode = SaveMode::InPlace;
                    ui.close();
                }
                if ui.selectable_label(!in_place, tr("As a new file", "Новым файлом")).on_hover_text(tr("The whole object is copied into openMapper's content folder under a name of its own, and the map's object points at the copy", "Объект целиком копируется в папку содержимого openMapper под собственным именем, объект карты ссылается на копию")).clicked() {
                    me.save_mode = SaveMode::Copy;
                    ui.close();
                }
                ui.separator();
                let own = roots.and_then(|r| crossing_edit::bak_of(&me.abs, r));
                if ui.add_enabled(own.is_some(), egui::Button::new(icons::labelled(Icon::Delete, tr("Remove this file's .bak", "Удалить .bak этого файла")))).clicked() {
                    if crossing_edit::remove_bak(&me.abs) {
                        me.message = Some((tr("Its .bak is gone", "Его .bak удалён").into(), false));
                    }
                    ui.close();
                }
                let count = roots.map(crossing_edit::baks::list).map(|l| l.len()).unwrap_or(0);
                if ui.add_enabled(count > 0, egui::Button::new(format!("{} ({count})", tr("Remove the .bak files this editor made", "Удалить .bak, сделанные этим редактором")))).clicked() {
                    if let Some(r) = roots {
                        let n = crossing_edit::baks::clear(r);
                        me.message = Some((format!("{n} .bak"), false));
                    }
                    ui.close();
                }
            });
        };
        if side {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    menu(ui, self);
                });
            });
            ui.horizontal(|ui| {
                if ui.selectable_label(self.tab == Tab::Paths, paths).clicked() {
                    self.tab = Tab::Paths;
                }
                if ui.selectable_label(self.tab == Tab::Lights, lights).clicked() {
                    self.tab = Tab::Lights;
                }
            });
            ui.horizontal(|ui| {
                *save = ui.button(icons::labelled(Icon::Save, save_label)).on_hover_text(save_hint).clicked();
                *revert = ui.button(icons::labelled(Icon::Undo, tr("Revert", "Отменить"))).on_hover_text(revert_hint).clicked();
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                let note = if in_place {
                    tr("in its own file (a .bak keeps the old one)", "в своём файле (старый — в .bak)")
                } else if copied {
                    tr("openMapper's copy", "Копия openMapper")
                } else {
                    tr("as a new file (a copy is made on saving)", "новым файлом (копия делается при сохранении)")
                };
                ui.label(RichText::new(note).small().color(pal().text_dim));
                ui.separator();
                if ui.selectable_label(self.tab == Tab::Paths, paths).clicked() {
                    self.tab = Tab::Paths;
                }
                if ui.selectable_label(self.tab == Tab::Lights, lights).clicked() {
                    self.tab = Tab::Lights;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    menu(ui, self);
                    *save = ui.button(icons::labelled(Icon::Save, save_label)).on_hover_text(save_hint).clicked();
                    *revert = ui.button(icons::labelled(Icon::Undo, tr("Revert", "Отменить"))).on_hover_text(revert_hint).clicked();
                });
            });
        }
        if let Some((msg, bad)) = &self.message {
            ui.label(RichText::new(msg).small().color(if *bad { pal().error } else { pal().ok }));
        }
    }

    /// The object's own mesh: read once, for drawing the crossing under its paths and for
    /// seating a dragged end on its surface.
    fn load_mesh(&mut self, mut assets: Option<&mut Assets>) {
        if self.footprint.as_ref().map(|f| f.0 != self.rel).unwrap_or(true) {
            self.footprint = assets.as_deref_mut().and_then(|a| footprint_of(a, &self.rel));
        }
        if self.surface_for != self.rel {
            let rel = self.rel.clone();
            let tris = assets.and_then(|a| surface_tris(a, &rel)).unwrap_or_default();
            self.surface_grid = SurfaceGrid::build(&tris);
            self.surface = std::sync::Arc::new(tris);
            self.surface_for = rel;
        }
    }

    /// The deck's height at a point of the object's frame, through the surface grid when
    /// there is one: the same answer as [`surface_z`], without walking every triangle.
    fn surface_height(&self, p: DVec2) -> Option<f64> {
        match &self.surface_grid {
            Some(g) => g.z(&self.surface, p),
            None => surface_z(&self.surface, p),
        }
    }

    /// The paths page: the list and its numbers on the left, the crossing drawn on the right.
    fn paths_body(&mut self, ui: &mut egui::Ui, ed: &mut Editor, sheet: &mut Sheet, body: Vec2, assets: Option<&mut Assets>) {
        let mut assets = assets;
        let (left, rest) = (320.0f32, (body.x - 334.0).max(400.0));
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(left, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("crossing side").auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left - 18.0);
                        self.paths_side(ui, ed, sheet);
                    });
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new(rest, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                self.view_bar(ui);
                self.canvas_ui(ui, sheet, ed, assets.as_deref_mut());
            });
        });
    }

    /// The light page: the program on the left, its timeline on the right - the crossing
    /// editor's traffic light window.
    fn lights_body(&mut self, ui: &mut egui::Ui, _ed: &mut Editor, sheet: &mut Sheet, body: Vec2) {
        let (left, rest) = (352.0f32, (body.x - 366.0).max(400.0));
        let side = left - 20.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(left, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(side);
                // (a scroll area so a long request-loop or light list is never out of reach)
                egui::ScrollArea::vertical().id_salt("crossing lights side").auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(side);
                    self.lights_side(ui, sheet, side);
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(Vec2::new(rest, body.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                self.timeline_ui(ui, sheet);
            });
        });
    }

    fn no_target(&mut self, ui: &mut egui::Ui, ed: &mut Editor, roots: Option<&Roots>, lib: &Library) {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Pick a crossing object of the map", "Возьмите объект перекрёстка на карте")).strong());
        ui.label(RichText::new(tr("The paths, the blocking and the traffic light program of an existing crossing are edited here. A save writes the object's own file, the file as it stood kept as a .bak beside it; a copy of the object can be made instead.", "Здесь правят пути, блокировки и программу светофора готового перекрёстка. Сохранение пишет собственный файл объекта, прежний остаётся рядом как .bak; вместо этого можно сделать копию объекта.")).small().color(pal().text_dim));
        if let Some((msg, bad)) = &self.message {
            ui.colored_label(if *bad { pal().error } else { pal().text_dim }, msg);
        }
        ui.add_space(6.0);
        let mut pick = None;
        egui::ScrollArea::vertical().max_height((ui.available_height() - 40.0).max(80.0)).show(ui, |ui| {
            for (k, id, rel) in &self.candidates {
                // (its own name where the catalogue has one: the file's is a machine's)
                let name = lib.find(rel).map(|a| a.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| std::path::Path::new(&rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| rel.clone()));
                if ui.selectable_label(false, name).on_hover_text(format!("{rel}\n{}, {}", k.0, k.1)).clicked() {
                    pick = Some((*k, *id));
                }
            }
        });
        if let (Some((k, id)), Some(roots)) = (pick, roots) {
            if self.open_on(ed, roots, k, id) {
                self.message = None;
            }
        }
    }

    /// The paths page's left side: the list, and the numbers of the one picked.
    fn paths_side(&mut self, ui: &mut egui::Ui, ed: &mut Editor, sheet: &mut Sheet) {
        let Some(Sel::Object(..)) = self.target else { return };
        let mut changed = false;
        // (shown on the map, the panel is a narrow strip: the picked path's numbers come
        // first, since they are what is edited there, and the list follows)
        let numbers_first = self.view_3d && self.tab == Tab::Paths;
        // ---- the paths
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} ({})", tr("Paths", "Пути"), sheet.crossing.paths.len())).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small(ui, Icon::Add, tr("Add a path carried on from the picked one (N)", "Добавить путь, продолжающий выбранный (N)")).clicked() {
                    self.with_sheet(sheet, |me| me.push_undo());
                    // (from the picked path's end, in the way it runs there - not a copy
                    // put beside it: that is what the Duplicate button is for)
                    if let Some(at) = continue_path(&mut sheet.crossing, self.selected) {
                        self.pick_only(at);
                    }
                    self.reveal = true;
                    changed = true;
                }
                if icons::small(ui, Icon::Duplicate, tr("Duplicate", "Дублировать")).clicked() {
                    if let Some(q) = self.selected.and_then(|i| sheet.crossing.paths.get(i)).cloned() {
                        sheet.crossing.paths.push(q);
                        self.pick_only(sheet.crossing.paths.len() - 1);
                        changed = true;
                    }
                }
            });
        });
        // (a new path started at the end of a nearby path - another object's, a road's own
        // lane or another path of this crossing - which is then clicked in the drawing or on
        // the map; or the picked path carried on to one of them)
        let from_nearby = self.from_nearby;
        let complete_to = self.complete_to;
        let start_hint = tr("Start a new path at the end of a path nearby. Click one of the green circles", "Начать новый путь у конца соседнего пути. Щёлкните зелёный кружок");
        let complete_hint = tr("Carry the picked path on to a nearby path's end: the picked path keeps its end, way and rise, and one piece or two join them. Click one of the green circles", "Продолжить выбранный путь до конца соседнего: у выбранного остаются конец, направление и уклон, а соединяют их один или два отрезка. Щёлкните зелёный кружок");
        if ui.selectable_label(from_nearby, RichText::new(tr("Start from a nearby path", "Начать от соседнего пути")).small().color(if from_nearby { theme::readable(SNAPPED) } else { pal().text_dim })).on_hover_text(start_hint).clicked() {
            let on = !self.from_nearby;
            self.set_from_nearby(on);
        }
        if ui.selectable_label(complete_to, RichText::new(tr("Complete to a nearby path", "Довести до соседнего пути")).small().color(if complete_to { theme::readable(SNAPPED) } else { pal().text_dim })).on_hover_text(complete_hint).clicked() {
            let on = !self.complete_to;
            self.set_complete_to(on);
        }
        // (openOMSI joins a crossing's lanes to the roads' by geometry alone - it reads the
        // `[splinehelper]` points and does nothing with them - so the ends have to meet by
        // those numbers for its traffic to drive through)
        if ui.button(icons::labelled(Icon::Link, tr("Connect the roads", "Соединить с дорогами"))).on_hover_text(tr("Line the crossing's ends up with the road lanes' own ends. openOMSI joins lanes by their geometry, not by the spline helpers", "Совместить концы перекрёстка с концами полос дорог. openOMSI соединяет полосы по геометрии, а не по точкам привязки")).clicked() {
            self.link_now = true;
        }
        if !self.link_report.is_empty() {
            let ok = self.link_report.iter().filter(|n| n.ok).count();
            let total = self.link_report.len();
            egui::CollapsingHeader::new(RichText::new(format!("{} ({ok}/{total})", tr("Link check", "Проверка соединений"))).small()).id_salt("crossing link check").default_open(ok < total).show(ui, |ui| {
                for n in &self.link_report {
                    let color = if n.ok { pal().ok } else { pal().error };
                    ui.horizontal(|ui| {
                        ui.label(if n.ok { Icon::Check } else { Icon::Close }.text(14.0).color(color));
                        ui.label(RichText::new(format!("{} {}", n.who, n.why)).small().color(color));
                    });
                }
            });
        }
        let mut remove = None;
        let mut move_to = None;
        if numbers_first {
            changed |= self.path_numbers(ui, sheet);
        }
        if self.from_nearby {
            ui.label(RichText::new(tr("Click a green circle: a new path starts at that nearby path's end, in its way", "Щёлкните зелёный кружок: новый путь начнётся у конца того соседнего пути, в его направлении")).small().color(SNAPPED));
        } else if self.complete_to {
            ui.label(RichText::new(tr("Click a green circle: one piece or two are added from the picked path's end to that one, the picked path left as it is", "Щёлкните зелёный кружок: от конца выбранного пути добавятся один или два отрезка до него, выбранный остаётся как есть")).small().color(SNAPPED));
        }
        // (the way round a join is made: automatic takes the widest arcs it finds, which can
        // be the long way round a corner; left and right say which way to go instead)
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("The way a join turns", "Куда поворачивает соединение")).small().color(pal().text_dim));
            for (v, text) in [(Side::Auto, tr("Automatic", "Автоматически")), (Side::Left, tr("Left", "Налево")), (Side::Right, tr("Right", "Направо"))] {
                if ui.selectable_label(self.side == v, RichText::new(text).small()).clicked() {
                    self.set_side(v);
                }
            }
        });
        ui.separator();
        #[cfg(test)]
        {
            self.last_list_y = Some(ui.cursor().top());
        }
        egui::ScrollArea::vertical().id_salt("crossing paths").max_height(if numbers_first { 110.0 } else { 150.0 }).auto_shrink([false, true]).show(ui, |ui| {
            for i in 0..sheet.crossing.paths.len() {
                let p = &sheet.crossing.paths[i];
                let mut text = format!("#{i}  {}  {:.1} m", kind_name(p.kind()), p.length());
                if p.turn() != TURN_NONE {
                    text.push_str(&format!("  {}", turn_name(p.turn())));
                }
                if let Some(l) = p.light {
                    text.push_str(&format!("  L{l}"));
                }
                if !p.blocks.is_empty() {
                    // (the icon font stands behind the text fonts)
                    text.push_str(&format!("  {}{}", Icon::Block.ch(), p.blocks.len()));
                }
                let on = self.selected == Some(i);
                let also = self.multi.contains(&i);
                let row = ui.horizontal(|ui| {
                    // (Ctrl adds a path to the pick, Shift takes the run from the last one:
                    // a junction's paths are set alike in groups - kind, width, the way they
                    // turn, the light they wait at)
                    let label = ui.selectable_label(on || also, RichText::new(text).color(theme::readable(kind_color(p.kind()))));
                    if label.clicked() {
                        let (add, run) = ui.input(|k| (k.modifiers.command || k.modifiers.ctrl, k.modifiers.shift));
                        self.pick_path(i, add || run, run);
                    }
                    if i > 0 && icons::small(ui, Icon::Up, tr("Move up", "Выше")).clicked() {
                        move_to = Some((i, i - 1));
                    }
                    if i + 1 < sheet.crossing.paths.len() && icons::small(ui, Icon::Down, tr("Move down", "Ниже")).clicked() {
                        move_to = Some((i, i + 1));
                    }
                    if icons::small(ui, Icon::Delete, tr("Remove this path", "Удалить этот путь")).clicked() {
                        remove = Some(i);
                    }
                });
                // (picked on the map: the list is brought to it, once)
                if on && self.reveal {
                    row.response.scroll_to_me(Some(egui::Align::Center));
                    self.reveal = false;
                }
            }
        });
        if let Some((from, to)) = move_to {
            sheet.crossing.move_path(from, to);
            self.pick_only(to);
            changed = true;
        }
        if let Some(i) = remove {
            // (the bin of a row that is part of a set takes the whole set, as it reads)
            if !self.is_picked(i) {
                self.pick_only(i);
            }
            changed |= self.with_sheet(sheet, |me| me.delete_picked());
        }

        // ---- the numbers of the picked path
        // (in the 3D panel they were drawn above, before the list: what is edited there is
        // the picked path's numbers, and they must not be below the fold)
        if !numbers_first {
            changed |= self.path_numbers(ui, sheet);
        }

        // ---- the spline helpers
        ui.separator();
        let mut helper_gone = None;
        egui::CollapsingHeader::new(icons::heading(Icon::Line, &format!("{} ({})", tr("Spline helpers", "Точки привязки сплайнов"), sheet.crossing.helpers.len()))).id_salt("crossing helpers").default_open(false).show(ui, |ui| {
            ui.label(RichText::new(tr("Where a road of the map snaps onto the crossing. x, height, forward in the object's frame", "Где дорога карты пристыковывается к перекрёстку. x, высота, вперёд в системе объекта")).small().color(pal().text_dim));
            for (n, h) in sheet.crossing.helpers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{n}")).small().color(pal().text_dim));
                    changed |= ui.add(egui::TextEdit::singleline(&mut h.spline).desired_width(120.0)).on_hover_text(tr("The road type it takes (a `.sli`)", "Тип дороги, который он принимает (`.sli`)")).changed();
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        helper_gone = Some(n);
                    }
                });
                ui.horizontal(|ui| {
                    changed |= ui.add(egui::DragValue::new(&mut h.x).speed(0.05).prefix("x ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.fwd).speed(0.05).prefix("f ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.up).speed(0.05).prefix("h ")).changed();
                });
                ui.horizontal(|ui| {
                    changed |= ui.add(egui::DragValue::new(&mut h.heading).speed(0.5).suffix("°")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.length).speed(0.05).prefix("len ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.radius).speed(0.1).prefix("r ")).changed();
                });
            }
            if let Some(n) = helper_gone {
                sheet.crossing.helpers.remove(n);
                changed = true;
            }
            ui.horizontal(|ui| {
                if ui.button(icons::labelled(Icon::Add, tr("A helper", "Точка"))).clicked() {
                    let spline = ed.road_type.clone().unwrap_or_default();
                    sheet.crossing.helpers.push(Helper { spline, x: 0.0, up: 0.0, fwd: 0.0, heading: 0.0, length: 0.1, radius: 0.0 });
                    changed = true;
                }
                if ui.button(icons::labelled(Icon::Add, tr("At the picked end", "У выбранного конца"))).on_hover_text(tr("A helper where the picked path ends, facing out of the crossing", "Точка там, где кончается выбранный путь, наружу от перекрёстка")).clicked() {
                    if let Some(p) = self.selected.and_then(|i| sheet.crossing.paths.get(i)) {
                        let at = p.end();
                        let c = p.curve();
                        let heading = c.heading_at(c.length) as f32;
                        let spline = ed.road_type.clone().unwrap_or_default();
                        sheet.crossing.helpers.push(Helper { spline, x: at.x as f32, up: at.z as f32, fwd: at.y as f32, heading, length: 0.1, radius: 0.0 });
                        changed = true;
                    }
                }
            });
        });

        if changed {
            // (nothing to do: the view and the map both draw the sheet as it is each frame;
            // the file is only written on Save)
            let _ = changed;
        }
    }

    /// Turn one end of path `index` to `heading`. The other end's angle and both points stay.
    /// A turn one arc cannot make is several pieces, rebuilt from the path as the drag began.
    fn apply_rotation(&mut self, crossing: &mut Crossing, index: usize, at_end: bool, heading: f64) {
        if index >= crossing.paths.len() {
            return;
        }
        // (a gesture whose pieces were changed since by something else - Connect the roads, a
        // typed rotation's field let go without a drag ending - starts again from the path as
        // it is: rebuilt from its old original, that change was silently undone)
        let fresh = self.rot_drag.as_ref().map(|g| g.index != index || g.at_end != at_end || crossing.paths.get(index..=index + g.spawned) != Some(&g.made[..])).unwrap_or(true);
        if fresh {
            self.rot_drag = Some(RotGesture { index, at_end, original: crossing.paths[index].clone(), spawned: 0, made: Vec::new() });
        }
        let Some(g) = self.rot_drag.as_ref() else { return };
        let (index, spawned, original) = (g.index, g.spawned, g.original.clone());
        if index >= crossing.paths.len() {
            return;
        }
        drop_inserted(&mut crossing.paths, index + 1, spawned);
        crossing.paths[index] = original;
        let base = &crossing.paths[index];
        let h0 = if at_end { base.heading() } else { heading };
        let h1 = if at_end {
            heading
        } else {
            let c = base.curve();
            c.heading_at(c.length.max(0.0))
        };
        let pieces = retarget(base, h0, h1);
        if pieces.is_empty() {
            if let Some(g) = self.rot_drag.as_mut() {
                g.spawned = 0;
                g.made = vec![crossing.paths[index].clone()];
            }
            return;
        }
        let extra = pieces.len() - 1;
        crossing.paths[index] = pieces[0].clone();
        insert_after(&mut crossing.paths, index, pieces.into_iter().skip(1).collect());
        if let Some(g) = self.rot_drag.as_mut() {
            g.spawned = extra;
            g.made = crossing.paths[index..=index + extra].to_vec();
        }
    }

    /// The numbers several paths share, set for all of them at once: the kind (street, footway,
    /// rail), the width, the way traffic goes, the turn signal, the light they wait at, and
    /// whether a vehicle on them keeps the junction clear. What is not shared - where a path
    /// starts and ends, its radius, its own rotate - is edited one path at a time.
    ///
    /// A value they do not agree on shows as `Several`, and setting one applies it to all.
    fn shared_numbers(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet, sel: Vec<usize>) -> bool {
        let mut changed = false;
        ui.separator();
        ui.label(RichText::new(format!("{} ({})", tr("Paths picked", "Выбрано путей"), sel.len())).strong());
        ui.label(RichText::new(tr("Set what they share. A path's own numbers are edited one at a time", "Задайте общее. Собственные числа пути правятся по одному")).small().color(pal().text_dim));
        let n = sel.len();
        let set = |paths: &mut Vec<Path>, done: &mut bool, f: &dyn Fn(&mut Path)| {
            for q in &sel {
                if let Some(p) = paths.get_mut(*q) {
                    f(p);
                    *done = true;
                }
            }
        };
        let _ = n;
        // (the values they hold, so a mixed one can say so instead of showing the first)
        let kinds: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.kind())).collect();
        let widths: std::collections::BTreeSet<u32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.v[9].to_bits())).collect();
        let ways: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.direction())).collect();
        let turns: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.turn())).collect();
        let lights: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.light.unwrap_or(-1))).collect();
        let clear = sel.iter().all(|q| sheet.crossing.paths.get(*q).is_some_and(|p| p.crossing_problem));
        let several = tr("Several", "Несколько");
        egui::Grid::new("crossing shared numbers").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
            ui.label(RichText::new(tr("Kind", "Тип")).small().color(pal().text_dim));
            let k = kinds.iter().next().copied().unwrap_or(0);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared kind").selected_text(if kinds.len() > 1 { several.to_string() } else { kind_name(k).to_string() }).width(150.0).show_ui(ui, |ui| {
                for v in [0, 1, 2] {
                    if ui.selectable_label(kinds.len() == 1 && k == v, kind_name(v)).clicked() {
                        clicked = Some(v);
                    }
                }
            });
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[8] = v as f32);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Width", "Ширина")).small().color(pal().text_dim));
            let mut w = sel.first().and_then(|q| sheet.crossing.paths.get(*q)).map(|p| p.v[9]).unwrap_or(0.0);
            let mixed = widths.len() > 1;
            let r = ui.add(egui::DragValue::new(&mut w).speed(0.05).range(0.0..=30.0).suffix(" m").prefix(if mixed { "~ " } else { "" }));
            if r.changed() {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[9] = w);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Direction", "Направление движения")).small().color(pal().text_dim));
            let mut d = ways.iter().next().copied().unwrap_or(0);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared direction").selected_text(if ways.len() > 1 { several.to_string() } else { direction_name(d).to_string() }).width(150.0).show_ui(ui, |ui| {
                for v in [0, 1, 2] {
                    if ui.selectable_label(ways.len() == 1 && d == v, direction_name(v)).clicked() {
                        clicked = Some(v);
                    }
                }
            });
            let _ = &mut d;
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[10] = v as f32);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Turn signal", "Поворот")).small().color(pal().text_dim));
            let mut t = turns.iter().next().copied().unwrap_or(TURN_NONE);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared turn").selected_text(if turns.len() > 1 { several.to_string() } else { turn_name(t).to_string() }).width(150.0).show_ui(ui, |ui| {
                for v in [TURN_NONE, TURN_LEFT, TURN_RIGHT] {
                    if ui.selectable_label(turns.len() == 1 && t == v, turn_name(v)).clicked() {
                        clicked = Some(v);
                    }
                }
            });
            let _ = &mut t;
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[11] = v as f32);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Light", "Светофор")).small().color(pal().text_dim));
            let names: Vec<(i32, String)> = std::iter::once((-1, tr("None", "Нет").to_string())).chain(sheet.crossing.lights.iter().enumerate().map(|(q, l)| (q as i32, format!("#{q} {}", if l.name.trim().is_empty() { "-" } else { l.name.trim() })))).collect();
            let cur = lights.iter().next().copied().unwrap_or(-1);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared light").selected_text(if lights.len() > 1 { several.to_string() } else { names.iter().find(|(v, _)| *v == cur).map(|(_, s)| s.clone()).unwrap_or_else(|| several.to_string()) }).width(150.0).show_ui(ui, |ui| {
                for (v, s) in &names {
                    if ui.selectable_label(lights.len() == 1 && cur == *v, s).clicked() {
                        clicked = Some(*v);
                    }
                }
            });
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.light = (v >= 0).then_some(v));
            }
            ui.end_row();
        });
        let mut clear_now = clear;
        if ui.checkbox(&mut clear_now, tr("Keeps the junction clear", "Держит перекрёсток свободным")).on_hover_text(tr("A vehicle waiting on this path holds the crossing empty for the others (`[crossingproblem]`)", "Машина на этом пути держит перекрёсток свободным для других (`[crossingproblem]`)")).changed() {
            set(&mut sheet.crossing.paths, &mut changed, &|p| p.crossing_problem = clear_now);
        }
        changed
    }

    /// The picked path's numbers: where it starts, how it runs (heading, radius, length), its
    /// slopes and width, the way traffic goes, its turn signal and light, what it blocks.
    /// True when one of them was changed.
    fn path_numbers(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) -> bool {
        let Some(i) = self.selected.filter(|i| *i < sheet.crossing.paths.len()) else { return false };
        // (several paths picked: what they all share is set for all of them at once, which is
        // what a junction is built with - a row of footway, a row of street)
        let sel = self.selection();
        if sel.len() > 1 {
            return self.shared_numbers(ui, sheet, sel);
        }
        if self.rot_drag.as_ref().is_some_and(|g| g.index != i) {
            self.rot_drag = None;
        }
        let mut changed = false;
        let mut rot_edit = false;
        ui.separator();
        #[cfg(test)]
        {
            self.last_numbers_y = Some(ui.cursor().top());
        }
        // (each end's own way out and way in: `Rotate` beside its point, since it is part of
        // where and how that point is. The drag is applied after the grid - a number edited
        // above is then already on the path - and a turn one arc cannot make is split into
        // pieces)
        let spawned = self.rot_drag.as_ref().filter(|g| g.index == i).map(|g| g.spawned).unwrap_or(0);
        let last = (i + spawned).min(sheet.crossing.paths.len() - 1);
        let mut h0 = crate::roads::norm_deg(sheet.crossing.paths[i].heading());
        let end_c = sheet.crossing.paths[last].curve();
        let mut h1 = crate::roads::norm_deg(end_c.heading_at(end_c.length.max(0.0)));
        let leave = tr("How this path leaves, degrees. The point stays; a turn one arc cannot make is split into pieces", "Как путь уходит, градусы. Точка остаётся; поворот, который одной дуге не сделать, делится на части");
        let arrive = tr("How this path arrives, degrees. The point stays; a turn one arc cannot make is split into pieces", "Как путь приходит, градусы. Точка остаётся; поворот, который одной дуге не сделать, делится на части");
        let mut rot_req: Option<(bool, f64)> = None;
        let mut rot_stopped = false;
        let sink = self.sink.get(i).copied().unwrap_or(0.0);
        {
            let crossing = &mut sheet.crossing;
            let p = &mut crossing.paths[i];
            egui::Grid::new("crossing numbers").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                ui.label(RichText::new(tr("Start point", "Начало")).small().color(pal().text_dim));
                ui.horizontal(|ui| {
                    // (four numbers and a rotation in one row: narrow fields, so the row fits
                    // the panel instead of widening the window every frame)
                    ui.spacing_mut().interact_size.x = 50.0;
                    changed |= ui.add(egui::DragValue::new(&mut p.v[0]).speed(0.05).prefix("x ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut p.v[1]).speed(0.05).prefix("y ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut p.v[2]).speed(0.05).prefix("z ")).changed();
                    let r0 = ui.add(egui::DragValue::new(&mut h0).speed(0.4).max_decimals(1).suffix("°").prefix("r ")).on_hover_text(leave);
                    if r0.changed() {
                        rot_req = Some((false, h0));
                    }
                    rot_stopped |= r0.drag_stopped();
                });
                ui.end_row();
                // (the end, as the file gives it: x and y move the end itself, z is the slopes'
                // doing - typing one sets both slopes to the rise it asks for)
                ui.label(RichText::new(tr("End point", "Конец")).small().color(pal().text_dim));
                let mut end = p.end();
                let (mut ex, mut ey, mut ez) = (end.x, end.y, end.z);
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.x = 50.0;
                    let cx = ui.add(egui::DragValue::new(&mut ex).speed(0.05).prefix("x ")).changed();
                    let cy = ui.add(egui::DragValue::new(&mut ey).speed(0.05).prefix("y ")).changed();
                    let cz = ui.add(egui::DragValue::new(&mut ez).speed(0.05).prefix("z ")).changed();
                    let r1 = ui.add(egui::DragValue::new(&mut h1).speed(0.4).max_decimals(1).suffix("°").prefix("r ")).on_hover_text(arrive);
                    if r1.changed() {
                        rot_req = Some((true, h1));
                    }
                    rot_stopped |= r1.drag_stopped();
                    if cx || cy {
                        end.x = ex;
                        end.y = ey;
                        p.set_end(end);
                        changed = true;
                    }
                    if cz {
                        set_end_height(p, ez);
                        changed = true;
                    }
                });
                ui.end_row();
                ui.label(RichText::new(tr("Radius", "Радиус")).small().color(pal().text_dim));
                let mut r = p.radius();
                if ui.add(egui::DragValue::new(&mut r).speed(0.1).suffix(" m")).on_hover_text(tr("0 is a straight line, above 0 turns right, below 0 left", "0 — прямая, больше 0 — направо, меньше 0 — налево")).changed() {
                    p.v[4] = r as f32;
                    changed = true;
                }
                ui.end_row();
                ui.label(RichText::new(tr("Length", "Длина")).small().color(pal().text_dim));
                let mut l = p.length();
                if ui.add(egui::DragValue::new(&mut l).speed(0.1).range(0.0..=2000.0).suffix(" m")).changed() {
                    p.v[5] = l as f32;
                    changed = true;
                }
                ui.end_row();
                ui.label(RichText::new(tr("Slope", "Уклон")).small().color(pal().text_dim));
                ui.horizontal(|ui| {
                    let mut a = p.slope_start() * 100.0;
                    let mut b = p.slope_end() * 100.0;
                    if ui.add(egui::DragValue::new(&mut a).speed(0.05).suffix(" %")).changed() {
                        p.v[6] = (a / 100.0) as f32;
                        changed = true;
                    }
                    if ui.add(egui::DragValue::new(&mut b).speed(0.05).suffix(" %")).changed() {
                        p.v[7] = (b / 100.0) as f32;
                        changed = true;
                    }
                    if ui.button(icons::labelled(Icon::Slope, tr("Even grade", "Одинаковый уклон"))).on_hover_text(tr("Both ends take the one rise between their heights", "Оба конца с одним уклоном между их высотами")).clicked() {
                        let z = p.end().z;
                        set_end_height(p, z);
                        changed = true;
                    }
                });
                ui.end_row();
                // (whether this path lies on the deck, over it or under it - a path sunk into
                // the mesh is drawn red on the map, and this is by how much)
                ui.label(RichText::new(tr("Surface", "Поверхность")).small().color(pal().text_dim));
                ui.label(RichText::new(format!("{sink:+.2} m")).small().color(if sink < -0.02 {
                    theme::readable(Color32::from_rgb(230, 90, 110))
                } else if sink > 0.05 {
                    theme::readable(Color32::from_rgb(206, 190, 120))
                } else {
                    pal().text_dim
                }));
                ui.end_row();
                ui.label(RichText::new(tr("Kind", "Тип")).small().color(pal().text_dim));
                let mut k = p.v[8] as i32;
                let before = k;
                egui::ComboBox::from_id_salt("crossing kind").selected_text(kind_name(k)).width(150.0).show_ui(ui, |ui| {
                    for n in [0, 1, 2] {
                        ui.selectable_value(&mut k, n, kind_name(n));
                    }
                });
                p.v[8] = k as f32;
                changed |= k != before;
                ui.end_row();
                ui.label(RichText::new(tr("Width", "Ширина")).small().color(pal().text_dim));
                changed |= ui.add(egui::DragValue::new(&mut p.v[9]).speed(0.05).range(0.0..=30.0).suffix(" m")).changed();
                ui.end_row();
                ui.label(RichText::new(tr("Direction", "Направление движения")).small().color(pal().text_dim));
                let mut d = p.v[10] as i32;
                let before = d;
                egui::ComboBox::from_id_salt("crossing direction").selected_text(direction_name(d)).width(150.0).show_ui(ui, |ui| {
                    for n in [0, 1, 2] {
                        ui.selectable_value(&mut d, n, direction_name(n));
                    }
                });
                p.v[10] = d as f32;
                changed |= d != before;
                ui.end_row();
                ui.label(RichText::new(tr("Turn signal", "Поворот")).small().color(pal().text_dim));
                let mut t = p.v[11] as i32;
                let before = t;
                egui::ComboBox::from_id_salt("crossing turn").selected_text(turn_name(t)).width(150.0).show_ui(ui, |ui| {
                    for n in [TURN_NONE, TURN_LEFT, TURN_RIGHT] {
                        ui.selectable_value(&mut t, n, turn_name(n));
                    }
                });
                p.v[11] = t as f32;
                changed |= t != before;
                ui.end_row();
                ui.label(RichText::new(tr("Light", "Светофор")).small().color(pal().text_dim));
                let names: Vec<(i32, String)> = std::iter::once((-1, tr("None", "Нет").to_string())).chain(crossing.lights.iter().enumerate().map(|(n, l)| (n as i32, format!("#{n} {}", if l.name.trim().is_empty() { "-" } else { l.name.trim() })))).collect();
                let mut cur = p.light.unwrap_or(-1);
                let before = cur;
                egui::ComboBox::from_id_salt("crossing light").selected_text(names.iter().find(|(n, _)| *n == cur).map(|(_, s)| s.clone()).unwrap_or_else(|| tr("None", "Нет").into())).width(150.0).show_ui(ui, |ui| {
                    for (n, s) in &names {
                        ui.selectable_value(&mut cur, *n, s);
                    }
                });
                if cur != before {
                    p.light = (cur >= 0).then_some(cur);
                    changed = true;
                }
                ui.end_row();
            });
        }
        if let Some((at_end, h)) = rot_req {
            self.apply_rotation(&mut sheet.crossing, i, at_end, h);
            changed = true;
            rot_edit = true;
        }
        if rot_stopped && let Some(g) = self.rot_drag.take()
            && g.at_end
        {
            self.selected = Some((g.index + g.spawned).min(sheet.crossing.paths.len().saturating_sub(1)));
        }
        // (a cut at the middle: a long piece laid as one can only be bent by making it two, and
        // each half then has its own rotate. The same as the map's roads, which are cut with
        // the same key)
        {
            let long_enough = sheet.crossing.paths.get(i).is_some_and(|p| p.length() > 0.2);
            if ui.add_enabled(long_enough, egui::Button::new(icons::labelled(Icon::Cut, tr("Split", "Разделить"))).small()).on_hover_text(format!("{} (K)", tr("Cut in two: each piece can now be changed on its own", "Разрезана надвое: каждый кусок теперь можно менять отдельно"))).clicked()
                && let Some(at) = split_path(&mut sheet.crossing, i, 0.5)
            {
                self.selected = Some(at);
                self.reveal = true;
                self.rot_drag = None;
                changed = true;
            }
        }
        let blocked = ui.checkbox(&mut sheet.crossing.paths[i].crossing_problem, tr("Keeps the junction clear", "Держит перекрёсток свободным")).on_hover_text(tr("A vehicle waiting on this path holds the crossing empty for the others (`[crossingproblem]`)", "Машина на этом пути держит перекрёсток свободным для других (`[crossingproblem]`)")).changed();
        changed |= blocked;
        if blocked {
            rot_edit = false;
        }
        // blocking: which other paths wait while this one is taken
        let others: Vec<(usize, String)> = (0..sheet.crossing.paths.len()).filter(|j| *j != i).map(|j| (j, format!("#{j} {}", kind_name(sheet.crossing.paths[j].kind())))).collect();
        if !others.is_empty() {
            let n = sheet.crossing.paths[i].blocks.len();
            egui::CollapsingHeader::new(RichText::new(format!("{} ({n})", tr("Blocks", "Блокирует"))).small()).id_salt("crossing blocks").default_open(n > 0).show(ui, |ui| {
                for (j, label) in &others {
                    let mut on = sheet.crossing.paths[i].blocks.iter().any(|(a, _)| *a == *j as i32);
                    if ui.checkbox(&mut on, label).changed() {
                        let p = &mut sheet.crossing.paths[i];
                        p.blocks.retain(|(a, _)| *a != *j as i32);
                        if on {
                            p.blocks.push((*j as i32, 0));
                        }
                        changed = true;
                        rot_edit = false;
                    }
                }
            });
        }
        if changed && !rot_edit {
            self.rot_drag = None;
        }
        changed
    }

    /// Above the drawing: the zoom, laying a path, and the map's own view of the object.
    fn view_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::button(ui, Icon::ZoomOut, tr("Zoom out", "Отдалить")).clicked() {
                self.scale = (self.scale / 1.35).clamp(0.6, 400.0);
            }
            if icons::button(ui, Icon::ZoomIn, tr("Zoom in", "Приблизить")).clicked() {
                self.scale = (self.scale * 1.35).clamp(0.6, 400.0);
            }
            if ui.button(icons::labelled(Icon::Fit, tr("Fit", "Вписать"))).on_hover_text(tr("The whole crossing in view", "Весь перекрёсток в окне")).clicked() {
                self.fit = true;
            }
            ui.separator();
            // (a path laid with the mouse, from where it is pressed to where it is let go -
            // as a road is laid with the spline tool)
            if ui.selectable_label(self.draw, icons::labelled(Icon::Add, tr("Draw path", "Нарисовать путь"))).on_hover_text(tr("Drag from a path's start to its end to add one, as a road is drawn", "Проведите от начала пути к его концу, чтобы добавить путь, как рисуют дорогу")).clicked() {
                self.draw = !self.draw;
            }
            ui.separator();
            let show_3d = self.view_3d;
            if ui.selectable_label(show_3d, icons::labelled(Icon::Model3d, tr("3D", "3D"))).on_hover_text(tr("Show the path on the map itself: the crossing object in 3D, with its paths", "Показать пути на самой карте: объект перекрёстка в 3D со своими путями")).clicked() {
                // (the map is looked at as it is: pressing 3D only changes where the paths are
                // drawn, it does not take the view somewhere else. `Show on the map` frames it.)
                self.view_3d = true;
                self.draw = false;
            }
            if ui.selectable_label(!show_3d, icons::labelled(Icon::Map, tr("2D", "2D"))).on_hover_text(tr("Draw the crossing from above, in the window", "Рисовать перекрёсток сверху, в окне")).clicked() {
                self.view_3d = false;
                self.frame_on_map = false;
            }
        });
        // (below the row, where it wraps: in the row it would not, and the window would grow to
        // its length)
        ui.label(RichText::new(tr("Drag an end to move it. Snaps to another path's end; hold Ctrl to move it freely. A snapped end takes the other path's way and rise too, so the two meet smoothly. Wheel zooms, right or middle drag pans", "Тяните конец, чтобы сдвинуть его. Притягивается к концу другого пути; с Ctrl — свободно. Притянутый конец принимает и направление, и уклон другого пути, так что они сходятся плавно. Колесо — масштаб, правая/средняя кнопка — сдвиг")).small().color(pal().text_dim));
    }

    /// The light page's left side: which light, which of its phases, what that phase shows,
    /// the detector and the request loops - as the crossing editor's traffic light window.
    fn lights_side(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet, width: f32) {
        if self.light.is_some_and(|l| l >= sheet.crossing.lights.len()) {
            self.light = None;
            self.phase = None;
        }
        if self.light.is_none() && !sheet.crossing.lights.is_empty() {
            self.light = Some(0);
        }
        let count = sheet.crossing.lights.len();

        // ---- which light, its name and the cycle it runs in (the window's own top box)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(width - 12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Traffic light", "Светофор")).strong());
                let shown = self.light.map(|i| i + 1).unwrap_or(0);
                ui.label(RichText::new(format!("{shown} / {count}")).monospace().small().color(pal().text_dim));
                if ui.add_enabled(self.light.is_some_and(|i| i > 0), egui::Button::new(Icon::ChevronLeft.text(15.0)).small()).on_hover_text(tr("The light before", "Предыдущий светофор")).clicked() {
                    self.light = self.light.map(|i| i - 1);
                    self.phase = Some(0);
                }
                if ui.add_enabled(self.light.is_some_and(|i| i + 1 < count), egui::Button::new(Icon::ChevronRight.text(15.0)).small()).on_hover_text(tr("The next light", "Следующий светофор")).clicked() {
                    self.light = self.light.map(|i| i + 1);
                    self.phase = Some(0);
                }
                if icons::small(ui, Icon::Add, tr("A light", "Светофор")).clicked() {
                    self.light = Some(sheet.crossing.add_light());
                    self.phase = Some(0);
                }
                if ui.add_enabled(self.light.is_some(), egui::Button::new(Icon::Delete.text(15.0)).small()).on_hover_text(tr("Remove this light", "Удалить этот светофор")).clicked() {
                    if let Some(i) = self.light {
                        sheet.crossing.remove_light(i);
                        self.light = if sheet.crossing.lights.is_empty() { None } else { Some(i.min(sheet.crossing.lights.len() - 1)) };
                        self.phase = Some(0);
                    }
                }
            });
            if let Some(i) = self.light {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Name", "Имя")).small().color(pal().text_dim));
                    ui.add(egui::TextEdit::singleline(&mut sheet.crossing.lights[i].name).desired_width(ui.available_width()));
                });
                ui.horizontal(|ui| {
                    let mut on = sheet.crossing.has_cycle();
                    if ui.checkbox(&mut on, tr("Cycle", "Цикл")).on_hover_text(tr("`[traffic_lights_group]`: the seconds of one run. Unset, the longest light's phases add up to it", "`[traffic_lights_group]`: секунды одного круга. Если не задан — сумма фаз самой длинной программы")).changed() {
                        sheet.crossing.cycle = if on { Some(sheet.crossing.phases_sum().max(1.0)) } else { None };
                    }
                    let len = sheet.crossing.cycle_len();
                    if let Some(c) = sheet.crossing.cycle.as_mut() {
                        ui.add(egui::DragValue::new(c).speed(0.5).range(1.0..=600.0).suffix(" s"));
                    } else {
                        ui.label(RichText::new(format!("{len:.0} s")).monospace().small().color(pal().text_dim));
                    }
                });
            } else if count == 0 {
                ui.label(RichText::new(tr("A crossing with lights needs the signal heads on the map: the game only runs a program that heads are linked to", "Перекрёстку со светофором нужны головки на карте: игра запускает программу, только если к ней привязаны головки")).small().color(pal().text_dim));
            }
        });

        // ---- the phase and what it shows (the window's "Traffic Light Phase" box)
        ui.add_space(3.0);
        if let Some(i) = self.light {
            let n = sheet.crossing.lights[i].phases.len();
            if self.phase.is_some_and(|p| p >= n) {
                self.phase = if n > 0 { Some(n - 1) } else { None };
            }
            if self.phase.is_none() && n > 0 {
                self.phase = Some(0);
            }
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(width - 12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Phase", "Фаза")).strong());
                    ui.label(RichText::new(format!("{} / {n}", self.phase.map(|p| p + 1).unwrap_or(0))).monospace().small().color(pal().text_dim));
                    if ui.add_enabled(self.phase.is_some_and(|p| p > 0), egui::Button::new(Icon::ChevronLeft.text(15.0)).small()).on_hover_text(tr("The phase before", "Предыдущая фаза")).clicked() {
                        self.phase = self.phase.map(|p| p - 1);
                    }
                    if ui.add_enabled(self.phase.is_some_and(|p| p + 1 < n), egui::Button::new(Icon::ChevronRight.text(15.0)).small()).on_hover_text(tr("The next phase", "Следующая фаза")).clicked() {
                        self.phase = self.phase.map(|p| p + 1);
                    }
                    if icons::small(ui, Icon::Add, tr("A phase", "Фаза")).clicked() {
                        let at = self.phase.map(|p| p + 1).unwrap_or(n);
                        self.phase = sheet.crossing.insert_phase(i, at);
                    }
                    if ui.add_enabled(self.phase.is_some(), egui::Button::new(Icon::Delete.text(15.0)).small()).on_hover_text(tr("Delete", "Удалить")).clicked() {
                        if let Some(p) = self.phase {
                            sheet.crossing.remove_phase(i, p);
                            let n = sheet.crossing.lights[i].phases.len();
                            self.phase = if n == 0 { None } else { Some(p.min(n - 1)) };
                        }
                    }
                });
                if let Some(p) = self.phase {
                    let mut state = sheet.crossing.lights[i].phases[p].state;
                    // (the states laid out three to a row, as the crossing editor's own list)
                    egui::Grid::new("crossing aspects").num_columns(3).spacing([8.0, 0.0]).max_col_width(width / 3.0 - 12.0).show(ui, |ui| {
                        for code in 0..=12 {
                            let label = RichText::new(format!("{code} {}", aspect_symbol(code))).small().color(theme::readable(aspect_color(code)));
                            ui.radio_value(&mut state, code, label).on_hover_text(format!("{} ({})", aspect_name(code), aspect_symbol(code)));
                            if code % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
                    if state != sheet.crossing.lights[i].phases[p].state {
                        sheet.crossing.lights[i].phases[p].state = state;
                    }
                    let mut det = sheet.crossing.lights[i].approach_dist;
                    let mut on = det.is_some();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("Duration", "Длительность")).small().color(pal().text_dim));
                        ui.add(egui::DragValue::new(&mut sheet.crossing.lights[i].phases[p].duration).speed(0.2).range(0.0..=900.0).suffix(" s"));
                        ui.separator();
                        if ui.checkbox(&mut on, tr("Detector", "Мелдер")).on_hover_text(tr("`[approachdist]`: how far before the stop line a vehicle registers a request", "`[approachdist]`: за сколько метров до стоп-линии машина запрашивает")).changed() {
                            det = if on { Some(det.unwrap_or(10.0).max(0.0)) } else { None };
                        }
                        if let Some(d) = det.as_mut() {
                            ui.add(egui::DragValue::new(d).speed(0.2).range(0.0..=200.0).suffix(" m"));
                        }
                    });
                    sheet.crossing.lights[i].approach_dist = det;
                    let sum = sheet.crossing.phases_sum();
                    let len = sheet.crossing.cycle_len();
                    if (sum - len).abs() > 0.5 {
                        ui.label(RichText::new(tr("The phases do not add up to the cycle: the last one holds to its end", "Фазы не складываются в цикл: последняя длится до его конца")).small().color(pal().text_dim));
                    }
                }
            });
        }

        // ---- the lights of the crossing, as the window's own list
        ui.add_space(3.0);
        egui::ScrollArea::vertical().id_salt("crossing light list").max_height(96.0).auto_shrink([false, true]).show(ui, |ui| {
            for (k, l) in sheet.crossing.lights.iter().enumerate() {
                let name = if l.name.trim().is_empty() { tr("(no name)", "(без имени)") } else { l.name.trim() };
                let color = l.phases.first().map(|p| theme::readable(aspect_color(p.state))).unwrap_or(pal().text_dim);
                if ui.selectable_label(self.light == Some(k), RichText::new(format!("{k}: {name}")).color(color)).clicked() {
                    self.light = Some(k);
                    self.phase = Some(0);
                }
            }
        });

        // ---- the request loops, as the numbers they are
        egui::CollapsingHeader::new(RichText::new(format!("{} ({})", tr("Request loops", "Петли запроса"), sheet.crossing.stops.len() + sheet.crossing.jumps.len())).small()).id_salt("crossing stops").default_open(false).show(ui, |ui| {
            let mut stop_gone = None;
            for (n, s) in sheet.crossing.stops.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("stop", "стоп")).small().color(pal().text_dim));
                    ui.add(egui::DragValue::new(&mut s[0]).speed(0.2).prefix("L"));
                    ui.add(egui::DragValue::new(&mut s[1]).speed(0.2).suffix(" s"));
                    ui.add(egui::DragValue::new(&mut s[2]).range(0.0..=1.0).speed(0.1).prefix("req "));
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        stop_gone = Some(n);
                    }
                });
            }
            if let Some(n) = stop_gone {
                sheet.crossing.stops.remove(n);
            }
            let mut jump_gone = None;
            for (n, j) in sheet.crossing.jumps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("jump", "переход")).small().color(pal().text_dim));
                    ui.add(egui::DragValue::new(&mut j[0]).speed(0.2).prefix("L"));
                    ui.add(egui::DragValue::new(&mut j[1]).speed(0.2).suffix(" s"));
                    ui.add(egui::DragValue::new(&mut j[2]).range(0.0..=1.0).speed(0.1).prefix("req "));
                    ui.add(egui::DragValue::new(&mut j[3]).speed(0.2).prefix(tr("to ", "к ")).suffix(" s"));
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        jump_gone = Some(n);
                    }
                });
            }
            if let Some(n) = jump_gone {
                sheet.crossing.jumps.remove(n);
            }
        });
    }

    /// The light program's timeline: a row per light, a column per second, each phase a block
    /// of its colour, the phase's number written in it - the traffic light window's grid.
    fn timeline_ui(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) {
        let cycle = sheet.crossing.cycle_len();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Timeline", "Временная диаграмма")).strong());
            ui.label(RichText::new(format!("{cycle:.0} s")).monospace().small().color(pal().text_dim));
            if icons::small(ui, Icon::ZoomOut, tr("Zoom out", "Отдалить")).clicked() {
                self.sec_px = (self.sec_px / 1.25).clamp(3.0, 80.0);
                self.sec_fit = false;
            }
            if icons::small(ui, Icon::ZoomIn, tr("Zoom in", "Приблизить")).clicked() {
                self.sec_px = (self.sec_px * 1.25).clamp(3.0, 80.0);
                self.sec_fit = false;
            }
            if ui.small_button(icons::labelled(Icon::Fit, tr("Fit", "Вписать"))).on_hover_text(tr("The whole cycle across the width (as the traffic light window has it)", "Весь цикл по ширине (как в окне светофора)")).clicked() {
                self.sec_fit = true;
            }
        });
        // (a second per pixel width the whole cycle fits in, until the zoom is used: the
        // window shows the program end to end, as OMSI's own does)
        if self.sec_fit && cycle > 0.0 {
            let room = (ui.available_width() - GUTTER - 24.0).max(120.0);
            self.sec_px = (room / cycle).clamp(2.0, 40.0);
        }
        ui.label(RichText::new(tr("Click a block to edit that phase; drag its right edge to change how long it lasts", "Нажмите на блок, чтобы править эту фазу; потяните его правый край, чтобы изменить её длительность")).small().color(pal().text_dim));

        let rows = sheet.crossing.lights.len();
        let size = Vec2::new((GUTTER + cycle * self.sec_px + 18.0).max(ui.available_width()), HEAD + rows.max(1) as f32 * ROW_H + 2.0);
        egui::ScrollArea::both().id_salt("crossing timeline").auto_shrink([false, false]).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            #[cfg(test)]
            {
                self.last_timeline = Some(rect);
            }
            let p = ui.painter_at(rect);
            let x = |t: f32| rect.left() + GUTTER + t * self.sec_px;
            let top = rect.top() + HEAD;
            p.rect_filled(rect, egui::CornerRadius::ZERO, pal().view);
            p.rect_filled(egui::Rect::from_min_max(rect.min, Pos2::new(rect.right(), top)), egui::CornerRadius::ZERO, Color32::from_rgb(38, 41, 38));

            // the seconds: a line each, a number every five
            let tick = if self.sec_px >= 9.0 { 1.0 } else if self.sec_px >= 4.5 { 2.0 } else { 5.0 };
            let mut t = 0.0f32;
            while t <= cycle + 0.01 {
                let major = (t % 5.0).abs() < 1e-3;
                let xa = x(t);
                p.line_segment([Pos2::new(xa, rect.top()), Pos2::new(xa, rect.bottom())], Stroke::new(1.0, Color32::from_white_alpha(if major { 42 } else { 14 })));
                if major && self.sec_px >= 7.0 || (t % 10.0).abs() < 1e-3 {
                    p.text(Pos2::new(xa + 2.0, rect.top() + 2.0), egui::Align2::LEFT_TOP, format!("{t:.0}"), egui::FontId::monospace(9.0), pal().view_text_dim);
                }
                t += tick;
            }

            // the lights, one row each
            let segs = sheet.crossing.timeline();
            for i in 0..rows {
                let y0 = top + i as f32 * ROW_H;
                let row = egui::Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y0 + ROW_H));
                if i % 2 == 1 {
                    p.rect_filled(row, egui::CornerRadius::ZERO, Color32::from_white_alpha(6));
                }
                if self.light == Some(i) {
                    p.rect_filled(egui::Rect::from_min_max(row.min, Pos2::new(rect.left() + GUTTER, row.bottom())), egui::CornerRadius::ZERO, Color32::from_rgb(46, 54, 48));
                }
                p.line_segment([Pos2::new(rect.left(), row.bottom()), Pos2::new(rect.right(), row.bottom())], Stroke::new(1.0, Color32::from_white_alpha(18)));
                let l = &sheet.crossing.lights[i];
                let name = if l.name.trim().is_empty() { "-" } else { l.name.trim() };
                p.text(Pos2::new(rect.left() + 5.0, y0 + ROW_H / 2.0), egui::Align2::LEFT_CENTER, format!("{i}  {name}"), egui::FontId::monospace(9.0), if self.light == Some(i) { HANDLE } else { pal().view_text_dim });
                p.line_segment([Pos2::new(rect.left() + GUTTER, y0), Pos2::new(rect.left() + GUTTER, y0 + ROW_H)], Stroke::new(1.0, Color32::from_white_alpha(28)));
                for s in segs.iter().filter(|s| s.light == i) {
                    let block = egui::Rect::from_min_max(
                        Pos2::new(x(s.start), y0 + 1.0),
                        Pos2::new(x(s.end).max(x(s.start) + 1.0), y0 + ROW_H - 1.0),
                    );
                    let fill = aspect_color(s.state);
                    p.rect_filled(block, egui::CornerRadius::ZERO, fill);
                    if s.own_end < s.end - 0.001 {
                        // (the last phase holds to the cycle's end: that tail is paler)
                        p.rect_filled(egui::Rect::from_min_max(Pos2::new(x(s.own_end), block.top()), block.max), egui::CornerRadius::ZERO, fill.gamma_multiply(0.55));
                    }
                    let on = self.light == Some(i) && self.phase == Some(s.phase);
                    if on {
                        p.rect_stroke(block, egui::CornerRadius::ZERO, Stroke::new(1.4, HANDLE), egui::StrokeKind::Inside);
                    }
                    if block.width() >= 13.0 {
                        p.text(block.center(), egui::Align2::CENTER_CENTER, s.phase.to_string(), egui::FontId::monospace(9.0), Color32::from_black_alpha(190));
                    }
                }
            }
            p.rect_stroke(rect, egui::CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(30)), egui::StrokeKind::Inside);

            // ---- the mouse
            let time_at = |pos: Pos2| ((pos.x - rect.left() - GUTTER) / self.sec_px).clamp(0.0, cycle);
            let row_at = |pos: Pos2| -> Option<usize> {
                if pos.y < top {
                    return None;
                }
                let i = ((pos.y - top) / ROW_H).floor() as usize;
                (i < rows).then_some(i)
            };
            let edge_near = |pos: Pos2| -> Option<(usize, usize)> {
                let i = row_at(pos)?;
                let near = segs.iter().find(|s| s.light == i && (x(s.end) - pos.x).abs() <= 4.0)?;
                Some((i, near.phase))
            };
            if resp.hovered() && resp.hover_pos().and_then(edge_near).is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.edge = None;
                // (where the press went down: by the time a drag starts the pointer has moved)
                let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                if let Some(pos) = origin {
                    if let Some(i) = row_at(pos) {
                        if pos.x < rect.left() + GUTTER {
                            self.light = Some(i);
                            self.phase = Some(0);
                        } else if let Some((l, ph)) = edge_near(pos) {
                            // (on a block's edge: that phase is the one being dragged)
                            self.light = Some(l);
                            self.phase = Some(ph);
                            self.edge = Some((l, ph));
                        } else if let Some(ph) = sheet.crossing.phase_at(i, time_at(pos)) {
                            self.light = Some(i);
                            self.phase = Some(ph);
                        }
                    }
                }
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let (Some((l, ph)), Some(pos)) = (self.edge, resp.interact_pointer_pos()) {
                    sheet.crossing.resize_phase(l, ph, time_at(pos));
                }
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                self.edge = None;
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if let Some(i) = row_at(pos) {
                        self.light = Some(i);
                        if pos.x < rect.left() + GUTTER {
                            self.phase = Some(0);
                        } else if let Some(ph) = sheet.crossing.phase_at(i, time_at(pos)) {
                            self.phase = Some(ph);
                        }
                    }
                }
            }
        });
    }

    fn save(&mut self, ed: &mut Editor, roots: &Roots, assets: &mut Assets, actions: &mut Vec<crate::ui::Action>) {
        let Some(Sel::Object(k, id)) = self.target else { return };
        let Some(sheet) = self.sheet.as_ref() else { return };
        let crossing = sheet.crossing.clone();
        // (the object may not be what this was opened on any more: another map, or an undo that
        // put the original back, which then gets the copy again)
        let now = ed.doc.as_ref().filter(|d| d.dir == self.map_dir).and_then(|d| d.object(k, id)).map(|o| o.file.clone());
        let on_ours = now.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&self.rel));
        let on_original = now.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&self.from_rel));
        if !on_ours && !on_original {
            self.message = Some((tr("The map has changed since this was opened: open the object again", "Карта изменилась с момента открытия: откройте объект заново").into(), true));
            return;
        }
        if crossing.helpers.iter().any(|h| h.spline.trim().is_empty()) {
            self.message = Some((tr("A spline helper has no road type: pick one or remove it", "У точки привязки нет типа дороги: выберите его или удалите точку").into(), true));
            return;
        }
        let text = sheet.text();
        // (in the object's own file: the map's object keeps naming the file it names, and the
        // file as it stood is kept as its `.bak`)
        if self.save_mode == SaveMode::InPlace {
            let abs = self.abs.clone();
            // (a `.bak` that was there before is not the editor's: it is kept, and not noted)
            let had_bak = crossing_edit::bak_path(&abs).exists();
            match crossing_edit::write_in_place(&abs, &text, &self.bytes, &crossing) {
                Ok(false) => {
                    self.seen = crossing;
                    // (nothing was written, but the view may still hold the old model)
                    actions.push(crate::ui::Action::CrossingSaved(self.rel.clone()));
                    self.message = Some((tr("Saved", "Сохранено").into(), false));
                    return;
                }
                Ok(true) => {
                    if !had_bak {
                        crossing_edit::baks::note(roots, &crossing_edit::bak_path(&abs));
                    }
                    // (`copied` stays as it was: the file is the object's own, not a copy the
                    // editor made, and "As a new file" must still make one rather than write
                    // over it)
                    if let Ok(b) = std::fs::read(&abs) {
                        self.bytes = b;
                    }
                    self.seen = crossing;
                    crate::hot::own_change();
                    assets.forget_object_model(&self.rel);
                    let _ = assets.object(&self.rel);
                    // (the GPU model too, and only that one: the catalogue is not read again)
                    actions.push(crate::ui::Action::CrossingSaved(self.rel.clone()));
                    self.message = Some((tr("Saved", "Сохранено").into(), false));
                    return;
                }
                Err(e) => {
                    self.message = Some((format!("{e} {}", tr("Save the crossing as a new file instead", "Сохраните перекрёсток как новый файл")), true));
                    return;
                }
            }
        }
        let fresh = !self.copied;
        let (rel, abs) = if self.copied {
            (self.rel.clone(), self.abs.clone())
        } else {
            let map = ed.doc.as_ref().map(crate::junction::folder_name).unwrap_or_else(|| "map".into());
            let stem = std::path::Path::new(&self.rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "crossing".into());
            match crossing_edit::copy_into(roots, &self.rel, &map, &stem) {
                Ok(r) => {
                    let a = omsi_cfg::resolve_path(&roots.content, &r);
                    (r, a)
                }
                Err(e) => {
                    self.message = Some((e.to_string(), true));
                    return;
                }
            }
        };
        if let Err(e) = crossing_edit::write_checked(&abs, &text, &self.bytes, &crossing) {
            if fresh {
                crossing_edit::discard_copy(roots, &rel);
            }
            self.message = Some((e.to_string(), true));
            return;
        }
        // (the mark that this file is the editor's own: the next save writes it in place)
        let _ = std::fs::write(sidecar(&abs), format!("{{\"from\": {:?}}}", self.from_rel));
        self.copied = true;
        self.rel = rel.clone();
        self.abs = abs.clone();
        if let Ok(b) = std::fs::read(&abs) {
            self.bytes = b;
        }
        self.seen = crossing;
        crate::hot::own_change();
        assets.forget_object_model(&rel);
        let _ = assets.object(&rel);
        if fresh || !on_ours {
            ed.set_object_file(k, id, &rel);
        }
        // (this object's model only: the catalogue is untouched, whatever file it came from)
        actions.push(crate::ui::Action::CrossingSaved(self.rel.clone()));
        self.message = Some((tr("Saved", "Сохранено").into(), false));
    }

}

#[cfg(test)]
mod tests;
