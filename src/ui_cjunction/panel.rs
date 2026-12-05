//! The panel beside the views: the settings of what is picked (an arm and its road type,
//! a lane and its arrows, a corner, an island, a crossing, a way through), or of the whole
//! junction when nothing is.

use egui::{Grid, RichText};

use super::edit::{self, Item};
use super::{lanes_pick, spread, ComplexJunctions};
use crate::assets::Assets;
use crate::cjunction::geom::Plan;
use crate::cjunction::{arrow, Control, Free, Junction, LaneKind, Profile, Stage, Way};
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::library::{Category, Kind, Library};
use crate::roads;
use crate::theme::pal;
use crate::ui::{check, section, Action};

fn num(ui: &mut egui::Ui, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str, hint: &str) -> egui::Response {
    ui.add(egui::DragValue::new(v).speed(speed).range(range).max_decimals(2).suffix(suffix)).on_hover_text(hint)
}

/// A number that may be left to the editor: a tick for "as given", the number otherwise.
#[allow(clippy::too_many_arguments)]
fn auto_num(ui: &mut egui::Ui, v: &mut Option<f64>, now: f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str, auto_text: &str, hint: &str) {
    ui.horizontal(|ui| {
        let mut auto = v.is_none();
        if check(ui, &mut auto, auto_text).on_hover_text(hint).changed() {
            *v = if auto { None } else { Some(now) };
        }
        match v {
            Some(x) => {
                num(ui, x, speed, range, suffix, hint);
            }
            None => {
                ui.label(RichText::new(format!("{now:.1}{suffix}")).color(pal().text_dim));
            }
        }
    });
}

pub(crate) fn panel(cj: &mut ComplexJunctions, ui: &mut egui::Ui, ed: &Editor, plan: &Plan, lib: &Library, assets: &mut Assets, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let first = cj.sel.iter().next().copied();
    let kinds = cj.sel.iter().map(std::mem::discriminant).collect::<std::collections::HashSet<_>>().len();
    if cj.sel.len() > 1 && kinds > 1 {
        section(ui, Icon::SelectAll, tr("Picked", "Выбрано"));
        ui.label(format!("{} {}", cj.sel.len(), tr("things picked: Del deletes them, Ctrl+D duplicates, M mirrors", "объектов выбрано: Del удаляет, Ctrl+D дублирует, M отражает")));
        ui.add_space(6.0);
    }
    match first {
        None => junction(cj, ui, ed, plan, lib),
        Some(Item::Arm(a)) => arm(cj, ui, a, plan, lib, assets, actions),
        Some(Item::Lane(a, l)) => lane(cj, ui, a, l, plan),
        Some(Item::Corner(a)) => corner(cj, ui, a, plan),
        Some(Item::Crosswalk(a)) | Some(Item::Stop(a)) => markings(cj, ui, a, plan),
        Some(Item::Island(i)) | Some(Item::IslandPt(i, _)) => island(cj, ui, i),
        Some(Item::Crossing(c)) => crossing(cj, ui, c),
        Some(Item::Link(k)) => link(cj, ui, k, plan),
    }
    ui.add_space(8.0);
    ui.label(RichText::new(tr(
        "In the plan: blue lanes come in, orange ones go out; white ways go straight on, blue ones turn left, green ones right, pink ones were added. Yellow handles drag; drag an arm's end to turn and lengthen it.",
        "На плане: синие полосы входят, оранжевые выходят; белые пути прямо, синие налево, зелёные направо, розовые добавлены вручную. Жёлтые ручки тянутся; конец въезда поворачивает и удлиняет его.",
    )).small().color(pal().text_dim));
}

/// The arm's name in the panel: its number round.
fn arm_name(cj: &ComplexJunctions, a: u32) -> String {
    let i = cj.draft.as_ref().and_then(|d| d.junction.arm_at(a)).map(|i| i + 1).unwrap_or(0);
    format!("{} {i}", tr("Arm", "Въезд"))
}

fn junction(cj: &mut ComplexJunctions, ui: &mut egui::Ui, ed: &Editor, plan: &Plan, lib: &Library) {
    let _ = ed;
    section(ui, Icon::Junction, tr("The junction", "Перекрёсток"));
    let Some(d) = cj.draft.as_mut() else { return };
    ui.horizontal(|ui| {
        ui.label(tr("Name", "Имя"));
        ui.add(egui::TextEdit::singleline(&mut d.junction.name).hint_text(tr("name it to save it", "назовите, чтобы сохранить")).desired_width(f32::INFINITY)).on_hover_text(tr("The name it is saved under and shows by in the objects' catalogue", "Имя, под которым он сохраняется и виден в каталоге объектов"));
    });
    let mut pick = None;
    for (i, a) in d.junction.arms.iter().enumerate() {
        let name = lib.find(&a.road).map(|x| x.name.clone()).unwrap_or_else(|| if a.road.is_empty() { tr("no road type", "нет типа дороги").to_string() } else { a.road.clone() });
        let lanes = plan.arms.get(i).map(|p| p.gate.len()).unwrap_or(0);
        let joined = d.links.get(i).copied().flatten().is_some();
        let text = format!("{}  {:>3.0}°  {name}  · {lanes} {}{}", i + 1, a.heading, tr("lanes", "полос"), if joined { tr(" · road", " · дорога") } else { "" });
        if ui.selectable_label(false, text).on_hover_text(tr("Pick this arm to set it", "Выбрать этот въезд для настройки")).clicked() {
            pick = Some(a.id);
        }
    }
    if let Some(a) = pick {
        cj.sel = edit::Selection::from([Item::Arm(a)]);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Add, tr("Add an arm", "Добавить въезд"))).on_hover_text(tr("A new arm halfway round the widest gap, of its neighbour's road type", "Новый въезд посередине самого широкого промежутка, с типом дороги соседа")).clicked() {
            d.add_arm();
        }
        let free = d.links.iter().filter(|l| l.is_none()).count();
        if ui.add_enabled(free >= 2, egui::Button::new(icons::labelled(Icon::Spread, tr("Spread evenly", "Развести равномерно")))).on_hover_text(tr("The arms not joined to roads on the map spread evenly over the room the others leave", "Въезды, не присоединённые к дорогам карты, равномерно распределяются по оставшемуся месту")).clicked() {
            spread(d);
        }
    });
    let unjoined: Vec<usize> = (0..d.junction.arms.len()).filter(|i| d.links.get(*i).copied().flatten().is_none()).collect();
    ui.horizontal(|ui| {
        ui.label(tr("Turn it", "Повернуть"));
        for (step, label) in [(-15.0, "−15°"), (-1.0, "−1°"), (1.0, "+1°"), (15.0, "+15°")] {
            if ui.add_enabled(!unjoined.is_empty(), egui::Button::new(label).small()).on_hover_text(tr("Turn the arms not joined to roads on the map round the centre", "Повернуть въезды, не присоединённые к дорогам карты, вокруг центра")).clicked() {
                for i in &unjoined {
                    d.junction.arms[*i].heading = roads::norm_deg(d.junction.arms[*i].heading + step);
                }
                d.junction.islands.iter_mut().for_each(|isl| isl.pts.iter_mut().for_each(|p| *p = turn(*p, step)));
                d.junction.crossings.iter_mut().for_each(|c| {
                    c.a = turn(c.a, step);
                    c.b = turn(c.b, step);
                });
            }
        }
    });
    Grid::new("cj all").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Every corner", "Все углы"));
        let mut r = d.junction.arms.first().map(|a| a.corner).unwrap_or(6.0);
        if num(ui, &mut r, 0.1, 0.0..=60.0, " m", tr("Set the kerb's radius of every round corner at once", "Задать радиус бордюра всех скруглённых углов сразу")).changed() {
            d.junction.arms.iter_mut().for_each(|a| a.corner = r);
        }
        ui.end_row();
        ui.label(tr("Zebra crossings", "Пешеходные переходы"));
        ui.horizontal(|ui| {
            num(ui, &mut d.junction.crosswalk_width, 0.05, 2.0..=8.0, " m", tr("How wide the zebra crossings are along the road (each arm may have its own)", "Ширина пешеходных переходов вдоль дороги (у въезда может быть своя)"));
            if ui.small_button(tr("All on", "Все")).on_hover_text(tr("A zebra crossing on every arm", "Пешеходный переход на каждом въезде")).clicked() {
                d.junction.arms.iter_mut().for_each(|a| a.crosswalk = true);
            }
            if ui.small_button(tr("All off", "Ни одного")).on_hover_text(tr("No zebra crossings over the arms", "Без пешеходных переходов на въездах")).clicked() {
                d.junction.arms.iter_mut().for_each(|a| a.crosswalk = false);
            }
        });
        ui.end_row();
        ui.label(tr("Traffic", "Движение"));
        let mut left = d.junction.left_hand;
        if check(ui, &mut left, tr("Keeps left", "Левостороннее")).on_hover_text(tr("Which side traffic keeps: the kerb's lane turns toward the kerb. A junction on the map takes the map's", "С какой стороны движение: полоса у бордюра поворачивает к бордюру. На карте берётся сторона карты")).changed() {
            d.junction.left_hand = left;
        }
        ui.end_row();
    });
    control(ui, &mut d.junction, plan);
    ui.add_space(4.0);
    section(ui, Icon::Texture, tr("Surfaces and kerbs", "Покрытия и бордюры"));
    picture(ui, "cj asphalt", tr("Roadway", "Проезжая часть"), &mut d.junction.asphalt, tr("The roadway's picture: any texture file (copied beside the junction when it is saved); none: the editor's junction asphalt", "Текстура проезжей части: любой файл (копируется к перекрёстку при сохранении); без неё: асфальт перекрёстков редактора"));
    check(ui, &mut d.junction.dropped_kerbs, tr("Kerbs lowered at crossings", "Бордюры понижены у переходов")).on_hover_text(tr("Where a zebra crossing meets the footway the kerb comes down nearly to the road, with a ramp either side, for prams and wheelchairs", "Там, где переход подходит к тротуару, бордюр опускается почти до дороги, с пандусом по сторонам, для колясок"));
    if d.junction.arms.iter().any(|a| a.profile.lanes.iter().any(|l| l.kind == 2)) {
        check(ui, &mut d.junction.tram_turns, tr("Trams turn too", "Трамваи поворачивают")).on_hover_text(tr("Tram tracks run from every arm with track into every other; off: only straight on", "Трамвайные пути идут с каждого въезда с путями на все остальные; выкл.: только прямо"));
    }
    if !d.junction.cut.is_empty() || !d.junction.added.is_empty() || !d.junction.bends.is_empty() {
        let r = ui.button(icons::labelled(Icon::Restart, tr("All ways through as the arrows give", "Все пути по стрелкам")));
        if r.on_hover_text(tr("Forget the ways taken away, added and bent by hand", "Забыть пути, убранные, добавленные и изогнутые вручную")).clicked() {
            d.junction.cut.clear();
            d.junction.added.clear();
            d.junction.bends.clear();
        }
    }
    ui.add_space(6.0);
    ui.label(RichText::new(tr(
        "Click an arm, a lane, a corner, a crossing, an island or a way through to set it. The tools above draw islands, crossings and ways; Del deletes, Ctrl+D duplicates, M mirrors, Ctrl+Z undoes.",
        "Щёлкните въезд, полосу, угол, переход, островок или путь, чтобы настроить его. Инструменты сверху рисуют островки, переходы и пути; Del удаляет, Ctrl+D дублирует, M отражает, Ctrl+Z отменяет.",
    )).small().color(pal().text_dim));
}

/// A picture chosen from a file, or none.
fn picture(ui: &mut egui::Ui, id: &str, label: &str, v: &mut Option<String>, hint: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        let shown = v.as_deref().and_then(|f| std::path::Path::new(f).file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| tr("as given", "по умолчанию").to_string());
        let r = ui.button(icons::labelled(Icon::Image, &shown)).on_hover_text(hint);
        if r.clicked()
            && let Some(f) = rfd::FileDialog::new().add_filter(tr("Pictures", "Изображения"), &["dds", "png", "jpg", "jpeg", "bmp", "tga"]).pick_file()
        {
            *v = Some(f.to_string_lossy().to_string());
        }
        if v.is_some() && ui.small_button(Icon::Close.text(13.0)).on_hover_text(tr("Back to the picture given", "Вернуть текстуру по умолчанию")).clicked() {
            *v = None;
        }
        let _ = id;
    });
}

/// Who goes first: nobody, the main road, or traffic lights and their program.
fn control(ui: &mut egui::Ui, j: &mut Junction, plan: &Plan) {
    ui.add_space(4.0);
    section(ui, Icon::Traffic, tr("Who goes first", "Кто едет первым"));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut j.control, Control::Open, tr("Nobody", "Никто")).on_hover_text(tr("No signs or lights: ways that cross block each other, who comes first goes first", "Без знаков и светофоров: пересекающиеся пути блокируют друг друга, кто первый, тот и едет"));
        ui.selectable_value(&mut j.control, Control::Priority, tr("Main road", "Главная дорога")).on_hover_text(tr("The arms ticked below are the main road: their traffic goes first, the others give way; turning across gives way to traffic straight on", "Отмеченные ниже въезды: главная дорога, её транспорт едет первым, остальные уступают; поворачивающие через встречку уступают едущим прямо"));
        ui.selectable_value(&mut j.control, Control::Lights, tr("Traffic lights", "Светофоры")).on_hover_text(tr("A light for each arm's lanes in, green in the stages below; turning across gives way to traffic straight on. Signal heads placed near the junction take their light from it", "Свой светофор у входящих полос каждого въезда, зелёный в стадиях ниже; поворачивающие через встречку уступают едущим прямо. Светофорные головы, поставленные рядом, берут сигнал от него"));
    });
    let name = |j: &Junction, id: u32| j.arm_at(id).map(|i| format!("{}", i + 1)).unwrap_or_default();
    match j.control {
        Control::Open => {}
        Control::Priority => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Main road:", "Главная:"));
                for a in j.arms.clone() {
                    let mut on = j.major.contains(&a.id);
                    if check(ui, &mut on, format!("{} {}", tr("arm", "въезд"), name(j, a.id))).on_hover_text(tr("This arm is part of the main road", "Этот въезд: часть главной дороги")).changed() {
                        j.major.retain(|x| *x != a.id);
                        if on {
                            j.major.push(a.id);
                        }
                    }
                }
            });
            if j.major.is_empty() {
                ui.label(RichText::new(tr("Tick the arms of the main road", "Отметьте въезды главной дороги")).small().color(pal().warn));
            }
        }
        Control::Lights => {
            let auto = j.stages.is_empty();
            let mut stages = j.stages_now();
            let mut changed = false;
            let mut gone = None;
            for (k, st) in stages.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{} {}", tr("Stage", "Стадия"), k + 1)).strong());
                    for a in &j.arms {
                        let mut on = st.arms.contains(&a.id);
                        if check(ui, &mut on, name(j, a.id)).on_hover_text(tr("This arm's lanes in have green in this stage", "Входящие полосы этого въезда в этой стадии на зелёный")).changed() {
                            st.arms.retain(|x| *x != a.id);
                            if on {
                                st.arms.push(a.id);
                            }
                            changed = true;
                        }
                    }
                    changed |= num(ui, &mut st.secs, 0.5, 3.0..=180.0, " s", tr("How long its green lasts", "Сколько длится её зелёный")).changed();
                    if ui.small_button(Icon::Delete.text(13.0)).on_hover_text(tr("Remove this stage", "Убрать эту стадию")).clicked() {
                        gone = Some(k);
                    }
                });
            }
            if let Some(k) = gone {
                stages.remove(k);
                changed = true;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(icons::labelled(Icon::Add, tr("Stage", "Стадия"))).on_hover_text(tr("Another stage at the end of the cycle", "Ещё одна стадия в конце цикла")).clicked() {
                    stages.push(Stage::default());
                    changed = true;
                }
                if !auto && ui.button(icons::labelled(Icon::Restart, tr("Opposite arms together", "Встречные вместе"))).on_hover_text(tr("Back to the program given: arms facing each other green together, every other arm alone", "Вернуть программу по умолчанию: встречные въезды на зелёный вместе, остальные по одному")).clicked() {
                    stages.clear();
                    changed = true;
                }
            });
            if changed {
                j.stages = stages;
            }
            Grid::new("cj lights").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.label(tr("Yellow", "Жёлтый"));
                num(ui, &mut j.yellow, 0.1, 0.0..=10.0, " s", tr("How long the yellow shows after green", "Сколько горит жёлтый после зелёного"));
                ui.end_row();
                ui.label(tr("Red all round", "Красный для всех"));
                num(ui, &mut j.all_red, 0.1, 0.0..=10.0, " s", tr("Between stages, red for everyone so the junction clears (its last second red and yellow for the next)", "Между стадиями красный для всех, чтобы перекрёсток освободился (последняя секунда: красный с жёлтым для следующих)"));
                ui.end_row();
            });
            let cycle: f64 = j.light_phases(plan).first().map(|p| p.iter().map(|x| x.1).sum()).unwrap_or(0.0);
            ui.label(RichText::new(format!("{} {cycle:.0} s", tr("Cycle", "Цикл"))).small().color(pal().text_dim));
            if j.arms.iter().any(|a| !j.stages_now().iter().any(|s| s.arms.contains(&a.id))) {
                ui.label(RichText::new(tr("An arm has green in no stage: its traffic never goes", "У въезда нет зелёного ни в одной стадии: его транспорт никогда не поедет")).small().color(pal().warn));
            }
        }
    }
}

fn turn(p: glam::DVec2, deg: f64) -> glam::DVec2 {
    // (clockwise, as headings go)
    let (s, c) = (-deg.to_radians()).sin_cos();
    glam::DVec2::new(p.x * c - p.y * s, p.x * s + p.y * c)
}

#[allow(clippy::too_many_arguments)]
fn arm(cj: &mut ComplexJunctions, ui: &mut egui::Ui, a: u32, plan: &Plan, lib: &Library, assets: &mut Assets, actions: &mut Vec<Action>) {
    let title = arm_name(cj, a);
    section(ui, Icon::Arm, &title);
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(i) = d.junction.arm_at(a) else { return };
    let joined = d.links.get(i).copied().flatten().is_some();
    let ap = plan.arms.get(i).cloned().unwrap_or_default();
    let n = d.junction.arms.len();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(n > 2, egui::Button::new(icons::labelled(Icon::Delete, tr("Remove", "Убрать")))).on_hover_text(tr("This arm goes; a road of the map it joined stays as it is", "Этот въезд убирается; дорога карты, к которой он присоединён, остаётся как есть")).clicked() {
            edit::delete(d, &edit::Selection::from([Item::Arm(a)]));
            cj.sel.clear();
        }
        if ui.button(icons::labelled(Icon::Duplicate, tr("Duplicate", "Дублировать"))).on_hover_text(tr("Another arm like this one, halfway into the wider gap beside it (Ctrl+D)", "Ещё один такой же въезд посередине более широкого промежутка рядом (Ctrl+D)")).clicked() {
            let copies = edit::duplicate(d, &edit::Selection::from([Item::Arm(a)]));
            cj.sel = copies;
        }
    });
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(i) = d.junction.arm_at(a) else { return };
    let arm = &mut d.junction.arms[i];
    Grid::new("cj arm").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Way out", "Направление")).on_hover_text(tr("The way the arm leaves the junction, in degrees clockwise from north", "Направление, в котором въезд выходит из перекрёстка, в градусах по часовой от севера"));
        ui.horizontal(|ui| {
            let mut h = arm.heading;
            let hint = if joined { tr("Turning an arm joined to a road bends the road's end onto it with a short piece", "Поворот въезда, присоединённого к дороге, загибает конец дороги на него коротким участком") } else { tr("Drag or type; or drag the arm's end in the plan", "Перетащите или введите; или тяните конец въезда на плане") };
            if num(ui, &mut h, 0.5, -720.0..=720.0, "°", hint).changed() {
                arm.heading = roads::norm_deg(h);
            }
        });
        ui.end_row();
        ui.label(tr("Off the centre", "Смещение"));
        num(ui, &mut arm.shift, 0.05, -40.0..=40.0, " m", tr("The arm's middle line this far right of the centre (looking out): roads that do not meet at one point", "Средняя линия въезда на столько правее центра (глядя наружу): дороги, которые не сходятся в одной точке"));
        ui.end_row();
        ui.label(tr("Climbs", "Уклон"));
        let mut pc = arm.grade * 100.0;
        if num(ui, &mut pc, 0.1, -15.0..=15.0, " %", tr("How the arm climbs going out from the centre (− falls): arms at different heights. Its end, where the road joins, is that much higher", "Насколько въезд поднимается от центра наружу (− опускается): въезды на разной высоте. Его конец, где присоединяется дорога, на столько выше")).changed() {
            arm.grade = pc / 100.0;
        }
        ui.end_row();
        ui.label(tr("Length", "Длина"));
        auto_num(ui, &mut arm.length, ap.reach, 0.1, 1.0..=300.0, " m", tr("Shortest", "Кратчайшая"), tr("From the centre to the arm's end, where its road joins. It is never shorter than its corners, markings and lanes need", "От центра до конца въезда, где присоединяется дорога. Не короче, чем нужно углам, разметке и полосам"));
        ui.end_row();
        ui.label(tr("Crossing", "Переход"));
        ui.horizontal(|ui| {
            check(ui, &mut arm.crosswalk, tr("Zebra", "Зебра")).on_hover_text(tr("A zebra crossing over this arm, joining the footways either side (drag it along the arm in the plan)", "Пешеходный переход через этот въезд, соединяющий тротуары по сторонам (тяните его вдоль въезда на плане)"));
            check(ui, &mut arm.stop_line, tr("Stop line", "Стоп-линия")).on_hover_text(tr("A stop line across the lanes coming in; the ways through begin at it", "Стоп-линия поперёк входящих полос; от неё начинаются пути через перекрёсток"));
        });
        ui.end_row();
    });
    // the road type: its lanes, roadway and footways
    let p = arm.profile.clone();
    let (li, lo) = p.lane_counts();
    ui.label(RichText::new(format!("{}: {li} {} · {lo} {} · {} {:.1} m · {} {:.1} / {:.1} m", tr("The road", "Дорога"), tr("in", "въезд"), tr("out", "выезд"), tr("roadway", "проезжая часть"), p.roadway_width(), tr("footways", "тротуары"), p.walk_left, p.walk_right)).small());
    // the lanes by the stop line
    ui.add_space(4.0);
    section(ui, Icon::Road, tr("Lanes at the stop line", "Полосы у стоп-линии"));
    let mut pick = None;
    for (g, l) in ap.gate.iter().enumerate() {
        let way = if l.way == Way::In { tr("in", "въезд") } else { tr("out", "выезд") };
        let arrows = if l.way == Way::In { super::view2d::arrows_text(ap.arrows.get(g).copied().unwrap_or(0)) } else { String::new() };
        if ui.selectable_label(false, format!("{}  {way}  {:.2} m  {arrows}", g + 1, l.width)).on_hover_text(tr("Pick this lane to set it", "Выбрать эту полосу для настройки")).clicked() {
            pick = Some(l.id);
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Add, tr("Turn lane across", "Полоса поворота через встречку"))).on_hover_text(tr("A lane more coming in, by the middle, for turning across the traffic; the road widens to it over the taper", "Ещё одна входящая полоса у середины, для поворота через встречное движение; дорога расширяется к ней на участке перехода")).clicked() {
            let id = edit::add_turn_lane(&mut d.junction, a, false);
            pick = id;
        }
        if ui.button(icons::labelled(Icon::Add, tr("Turn lane by the kerb", "Полоса поворота у бордюра"))).on_hover_text(tr("A lane more coming in, by the kerb, for turning toward it", "Ещё одна входящая полоса у бордюра, для поворота в её сторону")).clicked() {
            let id = edit::add_turn_lane(&mut d.junction, a, true);
            pick = id;
        }
    });
    let Some(i) = d.junction.arm_at(a) else { return };
    let arm = &mut d.junction.arms[i];
    if !arm.lanes.is_empty() {
        if ui.button(icons::labelled(Icon::Restart, tr("Lanes as the road's", "Полосы как у дороги"))).on_hover_text(tr("Forget the lanes laid out here: the road's own run straight through", "Забыть полосы, заданные здесь: полосы дороги идут прямо")).clicked() {
            arm.lanes.clear();
            arm.hold = None;
            arm.taper = None;
        }
        Grid::new("cj taper").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Held for", "Держатся"));
            auto_num(ui, &mut arm.hold, (ap.zone - ap.crosswalk.map(|c| c.1).unwrap_or(0.0).max(ap.stop.map(|s| s.1).unwrap_or(0.0)) - 0.5).max(0.0), 0.5, 0.0..=200.0, " m", tr("As given", "Как задано"), tr("How far the lanes keep the stop line's layout past it (a turn lane's length)", "Как далеко за стоп-линией полосы сохраняют свою разметку (длина полосы поворота)"));
            ui.end_row();
            ui.label(tr("Taper", "Переход"));
            auto_num(ui, &mut arm.taper, ap.taper, 0.5, 3.0..=200.0, " m", tr("As given", "Как задано"), tr("Over how long the roadway turns from the stop line's lanes into the road's", "На какой длине проезжая часть переходит от полос у стоп-линии к полосам дороги"));
            ui.end_row();
        });
    }
    if let Some(l) = pick {
        cj.sel = edit::Selection::from([Item::Lane(a, l)]);
        return;
    }
    if joined {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Joined to the road on the map: its type is that road's, so they line up. Another road type: build the junction, then change the road's type.", "Присоединён к дороге карты: тип берётся у неё, чтобы совпадать. Другой тип дороги: постройте перекрёсток, затем смените тип дороги.")).small().color(pal().text_dim));
        return;
    }
    ui.add_space(4.0);
    section(ui, Icon::Road, tr("Road type", "Тип дороги"));
    ui.horizontal(|ui| {
        ui.label(tr("Lanes in", "Полос на въезд"));
        lanes_pick(ui, "cj in", &mut cj.want_lanes.0);
        ui.label(tr("out", "на выезд"));
        lanes_pick(ui, "cj out", &mut cj.want_lanes.1);
    });
    ui.add(egui::TextEdit::singleline(&mut cj.road_search).hint_text(tr("Search road types", "Поиск типов дорог")).desired_width(f32::INFINITY)).on_hover_text(tr("Words of the road type's name or folder", "Слова из названия или папки типа дороги"));
    let current = cj.draft.as_ref().and_then(|d| d.junction.arm_at(a).map(|i| d.junction.arms[i].road.clone())).unwrap_or_default();
    let mut chosen: Option<(String, Profile)> = None;
    egui::ScrollArea::vertical().id_salt("cj roads").max_height(200.0).show(ui, |ui| {
        let mut shown = 0;
        for asset in lib.filter(Kind::Spline, Some(Category::Roads), &cj.road_search).take(400) {
            if shown >= 60 {
                break;
            }
            let prof = cj.profiles.entry(asset.rel.to_lowercase()).or_insert_with(|| None).clone();
            let prof = prof.or_else(|| {
                let m = assets.spline(&asset.rel)?;
                let p = crate::cjunction::map::is_road(&m).then(|| Profile::read(&m, false, false));
                cj.profiles.insert(asset.rel.to_lowercase(), p.clone());
                p
            });
            let Some(prof) = prof else { continue };
            let (pi, po) = prof.lane_counts();
            if cj.want_lanes.0.map(|w| w != pi).unwrap_or(false) || cj.want_lanes.1.map(|w| w != po).unwrap_or(false) {
                continue;
            }
            shown += 1;
            let on = asset.rel.eq_ignore_ascii_case(&current);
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
    if let Some((rel, prof)) = chosen
        && let Some(d) = cj.draft.as_mut()
        && let Some(i) = d.junction.arm_at(a)
    {
        let arm = &mut d.junction.arms[i];
        arm.road = rel;
        // (lanes laid out for the old road go back to the new one's)
        arm.lanes.clear();
        arm.profile = prof;
    }
}

fn lane(cj: &mut ComplexJunctions, ui: &mut egui::Ui, a: u32, l: u32, plan: &Plan) {
    let title = format!("{} · {}", arm_name(cj, a), tr("lane", "полоса"));
    section(ui, Icon::Road, &title);
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(i) = d.junction.arm_at(a) else { return };
    let ap = plan.arms.get(i).cloned().unwrap_or_default();
    let shown = ap.gate.iter().position(|g| g.id == l).and_then(|g| ap.arrows.get(g).copied()).unwrap_or(0);
    let left_hand = d.junction.left_hand;
    let mut after: Option<(bool, bool)> = None;
    let mut gone = false;
    {
        let lanes = d.junction.arms[i].gate_lanes();
        let Some(me) = lanes.iter().find(|g| g.id == l).cloned() else { return };
        let mut lane = me.clone();
        Grid::new("cj lane").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Goes", "Направление"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut lane.way, Way::In, tr("In", "Въезд")).on_hover_text(tr("Traffic on it comes into the junction", "Движение по ней въезжает на перекрёсток"));
                ui.selectable_value(&mut lane.way, Way::Out, tr("Out", "Выезд")).on_hover_text(tr("Traffic on it leaves the junction", "Движение по ней выезжает с перекрёстка"));
            });
            ui.end_row();
            ui.label(tr("Across", "Поперёк"));
            num(ui, &mut lane.x, 0.05, -40.0..=40.0, " m", tr("Its middle, right of the arm's middle line looking out (or drag it in the plan)", "Её середина правее средней линии въезда, глядя наружу (или тяните на плане)"));
            ui.end_row();
            ui.label(tr("Width", "Ширина"));
            num(ui, &mut lane.width, 0.05, 1.5..=8.0, " m", tr("How wide it is (or drag its edge's handle in the plan)", "Её ширина (или тяните ручку её края на плане)"));
            ui.end_row();
            ui.label(tr("For", "Для"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut lane.kind, LaneKind::General, tr("All", "Всех")).on_hover_text(tr("A lane for all traffic", "Полоса для всего транспорта"));
                ui.selectable_value(&mut lane.kind, LaneKind::Bus, tr("Buses", "Автобусов")).on_hover_text(tr("A bus lane: its surface red by the stop line", "Автобусная полоса: у стоп-линии покрашена красным"));
                ui.selectable_value(&mut lane.kind, LaneKind::Cycle, tr("Bicycles", "Велосипедов")).on_hover_text(tr("A cycle lane: its surface green; no car's way runs along it (OMSI has no cyclists)", "Велополоса: покрашена зелёным; пути машин по ней не идут (в OMSI нет велосипедистов)"));
            });
            ui.end_row();
        });
        if lane.way == Way::In {
            ui.label(RichText::new(tr("Arrows: the ways traffic may go from it", "Стрелки: куда можно ехать с неё")).small().strong());
            ui.horizontal(|ui| {
                let mut bits = lane.arrows.unwrap_or(shown);
                for (b, icon, hint) in [
                    (arrow::BACK, Icon::Reverse, tr("Back the way it came (a U-turn)", "Разворот")),
                    (arrow::LEFT, Icon::Left, tr("Turn left", "Налево")),
                    (arrow::STRAIGHT, Icon::Up, tr("Straight on", "Прямо")),
                    (arrow::RIGHT, Icon::Right, tr("Turn right", "Направо")),
                ] {
                    if ui.selectable_label(bits & b != 0, icon.text(18.0)).on_hover_text(hint).clicked() {
                        bits ^= b;
                        lane.arrows = Some(bits);
                    }
                }
                let mut auto = lane.arrows.is_none();
                if check(ui, &mut auto, tr("As it lies", "По положению")).on_hover_text(if left_hand { tr("Given by where it lies: by the kerb it turns left, by the middle right, between straight on", "По положению: у бордюра налево, у середины направо, между ними прямо") } else { tr("Given by where it lies: by the kerb it turns right, by the middle left, between straight on", "По положению: у бордюра направо, у середины налево, между ними прямо") }).changed() {
                    lane.arrows = if auto { None } else { Some(shown) };
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(icons::labelled(Icon::Add, tr("Lane on its left", "Полоса слева"))).on_hover_text(tr("A lane like it on its left (looking out along the arm); the lanes further left move over", "Такая же полоса слева от неё (глядя наружу вдоль въезда); полосы левее сдвигаются")).clicked() {
                after = Some((true, true));
            }
            if ui.button(icons::labelled(Icon::Add, tr("Lane on its right", "Полоса справа"))).on_hover_text(tr("A lane like it on its right (looking out along the arm); the lanes further right move over", "Такая же полоса справа от неё (глядя наружу вдоль въезда); полосы правее сдвигаются")).clicked() {
                after = Some((true, false));
            }
            gone = ui.add_enabled(lanes.len() > 1, egui::Button::new(icons::labelled(Icon::Delete, tr("Remove", "Убрать")))).on_hover_text(tr("This lane goes; the roadway narrows to the others", "Полоса убирается; проезжая часть сужается к остальным")).clicked();
        });
        if lane != me
            && let Some(g) = d.junction.arms[i].own_lanes().iter_mut().find(|g| g.id == l)
        {
            *g = lane;
        }
    }
    if let Some((_, left)) = after
        && let Some(id) = edit::add_lane(&mut d.junction, a, l, left)
    {
        cj.sel = edit::Selection::from([Item::Lane(a, id)]);
    }
    if gone {
        edit::delete(d, &edit::Selection::from([Item::Lane(a, l)]));
        cj.sel = edit::Selection::from([Item::Arm(a)]);
    }
    ui.add_space(4.0);
    if ui.button(icons::labelled(Icon::Arm, tr("The arm's settings", "Настройки въезда"))).on_hover_text(tr("Pick the arm this lane belongs to", "Выбрать въезд этой полосы")).clicked() {
        cj.sel = edit::Selection::from([Item::Arm(a)]);
    }
}

fn corner(cj: &mut ComplexJunctions, ui: &mut egui::Ui, a: u32, plan: &Plan) {
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(i) = d.junction.arm_at(a) else { return };
    let n = d.junction.arms.len();
    section(ui, Icon::Arc, &format!("{} {} – {}", tr("Corner between arms", "Угол между въездами"), i + 1, (i + 1) % n + 1));
    let c = plan.corners.get(i).cloned().unwrap_or_default();
    let next = d.junction.arms[(i + 1) % n].clone();
    let arm = &mut d.junction.arms[i];
    let free = arm.corner_free.is_some();
    ui.horizontal(|ui| {
        if ui.selectable_label(!free, tr("Round", "Скруглённый")).on_hover_text(tr("An arc of one radius (drag its diamond in the plan)", "Дуга одного радиуса (тяните ромб на плане)")).clicked() {
            arm.corner_free = None;
        }
        if ui.selectable_label(free, tr("Free", "Свободный")).on_hover_text(tr("A curve drawn freely: drag where it leaves each kerb and its two handles in the plan", "Кривая произвольной формы: на плане тяните точки, где она отходит от бордюров, и две её ручки")).clicked() && !free && c.kerb.len() > 1 {
            arm.corner_free = Some(crate::cjunction::geom::free_of(&c, arm, &next));
        }
    });
    Grid::new("cj corner").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        match &mut arm.corner_free {
            None => {
                ui.label(tr("Radius", "Радиус"));
                num(ui, &mut arm.corner, 0.1, 0.0..=80.0, " m", tr("Bigger: a wider, smoother turn and longer arms; 0: a sharp corner", "Больше: шире и плавнее поворот, длиннее въезды; 0: острый угол"));
                ui.end_row();
            }
            Some(f) => {
                let Free { ta, la, tb, lb } = f;
                ui.label(tr("Leaves this arm at", "Отходит от этого въезда на"));
                num(ui, ta, 0.1, -50.0..=200.0, " m", tr("How far out from the centre the kerb leaves this arm's line", "На каком расстоянии от центра бордюр отходит от линии этого въезда"));
                ui.end_row();
                ui.label(tr("Meets the next at", "Подходит к следующему на"));
                num(ui, tb, 0.1, -50.0..=200.0, " m", tr("How far out from the centre the kerb meets the next arm's line", "На каком расстоянии от центра бордюр подходит к линии следующего въезда"));
                ui.end_row();
                ui.label(tr("Pull", "Натяжение"));
                ui.horizontal(|ui| {
                    num(ui, la, 0.1, 0.0..=200.0, " m", tr("How far the curve runs on along this arm's kerb before it bends", "Как далеко кривая идёт вдоль бордюра этого въезда, прежде чем изогнуться"));
                    num(ui, lb, 0.1, 0.0..=200.0, " m", tr("How far it comes in along the next arm's kerb", "Как далеко она подходит вдоль бордюра следующего въезда"));
                });
                ui.end_row();
            }
        }
        ui.label(tr("Slip lane", "Съезд"));
        ui.horizontal(|ui| {
            let mut on = arm.slip.is_some();
            if check(ui, &mut on, tr("With an island", "С островком")).on_hover_text(tr("Turning traffic takes a lane of its own round the corner, cut off from the junction by an island, with a zebra crossing over it", "Поворачивающий транспорт идёт по своей полосе вокруг угла, отделённой от перекрёстка островком, с переходом через неё")).changed() {
                arm.slip = on.then_some(5.0);
                if on && arm.corner_free.is_none() {
                    arm.corner = arm.corner.max(20.0);
                }
            }
            if let Some(w) = &mut arm.slip {
                num(ui, w, 0.05, 3.0..=10.0, " m", tr("How wide the slip lane is", "Ширина съезда"));
            }
        });
        ui.end_row();
        ui.label(tr("Kerb", "Бордюр"));
        auto_num(ui, &mut arm.corner_kerb, c.kerb_h.0, 0.005, 0.0..=0.5, " m", tr("The roads'", "Как у дорог"), tr("How high the kerb round this corner stands over the road; 0: level", "Высота бордюра на этом углу над дорогой; 0: вровень"));
        ui.end_row();
        ui.label(tr("Footway", "Тротуар"));
        auto_num(ui, &mut arm.corner_walk, c.walk.0.max(c.walk.1), 0.05, 0.0..=15.0, " m", tr("The roads'", "Как у дорог"), tr("How wide the footway round this corner is; 0: none", "Ширина тротуара на этом углу; 0: без тротуара"));
        ui.end_row();
    });
}

fn markings(cj: &mut ComplexJunctions, ui: &mut egui::Ui, a: u32, plan: &Plan) {
    let title = format!("{} · {}", arm_name(cj, a), tr("crossing and stop line", "переход и стоп-линия"));
    section(ui, Icon::Walk, &title);
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(i) = d.junction.arm_at(a) else { return };
    let ap = plan.arms.get(i).cloned().unwrap_or_default();
    let width = d.junction.crosswalk_width;
    let arm = &mut d.junction.arms[i];
    Grid::new("cj marks").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        check(ui, &mut arm.crosswalk, tr("Zebra crossing", "Пешеходный переход")).on_hover_text(tr("A zebra crossing over this arm", "Пешеходный переход через этот въезд"));
        ui.label("");
        ui.end_row();
        if arm.crosswalk {
            ui.label(tr("At", "На"));
            auto_num(ui, &mut arm.crosswalk_at, ap.crosswalk.map(|c| c.0).unwrap_or(0.0), 0.1, 0.0..=200.0, " m", tr("By the corners", "У углов"), tr("Its near edge this far out from the centre (or drag it in the plan)", "Его ближний край на таком расстоянии от центра (или тяните на плане)"));
            ui.end_row();
            ui.label(tr("Width", "Ширина"));
            auto_num(ui, &mut arm.crosswalk_w, width, 0.05, 2.0..=10.0, " m", tr("The junction's", "Как у перекрёстка"), tr("How wide it is along the road", "Его ширина вдоль дороги"));
            ui.end_row();
        }
        check(ui, &mut arm.stop_line, tr("Stop line", "Стоп-линия")).on_hover_text(tr("A stop line across the lanes coming in", "Стоп-линия поперёк входящих полос"));
        ui.label("");
        ui.end_row();
        if arm.stop_line {
            ui.label(tr("At", "На"));
            auto_num(ui, &mut arm.stop_at, ap.stop.map(|s| s.0).unwrap_or(0.0), 0.1, 0.0..=200.0, " m", tr("After the crossing", "После перехода"), tr("This far out from the centre (or drag it in the plan); the ways through begin at it", "На таком расстоянии от центра (или тяните на плане); от неё начинаются пути через перекрёсток"));
            ui.end_row();
        }
    });
}

fn island(cj: &mut ComplexJunctions, ui: &mut egui::Ui, id: u32) {
    section(ui, Icon::Polygon, tr("Island", "Островок"));
    let pt = cj.sel.iter().find_map(|i| if let Item::IslandPt(x, k) = i { (*x == id).then_some(*k) } else { None });
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(isl) = d.junction.islands.iter_mut().find(|x| x.id == id) else { return };
    Grid::new("cj island").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Kind", "Вид"));
        ui.horizontal(|ui| {
            if ui.selectable_label(isl.raised, tr("Raised", "Приподнятый")).on_hover_text(tr("Raised with a kerb round it, paved like the footways; walkers may cross over it", "Приподнят, с бордюром вокруг, вымощен как тротуары; пешеходы могут переходить по нему")).clicked() {
                isl.raised = true;
                isl.area = false;
            }
            if ui.selectable_label(!isl.raised && !isl.area, tr("Painted", "Разметкой")).on_hover_text(tr("Only painted on the road: an outline and hatching", "Только разметка на дороге: контур и штриховка")).clicked() {
                isl.raised = false;
                isl.area = false;
            }
            if ui.selectable_label(!isl.raised && isl.area, tr("Surface", "Покрытие")).on_hover_text(tr("A patch of another surface laid on the road: cobbles, a coloured box, a tram's track bed", "Участок другого покрытия на дороге: брусчатка, цветная зона, трамвайное полотно")).clicked() {
                isl.raised = false;
                isl.area = true;
            }
        });
        ui.end_row();
        if isl.raised || isl.area {
            picture(ui, "cj island picture", tr("Picture", "Текстура"), &mut isl.surface, tr("Its top's picture: any texture file (copied beside the junction when it is saved); none: the footways'", "Текстура его поверхности: любой файл (копируется к перекрёстку при сохранении); без неё: как у тротуаров"));
            ui.end_row();
        }
        ui.label(tr("Rounded", "Скругление"));
        num(ui, &mut isl.round, 0.05, 0.0..=10.0, " m", tr("Its corners rounded this much", "Насколько скруглены его углы"));
        ui.end_row();
        if let Some(k) = pt
            && let Some(p) = isl.pts.get_mut(k)
        {
            ui.label(format!("{} {}", tr("Corner", "Угол"), k + 1));
            ui.horizontal(|ui| {
                num(ui, &mut p.x, 0.05, -500.0..=500.0, " m", tr("East of the centre", "К востоку от центра"));
                num(ui, &mut p.y, 0.05, -500.0..=500.0, " m", tr("North of the centre", "К северу от центра"));
            });
            ui.end_row();
        }
    });
    ui.label(RichText::new(format!("{} {} · {}", isl.pts.len(), tr("corners", "углов"), tr("drag them in the plan; Del removes the picked ones", "тяните их на плане; Del убирает выбранные"))).small().color(pal().text_dim));
}

fn crossing(cj: &mut ComplexJunctions, ui: &mut egui::Ui, id: u32) {
    section(ui, Icon::Walk, tr("Zebra crossing", "Пешеходный переход"));
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(c) = d.junction.crossings.iter_mut().find(|x| x.id == id) else { return };
    Grid::new("cj crossing").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Width", "Ширина"));
        num(ui, &mut c.width, 0.05, 1.0..=10.0, " m", tr("How wide it is along the road", "Его ширина вдоль дороги"));
        ui.end_row();
    });
    ui.label(RichText::new(tr("Its ends join the footway or island they lie on (within 3 m): drag them in the plan.", "Его концы соединяются с тротуаром или островком, на котором лежат (в пределах 3 м): тяните их на плане.")).small().color(pal().text_dim));
}

fn link(cj: &mut ComplexJunctions, ui: &mut egui::Ui, k: crate::cjunction::LinkKey, plan: &Plan) {
    section(ui, Icon::Route, tr("Way through", "Путь через перекрёсток"));
    let Some(d) = cj.draft.as_mut() else { return };
    let Some(l) = plan.links.iter().find(|l| l.key == k) else {
        ui.label(RichText::new(tr("This way is taken away. Draw it again with the Connect tool, or delete nothing.", "Этот путь убран. Проведите его снова инструментом «Путь».")).color(pal().text_dim));
        return;
    };
    let name = |(arm, lane): (usize, usize)| format!("{} {} · {} {}", tr("arm", "въезд"), arm + 1, tr("lane", "полоса"), lane + 1);
    ui.label(format!("{}: {}", tr("From", "Откуда"), name(l.from)));
    ui.label(format!("{}: {}", tr("To", "Куда"), name(l.to)));
    ui.label(RichText::new(if l.auto { tr("Given by the lane's arrows", "По стрелкам полосы") } else { tr("Added by hand", "Добавлен вручную") }).small().color(pal().text_dim));
    if l.slip.is_some() {
        ui.label(RichText::new(tr("Runs round the slip lane, along its kerb", "Идёт по съезду, вдоль его бордюра")).small().color(pal().text_dim));
    } else {
        let bent = d.junction.bends.iter().position(|(x, _)| *x == k);
        match bent {
            Some(b) => {
                Grid::new("cj link").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(tr("Pull", "Натяжение"));
                    ui.horizontal(|ui| {
                        let v = &mut d.junction.bends[b].1;
                        num(ui, &mut v[0], 0.1, 0.0..=200.0, " m", tr("How far it runs on straight from the stop line before it turns", "Как далеко путь идёт прямо от стоп-линии, прежде чем повернуть"));
                        num(ui, &mut v[1], 0.1, 0.0..=200.0, " m", tr("How far it comes in straight to the lane out", "Как далеко он подходит прямо к выходящей полосе"));
                    });
                    ui.end_row();
                });
                if ui.button(icons::labelled(Icon::Restart, tr("As drawn by itself", "Как построен сам"))).on_hover_text(tr("Forget the bend: the smooth turn again", "Забыть изгиб: снова плавный поворот")).clicked() {
                    d.junction.bends.remove(b);
                }
            }
            None => {
                ui.label(RichText::new(tr("Drag its two handles in the plan to bend it (round an island, say)", "Тяните две его ручки на плане, чтобы изогнуть (например, вокруг островка)")).small().color(pal().text_dim));
            }
        }
    }
    if ui.button(icons::labelled(Icon::LinkOff, tr("Take it away", "Убрать путь"))).on_hover_text(tr("No traffic goes this way (Del)", "Транспорт этим путём не едет (Del)")).clicked() {
        edit::delete(d, &edit::Selection::from([Item::Link(k)]));
        cj.sel.clear();
    }
}
