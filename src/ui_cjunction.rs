//! The complex junction creator's window. One flow, top to bottom: pick the place on the map
//! (the roads that end there become the junction's arms, a road running past it is cut in
//! two, a junction there is taken over); the junction shows in the view at once, as it will
//! be; each arm's direction, road type, corner, crossing and stop line are set in its row;
//! then it is built, in one undo step. A junction the creator made opens here again from its
//! properties (or by picking it) to be changed.

use std::collections::HashMap;

use egui::{Color32, RichText, Vec2};
use glam::{DVec2, DVec3};

use crate::assets::Assets;
use crate::cjunction::map::{Draft, Link, STUB};
use crate::cjunction::mesh::Stuff;
use crate::cjunction::{Arm, Junction, Profile};
use crate::doc::{Sel, TileKey};
use crate::editor::{Editor, Tool};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::library::{Category, Kind, Library};
use crate::render::{FrameExtras, OverlayPoint};
use crate::roads;
use crate::theme::pal;
use crate::ui::{check, Action};

/// How a junction is started.
#[derive(Debug, Clone)]
enum Start {
    /// At a place: from the roads there.
    At(DVec2),
    /// The creator-made (or automatic) junction object there.
    Object(TileKey, i64),
}

#[derive(Default)]
pub struct ComplexJunctions {
    pub open: bool,
    draft: Option<Draft>,
    /// The next click in the view picks the place.
    picking: bool,
    start: Option<Start>,
    /// Checks without a person: arms to give a new junction, and build it at once.
    script_arms: Option<Vec<f64>>,
    script_build: bool,
    /// The arm whose settings are shown.
    arm: usize,
    road_search: String,
    /// Road types' cross-sections, read as the list shows them.
    profiles: HashMap<String, Option<Profile>>,
    /// Show only road types with so many lanes in and out.
    want_lanes: (Option<usize>, Option<usize>),
    message: Option<(String, bool)>,
    /// Steps back and forward in the creator; the junction as it was last frame.
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    seen: Option<(Junction, DVec2)>,
    /// The junction as last built: while it is unchanged the view shows the real one.
    built: Option<(Junction, DVec2)>,
}

/// The colour of the arm picked, in the view.
const PICKED: [f32; 4] = [1.0, 0.62, 0.15, 0.95];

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

    /// A junction to work on; `as_built` when it is one on the map, opened as it is.
    fn set_draft(&mut self, d: Option<Draft>, as_built: bool) {
        self.built = d.as_ref().filter(|_| as_built).map(|d| (d.junction.clone(), d.centre));
        self.undo.clear();
        self.redo.clear();
        self.seen = d.as_ref().map(|d| (d.junction.clone(), d.centre));
        self.draft = d;
        self.arm = 0;
    }

    /// The junction in the view, as it will be: its surfaces, its paths, the roads to be laid
    /// on arms with none, the picked arm; what it takes the place of hidden.
    pub fn overlay(&self, cam: &crate::camera::Camera, x: &mut FrameExtras) {
        let Some(d) = self.draft.as_ref().filter(|_| self.open) else { return };
        if self.built.as_ref().map(|(j, c)| *j == d.junction && *c == d.centre).unwrap_or(false) {
            return;
        }
        let j = &d.junction;
        let plan = j.plan();
        let origin = d.centre.extend(d.z);
        for t in j.triangles(&plan) {
            let c = t.stuff.colour();
            let c = if t.stuff == Stuff::Asphalt { [c[0], c[1], c[2], 1.0] } else { c };
            for p in t.p {
                x.solid.push(OverlayPoint { pos: origin + p + DVec3::Z * 0.01, color: c });
            }
        }
        let lw = (cam.distance * 0.0006).clamp(0.02, 0.4) as f32;
        for p in j.paths(&plan) {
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
        // the picked arm: its middle line out to its end, its end marked
        for (i, (a, ap)) in j.arms.iter().zip(&plan.arms).enumerate() {
            let end = origin + a.at(ap.reach, 0.0).extend(j.rise(a.at(ap.reach, 0.0)) + 0.2);
            let picked = i == self.arm;
            let colour = if picked { PICKED } else { [1.0, 1.0, 1.0, 0.75] };
            crate::editor::disc(&mut x.overlay, cam, end, (cam.distance * 0.006).clamp(0.15, 2.0) as f32, colour);
            if picked {
                let from = origin + a.at(0.0, 0.0).extend(0.2);
                crate::editor::line(&mut x.overlay, cam, from, end, lw * 3.0, PICKED);
            }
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
        if !self.open {
            if self.picking {
                self.picking = false;
                ed.pick_mode = false;
            }
            return;
        }
        let Some(assets) = assets else { return };
        if ed.doc.is_none() {
            return;
        }
        // (a start waits for the catalogue: its first road type is the one new arms get)
        if self.start.is_some() && lib.scanning {
            return;
        }
        let road = if self.start.is_some() || (self.picking && ed.picked.is_some()) { default_road(ed, lib, assets) } else { None };
        self.take_start(ed, roots, assets, road.as_deref());
        self.take_pick(ed, roots, assets, road.as_deref());
        let mut open = self.open;
        let screen = ctx.content_rect().size();
        egui::Window::new(icons::labelled(Icon::Junction, tr("Complex junction", "Сложный перекрёсток")))
            .open(&mut open)
            .default_pos(egui::pos2(screen.x - 470.0, 90.0))
            .default_width(420.0)
            .min_width(380.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("cj body").max_height(screen.y * 0.8).show(ui, |ui| {
                    self.body(ui, ed, lib, roots, assets, view, actions);
                });
            });
        self.open = open;
        if !open && self.picking {
            self.picking = false;
            ed.pick_mode = false;
        }
        self.track_changes();
    }

    /// A start asked for (by a check, from an object's properties) taken up.
    fn take_start(&mut self, ed: &mut Editor, roots: Option<&Roots>, assets: &mut Assets, road: Option<&str>) {
        let Some(start) = self.start.take() else { return };
        let Some(doc) = ed.doc.as_ref() else { return };
        let d = match start {
            Start::At(at) => {
                let mut d = Draft::gather(doc, roots, assets, at, road);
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
            Start::Object(k, id) => match roots.and_then(|r| Draft::open(doc, r, k, id)) {
                Some(d) => Some(d),
                None => doc.object(k, id).map(|o| doc.object_world(k, o, true).truncate()).map(|p| Draft::gather(doc, roots, assets, p, road)),
            },
        };
        if let Some(d) = &d {
            ed.look_request = Some(d.centre);
        }
        let opened = ed.doc.as_ref().map(|doc| d.as_ref().map(|d| made_here(doc, d)).unwrap_or(false)).unwrap_or(false);
        self.set_draft(d, opened);
        if let Some(roots) = roots.filter(|_| std::mem::take(&mut self.script_build)) {
            self.build(ed, roots);
        }
    }

    /// The place clicked in the view while picking.
    fn take_pick(&mut self, ed: &mut Editor, roots: Option<&Roots>, assets: &mut Assets, road: Option<&str>) {
        if !self.picking {
            return;
        }
        ed.pick_mode = true;
        if ed.tool != Tool::Select {
            ed.set_tool(Tool::Select);
        }
        let Some((hit, at)) = ed.picked.take() else { return };
        self.picking = false;
        ed.pick_mode = false;
        let Some(at) = at else { return };
        let Some(doc) = ed.doc.as_ref() else { return };
        // (a junction clicked: that one)
        let d = match hit {
            Some(Sel::Object(k, id)) if doc.object(k, id).map(|o| crate::cjunction::is_creator_object(&o.file)).unwrap_or(false) => roots.and_then(|r| Draft::open(doc, r, k, id)),
            _ => None,
        };
        let d = d.unwrap_or_else(|| Draft::gather(doc, roots, assets, at.truncate(), road));
        self.message = Some((describe(&d), false));
        let opened = made_here(doc, &d);
        self.set_draft(Some(d), opened);
    }

    /// One step back for a burst of changes (a drag is one).
    fn track_changes(&mut self) {
        let Some(d) = &self.draft else { return };
        let now = (d.junction.clone(), d.centre);
        if self.seen.as_ref() != Some(&now) {
            if let Some((j, c)) = self.seen.take() {
                let mut before = d.clone();
                before.junction = j;
                before.centre = c;
                self.undo.push(before);
                if self.undo.len() > 100 {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            self.seen = Some(now);
        }
    }

    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(d) = from.pop() else { return };
        if let Some(cur) = self.draft.replace(d) {
            to.push(cur);
        }
        self.seen = self.draft.as_ref().map(|d| (d.junction.clone(), d.centre));
        self.arm = self.arm.min(self.draft.as_ref().map(|d| d.junction.arms.len().saturating_sub(1)).unwrap_or(0));
    }

    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, ui: &mut egui::Ui, ed: &mut Editor, lib: &Library, roots: Option<&Roots>, assets: &mut Assets, view: DVec2, actions: &mut Vec<Action>) {
        // 1. the place
        ui.label(RichText::new(tr("1. Where", "1. Где")).strong());
        let pick_text = if self.picking { tr("Click the place in the view… (Esc: stop)", "Щёлкните место в окне вида… (Esc: отмена)") } else if self.draft.is_some() { tr("Pick another place", "Выбрать другое место") } else { tr("Click the place on the map", "Указать место на карте") };
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(icons::labelled(Icon::Focus, pick_text)).selected(self.picking)).on_hover_text(tr("Click where the roads meet. Road ends near it become the junction's arms, a road running past it is cut in two, and an openMapper junction there is taken over (one made here opens to be changed)", "Щёлкните там, где сходятся дороги. Концы дорог рядом станут въездами перекрёстка, дорога, идущая мимо, будет разрезана надвое, а перекрёсток openMapper на этом месте будет заменён (сделанный здесь откроется для правки)")).clicked() {
                self.picking = !self.picking;
                ed.pick_mode = self.picking;
                ed.picked = None;
            }
            if ui.button(icons::labelled(Icon::Fit, tr("At the middle of the view", "В центре вида"))).on_hover_text(tr("Start at the point the view looks at, from the roads there", "Начать в точке, на которую смотрит вид, от дорог там")).clicked() {
                self.start = Some(Start::At(view));
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.picking {
            self.picking = false;
            ed.pick_mode = false;
        }
        let Some(mut d) = self.draft.take() else {
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Pick the place where the junction goes. Its roads are found there; then set each arm and build it.", "Укажите место, где будет перекрёсток. Дороги там найдутся сами; затем настройте каждый въезд и постройте его.")).color(pal().text_dim));
            return;
        };
        // (an arm turned past its neighbour: the order round put right, the arm picked kept)
        let slots = d.sort();
        self.arm = slots.get(self.arm).copied().unwrap_or(0);
        let linked = d.links.iter().filter(|l| l.is_some()).count();
        ui.label(RichText::new(format!("{} {} · {} {} · {} {}", d.junction.arms.len(), tr("arms", "въездов"), linked, tr("joined to roads on the map", "присоединены к дорогам карты"), d.junction.arms.len() - linked, tr("with a new road", "с новой дорогой"))).small().color(pal().text_dim));
        if !d.replaces.is_empty() {
            ui.label(RichText::new(tr("Takes the place of the junction that is there now", "Заменит перекрёсток, который там сейчас")).small().color(pal().text_dim));
        }
        ui.add_space(6.0);
        // 2. the arms
        ui.label(icons::heading(Icon::Arm, tr("2. Arms", "2. Въезды"))).on_hover_text(tr("Each road running out of the junction. Pick one to set it; it is marked orange in the view", "Каждая дорога, выходящая из перекрёстка. Выберите въезд, чтобы настроить его; в окне вида он отмечен оранжевым"));
        let plan = d.junction.plan();
        let n = d.junction.arms.len();
        self.arm = self.arm.min(n.saturating_sub(1));
        for i in 0..n {
            let a = &d.junction.arms[i];
            let name = lib.find(&a.road).map(|x| x.name.clone()).unwrap_or_else(|| if a.road.is_empty() { tr("no road type", "нет типа дороги").to_string() } else { a.road.clone() });
            let (li, lo) = a.profile.lane_counts();
            let joined = d.links.get(i).copied().flatten().is_some();
            let text = format!("{}  {:>3.0}°  {}  ({}+{})  {}", i + 1, a.heading, name, li, lo, if joined { tr("· road on the map", "· дорога на карте") } else { tr("· new road", "· новая дорога") });
            if ui.selectable_label(self.arm == i, text).on_hover_text(tr("Pick this arm to set it", "Выбрать этот въезд для настройки")).clicked() {
                self.arm = i;
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(icons::labelled(Icon::Add, tr("Add an arm", "Добавить въезд"))).on_hover_text(tr("A new arm halfway round the widest gap, with a new road of its neighbour's type", "Новый въезд посередине самого широкого промежутка, с новой дорогой типа соседа")).clicked() {
                self.arm = d.add_arm();
            }
            let free: Vec<usize> = (0..n).filter(|i| d.links.get(*i).copied().flatten().is_none()).collect();
            if ui.add_enabled(free.len() >= 2, egui::Button::new(icons::labelled(Icon::Spread, tr("Spread the new arms evenly", "Развести новые въезды равномерно")))).on_hover_text(tr("The arms with a new road spread evenly over the room the roads on the map leave", "Въезды с новой дорогой равномерно распределяются по месту, которое оставляют дороги карты")).clicked() {
                spread(&mut d);
            }
        });
        ui.add_space(4.0);
        if let Some(a) = d.junction.arms.get(self.arm).cloned() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                self.arm_panel(ui, &mut d, &plan, lib, assets, actions);
            });
            let _ = a;
        }
        ui.add_space(6.0);
        // 3. the whole junction
        ui.label(RichText::new(tr("3. The whole junction", "3. Весь перекрёсток")).strong());
        ui.horizontal(|ui| {
            ui.label(tr("Zebra crossings", "Пешеходные переходы"));
            ui.add(egui::DragValue::new(&mut d.junction.crosswalk_width).range(2.0..=8.0).speed(0.05).suffix(" m")).on_hover_text(tr("How wide the zebra crossings are along the road", "Ширина пешеходных переходов вдоль дороги"));
            if ui.small_button(tr("All on", "Все")).on_hover_text(tr("A zebra crossing on every arm", "Пешеходный переход на каждом въезде")).clicked() {
                d.junction.arms.iter_mut().for_each(|a| a.crosswalk = true);
            }
            if ui.small_button(tr("All off", "Ни одного")).on_hover_text(tr("No zebra crossings", "Без пешеходных переходов")).clicked() {
                d.junction.arms.iter_mut().for_each(|a| a.crosswalk = false);
            }
        });
        ui.horizontal(|ui| {
            let mut r = d.junction.arms.first().map(|a| a.corner).unwrap_or(6.0);
            ui.label(tr("Every corner", "Все углы"));
            if ui.add(egui::DragValue::new(&mut r).range(0.0..=40.0).speed(0.1).suffix(" m")).on_hover_text(tr("Set the kerb's radius of every corner at once", "Задать радиус бордюра сразу для всех углов")).changed() {
                d.junction.arms.iter_mut().for_each(|a| a.corner = r);
            }
            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(icons::labelled(Icon::Undo, tr("Undo", "Отменить")))).on_hover_text(tr("Take back the last change made in the creator", "Отменить последнее изменение в редакторе перекрёстка")).clicked() {
                self.draft = Some(d.clone());
                self.step(true);
                d = self.draft.take().unwrap();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(icons::labelled(Icon::Redo, tr("Redo", "Вернуть")))).on_hover_text(tr("Do again what was taken back", "Повторить отменённое")).clicked() {
                self.draft = Some(d.clone());
                self.step(false);
                d = self.draft.take().unwrap();
            }
        });
        for p in &plan.problems {
            ui.colored_label(pal().error, format!("⚠ {p}"));
        }
        ui.add_space(6.0);
        // 4. build
        ui.label(RichText::new(tr("4. Build", "4. Построить")).strong());
        let mut discard = false;
        let can = roots.is_some() && plan.problems.is_empty() && d.junction.arms.iter().all(|a| !a.road.is_empty());
        ui.horizontal_wrapped(|ui| {
            let label = if d.replaces.iter().any(|(k, id)| ed.doc.as_ref().and_then(|doc| doc.object(*k, *id)).map(|o| crate::cjunction::is_creator_object(&o.file)).unwrap_or(false)) { tr("Apply the changes", "Применить изменения") } else { tr("Build the junction", "Построить перекрёсток") };
            let resp = ui.add_enabled(can, egui::Button::new(icons::labelled(Icon::Build, label)).min_size(Vec2::new(180.0, 30.0)));
            let resp = resp.on_hover_text(tr("Puts the junction on the map as one object with its lanes and footways: the roads on the map are cut back or carried on to its arms, arms with no road get a 20 m road to go on from, the ground is brought to it. One step: Ctrl+Z takes it back", "Ставит перекрёсток на карту одним объектом с полосами и тротуарами: дороги карты обрезаются или продлеваются до въездов, въезды без дороги получают дорогу 20 м, грунт подгоняется. Один шаг: Ctrl+Z отменяет"));
            let resp = if can { resp } else { resp.on_disabled_hover_text(tr("Put right what is marked red first (every arm needs a road type)", "Сначала исправьте отмеченное красным (каждому въезду нужен тип дороги)")) };
            if resp.clicked() {
                self.draft = Some(d.clone());
                if let Some(roots) = roots {
                    self.build(ed, roots);
                }
                d = self.draft.take().unwrap_or(d.clone());
            }
            discard = ui.button(icons::labelled(Icon::Close, tr("Discard", "Отбросить"))).on_hover_text(tr("Forget this junction without building it (the map stays as it is)", "Забыть этот перекрёсток, не строя его (карта не меняется)")).clicked();
        });
        if discard {
            self.set_draft(None, false);
            self.message = None;
            return;
        }
        if let Some((m, bad)) = &self.message {
            ui.colored_label(if *bad { pal().error } else { pal().ok }, m);
        }
        ui.label(RichText::new(tr("In the view: yellow lines are the traffic's lanes, blue ones the footways, the dots the arms' ends.", "В окне вида: жёлтые линии: полосы движения, голубые: тротуары, точки: концы въездов.")).small().color(pal().text_dim));
        self.draft = Some(d);
    }

    /// The picked arm's settings.
    fn arm_panel(&mut self, ui: &mut egui::Ui, d: &mut Draft, plan: &crate::cjunction::geom::Plan, lib: &Library, assets: &mut Assets, actions: &mut Vec<Action>) {
        let i = self.arm;
        let n = d.junction.arms.len();
        let joined = d.links.get(i).copied().flatten();
        let next = (i + 1) % n.max(1);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} {}", tr("Arm", "Въезд"), i + 1)).strong());
            if ui.add_enabled(n > 2, egui::Button::new(icons::labelled(Icon::Delete, tr("Remove", "Убрать")))).on_hover_text(tr("This arm goes; a road of the map it joined stays as it is", "Этот въезд убирается; дорога карты, к которой он присоединён, остаётся как есть")).clicked() {
                d.remove_arm(i);
                self.arm = i.min(d.junction.arms.len().saturating_sub(1));
            }
        });
        if d.junction.arms.get(i).is_none() {
            return;
        }
        let a = &mut d.junction.arms[i];
        egui::Grid::new("cj arm").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Direction", "Направление")).on_hover_text(tr("The way the arm leaves the junction, in degrees clockwise from north", "Направление, в котором въезд выходит из перекрёстка, в градусах по часовой от севера"));
            ui.horizontal(|ui| {
                let mut h = a.heading;
                let r = ui.add(egui::DragValue::new(&mut h).speed(0.5).range(-720.0..=720.0).suffix("°"));
                let hint = if joined.is_some() { tr("Turning an arm joined to a road bends the road's end onto it with a short piece", "Поворот въезда, присоединённого к дороге, загибает конец дороги на него коротким участком") } else { tr("Drag or type the direction", "Перетащите или введите направление") };
                if r.on_hover_text(hint).changed() {
                    a.heading = roads::norm_deg(h);
                }
                for (step, label, hint) in [(-15.0, "−15°", tr("Turn it 15° anticlockwise", "Повернуть на 15° против часовой")), (15.0, "+15°", tr("Turn it 15° clockwise", "Повернуть на 15° по часовой"))] {
                    if ui.small_button(label).on_hover_text(hint).clicked() {
                        a.heading = roads::norm_deg(a.heading + step);
                    }
                }
            });
            ui.end_row();
            ui.label(icons::labelled(Icon::Arc, &format!("{} {}", tr("Corner to arm", "Угол к въезду"), next + 1))).on_hover_text(tr("The kerb's radius round the corner between this arm and the next one clockwise", "Радиус бордюра на углу между этим въездом и следующим по часовой"));
            ui.add(egui::DragValue::new(&mut a.corner).range(0.0..=40.0).speed(0.1).suffix(" m")).on_hover_text(tr("Bigger: a wider, smoother turn and longer arms; 0: a sharp corner", "Больше: шире и плавнее поворот, длиннее въезды; 0: острый угол"));
            ui.end_row();
            ui.label(tr("Length", "Длина")).on_hover_text(tr("From the junction's centre to the arm's end, where its road joins", "От центра перекрёстка до конца въезда, где присоединяется его дорога"));
            ui.horizontal(|ui| {
                let mut auto = a.length.is_none();
                if check(ui, &mut auto, tr("Shortest", "Кратчайшая")).on_hover_text(tr("As short as its corners, crossing and stop line allow", "Настолько короткий, насколько позволяют углы, переход и стоп-линия")).changed() {
                    a.length = if auto { None } else { Some(plan.arms.get(i).map(|p| p.reach).unwrap_or(10.0)) };
                }
                if let Some(l) = &mut a.length {
                    let least = plan.arms.get(i).map(|p| p.need).unwrap_or(0.0);
                    ui.add(egui::DragValue::new(l).range(1.0..=200.0).speed(0.1).suffix(" m")).on_hover_text(format!("{} ({:.1} m)", tr("It is never shorter than its corners and markings need", "Никогда не короче, чем нужно углам и разметке"), least));
                } else if let Some(p) = plan.arms.get(i) {
                    ui.label(RichText::new(format!("{:.1} m", p.reach)).color(pal().text_dim));
                }
            });
            ui.end_row();
            ui.label(tr("Markings", "Разметка"));
            ui.horizontal(|ui| {
                check(ui, &mut a.crosswalk, tr("Zebra crossing", "Зебра")).on_hover_text(tr("A zebra crossing over this arm, with a footway over it joining the corners' footways", "Пешеходный переход через этот въезд, с пешеходной дорожкой, соединяющей тротуары углов"));
                check(ui, &mut a.stop_line, tr("Stop line", "Стоп-линия")).on_hover_text(tr("A stop line across the lanes coming in", "Стоп-линия поперёк входящих полос"));
            });
            ui.end_row();
        });
        // the road type: its lanes, roadway and footways
        let p = a.profile.clone();
        let (li, lo) = p.lane_counts();
        let lane_w = p.lanes.iter().filter(|l| l.kind == 0).map(|l| l.width).fold(0.0, f64::max);
        ui.label(RichText::new(format!("{}: {li} {} · {lo} {} · {} {:.1} m · {} {:.1} / {:.1} m", tr("Lanes", "Полосы"), tr("in", "въезд"), tr("out", "выезд"), tr("roadway", "проезжая часть"), p.roadway_width(), tr("footways", "тротуары"), p.walk_left, p.walk_right)).small())
            .on_hover_text(format!("{} {:.2} m, {} {:.2} m", tr("Lane width", "Ширина полосы"), lane_w / 0.9, tr("kerb", "бордюр"), p.kerb));
        if joined.is_some() {
            ui.label(RichText::new(tr("Joined to the road on the map: its lanes and widths are that road's, so they line up. Another road type: build the junction, then change the road's type.", "Присоединён к дороге карты: полосы и ширины берутся у неё, чтобы совпадать. Другой тип дороги: постройте перекрёсток, затем смените тип дороги.")).small().color(pal().text_dim));
            return;
        }
        ui.label(RichText::new(tr("Road type (sets the lanes, widths and footways)", "Тип дороги (задаёт полосы, ширины и тротуары)")).small().strong());
        ui.horizontal(|ui| {
            ui.label(tr("Lanes in", "Полос на въезд"));
            lanes_pick(ui, "cj in", &mut self.want_lanes.0);
            ui.label(tr("out", "на выезд"));
            lanes_pick(ui, "cj out", &mut self.want_lanes.1);
        });
        ui.add(egui::TextEdit::singleline(&mut self.road_search).hint_text(tr("Search road types", "Поиск типов дорог")).desired_width(f32::INFINITY)).on_hover_text(tr("Words of the road type's name or folder", "Слова из названия или папки типа дороги"));
        let mut chosen: Option<(String, Profile)> = None;
        egui::ScrollArea::vertical().id_salt("cj roads").max_height(170.0).show(ui, |ui| {
            let mut shown = 0;
            for asset in lib.filter(Kind::Spline, Some(Category::Roads), &self.road_search).take(400) {
                if shown >= 60 {
                    break;
                }
                let prof = self.profiles.entry(asset.rel.to_lowercase()).or_insert_with(|| None).clone();
                let prof = prof.or_else(|| {
                    let m = assets.spline(&asset.rel)?;
                    let p = crate::cjunction::map::is_road(&m).then(|| Profile::read(&m, false, false));
                    self.profiles.insert(asset.rel.to_lowercase(), p.clone());
                    p
                });
                let Some(prof) = prof else { continue };
                let (pi, po) = prof.lane_counts();
                if self.want_lanes.0.map(|w| w != pi).unwrap_or(false) || self.want_lanes.1.map(|w| w != po).unwrap_or(false) {
                    continue;
                }
                shown += 1;
                let on = asset.rel.eq_ignore_ascii_case(&a.road);
                let text = format!("{}  ({pi}+{po} · {:.1} m)", asset.name, prof.roadway_width());
                if ui.selectable_label(on, text).on_hover_text(format!("{}\n{} {:.1} / {:.1} m", asset.rel, tr("Footways", "Тротуары"), prof.walk_left, prof.walk_right)).clicked() {
                    chosen = Some((asset.rel.clone(), prof));
                }
            }
            if shown == 0 {
                ui.label(RichText::new(tr("No road type loaded so far fits: wait a moment, search, or make one", "Пока ни один загруженный тип дороги не подходит: подождите, поищите или создайте свой")).small().color(pal().text_dim));
            }
        });
        if ui.button(icons::labelled(Icon::Road, tr("Make a road type…", "Создать тип дороги…"))).on_hover_text(tr("Opens the road types window, where a road of any lanes and widths is made; it then shows in this list", "Открывает окно типов дорог, где делается дорога с любыми полосами и ширинами; затем она появится в этом списке")).clicked() {
            actions.push(Action::RoadTypes);
        }
        if let Some((rel, prof)) = chosen {
            a.road = rel;
            a.profile = prof;
        }
    }

    /// Build it: the draft goes on the map, and stays open as that junction, to be changed.
    fn build(&mut self, ed: &mut Editor, roots: &Roots) {
        let Some(d) = self.draft.clone() else { return };
        match ed.build_complex_junction(roots, &d) {
            Ok((k, id)) => {
                let again = ed.doc.as_ref().and_then(|doc| Draft::open(doc, roots, k, id));
                let arm = self.arm;
                self.set_draft(again.or(Some(d)), true);
                self.arm = arm;
                self.message = Some((tr("Built: one step, Ctrl+Z takes it back. Change it here and apply again, or close this window.", "Построен: один шаг, Ctrl+Z отменяет. Меняйте здесь и примените снова или закройте окно.").to_string(), false));
                ed.toast(tr("Complex junction built", "Сложный перекрёсток построен"));
            }
            Err(e) => self.message = Some((e, true)),
        }
    }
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
        tr("No road ends there: a new crossing of four arms to begin with", "Там нет концов дорог: для начала новый перекрёсток из четырёх въездов").to_string()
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
    if !made_here && !crate::editor::is_own_junction(&o.file) {
        return;
    }
    let (label, hint) = if made_here {
        (tr("Change in the junction creator…", "Изменить в редакторе перекрёстков…"), tr("Opens this junction in the complex junction creator: its arms, corners, crossings and road types", "Открывает этот перекрёсток в редакторе сложных перекрёстков: въезды, углы, переходы и типы дорог"))
    } else {
        (tr("Make it a complex junction…", "Сделать сложным перекрёстком…"), tr("Opens the complex junction creator on the roads of this automatic junction: corners, crossings and markings of your own", "Открывает редактор сложных перекрёстков на дорогах этого автоматического перекрёстка: свои углы, переходы и разметка"))
    };
    if ui.button(icons::labelled(Icon::Junction, label)).on_hover_text(hint).clicked() {
        actions.push(Action::EditComplexJunction(k, id));
    }
}

#[allow(dead_code)]
fn colour(c: [f32; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (c[3] * 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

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
