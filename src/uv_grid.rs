//! A UV test grid as Blender's "Color Grid", and a UV layout as Blender's "Export UV Layout":
//! the picture a custom shape wears until it has a texture of its own (cells of their own
//! colour, each named by its column and row, A1 in the corner where U and V start, arrows along
//! U and V), so that stretching, turning, mirroring and seams show at a glance; and the shape's
//! triangles drawn where they lie on the texture, to paint a texture over in any image editor.

use glam::Vec2;
use image::RgbaImage;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// The sizes the grid and the layout are made at (power-of-two pictures, as the game wants).
pub const SIZES: [u32; 5] = [256, 512, 1024, 2048, 4096];

/// The size a power of two in `SIZES`, the nearest one for any other.
pub fn size_of(want: u32) -> u32 {
    SIZES.iter().copied().min_by_key(|s| (*s as i64 - want as i64).abs()).unwrap_or(512)
}

/// How many cells along each side: eight (A1 to H8), sixteen on the big pictures.
pub fn cells_of(size: u32) -> u32 {
    if size >= 2048 { 16 } else { 8 }
}

/// The cell's name: its column's letter (along U) and its row's number (along V, 1 at V 0).
pub fn cell_name(col: u32, row: u32) -> String {
    format!("{}{}", char::from(b'A' + col.min(25) as u8), row + 1)
}

/// A cell's colour: the hue runs along U, the lightness down V, so no two cells are alike.
pub fn cell_color(col: u32, row: u32, cells: u32) -> [u8; 3] {
    let h = col as f32 / cells as f32;
    let l = 0.34 + 0.36 * row as f32 / (cells - 1).max(1) as f32;
    hsl(h, 0.62, l)
}

fn hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8]
}

fn paint(rgb: [u8; 3], a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(rgb[0], rgb[1], rgb[2], a));
    p.anti_alias = true;
    p
}

fn to_image(pm: &Pixmap) -> RgbaImage {
    let mut img = RgbaImage::new(pm.width(), pm.height());
    for (px, out) in pm.pixels().iter().zip(img.pixels_mut()) {
        let c = px.demultiply();
        *out = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

fn from_image(img: &RgbaImage) -> Option<Pixmap> {
    let mut pm = Pixmap::new(img.width(), img.height())?;
    for (px, inp) in pm.pixels_mut().iter_mut().zip(img.pixels()) {
        *px = tiny_skia::ColorU8::from_rgba(inp[0], inp[1], inp[2], inp[3]).premultiply();
    }
    Some(pm)
}

/// A text written at (x, y) (its middle), `px` high, light with a dark edge.
fn label(pm: &mut Pixmap, text: &str, x: f32, y: f32, px: f32) {
    let Some(f) = crate::osm_map::font() else { return };
    let Some((path, w)) = crate::osm_map::text_path(f, text, px) else { return };
    let at = Transform::from_translate(x - w / 2.0, y + px * 0.36);
    let edge = Stroke { width: (px * 0.16).max(1.0), ..Default::default() };
    pm.stroke_path(&path, &paint([16, 16, 20], 255), &edge, at, None);
    pm.fill_path(&path, &paint([255, 255, 255], 255), FillRule::Winding, at, None);
}

/// An arrow from `a` to `b` (pixels), `w` wide.
fn arrow(pm: &mut Pixmap, a: (f32, f32), b: (f32, f32), w: f32, rgb: [u8; 3]) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let head = w * 3.0;
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0 - ux * head, b.1 - uy * head);
    let Some(shaft) = pb.finish() else { return };
    let stroke = Stroke { width: w, ..Default::default() };
    let edge = Stroke { width: w + 2.0, ..Default::default() };
    let mut pb = PathBuilder::new();
    pb.move_to(b.0, b.1);
    pb.line_to(b.0 - ux * head - uy * head * 0.6, b.1 - uy * head + ux * head * 0.6);
    pb.line_to(b.0 - ux * head + uy * head * 0.6, b.1 - uy * head - ux * head * 0.6);
    pb.close();
    let Some(tip) = pb.finish() else { return };
    pm.stroke_path(&shaft, &paint([16, 16, 20], 255), &edge, Transform::identity(), None);
    pm.stroke_path(&tip, &paint([16, 16, 20], 255), &Stroke { width: 2.0, ..Default::default() }, Transform::identity(), None);
    pm.stroke_path(&shaft, &paint(rgb, 255), &stroke, Transform::identity(), None);
    pm.fill_path(&tip, &paint(rgb, 255), FillRule::Winding, Transform::identity(), None);
}

/// The UV test grid, `size` pixels square (a power of two: the nearest of `SIZES`). V runs
/// down the picture, as the game reads a texture: row 1 is at the top, where V is 0.
pub fn grid(size: u32) -> RgbaImage {
    let size = size_of(size);
    let cells = cells_of(size);
    let Some(mut pm) = Pixmap::new(size, size) else { return RgbaImage::new(size, size) };
    let cell = size as f32 / cells as f32;
    // (each cell its colour, and a checker of quarters in it, lighter and darker, so that a
    // stretch shows inside a cell as well as across them)
    for row in 0..cells {
        for col in 0..cells {
            let base = cell_color(col, row, cells);
            let (x0, y0) = (col as f32 * cell, row as f32 * cell);
            if let Some(r) = Rect::from_xywh(x0, y0, cell, cell) {
                pm.fill_rect(r, &paint(base, 255), Transform::identity(), None);
            }
            let q = cell / 4.0;
            let light = base.map(|c| (c as f32 * 1.16).min(255.0) as u8);
            for j in 0..4 {
                for i in 0..4 {
                    if (i + j) % 2 == 1
                        && let Some(r) = Rect::from_xywh(x0 + i as f32 * q, y0 + j as f32 * q, q, q)
                    {
                        pm.fill_rect(r, &paint(light, 255), Transform::identity(), None);
                    }
                }
            }
        }
    }
    // (the cells' edges, and the picture's own a little wider)
    let line = (size as f32 / 512.0).max(1.0);
    for k in 0..=cells {
        let t = (k as f32 * cell).clamp(line / 2.0, size as f32 - line / 2.0);
        let w = if k == 0 || k == cells { line * 3.0 } else { line };
        for r in [Rect::from_xywh(t - w / 2.0, 0.0, w, size as f32), Rect::from_xywh(0.0, t - w / 2.0, size as f32, w)].into_iter().flatten() {
            pm.fill_rect(r, &paint([20, 20, 24], 255), Transform::identity(), None);
        }
    }
    for row in 0..cells {
        for col in 0..cells {
            label(&mut pm, &cell_name(col, row), (col as f32 + 0.5) * cell, (row as f32 + 0.5) * cell, cell * 0.3);
        }
    }
    // (where U and V start, and the ways they run: a white corner, U to the right, V down)
    let c = cell * 0.16;
    if let Some(r) = Rect::from_xywh(line * 1.5, line * 1.5, c, c) {
        pm.fill_rect(r, &paint([255, 255, 255], 255), Transform::identity(), None);
    }
    let w = (cell * 0.035).max(1.5);
    arrow(&mut pm, (cell * 0.3, cell * 0.12), (cell * 0.92, cell * 0.12), w, [255, 90, 80]);
    label(&mut pm, "U", cell * 0.62, cell * 0.25, cell * 0.14);
    arrow(&mut pm, (cell * 0.12, cell * 0.3), (cell * 0.12, cell * 0.92), w, [90, 230, 110]);
    label(&mut pm, "V", cell * 0.23, cell * 0.62, cell * 0.14);
    to_image(&pm)
}

/// The rainbow a custom shape shows without a texture: the hue going round once along U
/// (`width` pixels), the same down V (`height`).
pub fn rainbow(width: u32, height: u32) -> RgbaImage {
    let (w, h) = (width.max(8), height.max(1));
    RgbaImage::from_fn(w, h, |x, _| {
        let c = hsl(x as f32 / w as f32, 0.9, 0.55);
        image::Rgba([c[0], c[1], c[2], 255])
    })
}

/// Where a texture coordinate is on a picture `size` pixels square.
pub fn uv_px(uv: Vec2, size: u32) -> (f32, f32) {
    (uv.x * size as f32, uv.y * size as f32)
}

/// The triangles (in texture coordinates) drawn as they lie on the texture, `size` pixels
/// square: their edges, and their insides lightly filled; over `under` (the grid, or a
/// texture) when given, else on a clear ground. What lies outside 0..1 is outside the picture.
pub fn layout(tris: &[[Vec2; 3]], size: u32, under: Option<&RgbaImage>) -> RgbaImage {
    let size = size.max(16);
    let mut pm = under.filter(|u| u.width() == size && u.height() == size).and_then(from_image).or_else(|| Pixmap::new(size, size)).expect("a picture of that size");
    let mut fill = PathBuilder::new();
    for t in tris {
        let p = t.map(|uv| uv_px(uv, size));
        fill.move_to(p[0].0, p[0].1);
        fill.line_to(p[1].0, p[1].1);
        fill.line_to(p[2].0, p[2].1);
        fill.close();
    }
    let Some(path) = fill.finish() else { return to_image(&pm) };
    pm.fill_path(&path, &paint([255, 255, 255], 46), FillRule::Winding, Transform::identity(), None);
    let w = (size as f32 / 640.0).max(1.0);
    pm.stroke_path(&path, &paint([0, 0, 0], 200), &Stroke { width: w * 3.0, ..Default::default() }, Transform::identity(), None);
    pm.stroke_path(&path, &paint([255, 255, 255], 255), &Stroke { width: w, ..Default::default() }, Transform::identity(), None);
    to_image(&pm)
}

/// The same layout as an SVG drawing (`size` units square, V down).
pub fn layout_svg(tris: &[[Vec2; 3]], size: u32) -> String {
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\" viewBox=\"0 0 {size} {size}\">\n<g fill=\"#ffffff\" fill-opacity=\"0.18\" stroke=\"#000000\" stroke-width=\"1\" stroke-linejoin=\"round\">\n");
    for t in tris {
        let p = t.map(|uv| uv_px(uv, size));
        s.push_str(&format!("<polygon points=\"{:.3},{:.3} {:.3},{:.3} {:.3},{:.3}\"/>\n", p[0].0, p[0].1, p[1].0, p[1].1, p[2].0, p[2].1));
    }
    s.push_str("</g>\n</svg>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean(img: &RgbaImage, x0: u32, y0: u32, w: u32) -> [f32; 3] {
        let mut sum = [0.0f32; 3];
        for y in y0..y0 + w {
            for x in x0..x0 + w {
                let p = img.get_pixel(x, y).0;
                for k in 0..3 {
                    sum[k] += p[k] as f32;
                }
            }
        }
        sum.map(|s| s / (w * w) as f32)
    }

    #[test]
    fn the_grid_is_a_power_of_two_of_named_cells_each_its_own_colour() {
        for want in [300, 512, 2048] {
            let img = grid(want);
            assert!(img.width().is_power_of_two() && img.width() == img.height(), "{want}: {}", img.width());
        }
        let img = grid(512);
        assert_eq!(img.width(), 512);
        assert_eq!(cells_of(512), 8);
        assert_eq!(cell_name(0, 0), "A1");
        assert_eq!(cell_name(7, 7), "H8");
        // (no two cells alike: their colours, sampled away from the label and the edges)
        let cell = 512 / 8;
        let mut seen: Vec<[f32; 3]> = Vec::new();
        for row in 0..8 {
            for col in 0..8 {
                let m = mean(&img, col * cell + cell / 2 + 10, row * cell + cell - 14, 8);
                assert!(seen.iter().all(|s| (0..3).map(|k| (s[k] - m[k]).abs()).sum::<f32>() > 12.0), "cell {} like another: {m:?}", cell_name(col, row));
                seen.push(m);
            }
        }
    }

    #[test]
    fn the_grid_names_its_cells_and_marks_where_u_and_v_start() {
        let img = grid(512);
        let cell = 64;
        // (a label in the middle of each cell: white letters, near no white elsewhere)
        for (col, row) in [(0, 0), (3, 5), (7, 7)] {
            let white = (0..20).flat_map(|dy| (0..30).map(move |dx| (dx, dy))).filter(|(dx, dy)| img.get_pixel(col * cell + cell / 2 - 15 + dx, row * cell + cell / 2 - 10 + dy).0[..3].iter().all(|c| *c > 235)).count();
            assert!(white > 8, "no label in {}: {white}", cell_name(col, row));
        }
        // (the white corner at U 0, V 0; the arrow along U is red, the one along V green)
        assert_eq!(img.get_pixel(6, 6).0, [255, 255, 255, 255]);
        let u = img.get_pixel(cell * 6 / 10, cell * 12 / 100).0;
        assert!(u[0] > 200 && u[1] < 140, "{u:?}");
        let v = img.get_pixel(cell * 12 / 100, cell * 6 / 10).0;
        assert!(v[1] > 200 && v[0] < 140, "{v:?}");
        // (the hue runs along U, the lightness down V)
        let l = |p: [f32; 3]| p.iter().sum::<f32>();
        assert!(l(mean(&img, 7 * cell + 40, 7 * cell + 50, 6)) > l(mean(&img, 7 * cell + 40, 50, 6)));
    }

    #[test]
    fn the_rainbow_goes_round_the_hues_once_along_u() {
        let img = rainbow(256, 32);
        assert_eq!((img.width(), img.height()), (256, 32));
        let at = |x: u32| img.get_pixel(x, 5).0;
        // (red at 0, green a third on, blue two thirds, and back towards red at the end)
        assert!(at(0)[0] > 200 && at(0)[1] < 60);
        assert!(at(85)[1] > 200 && at(85)[0] < 60, "{:?}", at(85));
        assert!(at(170)[2] > 200 && at(170)[1] < 60, "{:?}", at(170));
        assert!(at(250)[0] > 200);
        assert_eq!(img.get_pixel(40, 0), img.get_pixel(40, 31), "the same down V");
    }

    #[test]
    fn the_layout_draws_the_triangles_where_their_uvs_are() {
        let tris = [[Vec2::new(0.1, 0.1), Vec2::new(0.9, 0.1), Vec2::new(0.1, 0.9)]];
        let img = layout(&tris, 256, None);
        assert_eq!((img.width(), img.height()), (256, 256));
        // (an edge where the corners are, the inside lightly filled, the outside clear)
        let edge = (23..=28).map(|y| img.get_pixel(128, y).0).max_by_key(|p| p[0] as u32 * p[3] as u32).unwrap();
        assert!(edge[3] > 200 && edge[0] > 200, "{edge:?}");
        let inside = img.get_pixel(70, 70).0;
        assert!(inside[3] > 20 && inside[3] < 120, "{inside:?}");
        assert_eq!(img.get_pixel(220, 220).0[3], 0);
        // (over the grid, the grid shows round it)
        let g = grid(256);
        let over = layout(&tris, 256, Some(&g));
        assert_eq!(over.get_pixel(220, 220), g.get_pixel(220, 220));
        let svg = layout_svg(&tris, 256);
        assert_eq!(svg.matches("<polygon").count(), 1);
        assert!(svg.contains("25.600,25.600 230.400,25.600 25.600,230.400"), "{svg}");
    }

    /// `OPENMAPPER_GRID_OUT=<folder> cargo test uv_grid -- --ignored`: the grid and a layout over
    /// it written there, to be looked at.
    #[test]
    #[ignore]
    fn write_the_pictures() {
        let Ok(dir) = std::env::var("OPENMAPPER_GRID_OUT") else { return };
        let dir = std::path::PathBuf::from(dir);
        grid(1024).save(dir.join("uvgrid_1024.png")).unwrap();
        grid(2048).save(dir.join("uvgrid_2048.png")).unwrap();
        let tris = [[Vec2::new(0.05, 0.05), Vec2::new(0.95, 0.1), Vec2::new(0.1, 0.8)], [Vec2::new(0.95, 0.1), Vec2::new(0.9, 0.95), Vec2::new(0.1, 0.8)]];
        layout(&tris, 1024, Some(&grid(1024))).save(dir.join("layout_1024.png")).unwrap();
    }
}
