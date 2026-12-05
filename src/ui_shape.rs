//! The panels of a custom shape (`shape`): its texture and how it lies on the shape, Fit To
//! Mesh, and in the vertex mode its outline, holes and vertices.

use egui::RichText;

use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::shape::{CustomShape, Vid};
use crate::shape_edit::Session;
use crate::theme::pal;
use crate::ui::Action;

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeAction {
    /// A new shape: its outline clicked out on the map.
    New,
    /// A hole clicked out in the selected shape.
    Hole,
    /// Into the vertex mode of the selected shape, or out of it (Tab).
    ToggleEdit,
    /// A picture or a texture chosen from a file laid on it.
    PickTexture,
    /// Its triangles drawn where they lie on the texture (PNG or SVG), to paint a texture over.
    ExportLayout,
    /// The UV test grid as a picture.
    ExportGrid,
    /// Its vertices let go: an object whose mesh is edited as any other's.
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
            "Click its vertices on the ground or the road, as a lake's shore; the first one again or Enter closes it. Its vertices are then moved, added and taken away, and its texture turned, scaled, moved and mirrored. With Fit To Mesh it lies on the roads and ground under it as you drag it, curves and banking included",
            "Кликайте по её вершинам на земле или дороге, как по берегу озера; снова первая или Enter замыкает контур. Потом вершины можно двигать, добавлять и удалять, а текстуру поворачивать, масштабировать, сдвигать и отражать. С «Прилеганием к мешу» она ложится на дороги и землю под собой при перетаскивании, с изгибами и виражами"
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
            (tr("Done with the vertices (Tab)", "Закончить с вершинами (Tab)"), tr("Back to moving the whole shape", "Вернуться к перемещению всей формы"))
        } else {
            (tr("Edit the vertices (Tab)", "Редактировать вершины (Tab)"), tr("Move, add and delete the shape's vertices in the view, cut holes in it", "Двигать, добавлять и удалять вершины формы в окне, вырезать в ней дыры"))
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
    ui.label(dim(&format!("{} {} · {} {} · {} {}", shape.vertex_count(), tr("vertices", "вершин"), shape.rings.len().saturating_sub(1), tr("holes", "дыр"), tris, tr("triangles", "треугольников"))));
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
    export_ui(ui, s, actions);
    fit_ui(ui, &mut sh, s);
    panel_changed(s, before, sh, ui);
    ui.add_space(8.0);
    if ui
        .button(icons::labelled(Icon::Model3d, tr("Turn into a plain mesh", "Превратить в обычный меш")))
        .on_hover_text(tr("Let go of the shape's vertices: the object keeps its mesh as it is now and is edited as any other (Tab, modifiers, UV). The shape cannot be edited as a shape after that", "Отпустить вершины формы: объект сохранит меш как сейчас и будет редактироваться как любой другой (Tab, модификаторы, UV). Как форму его потом не отредактировать"))
        .clicked()
    {
        actions.push(Action::Shape(ShapeAction::MakePlain));
    }
}

fn texture_ui(ui: &mut egui::Ui, sh: &mut CustomShape, actions: &mut Vec<Action>) {
    heading(ui, Icon::Texture, tr("Texture", "Текстура"));
    ui.horizontal_wrapped(|ui| {
        let name = sh.texture.clone().unwrap_or_else(|| tr("UV grid", "UV-сетка").to_string());
        ui.label(RichText::new(name).color(pal().text));
        if ui.button(icons::labelled(Icon::Image, tr("Choose…", "Выбрать…"))).on_hover_text(tr("Choose a picture or a texture to lay on the shape (it is copied beside the object)", "Выберите картинку или текстуру для формы (она копируется к объекту)")).clicked() {
            actions.push(Action::Shape(ShapeAction::PickTexture));
        }
        if sh.texture.is_some() && icons::small(ui, Icon::Close, tr("No texture: the UV grid, whose named cells show how a texture would lie", "Без текстуры: UV-сетка, по подписанным клеткам видно, как ляжет текстура")).clicked() {
            sh.texture = None;
            sh.alpha = 0;
        }
    });
    if sh.texture.is_none() {
        ui.horizontal(|ui| {
            ui.label(dim(tr("Grid size", "Размер сетки")));
            size_combo(ui, "shape grid size", &mut sh.grid, tr("The UV grid's picture, pixels a side: cells A1 to H8, A1 to P16 from 2048", "Картинка UV-сетки, пикселей по стороне: клетки от A1 до H8, с 2048 от A1 до P16"));
        });
    }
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
            let raw = sh.raw_uvs();
            sh.uv.fit(&raw);
        }
        if ui.button(icons::labelled(Icon::Restart, tr("Reset", "Сбросить"))).on_hover_text(tr("The texture back to 2 m a repeat, unturned and unmirrored", "Текстура снова 2 м на повтор, без поворота и отражения")).clicked() {
            sh.uv = crate::shape::UvMap::default();
        }
        ui.checkbox(&mut sh.surface, tr("Part of the road", "Часть дороги")).on_hover_text(tr("A surface as a junction's plate ([surface]): buses roll on it, and it is drawn over the road it lies on instead of flickering with it. Off for a shape that stands up (a wall, a sign)", "Поверхность, как плита перекрёстка ([surface]): автобусы едут по ней, и она рисуется поверх дороги, а не мерцает с ней. Выключите для стоящей формы (стена, знак)"));
        ui.checkbox(&mut sh.two_sided, tr("Two-sided", "Двусторонняя")).on_hover_text(tr("Seen from below as well (OMSI draws only the front of a face)", "Видна и снизу (OMSI рисует только лицевую сторону грани)"));
    });
}

/// A power-of-two size picked from `uv_grid::SIZES`.
fn size_combo(ui: &mut egui::Ui, id: &str, v: &mut u32, hint: &str) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(format!("{} px", crate::uv_grid::size_of(*v)))
        .show_ui(ui, |ui| {
            for s in crate::uv_grid::SIZES {
                ui.selectable_value(v, s, format!("{s} px"));
            }
        })
        .response
        .on_hover_text(hint);
}

/// Blender's Export UV Layout: the shape's triangles drawn where they lie on the texture, to
/// paint a texture over; and the grid itself.
fn export_ui(ui: &mut egui::Ui, s: &mut Session, actions: &mut Vec<Action>) {
    heading(ui, Icon::UploadFile, tr("UV layout", "Развёртка UV"));
    ui.horizontal_wrapped(|ui| {
        size_combo(ui, "shape layout size", &mut s.export_size, tr("The size of the pictures exported, pixels a side", "Размер экспортируемых картинок, пикселей по стороне"));
        ui.checkbox(&mut s.export_over, tr("Over the grid", "Поверх сетки")).on_hover_text(tr("The layout drawn over the UV grid, else on a clear ground", "Развёртка поверх UV-сетки, иначе на прозрачном фоне"));
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(icons::labelled(Icon::UploadFile, tr("Export UV layout…", "Экспорт развёртки UV…")))
            .on_hover_text(tr("The shape's triangles drawn where they lie on the texture, as PNG or SVG: paint a texture over it in any image editor and choose it back with Choose… (Fit once first makes the shape cover the picture once)", "Треугольники формы там, где они лежат на текстуре, в PNG или SVG: нарисуйте по ним текстуру в любом редакторе и назначьте её обратно кнопкой «Выбрать…» (сначала «Уложить один раз», чтобы форма покрыла картинку один раз)"))
            .clicked()
        {
            actions.push(Action::Shape(ShapeAction::ExportLayout));
        }
        if ui.button(icons::labelled(Icon::Image, tr("Export UV grid…", "Экспорт UV-сетки…"))).on_hover_text(tr("The UV grid itself as a PNG picture", "Сама UV-сетка картинкой PNG")).clicked() {
            actions.push(Action::Shape(ShapeAction::ExportGrid));
        }
    });
}

fn fit_ui(ui: &mut egui::Ui, sh: &mut CustomShape, s: &mut Session) {
    heading(ui, Icon::Ground, tr("Fit To Mesh", "Прилегание к мешу"));
    ui.toggle_value(&mut sh.fit.on, icons::labelled(Icon::Snap, tr("Fit To Mesh", "Прилегание к мешу"))).on_hover_text(tr(
        "While on, the shape lies on what is under it: roads and splines (their height, gradient and banking), objects, else the ground. It is laid again as you drag it or its vertices",
        "Пока включено, форма лежит на том, что под ней: дорогах и сплайнах (их высоте, уклоне и вираже), объектах, иначе на земле. Она укладывается заново, когда вы тащите её или её вершины"
    ));
    ui.add_enabled_ui(sh.fit.on, |ui| {
        egui::Grid::new("shape fit").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
            ui.label(dim(tr("Above it (m)", "Над ней (м)")));
            ui.add(egui::DragValue::new(&mut sh.fit.offset).range(-1.0..=5.0).speed(0.005)).on_hover_text(tr("How far above the surface it lies, so the two do not flicker through each other", "Насколько выше поверхности она лежит, чтобы они не мерцали друг сквозь друга"));
            ui.end_row();
            ui.label(dim(tr("Detail (m)", "Детализация (м)")));
            ui.add(egui::DragValue::new(&mut sh.fit.step).range(0.1..=50.0).speed(0.05)).on_hover_text(tr("How finely it is cut to follow a curved or banked surface between its vertices: smaller is closer but more triangles", "Насколько мелко она режется, чтобы следовать изогнутой или наклонной поверхности между вершинами: меньше — точнее, но больше треугольников"));
            ui.end_row();
        });
        if ui.button(icons::labelled(Icon::Ground, tr("Lay it now", "Уложить сейчас"))).on_hover_text(tr("Lay the shape on what is under it again (after the road under it has changed)", "Заново уложить форму на то, что под ней (после изменения дороги)")).clicked() {
            s.cover_stale = true;
            s.changed();
        }
    });
}

/// The vertex mode's panel (the left one): how the mouse works, the selected vertices, the
/// holes.
pub fn edit_panel(ui: &mut egui::Ui, ed: &mut Editor, actions: &mut Vec<Action>) {
    let Some(s) = ed.shape.as_mut() else { return };
    ui.label(dim(tr(
        "Click a vertex to pick it and drag it; Shift+click adds, a double click picks its whole outline or hole, a click on an edge both its ends, a drag on the ground a box. Ctrl+click on an edge puts a vertex in there, inside the shape a vertex for a relief, outside it a vertex of the outline. Delete removes, Tab or Esc: done",
        "Клик по вершине выбирает её, перетаскивание двигает; Shift+клик добавляет, двойной клик выбирает весь контур или дыру, клик по ребру — оба его конца, перетаскивание по земле — рамкой. Ctrl+клик по ребру вставляет туда вершину, внутри формы — вершину рельефа, снаружи — вершину контура. Delete удаляет, Tab или Esc — готово"
    )));
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Check, tr("Done (Tab)", "Готово (Tab)"))).on_hover_text(tr("Leave the vertex mode", "Выйти из режима вершин")).clicked() {
            actions.push(Action::Shape(ShapeAction::ToggleEdit));
        }
        if ui.add_enabled(s.can_undo(), egui::Button::new(Icon::Undo.text(15.0))).on_hover_text(tr("Undo (Ctrl+Z)", "Отменить (Ctrl+Z)")).clicked() {
            s.undo();
        }
        if ui.add_enabled(s.can_redo(), egui::Button::new(Icon::Redo.text(15.0))).on_hover_text(tr("Redo (Ctrl+Y)", "Вернуть (Ctrl+Y)")).clicked() {
            s.redo();
        }
    });
    heading(ui, Icon::Polygon, tr("Vertices", "Вершины"));
    let has_sel = !s.sel.is_empty();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(has_sel, egui::Button::new(icons::labelled(Icon::Add, tr("Insert after", "Вставить после")))).on_hover_text(tr("A vertex after each picked one of the outline or a hole, halfway to the next (I)", "Вершина после каждой выбранной вершины контура или дыры, на полпути к следующей (I)")).clicked() {
            s.insert_after_selected();
        }
        if ui.add_enabled(has_sel, egui::Button::new(icons::labelled(Icon::Delete, tr("Delete", "Удалить")))).on_hover_text(tr("Take the picked vertices away; the outline keeps three, a hole left with fewer goes (Delete)", "Удалить выбранные вершины; у контура остаётся три, дыра, где их меньше, удаляется (Delete)")).clicked() {
            s.delete_selected();
        }
        if ui.button(icons::labelled(Icon::SelectAll, tr("All", "Все"))).on_hover_text(tr("Pick every vertex, or none if all are picked (A)", "Выбрать все вершины или ни одной, если выбраны все (A)")).clicked() {
            select_all(s);
        }
    });
    position_ui(ui, s);
    heading(ui, Icon::Layers, tr("Outline and holes", "Контур и дыры"));
    let rings = s.shape().rings.len();
    for r in 0..rings {
        let n = s.shape().rings[r].len();
        ui.horizontal(|ui| {
            let on = !s.sel.is_empty() && s.sel.len() == n && s.sel.iter().all(|v| matches!(v, Vid::Ring(q, _) if *q == r));
            let label = if r == 0 { format!("{} · {n} {}", tr("Outline", "Контур"), tr("vertices", "вершин")) } else { format!("{} {r} · {n} {}", tr("Hole", "Дыра"), tr("vertices", "вершин")) };
            if ui.selectable_label(on, label).on_hover_text(tr("Pick its vertices", "Выбрать его вершины")).clicked() {
                s.select_ring(r);
            }
            if r > 0 && icons::small(ui, Icon::Delete, tr("Fill the hole again", "Заполнить дыру снова")).clicked() {
                s.remove_hole(r);
            }
        });
    }
    let inner = s.shape().inner.len();
    if inner > 0 && ui.selectable_label(false, format!("{} · {inner}", tr("Relief vertices inside", "Вершины рельефа внутри"))).on_hover_text(tr("Pick the vertices inside the shape", "Выбрать вершины внутри формы")).clicked() {
        s.select_inner();
    }
    if ui.button(icons::labelled(Icon::Add, tr("Cut a hole…", "Вырезать дыру…"))).on_hover_text(tr("Click the hole's vertices inside the shape; the first one again or Enter closes it", "Кликайте по вершинам дыры внутри формы; снова первая или Enter замыкает её")).clicked() {
        actions.push(Action::Shape(ShapeAction::Hole));
    }
}

/// Every vertex picked, or none if all are.
pub fn select_all(s: &mut Session) {
    let all: std::collections::BTreeSet<_> = s.shape().vertices().map(|(id, _)| id).collect();
    s.sel = if s.sel == all { Default::default() } else { all };
}

/// Where the picked vertices are (the world's metres): typed numbers move them all.
fn position_ui(ui: &mut egui::Ui, s: &mut Session) {
    let Some(c) = s.sel_world() else {
        ui.label(dim(tr("No vertex picked", "Вершины не выбраны")));
        return;
    };
    let one = s.sel.len() == 1;
    ui.label(dim(if one { tr("Vertex (world, m)", "Вершина (мир, м)") } else { tr("Middle of the picked vertices (world, m)", "Середина выбранных вершин (мир, м)") }));
    let mut p = c;
    let fit = s.shape().fit.on;
    ui.horizontal(|ui| {
        for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
            ui.label(dim(axis));
            let hint = if k == 2 && fit { tr("Height; with Fit To Mesh on it is laid on the surface again", "Высота; при включённом прилегании она снова укладывается на поверхность") } else { tr("Type a place to move the picked vertices there", "Введите координату, чтобы переместить туда выбранные вершины") };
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
            if let Some(q) = after.vertex_mut(*id) {
                *q += local;
            }
        }
        panel_changed(s, before, after, ui);
    }
}
