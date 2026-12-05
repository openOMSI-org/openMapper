//! The shapes a picture is made into (`import3d::from_picture`): a flat sign standing upright
//! (a photo, a poster, a drawing), or a standee cut to the outline of its see-through parts.

use glam::{Vec2, Vec3};
use openmapper_mesh::{Face, Mesh};

/// Cells along the longer side of the cut-out grid.
const GRID: u32 = 96;

/// The picture's solid cells (alpha above half at the cell's centre), `w` by `h`.
fn solid_cells(img: &image::RgbaImage, w: u32, h: u32) -> Vec<bool> {
    (0..w * h)
        .map(|k| {
            let (x, y) = (k % w, k / w);
            let px = ((x as f32 + 0.5) / w as f32 * img.width() as f32) as u32;
            let py = ((y as f32 + 0.5) / h as f32 * img.height() as f32) as u32;
            img.get_pixel(px.min(img.width() - 1), py.min(img.height() - 1))[3] > 127
        })
        .collect()
}

/// The upright sign: front and back, `width` by `height` metres, bottom edge on the ground.
pub fn sign(width: f32, height: f32) -> Mesh {
    let mut m = Mesh::default();
    let p: Vec<u32> = [(-0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (-0.5, 1.0)].iter().map(|(x, z)| m.add_vertex(Vec3::new(x * width, 0.0, z * height))).collect();
    let uv = |u: f32, v: f32| Vec2::new(u, v);
    m.faces.push(Face::new(vec![p[0], p[1], p[2], p[3]], vec![uv(0.0, 1.0), uv(1.0, 1.0), uv(1.0, 0.0), uv(0.0, 0.0)], 0));
    m.faces.push(Face::new(vec![p[1], p[0], p[3], p[2]], vec![uv(0.0, 1.0), uv(1.0, 1.0), uv(1.0, 0.0), uv(0.0, 0.0)], 0));
    m
}

/// The picture's outline stood up `thickness` thick: the solid cells of a grid, front and back
/// with the picture on them, and walls where a solid cell borders an empty one.
pub fn standee(img: &image::RgbaImage, width: f32, height: f32, thickness: f32) -> Mesh {
    let (gw, gh) = if width >= height { (GRID, ((GRID as f32 * height / width).round() as u32).max(2)) } else { (((GRID as f32 * width / height).round() as u32).max(2), GRID) };
    let solid = solid_cells(img, gw, gh);
    let at = |x: i64, y: i64| x >= 0 && y >= 0 && x < gw as i64 && y < gh as i64 && solid[(y as u32 * gw + x as u32) as usize];
    let mut m = Mesh::default();
    // (grid corners, front and back: x across from the left, row 0 at the top)
    let mut corner = std::collections::HashMap::new();
    let mut vert = |m: &mut Mesh, x: u32, y: u32, back: bool| -> u32 {
        *corner.entry((x, y, back)).or_insert_with(|| {
            let px = (x as f32 / gw as f32 - 0.5) * width;
            let pz = (1.0 - y as f32 / gh as f32) * height;
            m.add_vertex(Vec3::new(px, if back { thickness * 0.5 } else { -thickness * 0.5 }, pz))
        })
    };
    let uvc = |x: u32, y: u32| Vec2::new(x as f32 / gw as f32, y as f32 / gh as f32);
    for y in 0..gh {
        for x in 0..gw {
            if !at(x as i64, y as i64) {
                continue;
            }
            let (a, b, c, d) = (vert(&mut m, x, y + 1, false), vert(&mut m, x + 1, y + 1, false), vert(&mut m, x + 1, y, false), vert(&mut m, x, y, false));
            m.faces.push(Face::new(vec![a, b, c, d], vec![uvc(x, y + 1), uvc(x + 1, y + 1), uvc(x + 1, y), uvc(x, y)], 0));
            let (a, b, c, d) = (vert(&mut m, x + 1, y + 1, true), vert(&mut m, x, y + 1, true), vert(&mut m, x, y, true), vert(&mut m, x + 1, y, true));
            m.faces.push(Face::new(vec![a, b, c, d], vec![uvc(x + 1, y + 1), uvc(x, y + 1), uvc(x, y), uvc(x + 1, y)], 0));
            // walls (the edge colour of the cell: the picture's own, stretched)
            let wall = |m: &mut Mesh, vert: &mut dyn FnMut(&mut Mesh, u32, u32, bool) -> u32, (x0, y0): (u32, u32), (x1, y1): (u32, u32)| {
                let (f0, f1, b1, b0) = (vert(m, x0, y0, false), vert(m, x1, y1, false), vert(m, x1, y1, true), vert(m, x0, y0, true));
                let cuv = uvc(x, y);
                m.faces.push(Face::new(vec![f0, f1, b1, b0], vec![cuv; 4], 0));
            };
            if !at(x as i64, y as i64 - 1) {
                wall(&mut m, &mut vert, (x + 1, y), (x, y));
            }
            if !at(x as i64, y as i64 + 1) {
                wall(&mut m, &mut vert, (x, y + 1), (x + 1, y + 1));
            }
            if !at(x as i64 - 1, y as i64) {
                wall(&mut m, &mut vert, (x, y), (x, y + 1));
            }
            if !at(x as i64 + 1, y as i64) {
                wall(&mut m, &mut vert, (x + 1, y + 1), (x + 1, y));
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_with_a_hole_becomes_a_closed_standee_with_walls_round_the_hole() {
        // (a 8 by 8 picture, the middle clear)
        let img = image::RgbaImage::from_fn(8, 8, |x, y| if (3..5).contains(&x) && (3..5).contains(&y) { image::Rgba([0, 0, 0, 0]) } else { image::Rgba([200, 20, 20, 255]) });
        let m = standee(&img, 2.0, 2.0, 0.12);
        assert!(!m.faces.is_empty());
        // every wall edge is shared by exactly one wall and one cap: the mesh has no open edges
        let open = m.edge_faces().values().filter(|f| f.len() != 2).count();
        assert_eq!(open, 0, "{open} open edges");
        // (stands on the ground, a metre either side of the middle)
        let (lo, hi) = m.positions.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), p| (l.min(*p), h.max(*p)));
        assert!(lo.z.abs() < 1e-5 && (hi.z - 2.0).abs() < 1e-5 && (hi.x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_plain_picture_is_a_sign_seen_from_both_sides() {
        let m = sign(2.0, 1.0);
        assert_eq!(m.faces.len(), 2);
        assert!(m.face_normal(0).y < 0.0 && m.face_normal(1).y > 0.0);
    }
}
