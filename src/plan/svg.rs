//! The scene as an SVG file: the page in millimetres, each layer a group with an id that
//! Inkscape opens as a layer (and Illustrator as one), the shapes as compact paths.

use std::fmt::Write as _;

use glam::DVec2;

use super::scene::{Anchor, Item, Paint, SLayer, Scene};

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A number to a hundredth of a millimetre, without the zeros it does not need.
fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 {
        return "0".into();
    }
    let s = format!("{r:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.strip_prefix("0.").map(|t| format!(".{t}")).or_else(|| s.strip_prefix("-0.").map(|t| format!("-.{t}"))).unwrap_or_else(|| s.to_string())
}

/// Rings as path data: each from its first point by steps (`l`), the steps taken between the
/// rounded points, so nothing creeps.
pub fn path_d(rings: &[Vec<DVec2>], closed: bool) -> String {
    let mut d = String::new();
    let q = |v: f64| (v * 100.0).round() / 100.0;
    for r in rings.iter().filter(|r| r.len() >= 2) {
        let mut last = DVec2::new(q(r[0].x), q(r[0].y));
        let _ = write!(d, "M{} {}", num(last.x), num(last.y));
        let mut first = true;
        for p in &r[1..] {
            let p = DVec2::new(q(p.x), q(p.y));
            let s = p - last;
            if s.x == 0.0 && s.y == 0.0 {
                continue;
            }
            let (x, y) = (num(s.x), num(s.y));
            // (a minus sign is a separator of its own)
            let _ = write!(d, "{}{x}{}{y}", if first { "l" } else if x.starts_with('-') { "" } else { " " }, if y.starts_with('-') { "" } else { " " });
            first = false;
            last = p;
        }
        if closed {
            d.push('z');
        }
    }
    d
}

fn paint_attrs(p: &Paint, closed_default: bool) -> String {
    let mut s = String::new();
    match p.fill {
        Some(c) => {
            let _ = write!(s, r#" fill="{}""#, c.hex());
            if c.0[3] < 255 {
                let _ = write!(s, r#" fill-opacity="{}""#, num(c.opacity()));
            }
        }
        None => s.push_str(r#" fill="none""#),
    }
    if let Some(c) = p.stroke {
        let _ = write!(s, r#" stroke="{}" stroke-width="{}""#, c.hex(), num(p.width));
        if c.0[3] < 255 {
            let _ = write!(s, r#" stroke-opacity="{}""#, num(c.opacity()));
        }
        s.push_str(if closed_default { r#" stroke-linejoin="round""# } else { r#" stroke-linejoin="round" stroke-linecap="round""# });
        if !p.dash.is_empty() {
            let _ = write!(s, r#" stroke-dasharray="{}""#, p.dash.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" "));
        }
    } else if !closed_default {
        s.push_str(r#" stroke="none""#);
    }
    s
}

fn item(s: &mut String, it: &Item) {
    match it {
        Item::Path { rings, closed, paint } => {
            let d = path_d(rings, *closed);
            if d.is_empty() {
                return;
            }
            let _ = write!(s, r#"<path d="{d}"{}/>"#, paint.as_ref().map(|p| paint_attrs(p, *closed)).unwrap_or_default());
        }
        Item::Circle { c, r, paint } => {
            let _ = write!(s, r#"<circle cx="{}" cy="{}" r="{}"{}/>"#, num(c.x), num(c.y), num(*r), paint.as_ref().map(|p| paint_attrs(p, true)).unwrap_or_default());
        }
        Item::Text { at, size, text, anchor, angle, bold, fill, halo } => {
            let anchor = match anchor {
                Anchor::Start => "",
                Anchor::Middle => r#" text-anchor="middle""#,
                Anchor::End => r#" text-anchor="end""#,
            };
            let rot = if angle.abs() > 0.01 { format!(r#" transform="rotate({} {} {})""#, num(*angle), num(at.x), num(at.y)) } else { String::new() };
            let halo = halo.map(|(c, w)| format!(r#" stroke="{}" stroke-width="{}" stroke-linejoin="round" paint-order="stroke""#, c.hex(), num(w))).unwrap_or_default();
            let opacity = if fill.0[3] < 255 { format!(r#" fill-opacity="{}""#, num(fill.opacity())) } else { String::new() };
            let _ = write!(s, r#"<text x="{}" y="{}" font-size="{}"{}{anchor} fill="{}"{opacity}{halo}{rot}>{}</text>"#, num(at.x), num(at.y), num(*size), if *bold { r#" font-weight="bold""# } else { "" }, fill.hex(), esc(text));
        }
    }
}

fn layer(s: &mut String, l: &SLayer) {
    let clip = if l.clipped { r#" clip-path="url(#map-frame)""# } else { "" };
    let closed = l.items.iter().all(|i| !matches!(i, Item::Path { closed: false, .. }));
    let _ = write!(s, r#"<g id="{}" inkscape:groupmode="layer" inkscape:label="{}"{clip}"#, l.id, esc(&l.label));
    match &l.under {
        Some(under) => {
            // (the shapes once, drawn twice: the edge under all of them, then their fill)
            let _ = writeln!(s, ">");
            let _ = write!(s, r#"<defs><g id="{}-shapes">"#, l.id);
            for it in &l.items {
                item(s, it);
            }
            let _ = writeln!(s, "</g></defs>");
            let _ = writeln!(s, r##"<use href="#{0}-shapes" xlink:href="#{0}-shapes"{1}/>"##, l.id, paint_attrs(under, true));
            let _ = writeln!(s, r##"<use href="#{0}-shapes" xlink:href="#{0}-shapes"{1}/>"##, l.id, paint_attrs(&l.paint, true));
        }
        None => {
            let _ = writeln!(s, "{}>", paint_attrs(&l.paint, closed));
            for it in &l.items {
                item(s, it);
                s.push('\n');
            }
        }
    }
    s.push_str("</g>\n");
}

pub fn write(sc: &Scene) -> String {
    let mut s = String::new();
    let _ = writeln!(s, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="{0}mm" height="{1}mm" viewBox="0 0 {0} {1}" font-family="{2}">"#,
        num(sc.w),
        num(sc.h),
        esc(&sc.font)
    );
    let _ = writeln!(s, "<title>{}</title>", esc(&sc.title));
    s.push_str(r#"<defs><clipPath id="map-frame">"#);
    for r in &sc.clip {
        let _ = write!(s, r#"<rect x="{}" y="{}" width="{}" height="{}"/>"#, num(r[0]), num(r[1]), num(r[2]), num(r[3]));
    }
    s.push_str("</clipPath></defs>\n");
    if let Some(p) = sc.paper {
        let _ = writeln!(s, r#"<rect id="background" width="100%" height="100%"{}/>"#, paint_attrs(&Paint::fill(p), true));
    }
    for l in &sc.layers {
        layer(&mut s, l);
    }
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::scene::{compose, tests::sample, Area};
    use crate::plan::style;

    #[test]
    fn numbers_are_short_and_paths_step_between_rounded_points() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(0.25), ".25");
        assert_eq!(num(-0.5), "-.5");
        assert_eq!(num(12.3456), "12.35");
        assert_eq!(num(-0.001), "0");
        let d = path_d(&[vec![DVec2::new(1.0, 1.0), DVec2::new(2.004, 1.0), DVec2::new(2.0, 0.5), DVec2::new(1.0, 1.0)]], true);
        assert_eq!(d, "M1 1l1 0 0-.5-1 .5z");
    }

    #[test]
    fn every_layer_is_a_named_group_and_the_text_is_escaped() {
        let st = style::detailed();
        let s = write(&compose(&sample(), &st, &Area::Whole));
        assert!(s.contains(r#"<svg xmlns="http://www.w3.org/2000/svg""#) && s.trim_end().ends_with("</svg>"));
        for id in ["tiles", "water", "roads", "buildings", "lines", "stops", "stop-names", "street-names", "legend", "scale-bar", "north-arrow", "title"] {
            assert!(s.contains(&format!(r#"<g id="{id}" inkscape:groupmode="layer""#)), "{id}");
        }
        // (the roads' edge drawn once under all of them)
        assert!(s.contains(r##"<use href="#roads-shapes""##));
        assert_eq!(s.matches("Rathaus &lt;Mitte&gt;").count(), 1);
        assert!(s.contains("Town &amp; Country"));
        assert!(s.contains(r#"width="#) && s.contains("mm\""));
        // it is well formed: the SVG reader takes it
        let tree = usvg::Tree::from_str(&s, &usvg::Options::default());
        assert!(tree.is_ok(), "{:?}", tree.err());
    }
}
