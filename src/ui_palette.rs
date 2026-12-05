//! Search for a command (`Ctrl+K`): every menu command, tool and window by its name or a
//! word about it, in either language, and where a feature lives in a panel (a road's
//! height profile, a junction's lights) a note that says how to get to it. Typing filters,
//! the arrows choose, `Enter` runs it.

use egui::{Key, Modifiers, RichText, Sense, Vec2};

use crate::editor::{Editor, LogicMode, Tool};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::ui::{Action, UiState};
use crate::theme::pal;

type Run = fn(&mut UiState, &mut Editor, &mut Vec<Action>);

struct Command {
    icon: Icon,
    name: &'static str,
    /// Other words it is found by (both languages).
    words: &'static str,
    /// The default key, shown as the user has it now.
    key: String,
    run: Run,
    /// A keyboard command it runs instead of `run`.
    key_cmd: Option<crate::controls::Cmd>,
}

macro_rules! cmd {
    ($icon:expr_2021, $en:literal, $ru:literal, $words:literal, $key:literal, $run:expr_2021) => {
        Command { icon: $icon, name: tr($en, $ru), words: concat!($en, " ", $ru, " ", $words), key: $key.to_string(), run: $run, key_cmd: None }
    };
}

macro_rules! lang_cmd {
    ($l:ident, $name:literal, $words:literal) => {
        Command { icon: Icon::Translate, name: $name, words: concat!("language interface язык интерфейс ", $words), key: String::new(), run: |_, _, a| a.push(Action::SetLang(crate::i18n::Lang::$l)), key_cmd: None }
    };
}

/// A command's key as the user has it: the list names the default keys, and one the user
/// moved is shown where it is now.
fn shown_key(default: &str) -> String {
    crate::controls::ALL.iter().find(|c| c.default().text() == default).map(|c| crate::controls::key_text(*c)).unwrap_or_else(|| default.to_string())
}

fn commands() -> Vec<Command> {
    let mut all = listed();
    // (every keyboard command is found by its name too: the ones above say more about
    // themselves; the rest, the handles, the mesh, groups, looking down and so on, come here)
    for c in crate::controls::ALL.iter().copied() {
        use crate::controls::Cmd::*;
        // (held keys move the camera; the search itself is open)
        if matches!(c, Forward | Back | Left | Right | TurnLeft | TurnRight | Commands) {
            continue;
        }
        let key = c.default().text();
        if all.iter().any(|x| x.key.split(" / ").any(|k| k == key) || x.name == c.label()) {
            continue;
        }
        all.push(Command { icon: Icon::Keyboard, name: c.label(), words: c.id(), key, run: |_, _, _| {}, key_cmd: Some(c) });
    }
    all
}

fn listed() -> Vec<Command> {
    vec![
        // File
        cmd!(Icon::NewFile, "New map…", "Новая карта…", "create make start", "", |st, _, _| st.new_map = Some(Default::default())),
        cmd!(Icon::Open, "Open map…", "Открыть карту…", "load", "", |_, _, a| a.push(Action::OpenDialog)),
        cmd!(Icon::Save, "Save", "Сохранить", "write", "Ctrl+S", |_, _, a| a.push(Action::Save)),
        cmd!(Icon::Share, "Export map for sharing…", "Экспорт карты для обмена…", "zip share publish upload экспорт поделиться", "", |_, _, a| a.push(Action::Export)),
        cmd!(Icon::UploadFile, "Export a plan of the map…", "Экспорт плана карты…", "svg picture print network scheme картинка печать схема", "", |_, _, a| a.push(Action::ExportPlan)),
        cmd!(Icon::Import, "Import assets…", "Импорт ассетов…", "model obj fbx gltf glb stl ply svg picture blender mod zip модель мод картинка", "", |_, _, a| a.push(Action::Import)),
        cmd!(Icon::Backup, "Earlier versions…", "Прошлые версии…", "backup restore бэкап восстановить", "", |st, _, _| st.versions_open = true),
        cmd!(Icon::History, "History and branches…", "История и ветки…", "version branch merge diff proposal git версия ветка слияние сравнить предложение", "", |st, _, _| st.vcs.open = true),
        cmd!(Icon::People, "Multiplayer…", "Совместная правка…", "collaborate together network host join вместе сеть", "", |_, _, a| a.push(Action::Multiplayer)),
        cmd!(Icon::Settings, "Settings…", "Настройки…", "preferences options параметры", "Ctrl+,", |st, _, _| st.help_open = true),
        cmd!(Icon::Refresh, "Reload from disk", "Загрузить с диска", "revert reread открыть заново перечитать", "", |_, _, a| a.push(Action::ReloadFromDisk)),
        cmd!(Icon::Close, "Close map", "Закрыть карту", "", "", |_, _, a| a.push(Action::Close)),
        cmd!(Icon::Logout, "Quit", "Выход", "exit close выйти закрыть", "", |_, _, a| a.push(Action::Quit)),
        // Edit
        cmd!(Icon::Undo, "Undo", "Отменить", "back", "Ctrl+Z", |_, _, a| a.push(Action::Undo)),
        cmd!(Icon::Redo, "Redo", "Повторить", "", "Ctrl+Shift+Z", |_, _, a| a.push(Action::Redo)),
        cmd!(Icon::Copy, "Copy", "Копировать", "", "Ctrl+C", |_, _, a| a.push(Action::Copy)),
        cmd!(Icon::Cut, "Cut", "Вырезать", "", "Ctrl+X", |_, _, a| a.push(Action::Cut)),
        cmd!(Icon::Paste, "Paste", "Вставить", "", "Ctrl+V", |_, _, a| a.push(Action::Paste)),
        cmd!(Icon::Duplicate, "Duplicate", "Дублировать", "clone", "Ctrl+D", |_, _, a| a.push(Action::Duplicate)),
        cmd!(Icon::SelectAll, "Select all", "Выбрать всё", "", "Ctrl+A", |_, _, a| a.push(Action::SelectAll)),
        cmd!(Icon::Delete, "Delete", "Удалить", "remove erase убрать стереть", "Del", |_, ed, _| ed.delete_selected()),
        cmd!(Icon::History, "Edit history…", "История правок…", "undo steps шаги", "", |st, _, _| st.history_open = true),
        cmd!(Icon::Deselect, "Deselect", "Снять выделение", "none clear ничего", "Esc", |_, ed, _| ed.select(None)),
        cmd!(Icon::Inventory, "Toolbox…", "Инструментарий…", "presets prefab template group other maps building blocks пресеты шаблон группа другие карты", "", |st, _, _| st.groups.open = true),
        cmd!(Icon::Inventory, "Save as preset…", "Сохранить как пресет…", "keep prefab template group other maps сохранить шаблон группа другие карты", "", |_, _, a| a.push(Action::SavedGroups)),
        cmd!(Icon::Search, "Find in map…", "Поиск по карте…", "search replace stop tile go to найти заменить остановка тайл перейти", "Ctrl+F", |st, _, _| st.find.show()),
        cmd!(Icon::Junction, "Make the junctions again", "Перестроить перекрёстки", "junction plate rebuild asphalt texture перекрёсток плита асфальт текстура", "", |_, ed, _| {
            let n = ed.remake_all_junctions();
            ed.toast(format!("{} {n}", tr("Junctions made again:", "Перекрёстков перестроено:")));
        }),
        cmd!(Icon::Layers, "Objects on the map by folder", "Объекты карты по папкам", "outliner hierarchy list tree folders иерархия список дерево папки", "", |st, ed, _| {
            ed.set_tool(Tool::Select);
            st.outliner.open = true;
        }),
        // Tools
        cmd!(Icon::Select, "Select", "Выбор", "tool move инструмент", "1", |_, ed, _| ed.set_tool(Tool::Select)),
        cmd!(Icon::Road, "Roads", "Дороги", "tool draw street track rail spline инструмент рисовать улица рельсы сплайн", "2", |_, ed, _| ed.set_tool(Tool::Roads)),
        cmd!(Icon::Objects, "Objects", "Объекты", "tool place building house инструмент поставить здание дом", "3", |_, ed, _| ed.set_tool(Tool::Objects)),
        cmd!(Icon::Sensors, "Game logic", "Служебное", "tool инструмент игровая логика", "4", |_, ed, _| ed.set_tool(Tool::Logic)),
        cmd!(Icon::Terrain, "Terrain", "Рельеф", "tool raise lower smooth flatten hill инструмент поднять опустить сгладить холм", "5", |_, ed, _| ed.set_tool(Tool::Terrain)),
        cmd!(Icon::Paint, "Paint", "Покраска", "tool ground texture инструмент текстура земли", "6", |_, ed, _| ed.set_tool(Tool::Paint)),
        cmd!(Icon::Tiles, "Tiles", "Тайлы", "tool add remove grow инструмент добавить удалить", "7", |_, ed, _| ed.set_tool(Tool::Tiles)),
        cmd!(Icon::Road, "Road types and junctions…", "Типы дорог и перекрёстки…", "road maker lanes width полосы ширина", "", |_, _, a| a.push(Action::RoadTypes)),
        cmd!(Icon::Crossing, "Crossing editor…", "Редактор перекрёстков…", "crossing paths lights blocks object перекрёсток пути светофор блокировки объект", "", |_, _, a| a.push(Action::CrossingPaths)),
        cmd!(Icon::Junction, "Complex junction editor…", "Редактор сложных перекрёстков…", "custom junction top view splines markings кастомный перекрёсток вид сверху разметка", "", |_, _, a| a.push(Action::ComplexJunctions)),
        cmd!(Icon::Texture, "PBR maps for a picture…", "PBR-карты для картинки…", "normal roughness нормали", "", |_, _, a| a.push(Action::PbrMaker)),
        cmd!(Icon::Cut, "Knife: cut roads", "Нож: разрезать дороги", "cut split knife road spline разрезать разделить дорогу сплайн", "K", |_, ed, _| ed.toggle_cutting()),
        cmd!(Icon::LineUp, "Line up the selected objects", "Выстроить выбранные объекты в линию", "align straight row equal spacing distribute выровнять ряд прямая равный шаг", "", |_, ed, _| {
            ed.line_up(true);
        }),
        cmd!(Icon::Spread, "Space the selected objects evenly", "Расставить выбранные объекты поровну", "distribute equal spacing spread step распределить равный шаг интервал", "", |_, ed, _| {
            ed.line_up(false);
        }),
        cmd!(Icon::ChevronRight, "Next road piece", "Следующий кусок дороги", "next spline linked chain walk along следующий сплайн связанный цепочка", ".", |_, ed, _| {
            ed.select_linked(true, false);
        }),
        cmd!(Icon::ChevronLeft, "Previous road piece", "Предыдущий кусок дороги", "previous spline linked chain walk back предыдущий сплайн связанный цепочка", ",", |_, ed, _| {
            ed.select_linked(false, false);
        }),
        cmd!(Icon::Snap, "Snap vertex to vertex", "Привязать вершину к вершине", "snap vertex align object привязка вершина", "Shift+V", |_, ed, _| {
            if ed.vertex_snap.is_some() {
                ed.cancel_vertex_snap();
            } else {
                ed.start_vertex_snap();
            }
        }),
        cmd!(Icon::Line, "Snap edge to edge", "Привязать ребро к ребру", "snap edge align line object привязка ребро линия", "Shift+L", |_, ed, _| {
            if ed.edge_snap.is_some() {
                ed.cancel_edge_snap();
            } else {
                ed.start_edge_snap();
            }
        }),
        cmd!(Icon::Straighten, "Ruler", "Линейка", "measure distance gradient area perimeter square metres hectares измерить расстояние уклон площадь периметр гектар", "U", |_, ed, _| ed.toggle_ruler()),
        // Map
        cmd!(Icon::Tune, "Map settings…", "Настройки карты…", "money tickets depot years seasons деньги билеты депо годы", "", |_, _, a| a.push(Action::MapSettings)),
        cmd!(Icon::Code, "Scripts…", "Скрипты…", "lua osc script code plugin скрипт код плагин программа", "", |_, _, a| a.push(Action::Scripts)),
        cmd!(Icon::Calendar, "Calendar and place…", "Календарь и место…", "holidays time zone summer number plates праздники часовой пояс номера", "", |_, _, a| a.push(Action::Calendar)),
        cmd!(Icon::Cable, "Trolleybus wire…", "Контактная сеть троллейбуса…", "trolley overhead catenary frog switch insulator section substation trolley.txt троллейбус провод контактная сеть стрелка изолятор секция подстанция", "", |_, _, a| a.push(Action::Trolley)),
        cmd!(Icon::Traffic, "Signal routes…", "Маршруты сигналов…", "railway signal железная дорога светофор", "", |_, _, a| a.push(Action::SignalRoutes)),
        cmd!(Icon::Chrono, "Chrono scenarios…", "Хроно-сценарии…", "years history годы", "", |_, _, a| a.push(Action::Chrono)),
        cmd!(Icon::FactCheck, "Check map…", "Проверить карту…", "errors problems validate ошибки проблемы", "", |st, _, _| {
            st.check.open = true;
            st.check.issues = None;
        }),
        cmd!(Icon::Bus, "Lines and timetable…", "Линии и расписание…", "route trips tours schedule bus line маршрут рейсы туры автобус", "L", |_, _, a| a.push(Action::Timetable)),
        cmd!(Icon::Car, "Traffic and AI…", "Трафик и ИИ…", "cars density ailists depot машины плотность", "T", |_, _, a| a.push(Action::Traffic)),
        cmd!(Icon::Signpost, "Depot files (destinations)…", "Файлы депо (конечные)…", "hof destinations ibis routes terminus signs конечные указатели маршруты", "", |_, _, a| a.push(Action::Depots)),
        cmd!(Icon::Satellite, "Satellite and terrain…", "Спутник и рельеф…", "imagery aerial photo heights place world спутник снимок высоты место", "I", |_, _, a| a.push(Action::Geo)),
        cmd!(Icon::Public, "From OpenStreetMap…", "Из OpenStreetMap…", "osm real place streets buildings реальное место улицы здания", "", |_, _, a| a.push(Action::Osm)),
        cmd!(Icon::Gps, "GPS tracks to trace…", "GPS-треки для обводки…", "gpx kml geojson trace route recorded phone трек маршрут телефон", "", |_, _, a| a.push(Action::Trace)),
        cmd!(Icon::Polygon, "Draw a polygon", "Нарисовать многоугольник", "fill area shape island sheet slab многоугольник площадь", "Shift+P", |_, _, a| a.push(Action::Mesh(crate::ui_mesh::MeshAction::PolygonDraw))),
        cmd!(Icon::Line, "From the selected splines", "По выделенным сплайнам", "polygon fill outline kerb island многоугольник контур", "P", |_, _, a| a.push(Action::Mesh(crate::ui_mesh::MeshAction::PolygonFromSplines))),
        cmd!(Icon::Merge, "Tiles from another map…", "Тайлы из другой карты…", "merge join import combine объединить соединить импорт", "", |_, _, a| a.push(Action::MergeTiles)),
        cmd!(Icon::Verified, "Check in openOMSI…", "Проверка в openOMSI…", "game verify validate offscreen игра проверить", "", |_, _, a| a.push(Action::GameCheck)),
        cmd!(Icon::Play, "Test drive in openOMSI", "Тест-драйв в openOMSI", "play run game drive играть запустить", "F5", |_, _, a| a.push(Action::Play)),
        cmd!(Icon::Play, "Test drive in OMSI 2 (the original)", "Тест-драйв в оригинальном OMSI 2", "play omsi original game drive оригинал игра запустить", "", |_, _, a| a.push(Action::PlayOriginal)),
        cmd!(Icon::Flag, "Test drive from the start point nearest the view", "Тест-драйв с ближайшей к виду точки старта", "play here entry start drive играть отсюда старт", "Shift+F5", |_, _, a| a.push(Action::PlayHere(false))),
        cmd!(Icon::Visible, "See this view in openOMSI", "Посмотреть этот вид в openOMSI", "free camera look game свободная камера игра вид", "", |_, _, a| a.push(Action::PlayHere(true))),
        // View
        cmd!(Icon::Bookmark, "Saved views…", "Сохранённые виды…", "bookmark camera закладка камера", "Ctrl+1…9", |st, _, _| st.views.open = true),
        cmd!(Icon::Focus, "Go to selection", "К выделенному", "focus фокус", "F", |_, _, a| a.push(Action::FocusSelection)),
        cmd!(Icon::Map, "Overview map", "Обзорная карта", "minimap миникарта", "M", |st, _, _| st.minimap.open = !st.minimap.open),
        cmd!(Icon::Objects, "Assets", "Ассеты", "catalogue browser каталог", "B", |st, _, _| st.assets.open = !st.assets.open),
        cmd!(Icon::Tiles, "Tile grid", "Сетка тайлов", "show показать", "G / Shift+G", |_, ed, _| ed.show_grid = !ed.show_grid),
        cmd!(Icon::Visible, "What the game does not show", "То, чего не видно в игре", "technical helpers invisible технические помощники", "", |_, ed, _| ed.show_technical = !ed.show_technical),
        cmd!(Icon::Route, "AI lanes", "Полосы ИИ", "paths arrows пути стрелки", "", |_, ed, _| ed.show_lanes = !ed.show_lanes),
        cmd!(Icon::Label, "Names of stops and start points", "Названия остановок и точек старта", "labels show подписи показать", "", |_, ed, _| ed.show_names = !ed.show_names),
        cmd!(Icon::Satellite, "Satellite overlay", "Спутниковая подложка", "imagery aerial show hide снимок показать скрыть", "", |st, _, _| {
            let on = !st.geo.overlay;
            st.geo.requests.push(crate::ui_geo::Request::Overlay(on));
        }),
        cmd!(Icon::Flatten, "Flatten the terrain (roads follow)", "Убрать рельеф (дороги подстроятся)", "level flat ровно плоский", "", |_, _, a| a.push(Action::FlattenTerrain)),
        cmd!(Icon::Texture, "Ground textures…", "Текстуры земли…", "paint layers покраска слои", "", |_, ed, _| ed.set_tool(Tool::Paint)),
        cmd!(Icon::Tree, "Hide trees", "Скрыть деревья", "trees foliage bushes show hide деревья кусты скрыть показать", "", |_, ed, _| ed.hide[0] = !ed.hide[0]),
        cmd!(Icon::Camera, "Save a picture of the view", "Сохранить картинку вида", "screenshot скриншот", "F12", |_, _, a| a.push(Action::ViewPicture)),
        cmd!(Icon::Import, "Import the map's thumbnail", "Импорт картинки карты", "picture.jpg thumbnail превью", "", |_, _, a| a.push(Action::ImportMapPicture)),
        // Help
        cmd!(Icon::School, "Getting started", "С чего начать", "guide tutorial help учебник помощь", "", |_, _, a| a.push(Action::Guide)),
        cmd!(Icon::Keyboard, "Controls", "Управление", "keys mouse shortcuts клавиши мышь", "", |st, _, _| {
            st.help_open = true;
            st.settings_tab = 3;
        }),
        cmd!(Icon::Update, "Updates…", "Обновления…", "new version upgrade новая версия", "", |_, _, a| a.push(Action::Updates)),
        cmd!(Icon::Info, "About openMapper", "О программе", "version licence версия лицензия", "", |st, _, _| st.about_open = true),
        // (a language is named in itself: the list does not change with the one chosen)
        lang_cmd!(En, "English", "english"),
        lang_cmd!(De, "Deutsch", "german"),
        lang_cmd!(Fr, "Français", "french francais"),
        lang_cmd!(Ru, "Русский", "russian русский"),
        lang_cmd!(Uk, "Українська", "ukrainian українська"),
        lang_cmd!(Be, "Беларуская", "belarusian беларуская"),
        lang_cmd!(Kk, "Қазақша", "kazakh қазақша"),
        lang_cmd!(Pl, "Polski", "polish"),
        lang_cmd!(Cs, "Čeština", "czech cestina"),
        lang_cmd!(Hu, "Magyar", "hungarian"),
        lang_cmd!(Es, "Español", "spanish espanol"),
        lang_cmd!(Ca, "Català", "catalan catala"),
        lang_cmd!(Pt, "Português (Brasil)", "portuguese brazil brasil"),
        lang_cmd!(PtPt, "Português (Portugal)", "portuguese portugal"),
        lang_cmd!(It, "Italiano", "italian"),
        lang_cmd!(Nl, "Nederlands", "dutch"),
        lang_cmd!(Sv, "Svenska", "swedish"),
        lang_cmd!(Tr, "Türkçe", "turkish turkce"),
        lang_cmd!(Ja, "日本語", "japanese"),
        lang_cmd!(ZhTw, "繁體中文", "traditional chinese taiwan hong kong"),
        lang_cmd!(Ko, "한국어", "korean"),
        lang_cmd!(Th, "ไทย", "thai"),
        lang_cmd!(Vi, "Tiếng Việt", "vietnamese"),
        lang_cmd!(Id, "Bahasa Indonesia", "indonesian"),
        lang_cmd!(Ms, "Bahasa Melayu", "malay"),
        lang_cmd!(Tl, "Filipino", "tagalog"),
        lang_cmd!(Zh, "中文 (简体)", "chinese simplified"),
        lang_cmd!(Hi, "हिन्दी", "hindi"),
        // where features live
        cmd!(Icon::Bus, "Place a bus stop", "Поставить остановку", "stop busstop остановка", "", |_, ed, _| {
            ed.set_tool(Tool::Logic);
            ed.set_logic(LogicMode::Stops);
        }),
        cmd!(Icon::Flag, "Place a start point", "Поставить точку старта", "entrypoint spawn старт", "", |_, ed, _| {
            ed.set_tool(Tool::Logic);
            ed.set_logic(LogicMode::Start);
        }),
        cmd!(Icon::Parking, "Car parks", "Парковки", "parking row ряд", "", |_, ed, _| {
            ed.set_tool(Tool::Logic);
            ed.set_logic(LogicMode::Parking);
        }),
        cmd!(Icon::Route, "AI paths", "Пути ИИ", "lanes cars pedestrians полосы машины пешеходы", "", |_, ed, _| {
            ed.set_tool(Tool::Logic);
            ed.set_logic(LogicMode::Paths);
        }),
        cmd!(Icon::Tree, "Plant trees with a brush", "Сажать деревья кистью", "forest plants brush лес растения кисть", "", |_, ed, _| {
            ed.set_tool(Tool::Objects);
            ed.plant_brush = true;
            ed.plant_area = false;
            ed.toast(tr("Pick a tree in the catalogue, then paint", "Выберите дерево в каталоге и ведите кистью"));
        }),
        cmd!(Icon::Tree, "Plant a wood or a park", "Засадить лес или парк", "forest area outline fill лес участок контур заполнить", "", |_, ed, _| {
            ed.set_tool(Tool::Objects);
            ed.plant_brush = true;
            ed.plant_area = true;
            ed.toast(tr("Pick a tree in the catalogue, then click round the area", "Выберите дерево в каталоге и обведите участок кликами"));
        }),
        cmd!(Icon::Roundabout, "Roundabout", "Кольцо", "circle ring круговое движение", "", |_, ed, _| {
            ed.set_tool(Tool::Roads);
            ed.roundabout = true;
            ed.toast(tr("Pick a road type, click the centre, then the ring", "Выберите тип дороги, кликните центр, потом кольцо"));
        }),
        cmd!(Icon::Profile, "Height profile of a road", "Профиль высот дороги", "gradient slope elevation chart уклон высота график", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select a road (double-click: all of it): its properties show its height profile", "Выберите дорогу (двойной клик: всю): в её свойствах профиль высот"));
        }),
        cmd!(Icon::Traffic, "Traffic lights and zebra crossings", "Светофоры и зебры", "junction crossing перекрёсток переход", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select one of openMapper's junctions: its properties have Traffic lights and crossings", "Выберите перекрёсток openMapper: в его свойствах светофоры и переходы"));
        }),
        cmd!(Icon::Link, "Link a signal head to its crossing", "Связать светофор с перекрёстком", "varparent link parent signal head display связь родитель табло головка", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select the signal head (or a display): Linked objects in its properties, then click its crossing", "Выберите головку светофора (или табло): «Связанные объекты» в свойствах, затем щёлкните перекрёсток"));
        }),
        cmd!(Icon::Fence, "Objects along a road", "Объекты вдоль дороги", "lamps fence posts row фонари забор столбы ряд", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select a road, pick an object in the Objects catalogue: Objects along the road in its properties", "Выберите дорогу и объект в каталоге: «Объекты вдоль дороги» в её свойствах"));
        }),
        cmd!(Icon::Cable, "Overhead wire along a track", "Контактный провод вдоль пути", "tram catenary fahrdraht oberleitung трамвай контактная сеть", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select a track (double-click: all of it): Overhead wire under Parallel copy in its properties", "Выберите путь (двойной клик: весь): «Контактный провод» под «Параллельной копией» в свойствах"));
        }),
        cmd!(Icon::Complete, "Complete to", "Достроить до", "join connect close ring loop gap fill splines kerb соединить замкнуть кольцо разрыв сплайны бордюр", "J", |_, ed, _| ed.complete_to()),
        cmd!(Icon::Duplicate, "Parallel copy of a road", "Параллельная копия дороги", "second track carriageway второй путь проезжая часть", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select a road or a chain: Parallel copy in its properties", "Выберите дорогу или цепочку: «Параллельная копия» в свойствах"));
        }),
        cmd!(Icon::Paint, "Paint the ground along a road", "Покрасить землю вдоль дороги", "verge gravel shoulder dirt обочина гравий грунт", "", |_, ed, _| {
            ed.set_tool(Tool::Select);
            ed.toast(tr("Select a road (double-click: all of it): Paint the ground along it in its properties", "Выберите дорогу (двойной клик: всю): «Покрасить землю вдоль» в её свойствах"));
        }),
        cmd!(Icon::Water, "Water, lake, river", "Вода, озеро, река", "sea pond море пруд", "", |_, ed, _| {
            ed.set_tool(Tool::Tiles);
            ed.toast(tr("Click a tile: its water is in the panel; lower the ground under it with the Terrain tool", "Кликните тайл: вода в панели; опустите землю инструментом «Рельеф»"));
        }),
        cmd!(Icon::Slope, "Ramp in the ground", "Пандус в земле", "embankment slope level bed насыпь склон уклон полотно", "", |_, ed, _| {
            ed.set_tool(Tool::Terrain);
            ed.terrain_mode = crate::editor::TerrainMode::Ramp;
        }),
        cmd!(Icon::Terrain, "Height map import or export", "Импорт или экспорт карты высот", "heightmap png world machine gaea", "", |_, ed, _| {
            ed.set_tool(Tool::Terrain);
            ed.toast(tr("Height map: at the end of the Terrain panel", "Карта высот: в конце панели «Рельеф»"));
        }),
        cmd!(Icon::Paint, "Paint by slope and height", "Покраска по уклону и высоте", "rock snow sand auto скалы снег песок авто", "", |_, ed, _| {
            ed.set_tool(Tool::Paint);
            ed.toast(tr("By slope and height: at the end of the Paint panel", "По уклону и высоте: в конце панели «Покраска»"));
        }),
        cmd!(Icon::Sun, "Time of day and season", "Время суток и года", "night winter snow autumn ночь зима снег осень", "", |_, ed, _| {
            ed.toast(tr("View menu: Time of day, Season", "Меню «Вид»: время суток, время года"));
        }),
    ]
}

/// How well `q` (lower case, split into words) finds this command: every word must be in
/// it; a word its name starts with, or one of its name's words, counts most, then one
/// starting any of its words (the other language's name too).
fn score(c: &Command, q: &[String]) -> Option<i32> {
    let name = c.name.to_lowercase();
    let all = format!("{name} {}", c.words.to_lowercase());
    let mut s = 0;
    for w in q {
        if !all.contains(w.as_str()) {
            return None;
        }
        s += if name.starts_with(w.as_str()) {
            4
        } else if name.split(|ch: char| !ch.is_alphanumeric()).any(|n| n.starts_with(w.as_str())) {
            3
        } else if name.contains(w.as_str()) || all.split(|ch: char| !ch.is_alphanumeric()).any(|n| n.starts_with(w.as_str())) {
            2
        } else {
            1
        };
    }
    Some(s)
}

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    query: String,
    chosen: usize,
    focus: bool,
    /// The commands run last (by name), shown first while nothing is typed.
    recent: Vec<&'static str>,
}

impl Palette {
    pub fn show(&mut self) {
        self.open = true;
        self.focus = true;
        self.query.clear();
        self.chosen = 0;
    }

    /// Open with a search typed (`OPENMAPPER_PALETTE`, for checks).
    pub fn show_with(&mut self, q: &str) {
        self.show();
        self.query = q.to_string();
    }

    #[cfg(test)]
    fn found(&self) -> Vec<&'static str> {
        found(&commands(), &self.query, &self.recent).into_iter().map(|c| c.name).collect()
    }
}

fn found<'a>(all: &'a [Command], query: &str, recent: &[&str]) -> Vec<&'a Command> {
    let q: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    if q.is_empty() {
        // (the ones run last first, then the rest as listed)
        let mut v: Vec<&Command> = recent.iter().filter_map(|r| all.iter().find(|c| c.name == *r)).collect();
        v.extend(all.iter().filter(|c| !recent.contains(&c.name)));
        return v;
    }
    let mut v: Vec<(i32, &Command)> = all.iter().filter_map(|c| score(c, &q).map(|s| (s, c))).collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.0));
    v.into_iter().map(|(_, c)| c).collect()
}

/// The search window; a command chosen is run on the interface, the editor or as an action.
pub fn window(ctx: &egui::Context, st: &mut UiState, ed: &mut Editor, actions: &mut Vec<Action>) {
    if !st.palette.open {
        return;
    }
    let all = commands();
    let p = &mut st.palette;
    // (taken before the text field sees them)
    let (down, up, enter, esc) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)));
    let list = found(&all, &p.query, &p.recent);
    if down {
        p.chosen = (p.chosen + 1).min(list.len().saturating_sub(1));
    }
    if up {
        p.chosen = p.chosen.saturating_sub(1);
    }
    let mut run: Option<usize> = enter.then_some(p.chosen);
    let width = 440.0;
    let area = egui::Area::new(egui::Id::new("command palette")).anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 90.0)).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(width);
            let r = ui.add(egui::TextEdit::singleline(&mut p.query).hint_text(tr("What do you want to do?", "Что вы хотите сделать?")).desired_width(width));
            if p.focus {
                r.request_focus();
                p.focus = false;
            }
            if r.changed() {
                p.chosen = 0;
            }
            ui.add_space(4.0);
            if list.is_empty() {
                ui.label(RichText::new(tr("Nothing found", "Ничего не найдено")).italics().color(pal().text_dim));
            }
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for (i, c) in list.iter().enumerate() {
                    let on = i == p.chosen;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
                    if on {
                        ui.painter().rect_filled(rect, 3.0, pal().selection);
                        if down || up {
                            ui.scroll_to_rect(rect, None);
                        }
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, 3.0, pal().hover);
                    }
                    icons::paint(ui.painter(), c.icon, rect.left_center() + Vec2::new(12.0, 0.0), 15.0, if on { pal().selection_text } else { pal().text });
                    ui.painter().text(rect.left_center() + Vec2::new(28.0, 0.0), egui::Align2::LEFT_CENTER, c.name, egui::FontId::proportional(13.5), pal().row_text(on));
                    if !c.key.is_empty() {
                        ui.painter().text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, shown_key(&c.key), egui::FontId::proportional(11.5), pal().text_dim);
                    }
                    if resp.clicked() {
                        run = Some(i);
                    }
                }
            });
        });
    });
    // (a click elsewhere, or Esc, puts it away)
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map(|q| !area.response.rect.contains(q)).unwrap_or(false));
    if esc || outside {
        p.open = false;
    }
    if let Some(c) = run.and_then(|i| list.get(i)) {
        let (f, key_cmd) = (c.run, c.key_cmd);
        let name = c.name;
        p.open = false;
        p.recent.retain(|r| *r != name);
        p.recent.insert(0, name);
        p.recent.truncate(5);
        match key_cmd {
            Some(k) => actions.push(Action::RunCmd(k)),
            None => f(st, ed, actions),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_found_by_their_names_and_words_in_either_language() {
        let mut p = Palette::default();
        p.query = "time".into();
        assert_eq!(p.found()[0], "Time of day and season");
        p.query = "lines".into();
        assert_eq!(p.found()[0], "Lines and timetable…");
        p.query = "расписание".into();
        assert_eq!(p.found()[0], "Lines and timetable…");
        p.query = "gradient".into();
        assert!(p.found().contains(&"Height profile of a road"));
        p.query = "wood".into();
        assert_eq!(p.found()[0], "Plant a wood or a park");
        p.query = "zzz".into();
        assert!(p.found().is_empty());
        // nothing typed: those run last first
        p.query.clear();
        p.recent = vec!["Check map…"];
        assert_eq!(p.found()[0], "Check map…");
        assert_eq!(p.found().len(), commands().len());
    }

    /// What the menus and the keys do is found too (the handles, the mesh, groups, looking
    /// down were only on keys; groups for other maps went by another name), and each once.
    #[test]
    fn every_menu_and_key_command_is_found_once() {
        let mut p = Palette::default();
        for (q, want) in [("move handles", "Move handles"), ("mesh", "Edit the mesh (vertices, edges, faces)"), ("ungroup", "Ungroup"), ("straight down", "Look straight down, north up"), ("other maps", "Toolbox…"), ("reload", "Reload from disk"), ("quit", "Quit"), ("deselect", "Deselect"), ("settings", "Settings…")] {
            p.query = q.into();
            assert!(p.found().contains(&want), "{q}: {:?}", p.found());
        }
        let all = commands();
        let mut names: Vec<&str> = all.iter().map(|c| c.name).collect();
        names.sort();
        let twice: Vec<&&str> = names.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
        assert!(twice.is_empty(), "listed twice: {twice:?}");
    }
}
