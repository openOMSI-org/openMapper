//! The junction editor: a window of its own, like the spline editor, with the junction seen
//! from above (where everything is moved with the mouse: arms' ends and directions, corners'
//! radii and free curves, lanes and their widths, islands, crossings, stop lines and the ways
//! through) and in 3D beside it, the picked things' settings in a panel, its own undo.
//!
//! A junction starts from a template, from the roads that meet at a place on the map, or
//! from one the editor made (from its properties); it is put on the map at a place, where
//! its arms join the roads there, and built in one undo step of the map. Built, it stays
//! open to be changed and built again.

mod edit;
#[cfg(test)]
mod drive;
mod panel;
mod view2d;
mod view3d;

use std::collections::HashMap;
use std::rc::Rc;

use egui::{RichText, Vec2};
use glam::{DVec2, DVec3};

use crate::assets::Assets;
use crate::cjunction::geom::Plan;
use crate::cjunction::map::{Draft, Link, STUB};
use crate::cjunction::mesh::{Stuff, Tri};
use crate::cjunction::paths::PathRec;
use crate::cjunction::{Arm, Junction, Profile};
use crate::doc::{Sel, TileKey};
use crate::editor::{Editor, Tool as MapTool};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::library::{Category, Kind, Library};
use crate::render::{FrameExtras, OverlayPoint};
use crate::roads;
use crate::theme::pal;
use crate::ui::Action;

pub(crate) use edit::{Item, Selection};

/// How a junction is started from outside the window.
#[derive(Debug, Clone)]
enum Start {
    /// At a place: from the roads there.
    At(DVec2),
    /// The creator-made (or automatic) junction object there.
    Object(TileKey, i64),
}

/// What the next click on the map does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pick {
    /// Take the junction from the roads that meet there.
    Gather,
    /// Put the junction drawn here down there.
    Place,
}

/// What a drag on nothing in the plan does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    #[default]
    Select,
    /// Draw a raised island, corner by corner.
    Island,
    /// Draw a painted (hatched) island.
    Painted,
    /// Draw a zebra crossing.
    Crossing,
    /// Draw a way through from a lane in to a lane out.
    Connect,
}

/// Which views are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Views {
    #[default]
    Both,
    Plan,
    Solid,
}

/// A step of the editor's history: the junction and what was picked.
#[derive(Clone, PartialEq)]
struct Step {
    draft: Draft,
    placed: bool,
    sel: Selection,
}

/// The junction's shape, surfaces and paths, worked out once for each change.
type Worked = (Junction, Rc<Plan>, Rc<Vec<Tri>>, Rc<Vec<PathRec>>);
/// The same, as the views take it.
type Shown = (Rc<Plan>, Rc<Vec<Tri>>, Rc<Vec<PathRec>>);

pub struct ComplexJunctions {
    pub open: bool,
    /// The pointer is over the window or one of its fields has the keyboard: the map does not
    /// take the keys.
    pub takes_keys: bool,
    pub(crate) draft: Option<Draft>,
    /// The junction has a place on the map (its centre is where it goes).
    pub(crate) placed: bool,
    picking: Option<Pick>,
    start: Option<Start>,
    /// Checks without a person: arms to give a new junction, and build it at once.
    script_arms: Option<Vec<f64>>,
    script_build: bool,
    pub(crate) sel: Selection,
    pub(crate) tool: Tool,
    /// An island's corners being drawn.
    pub(crate) drawing: Vec<DVec2>,
    pub(crate) drag: Option<view2d::Drag>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    committed: Option<Step>,
    pub(crate) v2: view2d::Cam2,
    pub(crate) v3: view3d::Cam3,
    pub(crate) views: Views,
    pub(crate) show_paths: bool,
    pub(crate) show_walks: bool,
    pub(crate) snap: bool,
    road_search: String,
    /// Road types' cross-sections, read as the list shows them.
    profiles: HashMap<String, Option<Profile>>,
    /// Show only road types with so many lanes in and out.
    want_lanes: (Option<usize>, Option<usize>),
    message: Option<(String, bool)>,
    /// The junction as last built: while it is unchanged the map shows the real one.
    built: Option<(Junction, DVec2)>,
    maximised: bool,
    worked: Option<Worked>,
    /// How the plan was laid out last frame (the tests find things by it).
    pub(crate) last_view: Option<view2d::View>,
    /// The saved junction being edited (its path in the content folder), and the junction as
    /// last saved there (changes are what differs from it).
    pub(crate) asset: Option<String>,
    saved_as: Option<Junction>,
    /// The name being typed for Save as.
    naming: Option<String>,
    /// The junctions saved so far, as the Open menu lists them.
    saved_list: Vec<(String, String)>,
    /// Ctrl+S pressed: saved once the frame has the roots at hand.
    save_wanted: bool,
}

impl Default for ComplexJunctions {
    fn default() -> Self {
        ComplexJunctions {
            open: false,
            takes_keys: false,
            draft: None,
            placed: false,
            picking: None,
            start: None,
            script_arms: None,
            script_build: false,
            sel: Selection::new(),
            tool: Tool::Select,
            drawing: Vec::new(),
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            committed: None,
            v2: Default::default(),
            v3: Default::default(),
            views: Views::Both,
            show_paths: true,
            show_walks: true,
            snap: true,
            road_search: String::new(),
            profiles: HashMap::new(),
            want_lanes: (None, None),
            message: None,
            built: None,
            maximised: false,
            worked: None,
            last_view: None,
            asset: None,
            saved_as: None,
            naming: None,
            saved_list: Vec::new(),
            save_wanted: false,
        }
    }
}

/// How many steps back the history keeps.
const HISTORY: usize = 200;

/// A template to start from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Template {
    Cross,
    Tee,
    Wye,
    Five,
    TurnLanes,
    Slips,
    MainRoad,
    Lights,
}

impl Template {
    const ALL: [Template; 8] = [Template::Cross, Template::Tee, Template::Wye, Template::Five, Template::TurnLanes, Template::Slips, Template::MainRoad, Template::Lights];

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Template::Cross => (tr("Crossroads", "Перекрёсток"), tr("Four arms at right angles", "Четыре въезда под прямым углом")),
            Template::Tee => (tr("T junction", "Т-образный"), tr("A road ending at another that runs on", "Дорога, упирающаяся в другую, идущую дальше")),
            Template::Wye => (tr("Y junction", "Y-образный"), tr("Three arms, two of them at a sharp angle", "Три въезда, два под острым углом")),
            Template::Five => (tr("Five arms", "Пять въездов"), tr("Five arms at uneven angles", "Пять въездов под неравными углами")),
            Template::TurnLanes => (tr("Crossroads with turn lanes", "Перекрёсток с полосами поворота"), tr("Every arm widens to a lane of its own for turning across, with a splitter island", "Каждый въезд расширяется до отдельной полосы поворота через встречку, с направляющим островком")),
            Template::Slips => (tr("Crossroads with slip lanes", "Перекрёсток со съездами"), tr("Every corner has a slip lane cut off by an island, with a crossing over it", "На каждом углу съезд, отделённый островком, с переходом через него")),
            Template::MainRoad => (tr("T junction on a main road", "Т-образный на главной дороге"), tr("The road running through goes first; the side road gives way", "Сквозная дорога едет первой; второстепенная уступает")),
            Template::Lights => (tr("Crossroads with traffic lights", "Перекрёсток со светофорами"), tr("Turn lanes on every arm and lights in two stages, opposite arms together", "Полосы поворота на каждом въезде и светофоры в две стадии, встречные вместе")),
        }
    }

    fn make(self, road: &str, profile: &Profile, left_hand: bool) -> Junction {
        let hs: &[f64] = match self {
            Template::Tee | Template::MainRoad => &[0.0, 90.0, 270.0],
            Template::Wye => &[0.0, 140.0, 220.0],
            Template::Five => &[0.0, 65.0, 140.0, 215.0, 290.0],
            _ => &[0.0, 90.0, 180.0, 270.0],
        };
        let mut j = Junction { left_hand, ..Junction::default() };
        j.arms = hs.iter().map(|h| Arm { heading: *h, road: road.to_string(), profile: profile.clone(), ..Default::default() }).collect();
        j.sort();
        if self == Template::Lights {
            let mut j = Template::TurnLanes.make(road, profile, left_hand);
            j.control = crate::cjunction::Control::Lights;
            return j;
        }
        if self == Template::MainRoad {
            j.control = crate::cjunction::Control::Priority;
            j.major = j.arms.iter().filter(|a| a.heading == 90.0 || a.heading == 270.0).map(|a| a.id).collect();
        }
        match self {
            Template::TurnLanes => {
                for k in 0..j.arms.len() {
                    let id = j.arms[k].id;
                    edit::add_turn_lane(&mut j, id, false);
                    // (and a splitter: the lanes out move a metre and a half off the lanes in)
                    let mid = j.arms[k].gate_lanes().iter().filter(|g| g.way == crate::cjunction::Way::In).map(|g| g.x).fold(f64::NEG_INFINITY, f64::max);
                    let side = if j.arms[k].gate_lanes().iter().any(|g| g.way == crate::cjunction::Way::Out && g.x > mid) { 1.0 } else { -1.0 };
                    for g in j.arms[k].own_lanes().iter_mut().filter(|g| g.way == crate::cjunction::Way::Out) {
                        g.x += side * 1.5;
                    }
                    j.arms[k].corner = 10.0;
                }
            }
            Template::Slips => {
                for a in &mut j.arms {
                    a.corner = 22.0;
                    a.slip = Some(5.0);
                }
            }
            _ => {}
        }
        j
    }
}

impl ComplexJunctions {
    /// Open on the junction object `(k, id)`: one the creator made to be changed, an automatic
    /// one to be made again here.
    pub fn edit(&mut self, k: TileKey, id: i64) {
        self.open = true;
        self.start = Some(Start::Object(k, id));
    }

    /// Open and start at a place on the map (a check without a person: `arms`, the headings of
    /// a new junction; `build`, built at once).
    pub fn start_at(&mut self, at: DVec2, arms: Option<Vec<f64>>, build: bool) {
        self.open = true;
        self.start = Some(Start::At(at));
        self.script_arms = arms;
        self.script_build = build;
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// A junction to work on, its history begun afresh; `as_built` when it is one on the map,
    /// opened as it is.
    fn set_draft(&mut self, d: Option<Draft>, placed: bool, as_built: bool) {
        self.built = d.as_ref().filter(|_| as_built).map(|d| (d.junction.clone(), d.centre));
        self.undo.clear();
        self.redo.clear();
        self.placed = placed && d.is_some();
        self.committed = d.as_ref().map(|d| Step { draft: d.clone(), placed: self.placed, sel: Selection::new() });
        self.draft = d;
        self.sel.clear();
        self.drag = None;
        self.drawing.clear();
        self.v2.fitted = false;
        self.v3.fitted = false;
    }

    /// The junction's shape, surfaces and paths as they are now (worked out again only when it
    /// changed).
    fn worked(&mut self) -> Option<Shown> {
        let d = self.draft.as_ref()?;
        if self.worked.as_ref().map(|w| w.0 != d.junction).unwrap_or(true) {
            let plan = d.junction.plan();
            let tris = d.junction.triangles(&plan);
            let paths = d.junction.paths(&plan);
            self.worked = Some((d.junction.clone(), Rc::new(plan), Rc::new(tris), Rc::new(paths)));
        }
        self.worked.as_ref().map(|w| (w.1.clone(), w.2.clone(), w.3.clone()))
    }

    /// The junction on the map, as it will be: its surfaces, its paths, the roads to be laid
    /// on arms with none; what it takes the place of hidden.
    pub fn overlay(&self, cam: &crate::camera::Camera, x: &mut FrameExtras) {
        let Some(d) = self.draft.as_ref().filter(|_| self.open && self.placed) else { return };
        if self.built.as_ref().map(|(j, c)| *j == d.junction && *c == d.centre).unwrap_or(false) {
            return;
        }
        let j = &d.junction;
        let (plan, tris, paths) = match self.worked.as_ref().filter(|w| w.0 == *j) {
            Some(w) => (w.1.clone(), w.2.clone(), w.3.clone()),
            None => {
                let plan = j.plan();
                let tris = j.triangles(&plan);
                let paths = j.paths(&plan);
                (Rc::new(plan), Rc::new(tris), Rc::new(paths))
            }
        };
        let origin = d.centre.extend(d.z);
        for t in tris.iter() {
            let c = t.stuff.colour();
            let c = if t.stuff == Stuff::Asphalt { [c[0], c[1], c[2], 1.0] } else { c };
            for p in t.p {
                x.solid.push(OverlayPoint { pos: origin + p + DVec3::Z * 0.01, color: c });
            }
        }
        let lw = (cam.distance * 0.0006).clamp(0.02, 0.4) as f32;
        for p in paths.iter() {
            if (p.kind == 0 && !self.show_paths) || (p.kind == 1 && !self.show_walks) {
                continue;
            }
            let n = (p.seg.length / 0.75).ceil().max(1.0) as usize;
            let pts: Vec<DVec3> = (0..=n).map(|i| { let s = p.seg.length * i as f64 / n as f64; origin + p.seg.point(s).extend(p.z0 + (p.z1 - p.z0) * s / p.seg.length.max(1e-9) + 0.12) }).collect();
            let colour = if p.kind == 0 { [1.0, 0.78, 0.2, 0.9] } else { [0.35, 0.8, 1.0, 0.9] };
            for w in pts.windows(2) {
                crate::editor::line(&mut x.overlay, cam, w[0], w[1], lw, colour);
            }
            if p.kind == 0 {
                crate::editor::chevrons(&mut x.overlay, cam, &pts, lw, (lw as f64 * 5.0).clamp(0.16, 0.55), (cam.distance * 0.08).clamp(6.0, 30.0), true, false, colour);
            }
        }
        for (i, (a, ap)) in j.arms.iter().zip(&plan.arms).enumerate() {
            let end = origin + a.at(ap.reach, 0.0).extend(j.rise(a.at(ap.reach, 0.0)) + 0.2);
            let picked = self.sel.iter().any(|s| s.arm() == Some(a.id));
            let colour = if picked { [1.0, 0.62, 0.15, 0.95] } else { [1.0, 1.0, 1.0, 0.75] };
            crate::editor::disc(&mut x.overlay, cam, end, (cam.distance * 0.006).clamp(0.15, 2.0) as f32, colour);
            // the road to be laid where an arm has none
            if d.links.get(i).copied().flatten().is_none() && !a.road.is_empty() {
                let p = d.centre + a.at(ap.reach, 0.0);
                let z = d.z + j.rise(a.at(ap.reach, 0.0)) - a.profile.road_z;
                let s = omsi_map::MapSpline { file: a.road.clone(), pos: [p.x, p.y, z], heading: a.heading, length: STUB, ..Default::default() };
                x.ghost_splines.push((a.road.clone(), s, [0.55, 0.8, 1.0, 0.45]));
            }
        }
        for (k, id) in &d.replaces {
            x.resized.push((Sel::Object(*k, *id), DVec3::ZERO));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor, lib: &Library, roots: Option<&Roots>, assets: Option<&mut Assets>, view: DVec2, actions: &mut Vec<Action>) {
        self.takes_keys = false;
        if !self.open {
            if self.picking.take().is_some() {
                ed.pick_mode = false;
            }
            return;
        }
        let Some(assets) = assets else { return };
        // (a start waits for the catalogue: its first road type is the one new arms get)
        if (self.start.is_some() || self.draft.is_none()) && lib.scanning {
            return;
        }
        let road = if self.start.is_some() || self.draft.is_none() || (self.picking.is_some() && ed.picked.is_some()) { default_road(ed, lib, assets) } else { None };
        self.take_start(ed, roots, assets, road.as_deref());
        self.take_pick(ed, roots, assets, road.as_deref());
        if self.draft.is_none() {
            let road = road.unwrap_or_default();
            let profile = assets.spline_wait(&road, 2000).map(|m| Profile::read(&m, false, false)).unwrap_or_default();
            let left = ed.doc.as_ref().map(|d| d.global.left_hand_traffic).unwrap_or(false);
            let d = Draft { junction: Template::Cross.make(&road, &profile, left), centre: view, links: vec![None; 4], ..Default::default() };
            self.set_draft(Some(d), false, false);
        }
        if self.picking.is_some() {
            self.picking_bar(ctx, ed);
            return;
        }
        let mut open = true;
        let name = self.draft.as_ref().map(|d| d.junction.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("not saved", "не сохранён").to_string());
        let changed = self.asset.is_some() && self.saved_as.as_ref() != self.draft.as_ref().map(|d| &d.junction);
        let title = format!("{} · {name}{}", tr("Junction editor", "Редактор перекрёстков"), if changed { " •" } else { "" });
        let screen = ctx.content_rect();
        let mut w = egui::Window::new(title).id(egui::Id::new("junction_editor")).open(&mut open).collapsible(false).resizable(true).min_size(Vec2::new(760.0, 480.0));
        if self.maximised {
            w = w.fixed_rect(screen.shrink(4.0));
        } else {
            let size = Vec2::new((screen.width() * 0.9).min(1560.0), (screen.height() - 80.0).min(940.0));
            w = w.default_size(size).default_pos(egui::pos2(screen.center().x - size.x * 0.5, screen.top() + 34.0));
        }
        let shown = w.show(ctx, |ui| {
            let Some((plan, tris, paths)) = self.worked() else { return };
            self.keys(ui, &plan);
            self.toolbar(ui, ed, roots, lib, assets, &plan, actions);
            if std::mem::take(&mut self.save_wanted) {
                self.save(roots, actions, false);
            }
            self.name_prompt(ui, roots, actions);
            ui.separator();
            // (the parts laid into the room the window has, never asking for more)
            let area = ui.available_rect_before_wrap();
            let (panel_w, status_h, gap) = (330.0, 40.0, 8.0);
            let body_bottom = (area.bottom() - status_h - gap).max(area.top() + 200.0);
            let views_rect = egui::Rect::from_min_max(area.min, egui::pos2((area.right() - panel_w - gap).max(area.left() + 300.0), body_bottom));
            let panel_rect = egui::Rect::from_min_max(egui::pos2(views_rect.right() + gap, area.top()), egui::pos2(area.right(), body_bottom));
            let status_rect = egui::Rect::from_min_max(egui::pos2(area.left(), body_bottom + gap), egui::pos2(area.right(), area.bottom()));
            {
                let mut c = part(ui, views_rect);
                let size = c.available_size();
                match self.views {
                    Views::Both => {
                        c.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let w = (size.x - 6.0) * 0.5;
                            view2d::show(self, ui, Vec2::new(w, size.y), &plan, &tris, &paths);
                            view3d::show(self, ui, Vec2::new(w, size.y), &plan, &tris, &paths);
                        });
                    }
                    Views::Plan => view2d::show(self, &mut c, size, &plan, &tris, &paths),
                    Views::Solid => view3d::show(self, &mut c, size, &plan, &tris, &paths),
                }
            }
            {
                let mut c = part(ui, panel_rect);
                egui::ScrollArea::vertical().id_salt("junction_panel").auto_shrink([false, false]).show(&mut c, |ui| {
                    ui.set_width(panel_w - 14.0);
                    panel::panel(self, ui, ed, &plan, lib, assets, actions);
                });
            }
            self.status(&mut part(ui, status_rect), &plan);
            ui.allocate_rect(egui::Rect::from_min_max(area.min, status_rect.max), egui::Sense::hover());
        });
        if let Some(r) = &shown {
            let over = ctx.pointer_hover_pos().is_some_and(|p| r.response.rect.contains(p));
            self.takes_keys = over || ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input();
        }
        // (an arm turned past its neighbour: the order round put right)
        if let Some(d) = self.draft.as_mut()
            && d.junction.arms.windows(2).any(|w| w[0].heading > w[1].heading)
            && self.drag.is_none()
        {
            d.sort();
        }
        self.settle(ctx);
        if let (Some(roots), true) = (roots, std::mem::take(&mut self.script_build)) {
            self.build(ed, roots);
        }
        if !open {
            self.open = false;
            self.drag = None;
            self.drawing.clear();
        }
    }

    /// The bar shown while a place on the map is being picked.
    fn picking_bar(&mut self, ctx: &egui::Context, ed: &mut Editor) {
        let text = match self.picking {
            Some(Pick::Gather) => tr("Click where the roads meet: their ends become the junction's arms", "Щёлкните там, где сходятся дороги: их концы станут въездами перекрёстка"),
            _ => tr("Click where the junction goes: its arms join the roads they reach there", "Щёлкните, где будет перекрёсток: его въезды присоединятся к дорогам, до которых достанут"),
        };
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new(tr("Junction editor", "Редактор перекрёстков")).id(egui::Id::new("junction_pick")).collapsible(false).resizable(false).title_bar(false).anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 40.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(icons::labelled(Icon::Focus, text));
                cancel |= ui.button(tr("Cancel", "Отмена")).on_hover_text(tr("Back to the editor (Esc)", "Назад в редактор (Esc)")).clicked();
            });
        });
        if cancel {
            self.picking = None;
            ed.pick_mode = false;
        }
    }

    /// A start asked for (by a check, from an object's properties) taken up.
    fn take_start(&mut self, ed: &mut Editor, roots: Option<&Roots>, assets: &mut Assets, road: Option<&str>) {
        let Some(start) = self.start.take() else { return };
        let Some(doc) = ed.doc.as_ref() else { return };
        let d = match start {
            Start::At(at) => {
                let mut d = Draft::gather(doc, roots, assets, at, road);
                // (OPENMAPPER_CJ_TEMPLATE=cross|tee|wye|five|turn|slips: a check starts from a template)
                if let Ok(t) = std::env::var("OPENMAPPER_CJ_TEMPLATE") {
                    let t = match t.as_str() {
                        "tee" => Template::Tee,
                        "wye" => Template::Wye,
                        "five" => Template::Five,
                        "turn" => Template::TurnLanes,
                        "slips" => Template::Slips,
                        "main" => Template::MainRoad,
                        "lights" => Template::Lights,
                        _ => Template::Cross,
                    };
                    let (road, profile) = d.junction.arms.first().map(|a| (a.road.clone(), a.profile.clone())).unwrap_or_default();
                    d.junction = t.make(&road, &profile, d.junction.left_hand);
                    d.links = vec![None; d.junction.arms.len()];
                    d.junction.left_hand = doc.global.left_hand_traffic;
                }
                if let Some(hs) = self.script_arms.take().filter(|hs| hs.len() >= 2) {
                    let road = d.junction.arms.first().map(|a| (a.road.clone(), a.profile.clone()));
                    let (road, profile) = road.unwrap_or_default();
                    d.junction = Junction { left_hand: d.junction.left_hand, ..Junction::default() };
                    d.junction.arms = hs.iter().map(|h| Arm { heading: *h, road: road.clone(), profile: profile.clone(), ..Default::default() }).collect();
                    d.links = vec![None; hs.len()];
                    d.sort();
                }
                Some(d)
            }
            // (a junction saved under a name: that file, every copy of it)
            Start::Object(k, id) if doc.object(k, id).is_some_and(|o| crate::cjunction::is_saved_junction(&o.file)) => {
                let rel = doc.object(k, id).map(|o| o.file.clone()).unwrap_or_default();
                if let Some(r) = roots {
                    self.open_asset(r, &rel);
                }
                return;
            }
            Start::Object(k, id) => match roots.and_then(|r| Draft::open(doc, r, k, id)) {
                Some(d) => Some(d),
                None => doc.object(k, id).map(|o| doc.object_world(k, o, true).truncate()).map(|p| Draft::gather(doc, roots, assets, p, road)),
            },
        };
        if let Some(d) = &d {
            ed.look_request = Some(d.centre);
            self.message = Some((describe(d), false));
        }
        let opened = ed.doc.as_ref().map(|doc| d.as_ref().map(|d| made_here(doc, d)).unwrap_or(false)).unwrap_or(false);
        self.set_draft(d, true, opened);
        // (OPENMAPPER_CJ_PICK=arm:2, lane:2:1, corner:1 or link:3, counted from 1: picked, for
        // checks without a person at the screen)
        if let (Ok(pick), Some(d)) = (std::env::var("OPENMAPPER_CJ_PICK"), self.draft.as_ref()) {
            let v: Vec<&str> = pick.split(':').collect();
            let n = |k: usize| v.get(k).and_then(|x| x.parse::<usize>().ok()).map(|x| x.saturating_sub(1));
            let j = &d.junction;
            let arm = n(1).and_then(|i| j.arms.get(i));
            let it = match v[0] {
                "arm" => arm.map(|a| Item::Arm(a.id)),
                "corner" => arm.map(|a| Item::Corner(a.id)),
                "lane" => arm.and_then(|a| n(2).and_then(|k| a.gate_lanes().get(k).map(|l| Item::Lane(a.id, l.id)))),
                "link" => n(1).and_then(|k| j.plan().links.get(k).map(|l| Item::Link(l.key))),
                _ => None,
            };
            self.sel = it.into_iter().collect();
        }
    }

    /// The place clicked on the map while picking.
    fn take_pick(&mut self, ed: &mut Editor, roots: Option<&Roots>, assets: &mut Assets, road: Option<&str>) {
        let Some(what) = self.picking else { return };
        ed.pick_mode = true;
        if ed.tool != MapTool::Select {
            ed.set_tool(MapTool::Select);
        }
        let Some((hit, at)) = ed.picked.take() else { return };
        self.picking = None;
        ed.pick_mode = false;
        let Some(at) = at else { return };
        let Some(doc) = ed.doc.as_ref() else { return };
        match what {
            Pick::Gather => {
                // (a junction the creator made, clicked: that one)
                let d = match hit {
                    Some(Sel::Object(k, id)) if doc.object(k, id).map(|o| crate::cjunction::is_creator_object(&o.file)).unwrap_or(false) => roots.and_then(|r| Draft::open(doc, r, k, id)),
                    _ => None,
                };
                let d = d.unwrap_or_else(|| Draft::gather(doc, roots, assets, at.truncate(), road));
                self.message = Some((describe(&d), false));
                let opened = made_here(doc, &d);
                if opened {
                    self.set_draft(Some(d), true, true);
                } else {
                    // (one step of the editor's history: the junction drawn before comes back with Ctrl+Z)
                    self.draft = Some(d);
                    self.placed = true;
                    self.built = None;
                    self.sel.clear();
                    self.v2.fitted = false;
                    self.v3.fitted = false;
                }
            }
            Pick::Place => {
                let Some(d) = self.draft.as_mut() else { return };
                let joined = d.attach(doc, assets, at.truncate());
                self.placed = true;
                self.built = None;
                let n = d.junction.arms.len();
                self.message = Some((format!("{}: {joined} / {n} {}", tr("Put on the map", "Поставлен на карту"), tr("arms joined to roads there; the others get a new road", "въездов присоединены к дорогам; остальные получат новую дорогу")), false));
                self.v2.fitted = false;
            }
        }
    }

    /// Close the history step when the junction changed and nothing is held (a drag, a number
    /// being typed): a drag and a typed number are one step each.
    fn settle(&mut self, ctx: &egui::Context) {
        let held = self.drag.is_some() || ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some());
        let Some(d) = &self.draft else { return };
        if held {
            return;
        }
        let now = Step { draft: d.clone(), placed: self.placed, sel: self.sel.clone() };
        match &mut self.committed {
            Some(c) if c.draft != now.draft || c.placed != now.placed => {
                let before = std::mem::replace(c, now);
                self.undo.push(before);
                if self.undo.len() > HISTORY {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            Some(c) => c.sel = now.sel,
            None => self.committed = Some(now),
        }
    }

    fn restore(&mut self, s: Step) {
        self.sel = edit::valid(&s.draft.junction, &s.sel);
        self.draft = Some(s.draft);
        self.placed = s.placed;
        self.drag = None;
    }

    pub(crate) fn undo(&mut self) {
        // (an edit not yet closed is undone first)
        if let (Some(c), Some(d)) = (&self.committed, &self.draft)
            && (c.draft != *d || c.placed != self.placed)
        {
            let c = c.clone();
            self.restore(c);
            return;
        }
        if let Some(s) = self.undo.pop() {
            if let Some(c) = self.committed.replace(s.clone()) {
                self.redo.push(c);
            }
            self.restore(s);
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            if let Some(c) = self.committed.replace(s.clone()) {
                self.undo.push(c);
            }
            self.restore(s);
        }
    }

    /// The editor's keys, while the pointer is over the window and no field is typed in.
    fn keys(&mut self, ui: &mut egui::Ui, plan: &Plan) {
        let over = ui.ctx().pointer_hover_pos().is_some_and(|p| ui.max_rect().contains(p) || ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
        if !over || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (cmd, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: egui::Key| ui.input(|i| i.key_pressed(k));
        if cmd && pressed(egui::Key::S) {
            self.save_wanted = true;
        } else if cmd && pressed(egui::Key::Z) && !shift {
            self.undo();
        } else if cmd && (pressed(egui::Key::Y) || (pressed(egui::Key::Z) && shift)) {
            self.redo();
        } else if cmd && pressed(egui::Key::D) {
            self.duplicate();
        } else if cmd && pressed(egui::Key::A) {
            self.select_all(plan);
        } else if pressed(egui::Key::Enter) && !self.drawing.is_empty() {
            self.finish_island();
        } else if pressed(egui::Key::Backspace) && !self.drawing.is_empty() {
            self.drawing.pop();
        } else if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            self.delete();
        } else if pressed(egui::Key::Escape) {
            if !self.drawing.is_empty() {
                self.drawing.clear();
            } else if self.tool != Tool::Select {
                self.tool = Tool::Select;
            } else {
                self.sel.clear();
            }
            self.drag = None;
        } else if !cmd && pressed(egui::Key::F) {
            self.v2.fitted = false;
            self.v3.fitted = false;
        } else if !cmd && pressed(egui::Key::M) {
            self.mirror();
        } else if !cmd {
            for (k, t) in [(egui::Key::V, Tool::Select), (egui::Key::I, Tool::Island), (egui::Key::H, Tool::Painted), (egui::Key::C, Tool::Crossing), (egui::Key::L, Tool::Connect)] {
                if pressed(k) {
                    self.set_tool(t);
                }
            }
        }
    }

    pub(crate) fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.drawing.clear();
        self.drag = None;
    }

    fn select_all(&mut self, plan: &Plan) {
        let Some(d) = &self.draft else { return };
        let j = &d.junction;
        self.sel = j.islands.iter().map(|i| Item::Island(i.id)).chain(j.crossings.iter().map(|c| Item::Crossing(c.id))).collect();
        if self.sel.is_empty() {
            self.sel = j.arms.iter().map(|a| Item::Arm(a.id)).collect();
        }
        let _ = plan;
    }

    /// The island being drawn made (three corners at least).
    pub(crate) fn finish_island(&mut self) {
        let pts = std::mem::take(&mut self.drawing);
        if pts.len() < 3 {
            return;
        }
        let raised = self.tool != Tool::Painted;
        if let Some(d) = self.draft.as_mut() {
            let id = edit::add_island(&mut d.junction, pts, raised);
            self.sel = Selection::from([Item::Island(id)]);
        }
    }

    pub(crate) fn delete(&mut self) {
        let Some(d) = self.draft.as_mut() else { return };
        if self.sel.is_empty() {
            return;
        }
        if let Some(m) = edit::delete(d, &self.sel) {
            self.message = Some((m, true));
        }
        self.sel = edit::valid(&d.junction, &self.sel);
        // (what was deleted is no longer picked; what was changed stays picked)
        self.sel.retain(|i| !matches!(i, Item::Link(_) | Item::Island(_) | Item::Crossing(_) | Item::IslandPt(..) | Item::Arm(_) | Item::Lane(..)));
        let j = &d.junction;
        self.sel = edit::valid(j, &self.sel);
    }

    pub(crate) fn duplicate(&mut self) {
        let Some(d) = self.draft.as_mut() else { return };
        let copies = edit::duplicate(d, &self.sel);
        if !copies.is_empty() {
            self.sel = copies;
        }
    }

    pub(crate) fn mirror(&mut self) {
        let Some(d) = self.draft.as_mut() else { return };
        if let Some(m) = edit::mirror(d, &self.sel) {
            self.message = Some((m, true));
        }
    }

    /// A template to start from, of the road type of the arm picked (else the first arm's).
    fn use_template(&mut self, t: Template, ed: &Editor) {
        let Some(d) = self.draft.as_mut() else { return };
        let like = self.sel.iter().find_map(|i| i.arm()).and_then(|a| d.junction.arm_at(a)).or(if d.junction.arms.is_empty() { None } else { Some(0) });
        let (road, profile) = like.map(|i| (d.junction.arms[i].road.clone(), d.junction.arms[i].profile.clone())).unwrap_or_default();
        let left = ed.doc.as_ref().map(|d| d.global.left_hand_traffic).unwrap_or(d.junction.left_hand);
        let junction = t.make(&road, &profile, left);
        let n = junction.arms.len();
        d.junction = junction;
        d.links = vec![None; n];
        // (a junction placed stays where it is, joined again to the roads there)
        if self.placed
            && let Some(doc) = ed.doc.as_ref()
        {
            let _ = doc;
            self.placed = false;
            self.message = Some((tr("A new junction: put it on the map again to join it to the roads there", "Новый перекрёсток: поставьте его на карту снова, чтобы присоединить к дорогам").to_string(), false));
        }
        self.sel.clear();
        self.v2.fitted = false;
        self.v3.fitted = false;
    }

    #[allow(clippy::too_many_arguments)]
    fn toolbar(&mut self, ui: &mut egui::Ui, ed: &mut Editor, roots: Option<&Roots>, lib: &Library, assets: &mut Assets, plan: &Plan, actions: &mut Vec<Action>) {
        let _ = (lib, assets);
        ui.horizontal_wrapped(|ui| {
            ui.menu_button(icons::labelled(Icon::NewFile, tr("New", "Новый")), |ui| {
                for t in Template::ALL {
                    let (name, hint) = t.label();
                    if ui.button(name).on_hover_text(hint).clicked() {
                        self.use_template(t, ed);
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(tr("Start again from a template, with the road type of the arm picked (Ctrl+Z takes it back)", "Начать заново с шаблона, с типом дороги выбранного въезда (Ctrl+Z отменяет)"));
            let r = ui.menu_button(icons::labelled(Icon::Open, tr("Open", "Открыть")), |ui| {
                if self.saved_list.is_empty() {
                    ui.label(RichText::new(tr("No junction saved yet", "Пока нет сохранённых перекрёстков")).small().color(pal().text_dim));
                }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (name, rel) in self.saved_list.clone() {
                        if ui.button(&name).on_hover_text(&rel).clicked() {
                            if let Some(r) = roots {
                                self.open_asset(r, &rel);
                            }
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.button(icons::labelled(Icon::Focus, tr("From the map…", "С карты…"))).on_hover_text(tr("Click on the map where roads meet: their ends become the arms, a road running past is cut in two, a junction there is taken over (one made here opens to be changed)", "Щёлкните на карте, где сходятся дороги: их концы станут въездами, дорога мимо будет разрезана надвое, перекрёсток там будет заменён (сделанный здесь откроется для правки)")).clicked() {
                    self.picking = Some(Pick::Gather);
                    ed.picked = None;
                    ui.close();
                }
            });
            if r.response.on_hover_text(tr("Open a junction saved before, to change it (every copy on the maps changes with it), or take one from the roads on the map", "Открыть сохранённый перекрёсток, чтобы изменить его (все копии на картах изменятся с ним), или взять с дорог карты")).clicked() {
                self.saved_list = roots.map(crate::cjunction::map::saved).unwrap_or_default();
            }
            let r = ui.add_enabled(roots.is_some(), egui::Button::new(icons::labelled(Icon::Save, tr("Save", "Сохранить"))));
            if r.on_hover_text(tr("Save the junction as one object of its own in the content folder (Ctrl+S): its surfaces, every lane's and footway's path, its lights and the points roads join it at. It shows in the objects' catalogue and is placed like any object, as many times as you like; saved again, every copy changes", "Сохранить перекрёсток одним объектом в папке контента (Ctrl+S): поверхности, пути всех полос и тротуаров, светофоры и точки, где к нему присоединяются дороги. Он появится в каталоге объектов и ставится как любой объект, сколько угодно раз; при повторном сохранении меняются все копии")).clicked() {
                self.save(roots, actions, false);
            }
            if ui.add_enabled(roots.is_some(), egui::Button::new(tr("Save as…", "Сохранить как…"))).on_hover_text(tr("Save it under another name: a junction of its own", "Сохранить под другим именем: отдельный перекрёсток")).clicked() {
                self.save(roots, actions, true);
            }
            let r = ui.add_enabled(roots.is_some() && ed.doc.is_some(), egui::Button::new(icons::labelled(Icon::Objects, tr("Place on the map", "Поставить на карту"))));
            if r.on_hover_text(tr("Save it, then place copies with the Objects tool: each clicks onto the road ends near it, turned to meet them", "Сохранить и ставить копии инструментом «Объекты»: каждая защёлкивается на концах дорог рядом, повернувшись к ним")).clicked() && self.save(roots, actions, false)
                && let Some(rel) = self.asset.clone()
            {
                ed.set_tool(MapTool::Objects);
                ed.object_type = Some(rel);
                ed.toast(tr("Click on the map to place the junction: it clicks onto the road ends near it", "Щёлкните на карте, чтобы поставить перекрёсток: он защёлкнется на концах дорог рядом"));
                self.open = false;
            }
            let roads_set = self.draft.as_ref().map(|d| d.junction.arms.iter().all(|a| !a.road.is_empty())).unwrap_or(false);
            let again = self.draft.as_ref().is_some_and(|d| d.replaces.iter().any(|(k, id)| ed.doc.as_ref().and_then(|doc| doc.object(*k, *id)).map(|o| crate::cjunction::is_creator_object(&o.file)).unwrap_or(false)));
            ui.menu_button(icons::labelled(Icon::Map, tr("Build into the roads", "Встроить в дороги")), |ui| {
                ui.label(RichText::new(tr("One junction made for one place: the roads there are cut back or carried on to it", "Перекрёсток для одного места: дороги там обрезаются или продлеваются до него")).small().color(pal().text_dim));
                let place = if self.placed { tr("Move on the map…", "Переставить…") } else { tr("Put on the map…", "Поставить на карту…") };
                let r = ui.add_enabled(ed.doc.is_some(), egui::Button::new(icons::labelled(Icon::Focus, place)));
                if r.on_hover_text(tr("Click on the map where the junction goes: each arm joins the road whose free end it reaches there (taking its direction and type), the others get a new road. Nothing is built until you build it", "Щёлкните на карте, где будет перекрёсток: каждый въезд присоединится к дороге, свободный конец которой он достаёт (приняв её направление и тип), остальные получат новую дорогу. Ничего не строится, пока вы не построите")).clicked() {
                    self.picking = Some(Pick::Place);
                    ed.picked = None;
                    ui.close();
                }
                let can = roots.is_some() && self.placed && plan.problems.is_empty() && roads_set;
                let label = if again { tr("Apply on the map", "Применить на карте") } else { tr("Build on the map", "Построить на карте") };
                let r = ui.add_enabled(can, egui::Button::new(icons::labelled(Icon::Build, label)));
                let r = r.on_hover_text(tr("Puts the junction on the map as one object with its lanes and footways: the roads on the map are cut back or carried on to its arms, arms with no road get a 20 m road, the ground is brought to it. One step: Ctrl+Z on the map takes it back", "Ставит перекрёсток на карту одним объектом с полосами и тротуарами: дороги карты обрезаются или продлеваются до въездов, въезды без дороги получают дорогу 20 м, грунт подгоняется. Один шаг: Ctrl+Z на карте отменяет"));
                let r = r.on_disabled_hover_text(if !self.placed { tr("Put it on the map first", "Сначала поставьте его на карту") } else { tr("Put right what the line at the bottom marks red first (every arm needs a road type)", "Сначала исправьте отмеченное красным внизу (каждому въезду нужен тип дороги)") });
                if r.clicked()
                    && let Some(roots) = roots
                {
                    self.build(ed, roots);
                    ui.close();
                }
            })
            .response
            .on_hover_text(tr("Instead of a saved object: build this junction into the roads at one place on the map", "Вместо сохранённого объекта: встроить перекрёсток в дороги в одном месте карты"));
            ui.separator();
            if ui.add_enabled(!self.undo.is_empty() || self.committed.as_ref().is_some_and(|c| Some(&c.draft) != self.draft.as_ref()), egui::Button::new(Icon::Undo.text(17.0))).on_hover_text(tr("Undo in the editor (Ctrl+Z)", "Отменить в редакторе (Ctrl+Z)")).clicked() {
                self.undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(Icon::Redo.text(17.0))).on_hover_text(tr("Redo in the editor (Ctrl+Y)", "Повторить в редакторе (Ctrl+Y)")).clicked() {
                self.redo();
            }
            ui.separator();
            for (t, icon, hint) in [
                (Tool::Select, Icon::Select, tr("Pick and drag (V): handles reshape, islands and crossings move", "Выбор и перетаскивание (V): ручки меняют форму, островки и переходы двигаются")),
                (Tool::Island, Icon::Polygon, tr("Draw a raised island with a kerb, corner by corner (I)", "Нарисовать приподнятый островок с бордюром, угол за углом (I)")),
                (Tool::Painted, Icon::Texture, tr("Draw a painted island: hatching on the road (H)", "Нарисовать островок разметкой: штриховка на дороге (H)")),
                (Tool::Crossing, Icon::Walk, tr("Draw a zebra crossing anywhere, from footway or island to footway or island (C)", "Нарисовать пешеходный переход где угодно, от тротуара или островка к тротуару или островку (C)")),
                (Tool::Connect, Icon::Link, tr("Draw a way through from a lane coming in to a lane going out (L)", "Провести путь от входящей полосы к выходящей (L)")),
            ] {
                if ui.selectable_label(self.tool == t, icon.text(17.0)).on_hover_text(hint).clicked() {
                    self.set_tool(t);
                }
            }
            ui.separator();
            let some = !self.sel.is_empty();
            if ui.add_enabled(some, egui::Button::new(Icon::Delete.text(17.0))).on_hover_text(tr("Delete what is picked (Del): a way through is taken away, a corner goes back to round", "Удалить выбранное (Del): путь убирается, угол становится обычным скруглённым")).clicked() {
                self.delete();
            }
            if ui.add_enabled(some, egui::Button::new(Icon::Duplicate.text(17.0))).on_hover_text(tr("Duplicate what is picked (Ctrl+D): islands, crossings, lanes, arms", "Дублировать выбранное (Ctrl+D): островки, переходы, полосы, въезды")).clicked() {
                self.duplicate();
            }
            if ui.button(Icon::Flip.text(17.0)).on_hover_text(tr("Mirror (M): the islands and crossings picked about their middle; with nothing of them picked, the whole junction east to west", "Отразить (M): выбранные островки и переходы относительно их середины; если их не выбрано, весь перекрёсток с востока на запад")).clicked() {
                self.mirror();
            }
            ui.separator();
            for (v, label, hint) in [
                (Views::Both, tr("2D + 3D", "2D + 3D"), tr("The plan and the junction in 3D side by side", "План и перекрёсток в 3D рядом")),
                (Views::Plan, "2D", tr("Only the plan", "Только план")),
                (Views::Solid, "3D", tr("Only the junction in 3D", "Только перекрёсток в 3D")),
            ] {
                if ui.selectable_label(self.views == v, label).on_hover_text(hint).clicked() {
                    self.views = v;
                    self.v2.fitted = false;
                    self.v3.fitted = false;
                }
            }
            ui.separator();
            if ui.selectable_label(self.show_paths, Icon::Car.text(17.0)).on_hover_text(tr("Show the traffic's ways through", "Показывать пути транспорта")).clicked() {
                self.show_paths = !self.show_paths;
            }
            if ui.selectable_label(self.show_walks, Icon::Walk.text(17.0)).on_hover_text(tr("Show the footways' paths", "Показывать пешеходные пути")).clicked() {
                self.show_walks = !self.show_walks;
            }
            if ui.selectable_label(self.snap, Icon::Snap.text(17.0)).on_hover_text(tr("Snap: points to a quarter metre, directions to whole degrees (Alt while dragging: the other way)", "Привязка: точки к четверти метра, направления к целым градусам (Alt при перетаскивании: наоборот)")).clicked() {
                self.snap = !self.snap;
            }
            ui.separator();
            let r = ui.selectable_label(self.maximised, Icon::Fit.text(17.0));
            if r.on_hover_text(if self.maximised { tr("Back to a window", "Вернуть окно") } else { tr("Fill the screen", "Во весь экран") }).clicked() {
                self.maximised = !self.maximised;
            }
        });
    }

    /// Save the junction under its name (asked first when it has none, or `ask`): gives
    /// whether it was saved.
    fn save(&mut self, roots: Option<&Roots>, actions: &mut Vec<Action>, ask: bool) -> bool {
        let Some(roots) = roots else { return false };
        let Some(d) = self.draft.as_mut() else { return false };
        if ask || d.junction.name.trim().is_empty() {
            self.naming = Some(d.junction.name.clone());
            return false;
        }
        d.junction.name = d.junction.name.trim().to_string();
        match crate::cjunction::map::save_asset(roots, &d.junction, None) {
            Ok(rel) => {
                self.asset = Some(rel.clone());
                self.saved_as = Some(d.junction.clone());
                self.message = Some((format!("{}: {rel}", tr("Saved", "Сохранено")), false));
                actions.push(Action::ReloadContent(format!("{}: {}", tr("Junction saved", "Перекрёсток сохранён"), d.junction.name)));
                true
            }
            Err(e) => {
                self.message = Some((e.to_string(), true));
                false
            }
        }
    }

    /// The name asked for Save as.
    fn name_prompt(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>, actions: &mut Vec<Action>) {
        let Some(mut name) = self.naming.clone() else { return };
        let (mut ok, mut cancel) = (false, false);
        let taken = roots.map(crate::cjunction::map::saved).unwrap_or_default().into_iter().any(|(_, rel)| rel.eq_ignore_ascii_case(&crate::cjunction::map::asset_rel(&name)) && Some(&rel) != self.asset.as_ref());
        egui::Window::new(tr("Save the junction", "Сохранить перекрёсток")).id(egui::Id::new("junction_name")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ui.ctx(), |ui| {
            ui.label(tr("Its name (the object's file is named after it):", "Его имя (по нему назван файл объекта):"));
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(280.0)).on_hover_text(tr("Letters, digits, spaces; it shows in the objects' catalogue", "Буквы, цифры, пробелы; так он будет называться в каталоге объектов"));
            r.request_focus();
            ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.label(RichText::new(crate::cjunction::map::asset_rel(&name)).small().color(pal().text_dim));
            if taken {
                ui.label(RichText::new(tr("A junction of this name is saved already: saving replaces it, and every copy of it on the maps", "Перекрёсток с таким именем уже сохранён: сохранение заменит его и все его копии на картах")).small().color(pal().warn));
            }
            ui.horizontal(|ui| {
                ok |= ui.add_enabled(!name.trim().is_empty(), egui::Button::new(icons::labelled(Icon::Save, tr("Save", "Сохранить")))).on_hover_text(tr("Save it under this name", "Сохранить под этим именем")).clicked();
                cancel = ui.button(tr("Cancel", "Отмена")).on_hover_text(tr("Do not save", "Не сохранять")).clicked();
            });
        });
        if cancel {
            self.naming = None;
        } else if ok && !name.trim().is_empty() {
            self.naming = None;
            if let Some(d) = self.draft.as_mut() {
                d.junction.name = name.trim().to_string();
            }
            self.save(roots, actions, false);
        } else {
            self.naming = Some(name);
        }
    }

    /// Open a saved junction (its path in the content folder) to change it.
    pub(crate) fn open_asset(&mut self, roots: &Roots, rel: &str) {
        let sco = roots.resolve(rel);
        let Some(mut j) = Junction::read(&sco) else {
            self.message = Some((format!("{}: {rel}", tr("Could not read the junction", "Не удалось прочитать перекрёсток")), true));
            return;
        };
        if j.name.is_empty() {
            j.name = sco.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        }
        j.sort();
        let n = j.arms.len();
        self.open = true;
        self.set_draft(Some(Draft { junction: j.clone(), links: vec![None; n], ..Default::default() }), false, false);
        self.asset = Some(rel.to_string());
        self.saved_as = Some(j);
        self.message = Some((format!("{}: {rel}", tr("Opened", "Открыт")), false));
    }

    /// The line at the bottom: what was said last, what keeps it from being built, what is
    /// worth a look.
    fn status(&self, ui: &mut egui::Ui, plan: &Plan) {
        if let Some((m, bad)) = &self.message {
            ui.label(RichText::new(m).small().color(if *bad { pal().error } else { pal().ok }));
        }
        for p in &plan.problems {
            ui.horizontal(|ui| {
                ui.label(Icon::Warning.text(13.0).color(pal().error));
                ui.label(RichText::new(p).small().color(pal().error));
            });
        }
        for w in plan.warnings.iter().take(2) {
            ui.label(RichText::new(w).small().color(pal().warn));
        }
        if self.message.is_none() && plan.problems.is_empty() && plan.warnings.is_empty() {
            let d = self.draft.as_ref();
            let (n, joined) = d.map(|d| (d.junction.arms.len(), d.links.iter().filter(|l| l.is_some()).count())).unwrap_or((0, 0));
            let text = if self.placed {
                format!("{n} {} · {joined} {}", tr("arms", "въездов"), tr("joined to roads on the map", "присоединены к дорогам карты"))
            } else {
                format!("{n} {} · {}", tr("arms", "въездов"), tr("put it on the map to build it", "поставьте на карту, чтобы построить"))
            };
            ui.label(RichText::new(text).small().color(pal().text_dim));
        }
    }

    /// Build it: the draft goes on the map, and stays open as that junction, to be changed.
    fn build(&mut self, ed: &mut Editor, roots: &Roots) {
        let Some(d) = self.draft.clone() else { return };
        match ed.build_complex_junction(roots, &d) {
            Ok((k, id)) => {
                let again = ed.doc.as_ref().and_then(|doc| Draft::open(doc, roots, k, id));
                let sel = self.sel.clone();
                let (undo, redo) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.redo));
                let (v2, v3) = (self.v2.clone(), self.v3.clone());
                self.set_draft(again.or(Some(d)), true, true);
                // (the editor's history and view go on as they were)
                (self.undo, self.redo) = (undo, redo);
                (self.v2, self.v3) = (v2, v3);
                if let Some(d) = &self.draft {
                    self.sel = edit::valid(&d.junction, &sel);
                }
                self.message = Some((tr("Built: one step on the map, Ctrl+Z there takes it back. Change it here and apply again, or close this window.", "Построен: один шаг на карте, Ctrl+Z там отменяет. Меняйте здесь и примените снова или закройте окно.").to_string(), false));
                ed.toast(tr("Complex junction built", "Сложный перекрёсток построен"));
            }
            Err(e) => self.message = Some((e, true)),
        }
    }
}

#[cfg(test)]
impl ComplexJunctions {
    /// A frame of the plan alone, filling the screen (the tests drive it as a person would).
    pub(crate) fn plan_frame(&mut self, ui: &mut egui::Ui) {
        if let Some((plan, tris, paths)) = self.worked() {
            self.keys(ui, &plan);
            let size = ui.available_size();
            view2d::show(self, ui, size, &plan, &tris, &paths);
        }
        let ctx = ui.ctx().clone();
        self.settle(&ctx);
    }
}

/// A part of the window laid into `r`, drawn only there.
fn part(ui: &mut egui::Ui, r: egui::Rect) -> egui::Ui {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
    c.set_clip_rect(r.intersect(ui.clip_rect()));
    c
}

/// The road type new arms are given: the one the Roads tool builds with, else the first road
/// of the catalogue (only asked for while a junction is being started).
fn default_road(ed: &Editor, lib: &Library, assets: &mut Assets) -> Option<String> {
    if let Some(r) = ed.road_type.clone().filter(|r| assets.spline_wait(r, 2000).map(|m| crate::cjunction::map::is_road(&m)).unwrap_or(false)) {
        return Some(r);
    }
    // (OMSI 2's own two-lane street, as the demo maps are built with; else the catalogue's first)
    let stock = lib.find("Splines\\Marcel\\str_2spur_8m_borkumer1.sli").map(|a| a.rel.clone());
    stock.into_iter().chain(lib.filter(Kind::Spline, Some(Category::Roads), "").take(40).map(|a| a.rel.clone())).find(|r| assets.spline_wait(r, 2000).map(|m| crate::cjunction::map::is_road(&m)).unwrap_or(false))
}

/// Whether a draft is a junction the creator made, opened as it is on the map.
fn made_here(doc: &crate::doc::Document, d: &Draft) -> bool {
    d.replaces.iter().any(|(k, id)| doc.object(*k, *id).map(|o| crate::cjunction::is_creator_object(&o.file)).unwrap_or(false))
}

/// What was found at a place, said in a line.
fn describe(d: &Draft) -> String {
    let roads = d.links.iter().filter(|l| l.is_some()).count();
    let cut = d.links.iter().any(|l| matches!(l, Some(Link::Cut { .. })));
    if roads == 0 {
        tr("No road ends there: every arm gets a new road", "Там нет концов дорог: каждый въезд получит новую дорогу").to_string()
    } else if cut {
        tr("A road runs past there: it is cut in two, two arms. Add the others", "Там проходит дорога: она разрезается надвое, это два въезда. Добавьте остальные").to_string()
    } else {
        format!("{} {}", roads, tr("road ends found: each is an arm", "концов дорог найдено: каждый стал въездом"))
    }
}

/// A count of lanes to look for, or any.
fn lanes_pick(ui: &mut egui::Ui, id: &str, want: &mut Option<usize>) {
    egui::ComboBox::from_id_salt(id).width(52.0).selected_text(want.map(|n| n.to_string()).unwrap_or_else(|| tr("any", "любое").to_string())).show_ui(ui, |ui| {
        ui.selectable_value(want, None, tr("any", "любое"));
        for k in 0..=4 {
            ui.selectable_value(want, Some(k), k.to_string());
        }
    }).response.on_hover_text(tr("Show only road types with so many lanes", "Показывать только типы дорог с таким числом полос"));
}

/// The arms with a new road spread evenly over the gaps the roads on the map leave.
fn spread(d: &mut Draft) {
    let n = d.junction.arms.len();
    let fixed: Vec<f64> = (0..n).filter(|i| d.links[*i].is_some()).map(|i| d.junction.arms[i].heading).collect();
    let free: Vec<usize> = (0..n).filter(|i| d.links[*i].is_none()).collect();
    if fixed.is_empty() {
        let first = free.first().map(|i| d.junction.arms[*i].heading).unwrap_or(0.0);
        for (k, i) in free.iter().enumerate() {
            d.junction.arms[*i].heading = roads::norm_deg(first + 360.0 * k as f64 / free.len() as f64);
        }
    } else {
        // the free arms over the gaps between the fixed ones, as evenly as they go
        let mut fixed = fixed;
        fixed.sort_by(|a, b| a.total_cmp(b));
        let gaps: Vec<(f64, f64)> = (0..fixed.len()).map(|k| (fixed[k], { let g = roads::norm_deg(fixed[(k + 1) % fixed.len()] - fixed[k]); if g == 0.0 { 360.0 } else { g } })).collect();
        // (each free arm to the gap whose share would stay widest)
        let mut count = vec![0usize; gaps.len()];
        for _ in &free {
            let k = (0..gaps.len()).max_by(|a, b| (gaps[*a].1 / (count[*a] + 1) as f64).total_cmp(&(gaps[*b].1 / (count[*b] + 1) as f64))).unwrap_or(0);
            count[k] += 1;
        }
        let mut hs = Vec::new();
        for (k, (from, g)) in gaps.iter().enumerate() {
            for m in 0..count[k] {
                hs.push(roads::norm_deg(from + g * (m + 1) as f64 / (count[k] + 1) as f64));
            }
        }
        for (i, h) in free.iter().zip(hs) {
            d.junction.arms[*i].heading = h;
        }
    }
    d.sort();
}

/// The section of a junction object's properties: change it in the creator.
pub fn object_section(ui: &mut egui::Ui, ed: &Editor, k: TileKey, id: i64, actions: &mut Vec<Action>) {
    let Some(o) = ed.doc.as_ref().and_then(|d| d.object(k, id)) else { return };
    let f = o.file.to_lowercase();
    let made_here = crate::cjunction::is_creator_object(&f);
    let saved = crate::cjunction::is_saved_junction(&o.file);
    if !made_here && !saved && !crate::editor::is_own_junction(&o.file) {
        return;
    }
    let (label, hint) = if saved {
        (tr("Change this junction (every copy)…", "Изменить этот перекрёсток (все копии)…"), tr("Opens the saved junction in the junction editor: saved again, every copy of it on the maps changes", "Открывает сохранённый перекрёсток в редакторе: после сохранения изменятся все его копии на картах"))
    } else if made_here {
        (tr("Change in the junction creator…", "Изменить в редакторе перекрёстков…"), tr("Opens this junction in the complex junction creator: its arms, corners, crossings and road types", "Открывает этот перекрёсток в редакторе сложных перекрёстков: въезды, углы, переходы и типы дорог"))
    } else {
        (tr("Make it a complex junction…", "Сделать сложным перекрёстком…"), tr("Opens the complex junction creator on the roads of this automatic junction: corners, crossings and markings of your own", "Открывает редактор сложных перекрёстков на дорогах этого автоматического перекрёстка: свои углы, переходы и разметка"))
    };
    if ui.button(icons::labelled(Icon::Junction, label)).on_hover_text(hint).clicked() {
        actions.push(Action::EditComplexJunction(k, id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A junction made by hand the way a real one is: an arm off the centre, a turn lane on
    /// one arm only, a corner drawn freely, a refuge island in the middle reached by two zebra
    /// crossings, a way taken away, one added (a U-turn) and one bent. It closes, every lane
    /// and footway joins, and the ways are those asked for.
    #[test]
    fn a_junction_made_by_hand_joins_up() {
        let mut j = Template::Cross.make("r.sli", &Profile::default(), false);
        j.arms[1].shift = 2.5;
        let south = j.arms[2].id;
        edit::add_turn_lane(&mut j, south, false).unwrap();
        let f = crate::cjunction::geom::free_of(&j.plan().corners[3], &j.arms[3], &j.arms[0]);
        j.arms[3].corner_free = Some(crate::cjunction::Free { la: f.la * 1.6, ..f });
        let isl = edit::add_island(&mut j, vec![glam::DVec2::new(-12.0, -1.0), glam::DVec2::new(-9.0, -1.0), glam::DVec2::new(-9.0, 1.0), glam::DVec2::new(-12.0, 1.0)], true);
        // (two crossings onto it, from the footways either side of the west arm)
        let p0 = j.plan();
        let west = &p0.corners[2];
        let near = |c: &crate::cjunction::geom::Corner, to: glam::DVec2| c.kerb.iter().zip(&c.outer).map(|(k, o)| (*k + *o) / 2.0).min_by(|a, b| (*a - to).length().total_cmp(&(*b - to).length())).unwrap();
        let a = near(west, glam::DVec2::new(-10.5, -8.0));
        let b = near(&p0.corners[3], glam::DVec2::new(-10.5, 8.0));
        edit::add_crossing(&mut j, a, glam::DVec2::new(a.x, -0.5));
        edit::add_crossing(&mut j, b, glam::DVec2::new(b.x, 0.5));
        let plan = j.plan();
        let cut = plan.links.iter().find(|l| l.blinker == 0).unwrap().key;
        j.cut.push(cut);
        let north = (j.arms[0].id, j.arms[0].gate_lanes().iter().find(|g| g.way == crate::cjunction::Way::In).unwrap().id);
        let back = (j.arms[0].id, j.arms[0].gate_lanes().iter().find(|g| g.way == crate::cjunction::Way::Out).unwrap().id);
        let u = edit::connect(&mut j, north, back);
        let bent = plan.links.iter().find(|l| l.blinker == 2).unwrap().key;
        j.bends.push((bent, [12.0, 3.0]));
        let plan = j.plan();
        assert!(plan.problems.is_empty(), "{:?}", plan.problems);
        assert!(!plan.links.iter().any(|l| l.key == cut));
        assert!(plan.links.iter().any(|l| l.key == u && !l.auto));
        let b = plan.links.iter().find(|l| l.key == bent).unwrap();
        assert!(((b.ctrl[1] - b.ctrl[0]).length() - 12.0).abs() < 1e-9);
        let paths = j.paths(&plan);
        crate::cjunction::paths::tests::check_joined(&j, &plan, &paths);
        // (walkers reach the island and cross it)
        let ring = &plan.islands.iter().find(|i| i.source == crate::cjunction::geom::Source::Drawn(isl)).unwrap().pts;
        let on = paths.iter().filter(|p| p.kind == 1 && crate::cjunction::geom::inside(ring, p.seg.start)).count();
        assert!(on >= 2, "{on} footway pieces on the island");
        // (the free corner's kerb leaves the arms where it was asked to)
        let c = &plan.corners[3];
        assert!((c.kerb[c.bend.0] - j.arms[3].at(f.ta, plan.arms[3].gate_kerb.1)).length() < 1e-9);
        assert!((c.kerb[c.bend.1] - j.arms[0].at(f.tb, plan.arms[0].gate_kerb.0)).length() < 1e-9);
    }

    /// Every template, as it is and turned and mirrored, makes a junction whose lanes and
    /// footways all join, with nothing in the way of building it.
    #[test]
    fn every_template_joins_every_lane_and_footway() {
        for left in [false, true] {
            for t in Template::ALL {
                let mut j = t.make("r.sli", &Profile::default(), left);
                j.slope = [0.02, -0.01];
                for turn in [0.0, 17.0] {
                    for a in &mut j.arms {
                        a.heading = roads::norm_deg(a.heading + turn);
                    }
                    j.sort();
                    let plan = j.plan();
                    assert!(plan.problems.is_empty(), "{t:?} left {left}: {:?}", plan.problems);
                    let paths = j.paths(&plan);
                    crate::cjunction::paths::tests::check_joined(&j, &plan, &paths);
                    assert!(!j.triangles(&plan).is_empty());
                }
            }
        }
    }

    #[test]
    fn new_arms_spread_over_the_room_the_roads_leave() {
        let mut d = Draft::default();
        for h in [0.0, 90.0, 10.0, 20.0] {
            d.junction.arms.push(Arm { heading: h, ..Default::default() });
        }
        d.links = vec![Some(Link::End { key: (0, 0), id: 1, at_end: true }), Some(Link::End { key: (0, 0), id: 2, at_end: true }), None, None];
        spread(&mut d);
        let mut hs: Vec<f64> = d.junction.arms.iter().map(|a| a.heading).collect();
        hs.sort_by(|a, b| a.total_cmp(b));
        // the roads at 0 and 90 stay; the two new arms share the 270° gap: 180 and 270
        assert_eq!(hs, vec![0.0, 90.0, 180.0, 270.0]);
        assert!(d.links.iter().filter(|l| l.is_some()).count() == 2);
        // the links went round with their arms
        let at = |h: f64| d.junction.arms.iter().position(|a| a.heading == h).unwrap();
        assert!(d.links[at(0.0)].is_some() && d.links[at(90.0)].is_some() && d.links[at(180.0)].is_none());
    }
}
