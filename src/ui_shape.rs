//! The panels of a custom shape (`shape`), laid out as OMSI editors' "Custom Shapes": how it
//! is made, how finely it is cut and its export; what a click picks; how its faces' textures
//! lie; its textures' properties and seasons; Fit To Mesh; and its textures along the bottom of
//! the view, as the spline editor's.

use egui::RichText;

use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::shape::{CustomShape, Look, UvMap, Vid};
use crate::shape_edit::{Pick, Session};
use crate::theme::pal;
use crate::ui::Action;

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeAction {
    /// A new shape: its outline clicked out on the map.
    New,
    /// A new shape between the picked roads, kerbs or edges.
    FromEdges,
    /// A hole clicked out in the selected shape.
    Hole,
    /// Into the vertex mode of the selected shape, or out of it (Tab).
    ToggleEdit,
    /// A picture added to the textures (given to the picked faces), or made the main one.
    AddTexture,
    MainTexture,
    /// A picture for a season of the texture shown (`Winter`, `WinterSnow`, `WinterSnowfall`).
    Season(&'static str),
    /// The shape's mesh as an `.o3d`.
    ExportO3d,
    /// Its triangles drawn where they lie on the texture (PNG or SVG), to paint a texture over.
    ExportLayout,
    /// The UV test grid as a picture.
    ExportGrid,
    /// The texture mapping shown kept under this name.
    SavePreset(String),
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

/// The surfaces OMSI's `[surface]` knows, by number (as a texture's `.cfg` names them).
fn surfaces() -> [&'static str; 8] {
    [
        tr("Asphalt", "Асфальт"),
        tr("Concrete", "Бетон"),
        tr("Cobblestones", "Брусчатка"),
        tr("Dirt", "Грунт"),
        tr("Grass", "Трава"),
        tr("Gravel", "Гравий"),
        tr("Snow", "Снег"),
        tr("Deep snow", "Глубокий снег"),
    ]
}

fn make_buttons(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(icons::labelled(Icon::Line, tr("Create shape from edges", "Форма по краям")))
            .on_hover_text(tr("A shape between the picked roads and splines: one road, its whole width along it; two lines (kerbs, road edges), the space between them; splines joining round an outline, what they close", "Форма между выделенными дорогами и сплайнами: одна дорога — вся её ширина вдоль неё; две линии (бордюры, края дороги) — пространство между ними; сплайны, смыкающиеся в контур, — то, что они замыкают"))
            .clicked()
        {
            actions.push(Action::Shape(ShapeAction::FromEdges));
        }
        if ui
            .button(icons::labelled(Icon::Polygon, tr("Draw shape", "Нарисовать форму")))
            .on_hover_text(tr(
                "Click its vertices on the ground or the road, as a lake's shore; the first one again or Enter closes it. Its vertices are then moved, added and taken away, and its texture turned, scaled, moved and mirrored. With Fit To Mesh it lies on the roads and ground under it as you drag it, curves and banking included",
                "Кликайте по её вершинам на земле или дороге, как по берегу озера; снова первая или Enter замыкает контур. Потом вершины можно двигать, добавлять и удалять, а текстуру поворачивать, масштабировать, сдвигать и отражать. С «Прилеганием к мешу» она ложится на дороги и землю под собой при перетаскивании, с изгибами и виражами"
            ))
            .clicked()
        {
            actions.push(Action::Shape(ShapeAction::New));
        }
    });
}

/// The Objects tool's buttons for a new shape.
pub fn makers(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    ui.add_space(6.0);
    ui.label(dim(tr("Custom shape", "Произвольная форма")));
    make_buttons(ui, actions);
}

/// The selected shape's panel (in place of an object's mesh panel), and its textures along
/// the bottom of the view.
pub fn object_panel(ui: &mut egui::Ui, ed: &mut Editor, pics: &mut crate::ui_tex::TexCache, actions: &mut Vec<Action>) {
    let Some(s) = ed.shape.as_mut() else { return };
    heading(ui, Icon::Shapes, tr("Custom shape", "Произвольная форма"));
    make_buttons(ui, actions);
    let before = s.shape().clone();
    let mut sh = before.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label(dim(tr("Mesh resolution (m)", "Разрешение меша (м)")));
        ui.add(egui::DragValue::new(&mut sh.fit.step).range(0.1..=50.0).speed(0.05)).on_hover_text(tr("How finely it is cut to follow a curved or banked surface between its vertices: smaller is closer but more triangles", "Насколько мелко она режется, чтобы следовать изогнутой или наклонной поверхности между вершинами: меньше — точнее, но больше треугольников"));
        if ui.button(icons::labelled(Icon::UploadFile, tr("Export to o3d", "Экспорт в o3d"))).on_hover_text(tr("The shape's mesh as an .o3d, OMSI's own model format, its textures beside it", "Меш формы в .o3d, собственном формате моделей OMSI, текстуры рядом")).clicked() {
            actions.push(Action::Shape(ShapeAction::ExportO3d));
        }
    });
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
    let tris = s.src.model.parts.first().map(|p| p.mesh.faces.len()).unwrap_or(0);
    ui.label(dim(&format!("{} {} · {} {} · {} {}", before.vertex_count(), tr("vertices", "вершин"), before.rings.len().saturating_sub(1), tr("holes", "дыр"), tris, tr("triangles", "треугольников"))));
    ui.horizontal(|ui| {
        ui.label(dim(tr("Name", "Имя")));
        let mut n = s.src.name.clone();
        if ui.add(egui::TextEdit::singleline(&mut n).desired_width(f32::INFINITY)).on_hover_text(tr("The name the object has in the catalogue", "Имя объекта в каталоге")).changed() {
            s.src.name = n;
            s.dirty = true;
        }
    });
    pick_ui(ui, s, actions);
    uv_ui(ui, s, &mut sh, actions);
    props_ui(ui, s, &mut sh, actions);
    look_ui(ui, &mut sh);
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
    strip(ui.ctx(), s, pics, actions);
}

/// "Shape selection": what a click on the shape picks (into the vertex mode).
fn pick_ui(ui: &mut egui::Ui, s: &mut Session, actions: &mut Vec<Action>) {
    heading(ui, Icon::Select, tr("Shape selection", "Выбор в форме"));
    let modes = [
        (Pick::Vertices, Icon::Polygon, tr("Vertices", "Вершины"), tr("A click picks a vertex", "Клик выбирает вершину")),
        (Pick::Edges, Icon::Line, tr("Edges", "Рёбра"), tr("A click picks an edge (both its ends)", "Клик выбирает ребро (оба его конца)")),
        (Pick::Faces, Icon::Shapes, tr("Faces", "Грани"), tr("A click picks a face: its own texture and mapping are given to it with Assign or a texture of the strip", "Клик выбирает грань: её собственную текстуру и укладку ей дают «Назначить» или текстура из полосы")),
        (Pick::Whole, Icon::SelectAll, tr("Whole mesh", "Весь меш"), tr("A click picks every vertex: the whole mesh moves together", "Клик выбирает все вершины: весь меш двигается вместе")),
    ];
    ui.horizontal_wrapped(|ui| {
        for (pick, icon, label, hint) in modes {
            if ui.selectable_label(s.editing && s.pick == pick, icons::labelled(icon, label)).on_hover_text(hint).clicked() {
                if !s.editing {
                    actions.push(Action::Shape(ShapeAction::ToggleEdit));
                }
                s.set_pick(pick);
            }
        }
    });
}

/// "Faces UV mapping": how the texture lies on the picked faces (on the whole shape with none
/// picked), the arrows moving it, the scales, the turn, the presets.
fn uv_ui(ui: &mut egui::Ui, s: &mut Session, sh: &mut CustomShape, actions: &mut Vec<Action>) {
    heading(ui, Icon::Texture, tr("Faces UV mapping", "Укладка UV на гранях"));
    let faces = s.picked_faces();
    ui.label(dim(&if faces.is_empty() { tr("The whole shape (pick faces for their own)", "Вся форма (выберите грани для их собственной)").to_string() } else { format!("{} {}", faces.len(), tr("faces picked", "граней выбрано")) }));
    let mut uv = if faces.is_empty() { sh.uv.clone() } else { faces.first().and_then(|f| sh.style_of(*f)).map_or_else(|| sh.uv.clone(), |st| st.uv.clone()) };
    let was = uv.clone();
    ui.horizontal_wrapped(|ui| {
        let strip_tex = s.strip_pick.filter(|i| *i < sh.textures.len());
        if ui
            .add_enabled(!faces.is_empty(), egui::Button::new(icons::labelled(Icon::Check, tr("Assign", "Назначить"))))
            .on_hover_text(tr("Give the picked faces this mapping and the texture picked in the strip below (or the main one)", "Дать выбранным граням эту укладку и текстуру, выбранную в полосе внизу (или основную)"))
            .clicked()
        {
            sh.set_face_uv(&faces, &uv);
            sh.set_face_tex(&faces, strip_tex);
        }
        if ui.add_enabled(!faces.is_empty(), egui::Button::new(Icon::Restart.text(15.0))).on_hover_text(tr("The picked faces back to the shape's own texture and mapping", "Выбранные грани обратно к текстуре и укладке всей формы")).clicked() {
            sh.clear_faces(&faces);
        }
        let step = 0.125;
        for (icon, d, hint) in [
            (Icon::Left, [-step, 0.0], tr("Move the texture left by an eighth", "Сдвинуть текстуру влево на восьмую")),
            (Icon::Right, [step, 0.0], tr("Move the texture right by an eighth", "Сдвинуть текстуру вправо на восьмую")),
            (Icon::Up, [0.0, -step], tr("Move the texture up by an eighth", "Сдвинуть текстуру вверх на восьмую")),
            (Icon::Down, [0.0, step], tr("Move the texture down by an eighth", "Сдвинуть текстуру вниз на восьмую")),
        ] {
            if icons::small(ui, icon, hint).clicked() {
                uv.offset = [uv.offset[0] - d[0], uv.offset[1] - d[1]];
            }
        }
    });
    egui::Grid::new("shape uv").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label(dim(tr("Scale U, V (m)", "Масштаб U, V (м)")));
        ui.horizontal(|ui| {
            let (mut u, mut v) = (uv.scale[0], uv.scale[1]);
            if ui.add(egui::DragValue::new(&mut u).range(0.01..=1000.0).speed(0.02)).on_hover_text(tr("Metres one repeat of the texture covers along U", "Сколько метров занимает один повтор текстуры по U")).changed() {
                uv.set_scale_u(u);
            }
            let lock = if uv.lock { Icon::Lock } else { Icon::Unlock };
            if ui.selectable_label(uv.lock, lock.text(15.0)).on_hover_text(tr("Scale U and V together, keeping their ratio", "Масштабировать U и V вместе, сохраняя соотношение")).clicked() {
                uv.lock = !uv.lock;
            }
            if ui.add(egui::DragValue::new(&mut v).range(0.01..=1000.0).speed(0.02)).on_hover_text(tr("Metres one repeat of the texture covers along V", "Сколько метров занимает один повтор текстуры по V")).changed() {
                uv.set_scale_v(v);
            }
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            let mut u = uv.scale[0];
            if ui.add(egui::Slider::new(&mut u, 0.1..=20.0).logarithmic(true).show_value(false)).on_hover_text(tr("Metres one repeat of the texture covers along U", "Сколько метров занимает один повтор текстуры по U")).changed() {
                uv.set_scale_u(u);
            }
            let mut v = uv.scale[1];
            if ui.add(egui::Slider::new(&mut v, 0.1..=20.0).logarithmic(true).show_value(false)).on_hover_text(tr("Metres one repeat of the texture covers along V", "Сколько метров занимает один повтор текстуры по V")).changed() {
                uv.set_scale_v(v);
            }
        });
        ui.end_row();
        ui.label(dim(tr("Offset U, V", "Сдвиг U, V")));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut uv.offset[0]).speed(0.01)).on_hover_text(tr("Moves the texture along U (1 is one repeat)", "Сдвигает текстуру по U (1 — один повтор)"));
            ui.add(egui::DragValue::new(&mut uv.offset[1]).speed(0.01)).on_hover_text(tr("Moves the texture along V (1 is one repeat)", "Сдвигает текстуру по V (1 — один повтор)"));
        });
        ui.end_row();
        ui.label(dim(tr("Rotate", "Поворот")));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut uv.rotate).speed(0.5).suffix("°")).on_hover_text(tr("Turns the texture on the shape", "Поворачивает текстуру на форме"));
            ui.add(egui::Slider::new(&mut uv.rotate, -180.0..=180.0).show_value(false)).on_hover_text(tr("Turns the texture on the shape", "Поворачивает текстуру на форме"));
            if icons::small(ui, Icon::RotateLeft, tr("Turn the texture 90° to the left", "Повернуть текстуру на 90° влево")).clicked() {
                uv.rotate = (uv.rotate + 90.0 + 180.0).rem_euclid(360.0) - 180.0;
            }
            if icons::small(ui, Icon::Rotate, tr("Turn the texture 90° to the right", "Повернуть текстуру на 90° вправо")).clicked() {
                uv.rotate = (uv.rotate - 90.0 + 180.0).rem_euclid(360.0) - 180.0;
            }
        });
        ui.end_row();
        ui.label(dim(tr("Mirror", "Отразить")));
        ui.horizontal(|ui| {
            ui.toggle_value(&mut uv.mirror[0], icons::labelled(Icon::Flip, "U")).on_hover_text(tr("Mirror the texture along U", "Отразить текстуру по U"));
            ui.toggle_value(&mut uv.mirror[1], icons::labelled(Icon::SwapVert, "V")).on_hover_text(tr("Mirror the texture along V", "Отразить текстуру по V"));
        });
        ui.end_row();
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Fit, tr("Fit once", "Уложить один раз"))).on_hover_text(tr("Scale and move the texture so that it covers the shape exactly once (its turn and mirroring kept)", "Масштабировать и сдвинуть текстуру так, чтобы она покрыла форму ровно один раз (поворот и отражение сохраняются)")).clicked() {
            let raw: Vec<glam::Vec2> = if faces.is_empty() {
                sh.raw_uvs()
            } else {
                faces.iter().flatten().filter_map(|v| sh.vertex(*v)).map(CustomShape::raw_uv).collect()
            };
            uv.fit(&raw);
        }
        if ui.button(icons::labelled(Icon::Restart, tr("Reset", "Сбросить"))).on_hover_text(tr("The texture back to 2 m a repeat, unturned and unmirrored", "Текстура снова 2 м на повтор, без поворота и отражения")).clicked() {
            uv = UvMap::default();
        }
    });
    // (the mapping presets: kept for every map)
    ui.horizontal_wrapped(|ui| {
        let names: Vec<String> = s.presets.iter().map(|p| p.0.clone()).collect();
        egui::ComboBox::from_id_salt("shape uv presets")
            .selected_text(if names.is_empty() { tr("No presets", "Нет пресетов").to_string() } else { tr("Load preset", "Загрузить пресет").to_string() })
            .show_ui(ui, |ui| {
                for (n, p) in &s.presets {
                    if ui.selectable_label(false, n).on_hover_text(tr("Use this texture mapping", "Взять эту укладку текстуры")).clicked() {
                        uv = p.clone();
                    }
                }
            })
            .response
            .on_hover_text(tr("Texture mapping presets kept under a name, for every map", "Пресеты укладки текстуры под своими именами, для всех карт"));
        ui.add(egui::TextEdit::singleline(&mut s.preset_name).hint_text(tr("Preset name", "Имя пресета")).desired_width(90.0)).on_hover_text(tr("The name to keep the mapping under", "Имя, под которым сохранить укладку"));
        let name = s.preset_name.trim().to_string();
        if ui.add_enabled(!name.is_empty(), egui::Button::new(icons::labelled(Icon::Save, tr("Save preset", "Сохранить пресет")))).on_hover_text(tr("Keep this texture mapping under that name (one of the same name is replaced)", "Сохранить эту укладку текстуры под этим именем (с тем же именем заменяется)")).clicked() {
            actions.push(Action::Shape(ShapeAction::SavePreset(name)));
        }
    });
    if uv != was {
        if faces.is_empty() {
            sh.uv = uv;
        } else {
            sh.set_face_uv(&faces, &uv);
        }
    }
}

/// "Texture properties" of the texture shown (the picked faces', else the main one): what OMSI
/// 2's `.cfg` beside it says, its transparency, and its pictures for the seasons and PBR.
fn props_ui(ui: &mut egui::Ui, s: &mut Session, sh: &mut CustomShape, actions: &mut Vec<Action>) {
    heading(ui, Icon::Tune, tr("Texture properties", "Свойства текстуры"));
    let target = s.tex_target().filter(|i| *i < sh.textures.len());
    match target {
        Some(i) => {
            let t = &mut sh.textures[i];
            ui.label(dim(&format!("{i}. {}", t.file)));
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut t.moisture, tr("Moisture", "Влажность")).on_hover_text(tr("It gets wet and shines in the rain ([moisture] in the texture's .cfg)", "Намокает и блестит в дождь ([moisture] в .cfg текстуры)"));
                ui.checkbox(&mut t.puddles, tr("Puddles", "Лужи")).on_hover_text(tr("Puddles stand on it in the rain ([puddles])", "В дождь на ней стоят лужи ([puddles])"));
                ui.checkbox(&mut t.terrain_mapping, tr("Terrain mapping", "Наложение как у земли")).on_hover_text(tr("The game lays the texture by the world's place, as the ground's, not by the shape's own mapping ([terrainmapping])", "Игра кладёт текстуру по месту в мире, как у земли, а не по укладке формы ([terrainmapping])"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(dim(tr("Alpha mode", "Режим альфы")));
                let modes = [tr("none", "нет"), tr("cut out", "вырез"), tr("blended", "смешивание")];
                egui::ComboBox::from_id_salt("shape tex alpha")
                    .selected_text(modes[(t.alpha as usize).min(2)])
                    .show_ui(ui, |ui| {
                        for (k, m) in modes.iter().enumerate() {
                            ui.selectable_value(&mut t.alpha, k as u8, *m);
                        }
                    })
                    .response
                    .on_hover_text(tr("How the picture's transparency is drawn ([matl_alpha]): not at all, cut out where it is clear, or blended", "Как рисуется прозрачность картинки ([matl_alpha]): никак, вырезом там, где прозрачно, или смешиванием"));
                ui.label(dim(tr("Surface mode", "Покрытие")));
                let names = surfaces();
                egui::ComboBox::from_id_salt("shape tex surface")
                    .selected_text(t.surface.and_then(|v| names.get(v as usize).copied()).unwrap_or(names[0]))
                    .show_ui(ui, |ui| {
                        for (k, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut t.surface, Some(k as i32), *n);
                        }
                    })
                    .response
                    .on_hover_text(tr("What it is made of for the wheels: their grip and sound ([surface] in the texture's .cfg)", "Из чего она для колёс: их сцепление и звук ([surface] в .cfg текстуры)"));
            });
        }
        None => {
            ui.label(dim(tr("No texture: the shape shows its look (below). Change main texture, or add one to the strip", "Нет текстуры: форма показывает свой вид (ниже). Смените основную текстуру или добавьте в полосу")));
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(icons::labelled(Icon::Image, tr("Change main texture", "Сменить основную текстуру"))).on_hover_text(tr("Choose a picture or a texture for the whole shape (it is copied beside the object and added to the strip)", "Выберите картинку или текстуру для всей формы (копируется к объекту и добавляется в полосу)")).clicked() {
            actions.push(Action::Shape(ShapeAction::MainTexture));
        }
        for (folder, label, hint) in [
            ("Winter", tr("Change winter texture", "Сменить зимнюю текстуру"), tr("The picture the texture shows in winter without snow (in the Winter folder beside it, as OMSI 2 looks for it)", "Картинка текстуры зимой без снега (в папке Winter рядом с ней, где её ищет OMSI 2)")),
            ("WinterSnow", tr("Change snow texture", "Сменить снежную текстуру"), tr("The picture the texture shows in winter under snow (the WinterSnow folder)", "Картинка текстуры зимой под снегом (папка WinterSnow)")),
            ("WinterSnowfall", tr("Change winter snowfall texture", "Сменить текстуру снегопада"), tr("The picture the texture shows while snow falls (the WinterSnowfall folder)", "Картинка текстуры во время снегопада (папка WinterSnowfall)")),
        ] {
            let has = target.and_then(|i| sh.textures.get(i)).is_some_and(|t| s.tex_dir.join(folder).join(&t.file).is_file());
            let b = egui::Button::new(icons::labelled(if has { Icon::CheckCircle } else { Icon::Season }, label));
            if ui.add_enabled(target.is_some(), b).on_hover_text(hint).clicked() {
                actions.push(Action::Shape(ShapeAction::Season(folder)));
            }
        }
        if ui.add_enabled(target.is_some(), egui::Button::new(icons::labelled(Icon::Layers, tr("PBR settings", "Настройки PBR")))).on_hover_text(tr("openOMSI's PBR maps of the object's textures (normal, roughness and metal), made from the pictures", "PBR-карты текстур объекта для openOMSI (нормали, шероховатость и металл), сделанные из картинок")).clicked() {
            actions.push(Action::PbrMaker);
        }
    });
}

/// What the shape shows where it has no texture: the rainbow, or the UV grid.
fn look_ui(ui: &mut egui::Ui, sh: &mut CustomShape) {
    ui.horizontal_wrapped(|ui| {
        ui.label(dim(tr("Without a texture", "Без текстуры")));
        ui.selectable_value(&mut sh.look, Look::Rainbow, tr("rainbow", "радуга")).on_hover_text(tr("Rainbow bands along U: where the shape narrows or stretches they squeeze or fan out, so the mapping shows at a glance", "Радужные полосы вдоль U: где форма сужается или растягивается, они сжимаются или расходятся, и укладка видна сразу"));
        ui.selectable_value(&mut sh.look, Look::Grid, tr("UV grid", "UV-сетка")).on_hover_text(tr("No texture: the UV grid, whose named cells show how a texture would lie", "Без текстуры: UV-сетка, по подписанным клеткам видно, как ляжет текстура"));
        if sh.look == Look::Grid {
            size_combo(ui, "shape grid size", &mut sh.grid, tr("The UV grid's picture, pixels a side: cells A1 to H8, A1 to P16 from 2048", "Картинка UV-сетки, пикселей по стороне: клетки от A1 до H8, с 2048 от A1 до P16"));
        }
    });
    ui.horizontal_wrapped(|ui| {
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
            .on_hover_text(tr("The shape's triangles drawn where they lie on the texture, as PNG or SVG: paint a texture over it in any image editor and add it back (Fit once first makes the shape cover the picture once)", "Треугольники формы там, где они лежат на текстуре, в PNG или SVG: нарисуйте по ним текстуру в любом редакторе и добавьте её обратно (сначала «Уложить один раз», чтобы форма покрыла картинку один раз)"))
            .clicked()
        {
            actions.push(Action::Shape(ShapeAction::ExportLayout));
        }
        if ui.button(icons::labelled(Icon::Image, tr("Export UV grid…", "Экспорт UV-сетки…"))).on_hover_text(tr("The UV grid itself as a PNG picture", "Сама UV-сетка картинкой PNG")).clicked() {
            actions.push(Action::Shape(ShapeAction::ExportGrid));
        }
    });
}

/// "Fit shape": Fit To Mesh.
fn fit_ui(ui: &mut egui::Ui, sh: &mut CustomShape, s: &mut Session) {
    heading(ui, Icon::Ground, tr("Fit shape", "Подогнать форму"));
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut sh.fit.on, icons::labelled(Icon::Snap, tr("Fit To Mesh", "Прилегание к мешу"))).on_hover_text(tr(
            "While on, the shape lies on what is under it: roads and splines (their height, gradient and banking), objects, else the ground. It is laid again as you drag it or its vertices",
            "Пока включено, форма лежит на том, что под ней: дорогах и сплайнах (их высоте, уклоне и вираже), объектах, иначе на земле. Она укладывается заново, когда вы тащите её или её вершины"
        ));
        if ui.add_enabled(sh.fit.on, egui::Button::new(icons::labelled(Icon::Ground, tr("Lay it now", "Уложить сейчас")))).on_hover_text(tr("Lay the shape on what is under it again (after the road under it has changed)", "Заново уложить форму на то, что под ней (после изменения дороги)")).clicked() {
            s.cover_stale = true;
            s.changed();
        }
    });
    ui.add_enabled_ui(sh.fit.on, |ui| {
        ui.horizontal(|ui| {
            ui.label(dim(tr("Above it (m)", "Над ней (м)")));
            ui.add(egui::DragValue::new(&mut sh.fit.offset).range(-1.0..=5.0).speed(0.005)).on_hover_text(tr("How far above the surface it lies, so the two do not flicker through each other", "Насколько выше поверхности она лежит, чтобы они не мерцали друг сквозь друга"));
        });
    });
}

/// The shape's textures along the bottom of the view, numbered: a click picks one and gives it
/// to the picked faces (with none picked, makes it the main one); Add new, and take away.
fn strip(ctx: &egui::Context, s: &mut Session, pics: &mut crate::ui_tex::TexCache, actions: &mut Vec<Action>) {
    const CARD: egui::Vec2 = egui::vec2(86.0, 92.0);
    egui::Area::new(egui::Id::new("shape textures strip")).anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -34.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                let n = s.shape().textures.len();
                let main = s.shape().main;
                let faces = !s.faces.is_empty();
                egui::ScrollArea::horizontal().id_salt("shape strip scroll").max_width(640.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if n == 0 {
                            ui.label(dim(tr("No textures: add one", "Нет текстур: добавьте")));
                        }
                        for i in 0..n {
                            let file = s.shape().textures[i].file.clone();
                            let (rect, resp) = ui.allocate_exact_size(CARD, egui::Sense::click());
                            let p = ui.painter_at(rect);
                            let picked = s.strip_pick == Some(i);
                            p.rect_filled(rect, 3.0, if picked { pal().selection.gamma_multiply(0.6) } else { pal().field });
                            let img = egui::Rect::from_min_size(rect.min + egui::vec2(5.0, 4.0), egui::vec2(CARD.x - 10.0, 56.0));
                            match pics.get(ctx, &s.tex_dir.join(&file)) {
                                Some(t) => {
                                    p.image(t, img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                                }
                                None => {
                                    p.rect_filled(img, 2.0, pal().widget);
                                }
                            }
                            if main == Some(i) {
                                p.rect_stroke(img, 2.0, egui::Stroke::new(2.0, pal().accent), egui::StrokeKind::Outside);
                            }
                            let mut job = egui::text::LayoutJob::simple(format!("{}. {file}", i + 1), egui::FontId::proportional(11.0), pal().text, CARD.x - 6.0);
                            job.wrap.max_rows = 2;
                            job.wrap.break_anywhere = true;
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            p.galley(egui::pos2(rect.left() + 3.0, img.bottom() + 3.0), galley, pal().text);
                            let hint = if faces { tr("Click: give it to the picked faces", "Клик: дать её выбранным граням") } else { tr("Click: the whole shape wears it (the main texture)", "Клик: вся форма носит её (основная текстура)") };
                            if resp.on_hover_text(format!("{}. {file}\n{hint}", i + 1)).clicked() {
                                s.strip_pick = Some(i);
                                s.give_texture(Some(i));
                            }
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.label(dim(tr("Textures", "Текстуры")));
                    if ui.button(icons::labelled(Icon::Add, tr("Add new", "Добавить"))).on_hover_text(tr("Add a picture or a texture to the shape's textures (it is copied beside the object); the picked faces get it", "Добавить картинку или текстуру к текстурам формы (копируется к объекту); выбранные грани получат её")).clicked() {
                        actions.push(Action::Shape(ShapeAction::AddTexture));
                    }
                    let pick = s.strip_pick.filter(|i| *i < n);
                    if ui.add_enabled(pick.is_some(), egui::Button::new(Icon::Delete.text(15.0))).on_hover_text(tr("Take the picked texture away: what wore it wears the main texture", "Убрать выбранную текстуру: то, что её носило, получит основную")).clicked()
                        && let Some(i) = pick
                    {
                        s.apply(|sh, _| sh.remove_texture(i));
                        s.strip_pick = None;
                    }
                });
            });
        });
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
    pick_ui(ui, s, actions);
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
