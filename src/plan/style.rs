//! How a plan looks: which layers it shows and in what colours, line widths and text sizes,
//! the background, the page and its scale. A few styles come with the editor; the ones a
//! person saves are kept in `~/.openomsi/openmapper_plan_styles.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::tr;
use crate::icons::Icon;

/// A colour with its opacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(c: u32) -> Rgba {
        Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255])
    }

    pub const fn with_alpha(self, a: u8) -> Rgba {
        Rgba([self.0[0], self.0[1], self.0[2], a])
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2])
    }

    pub fn opacity(self) -> f64 {
        self.0[3] as f64 / 255.0
    }

    pub fn visible(self) -> bool {
        self.0[3] > 0
    }
}

/// The parts of the plan, bottom to top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layer {
    Ground,
    Water,
    Green,
    Areas,
    Footways,
    Roads,
    Rails,
    Buildings,
    Trees,
    Wires,
    Lines,
    Grid,
    Stops,
    StopNames,
    StreetNames,
    Legend,
    Scale,
    North,
    Title,
}

/// What a layer is drawn as, and so which of its settings mean anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Filled shapes with an edge: fill, edge colour, edge width.
    Area,
    /// Lines: colour and width.
    Line,
    /// Points: fill, edge, edge width and the dot's size.
    Point,
    /// Words: colour and size, with a halo of the paper's colour.
    Text,
    /// The legend, scale bar, north arrow and title: colour and text size.
    Furniture,
}

impl Layer {
    pub const ALL: [Layer; 19] = [
        Layer::Ground,
        Layer::Water,
        Layer::Green,
        Layer::Areas,
        Layer::Footways,
        Layer::Roads,
        Layer::Rails,
        Layer::Buildings,
        Layer::Trees,
        Layer::Wires,
        Layer::Lines,
        Layer::Grid,
        Layer::Stops,
        Layer::StopNames,
        Layer::StreetNames,
        Layer::Legend,
        Layer::Scale,
        Layer::North,
        Layer::Title,
    ];

    /// Its group's id in the SVG (and the Inkscape layer's name is `name`).
    pub fn id(self) -> &'static str {
        match self {
            Layer::Ground => "painted-ground",
            Layer::Water => "water",
            Layer::Green => "green",
            Layer::Areas => "paved-areas",
            Layer::Footways => "footways",
            Layer::Roads => "roads",
            Layer::Rails => "rails",
            Layer::Buildings => "buildings",
            Layer::Trees => "trees",
            Layer::Wires => "wires",
            Layer::Lines => "lines",
            Layer::Grid => "tile-grid",
            Layer::Stops => "stops",
            Layer::StopNames => "stop-names",
            Layer::StreetNames => "street-names",
            Layer::Legend => "legend",
            Layer::Scale => "scale-bar",
            Layer::North => "north-arrow",
            Layer::Title => "title",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layer::Ground => tr("Painted paving", "Покраска покрытия"),
            Layer::Water => tr("Water", "Вода"),
            Layer::Green => tr("Verges and lawns", "Газоны и обочины"),
            Layer::Areas => tr("Squares and car parks", "Площади и стоянки"),
            Layer::Footways => tr("Pavements and footpaths", "Тротуары и дорожки"),
            Layer::Roads => tr("Carriageways", "Проезжая часть"),
            Layer::Rails => tr("Rail and tram tracks", "Ж/д и трамвайные пути"),
            Layer::Buildings => tr("Buildings", "Здания"),
            Layer::Trees => tr("Trees", "Деревья"),
            Layer::Wires => tr("Tram and trolleybus wires", "Трамвайные и троллейбусные провода"),
            Layer::Lines => tr("Bus lines' ways", "Маршруты линий"),
            Layer::Grid => tr("Tile grid", "Сетка тайлов"),
            Layer::Stops => tr("Stops", "Остановки"),
            Layer::StopNames => tr("Stop names", "Названия остановок"),
            Layer::StreetNames => tr("Street names", "Названия улиц"),
            Layer::Legend => tr("Legend", "Легенда"),
            Layer::Scale => tr("Scale bar", "Масштабная линейка"),
            Layer::North => tr("North arrow", "Стрелка севера"),
            Layer::Title => tr("Title", "Заголовок"),
        }
    }

    /// What the layer holds, for its tooltip.
    pub fn hint(self) -> &'static str {
        match self {
            Layer::Ground => tr("Ground painted with asphalt, cobbles or gravel: the streets and yards some maps paint on the terrain instead of laying roads", "Земля, покрашенная асфальтом, брусчаткой или гравием: улицы и дворы, которые некоторые карты рисуют покраской вместо дорог"),
            Layer::Water => tr("Lakes and rivers: where the ground lies under a tile's water, and splines laid with a water texture", "Озёра и реки: где земля ниже воды тайла, и сплайны с текстурой воды"),
            Layer::Green => tr("The grass strips of roads and objects (verges, central reservations, lawns)", "Травяные полосы дорог и объектов (обочины, разделительные полосы, газоны)"),
            Layer::Areas => tr("Paved ground with no traffic lanes: squares, car parks, yards", "Мощёные места без полос движения: площади, стоянки, дворы"),
            Layer::Footways => tr("Pavements, kerbs and footpaths, as the roads' and objects' profiles lay them", "Тротуары, бордюры и дорожки, как их кладут профили дорог и объектов"),
            Layer::Roads => tr("The carriageways at their real width, from the roads' profiles and the junction and street objects", "Проезжая часть в настоящую ширину: по профилям дорог и объектам перекрёстков и улиц"),
            Layer::Rails => tr("Each track's centre line, where its rail path runs", "Ось каждого пути, где проходит его рельсовый путь"),
            Layer::Buildings => tr("Footprints of the houses: the roofs of the map's objects seen from above", "Контуры домов: крыши объектов карты сверху"),
            Layer::Trees => tr("Each tree as a crown of its size", "Каждое дерево кроной своего размера"),
            Layer::Wires => tr("Overhead wires: wire splines and openOMSI's trolleybus spans", "Контактная сеть: сплайны проводов и пролёты троллейбусной сети openOMSI"),
            Layer::Lines => tr("Each line's way along the roads, in its own colour", "Путь каждой линии по дорогам, своим цветом"),
            Layer::Grid => tr("The edges of the map's tiles", "Границы тайлов карты"),
            Layer::Stops => tr("A dot at every bus stop", "Точка на каждой остановке"),
            Layer::StopNames => tr("Each stop's name, once for the stops on both sides of a road", "Название остановки, один раз на обе стороны дороги"),
            Layer::StreetNames => tr("The names street signs carry, written along their streets", "Названия с табличек улиц, вдоль своих улиц"),
            Layer::Legend => tr("The key of the lines' colours and the layers shown", "Ключ цветов линий и показанных слоёв"),
            Layer::Scale => tr("A bar of a round length and the scale (1:N)", "Линейка круглой длины и масштаб (1:N)"),
            Layer::North => tr("An arrow pointing north", "Стрелка на север"),
            Layer::Title => tr("The map's name above the plan", "Название карты над планом"),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Layer::Ground => Icon::Paint,
            Layer::Water => Icon::Water,
            Layer::Green => Icon::Ground,
            Layer::Areas => Icon::Parking,
            Layer::Footways => Icon::Walk,
            Layer::Roads => Icon::Road,
            Layer::Rails => Icon::Tram,
            Layer::Buildings => Icon::Building,
            Layer::Trees => Icon::Tree,
            Layer::Wires => Icon::Cable,
            Layer::Lines => Icon::Route,
            Layer::Grid => Icon::Tiles,
            Layer::Stops => Icon::Bus,
            Layer::StopNames => Icon::Label,
            Layer::StreetNames => Icon::Signpost,
            Layer::Legend => Icon::Info,
            Layer::Scale => Icon::Line,
            Layer::North => Icon::Up,
            Layer::Title => Icon::TextSize,
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Layer::Ground | Layer::Water | Layer::Green | Layer::Areas | Layer::Footways | Layer::Roads | Layer::Buildings => Kind::Area,
            Layer::Rails | Layer::Wires | Layer::Lines | Layer::Grid => Kind::Line,
            Layer::Trees | Layer::Stops => Kind::Point,
            Layer::StopNames | Layer::StreetNames => Kind::Text,
            Layer::Legend | Layer::Scale | Layer::North | Layer::Title => Kind::Furniture,
        }
    }
}

/// One layer's look. Widths are millimetres on the page, text sizes points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerStyle {
    pub on: bool,
    pub fill: Rgba,
    pub stroke: Rgba,
    /// An area's edge, a line's width, a dot's edge (mm).
    pub width: f32,
    /// A dot's diameter (mm) or a text's size (pt).
    pub size: f32,
}

impl Default for LayerStyle {
    fn default() -> LayerStyle {
        LayerStyle { on: true, fill: Rgba::rgb(0x888888), stroke: Rgba::rgb(0x444444), width: 0.2, size: 8.0 }
    }
}

fn ls(on: bool, fill: u32, stroke: u32, width: f32, size: f32) -> LayerStyle {
    LayerStyle { on, fill: Rgba::rgb(fill), stroke: Rgba::rgb(stroke), width, size }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Background {
    /// Transparent: for putting the plan over something else.
    None,
    /// The paper's colour all over.
    Solid,
    /// The paper's colour, and the map's tiles filled.
    TileFill,
}

impl Background {
    pub const ALL: [Background; 3] = [Background::None, Background::Solid, Background::TileFill];

    pub fn name(self) -> &'static str {
        match self {
            Background::None => tr("None (transparent)", "Нет (прозрачный)"),
            Background::Solid => tr("Solid colour", "Сплошной цвет"),
            Background::TileFill => tr("Tile fill", "Заливка тайлов"),
        }
    }
}

/// What the tile fill covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cover {
    /// Only the tiles the map has.
    Physical,
    /// The whole rectangle around them, gaps and all.
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    /// As big as the area at the scale chosen.
    Fit,
    A4,
    A3,
    A2,
    A1,
    A0,
    Letter,
}

impl Paper {
    pub const ALL: [Paper; 7] = [Paper::Fit, Paper::A4, Paper::A3, Paper::A2, Paper::A1, Paper::A0, Paper::Letter];

    /// Portrait width and height (mm).
    pub fn size(self) -> Option<(f64, f64)> {
        match self {
            Paper::Fit => None,
            Paper::A4 => Some((210.0, 297.0)),
            Paper::A3 => Some((297.0, 420.0)),
            Paper::A2 => Some((420.0, 594.0)),
            Paper::A1 => Some((594.0, 841.0)),
            Paper::A0 => Some((841.0, 1189.0)),
            Paper::Letter => Some((215.9, 279.4)),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Paper::Fit => tr("Fit to the area", "По размеру области"),
            Paper::A4 => "A4",
            Paper::A3 => "A3",
            Paper::A2 => "A2",
            Paper::A1 => "A1",
            Paper::A0 => "A0",
            Paper::Letter => "Letter",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    /// Whichever fits the area better.
    Auto,
    Portrait,
    Landscape,
}

impl Orientation {
    pub const ALL: [Orientation; 3] = [Orientation::Auto, Orientation::Portrait, Orientation::Landscape];

    pub fn name(self) -> &'static str {
        match self {
            Orientation::Auto => tr("Automatic", "Автоматически"),
            Orientation::Portrait => tr("Portrait", "Книжная"),
            Orientation::Landscape => tr("Landscape", "Альбомная"),
        }
    }
}

/// The typefaces offered (the SVG names a family; the picture and the preview use the
/// editor's own font).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Font {
    Sans,
    Serif,
    Condensed,
    Mono,
}

impl Font {
    pub const ALL: [Font; 4] = [Font::Sans, Font::Serif, Font::Condensed, Font::Mono];

    pub fn family(self) -> &'static str {
        match self {
            Font::Sans => "Helvetica, Arial, sans-serif",
            Font::Serif => "Georgia, 'Times New Roman', serif",
            Font::Condensed => "'Arial Narrow', 'Roboto Condensed', sans-serif",
            Font::Mono => "'DejaVu Sans Mono', Menlo, Consolas, monospace",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Font::Sans => tr("Sans serif", "Без засечек"),
            Font::Serif => tr("Serif", "С засечками"),
            Font::Condensed => tr("Condensed", "Узкий"),
            Font::Mono => tr("Monospace", "Моноширинный"),
        }
    }
}

/// A plan's whole look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanStyle {
    pub name: String,
    pub background: Background,
    pub paper: Rgba,
    pub tile_fill: Rgba,
    pub tile_edge: Rgba,
    pub cover: Cover,
    pub layers: Vec<(Layer, LayerStyle)>,
    /// The carriageways' edge is drawn under all of them (no seams where pieces meet).
    pub casing: bool,
    /// The colours the lines take in turn.
    pub line_colours: Vec<Rgba>,
    pub font: Font,
    pub bold_names: bool,
    /// Labels that would cover one already written are left out.
    pub declutter: bool,
    pub page: Paper,
    pub orientation: Orientation,
    /// 1:`scale`; 0 fits the area onto the page (or, at "Fit", 1:5000).
    pub scale: u32,
    pub margin: f32,
    /// The text under the title (the map's name when empty).
    pub title: String,
}

/// Distinct colours for up to twenty lines before they repeat.
pub const LINE_COLOURS: [u32; 20] = [
    0xd7263d, 0x1b78c8, 0x2e933c, 0xf08a24, 0x7b2cbf, 0x0f7173, 0xc2185b, 0x8d6e63, 0xb8a200, 0x00a6d6, 0xe8590c, 0x393b79, 0xff6f91, 0x637939, 0x843c39, 0x9467bd, 0xffb000, 0x37474f, 0xa6761d, 0x5c6bc0,
];

impl Default for PlanStyle {
    fn default() -> PlanStyle {
        detailed()
    }
}

impl PlanStyle {
    pub fn get(&self, l: Layer) -> LayerStyle {
        self.layers.iter().find(|(k, _)| *k == l).map(|(_, s)| *s).unwrap_or_else(|| detailed().layers.iter().find(|(k, _)| *k == l).map(|(_, s)| *s).unwrap_or_default())
    }

    pub fn get_mut(&mut self, l: Layer) -> &mut LayerStyle {
        if !self.layers.iter().any(|(k, _)| *k == l) {
            let s = self.get(l);
            self.layers.push((l, s));
        }
        &mut self.layers.iter_mut().find(|(k, _)| *k == l).unwrap().1
    }

    pub fn on(&self, l: Layer) -> bool {
        self.get(l).on
    }

    /// The colour of the `i`-th line.
    pub fn line_colour(&self, i: usize) -> Rgba {
        if self.line_colours.is_empty() {
            return Rgba::rgb(LINE_COLOURS[i % LINE_COLOURS.len()]);
        }
        self.line_colours[i % self.line_colours.len()]
    }

    /// The colour words and lines are drawn under in (the halo of a label).
    pub fn halo(&self) -> Rgba {
        match self.background {
            Background::None => Rgba::rgb(0xffffff),
            _ => self.paper,
        }
    }
}

fn lines() -> Vec<Rgba> {
    LINE_COLOURS.iter().map(|c| Rgba::rgb(*c)).collect()
}

/// The editor's default: everything a map has, close to how it looks.
pub fn detailed() -> PlanStyle {
    PlanStyle {
        name: tr("Detailed plan", "Подробный план").into(),
        background: Background::TileFill,
        paper: Rgba::rgb(0xf7f6f2),
        tile_fill: Rgba::rgb(0xe4ead6),
        tile_edge: Rgba::rgb(0xd6dccb),
        cover: Cover::Physical,
        layers: vec![
            (Layer::Ground, ls(true, 0xe3e0d8, 0xe3e0d8, 0.0, 0.0)),
            (Layer::Water, ls(true, 0xa9cfe8, 0x7fb1d3, 0.15, 0.0)),
            (Layer::Green, ls(true, 0xc9dcae, 0xc9dcae, 0.0, 0.0)),
            (Layer::Areas, ls(true, 0xe2ded6, 0xc9c4b9, 0.1, 0.0)),
            (Layer::Footways, ls(true, 0xd9d4ca, 0xbdb7aa, 0.0, 0.0)),
            (Layer::Roads, ls(true, 0xffffff, 0x9d9a91, 0.25, 0.0)),
            (Layer::Rails, ls(true, 0x5a5a5a, 0x5a5a5a, 0.35, 0.0)),
            (Layer::Buildings, ls(true, 0xd5c6b4, 0xa89580, 0.12, 0.0)),
            (Layer::Trees, ls(true, 0x9cc27c, 0x7aa35a, 0.05, 1.2)),
            (Layer::Wires, ls(false, 0x8a6d3b, 0x8a6d3b, 0.15, 0.0)),
            (Layer::Lines, ls(true, 0x000000, 0x000000, 1.0, 0.0)),
            (Layer::Grid, ls(false, 0x000000, 0xb9c0aa, 0.15, 6.0)),
            (Layer::Stops, ls(true, 0xffffff, 0x222222, 0.25, 1.6)),
            (Layer::StopNames, ls(true, 0x222222, 0x222222, 0.0, 7.0)),
            (Layer::StreetNames, ls(true, 0x6b6558, 0x6b6558, 0.0, 6.0)),
            (Layer::Legend, ls(true, 0xffffff, 0x222222, 0.2, 8.0)),
            (Layer::Scale, ls(true, 0x222222, 0x222222, 0.3, 7.0)),
            (Layer::North, ls(true, 0x222222, 0x222222, 0.2, 9.0)),
            (Layer::Title, ls(true, 0x222222, 0x222222, 0.0, 18.0)),
        ],
        casing: true,
        line_colours: lines(),
        font: Font::Sans,
        bold_names: false,
        declutter: true,
        page: Paper::Fit,
        orientation: Orientation::Auto,
        scale: 0,
        margin: 10.0,
        title: String::new(),
    }
}

/// The streets as plain grey shapes, no ground or houses: the network at a glance.
pub fn schematic() -> PlanStyle {
    let mut s = detailed();
    s.name = tr("Clean schematic", "Чистая схема").into();
    s.background = Background::Solid;
    s.paper = Rgba::rgb(0xffffff);
    for (l, st) in s.layers.iter_mut() {
        match l {
            Layer::Green | Layer::Buildings | Layer::Trees | Layer::Wires | Layer::Footways | Layer::Areas | Layer::StreetNames => st.on = false,
            Layer::Roads | Layer::Ground => *st = ls(true, 0xb8bcc2, 0xb8bcc2, 0.0, 0.0),
            Layer::Water => *st = ls(true, 0xcfe3f2, 0xcfe3f2, 0.0, 0.0),
            Layer::Rails => *st = ls(true, 0x8a8f96, 0x8a8f96, 0.3, 0.0),
            _ => {}
        }
    }
    s.casing = false;
    s
}

/// The lines in strong colours over a pale town, the stops as white dots with their names.
pub fn transit() -> PlanStyle {
    let mut s = detailed();
    s.name = tr("Transit map", "Схема транспорта").into();
    s.background = Background::Solid;
    s.paper = Rgba::rgb(0xfbfbf8);
    for (l, st) in s.layers.iter_mut() {
        match l {
            Layer::Green => *st = ls(true, 0xe9f0e0, 0xe9f0e0, 0.0, 0.0),
            Layer::Footways | Layer::Areas | Layer::Ground => *st = ls(true, 0xf0efeb, 0xf0efeb, 0.0, 0.0),
            Layer::Roads => *st = ls(true, 0xe4e3df, 0xe4e3df, 0.0, 0.0),
            Layer::Buildings => *st = ls(true, 0xeeebe6, 0xeeebe6, 0.0, 0.0),
            Layer::Trees | Layer::Wires | Layer::StreetNames => st.on = false,
            Layer::Water => *st = ls(true, 0xd7e8f5, 0xd7e8f5, 0.0, 0.0),
            Layer::Rails => *st = ls(true, 0xb5b5b5, 0xb5b5b5, 0.3, 0.0),
            Layer::Lines => *st = ls(true, 0x000000, 0x000000, 2.0, 0.0),
            Layer::Stops => *st = ls(true, 0xffffff, 0x111111, 0.45, 2.6),
            Layer::StopNames => *st = ls(true, 0x111111, 0x111111, 0.0, 8.0),
            _ => {}
        }
    }
    s.casing = false;
    s.bold_names = true;
    s
}

/// White lines on blue, as an engineer's drawing.
pub fn blueprint() -> PlanStyle {
    let mut s = detailed();
    s.name = tr("Blueprint", "Чертёж").into();
    s.background = Background::Solid;
    s.paper = Rgba::rgb(0x1d4e89);
    s.tile_edge = Rgba::rgb(0x4f7db5);
    let line = 0xe8f1ff;
    for (l, st) in s.layers.iter_mut() {
        match l {
            Layer::Water => *st = ls(true, 0x2a5fa0, line, 0.15, 0.0),
            Layer::Green => *st = ls(false, 0x1d4e89, line, 0.1, 0.0),
            Layer::Areas | Layer::Footways | Layer::Ground => *st = LayerStyle { fill: Rgba::rgb(0x1d4e89).with_alpha(0), ..ls(true, 0, line, 0.1, 0.0) },
            Layer::Roads => *st = LayerStyle { fill: Rgba::rgb(0x1d4e89).with_alpha(0), ..ls(true, 0, line, 0.25, 0.0) },
            Layer::Rails => *st = ls(true, line, line, 0.25, 0.0),
            Layer::Buildings => *st = ls(true, 0x2c5f9c, line, 0.15, 0.0),
            Layer::Trees => *st = LayerStyle { fill: Rgba::rgb(0).with_alpha(0), ..ls(true, 0, 0x9ec1ea, 0.1, 1.2) },
            Layer::Wires => *st = ls(true, 0x9ec1ea, 0x9ec1ea, 0.12, 0.0),
            Layer::Grid => *st = ls(true, 0, 0x4f7db5, 0.15, 6.0),
            Layer::Stops => *st = ls(true, 0x1d4e89, line, 0.25, 1.6),
            Layer::StopNames | Layer::StreetNames => *st = ls(true, line, line, 0.0, 6.5),
            Layer::Legend => *st = ls(true, 0x1d4e89, line, 0.2, 8.0),
            Layer::Scale | Layer::North | Layer::Title => st.fill = Rgba::rgb(line),
            _ => {}
        }
        if matches!(l, Layer::Scale | Layer::North | Layer::Title) {
            st.stroke = Rgba::rgb(line);
        }
    }
    s.casing = false;
    s.font = Font::Mono;
    s
}

/// Black and greys on white with little ink: for a printer.
pub fn print() -> PlanStyle {
    let mut s = detailed();
    s.name = tr("Print-friendly", "Для печати").into();
    s.background = Background::Solid;
    s.paper = Rgba::rgb(0xffffff);
    for (l, st) in s.layers.iter_mut() {
        match l {
            Layer::Water => *st = ls(true, 0xe6e6e6, 0x9a9a9a, 0.15, 0.0),
            Layer::Green => st.on = false,
            Layer::Areas | Layer::Footways | Layer::Ground => *st = ls(true, 0xf2f2f2, 0xb0b0b0, 0.08, 0.0),
            Layer::Roads => *st = ls(true, 0xffffff, 0x333333, 0.25, 0.0),
            Layer::Rails => *st = ls(true, 0x333333, 0x333333, 0.3, 0.0),
            Layer::Buildings => *st = ls(true, 0xd0d0d0, 0x707070, 0.12, 0.0),
            Layer::Trees => *st = LayerStyle { fill: Rgba::rgb(0xffffff).with_alpha(0), ..ls(true, 0, 0x8a8a8a, 0.1, 1.2) },
            Layer::Grid => *st = ls(false, 0, 0xc0c0c0, 0.12, 6.0),
            _ => {}
        }
    }
    s.page = Paper::A3;
    s
}

/// The styles that come with the editor.
pub fn presets() -> Vec<PlanStyle> {
    vec![detailed(), schematic(), transit(), blueprint(), print()]
}

fn saved_path() -> PathBuf {
    crate::install::openomsi_data_dir().join("openmapper_plan_styles.json")
}

/// The styles a person saved.
pub fn load_saved() -> Vec<PlanStyle> {
    std::fs::read_to_string(saved_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn store_saved(list: &[PlanStyle]) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(list).map_err(std::io::Error::other)?;
    std::fs::write(saved_path(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_has_every_layer_once() {
        for s in presets() {
            for l in Layer::ALL {
                assert_eq!(s.layers.iter().filter(|(k, _)| *k == l).count(), 1, "{} {:?}", s.name, l);
            }
        }
    }

    #[test]
    fn a_style_written_and_read_is_the_same_and_one_from_before_takes_the_defaults() {
        let s = transit();
        let back: PlanStyle = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        // (a style saved before a setting existed still opens)
        let old: PlanStyle = serde_json::from_str(r#"{"name":"Mine","scale":2000}"#).unwrap();
        assert_eq!(old.scale, 2000);
        assert!(old.get(Layer::Roads).on);
        assert_eq!(old.line_colour(0), Rgba::rgb(LINE_COLOURS[0]));
    }

    #[test]
    fn lines_get_twenty_colours_before_one_comes_again() {
        let s = detailed();
        let c: std::collections::HashSet<Rgba> = (0..20).map(|i| s.line_colour(i)).collect();
        assert_eq!(c.len(), 20);
        assert_eq!(s.line_colour(20), s.line_colour(0));
    }
}
