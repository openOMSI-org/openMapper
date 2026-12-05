//! The junction's surfaces: the roadway, the footways and kerbs round its corners, a skirt
//! down into the ground at its outer edges, and its markings (stop lines, zebra crossings).
//! Made once as triangles with what they are made of; written as the object's mesh with the
//! roads' own footway pictures, or drawn in the view as a coloured preview.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{DVec2, DVec3, Vec2, Vec3};

use super::geom::{triangulate, Plan};
use super::{FootTex, Junction, Way};

/// Metres of roadway one repeat of the asphalt picture covers.
const ASPHALT_M: f64 = 6.0;
/// How far the markings lie over the roadway, and the skirt reaches down into the ground (m).
const PAINT_LIFT: f64 = 0.012;
const SKIRT: f64 = 0.4;

#[derive(Debug, Clone, PartialEq)]
pub enum Stuff {
    Asphalt,
    /// A footway or kerb, with the picture of the arm it comes from (None: plain).
    Walk(Option<FootTex>),
    Kerb(Option<FootTex>),
    Skirt,
    Paint,
}

/// A triangle of the junction (its frame), counter-clockwise seen from where it faces.
#[derive(Debug, Clone)]
pub struct Tri {
    pub p: [DVec3; 3],
    pub uv: [DVec2; 3],
    pub stuff: Stuff,
}

impl Stuff {
    /// The colour it is drawn in the preview.
    pub fn colour(&self) -> [f32; 4] {
        match self {
            Stuff::Asphalt => [0.30, 0.31, 0.33, 1.0],
            Stuff::Walk(_) => [0.66, 0.64, 0.60, 1.0],
            Stuff::Kerb(_) => [0.80, 0.80, 0.77, 1.0],
            Stuff::Skirt => [0.45, 0.42, 0.38, 1.0],
            Stuff::Paint => [0.96, 0.96, 0.93, 1.0],
        }
    }
}

/// The triangle a, b, c turned to face `want`; None when it has no area.
fn facing([a, b, c]: [DVec3; 3], [ua, ub, uc]: [DVec2; 3], want: DVec3, stuff: &Stuff) -> Option<Tri> {
    let n = (b - a).cross(c - a);
    if n.length() < 1e-8 {
        return None;
    }
    Some(if n.dot(want) >= 0.0 { Tri { p: [a, b, c], uv: [ua, ub, uc], stuff: stuff.clone() } } else { Tri { p: [a, c, b], uv: [ua, uc, ub], stuff: stuff.clone() } })
}

/// A quad a b c d (round its edge) as two triangles facing `want`.
fn quad(out: &mut Vec<Tri>, p: [DVec3; 4], uv: [DVec2; 4], want: DVec3, stuff: &Stuff) {
    out.extend(facing([p[0], p[1], p[2]], [uv[0], uv[1], uv[2]], want, stuff));
    out.extend(facing([p[0], p[2], p[3]], [uv[0], uv[2], uv[3]], want, stuff));
}

impl Junction {
    /// Every triangle of the junction.
    pub fn triangles(&self, plan: &Plan) -> Vec<Tri> {
        let mut out = Vec::new();
        let up = DVec3::Z;
        let lift = |p: DVec2, h: f64| p.extend(self.rise(p) + h);
        // the roadway
        if let Some(tris) = triangulate(&plan.roadway) {
            for t in tris {
                let p = t.map(|i| plan.roadway[i]);
                out.extend(facing(p.map(|q| lift(q, 0.0)), p.map(|q| q / ASPHALT_M), up, &Stuff::Asphalt));
            }
        }
        // the corners: footway, kerb face, skirt
        let n = self.arms.len();
        for (k, c) in plan.corners.iter().enumerate() {
            let (a, b) = (&self.arms[k], &self.arms[(k + 1) % n.max(1)]);
            let tex = a.profile.foot_tex.clone().or_else(|| b.profile.foot_tex.clone());
            let (walk, kerb) = (Stuff::Walk(tex.clone()), Stuff::Kerb(tex.clone()));
            let (u_k, u_o, u_t, u_f, v_m) = tex.as_ref().map(|t| (t.u_kerb, t.u_outer, t.u_top, t.u_foot, t.v_per_m)).unwrap_or((0.0, 1.0, 0.0, 0.0, 0.5));
            let m = c.kerb.len();
            for q in 0..m.saturating_sub(1) {
                let (h0, h1) = (c.at(q).1, c.at(q + 1).1);
                let (v0, v1) = (c.along[q] * v_m, c.along[q + 1] * v_m);
                // (the roadway's side of the kerb: right of the way the corner runs)
                let d = c.kerb[q + 1] - c.kerb[q];
                let road_side = DVec2::new(d.y, -d.x).normalize_or_zero().extend(0.0);
                if c.has_walk() {
                    quad(&mut out, [lift(c.kerb[q], h0), lift(c.outer[q], h0), lift(c.outer[q + 1], h1), lift(c.kerb[q + 1], h1)], [DVec2::new(u_k, v0), DVec2::new(u_o, v0), DVec2::new(u_o, v1), DVec2::new(u_k, v1)], up, &walk);
                    let od = c.outer[q + 1] - c.outer[q];
                    if od.length() > 1e-6 {
                        let away = -DVec2::new(od.y, -od.x).normalize_or_zero().extend(0.0);
                        quad(&mut out, [lift(c.outer[q], h0), lift(c.outer[q], -SKIRT), lift(c.outer[q + 1], -SKIRT), lift(c.outer[q + 1], h1)], [DVec2::new(u_o, v0), DVec2::new(u_o, v0), DVec2::new(u_o, v1), DVec2::new(u_o, v1)], away, &Stuff::Skirt);
                    }
                } else if d.length() > 1e-6 {
                    quad(&mut out, [lift(c.kerb[q], h0), lift(c.kerb[q], -SKIRT), lift(c.kerb[q + 1], -SKIRT), lift(c.kerb[q + 1], h1)], [DVec2::new(u_k, v0), DVec2::new(u_k, v0), DVec2::new(u_k, v1), DVec2::new(u_k, v1)], -road_side, &Stuff::Skirt);
                }
                if h0 > 0.01 || h1 > 0.01 {
                    quad(&mut out, [lift(c.kerb[q], 0.0), lift(c.kerb[q], h0), lift(c.kerb[q + 1], h1), lift(c.kerb[q + 1], 0.0)], [DVec2::new(u_f, v0), DVec2::new(u_t, v0), DVec2::new(u_t, v1), DVec2::new(u_f, v1)], road_side, &kerb);
                }
            }
        }
        // the markings
        let paint = Stuff::Paint;
        let mut strip = |a: &super::Arm, t0: f64, t1: f64, x0: f64, x1: f64| {
            let p = [a.at(t0, x0), a.at(t1, x0), a.at(t1, x1), a.at(t0, x1)];
            quad(&mut out, p.map(|q| lift(q, PAINT_LIFT)), [DVec2::new(0.0, 0.0), DVec2::new(0.0, 1.0), DVec2::new(1.0, 1.0), DVec2::new(1.0, 0.0)], up, &paint);
        };
        for (i, a) in self.arms.iter().enumerate() {
            let Some(ap) = plan.arms.get(i) else { continue };
            let pr = &a.profile;
            if let Some((t0, t1)) = ap.stop {
                let ins: Vec<_> = pr.cars(Way::In).collect();
                if !ins.is_empty() {
                    let lo = ins.iter().map(|l| l.x - l.width / 2.0).fold(f64::INFINITY, f64::min).max(pr.left + 0.2);
                    let hi = ins.iter().map(|l| l.x + l.width / 2.0).fold(f64::NEG_INFINITY, f64::max).min(pr.right - 0.2);
                    if hi > lo {
                        strip(a, t0, t1, lo, hi);
                    }
                }
            }
            if let Some((t0, t1)) = ap.crosswalk {
                // bars half a metre wide, a metre apart, along the road
                let mut x = pr.left + 0.3;
                while x + 0.5 <= pr.right - 0.3 + 1e-9 {
                    strip(a, t0, t1, x, x + 0.5);
                    x += 1.0;
                }
            }
        }
        out
    }

    /// The `[splinehelper]` at each arm's end, where the roads join (the editors snap to them).
    pub fn helper_lines(&self, plan: &Plan) -> String {
        use super::paths::num;
        let mut s = String::new();
        for (i, a) in self.arms.iter().enumerate() {
            let Some(ap) = plan.arms.get(i) else { continue };
            let p = a.at(ap.reach, 0.0);
            let z = self.rise(p) - a.profile.road_z;
            // (OMSI's order: x, height, forward; the heading a road arrives with)
            s.push_str(&format!("[splinehelper]\n{}\n{}\n{}\n{}\n{}\n0.1\n0\n\n", a.road, num(p.x), num(z), num(p.y), num(crate::roads::norm_deg(a.heading + 180.0))));
        }
        s
    }
}

/// The triangles as an object's model: one mesh, a material for each picture. `asphalt`: the
/// roadway's picture. Gives the model and the pictures to copy beside it (source, name).
pub fn model(tris: &[Tri], asphalt: Option<&Path>) -> (openmapper_mesh::Model, Vec<(PathBuf, String)>) {
    let mut mesh = openmapper_mesh::Mesh::default();
    let mut materials: Vec<openmapper_mesh::Material> = Vec::new();
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let mut by_key: HashMap<String, u32> = HashMap::new();
    let mut material = |key: String, file: Option<PathBuf>, colour: [f32; 4]| -> u32 {
        if let Some(m) = by_key.get(&key) {
            return *m;
        }
        let texture = file.as_ref().and_then(|f| {
            let name = f.file_name()?.to_string_lossy().to_string();
            if !files.iter().any(|(_, n)| n.eq_ignore_ascii_case(&name)) {
                files.push((f.clone(), name.clone()));
            }
            Some(name)
        });
        materials.push(openmapper_mesh::Material { name: key.clone(), color: colour, texture, ..Default::default() });
        let m = materials.len() as u32 - 1;
        by_key.insert(key, m);
        m
    };
    for t in tris {
        let (key, file) = match &t.stuff {
            Stuff::Asphalt => ("asphalt".to_string(), asphalt.map(Path::to_path_buf)),
            Stuff::Walk(f) | Stuff::Kerb(f) => (format!("walk {}", f.as_ref().map(|f| f.file.display().to_string()).unwrap_or_default()), f.as_ref().map(|f| f.file.clone())),
            // (the skirt is under the ground's edge: the footway's colour is enough)
            Stuff::Skirt => ("skirt".to_string(), None),
            Stuff::Paint => ("paint".to_string(), None),
        };
        let c = t.stuff.colour();
        let colour = if file.is_some() { [1.0, 1.0, 1.0, 1.0] } else { c };
        let m = material(key, file, colour);
        let v: Vec<u32> = t.p.iter().map(|p| mesh.add_vertex(Vec3::new(p.x as f32, p.y as f32, p.z as f32))).collect();
        mesh.add_face(v, t.uv.iter().map(|u| Vec2::new(u.x as f32, u.y as f32)).collect(), m);
    }
    let model = openmapper_mesh::Model { parts: vec![openmapper_mesh::Part::new("junction", mesh)], materials };
    (model, files)
}

#[cfg(test)]
mod tests {
    use super::super::{Arm, Junction};
    use super::*;

    #[test]
    fn the_surfaces_face_up_and_meet_the_roads_at_the_arms_ends() {
        let mut j = Junction { arms: [12.0, 100.0, 215.0, 300.0].iter().map(|h| Arm { heading: *h, ..Default::default() }).collect(), slope: [0.03, 0.01], ..Default::default() };
        j.sort();
        let plan = j.plan();
        let tris = j.triangles(&plan);
        assert!(tris.iter().any(|t| t.stuff == Stuff::Paint));
        for t in tris.iter().filter(|t| matches!(t.stuff, Stuff::Asphalt | Stuff::Walk(_) | Stuff::Paint)) {
            let n = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]);
            assert!(n.z > 0.0, "{:?} faces down", t.stuff);
        }
        // the roadway covers what its outline encloses
        let area: f64 = tris.iter().filter(|t| t.stuff == Stuff::Asphalt).map(|t| (t.p[1] - t.p[0]).truncate().perp_dot((t.p[2] - t.p[0]).truncate()) / 2.0).sum();
        assert!((area - super::super::geom::area2(&plan.roadway).abs() / 2.0).abs() < 1e-6);
        // at each arm's end the footway stands at the kerb's height over the roadway there
        for (i, a) in j.arms.iter().enumerate() {
            let e = a.at(plan.arms[i].reach, a.profile.right + a.profile.walk_right / 2.0);
            let top = tris.iter().filter(|t| matches!(t.stuff, Stuff::Walk(_))).flat_map(|t| t.p).filter(|p| (p.truncate() - a.at(plan.arms[i].reach, a.profile.right)).length() < 1e-6).map(|p| p.z).next().unwrap();
            assert!((top - (j.rise(a.at(plan.arms[i].reach, a.profile.right)) + a.profile.kerb)).abs() < 1e-9);
            let _ = e;
        }
        let (m, files) = model(&tris, Some(Path::new("/x/asphalt.dds")));
        assert_eq!(files.len(), 1);
        assert!(m.materials.iter().any(|x| x.texture.as_deref() == Some("asphalt.dds")));
        assert_eq!(m.parts[0].mesh.faces.len(), tris.len());
        assert!(j.helper_lines(&plan).matches("[splinehelper]").count() == 4);
    }
}
