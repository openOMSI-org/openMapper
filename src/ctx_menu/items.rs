//! What the menu offers for what was clicked: the entries, each with its icon, words, key and
//! hint, and why one is greyed out. No drawing here, so the tests can ask what is offered.

use glam::DVec3;

use crate::controls::{key_text, Cmd};
use crate::doc::{tile_of, Sel, TileKey};
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::Icon;
use crate::library::{Category, Library};

/// What the right click was on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// One object: free, hanging on another, or a row along a road.
    Object(Sel),
    Spline(TileKey, i64),
    /// Several things selected (a group, a box), the click on one of them.
    Many(usize),
    /// The ground of a tile, nothing on it under the cursor.
    Ground(DVec3, TileKey),
    /// Where the map has no tile yet.
    Beyond(DVec3),
    /// The sky.
    Nothing,
}

impl Target {
    /// From what was under the cursor (`hit`) when the menu opened, the ground point clicked
    /// and the selection (a right click selects what it is on, its group with it).
    pub fn of(ed: &Editor, hit: Option<Sel>, ground: Option<DVec3>) -> Target {
        let sels = ed.selection();
        let thing = |s: Sel| match s {
            Sel::Spline(k, id) => Target::Spline(k, id),
            s => Target::Object(s),
        };
        match hit {
            Some(h) if sels.len() > 1 && sels.contains(&h) => Target::Many(sels.len()),
            Some(h) => thing(h),
            None => match ground {
                Some(g) => {
                    let k = tile_of(g.truncate());
                    if ed.doc.as_ref().map(|d| d.tiles.contains_key(&k)).unwrap_or(false) {
                        Target::Ground(g, k)
                    } else {
                        Target::Beyond(g)
                    }
                }
                None if sels.len() > 1 => Target::Many(sels.len()),
                None => sels.first().map(|s| thing(*s)).unwrap_or(Target::Nothing),
            },
        }
    }

    /// The selection's own menu, when the click was elsewhere (the ground) and something is
    /// selected: offered as a submenu there.
    pub fn of_selection(ed: &Editor) -> Option<Target> {
        let sels = ed.selection();
        match sels.len() {
            0 => None,
            1 => Some(match sels[0] {
                Sel::Spline(k, id) => Target::Spline(k, id),
                s => Target::Object(s),
            }),
            n => Some(Target::Many(n)),
        }
    }
}

/// How far round the point the ground is levelled (m): the "Level the ground here" sizes.
pub const LEVEL_SIZES: [u16; 4] = [5, 10, 20, 40];
/// Heights the camera's eye goes to above the point (m).
pub const EYE_HEIGHTS: [u16; 4] = [2, 20, 100, 500];

/// How a point's coordinates are copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coords {
    /// East, north, height in the map's own metres.
    Map,
    /// The tile and the place on it, as OMSI's tile files have it.
    Tile,
}

/// One thing the menu can do.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    // the clipboard and the selection
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Deselect,
    GoTo,
    Group,
    Ungroup,
    Hide,
    Lock,
    ShowHidden,
    UnlockAll,
    AlikeTile,
    AlikeMap,
    // one object
    Replace(String),
    LeanGround,
    LeanSurface,
    Upright,
    AlongRoad,
    ResetRotation,
    ResetScale,
    OntoRoad,
    OffRoad,
    LevelUnder,
    CrossingEditor,
    Reveal(String),
    // a road
    WholeRoad,
    Reverse,
    SplitHere,
    JoinNext,
    JoinPrev,
    Retype(String),
    Straighten,
    EvenSlope,
    LayOnGround,
    CompleteTo,
    PolygonFromSplines,
    JunctionHere,
    BayHere,
    SplineEditor(String),
    CopyProfile(String),
    // several
    LineUp,
    SpaceEvenly,
    SameEast,
    SameNorth,
    SameHeading,
    RandomHeadings,
    SavePreset,
    ExportModel,
    // the ground
    PlaceHere(String),
    Level(u16),
    Measure,
    Pivot,
    EyeHeight(u16),
    CopyCoords(Coords),
    DrawPolygon,
    AddTile,
    TilePick(TileKey),
    TileExport(TileKey),
    TileRemove(TileKey),
}

impl Do {
    pub fn icon(&self) -> Icon {
        match self {
            Do::Copy | Do::CopyCoords(_) | Do::CopyProfile(_) => Icon::Copy,
            Do::Cut | Do::SplitHere => Icon::Cut,
            Do::Paste => Icon::Paste,
            Do::Duplicate => Icon::Duplicate,
            Do::Delete | Do::TileRemove(_) => Icon::Delete,
            Do::SelectAll | Do::AlikeTile | Do::AlikeMap | Do::WholeRoad | Do::SameHeading => Icon::SelectAll,
            Do::Deselect => Icon::Deselect,
            Do::GoTo => Icon::Focus,
            Do::Group => Icon::Group,
            Do::Ungroup => Icon::Ungroup,
            Do::Hide => Icon::Hidden,
            Do::ShowHidden => Icon::Visible,
            Do::Lock => Icon::Lock,
            Do::UnlockAll => Icon::Unlock,
            Do::Replace(_) | Do::Retype(_) => Icon::Swap,
            Do::LeanGround => Icon::Terrain,
            Do::LeanSurface => Icon::Layers,
            Do::Upright | Do::ResetRotation => Icon::Restart,
            Do::AlongRoad | Do::OntoRoad => Icon::Road,
            Do::OffRoad => Icon::LinkOff,
            Do::ResetScale => Icon::Scale,
            Do::LevelUnder | Do::Level(_) => Icon::Flatten,
            Do::CrossingEditor => Icon::Crossing,
            Do::Reveal(_) => Icon::Folder,
            Do::Reverse => Icon::Reverse,
            Do::JoinNext | Do::JoinPrev => Icon::Link,
            Do::Straighten => Icon::Straighten,
            Do::EvenSlope => Icon::Slope,
            Do::LayOnGround => Icon::Ground,
            Do::CompleteTo => Icon::Complete,
            Do::PolygonFromSplines => Icon::Line,
            Do::JunctionHere => Icon::Junction,
            Do::BayHere => Icon::Bus,
            Do::SplineEditor(_) => Icon::Profile,
            Do::LineUp => Icon::LineUp,
            Do::SpaceEvenly => Icon::Spread,
            Do::SameEast => Icon::SwapVert,
            Do::SameNorth => Icon::Swap,
            Do::RandomHeadings => Icon::Shuffle,
            Do::SavePreset => Icon::Inventory,
            Do::ExportModel | Do::TileExport(_) => Icon::UploadFile,
            Do::PlaceHere(_) => Icon::Objects,
            Do::Measure => Icon::Line,
            Do::Pivot => Icon::Rotate,
            Do::EyeHeight(_) => Icon::Camera,
            Do::DrawPolygon => Icon::Polygon,
            Do::AddTile => Icon::Add,
            Do::TilePick(_) => Icon::Tiles,
        }
    }

    /// Its words in the menu (an asset by its name in the library).
    pub fn label(&self, lib: &Library) -> String {
        let name = |rel: &str| lib.find(rel).map(|a| a.name.clone()).unwrap_or_else(|| rel.rsplit('\\').next().unwrap_or(rel).to_string());
        match self {
            Do::Copy => tr("Copy", "Копировать").into(),
            Do::Cut => tr("Cut", "Вырезать").into(),
            Do::Paste => tr("Paste here", "Вставить сюда").into(),
            Do::Duplicate => tr("Duplicate", "Дублировать").into(),
            Do::Delete => tr("Delete", "Удалить").into(),
            Do::SelectAll => tr("Select all", "Выделить всё").into(),
            Do::Deselect => tr("Deselect", "Снять выделение").into(),
            Do::GoTo => tr("Go to", "Перейти").into(),
            Do::Group => tr("Group", "Сгруппировать").into(),
            Do::Ungroup => tr("Ungroup", "Разгруппировать").into(),
            Do::Hide => tr("Hide", "Скрыть").into(),
            Do::Lock => tr("Lock", "Заблокировать").into(),
            Do::ShowHidden => tr("Show what is hidden", "Показать скрытое").into(),
            Do::UnlockAll => tr("Unlock all", "Разблокировать всё").into(),
            Do::AlikeTile => tr("Same type on this tile", "Такие же на этом тайле").into(),
            Do::AlikeMap => tr("Same type on the map", "Такие же на всей карте").into(),
            Do::Replace(rel) | Do::Retype(rel) | Do::PlaceHere(rel) => crate::ui::short(&name(rel), 40),
            Do::LeanGround => tr("Lean with the ground", "Наклонить по земле").into(),
            Do::LeanSurface => tr("Lean with the surface", "Наклон по поверхности").into(),
            Do::Upright => tr("Stand upright", "Поставить ровно").into(),
            Do::AlongRoad => tr("Along the nearest road", "Вдоль ближайшей дороги").into(),
            Do::ResetRotation => tr("Reset rotation", "Сбросить поворот").into(),
            Do::ResetScale => tr("Reset scale", "Сбросить масштаб").into(),
            Do::OntoRoad => tr("Put on the nearest road", "Поставить на ближайшую дорогу").into(),
            Do::OffRoad => tr("Detach from the spline", "Отделить от сплайна").into(),
            Do::LevelUnder => tr("Level the ground under it", "Выровнять землю под ним").into(),
            Do::CrossingEditor => tr("Crossing editor…", "Редактор перекрёстка…").into(),
            Do::Reveal(_) => tr("Open its folder", "Открыть его папку").into(),
            Do::WholeRoad => tr("The whole road", "Всю дорогу").into(),
            Do::Reverse => tr("Reverse direction", "Развернуть направление").into(),
            Do::SplitHere => tr("Cut the road here", "Разрезать дорогу здесь").into(),
            Do::JoinNext => tr("Join with the next piece", "Соединить со следующим куском").into(),
            Do::JoinPrev => tr("Join with the piece before", "Соединить с предыдущим куском").into(),
            Do::Straighten => tr("Straighten", "Выпрямить").into(),
            Do::EvenSlope => tr("Even slope end to end", "Ровный уклон от начала до конца").into(),
            Do::LayOnGround => tr("Lay on the ground", "Положить на землю").into(),
            Do::CompleteTo => tr("Complete to", "Достроить до").into(),
            Do::PolygonFromSplines => tr("From the selected splines", "По выделенным сплайнам").into(),
            Do::JunctionHere => tr("Make a junction here", "Сделать перекрёсток здесь").into(),
            Do::BayHere => tr("Bus bay here", "Автобусный карман здесь").into(),
            Do::SplineEditor(_) => tr("Spline editor…", "Редактор сплайнов…").into(),
            Do::CopyProfile(_) => tr("Copy its profile", "Копировать его профиль").into(),
            Do::LineUp => tr("Line up", "В линию").into(),
            Do::SpaceEvenly => tr("Space evenly", "Расставить поровну").into(),
            Do::SameEast => tr("Same east", "Одинаковый восток").into(),
            Do::SameNorth => tr("Same north", "Одинаковый север").into(),
            Do::SameHeading => tr("All like this one", "Все как этот").into(),
            Do::RandomHeadings => tr("Random headings", "Случайные повороты").into(),
            Do::SavePreset => tr("Save as preset…", "Сохранить как пресет…").into(),
            Do::ExportModel => tr("Export…", "Экспорт…").into(),
            Do::Level(r) => format!("{r} m"),
            Do::Measure => tr("Measure from here", "Измерить отсюда").into(),
            Do::Pivot => tr("Turn round this point", "Вращать вокруг этой точки").into(),
            Do::EyeHeight(h) => format!("{h} m"),
            Do::CopyCoords(Coords::Map) => tr("East, north, height", "Восток, север, высота").into(),
            Do::CopyCoords(Coords::Tile) => tr("Tile and place on it", "Тайл и место на нём").into(),
            Do::DrawPolygon => tr("Draw a polygon", "Нарисовать многоугольник").into(),
            Do::AddTile => tr("Add a tile here", "Добавить тайл здесь").into(),
            Do::TilePick(_) => tr("Tile properties", "Свойства тайла").into(),
            Do::TileExport(_) => tr("Export as OBJ…", "Экспорт в OBJ…").into(),
            Do::TileRemove(_) => tr("Remove the tile", "Удалить тайл").into(),
        }
    }

    /// The key that does the same, as the user has it ("" : none).
    pub fn keys(&self) -> String {
        let cmd = match self {
            Do::Copy => Cmd::Copy,
            Do::Cut => Cmd::Cut,
            Do::Paste => Cmd::Paste,
            Do::Duplicate => Cmd::Duplicate,
            Do::Delete => Cmd::Delete,
            Do::SelectAll => Cmd::SelectAll,
            Do::GoTo => Cmd::Focus,
            Do::Group => Cmd::Group,
            Do::Ungroup => Cmd::Ungroup,
            Do::CompleteTo => Cmd::CompleteTo,
            Do::PolygonFromSplines => Cmd::Polygon,
            Do::DrawPolygon => Cmd::PolygonClick,
            Do::Measure => Cmd::Ruler,
            Do::Deselect => return "Esc".into(),
            Do::WholeRoad => return tr("Double-click", "Двойной клик").into(),
            _ => return String::new(),
        };
        key_text(cmd)
    }

    /// What it does, in a line (its hover text).
    pub fn help(&self) -> &'static str {
        match self {
            Do::Copy => tr("The selection to the clipboard", "Выделенное в буфер обмена"),
            Do::Cut => tr("The selection to the clipboard, taken off the map", "Выделенное в буфер обмена, с карты убирается"),
            Do::Paste => tr("What was copied, put where the click was", "Скопированное ставится туда, где был клик"),
            Do::Duplicate => tr("A copy of the selection beside it", "Копия выделенного рядом с ним"),
            Do::Delete => tr("The selection taken off the map (Undo brings it back)", "Выделенное убирается с карты (отмена вернёт)"),
            Do::SelectAll => tr("Everything on the map", "Всё на карте"),
            Do::Deselect => tr("Nothing selected", "Ничего не выделено"),
            Do::GoTo => tr("The view moves to the selection", "Вид переходит к выделенному"),
            Do::Group => tr("Keep these together: a click on one selects all of them", "Держать вместе: клик по одному выделяет все"),
            Do::Ungroup => tr("They are single things again", "Снова отдельные вещи"),
            Do::Hide => tr("Left out of the view and of clicks until shown again or the map is closed; the map files are not changed", "Не видно и не выбирается кликом, пока не будет показано снова или карта не закроется; файлы карты не меняются"),
            Do::Lock => tr("Clicks and boxes in the view pass it by, so it cannot be moved by mistake; until unlocked or the map is closed", "Клики и рамки в виде его пропускают, так его не сдвинуть случайно; пока не разблокировано или карта не закрыта"),
            Do::ShowHidden => tr("Everything hidden from this menu is drawn again and selected", "Всё скрытое из этого меню снова видно и выделено"),
            Do::UnlockAll => tr("Everything locked from this menu can be clicked again and is selected", "Всё заблокированное из этого меню снова выбирается кликом и выделено"),
            Do::AlikeTile => tr("Every one of this type on the tile it stands on", "Все такие на тайле, где он стоит"),
            Do::AlikeMap => tr("Select every one of this type on the map", "Выбрать все такие на карте"),
            Do::Replace(_) => tr("This object takes this one's place, where it stands, turned so", "Этот объект встаёт на его место, так же повёрнутый"),
            Do::Retype(_) => tr("The selected roads become this type", "Выделенные дороги становятся этим типом"),
            Do::LeanGround => crate::ui_edit::lean_help(),
            Do::LeanSurface => crate::ui_edit::lean_surface_help(),
            Do::Upright => tr("Stand it upright again", "Поставить ровно"),
            Do::AlongRoad => tr("Turn it the way the nearest road runs beside it", "Повернуть по ходу ближайшей дороги рядом"),
            Do::ResetRotation => tr("Facing north and standing upright, as it was made", "Смотрит на север и стоит ровно, как был сделан"),
            Do::ResetScale => tr("Back to the object it was a scaled copy of", "Обратно к объекту, масштабированной копией которого был"),
            Do::OntoRoad => tr("It becomes part of the nearest road's objects and follows the road from then on", "Становится объектом ближайшей дороги и дальше следует за ней"),
            Do::OffRoad => tr("It becomes a free object where it stands. A row of several copies becomes one object; an object at an absolute height keeps the height above the ground there.", "Он становится свободным объектом там, где стоит. Ряд из нескольких копий станет одним объектом; объект с абсолютной высотой сохранит высоту над землёй там."),
            Do::LevelUnder => tr("The ground under it made level with its foot, blending in 3 m round it (a house on a slope)", "Земля под ним: ровно на уровне основания, с плавным переходом 3 м вокруг (дом на склоне)"),
            Do::CrossingEditor => tr("The paths of a crossing or junction object, its blocking and its traffic light program, edited on the map", "Пути объекта перекрёстка, блокировки и программа светофора правятся на карте"),
            Do::Reveal(_) => tr("Its file shown in the file manager", "Его файл показывается в файловом менеджере"),
            Do::WholeRoad => tr("Every piece linked on from this one (or double-click the road)", "Все куски, связанные с этим (или двойной клик по дороге)"),
            Do::Reverse => crate::ui_edit::reverse_help(),
            Do::SplitHere => tr("Two pieces where the click was, still joined", "Два куска там, где был клик, всё ещё соединённые"),
            Do::JoinNext => tr("One piece again with the one after it, where the two make one curve", "Снова один кусок со следующим, если вместе они образуют одну кривую"),
            Do::JoinPrev => tr("One piece again with the one before it, where the two make one curve", "Снова один кусок с предыдущим, если вместе они образуют одну кривую"),
            Do::Straighten => tr("A straight line between its two ends; a road joined to it keeps its own shape", "Прямая между его концами; присоединённая дорога сохраняет свою форму"),
            Do::EvenSlope => tr("Both gradients to the straight climb between the ends' heights", "Оба уклона: по прямой между высотами концов"),
            Do::LayOnGround => crate::ui_edit::lay_help(),
            Do::CompleteTo => crate::complete::help(),
            Do::PolygonFromSplines => tr("A flat polygon object inside the selected splines (a square, a car park)", "Плоский многоугольник внутри выделенных сплайнов (площадь, парковка)"),
            Do::JunctionHere => tr("Where roads meet or cross within 25 m of the click, a junction is made, as Auto-Junction makes them", "Где дороги встречаются или пересекаются в 25 м от клика, делается перекрёсток, как это делает авто-перекрёсток"),
            Do::BayHere => tr("A bus bay on the side of the road that was clicked, with the bay settings of the Roads tool", "Автобусный карман с той стороны дороги, где был клик, с настройками кармана инструмента «Дороги»"),
            Do::SplineEditor(_) => tr("Edit this spline's .sli: its cross-section, textures and paths", "Править .sli этого сплайна: сечение, текстуры и пути"),
            Do::CopyProfile(_) => tr("Remember its road type: Road type then offers it for other roads, and the Roads tool draws with it", "Запомнить тип дороги: «Тип дороги» предложит его для других дорог, и инструмент «Дороги» рисует им"),
            Do::LineUp => tr("On the straight line between the two farthest apart, at equal steps (posts, lamps, a row of trees)", "На прямой между двумя самыми дальними, с равным шагом (столбы, фонари, ряд деревьев)"),
            Do::SpaceEvenly => tr("Equal steps between the two farthest apart, each keeping its distance to the side", "Равный шаг между двумя самыми дальними, каждый сохраняет отступ вбок"),
            Do::SameEast => tr("Each moved east or west to the east of the one in the properties (a column)", "Каждый сдвинут на восток или запад к восточной координате того, что в свойствах (столбец)"),
            Do::SameNorth => tr("Each moved north or south to the north of the one in the properties (a row)", "Каждый сдвинут на север или юг к северной координате того, что в свойствах (ряд)"),
            Do::SameHeading => tr("Every selected object takes the heading of the one in the properties", "Все выбранные объекты получают поворот того, что в свойствах"),
            Do::RandomHeadings => tr("Every selected object turned its own random way (trees, bushes, rocks)", "Каждый выбранный объект повёрнут случайно (деревья, кусты, камни)"),
            Do::SavePreset => tr("The selection kept to be placed again, here and in other maps", "Выделенное сохраняется, чтобы ставить снова, здесь и в других картах"),
            Do::ExportModel => tr("The selection written as a 3D model (OBJ, glTF, FBX and more)", "Выделенное записывается как 3D-модель (OBJ, glTF, FBX и др.)"),
            Do::PlaceHere(_) => tr("This object put where the click was", "Этот объект ставится туда, где был клик"),
            Do::Level(_) => tr("The ground round the click made level at its height there, blending back 6 m further out", "Земля вокруг клика выравнивается на её высоте там, с переходом ещё 6 м"),
            Do::Measure => tr("The ruler starts here: the next click ends it", "Линейка начинается здесь: следующий клик её заканчивает"),
            Do::Pivot => tr("The camera turns round this point from now on, the eye staying where it is", "Камера дальше вращается вокруг этой точки, глаз остаётся на месте"),
            Do::EyeHeight(_) => tr("The camera looks at this point from this height above it", "Камера смотрит на эту точку с этой высоты над ней"),
            Do::CopyCoords(_) => tr("The coordinates of the point clicked, to the clipboard", "Координаты точки клика в буфер обмена"),
            Do::DrawPolygon => tr("Click the corners of a flat polygon object on the map", "Кликайте углы плоского многоугольника на карте"),
            Do::AddTile => tr("An empty tile where the click was, next to the map", "Пустой тайл там, где был клик, рядом с картой"),
            Do::TilePick(_) => tr("The Tiles tool with this tile picked: its water, lamps and imagery on the right", "Инструмент «Тайлы» с этим тайлом: его вода, фонари и снимки справа"),
            Do::TileExport(_) => tr("The tile's ground, roads and objects written as an OBJ model", "Земля, дороги и объекты тайла записываются как модель OBJ"),
            Do::TileRemove(_) => tr("The tile and everything on it taken off the map (Undo brings it back)", "Тайл и всё на нём убирается с карты (отмена вернёт)"),
        }
    }
}

/// A panel of its own inside a submenu (numbers to type, a list to search).
#[derive(Debug, Clone, PartialEq)]
pub enum Panel {
    /// A road's heights, gradients, cant and headings at its ends.
    Ends(TileKey, i64),
    /// The rows of objects along a road, and a new one.
    Rows,
    /// Objects to put in this one's place, searched.
    Replace(Category),
    /// Road types for the selected roads, searched.
    Retype,
    /// The camera's eye any height above the point.
    EyeHeight,
    /// What it is: type, file, place, size.
    Facts,
}

/// One line of the menu.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// An entry; greyed out with the reason given.
    Do(Do, Option<&'static str>),
    /// A submenu: its words, icon, hover text and entries.
    Sub(&'static str, Icon, &'static str, Vec<Item>),
    Panel(Panel),
    Sep,
}

/// What the entries depend on, read from the editor once when the menu is drawn.
#[derive(Debug, Clone)]
pub struct Facts {
    pub selected: usize,
    pub objects: usize,
    pub splines: usize,
    pub clip: bool,
    pub in_group: bool,
    pub grouped: bool,
    pub hidden: usize,
    pub locked: usize,
    pub tiles: usize,
    /// The file of the one thing clicked, and its category.
    pub file: Option<String>,
    pub category: Option<Category>,
    pub tree: bool,
    pub hanging: bool,
    pub tilted: bool,
    pub turned: bool,
    pub scaled: bool,
    pub next: bool,
    pub prev: bool,
    pub straight: bool,
    pub rows: bool,
    /// A road under the point clicked.
    pub road_here: bool,
    /// The object chosen in the catalogue, then the ones used last.
    pub recent: Vec<String>,
    /// Can a tile go where the click was, else why not.
    pub tile_here: Result<TileKey, &'static str>,
    /// The bay tool and junction making need the models (no 3D view in the tests).
    pub assets: bool,
}

impl Facts {
    pub fn of(ed: &Editor, lib: &Library, t: Target, ground: Option<DVec3>, recent: &[String], assets: bool) -> Facts {
        let sels = ed.selection();
        let mut f = Facts {
            selected: sels.len(),
            objects: sels.iter().filter(|s| !matches!(s, Sel::Spline(..))).count(),
            splines: sels.iter().filter(|s| matches!(s, Sel::Spline(..))).count(),
            clip: ed.has_clip(),
            in_group: ed.selected_group().is_some(),
            grouped: ed.selection_grouped(),
            hidden: ed.view_marks.hidden.len(),
            locked: ed.view_marks.locked.len(),
            tiles: ed.doc.as_ref().map(|d| d.tiles.len()).unwrap_or(0),
            assets,
            tile_here: Err(""),
            file: None,
            category: None,
            tree: false,
            hanging: false,
            tilted: false,
            turned: false,
            scaled: false,
            next: false,
            prev: false,
            straight: false,
            rows: false,
            road_here: false,
            recent: Vec::new(),
        };
        // (what the catalogue has chosen goes first, then the last used, each once)
        for r in ed.object_type.iter().chain(recent.iter()) {
            if !f.recent.iter().any(|x: &String| x.eq_ignore_ascii_case(r)) && f.recent.len() < 8 {
                f.recent.push(r.clone());
            }
        }
        if let Some(g) = ground {
            f.road_here = ed.road_at(g.truncate()).is_some();
            f.tile_here = ed.tile_addable(g.truncate());
        }
        let Some(doc) = ed.doc.as_ref() else { return f };
        match t {
            Target::Object(Sel::Object(k, id)) => {
                if let Some(o) = crate::selection::any_object(doc, k, id) {
                    f.file = Some(o.file.clone());
                    f.hanging = o.parent_id.is_some();
                    f.tilted = o.rot[1].abs() > 1e-9 || o.rot[2].abs() > 1e-9;
                    f.turned = f.tilted || o.rot[0].abs() > 1e-9;
                    f.scaled = (crate::scaled::base_of(&o.file).1 - glam::DVec3::ONE).abs().max_element() > 1e-6;
                }
            }
            Target::Object(Sel::Attached(k, id)) => f.file = doc.attachment(k, id).map(|a| a.file.clone()),
            Target::Spline(k, id) => {
                if let Some(s) = doc.spline(k, id) {
                    f.file = Some(s.file.clone());
                    f.next = s.next_id != 0;
                    f.straight = s.radius == 0.0;
                    f.rows = !crate::rows::rows_on(doc, k, id).is_empty();
                }
                f.prev = ed.joinable_previous(k, id).is_some();
            }
            _ => {}
        }
        if let Some(a) = f.file.as_ref().and_then(|file| lib.find(file)) {
            f.category = Some(a.category);
            f.tree = a.category == Category::Trees;
        }
        f
    }
}

fn on(d: Do, why: Option<&'static str>) -> Item {
    Item::Do(d, why)
}

fn ok(d: Do) -> Item {
    Item::Do(d, None)
}

/// `why` when `cond` fails.
fn unless(cond: bool, why: &'static str) -> Option<&'static str> {
    (!cond).then_some(why)
}

/// The menu for `t`.
pub fn items(t: &Target, f: &Facts) -> Vec<Item> {
    let mut v = Vec::new();
    match *t {
        Target::Object(sel) => {
            edit_block(&mut v, f);
            v.push(Item::Sep);
            v.push(Item::Sub(tr("Select", "Выбрать"), Icon::SelectAll, tr("Select more things like this one", "Выбрать ещё такие же"), vec![ok(Do::AlikeTile), ok(Do::AlikeMap)]));
            if matches!(sel, Sel::Object(..)) {
                v.push(Item::Sub(tr("Replace with", "Заменить на"), Icon::Swap, tr("Another object in its place: search the catalogue", "Другой объект на его место: поиск по каталогу"), vec![Item::Panel(Panel::Replace(f.category.unwrap_or(Category::Objects)))]));
                v.push(Item::Sub(tr("Align", "Выровнять"), Icon::LineUp, tr("Turn, lean and line up", "Повернуть, наклонить и выстроить"), align_one(f)));
                if f.hanging {
                    v.push(on(Do::OntoRoad, Some(tr("It hangs on another object", "Он висит на другом объекте"))));
                } else {
                    v.push(ok(Do::OntoRoad));
                }
                v.push(on(Do::LevelUnder, unless(!f.tree && !f.hanging, tr("Not under a tree or a hanging object", "Не под деревом и не под подвешенным объектом"))));
            } else {
                v.push(Item::Sub(tr("Replace with", "Заменить на"), Icon::Swap, tr("Another object in its place: search the catalogue", "Другой объект на его место: поиск по каталогу"), vec![Item::Panel(Panel::Replace(f.category.unwrap_or(Category::Objects)))]));
                v.push(ok(Do::LeanSurface));
                v.push(ok(Do::OffRoad));
            }
            group_block(&mut v, f);
            v.push(ok(Do::Hide));
            v.push(ok(Do::Lock));
            v.push(Item::Sep);
            if matches!(sel, Sel::Object(..)) {
                v.push(ok(Do::CrossingEditor));
            }
            if let Some(file) = &f.file {
                v.push(ok(Do::Reveal(file.clone())));
            }
            v.push(ok(Do::ExportModel));
            v.push(Item::Sub(tr("Properties", "Свойства"), Icon::Info, tr("What it is: its type, file, place and size", "Что это: тип, файл, место и размер"), vec![Item::Panel(Panel::Facts)]));
            v.push(Item::Sep);
            v.push(ok(Do::GoTo));
            v.push(ok(Do::Delete));
        }
        Target::Spline(k, id) => {
            edit_block(&mut v, f);
            v.push(Item::Sep);
            v.push(Item::Sub(tr("Select", "Выбрать"), Icon::SelectAll, tr("Select more things like this one", "Выбрать ещё такие же"), vec![ok(Do::WholeRoad), ok(Do::AlikeTile), ok(Do::AlikeMap)]));
            v.push(on(Do::Reverse, unless(!f.rows, tr("Remove the rows of objects along it first (they are measured from its start)", "Сначала уберите ряды объектов вдоль неё (они отмеряются от её начала)"))));
            v.push(on(Do::SplitHere, unless(f.road_here, tr("Right-click on the road itself to cut it there", "Кликните правой кнопкой по самой дороге, чтобы разрезать её там"))));
            v.push(on(Do::JoinNext, unless(f.next, tr("Nothing is joined at its end", "К его концу ничего не присоединено"))));
            v.push(on(Do::JoinPrev, unless(f.prev, tr("Nothing runs on into its start", "В его начало ничего не входит"))));
            v.push(Item::Sub(tr("Road type", "Тип дороги"), Icon::Swap, tr("Another road type for the selected roads: search the catalogue", "Другой тип для выделенных дорог: поиск по каталогу"), vec![Item::Panel(Panel::Retype)]));
            v.push(Item::Sub(
                tr("Shape", "Форма"),
                Icon::Straighten,
                tr("Straighten it, even its slope, lay it on the ground", "Выпрямить, выровнять уклон, положить на землю"),
                vec![on(Do::Straighten, unless(!f.straight, tr("It is straight already", "Он уже прямой"))), ok(Do::EvenSlope), ok(Do::LayOnGround), ok(Do::CompleteTo), ok(Do::PolygonFromSplines)],
            ));
            v.push(Item::Sub(tr("Height and grade", "Высота и уклон"), Icon::Slope, tr("Heights, gradients, cant and headings at its two ends", "Высоты, уклоны, вираж и направления на двух концах"), vec![Item::Panel(Panel::Ends(k, id))]));
            v.push(Item::Sub(tr("Objects along it", "Объекты вдоль неё"), Icon::Fence, tr("Rows of lamps, posts or trees along the road", "Ряды фонарей, столбов или деревьев вдоль дороги"), vec![Item::Panel(Panel::Rows)]));
            let needs = if !f.assets { Some(tr("The models are not loaded yet", "Модели ещё не загружены")) } else { None };
            v.push(on(Do::JunctionHere, needs));
            v.push(on(Do::BayHere, needs.or(unless(f.road_here, tr("Right-click on the road where the bay is to be", "Кликните правой кнопкой по дороге там, где нужен карман")))));
            if let Some(file) = &f.file {
                v.push(ok(Do::SplineEditor(file.clone())));
                v.push(ok(Do::CopyProfile(file.clone())));
            }
            group_block(&mut v, f);
            v.push(ok(Do::Lock));
            v.push(Item::Sep);
            if let Some(file) = &f.file {
                v.push(ok(Do::Reveal(file.clone())));
            }
            v.push(ok(Do::ExportModel));
            v.push(Item::Sub(tr("Properties", "Свойства"), Icon::Info, tr("What it is: its type, file, place and size", "Что это: тип, файл, место и размер"), vec![Item::Panel(Panel::Facts)]));
            v.push(Item::Sep);
            v.push(ok(Do::GoTo));
            v.push(ok(Do::Delete));
        }
        Target::Many(_) => {
            edit_block(&mut v, f);
            v.push(Item::Sep);
            if f.objects > 0 {
                v.push(Item::Sub(tr("Align", "Выровнять"), Icon::LineUp, tr("Turn, lean and line up", "Повернуть, наклонить и выстроить"), align_many(f)));
                v.push(Item::Sub(tr("Replace with", "Заменить на"), Icon::Swap, tr("Another object in its place: search the catalogue", "Другой объект на его место: поиск по каталогу"), vec![Item::Panel(Panel::Replace(Category::Objects))]));
            }
            if f.splines > 0 {
                let mut roads = vec![ok(Do::Reverse), ok(Do::LayOnGround), on(Do::EvenSlope, unless(f.splines > 1, tr("Needs two or more roads in one chain", "Нужны две или больше дорог одной цепочкой"))), ok(Do::CompleteTo), ok(Do::PolygonFromSplines)];
                roads.push(Item::Sub(tr("Road type", "Тип дороги"), Icon::Swap, tr("Another road type for the selected roads: search the catalogue", "Другой тип для выделенных дорог: поиск по каталогу"), vec![Item::Panel(Panel::Retype)]));
                v.push(Item::Sub(tr("Roads", "Дороги"), Icon::Road, tr("What can be done to the selected roads", "Что можно сделать с выделенными дорогами"), roads));
            }
            group_block(&mut v, f);
            v.push(on(Do::Hide, unless(f.objects > 0, tr("Only objects can be hidden", "Скрыть можно только объекты"))));
            v.push(ok(Do::Lock));
            v.push(Item::Sep);
            // MERGE HOOK (presets toolbox): see `run::save_as_preset`
            v.push(ok(Do::SavePreset));
            v.push(ok(Do::ExportModel));
            v.push(Item::Sep);
            v.push(ok(Do::GoTo));
            v.push(ok(Do::Delete));
            v.push(ok(Do::Deselect));
        }
        Target::Ground(g, k) => {
            let _ = g;
            v.push(on(Do::Paste, unless(f.clip, tr("Nothing copied yet", "Ещё ничего не скопировано"))));
            place_block(&mut v, f);
            v.push(Item::Sub(tr("Level the ground here", "Выровнять землю здесь"), Icon::Flatten, tr("The ground round the click made level, this far out", "Земля вокруг клика выравнивается, на таком расстоянии"), LEVEL_SIZES.iter().map(|r| ok(Do::Level(*r))).collect()));
            v.push(ok(Do::Measure));
            v.push(ok(Do::DrawPolygon));
            v.push(Item::Sep);
            view_block(&mut v);
            v.push(Item::Sub(
                tr("Tile", "Тайл"),
                Icon::Tiles,
                tr("The tile the click was on", "Тайл, на котором был клик"),
                vec![ok(Do::TilePick(k)), ok(Do::TileExport(k)), on(Do::TileRemove(k), unless(f.tiles > 1, tr("A map needs at least one tile", "На карте должен остаться хотя бы один тайл")))],
            ));
            marks_block(&mut v, f);
            v.push(Item::Sep);
            v.push(ok(Do::SelectAll));
        }
        Target::Beyond(_) => {
            v.push(on(Do::AddTile, f.tile_here.err().filter(|e| !e.is_empty())));
            v.push(Item::Sep);
            view_block(&mut v);
            marks_block(&mut v, f);
        }
        Target::Nothing => {
            v.push(on(Do::Paste, Some(tr("Right-click on the ground to paste there", "Кликните правой кнопкой по земле, чтобы вставить туда"))));
            marks_block(&mut v, f);
            v.push(ok(Do::SelectAll));
        }
    }
    v
}

/// Copy, cut, paste, duplicate: the top of a selection's menu.
fn edit_block(v: &mut Vec<Item>, f: &Facts) {
    v.push(ok(Do::Copy));
    v.push(ok(Do::Cut));
    v.push(on(Do::Paste, unless(f.clip, tr("Nothing copied yet", "Ещё ничего не скопировано"))));
    v.push(ok(Do::Duplicate));
}

fn group_block(v: &mut Vec<Item>, f: &Facts) {
    if f.grouped {
        v.push(ok(Do::Ungroup));
    } else {
        v.push(on(Do::Group, unless(f.selected >= 2 && !f.in_group, tr("Select two or more things to group them", "Выделите две вещи или больше, чтобы сгруппировать"))));
    }
}

fn align_one(f: &Facts) -> Vec<Item> {
    vec![
        ok(Do::LeanGround),
        ok(Do::LeanSurface),
        on(Do::Upright, unless(f.tilted, tr("It stands upright already", "Он уже стоит ровно"))),
        ok(Do::AlongRoad),
        Item::Sep,
        on(Do::ResetRotation, unless(f.turned, tr("It is not turned", "Он не повёрнут"))),
        on(Do::ResetScale, unless(f.scaled, tr("It is not scaled", "Он не масштабирован"))),
    ]
}

fn align_many(f: &Facts) -> Vec<Item> {
    let three = unless(f.objects > 2, tr("Needs three or more objects", "Нужно три объекта или больше"));
    let two = unless(f.selected > 1, tr("Needs two or more things", "Нужно две вещи или больше"));
    vec![
        on(Do::LineUp, three),
        on(Do::SpaceEvenly, three),
        on(Do::SameEast, two),
        on(Do::SameNorth, two),
        Item::Sep,
        on(Do::SameHeading, unless(f.objects > 1, tr("Needs two or more objects", "Нужно два объекта или больше"))),
        ok(Do::AlongRoad),
        ok(Do::RandomHeadings),
        Item::Sep,
        ok(Do::LeanGround),
        ok(Do::LeanSurface),
        ok(Do::Upright),
        ok(Do::ResetRotation),
        ok(Do::ResetScale),
    ]
}

/// "Place here": the object chosen in the catalogue and the ones used last.
fn place_block(v: &mut Vec<Item>, f: &Facts) {
    match f.recent.len() {
        0 => v.push(Item::Sub(tr("Place here", "Поставить здесь"), Icon::Objects, tr("The object chosen in the catalogue or one used lately, put where the click was", "Объект из каталога или недавно использованный ставится туда, где был клик"), vec![on(Do::PlaceHere(String::new()), Some(tr("Pick an object in the catalogue first", "Сначала выберите объект в каталоге")))])),
        _ => v.push(Item::Sub(tr("Place here", "Поставить здесь"), Icon::Objects, tr("The object chosen in the catalogue or one used lately, put where the click was", "Объект из каталога или недавно использованный ставится туда, где был клик"), f.recent.iter().map(|r| ok(Do::PlaceHere(r.clone()))).collect())),
    }
}

/// The camera and the coordinates of the point.
fn view_block(v: &mut Vec<Item>) {
    let mut cam = vec![ok(Do::Pivot), Item::Sep];
    cam.extend(EYE_HEIGHTS.iter().map(|h| ok(Do::EyeHeight(*h))));
    cam.push(Item::Panel(Panel::EyeHeight));
    v.push(Item::Sub(tr("Camera", "Камера"), Icon::Camera, tr("Look at this point from above, or turn round it", "Смотреть на эту точку сверху или вращаться вокруг неё"), cam));
    v.push(Item::Sub(tr("Copy coordinates", "Копировать координаты"), Icon::Copy, tr("Where the click was, to the clipboard", "Место клика в буфер обмена"), vec![ok(Do::CopyCoords(Coords::Map)), ok(Do::CopyCoords(Coords::Tile))]));
}

fn marks_block(v: &mut Vec<Item>, f: &Facts) {
    if f.hidden > 0 || f.locked > 0 {
        v.push(Item::Sep);
    }
    if f.hidden > 0 {
        v.push(ok(Do::ShowHidden));
    }
    if f.locked > 0 {
        v.push(ok(Do::UnlockAll));
    }
}

/// Every entry of a menu, submenus opened (the tests' view of it).
#[cfg(test)]
pub fn flat(items: &[Item]) -> Vec<(Do, Option<&'static str>)> {
    let mut out = Vec::new();
    for i in items {
        match i {
            Item::Do(d, why) => out.push((d.clone(), *why)),
            Item::Sub(_, _, _, sub) => out.extend(flat(sub)),
            Item::Panel(_) | Item::Sep => {}
        }
    }
    out
}
