//! The properties' section that sets path rules on the selected roads at once: which of their
//! paths, one rule put on all of them or taken away, the rules of one path copied and pasted
//! onto the others, and the sets of rules kept under a name.

use egui::{Margin, RichText};

use crate::doc::Sel;
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::library::Library;
use crate::path_rules::{self, Change, Pick, Preset, Rule, Which};
use crate::theme::pal;
use crate::ui::{check, Action};
use crate::ui_edit::{rule_name, RULES};

/// What the section is set to, kept between frames.
#[derive(Clone, Default)]
struct Form {
    pick: Pick,
    rule: Rule,
    /// The path whose rules are copied (of the road shown first).
    from: i32,
    copied: Vec<Rule>,
    name: String,
}

fn summary(rules: &[Rule]) -> String {
    rules
        .iter()
        .map(|r| if RULES.iter().any(|(k, v)| *k == r.kind && !*v) { rule_name(&r.kind).to_string() } else { format!("{} {}", rule_name(&r.kind), r.value) })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The section, when roads are selected (one or many).
pub fn section(ui: &mut egui::Ui, ed: &mut Editor, lib: &Library, presets: &[Preset], actions: &mut Vec<Action>) {
    let roads = path_rules::selected_roads(ed, lib);
    if roads.is_empty() {
        return;
    }
    let key = egui::Id::new("rules on the selection");
    let mut f: Form = ui.data_mut(|d| d.get_temp_mut_or_default::<Form>(key).clone());
    let most = roads.iter().map(|r| r.2.len()).max().unwrap_or(0).max(1);
    let chosen: usize = roads.iter().map(|(_, _, paths, mirror)| f.pick.paths(paths, *mirror).len()).sum();
    let mut change: Option<Change> = None;
    let mut list = presets.to_vec();
    let mut save_list = false;
    let mut open = false;
    egui::Frame::new().inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
        let head = egui::CollapsingHeader::new(icons::heading(Icon::Traffic, tr("Rules on many paths", "Правила на многих путях"))).id_salt("rules many").show(ui, |ui| {
            ui.label(RichText::new(tr("A rule put on the chosen paths (lanes) of every selected road in one step: select a stretch of road first (a box, Ctrl + click, or the whole road)", "Правило ставится на выбранные пути (полосы) всех выделенных дорог за один шаг: сначала выделите участок дороги (рамкой, Ctrl + клик или всю дорогу)")).small().color(pal().text_dim));
            ui.add_space(4.0);
            // which paths
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Paths", "Пути")).color(pal().text_dim));
                let shown = match f.pick.which {
                    Which::All => tr("All", "Все"),
                    Which::Along => tr("Along the road", "По направлению дороги"),
                    Which::Against => tr("Against the road", "Против направления дороги"),
                    Which::Numbers(_) => tr("By number", "По номеру"),
                };
                egui::ComboBox::from_id_salt("rules many which").selected_text(shown).width(150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.pick.which, Which::All, tr("All", "Все"));
                    ui.selectable_value(&mut f.pick.which, Which::Along, tr("Along the road", "По направлению дороги")).on_hover_text(tr("The paths whose traffic goes from the road's start to its end", "Пути, движение по которым идёт от начала дороги к её концу"));
                    ui.selectable_value(&mut f.pick.which, Which::Against, tr("Against the road", "Против направления дороги")).on_hover_text(tr("The paths whose traffic goes from the road's end to its start", "Пути, движение по которым идёт от конца дороги к её началу"));
                    if ui.selectable_label(matches!(f.pick.which, Which::Numbers(_)), tr("By number", "По номеру")).clicked() && !matches!(f.pick.which, Which::Numbers(_)) {
                        f.pick.which = Which::Numbers(Default::default());
                    }
                });
            });
            if let Which::Numbers(n) = &mut f.pick.which {
                ui.horizontal_wrapped(|ui| {
                    for i in 0..most as i32 {
                        let mut on = n.contains(&i);
                        if ui.toggle_value(&mut on, format!("#{i}")).changed() {
                            if on { n.insert(i) } else { n.remove(&i) };
                        }
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    check(ui, &mut f.pick.kinds[0], tr("Lanes", "Полосы"));
                    check(ui, &mut f.pick.kinds[2], tr("Tracks", "Рельсы"));
                    check(ui, &mut f.pick.kinds[1], tr("Footpaths", "Тротуары"));
                });
            }
            ui.label(RichText::new(format!("{} {chosen} · {} {}", tr("paths:", "путей:"), tr("roads:", "дорог:"), roads.len())).small().color(pal().text_dim));
            ui.add_space(4.0);
            // one rule
            ui.horizontal(|ui| {
                let before = f.rule.kind.clone();
                egui::ComboBox::from_id_salt("rules many kind").selected_text(rule_name(&f.rule.kind)).width(130.0).show_ui(ui, |ui| {
                    for (k, _) in RULES {
                        ui.selectable_value(&mut f.rule.kind, k.to_string(), rule_name(k));
                    }
                });
                if f.rule.kind != before {
                    f.rule = Rule::starting(&f.rule.kind);
                }
                if RULES.iter().any(|(k, v)| *k == f.rule.kind && *v) {
                    ui.add(egui::DragValue::new(&mut f.rule.value).speed(0.1).max_decimals(2));
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(chosen > 0, egui::Button::new(icons::labelled(Icon::Check, tr("Set on the paths", "Поставить на пути")))).on_hover_text(tr("In place of a rule of this kind already there", "Вместо уже стоящего правила этого вида")).clicked() {
                    change = Some(Change::Set(vec![f.rule.clone()]));
                }
                if ui.add_enabled(chosen > 0, egui::Button::new(icons::labelled(Icon::Delete, tr("Remove it", "Убрать его")))).on_hover_text(tr("The rules of this kind taken off the paths", "Правила этого вида снимаются с путей")).clicked() {
                    change = Some(Change::Remove(Some(f.rule.kind.clone())));
                }
            });
            if ui.add_enabled(chosen > 0, egui::Button::new(icons::labelled(Icon::Eraser, tr("Remove all their rules", "Убрать все их правила")))).clicked() {
                change = Some(Change::Remove(None));
            }
            ui.add_space(6.0);
            // copied from one path
            ui.label(RichText::new(tr("Copy and paste", "Копировать и вставить")).strong());
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut f.from).range(0..=most as i32 - 1).prefix("#")).on_hover_text(tr("A path of the road shown first", "Путь дороги, показанной первой"));
                if ui.button(icons::labelled(Icon::Copy, tr("Copy its rules", "Копировать его правила"))).clicked() {
                    let (k, id) = (roads[0].0, roads[0].1);
                    f.copied = ed.doc.as_ref().and_then(|d| d.spline(k, id)).map(|s| path_rules::of_path(&s.rules, f.from)).unwrap_or_default();
                    if f.copied.is_empty() {
                        ed.toast(tr("That path has no rules", "У этого пути нет правил"));
                    }
                }
            });
            if !f.copied.is_empty() {
                ui.label(RichText::new(summary(&f.copied)).small().color(pal().text_dim));
                if ui.add_enabled(chosen > 0, egui::Button::new(icons::labelled(Icon::Paste, tr("Paste on the paths", "Вставить на пути")))).clicked() {
                    change = Some(Change::Set(f.copied.clone()));
                }
            }
            ui.add_space(6.0);
            // kept under a name
            ui.label(RichText::new(tr("Presets", "Наборы")).strong());
            let mut remove = None;
            for (i, p) in list.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.add_enabled(chosen > 0, egui::Button::new(icons::labelled(Icon::Check, &p.name)).truncate()).on_hover_text(summary(&p.rules)).clicked() {
                        change = Some(Change::Set(p.rules.clone()));
                    }
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                list.remove(i);
                save_list = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut f.name).hint_text(tr("Name", "Название")).desired_width(110.0));
                let can = !f.copied.is_empty() && !f.name.trim().is_empty();
                if ui.add_enabled(can, egui::Button::new(icons::labelled(Icon::Save, tr("Save the copied rules", "Сохранить скопированные")))).on_disabled_hover_text(tr("Copy a path's rules and give them a name first", "Сначала скопируйте правила пути и дайте им название")).clicked() {
                    let name = f.name.trim().to_string();
                    list.retain(|p| p.name != name);
                    list.push(Preset { name, rules: f.copied.clone() });
                    f.name.clear();
                    save_list = true;
                }
            });
        });
        open = head.body_returned.is_some();
    });
    // (the view shows the path numbers of the road shown first)
    if open {
        ed.path_numbers = ed.selected.filter(|s| matches!(s, Sel::Spline(..)));
    } else if ed.selection().len() > 1 {
        ed.path_numbers = None;
    }
    ui.data_mut(|d| d.insert_temp(key, f.clone()));
    if save_list {
        actions.push(Action::RulePresets(list));
    }
    if let Some(c) = change {
        let (roads, paths) = ed.rules_to_selection(lib, &f.pick, &c);
        ed.toast(format!("{} {roads} · {} {paths}", tr("Roads changed:", "Изменено дорог:"), tr("paths:", "путей:")));
    }
}
