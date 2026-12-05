//! A roundabout's entries: the roads cut back to the ring, and those ending just short of it
//! pointing at it, brought in along its radius (see [`crate::roundabout::entry`]).

use super::*;

/// A road to be brought in: its end, its road type and half width, how far its junction
/// reaches along the ring (and the road square to it), and the heading from the ring's centre
/// it comes in at.
struct Entry {
    end: (TileKey, i64, bool),
    file: String,
    half: f64,
    straight: f64,
    angle: f64,
}

impl Editor {
    /// Bring the roads in to the ring of radius `r` round `c` (laid at height `z`, `ring_half`
    /// metres each side of its line): the ends `cut` (where the ring's circle cut them) and the
    /// free ends of roads that stop within reach of it facing it. Each road is cut back far
    /// enough to bend in, tangent, to a straight square to the ring, and laid on from there
    /// at its own height rising or falling to the ring's. A road whose way in would bend
    /// too tight is left as it was. Inside the open history step of the ring. Returns how many
    /// were brought in.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ring_entries(&mut self, assets: &mut Assets, c: DVec2, r: f64, z: f64, ring_half: f64, ring: &[(TileKey, i64)], cut: &[(TileKey, i64, bool)]) -> usize {
        let styles = self.road_styles.clone();
        let Some(doc) = self.doc.as_ref() else { return 0 };
        // (the ends: those cut, then free ends just outside the ring facing it)
        let mut ends: Vec<(TileKey, i64, bool)> = cut.to_vec();
        let reach = r + crate::junction::radius(&[ring_half]) * 2.0 + 30.0;
        for (k, t) in &doc.tiles {
            let org = tile_origin(*k);
            for s in t.tile.splines.iter().filter(|s| !s.deleted && !ring.iter().any(|m| m.1 == s.id)) {
                if !assets.spline(&s.file).map(|m| m.joinable() && !m.is_track()).unwrap_or(false) {
                    continue;
                }
                let cv = omsi_geometry::SplineCurve::from_map(s, org);
                for (at_end, free) in [(false, s.prev_id == 0), (true, s.next_id == 0)] {
                    let (p, on) = if at_end { (cv.end_point(), cv.heading_at(s.length)) } else { (cv.point_at(0.0), cv.heading_at(0.0) + 180.0) };
                    let d = p.truncate() - c;
                    let facing = roads::signed_deg(roads::heading_of(-d) - on).abs() < 50.0;
                    if free && facing && d.length() > r - 0.5 && d.length() < reach && !ends.contains(&(*k, s.id, at_end)) {
                        ends.push((*k, s.id, at_end));
                    }
                }
            }
        }
        // where each comes in: the radius through where it meets the circle (where it was cut,
        // or where the road carried on would reach it), and how much of the ring its junction
        // takes either side (as much as of the straight it comes in along, and a metre)
        let mut plans: Vec<Entry> = Vec::new();
        for end in ends {
            let Some(doc) = self.doc.as_ref() else { break };
            let Some((file, half)) = doc.spline(end.0, end.1).and_then(|s| Some((s.file.clone(), assets.spline(&s.file)?.half_width as f64))) else { continue };
            let corner = styles.get(&file).corner.max(styles.get(self.road_type.as_deref().unwrap_or("")).corner).clamp(0.5, 3.0);
            let straight = crate::junction::radius(&[half, ring_half]) * corner + 3.0;
            let Some((tip, on)) = crate::roundabout::back_along(doc, end, 0.0) else { continue };
            let towards = {
                let (p, d) = (tip.truncate() - c, roads::dir(on));
                let b = p.dot(d);
                let disc = b * b - (p.length_squared() - r * r);
                if (p.length() - r).abs() < 1.0 || disc < 0.0 { tip.truncate() } else { tip.truncate() + d * (-b - disc.sqrt()).max(0.0) }
            };
            plans.push(Entry { end, file, half, straight, angle: roads::heading_of(towards - c) });
        }
        // (entries too close for a piece of ring to be left between their junctions moved apart:
        // the second junction cut the ring between them away, and the ring was joined to the road)
        let angles = crate::roundabout::spread(&plans.iter().map(|p| p.angle).collect::<Vec<_>>(), &plans.iter().map(|p| p.straight - 2.0).collect::<Vec<_>>(), r);
        let mut done = 0;
        for (Entry { end, file, half, straight, .. }, angle) in plans.into_iter().zip(angles) {
            let towards = c + roads::dir(angle) * r;
            let Some(doc) = self.doc.as_ref() else { break };
            let Some((tip, _)) = crate::roundabout::back_along(doc, end, 0.0) else { continue };
            // (cut back as far as it must for a bend no tighter than an entry may have)
            let fits = |doc: &Document, back: f64| -> Option<(DVec3, Vec<Seg>)> {
                let (p, h) = crate::roundabout::back_along(doc, end, back)?;
                crate::roundabout::entry(c, r, p.truncate(), h, towards, straight).map(|segs| (p, segs))
            };
            let Some(back) = [0.0, 10.0, 20.0, 35.0, 50.0, 70.0].into_iter().map(|b| b + ((r + straight + 1.0) - (tip.truncate() - c).length()).max(0.0)).find(|b| fits(doc, *b).is_some()) else {
                log::debug!("ring: the road {} comes in too sharply to be brought in square", end.1);
                continue;
            };
            let Some(doc) = self.doc.as_mut() else { break };
            let kept = if back > 0.5 { doc.trim(end.0, end.1, end.2, back) } else { Some(end) };
            let Some(kept) = kept else { continue };
            // (from where the road now really ends: a cut near a joint stops at the joint)
            let Some((p, segs)) = crate::roundabout::back_along(doc, kept, 0.0).and_then(|(p, h)| Some((p, crate::roundabout::entry(c, r, p.truncate(), h, towards, straight)?))) else { continue };
            let start = Anchor { pos: p, heading: segs[0].heading, spline: Some(kept), mid: None };
            let pieces = roads::split(&segs, 50.0);
            if self.lay_road(assets, &file, &pieces, p.z, z, start, None, half).is_some() {
                done += 1;
            }
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road type `half` metres each side of its line: a lane each way, or (`one_way`) two
    /// lanes forward.
    fn road(half: f32, one_way: bool) -> crate::assets::SplineModel {
        let lane = |x: f32, direction: i32| omsi_scenery::PathDef { kind: 0, start: [x, 0.0, 0.0], width: 3.0, direction, ..Default::default() };
        crate::assets::SplineModel {
            def: omsi_scenery::Spline {
                profiles: vec![omsi_scenery::SplineProfile {
                    texture: 0,
                    points: vec![omsi_scenery::SplineProfilePoint { x: -half, z: 0.0, ..Default::default() }, omsi_scenery::SplineProfilePoint { x: half, z: 0.0, ..Default::default() }],
                }],
                paths: if one_way { vec![lane(-1.5, 0), lane(1.5, 0)] } else { vec![lane(1.75, 0), lane(-1.75, 1)] },
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: half,
        }
    }

    /// A roundabout laid over a road that runs past its centre at a slant, with another road
    /// ending short of it, aimed at it off its centre: the ring lies round where it was put,
    /// at the roads' height; each road comes in along the ring's radius, at the ring's height,
    /// bent in without a kink; each meets the ring in a junction on the ring's line.
    #[test]
    fn a_roundabouts_roads_come_in_square_at_its_height() {
        let roots = crate::doc::tests::scratch("ring-entries");
        std::fs::create_dir_all(roots.content.join("Sceneryobjects")).unwrap();
        let mut doc = crate::selection::tests::flat_map(3);
        doc.dir = roots.content.join("maps").join("ring");
        let (c, r, z) = (DVec2::new(450.0, 150.0), 22.0, 1.5);
        let past = c + roads::right(60.0) * 6.0 - roads::dir(60.0) * 140.0;
        crate::selection::tests::add_spline(&mut doc, (1, 0), 1, past.x - 300.0, past.y, 60.0, 280.0, 0, 0);
        let short = c + roads::dir(200.0) * (r + 25.0);
        let from = short - roads::dir(35.0) * 80.0;
        crate::selection::tests::add_spline(&mut doc, (1, 0), 2, from.x - 300.0, from.y, 35.0, 80.0, 0, 0);
        for s in &mut doc.tiles.get_mut(&(1, 0)).unwrap().tile.splines {
            s.pos[2] = z;
        }
        let mut assets = Assets::new(roots.omsi.clone(), roots.content.clone());
        assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road(4.0, false))));
        assets.splines.insert("splines\\ring.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road(4.0, true))));
        let mut ed = Editor::default();
        ed.open(doc);
        ed.content_dir = Some(roots.content.clone());
        ed.auto_junctions = true;
        ed.keep_height = true;
        ed.road_type = Some("Splines\\ring.sli".into());
        ed.build_roundabout(&mut assets, DVec3::new(c.x, c.y, 0.0), r);
        let doc = ed.doc.as_ref().unwrap();
        let splines: Vec<(TileKey, MapSpline)> = doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| (*k, s.clone()))).collect();
        let curve = |(k, s): &(TileKey, MapSpline)| omsi_geometry::SplineCurve::from_map(s, tile_origin(*k));
        // the ring: round, round where it was put, at the roads' height
        let ring: Vec<&(TileKey, MapSpline)> = splines.iter().filter(|s| s.1.file.eq_ignore_ascii_case("Splines\\ring.sli")).collect();
        assert!(!ring.is_empty());
        for s in &ring {
            let cv = curve(s);
            for i in 0..=10 {
                let p = cv.point_at(s.1.length * i as f64 / 10.0);
                assert!(((p.truncate() - c).length() - r).abs() < 0.05 && (p.z - z).abs() < 1e-6, "{p:?}");
            }
        }
        // a junction where each road meets it (twice for the road through), on the ring's line
        let plates: Vec<DVec2> = doc.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().filter(|o| crate::editor::is_own_junction(&o.file)).map(move |o| tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1]))).collect();
        assert_eq!(plates.len(), 3, "{plates:?}");
        assert!(plates.iter().all(|p| ((*p - c).length() - r).abs() < 0.5), "{plates:?}");
        // each road's end at a plate: along the radius, at the ring's height
        let roads_in: Vec<&(TileKey, MapSpline)> = splines.iter().filter(|s| s.1.file.eq_ignore_ascii_case("Splines\\road.sli")).collect();
        let mut mouths = 0;
        for s in &roads_in {
            let cv = curve(s);
            for (p, out, free) in [(cv.point_at(0.0), cv.heading_at(0.0) + 180.0, s.1.prev_id == 0), (cv.end_point(), cv.heading_at(s.1.length), s.1.next_id == 0)] {
                if !free || (p.truncate() - c).length() > r + 20.0 {
                    continue;
                }
                mouths += 1;
                let radial = roads::heading_of(p.truncate() - c);
                assert!(roads::signed_deg(out + 180.0 - radial).abs() < 0.5, "a road comes in at {out:.1}, the radius there is {radial:.1}");
                assert!((p.z - z).abs() < 1e-6, "{p:?}");
            }
        }
        assert_eq!(mouths, 3);
        // and no kink where a road was bent in: every joint along it carries straight on
        for a in &roads_in {
            if let Some(b) = splines.iter().find(|b| b.1.id == a.1.next_id) {
                let (ca, cb) = (curve(a), curve(b));
                assert!((ca.end_point() - cb.point_at(0.0)).length() < 0.01, "a gap");
                assert!(roads::signed_deg(ca.heading_at(a.1.length) - cb.heading_at(0.0)).abs() < 0.5, "a kink between {} and {}", a.1.id, b.1.id);
            }
        }
        let _ = std::fs::remove_dir_all(&roots.content);
    }
}
