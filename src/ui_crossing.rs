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
    /// `Snap to nearby path` was pressed: snaps the selected path(s)' ends to the nearest nearby
    /// path end (external road/object lanes or other paths of this crossing) within `snap_reach_m`.
    snap_now: bool,
    /// Maximum horizontal distance (m) for `Snap to nearby path`.
    snap_reach_m: f64,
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
            snap_now: false,
            snap_reach_m: 2.0,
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
mod lights_panel;
mod paths_panel;
mod saving;
mod window;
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

    /// Pick every path of the crossing (`Ctrl+A` or the `Select all` button).
    pub fn select_all(&mut self) -> bool {
        if self.tab != Tab::Paths {
            return false;
        }
        let n = self.sheet.as_ref().map(|s| s.crossing.paths.len()).unwrap_or(0);
        if n == 0 {
            return false;
        }
        self.select_all_paths(n);
        true
    }

    /// Select all `n` paths while keeping the current active path focused if valid.
    fn select_all_paths(&mut self, n: usize) {
        if n == 0 {
            self.selected = None;
            self.multi.clear();
            self.anchor = None;
            return;
        }
        let first = self.selected.filter(|&i| i < n).unwrap_or(0);
        self.selected = Some(first);
        self.multi = (0..n).filter(|&i| i != first).collect();
        self.anchor = Some(first);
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
        Some(path_end_joint(p, at_end))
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
    /// openOMSI joins them. Its rule is geometric (`timetable::network`'s `LINK`,
    /// `LINK_RISE`, `LINK_TURN`): same kind, near enough across, in height and in heading - and it never reads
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

    /// External path ends around the crossing (other objects' paths and road splines' lanes)
    /// converted into this crossing object's own frame.
    fn gather_external_nearby(&self, ed: &Editor, assets: Option<&mut Assets>) -> Vec<Joint> {
        let mut out = Vec::new();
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
        out
    }

    /// Snap the selected path(s)' free ends to the nearest compatible nearby path end (external
    /// road/object lanes first, then other paths of this crossing) within `self.snap_reach_m`.
    pub fn snap_selected_to_nearby(&mut self, ed: &mut Editor, assets: Option<&mut Assets>) -> SnapResult {
        let sel = self.selection();
        if sel.is_empty() {
            return SnapResult::default();
        }
        let external = self.gather_external_nearby(ed, assets);
        let Some(mut next) = self.sheet.as_ref().map(|s| s.crossing.clone()) else {
            return SnapResult::default();
        };
        let res = snap_paths_to_nearby(&mut next, &sel, &external, self.snap_reach_m);
        if res.ends > 0 {
            self.push_undo();
            if let Some(sheet) = self.sheet.as_mut() {
                sheet.crossing = next;
            }
            self.rot_drag = None;
            self.snap_pool = None;
            let msg = format!("{}: {} ({})", tr("Snapped to nearby path", "Притянуто к соседнему пути"), res.ends, res.paths);
            ed.toast(msg.clone());
            self.message = Some((msg, false));
        } else {
            let msg = format!("{} ({:.1} m)", tr("No nearby path within reach", "Рядом нет пути в пределах расстояния"), self.snap_reach_m);
            ed.toast(msg.clone());
            self.message = Some((msg, false));
        }
        res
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
        out.extend(self.gather_external_nearby(ed, assets));
        log::trace!("crossing nearby: {} ends", out.len());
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

}

#[cfg(test)]
mod tests;
