//! The import dialog's preview: the object as it will come out, drawn by openMapper itself
//! into a picture (no GPU scene needed): a depth buffer, its textures, cut-out and see-through
//! materials as the game treats them, the normals the export writes, back faces left out as
//! the game leaves them out, on a metre grid with its front marked. Dragged to turn it,
//! scrolled to come closer; drawn again only when it or the view changes.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Pos2, Sense, Stroke, Vec2};
use glam::{Vec2 as V2, Vec3};

use super::build::Built;
use crate::i18n::tr;
use crate::theme::pal;

/// The most triangles drawn: a larger model is shown thinned out.
const MOST: usize = 200_000;

pub struct Preview {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    /// Textures at preview size, by the picture they are made of.
    small: HashMap<usize, Arc<image::RgbaImage>>,
    /// The drawn picture and what it was drawn of.
    shown: Option<egui::TextureHandle>,
    shown_for: Option<(usize, [u32; 3], [u32; 2])>,
    /// The built object's triangles with their normals, by part.
    tris: Option<(usize, Vec<openmapper_mesh::TriMesh>)>,
}

impl Default for Preview {
    fn default() -> Self {
        Preview { yaw: 0.6, pitch: 0.45, zoom: 1.0, small: HashMap::new(), shown: None, shown_for: None, tris: None }
    }
}

/// Where the camera looks from and how the map's frame lands on the picture.
#[derive(Clone, Copy)]
struct View {
    eye: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    centre: Vec3,
    scale: f32,
    size: (u32, u32),
}

impl View {
    /// Pixel x, y and depth (larger: farther).
    fn project(&self, p: Vec3) -> Vec3 {
        let d = p - self.centre;
        Vec3::new(self.size.0 as f32 * 0.5 + d.dot(self.right) * self.scale, self.size.1 as f32 * 0.5 - d.dot(self.up) * self.scale, d.dot(self.forward))
    }
}

/// A depth-buffered picture.
struct Raster {
    w: usize,
    h: usize,
    color: Vec<[f32; 4]>,
    depth: Vec<f32>,
}

/// A triangle to draw: its corners on the picture, their normals and uvs.
struct Tri<'a> {
    p: [Vec3; 3],
    n: [Vec3; 3],
    uv: [V2; 3],
    color: [f32; 4],
    tex: Option<&'a image::RgbaImage>,
    /// 0 opaque, 1 cut out, 2 blended.
    alpha: u8,
}

impl Raster {
    fn draw(&mut self, t: &Tri, light: Vec3) {
        let [a, b, c] = t.p;
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1e-9 {
            return;
        }
        let (x0, x1) = (a.x.min(b.x).min(c.x).floor().max(0.0) as usize, (a.x.max(b.x).max(c.x).ceil().max(0.0) as usize).min(self.w));
        let (y0, y1) = (a.y.min(b.y).min(c.y).floor().max(0.0) as usize, (a.y.max(b.y).max(c.y).ceil().max(0.0) as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) / area;
                let w1 = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = a.z * w0 + b.z * w1 + c.z * w2;
                let i = y * self.w + x;
                if z >= self.depth[i] {
                    continue;
                }
                let mut col = t.color;
                if let Some(img) = t.tex {
                    let uv = t.uv[0] * w0 + t.uv[1] * w1 + t.uv[2] * w2;
                    let tx = ((uv.x.rem_euclid(1.0) * img.width() as f32) as u32).min(img.width() - 1);
                    let ty = ((uv.y.rem_euclid(1.0) * img.height() as f32) as u32).min(img.height() - 1);
                    let p = img.get_pixel(tx, ty);
                    for (k, v) in col.iter_mut().enumerate() {
                        *v *= p[k] as f32 / 255.0;
                    }
                }
                match t.alpha {
                    0 => col[3] = 1.0,
                    // (alpha tested: there or not)
                    1 if col[3] < 0.5 => continue,
                    1 => col[3] = 1.0,
                    _ => {}
                }
                let n = (t.n[0] * w0 + t.n[1] * w1 + t.n[2] * w2).normalize_or_zero();
                let shade = 0.45 + 0.55 * n.dot(light).max(0.0);
                let dst = &mut self.color[i];
                for k in 0..3 {
                    dst[k] = dst[k] * (1.0 - col[3]) + col[k] * shade * col[3];
                }
                dst[3] = dst[3] * (1.0 - col[3]) + col[3];
                // (a see-through face hides nothing behind it)
                if t.alpha != 2 {
                    self.depth[i] = z;
                }
            }
        }
    }
}

impl Preview {
    fn small(&mut self, img: &Arc<image::RgbaImage>) -> Arc<image::RgbaImage> {
        let key = Arc::as_ptr(img) as usize;
        self.small
            .entry(key)
            .or_insert_with(|| {
                let k = (256.0 / img.width().max(img.height()).max(1) as f32).min(1.0);
                if k < 1.0 { Arc::new(image::imageops::resize(&**img, ((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle)) } else { img.clone() }
            })
            .clone()
    }

    /// Forget what was shown (another file comes).
    pub fn clear(&mut self) {
        let shown = self.shown.take();
        *self = Preview { shown, ..Default::default() };
    }

    pub fn show(&mut self, ui: &mut egui::Ui, built: Option<&Arc<Built>>, size: Vec2) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, pal().view);
        if resp.dragged() {
            let d = resp.drag_delta();
            self.yaw -= d.x * 0.01;
            self.pitch = (self.pitch + d.y * 0.01).clamp(-1.4, 1.5);
        }
        if resp.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta.y);
            if s != 0.0 {
                self.zoom = (self.zoom * (1.0 + s * 0.002)).clamp(0.2, 20.0);
            }
        }
        if resp.double_clicked() {
            (self.yaw, self.pitch, self.zoom) = (0.6, 0.45, 1.0);
        }
        let Some(b) = built else { return resp };
        let (lo, hi) = b.model.parts.iter().filter_map(|p| p.mesh.bounds()).fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), (a, c)| (l.min(a), h.max(c)));
        if lo.x > hi.x {
            return resp;
        }
        let ppp = ui.ctx().pixels_per_point();
        let px = ((rect.width() * ppp) as u32, (rect.height() * ppp) as u32);
        let radius = ((hi - lo).length() * 0.5).max(0.05);
        // (looking at its front from the south when not turned)
        let eye = Vec3::new(self.yaw.sin() * self.pitch.cos(), -self.yaw.cos() * self.pitch.cos(), self.pitch.sin());
        let forward = -eye;
        let right = forward.cross(Vec3::Z).normalize_or(Vec3::X);
        let up = right.cross(forward);
        let view = View { eye, forward, right, up, centre: (lo + hi) * 0.5, scale: px.0.min(px.1) as f32 * 0.45 / radius * self.zoom, size: px };
        // the ground's grid round its foot, its front marked (under the picture)
        let to_ui = |p: Vec3| -> Pos2 {
            let q = view.project(p);
            rect.min + Vec2::new(q.x, q.y) / ppp
        };
        let step = if radius > 40.0 { 10.0 } else if radius > 8.0 { 2.0 } else if radius > 0.6 { 1.0 } else { 0.1 };
        let reach = ((radius * 1.3) / step).ceil() * step;
        let (c, gz) = (view.centre, lo.z.min(0.0));
        let mut k = -reach;
        while k <= reach + 1e-3 {
            for (a, e) in [(Vec3::new(c.x + k, c.y - reach, gz), Vec3::new(c.x + k, c.y + reach, gz)), (Vec3::new(c.x - reach, c.y + k, gz), Vec3::new(c.x + reach, c.y + k, gz))] {
                painter.line_segment([to_ui(a), to_ui(e)], Stroke::new(1.0, pal().grid_major));
            }
            k += step;
        }
        let foot = to_ui(Vec3::new(c.x, c.y, gz));
        let tip = to_ui(Vec3::new(c.x, c.y - reach, gz));
        painter.arrow(foot, tip - foot, Stroke::new(2.0, pal().accent));
        painter.text(tip, egui::Align2::CENTER_CENTER, tr("front", "перед"), egui::FontId::proportional(11.0), pal().accent);
        // the object, drawn again when it or the view changed
        let key = (Arc::as_ptr(b) as usize, [self.yaw.to_bits(), self.pitch.to_bits(), self.zoom.to_bits()], [px.0, px.1]);
        if self.shown_for != Some(key) || self.shown.is_none() {
            let img = self.render(b, &view);
            match &mut self.shown {
                Some(h) => h.set(img, egui::TextureOptions::LINEAR),
                None => self.shown = Some(ui.ctx().load_texture("import preview", img, egui::TextureOptions::LINEAR)),
            }
            self.shown_for = Some(key);
        }
        if let Some(h) = &self.shown {
            painter.image(h.id(), rect, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
        }
        resp
    }

    fn render(&mut self, b: &Arc<Built>, view: &View) -> egui::ColorImage {
        let id = Arc::as_ptr(b) as usize;
        if self.tris.as_ref().map(|t| t.0) != Some(id) {
            // (the normals the export writes: smooth faces up to 60°)
            self.tris = Some((id, b.model.parts.iter().map(|p| p.mesh.triangles(60.0)).collect()));
        }
        let textures: Vec<Option<Arc<image::RgbaImage>>> = (0..b.model.materials.len()).map(|m| b.texture_of(m).map(|t| t.tex.img.clone())).map(|t| t.map(|img| self.small(&img))).collect();
        let (w, h) = (view.size.0.max(1) as usize, view.size.1.max(1) as usize);
        let mut r = Raster { w, h, color: vec![[0.0; 4]; w * h], depth: vec![f32::MAX; w * h] };
        let light = (view.eye + view.up * 0.6 + view.right * 0.4).normalize();
        let Some((_, parts)) = &self.tris else { return egui::ColorImage::new([w, h], vec![egui::Color32::TRANSPARENT; w * h]) };
        let total: usize = parts.iter().map(|t| t.triangle_count()).sum();
        let every = total.div_ceil(MOST).max(1);
        let mut blended = Vec::new();
        let mut n = 0usize;
        for t in parts {
            for (i, c) in t.indices.as_chunks::<3>().0.iter().enumerate() {
                n += 1;
                if !n.is_multiple_of(every) {
                    continue;
                }
                let w3 = c.map(|k| t.positions[k as usize]);
                // (seen from behind: the game does not draw it)
                if (w3[1] - w3[0]).cross(w3[2] - w3[0]).dot(view.eye) <= 0.0 {
                    continue;
                }
                let m = t.tri_material.get(i).copied().unwrap_or(0) as usize;
                let mat = b.model.materials.get(m);
                let tri = Tri {
                    p: w3.map(|p| view.project(p)),
                    n: c.map(|k| t.normals[k as usize]),
                    uv: c.map(|k| t.uvs[k as usize]),
                    color: mat.map(|m| m.color).unwrap_or([0.8, 0.8, 0.8, 1.0]),
                    tex: textures.get(m).and_then(|x| x.as_deref()),
                    alpha: mat.map(|m| m.alpha).unwrap_or(0),
                };
                if tri.alpha == 2 {
                    blended.push(tri);
                } else {
                    r.draw(&tri, light);
                }
            }
        }
        // see-through faces last, far ones first
        blended.sort_by(|a, b| (b.p[0].z + b.p[1].z + b.p[2].z).total_cmp(&(a.p[0].z + a.p[1].z + a.p[2].z)));
        for t in &blended {
            r.draw(t, light);
        }
        let ch = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
        // (premultiplied, as the colours were blended)
        let px: Vec<egui::Color32> = r.color.iter().map(|c| egui::Color32::from_rgba_premultiplied(ch(c[0]), ch(c[1]), ch(c[2]), ch(c[3]))).collect();
        if every > 1 {
            log::info!("import preview: 1 of {every} triangles drawn");
        }
        egui::ColorImage::new([w, h], px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearer_of_two_overlapping_faces_shows_whatever_their_order() {
        let mut r = Raster { w: 8, h: 8, color: vec![[0.0; 4]; 64], depth: vec![f32::MAX; 64] };
        let quad = |z: f32, color: [f32; 4]| Tri { p: [Vec3::new(0.0, 0.0, z), Vec3::new(8.0, 0.0, z), Vec3::new(0.0, 8.0, z)], n: [Vec3::Z; 3], uv: [V2::ZERO; 3], color, tex: None, alpha: 0 };
        r.draw(&quad(1.0, [1.0, 0.0, 0.0, 1.0]), Vec3::Z);
        r.draw(&quad(2.0, [0.0, 0.0, 1.0, 1.0]), Vec3::Z);
        assert!(r.color[9][0] > 0.9 && r.color[9][2] == 0.0);
        // a cut-out texel lets the one behind through
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 255, 0]));
        let mut t = quad(0.5, [0.0, 1.0, 0.0, 1.0]);
        t.tex = Some(&img);
        t.alpha = 1;
        r.draw(&t, Vec3::Z);
        assert!(r.color[9][0] > 0.9 && r.color[9][1] == 0.0);
    }
}
