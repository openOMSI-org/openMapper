//! The scene painted as a picture: the PNG export at a chosen resolution, and the window's
//! preview. The words are in the editor's own font (the SVG names the style's).

use glam::DVec2;
use tiny_skia::{FillRule, LineCap, LineJoin, Mask, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use super::scene::{Anchor, Item, Paint, Scene};
use super::style::Rgba;

/// The biggest picture made (pixels along its longer side).
pub const MAX_SIDE: u32 = 14000;

fn colour(c: Rgba) -> tiny_skia::Paint<'static> {
    let mut p = tiny_skia::Paint::default();
    p.set_color_rgba8(c.0[0], c.0[1], c.0[2], c.0[3]);
    p.anti_alias = true;
    p
}

fn rings_path(rings: &[Vec<DVec2>], closed: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for r in rings.iter().filter(|r| r.len() >= 2) {
        pb.move_to(r[0].x as f32, r[0].y as f32);
        for p in &r[1..] {
            pb.line_to(p.x as f32, p.y as f32);
        }
        if closed {
            pb.close();
        }
    }
    pb.finish()
}

struct Painter<'a> {
    px: Pixmap,
    t: Transform,
    mask: Option<&'a Mask>,
}

impl Painter<'_> {
    fn shape(&mut self, path: &tiny_skia::Path, p: &Paint, can_fill: bool) {
        if let (Some(c), true) = (p.fill, can_fill) {
            self.px.fill_path(path, &colour(c), FillRule::Winding, self.t, self.mask);
        }
        if let Some(c) = p.stroke {
            let mut s = Stroke { width: p.width as f32, line_join: LineJoin::Round, line_cap: if can_fill { LineCap::Butt } else { LineCap::Round }, ..Default::default() };
            if !p.dash.is_empty() {
                s.dash = StrokeDash::new(p.dash.iter().map(|v| *v as f32).collect(), 0.0);
            }
            self.px.stroke_path(path, &colour(c), &s, self.t, self.mask);
        }
    }

    fn item(&mut self, it: &Item, layer: &Paint) {
        match it {
            Item::Path { rings, closed, paint } => {
                if let Some(path) = rings_path(rings, *closed) {
                    self.shape(&path, paint.as_ref().unwrap_or(layer), *closed);
                }
            }
            Item::Circle { c, r, paint } => {
                if let Some(path) = PathBuilder::from_circle(c.x as f32, c.y as f32, r.max(0.01) as f32) {
                    self.shape(&path, paint.as_ref().unwrap_or(layer), true);
                }
            }
            Item::Text { at, size, text, anchor, angle, bold, fill, halo } => {
                let Some(font) = crate::osm_map::font() else { return };
                let Some((path, w)) = crate::osm_map::text_path(font, text, *size as f32) else { return };
                let dx = match anchor {
                    Anchor::Start => 0.0,
                    Anchor::Middle => -w * 0.5,
                    Anchor::End => -w,
                };
                let t = self.t.pre_translate(at.x as f32, at.y as f32).pre_rotate(*angle as f32).pre_translate(dx, 0.0);
                if let Some((c, hw)) = halo {
                    let s = Stroke { width: *hw as f32 * 2.0, line_join: LineJoin::Round, ..Default::default() };
                    self.px.stroke_path(&path, &colour(*c), &s, t, self.mask);
                }
                if *bold {
                    let s = Stroke { width: *size as f32 * 0.05, line_join: LineJoin::Round, ..Default::default() };
                    self.px.stroke_path(&path, &colour(*fill), &s, t, self.mask);
                }
                self.px.fill_path(&path, &colour(*fill), FillRule::Winding, t, self.mask);
            }
        }
    }
}

/// The page at `px_per_mm` pixels a millimetre (made smaller to stay within `MAX_SIDE`).
pub fn render(sc: &Scene, px_per_mm: f64) -> Option<Pixmap> {
    let k = px_per_mm.min(MAX_SIDE as f64 / sc.w.max(sc.h));
    let (w, h) = ((sc.w * k).ceil().max(1.0) as u32, (sc.h * k).ceil().max(1.0) as u32);
    let mut px = Pixmap::new(w, h)?;
    let t = Transform::from_scale(k as f32, k as f32);
    if let Some(p) = sc.paper {
        px.fill(tiny_skia::Color::from_rgba8(p.0[0], p.0[1], p.0[2], p.0[3]));
    }
    let mut mask = Mask::new(w, h)?;
    for r in &sc.clip {
        if let Some(rect) = tiny_skia::Rect::from_xywh(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32) {
            mask.fill_path(&PathBuilder::from_rect(rect), FillRule::Winding, false, t);
        }
    }
    let mut p = Painter { px, t, mask: None };
    for l in &sc.layers {
        p.mask = l.clipped.then_some(&mask);
        if let Some(under) = &l.under {
            for it in &l.items {
                p.item(it, under);
            }
        }
        for it in &l.items {
            p.item(it, &l.paint);
        }
    }
    Some(p.px)
}

/// The page as a PNG file at `dpi` dots an inch.
pub fn png(sc: &Scene, dpi: f64) -> Result<Vec<u8>, String> {
    let px = render(sc, dpi / 25.4).ok_or_else(|| "the picture is too big".to_string())?;
    let rgba: Vec<u8> = px.pixels().iter().flat_map(|c| {
        let c = c.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect();
    let img = image::RgbaImage::from_raw(px.width(), px.height(), rgba).ok_or("the picture is too big")?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::scene::{compose, tests::sample, Area};
    use crate::plan::style;

    #[test]
    fn the_picture_shows_the_road_where_the_plan_has_it() {
        let d = sample();
        let mut st = style::detailed();
        st.casing = false;
        // (the legend would lie over the road)
        for l in [crate::plan::style::Layer::Lines, crate::plan::style::Layer::Legend] {
            st.get_mut(l).on = false;
        }
        st.get_mut(crate::plan::style::Layer::Roads).fill = Rgba::rgb(0xff0000);
        let sc = compose(&d, &st, &Area::Whole);
        let px = render(&sc, 2.0).unwrap();
        // (the road strip runs from x 10 to 290 at y 100 to 110: its middle is red)
        let q = sc.to_page(DVec2::new(150.0, 105.0)) * 2.0;
        let c = px.pixel(q.x as u32, q.y as u32).unwrap();
        assert!(c.red() > 200 && c.green() < 60, "{c:?}");
        let bytes = png(&sc, 96.0).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
    }
}
