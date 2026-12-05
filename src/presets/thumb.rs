//! A preset's picture: what it holds drawn from above, north up, fitted into a square. Roads
//! and paths as wide as their profiles with the lane line dashed down a road's middle,
//! objects as their models' outlines turned the way they stand, trees as round crowns. Drawn
//! without the graphics card, so a preset gets its picture wherever it is made (and a test
//! can look at it).

use glam::DVec2;
use omsi_geometry::SplineCurve;
use omsi_map::Tile;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use crate::library::Category;
use crate::selection::turn_point;

/// The picture's side (pixels).
pub const SIZE: u32 = 256;

/// What the picture needs to know of a file: its kind, a spline's half width (m) and an
/// object's outline in its own frame (x right, y ahead), when its model could be read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub category: Option<Category>,
    pub half_width: f64,
    pub outline: Option<(DVec2, DVec2)>,
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

fn spline_colour(c: Option<Category>) -> Color {
    match c {
        Some(Category::Roads) | None => rgb(86, 90, 97),
        Some(Category::Tracks) => rgb(122, 104, 90),
        Some(Category::Paths) => rgb(204, 190, 156),
        Some(Category::Technical) => Color::from_rgba8(40, 170, 205, 200),
        _ => rgb(150, 150, 146),
    }
}

fn object_colour(c: Option<Category>) -> (Color, Color) {
    match c {
        Some(Category::Trees) => (Color::from_rgba8(66, 132, 70, 230), rgb(40, 92, 46)),
        Some(Category::Stops) => (rgb(236, 172, 44), rgb(150, 100, 20)),
        Some(Category::Junctions) => (rgb(96, 100, 106), rgb(60, 62, 66)),
        Some(Category::Technical) => (Color::from_rgba8(40, 170, 205, 200), rgb(20, 110, 140)),
        _ => (rgb(196, 122, 92), rgb(120, 70, 52)),
    }
}

/// A picture as a PNG file's bytes.
pub fn png(img: &image::RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = image::DynamicImage::ImageRgba8(img.clone()).write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

pub fn draw(t: &Tile, look: &dyn Fn(&str, bool) -> Look) -> image::RgbaImage {
    let mut pm = Pixmap::new(SIZE, SIZE).expect("a picture of a fixed size");
    pm.fill(rgb(208, 216, 198));
    // what is drawn, in the world: splines as lines of points with their half widths, objects
    // as outlines
    let mut lines: Vec<(Vec<DVec2>, f64, Option<Category>)> = Vec::new();
    for s in t.splines.iter().filter(|s| !s.deleted) {
        let l = look(&s.file, true);
        let c = SplineCurve::from_map(s, DVec2::ZERO);
        let n = (s.length / 1.0).ceil().clamp(1.0, 120.0) as usize;
        let pts: Vec<DVec2> = (0..=n).map(|i| c.point_at(s.length * i as f64 / n as f64).truncate()).collect();
        lines.push((pts, l.half_width.max(0.3), l.category));
    }
    let mut shapes: Vec<(Vec<DVec2>, Option<Category>, bool)> = Vec::new();
    for o in &t.objects {
        let l = look(&o.file, false);
        let p = DVec2::new(o.pos[0], o.pos[1]);
        let tree = l.category == Some(Category::Trees);
        let (lo, hi) = match l.outline {
            Some(b) if (b.1 - b.0).min_element() > 0.05 => b,
            _ if tree => (DVec2::splat(-2.5), DVec2::splat(2.5)),
            _ => (DVec2::splat(-1.0), DVec2::splat(1.0)),
        };
        let corners = [DVec2::new(lo.x, lo.y), DVec2::new(hi.x, lo.y), DVec2::new(hi.x, hi.y), DVec2::new(lo.x, hi.y)];
        shapes.push((corners.iter().map(|q| p + turn_point(*q, DVec2::ZERO, o.rot[0])).collect(), l.category, tree));
    }
    // fitted, with a margin
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = DVec2::splat(f64::NEG_INFINITY);
    for (pts, hw, _) in &lines {
        for p in pts {
            lo = lo.min(*p - DVec2::splat(*hw));
            hi = hi.max(*p + DVec2::splat(*hw));
        }
    }
    for (pts, _, _) in &shapes {
        for p in pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    if lo.x > hi.x {
        return to_image(&pm);
    }
    let margin = 14.0;
    let span = (hi - lo).max(DVec2::splat(4.0));
    let scale = ((SIZE as f64 - 2.0 * margin) / span.x).min((SIZE as f64 - 2.0 * margin) / span.y).min(24.0);
    let mid = (lo + hi) * 0.5;
    let half = SIZE as f64 * 0.5;
    let px = |p: DVec2| ((half + (p.x - mid.x) * scale) as f32, (half - (p.y - mid.y) * scale) as f32);
    let paint = |c: Color| {
        let mut p = Paint::default();
        p.set_color(c);
        p.anti_alias = true;
        p
    };
    let path_of = |pts: &[DVec2], close: bool| {
        let mut pb = PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = px(*p);
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        if close {
            pb.close();
        }
        pb.finish()
    };
    // splines: what lies lowest first, a road's lane line on it
    let order = |c: Option<Category>| match c {
        Some(Category::Decoration) => 0,
        Some(Category::Paths) => 1,
        Some(Category::Roads) | None => 2,
        Some(Category::Tracks) => 3,
        _ => 4,
    };
    lines.sort_by_key(|l| order(l.2));
    for (pts, hw, cat) in &lines {
        let Some(path) = path_of(pts, false) else { continue };
        let w = (hw * 2.0 * scale).max(1.5) as f32;
        let technical = *cat == Some(Category::Technical);
        let stroke = Stroke { width: if technical { 1.5 } else { w }, line_cap: LineCap::Butt, line_join: LineJoin::Round, dash: if technical { StrokeDash::new(vec![4.0, 3.0], 0.0) } else { None }, ..Default::default() };
        pm.stroke_path(&path, &paint(spline_colour(*cat)), &stroke, Transform::identity(), None);
        if matches!(cat, Some(Category::Roads) | None) && w > 14.0 {
            let dash = Stroke { width: (w * 0.04).max(1.0), dash: StrokeDash::new(vec![6.0, 6.0], 0.0), ..Default::default() };
            pm.stroke_path(&path, &paint(Color::from_rgba8(235, 235, 225, 220)), &dash, Transform::identity(), None);
        }
        if *cat == Some(Category::Tracks) && w > 6.0 {
            let rail = Stroke { width: (w * 0.08).max(1.0), ..Default::default() };
            pm.stroke_path(&path, &paint(rgb(70, 64, 60)), &rail, Transform::identity(), None);
        }
    }
    // objects: plates under the rest, crowns on top
    shapes.sort_by_key(|s| match s.1 {
        Some(Category::Junctions) => 0,
        Some(Category::Trees) => 2,
        _ => 1,
    });
    for (pts, cat, tree) in &shapes {
        let (fill, edge) = object_colour(*cat);
        let path = if *tree {
            let c = (pts[0] + pts[2]) * 0.5;
            let r = ((pts[2] - pts[0]).length() * 0.5 / std::f64::consts::SQRT_2 * scale).max(2.0) as f32;
            let (x, y) = px(c);
            PathBuilder::from_circle(x, y, r)
        } else {
            path_of(pts, true)
        };
        let Some(path) = path else { continue };
        pm.fill_path(&path, &paint(fill), FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(&path, &paint(edge), &Stroke { width: 1.0, ..Default::default() }, Transform::identity(), None);
    }
    to_image(&pm)
}

fn to_image(pm: &Pixmap) -> image::RgbaImage {
    let mut img = image::RgbaImage::new(pm.width(), pm.height());
    for (i, p) in pm.pixels().iter().enumerate() {
        let c = p.demultiply();
        let px: &mut [u8] = img.as_mut();
        px[i * 4..i * 4 + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

/// A picture taken of the view made the preset's: the middle square, made `SIZE` across.
pub fn from_view(img: &image::RgbaImage) -> Vec<u8> {
    let side = img.width().min(img.height());
    let (x, y) = ((img.width() - side) / 2, (img.height() - side) / 2);
    let sq = image::imageops::crop_imm(img, x, y, side, side).to_image();
    let small = image::imageops::resize(&sq, SIZE, SIZE, image::imageops::FilterType::Triangle);
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = image::DynamicImage::ImageRgba8(small).to_rgb8().write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}
