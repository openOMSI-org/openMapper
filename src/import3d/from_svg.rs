//! An `.svg` drawing made into a mesh: its shapes filled (holes kept, by the drawing's own fill
//! rule) and its lines stroked, each colour a material, flat or extruded, lying on the ground
//! or standing up as a sign. Text is not read (fonts would be needed): it is to be turned into
//! paths in the drawing program first.

use std::path::Path;
use std::sync::Arc;

use glam::{Vec2, Vec3};
use lyon_tessellation::math::point;
use lyon_tessellation::path::Path as LyonPath;
use lyon_tessellation::{BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions, StrokeTessellator, StrokeVertex, VertexBuffers};

use super::options::{DrawingMode, DrawingOptions};
use super::scene::{Kind, Mat, Piece, Scene};
use crate::i18n::tr;

pub struct Stroke {
    pub color: [f32; 4],
    pub width: f32,
    pub join: LineJoin,
    pub cap: LineCap,
}

/// A path of the drawing, in its own units (y down), transforms applied.
pub struct Shape {
    pub path: LyonPath,
    pub fill: Option<([f32; 4], FillRule)>,
    pub stroke: Option<Stroke>,
}

pub struct Drawing {
    pub shapes: Vec<Shape>,
    /// What is drawn: from `min` to `max` in the drawing's units.
    pub min: Vec2,
    pub max: Vec2,
}

impl Drawing {
    pub fn size(&self) -> Vec2 {
        (self.max - self.min).max(Vec2::splat(1e-6))
    }
}

pub fn load(path: &Path) -> anyhow::Result<Scene> {
    let bytes = std::fs::read(path)?;
    let mut scene = Scene::new(Kind::Model);
    let d = parse(&bytes, &mut scene.warnings)?;
    scene.kind = Kind::Drawing(Arc::new(d));
    Ok(scene)
}

pub fn parse(bytes: &[u8], warnings: &mut Vec<String>) -> anyhow::Result<Drawing> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(|e| anyhow::anyhow!("SVG: {e}"))?;
    let mut d = Drawing { shapes: Vec::new(), min: Vec2::splat(f32::MAX), max: Vec2::splat(f32::MIN) };
    let mut skipped_images = false;
    walk(tree.root(), 1.0, &mut d, &mut skipped_images);
    let text = String::from_utf8_lossy(bytes);
    if text.contains("<text") {
        warnings.push(tr("Its text is left out: turn it into paths (outlines) in the drawing program", "Текст пропущен: переведите его в кривые (контуры) в графическом редакторе").to_string());
    }
    if skipped_images {
        warnings.push(tr("Pictures inside the drawing are left out", "Картинки внутри рисунка пропущены").to_string());
    }
    if d.shapes.is_empty() || d.min.x > d.max.x {
        anyhow::bail!("{}", tr("The drawing has no filled shapes or lines", "В рисунке нет залитых фигур или линий"));
    }
    Ok(d)
}

fn colour_of(paint: &usvg::Paint, opacity: f32) -> [f32; 4] {
    let c = |c: usvg::Color| [c.red as f32 / 255.0, c.green as f32 / 255.0, c.blue as f32 / 255.0];
    // (a gradient: the mean of its stops; a pattern: grey)
    let (rgb, a) = match paint {
        usvg::Paint::Color(x) => (c(*x), 1.0),
        usvg::Paint::LinearGradient(g) => mean(g.stops()),
        usvg::Paint::RadialGradient(g) => mean(g.stops()),
        usvg::Paint::Pattern(_) => ([0.5; 3], 1.0),
    };
    [rgb[0], rgb[1], rgb[2], (a * opacity).clamp(0.0, 1.0)]
}

fn mean(stops: &[usvg::Stop]) -> ([f32; 3], f32) {
    if stops.is_empty() {
        return ([0.5; 3], 1.0);
    }
    let n = stops.len() as f32;
    let mut s = [0.0f32; 4];
    for st in stops {
        let c = st.color();
        s[0] += c.red as f32 / 255.0;
        s[1] += c.green as f32 / 255.0;
        s[2] += c.blue as f32 / 255.0;
        s[3] += st.opacity().get();
    }
    ([s[0] / n, s[1] / n, s[2] / n], s[3] / n)
}

fn walk(g: &usvg::Group, opacity: f32, d: &mut Drawing, skipped_images: &mut bool) {
    let opacity = opacity * g.opacity().get();
    for n in g.children() {
        match n {
            usvg::Node::Group(c) => walk(c, opacity, d, skipped_images),
            usvg::Node::Path(p) if p.is_visible() => {
                let t = p.abs_transform();
                let mut map = |x: f32, y: f32| {
                    let q = Vec2::new(t.sx * x + t.kx * y + t.tx, t.ky * x + t.sy * y + t.ty);
                    d.min = d.min.min(q);
                    d.max = d.max.max(q);
                    point(q.x, q.y)
                };
                let mut b = LyonPath::builder();
                let mut open = false;
                for seg in p.data().segments() {
                    use usvg::tiny_skia_path::PathSegment as S;
                    match seg {
                        S::MoveTo(a) => {
                            if open {
                                b.end(false);
                            }
                            b.begin(map(a.x, a.y));
                            open = true;
                        }
                        S::LineTo(a) if open => {
                            b.line_to(map(a.x, a.y));
                        }
                        S::QuadTo(c, a) if open => {
                            b.quadratic_bezier_to(map(c.x, c.y), map(a.x, a.y));
                        }
                        S::CubicTo(c1, c2, a) if open => {
                            b.cubic_bezier_to(map(c1.x, c1.y), map(c2.x, c2.y), map(a.x, a.y));
                        }
                        S::Close if open => {
                            b.end(true);
                            open = false;
                        }
                        _ => {}
                    }
                }
                if open {
                    b.end(false);
                }
                // (a stroke's width grows with the transform's scale)
                let scale = (t.sx * t.sy - t.kx * t.ky).abs().sqrt();
                let fill = p.fill().map(|f| (colour_of(f.paint(), f.opacity().get() * opacity), if f.rule() == usvg::FillRule::EvenOdd { FillRule::EvenOdd } else { FillRule::NonZero }));
                let stroke = p.stroke().map(|s| Stroke {
                    color: colour_of(s.paint(), s.opacity().get() * opacity),
                    width: s.width().get() * scale,
                    join: match s.linejoin() {
                        usvg::LineJoin::Round => LineJoin::Round,
                        usvg::LineJoin::Bevel => LineJoin::Bevel,
                        _ => LineJoin::Miter,
                    },
                    cap: match s.linecap() {
                        usvg::LineCap::Round => LineCap::Round,
                        usvg::LineCap::Square => LineCap::Square,
                        usvg::LineCap::Butt => LineCap::Butt,
                    },
                });
                if fill.is_some() || stroke.is_some() {
                    d.shapes.push(Shape { path: b.build(), fill, stroke });
                }
            }
            usvg::Node::Image(_) => *skipped_images = true,
            _ => {}
        }
    }
}

/// Triangles of a shape's fill or line, in the drawing's units.
fn tessellate(s: &Shape, stroke: bool, tolerance: f32) -> VertexBuffers<[f32; 2], u32> {
    let mut buf: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    let r = if stroke {
        let Some(st) = &s.stroke else { return buf };
        let o = StrokeOptions::tolerance(tolerance).with_line_width(st.width).with_line_join(st.join).with_line_cap(st.cap);
        StrokeTessellator::new().tessellate_path(&s.path, &o, &mut BuffersBuilder::new(&mut buf, |v: StrokeVertex| v.position().to_array()))
    } else {
        let Some((_, rule)) = s.fill else { return buf };
        let o = FillOptions::tolerance(tolerance).with_fill_rule(rule);
        FillTessellator::new().tessellate_path(&s.path, &o, &mut BuffersBuilder::new(&mut buf, |v: FillVertex| v.position().to_array()))
    };
    if let Err(e) = r {
        log::warn!("svg: {e:?}");
    }
    buf
}

/// The drawing as one piece in the map's frame (x east, y north, z up, metres), a material for
/// each colour.
pub fn make(d: &Drawing, o: &DrawingOptions) -> (Vec<Piece>, Vec<Mat>) {
    let size = d.size();
    let width = o.width.max(0.01);
    let k = width / size.x;
    let height = size.y * k;
    let t = o.thickness.max(0.0);
    let flat = o.mode == DrawingMode::Flat;
    // (each shape two millimetres above the one under it, so that overlapping colours do not
    // flicker; a flat drawing a centimetre above the ground)
    let layer = 0.002;
    let base = if flat && t == 0.0 { 0.01 } else { 0.0 };
    let place = |q: [f32; 2], lift: f32| -> Vec3 {
        let x = (q[0] - d.min.x) * k - width * 0.5;
        let up = (d.max.y - q[1]) * k;
        if flat { Vec3::new(x, up - height * 0.5, base + lift) } else { Vec3::new(x, -lift, up) }
    };
    // where the front looks
    let front = if flat { Vec3::Z } else { Vec3::NEG_Y };
    let mut piece = Piece { name: "drawing".into(), transform: glam::Mat4::IDENTITY, ..Default::default() };
    let mut mats: Vec<Mat> = Vec::new();
    let tri = |piece: &mut Piece, mut p: [Vec3; 3], want: Vec3, mat: u32| {
        if (p[1] - p[0]).cross(p[2] - p[0]).dot(want) < 0.0 {
            p.swap(1, 2);
        }
        let b = piece.positions.len() as u32;
        piece.positions.extend(p);
        piece.tris.push([b, b + 1, b + 2]);
        piece.tri_mat.push(mat);
    };
    let tolerance = 0.003 / k;
    let mut n = 0;
    for s in &d.shapes {
        for stroke in [false, true] {
            let color = match (stroke, &s.fill, &s.stroke) {
                (false, Some((c, _)), _) => *c,
                (true, _, Some(st)) if o.strokes && st.width * k > 0.0005 => st.color,
                _ => continue,
            };
            if color[3] < 0.01 {
                continue;
            }
            let buf = tessellate(s, stroke, tolerance);
            if buf.indices.is_empty() {
                continue;
            }
            let mat = match mats.iter().position(|m| m.color == color) {
                Some(i) => i,
                None => {
                    let name = format!("#{:02x}{:02x}{:02x}", (color[0] * 255.0).round() as u8, (color[1] * 255.0).round() as u8, (color[2] * 255.0).round() as u8);
                    mats.push(Mat { name, color, alpha: Some(if color[3] < 0.98 { 2 } else { 0 }), ..Default::default() });
                    mats.len() - 1
                }
            } as u32;
            let lift = n as f32 * layer;
            n += 1;
            let top = |q: [f32; 2]| place(q, t + lift);
            let bottom = |q: [f32; 2]| place(q, 0.0);
            let mut edges: std::collections::HashMap<(u32, u32), (u32, u32, u32)> = std::collections::HashMap::new();
            for c in buf.indices.as_chunks::<3>().0 {
                let q = [buf.vertices[c[0] as usize], buf.vertices[c[1] as usize], buf.vertices[c[2] as usize]];
                tri(&mut piece, [top(q[0]), top(q[1]), top(q[2])], front, mat);
                if t > 0.0 {
                    tri(&mut piece, [bottom(q[0]), bottom(q[1]), bottom(q[2])], -front, mat);
                    for (a, b, other) in [(c[0], c[1], c[2]), (c[1], c[2], c[0]), (c[2], c[0], c[1])] {
                        let key = (a.min(b), a.max(b));
                        // (an edge of two triangles is inside the shape: only the outline gets walls)
                        if edges.remove(&key).is_none() {
                            edges.insert(key, (a, b, other));
                        }
                    }
                }
            }
            // the walls round the outline (and round its holes), looking out of the shape
            let mut walls: Vec<_> = edges.into_values().collect();
            walls.sort_unstable();
            for (a, b, other) in walls {
                let (qa, qb, qo) = (buf.vertices[a as usize], buf.vertices[b as usize], buf.vertices[other as usize]);
                let (ta, tb, ba, bb) = (top(qa), top(qb), bottom(qa), bottom(qb));
                let out = (ta + tb) * 0.5 - top(qo);
                let out = out - front * out.dot(front);
                tri(&mut piece, [ta, tb, bb], out, mat);
                tri(&mut piece, [ta, bb, ba], out, mat);
            }
        }
    }
    piece.uvs = vec![vec![Vec2::ZERO; piece.positions.len()]];
    (vec![piece], mats)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 100 50">
        <path fill="#ff0000" fill-rule="evenodd" d="M0 0 H100 V50 H0 Z M40 10 H60 V40 H40 Z"/>
        <text x="0" y="0">Hi</text></svg>"##;

    /// The area of the piece's triangles that look `along`.
    fn area_facing(p: &Piece, along: Vec3) -> f32 {
        p.tris.iter().map(|t| {
            let [a, b, c] = t.map(|i| p.positions[i as usize]);
            let n = (b - a).cross(c - a);
            if n.normalize().dot(along) > 0.99 { n.length() * 0.5 } else { 0.0 }
        }).sum()
    }

    #[test]
    fn a_drawing_keeps_its_hole_and_stands_its_width_in_metres() {
        let mut w = Vec::new();
        let d = parse(RING.as_bytes(), &mut w).unwrap();
        assert_eq!(w.len(), 1, "the text is said to be left out");
        let (pieces, mats) = make(&d, &DrawingOptions { mode: DrawingMode::Upright, width: 2.0, thickness: 0.0, strokes: true, double_sided: false });
        assert_eq!(mats.len(), 1);
        assert_eq!(mats[0].color, [1.0, 0.0, 0.0, 1.0]);
        let p = &pieces[0];
        // 2 m by 1 m less the 0.4 by 0.6 m hole, all looking south
        let a = area_facing(p, Vec3::NEG_Y);
        assert!((a - (2.0 - 0.24)).abs() < 1e-3, "{a}");
        let (lo, hi) = p.positions.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), q| (l.min(*q), h.max(*q)));
        assert!((lo.x + 1.0).abs() < 1e-4 && (hi.x - 1.0).abs() < 1e-4 && lo.z.abs() < 1e-4 && (hi.z - 1.0).abs() < 1e-4);
    }

    #[test]
    fn an_extruded_drawing_is_closed_with_walls_round_its_hole() {
        let d = parse(RING.as_bytes(), &mut Vec::new()).unwrap();
        let (pieces, _) = make(&d, &DrawingOptions { mode: DrawingMode::Flat, width: 2.0, thickness: 0.1, strokes: false, double_sided: false });
        let p = &pieces[0];
        assert!((area_facing(p, Vec3::Z) - 1.76).abs() < 1e-3 && (area_facing(p, Vec3::NEG_Z) - 1.76).abs() < 1e-3);
        // walls: the outline's 6 m and the hole's 2 m, 0.1 high
        let walls: f32 = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y].iter().map(|v| area_facing(p, *v)).sum();
        assert!((walls - 0.8).abs() < 1e-3, "{walls}");
        // the hole's walls look into the hole: the one at its west side looks east
        let east_inside: f32 = p.tris.iter().filter(|t| {
            let [a, b, c] = t.map(|i| p.positions[i as usize]);
            (b - a).cross(c - a).normalize().dot(Vec3::X) > 0.99 && (a.x + 0.2).abs() < 1e-3
        }).count() as f32;
        assert!(east_inside >= 2.0);
    }
}
