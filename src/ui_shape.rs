//! The panels of a custom shape (`shape`): its texture and how it lies on the shape, Fit To
//! Mesh, and in the node mode its strips and nodes.

use egui::RichText;

use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::shape::{CustomShape, UvMode};
use crate::shape_edit::Session;
use crate::theme::pal;
use crate::ui::Action;

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeAction {
    /// A new shape in the middle of the view, its nodes being edited.
    New,
    /// Into the node mode of the selected shape, or out of it (Tab).
    ToggleEdit,
    /// A picture or a texture chosen from a file laid on it.
    PickTexture,
    /// Its strips let go: an object whose mesh is edited as any other's.
    MakePlain,
}

fn heading(ui: &mut egui::Ui, icon: Icon, text: &str) {
    ui.add_space(8.0);
    ui.label(icons::heading(icon, text));
    ui.add_space(2.0);
}

fn dim(text: &str) -> RichText {
    RichText::new(text).small().color(pal().text_dim)
}

/// The shape changed in the panel: one step of undo for a whole drag of a number.
fn panel_changed(s: &mut Session, before: CustomShape, after: CustomShape, ui: &egui::Ui) {
    let dragging = ui.ctx().dragged_id().is_some();
    if before != after {
        s.panel_change(before, after, dragging);
    } else if !dragging {
        s.panel_drag = false;
    }
}

/// The Objects tool's button for a new shape.
pub fn makers(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    ui.add_space(6.0);
    ui.label(dim(tr("Custom shape", "Произвольная форма")));
    if ui
        .button(icons::labelled(Icon::Shapes, tr("New custom shape", "Новая произвольная форма")))
        .on_hover_text(tr(
            "A surface made between rows of nodes (strips) that you move, add and take away, with a texture you turn, scale, move and mirror. With Fit To Mesh it lies on the roads and ground under it as you drag it, curves and banking included",
            "Поверхность между рядами узлов (полосами), которые можно двигать, добавлять и удалять, с текстурой, которую можно поворачивать, масштабировать, сдвигать и отражать. С «Прилеганием к мешу» она ложится на дороги и землю под собой при перетаскивании, с изгибами и виражами",
        ))
        .clicked()
    {
        actions.push(Action::Shape(ShapeAction::New));
    }
}

/// The selected shape's panel (in place of an object's mesh panel).
pub fn object_panel(ui: &mut egui::Ui, ed: &mut Editor, actions: &mut Vec<Action>) {
    let Some(s) = ed.shape.as_mut() else { return };
    heading(ui, Icon::Shapes, tr("Custom shape", "Произвольная форма"));
    ui.horizontal_wrapped(|ui| {
        let (label, hint) = if s.editing {
            (tr("Done with the nodes (Tab)", "Закончить с узлами (Tab)"), tr("Back to moving the whole shape", "Вернуться к перемещению всей формы"))
        } else {
            (tr("Edit the nodes (Tab)", "Редактировать узлы (Tab)"), tr("Move, add and delete the shape's nodes and strips in the view", "Двигать, добавлять и удалять узлы и полосы формы в окне"))
        };
        if ui.add(egui::Button::new(icons::labelled(Icon::Edit, label)).fill(if s.editing { pal().accent } else { pal().widget })).on_hover_text(hint).clicked() {
            actions.push(Action::Shape(ShapeAction::ToggleEdit));
        }
        if ui.add_enabled(s.can_undo(), egui::Button::new(Icon::Undo.text(15.0))).on_hover_text(tr("Undo the last change of the shape", "Отменить последнее изменение формы")).clicked() {
            s.undo();
        }
        if ui.add_enabled(s.can_redo(), egui::Button::new(Icon::Redo.text(15.0))).on_hover_text(tr("Redo the change of the shape", "Вернуть изменение формы")).clicked() {
            s.redo();
        }
    });
    let shape = s.shape();
    let tris = s.src.model.parts.first().map(|p| p.mesh.faces.len()).unwrap_or(0);
    ui.label(dim(&format!("{} {} · {} {} · {} {}", shape.strips.len(), tr("strips", "полос"), shape.node_count(), tr("nodes", "узлов"), tris, tr("triangles", "треугольников"))));
    ui.horizontal(|ui| {
        ui.label(dim(tr("Name", "Имя")));
        let mut n = s.src.name.clone();
        if ui.add(egui::TextEdit::singleline(&mut n).desired_width(f32::INFINITY)).on_hover_text(tr("The name the object has in the catalogue", "Имя объекта в каталоге")).changed() {
            s.src.name = n;
            s.dirty = true;
        }
    });
    let before = s.shape().clone();
    let mut sh = before.clone();
    texture_ui(ui, &mut sh, actions);
    fit_ui(ui, &mut sh, s);
    panel_changed(s, before, sh, ui);
    ui.add_space(8.0);
    if ui
        .button(icons::labelled(Icon::Model3d, tr("Turn into a plain mesh", "Превратить в обычный меш")))
        .on_hover_text(tr("Let go of the strips: the object keeps its mesh as it is now and is edited as any other (Tab, modifiers, UV). Its nodes cannot be edited after that", "Отпустить полосы: объект сохранит меш как сейчас и будет редактироваться как любой другой (Tab, модификаторы, UV). Узлы после этого не редактируются"))
        .clicked()
    {
        actions.push(Action::Shape(ShapeAction::MakePlain));
    }
}

fn texture_ui(ui: &mut egui::Ui, sh: &mut CustomShape, actions: &mut Vec<Action>) {
    heading(ui, Icon::Texture, tr("Texture", "Текстура"));
    ui.horizontal_wrapped(|ui| {
        let name = sh.texture.clone().unwrap_or_else(|| tr("UV check (stripes)", "Проверка UV (полосы)").to_string());
        ui.label(RichText::new(name).color(pal().text));
        if ui.button(icons::labelled(Icon::Image, tr("Choose…", "Выбрать…"))).on_hover_text(tr("Choose a picture or a texture to lay on the shape (it is copied beside the object)", "Выберите картинку или текстуру для формы (она копируется к объекту)")).clicked() {
            actions.push(Action::Shape(ShapeAction::PickTexture));
        }
        if sh.texture.is_some() && icons::small(ui, Icon::Close, tr("No texture: red, green and blue stripes that show how a texture would run", "Без текстуры: красные, зелёные и синие полосы показывают, как ляжет текстура")).clicked() {
            sh.texture = None;
            sh.alpha = 0;
        }
    });
    ui.horizontal(|ui| {
        ui.label(dim(tr("Laid", "Укладка")));
        ui.selectable_value(&mut sh.uv.mode, UvMode::Strips, tr("along the strips", "вдоль полос")).on_hover_text(tr("U runs along each strip (to both edges of a curve, as a road's texture), V across the strips", "U идёт вдоль каждой полосы (до обоих краёв изгиба, как текстура дороги), V поперёк полос"));
        ui.selectable_value(&mut sh.uv.mode, UvMode::Above, tr("from above", "сверху")).on_hover_text(tr("Projected straight down: the texture keeps north up whatever the shape", "Проекция сверху: текстура смотрит на север при любой форме"));
    });
    egui::Grid::new("shape uv").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label(dim(tr("Scale U, V (m)", "Масштаб U, V (м)")));
        ui.horizontal(|ui| {
            let (mut u, mut v) = (sh.uv.scale[0], sh.uv.scale[1]);
            if ui.add(egui::DragValue::new(&mut u).range(0.01..=1000.0).speed(0.02)).on_hover_text(tr("Metres one repeat of the texture covers along U", "Сколько метров занимает один повтор текстуры по U")).changed() {
                sh.uv.set_scale_u(u);
            }
            let lock = if sh.uv.lock { Icon::Lock } else { Icon::Unlock };
            if ui.selectable_label(sh.uv.lock, lock.text(15.0)).on_hover_text(tr("Scale U and V together, keeping their ratio", "Масштабировать U и V вместе, сохраняя соотношение")).clicked() {
                sh.uv.lock = !sh.uv.lock;
            }
            if ui.add(egui::DragValue::new(&mut v).range(0.01..=1000.0).speed(0.02)).on_hover_text(tr("Metres one repeat of the texture covers along V", "Сколько метров занимает один повтор текстуры по V")).changed() {
                sh.uv.set_scale_v(v);
            }
        });
        ui.end_row();
        ui.label(dim(tr("Offset U, V", "Сдвиг U, V")));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut sh.uv.offset[0]).speed(0.01)).on_hover_text(tr("Moves the texture along U (1 is one repeat)", "Сдвигает текстуру по U (1 — один повтор)"));
            ui.add(egui::DragValue::new(&mut sh.uv.offset[1]).speed(0.01)).on_hover_text(tr("Moves the texture along V (1 is one repeat)", "Сдвигает текстуру по V (1 — один повтор)"));
        });
        ui.end_row();
        ui.label(dim(tr("Rotate", "Поворот")));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut sh.uv.rotate).speed(0.5).suffix("°")).on_hover_text(tr("Turns the texture on the shape", "Поворачивает текстуру на форме"));
            if icons::small(ui, Icon::RotateLeft, tr("Turn the texture 90° to the left", "Повернуть текстуру на 90° влево")).clicked() {
                sh.uv.rotate = (sh.uv.rotate + 90.0).rem_euclid(360.0);
            }
            if icons::small(ui, Icon::Rotate, tr("Turn the texture 90° to the right", "Повернуть текстуру на 90° вправо")).clicked() {
                sh.uv.rotate = (sh.uv.rotate - 90.0).rem_euclid(360.0);
            }
        });
        ui.end_row();
        ui.label(dim(tr("Mirror", "Отразить")));
        ui.horizontal(|ui| {
            ui.toggle_value(&mut sh.uv.mirror[0], icons::labelled(Icon::Flip, "U")).on_hover_text(tr("Mirror the texture along U", "Отразить текстуру по U"));
            ui.toggle_value(&mut sh.uv.mirror[1], icons::labelled(Icon::SwapVert, "V")).on_hover_text(tr("Mirror the texture along V", "Отразить текстуру по V"));
        });
        ui.end_row();
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Fit, tr("Fit once", "Уложить один раз"))).on_hover_text(tr("Scale and move the texture so that it covers the shape exactly once (its turn and mirroring kept)", "Масштабировать и сдвинуть текстуру так, чтобы она покрыла форму ровно один раз (поворот и отражение сохраняются)")).clicked() {
            let raw: Vec<glam::Vec2> = sh.raw_uvs().into_iter().flatten().collect();
            sh.uv.fit(&raw);
        }
        if ui.button(icons::labelled(Icon::Restart, tr("Reset", "Сбросить"))).on_hover_text(tr("The texture back to 2 m a repeat, unturned and unmirrored", "Текстура снова 2 м на повтор, без поворота и отражения")).clicked() {
            let mode = sh.uv.mode;
            sh.uv = crate::shape::UvMap { mode, ..Default::default() };
        }
        ui.checkbox(&mut sh.surface, tr("Part of the road", "Часть дороги")).on_hover_text(tr("A surface as a junction's plate ([surface]): buses roll on it, and it is drawn over the road it lies on instead of flickering with it. Off for a shape that stands up (a wall, a sign)", "Поверхность, как плита перекрёстка ([surface]): автобусы едут по ней, и она рисуется поверх дороги, а не мерцает с ней. Выключите для стоящей формы (стена, знак)"));
        ui.checkbox(&mut sh.two_sided, tr("Two-sided", "Двусторонняя")).on_hover_text(tr("Seen from below as well (OMSI draws only the front of a face)", "Видна и снизу (OMSI рисует только лицевую сторону грани)"));
    });
}

fn fit_ui(ui: &mut egui::Ui, sh: &mut CustomShape, s: &mut Session) {
    heading(ui, Icon::Ground, tr("Fit To Mesh", "Прилегание к мешу"));
    ui.toggle_value(&mut sh.fit.on, icons::labelled(Icon::Snap, tr("Fit To Mesh", "Прилегание к мешу"))).on_hover_text(tr(
        "While on, the shape lies on what is under it: roads and splines (their height, gradient and banking), objects, else the ground. It is laid again as you drag it or its nodes",
        "Пока включено, форма лежит на том, что под ней: дорогах и сплайнах (их высоте, уклоне и вираже), объектах, иначе на земле. Она укладывается заново, когда вы тащите её или её узлы",
    ));
    ui.add_enabled_ui(sh.fit.on, |ui| {
        egui::Grid::new("shape fit").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
            ui.label(dim(tr("Above it (m)", "Над ней (м)")));
            ui.add(egui::DragValue::new(&mut sh.fit.offset).range(-1.0..=5.0).speed(0.005)).on_hover_text(tr("How far above the surface it lies, so the two do not flicker through each other", "Насколько выше поверхности она лежит, чтобы они не мерцали друг сквозь друга"));
            ui.end_row();
            ui.label(dim(tr("Detail (m)", "Детализация (м)")));
            ui.add(egui::DragValue::new(&mut sh.fit.step).range(0.1..=50.0).speed(0.05)).on_hover_text(tr("How finely it is cut to follow a curved or banked surface between its nodes: smaller is closer but more triangles", "Насколько мелко она режется, чтобы следовать изогнутой или наклонной поверхности между узлами: меньше — точнее, но больше треугольников"));
            ui.end_row();
        });
        if ui.button(icons::labelled(Icon::Ground, tr("Lay it now", "Уложить сейчас"))).on_hover_text(tr("Lay the shape on what is under it again (after the road under it has changed)", "Заново уложить форму на то, что под ней (после изменения дороги)")).clicked() {
            s.cover_stale = true;
            s.changed();
        }
    });
}

/// The node mode's panel (the left one): how the mouse works, the strips, the selected nodes.
pub fn edit_panel(ui: &mut egui::Ui, ed: &mut Editor, actions: &mut Vec<Action>) {
    let Some(s) = ed.shape.as_mut() else { return };
    ui.label(dim(tr(
        "Click a node to pick it and drag it; Shift+click adds, a double click or a click on a line picks the whole strip, a drag on the ground a box. Ctrl+click on a line puts a node in there, elsewhere after the end of the picked strip. Delete removes, Tab or Esc: done",
        "Клик по узлу выбирает его, перетаскивание двигает; Shift+клик добавляет, двойной клик или клик по линии выбирает всю полосу, перетаскивание по земле — рамкой. Ctrl+клик по линии вставляет туда узел, в другом месте — после конца выбранной полосы. Delete удаляет, Tab или Esc — готово",
    )));
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Check, tr("Done (Tab)", "Готово (Tab)"))).on_hover_text(tr("Leave the node mode", "Выйти из режима узлов")).clicked() {
            actions.push(Action::Shape(ShapeAction::ToggleEdit));
        }
        if ui.add_enabled(s.can_undo(), egui::Button::new(Icon::Undo.text(15.0))).on_hover_text(tr("Undo (Ctrl+Z)", "Отменить (Ctrl+Z)")).clicked() {
            s.undo();
        }
        if ui.add_enabled(s.can_redo(), egui::Button::new(Icon::Redo.text(15.0))).on_hover_text(tr("Redo (Ctrl+Y)", "Вернуть (Ctrl+Y)")).clicked() {
            s.redo();
        }
    });
    heading(ui, Icon::Line, tr("Nodes", "Узлы"));
    let has_sel = !s.sel.is_empty();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(has_sel, egui::Button::new(icons::labelled(Icon::Add, tr("Insert after", "Вставить после")))).on_hover_text(tr("A node after each picked one, halfway to the next (I)", "Узел после каждого выбранного, на полпути к следующему (I)")).clicked() {
            s.insert_after_selected();
        }
        if ui.add_enabled(has_sel, egui::Button::new(icons::labelled(Icon::Delete, tr("Delete", "Удалить")))).on_hover_text(tr("Take the picked nodes away; a strip left with none goes too (Delete)", "Удалить выбранные узлы; полоса без узлов тоже удаляется (Delete)")).clicked() {
            s.delete_selected();
        }
        if ui.button(icons::labelled(Icon::SelectAll, tr("All", "Все"))).on_hover_text(tr("Pick every node, or none if all are picked (A)", "Выбрать все узлы или ни одного, если выбраны все (A)")).clicked() {
            select_all(s);
        }
    });
    position_ui(ui, s);
    heading(ui, Icon::Layers, tr("Strips", "Полосы"));
    let picked = s.sel_strip();
    let count = s.shape().strips.len();
    for i in 0..count {
        let n = s.shape().strips[i].nodes.len();
        ui.horizontal(|ui| {
            let on = picked == Some(i) && s.sel.iter().all(|id| id.0 == i) && s.sel.len() == n;
            if ui.selectable_label(on, format!("{} {} · {n} {}", tr("Strip", "Полоса"), i + 1, tr("nodes", "узлов"))).on_hover_text(tr("Pick this strip's nodes", "Выбрать узлы этой полосы")).clicked() {
                s.select_strip(i);
            }
            if ui.add_enabled(i > 0, egui::Button::new(Icon::Up.text(14.0)).small()).on_hover_text(tr("Move the strip one place towards the first (the mesh runs from strip to strip in this order)", "Переместить полосу на одно место к первой (меш идёт от полосы к полосе в этом порядке)")).clicked() {
                s.apply(|sh, sel| {
                    let j = sh.move_strip(i, true);
                    renumber(sel, i, j);
                });
            }
            if ui.add_enabled(i + 1 < count, egui::Button::new(Icon::Down.text(14.0)).small()).on_hover_text(tr("Move the strip one place towards the last", "Переместить полосу на одно место к последней")).clicked() {
                s.apply(|sh, sel| {
                    let j = sh.move_strip(i, false);
                    renumber(sel, i, j);
                });
            }
            if icons::small(ui, Icon::Reverse, tr("Turn the strip round: its nodes the other way", "Развернуть полосу: узлы в обратном порядке")).clicked() {
                s.apply(|sh, sel| {
                    sh.reverse_strip(i);
                    let n = sh.strips[i].nodes.len();
                    *sel = sel.iter().map(|id| if id.0 == i { (i, n - 1 - id.1) } else { *id }).collect();
                });
            }
            if icons::small(ui, Icon::Delete, tr("Delete the strip", "Удалить полосу")).clicked() {
                s.apply(|sh, sel| {
                    sh.strips.remove(i);
                    sel.clear();
                });
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Add, tr("Add strip", "Добавить полосу"))).on_hover_text(tr("A strip after the picked one: halfway to the next, or as far beyond the last as the one before (N)", "Полоса после выбранной: на полпути к следующей или за последней на том же расстоянии (N)")).clicked() {
            add_strip(s);
        }
    });
}

/// Every node picked, or none if all are.
pub fn select_all(s: &mut Session) {
    let all: std::collections::BTreeSet<_> = s.shape().nodes().map(|(id, _)| id).collect();
    s.sel = if s.sel == all { Default::default() } else { all };
}

/// A strip after the picked one (or the last); it is picked.
pub fn add_strip(s: &mut Session) {
    let after = s.sel_strip().unwrap_or(s.shape().strips.len().saturating_sub(1));
    s.apply(|sh, sel| {
        let i = sh.add_strip_after(after);
        sel.clear();
        sel.extend((0..sh.strips[i].nodes.len()).map(|k| (i, k)));
    });
}

/// The picked nodes of strips `i` and `j` after the two changed places.
fn renumber(sel: &mut std::collections::BTreeSet<crate::shape::NodeId>, i: usize, j: usize) {
    *sel = sel.iter().map(|id| if id.0 == i { (j, id.1) } else if id.0 == j { (i, id.1) } else { *id }).collect();
}

/// Where the picked nodes are (the world's metres): typed numbers move them all.
fn position_ui(ui: &mut egui::Ui, s: &mut Session) {
    let Some(c) = s.sel_world() else {
        ui.label(dim(tr("No node picked", "Узлы не выбраны")));
        return;
    };
    let one = s.sel.len() == 1;
    ui.label(dim(if one { tr("Node (world, m)", "Узел (мир, м)") } else { tr("Middle of the picked nodes (world, m)", "Середина выбранных узлов (мир, м)") }));
    let mut p = c;
    let fit = s.shape().fit.on;
    ui.horizontal(|ui| {
        for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
            ui.label(dim(axis));
            let hint = if k == 2 && fit { tr("Height; with Fit To Mesh on it is laid on the surface again", "Высота; при включённом прилегании она снова укладывается на поверхность") } else { tr("Type a place to move the picked nodes there", "Введите координату, чтобы переместить туда выбранные узлы") };
            ui.add(egui::DragValue::new(&mut p[k]).speed(0.02).max_decimals(3)).on_hover_text(hint);
        }
    });
    let d = p - c;
    if d.length_squared() > 1e-12 {
        let inv = s.place.inverse();
        let local = (inv.transform_point3(c + d) - inv.transform_point3(c)).as_vec3();
        let before = s.shape().clone();
        let mut after = before.clone();
        for id in &s.sel {
            if let Some(q) = after.node_mut(*id) {
                *q += local;
            }
        }
        panel_changed(s, before, after, ui);
    }
}
