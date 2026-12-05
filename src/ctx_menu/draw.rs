//! Drawing the menu: a popup at the click, submenus that open on hover, panels of numbers
//! and searched lists inside them.

use egui::containers::menu::{menu_style, MenuConfig};
use egui::{Align, Id, Layout, PopupCloseBehavior, RichText};
use glam::DVec3;

use super::items::{items, Do, Facts, Item, Panel, Target, EYE_HEIGHTS};
use super::run::{copied_profile, run, Run};
use crate::doc::Sel;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::library::{Category, Kind, Library};
use crate::theme::pal;
use crate::ui_menu::ViewMenu;

const WIDTH: f32 = 250.0;
/// The most assets a searched list shows.
const LISTED: usize = 30;

/// The menu, while it is open. It closes on a choice, a click elsewhere or Esc.
pub fn show(ctx: &egui::Context, menu: &mut Option<ViewMenu>, r: &mut Run, recent: &[String]) {
    let Some(m) = *menu else { return };
    let t = Target::of(r.ed, m.hit, m.ground);
    let facts = Facts::of(r.ed, r.lib, t, m.ground, recent, r.assets.is_some());
    let list = items(&t, &facts);
    // (clicked on the ground with something selected: the selection's own menu is a submenu)
    let of_sel = match t {
        Target::Ground(..) | Target::Beyond(_) | Target::Nothing => Target::of_selection(r.ed),
        _ => None,
    };
    let sel_list = of_sel.map(|s| (s, items(&s, &Facts::of(r.ed, r.lib, s, None, recent, r.assets.is_some()))));
    let mut chosen: Option<(Do, Target)> = None;
    let popup = egui::Popup::new(Id::new("view menu"), ctx.clone(), egui::PopupAnchor::Position(m.at), egui::LayerId::background())
        .kind(egui::PopupKind::Menu)
        .layout(Layout::top_down_justified(Align::Min))
        .style(menu_style)
        .info(egui::UiStackInfo::new(egui::UiKind::Menu).with_tag_value(MenuConfig::MENU_CONFIG_TAG, MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)))
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .open(true)
        .show(|ui| {
            ui.set_min_width(WIDTH);
            title(ui, r, t, m.ground);
            ui.separator();
            if let Some(d) = draw_items(ui, &list, r, t) {
                chosen = Some((d, t));
            }
            if let Some((s, sl)) = &sel_list {
                ui.separator();
                let n = r.ed.selection().len();
                let label = format!("{} ({n})", tr("The selection", "Выделенное"));
                let resp = ui.menu_button(icons::labelled(Icon::SelectAll, &label), |ui| {
                    ui.set_min_width(WIDTH);
                    draw_items(ui, sl, r, *s)
                });
                resp.response.on_hover_text(tr("What can be done to what is selected", "Что можно сделать с выделенным"));
                if let Some(Some(d)) = resp.inner {
                    chosen = Some((d, *s));
                }
                if entry(ui, &Do::Deselect, None, r.lib) {
                    chosen = Some((Do::Deselect, *s));
                }
            }
        });
    let mut done = false;
    if let Some((d, t)) = chosen {
        // (on the ground, the selection's entries act where the click was, as in its own menu)
        run(&d, t, m.ground, r);
        done = true;
    }
    if let Some(text) = r.clipboard.take() {
        ctx.copy_text(text);
    }
    let closing = popup.map(|p| p.response.should_close()).unwrap_or(true);
    // (a press in the view, off every menu: the menu goes; the press does what it does)
    let pressed_off = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().and_then(|p| ctx.layer_id_at(p)).map(|l| l.order != egui::Order::Foreground).unwrap_or(true);
    if done || closing || pressed_off || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *menu = None;
    }
}

/// What the menu is about, on its first line.
fn title(ui: &mut egui::Ui, r: &Run, t: Target, ground: Option<DVec3>) {
    let name = |file: &str| r.lib.find(file).map(|a| a.name.clone()).unwrap_or_else(|| file.rsplit('\\').next().unwrap_or(file).to_string());
    let doc = r.ed.doc.as_ref();
    let (text, more) = match t {
        Target::Object(s) => {
            let file = doc.and_then(|d| match s {
                Sel::Object(k, id) => crate::selection::any_object(d, k, id).map(|o| o.file.clone()),
                Sel::Attached(k, id) => d.attachment(k, id).map(|a| a.file.clone()),
                Sel::Spline(..) => None,
            });
            let kind = r.lib.find(file.as_deref().unwrap_or("")).map(|a| a.category.label().to_string()).unwrap_or_else(|| tr("Object", "Объект").into());
            (file.map(|f| name(&f)).unwrap_or_default(), kind)
        }
        Target::Spline(k, id) => {
            let s = doc.and_then(|d| d.spline(k, id));
            (s.map(|s| name(&s.file)).unwrap_or_default(), s.map(|s| format!("{} · {:.1} m", tr("Spline", "Сплайн"), s.length)).unwrap_or_default())
        }
        Target::Many(n) => match r.ed.selected_group() {
            Some(g) => (format!("{} «{}»", tr("Group", "Группа"), r.ed.groups()[g].name), format!("{} {n}", tr("Selected:", "Выбрано:"))),
            None => (format!("{} {n}", tr("Selected:", "Выбрано:")), String::new()),
        },
        Target::Ground(g, k) => (tr("Ground", "Земля").into(), format!("{} {}, {} · {:.1} m", tr("tile", "тайл"), k.0, k.1, doc.map(|d| d.ground(g.truncate())).unwrap_or(g.z))),
        Target::Beyond(_) => (tr("Beside the map", "Рядом с картой").into(), String::new()),
        Target::Nothing => (tr("Nothing here", "Здесь ничего нет").into(), String::new()),
    };
    let _ = ground;
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::ui::short(&text, 34)).strong().color(pal().text_strong));
        if !more.is_empty() {
            ui.label(RichText::new(more).small().color(pal().text_dim));
        }
    });
}

/// The entries; the one chosen.
fn draw_items(ui: &mut egui::Ui, list: &[Item], r: &mut Run, t: Target) -> Option<Do> {
    let mut chosen = None;
    for i in list {
        match i {
            Item::Sep => {
                ui.separator();
            }
            Item::Do(d, why) => {
                if entry(ui, d, *why, r.lib) {
                    chosen = Some(d.clone());
                }
            }
            Item::Sub(label, icon, help, sub) => {
                let resp = ui.menu_button(icons::labelled(*icon, label), |ui| {
                    ui.set_min_width(WIDTH);
                    draw_items(ui, sub, r, t)
                });
                resp.response.on_hover_text(*help);
                if let Some(Some(d)) = resp.inner {
                    chosen = Some(d);
                }
            }
            Item::Panel(p) => {
                if let Some(d) = panel(ui, p, r, t) {
                    chosen = Some(d);
                }
            }
        }
    }
    chosen
}

/// One entry: its icon, words, key; what it does on hover, or why it is greyed out.
fn entry(ui: &mut egui::Ui, d: &Do, why: Option<&str>, lib: &Library) -> bool {
    let b = egui::Button::new(icons::labelled(d.icon(), &d.label(lib))).shortcut_text(d.keys());
    let resp = ui.add_enabled(why.is_none(), b);
    match why {
        Some(w) => resp.on_disabled_hover_text(w).clicked(),
        None => resp.on_hover_text(d.help()).clicked(),
    }
}

/// A panel inside a submenu; what it chose.
fn panel(ui: &mut egui::Ui, p: &Panel, r: &mut Run, t: Target) -> Option<Do> {
    match p {
        Panel::Ends(k, id) => {
            let e = {
                let doc = r.ed.doc.as_ref()?;
                crate::ui_edit::spline_ends(ui, doc, *k, *id, None)
            };
            crate::ui_edit::apply_ends(r.ed, ui.ctx(), *k, *id, e);
            None
        }
        Panel::Rows => {
            crate::ui_edit::rows_section(ui, r.ed, r.lib);
            None
        }
        Panel::Replace(cat) => {
            let mut first: Vec<String> = r.ed.object_type.iter().cloned().collect();
            first.retain(|f| r.lib.find(f).map(|a| a.kind == Kind::Object).unwrap_or(false));
            picker(ui, r.lib, "replace", Kind::Object, *cat, &first).map(Do::Replace)
        }
        Panel::Retype => {
            let mut first: Vec<String> = copied_profile().into_iter().chain(r.ed.road_type.iter().cloned()).collect();
            first.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            let cat = match t {
                Target::Spline(k, id) => r.ed.doc.as_ref().and_then(|d| d.spline(k, id)).and_then(|s| r.lib.find(&s.file)).map(|a| a.category),
                _ => None,
            };
            picker(ui, r.lib, "retype", Kind::Spline, cat.unwrap_or(Category::Roads), &first).map(Do::Retype)
        }
        Panel::EyeHeight => {
            let id = Id::new("view menu eye height");
            let mut h: u16 = ui.data(|d| d.get_temp(id)).unwrap_or(EYE_HEIGHTS[1]);
            let mut go = false;
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut h).range(1..=5000).suffix(" m")).on_hover_text(tr("How high above the point the camera's eye is", "Как высоко над точкой глаз камеры"));
                go = ui.button(icons::labelled(Icon::Camera, tr("Go", "Перейти"))).on_hover_text(Do::EyeHeight(h).help()).clicked();
            });
            ui.data_mut(|d| d.insert_temp(id, h));
            go.then_some(Do::EyeHeight(h))
        }
        Panel::Facts => {
            facts(ui, r, t);
            None
        }
    }
}

/// Assets of one kind to choose from: `first` (the catalogue's choice, what was copied), then
/// those of `cat`, or every one whose name or folder has the words typed.
fn picker(ui: &mut egui::Ui, lib: &Library, key: &str, kind: Kind, cat: Category, first: &[String]) -> Option<String> {
    let id = Id::new(("view menu search", key));
    let mut q: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut chosen = None;
    ui.add(egui::TextEdit::singleline(&mut q).hint_text(tr("Search", "Поиск")).desired_width(WIDTH - 16.0)).on_hover_text(tr("Words of its name or folder; empty: the same kind as this one", "Слова из названия или папки; пусто: того же вида, что этот"));
    ui.data_mut(|d| d.insert_temp(id, q.clone()));
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut shown = 0;
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        let found = lib.assets.iter().filter(|a| a.kind == kind && if words.is_empty() { a.category == cat } else { words.iter().all(|w| a.haystack.contains(w.as_str())) });
        let firsts = first.iter().filter_map(|f| lib.find(f));
        for a in firsts.chain(found.filter(|a| !first.iter().any(|f| f.eq_ignore_ascii_case(&a.rel)))) {
            if shown >= LISTED {
                ui.label(RichText::new(tr("More: type more of its name", "Ещё: введите больше от названия")).small().color(pal().text_dim));
                break;
            }
            shown += 1;
            let d = if kind == Kind::Object { Do::Replace(a.rel.clone()) } else { Do::Retype(a.rel.clone()) };
            let b = egui::Button::new(icons::labelled(d.icon(), &crate::ui::short(&a.name, 36)));
            if ui.add(b).on_hover_text(format!("{}\n{}", d.help(), a.rel)).clicked() {
                chosen = Some(a.rel.clone());
            }
        }
        if shown == 0 {
            ui.label(RichText::new(tr("Nothing found", "Ничего не найдено")).small().color(pal().text_dim));
        }
    });
    chosen
}

/// What the clicked thing is, as rows of facts; its file can be copied.
fn facts(ui: &mut egui::Ui, r: &mut Run, t: Target) {
    let Some(doc) = r.ed.doc.as_ref() else { return };
    let mut rows: Vec<(&str, String)> = Vec::new();
    let mut file = None;
    match t {
        Target::Object(Sel::Object(k, id)) => {
            if let Some(o) = crate::selection::any_object(doc, k, id) {
                let (base, f) = crate::scaled::base_of(&o.file);
                file = Some(o.file.clone());
                rows.push((tr("Tile", "Тайл"), format!("{}, {}", k.0, k.1)));
                if let Some(p) = o.parent_id {
                    rows.push((tr("Hangs on", "Висит на"), format!("{p} · {} {}", tr("point", "точка"), o.attach_index)));
                } else {
                    let w = crate::doc::tile_origin(k);
                    rows.push((tr("Location", "Расположение"), format!("{:.2}, {:.2}", w.x + o.pos[0], w.y + o.pos[1])));
                    rows.push((tr("Height", "Высота"), format!("{:.2} m", o.pos[2])));
                }
                rows.push((tr("Rotation", "Поворот"), format!("{:.1}°, {:.1}°, {:.1}°", o.rot[0], o.rot[1], o.rot[2])));
                if (f - DVec3::ONE).abs().max_element() > 1e-6 {
                    rows.push((tr("Scale", "Масштаб"), format!("{:.2} × {:.2} × {:.2} ({})", f.x, f.y, f.z, base.rsplit('\\').next().unwrap_or(&base))));
                }
                rows.push(("IDCode", id.to_string()));
            }
        }
        Target::Object(Sel::Attached(k, id)) => {
            if let Some(a) = doc.attachment(k, id) {
                file = Some(a.file.clone());
                rows.push((tr("Tile", "Тайл"), format!("{}, {}", k.0, k.1)));
                rows.push((tr("Along the road", "Вдоль дороги"), format!("{:.2} m", a.offset[2])));
                rows.push((tr("Beside it (right +)", "Сбоку (вправо +)"), format!("{:.2} m", a.offset[0])));
                if a.interval > 1e-6 {
                    rows.push((tr("Every", "Шаг"), format!("{:.2} m", a.interval)));
                }
                rows.push(("IDCode", id.to_string()));
            }
        }
        Target::Spline(k, id) | Target::Object(Sel::Spline(k, id)) => {
            if let Some(s) = doc.spline(k, id) {
                let c = omsi_geometry::SplineCurve::from_map(s, crate::doc::tile_origin(k));
                file = Some(s.file.clone());
                rows.push((tr("Tile", "Тайл"), format!("{}, {}", k.0, k.1)));
                rows.push((tr("Length", "Длина"), format!("{:.2} m", s.length)));
                rows.push((tr("Radius", "Радиус"), if s.radius == 0.0 { tr("straight", "прямая").into() } else { format!("{:.1} m", s.radius.abs()) }));
                rows.push((tr("Height", "Высота"), format!("{:.2} → {:.2} m", c.point_at(0.0).z, c.end_point().z)));
                rows.push(("IDCode", id.to_string()));
            }
        }
        _ => {}
    }
    egui::Grid::new("view menu facts").num_columns(2).spacing(egui::vec2(8.0, 3.0)).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).color(pal().text_dim));
            ui.label(v);
            ui.end_row();
        }
    });
    if let Some(f) = file {
        ui.label(RichText::new(&f).small().color(pal().text_dim));
        if ui.button(icons::labelled(Icon::Copy, tr("Copy the file's path", "Копировать путь к файлу"))).on_hover_text(tr("Its path in the content folder, as the map's files name it", "Его путь в папке контента, как его называют файлы карты")).clicked() {
            r.clipboard = Some(f);
        }
    }
}

/// Every entry the menu would offer for what `hit` and `ground` name (for the tests).
#[cfg(test)]
pub fn offered(r: &Run, hit: Option<Sel>, ground: Option<DVec3>, recent: &[String]) -> Vec<(Do, Option<&'static str>)> {
    let t = Target::of(r.ed, hit, ground);
    super::items::flat(&items(&t, &Facts::of(r.ed, r.lib, t, ground, recent, r.assets.is_some())))
}
