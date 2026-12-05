//! Complex junctions: a junction made to measure from the roads that meet at it. Each road
//! that runs out of it is an *arm*: which way it leaves, the road type there (its lanes,
//! roadway, kerbs and footways, read from the type so they line up with the road), how
//! round the kerb is to the next arm, and whether it has a zebra crossing and a stop line.
//!
//! The junction is written as one scenery object, as OMSI 2 loads any crossing: a mesh of
//! asphalt, kerbs, footways and markings, a `[path]` for every way through it (each lane
//! coming in joined to the lanes going out of the other arms, footways round the corners
//! and over the crossings) and a `[splinehelper]` at each arm's end. The roads on the map
//! are cut back or carried on to the arms' ends; an arm with no road gets a short one. What
//! it was made from is kept beside the object (`<name>.junction.json`), so it can be opened
//! in the creator again and changed.
//!
//! Coordinates are metres in the junction's frame: its centre the origin, x east, y north;
//! headings in degrees clockwise from north, as on the map.

pub mod geom;
pub mod map;
pub mod mesh;
pub mod paths;

use std::path::{Path, PathBuf};

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::assets::SplineModel;
use crate::roads;

/// Which way traffic on a lane goes at an arm's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    /// Into the junction.
    In,
    /// Out of it.
    Out,
    Both,
}

/// A lane where an arm meets its road: across the arm (m, right of its middle looking out),
/// its height over the road's line, its width and kind (OMSI's: 0 cars, 1 pedestrians, 2 rails:
/// a tram's track).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub x: f64,
    pub z: f64,
    pub width: f64,
    pub kind: i32,
    pub way: Way,
}

/// How a footway's picture lies on it: the texture, its u at the footway's kerb side and at
/// its outer edge, at the kerb face's top and foot, and v per metre along.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootTex {
    pub file: PathBuf,
    pub u_kerb: f64,
    pub u_outer: f64,
    #[serde(default)]
    pub u_top: f64,
    pub u_foot: f64,
    pub v_per_m: f64,
}

/// A road's cross-section where it meets the junction, seen looking out along the arm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// The roadway's edges (the kerb lines), right of the middle: `left` < 0 < `right`.
    pub left: f64,
    pub right: f64,
    /// Footways past the kerbs (m wide, 0: none), and how high the kerb stands.
    pub walk_left: f64,
    pub walk_right: f64,
    pub kerb: f64,
    /// How high the roadway's surface lies over the road's line.
    pub road_z: f64,
    pub lanes: Vec<Lane>,
    pub foot_tex: Option<FootTex>,
}

impl Default for Profile {
    fn default() -> Self {
        // (a street of two lanes with footways, as the road maker's own starts)
        Profile {
            left: -3.5,
            right: 3.5,
            walk_left: 3.0,
            walk_right: 3.0,
            kerb: 0.15,
            road_z: 0.1,
            lanes: vec![
                Lane { x: -4.75, z: 0.25, width: 1.2, kind: 1, way: Way::Both },
                Lane { x: -1.75, z: 0.1, width: 3.15, kind: 0, way: Way::In },
                Lane { x: 1.75, z: 0.1, width: 3.15, kind: 0, way: Way::Out },
                Lane { x: 4.75, z: 0.25, width: 1.2, kind: 1, way: Way::Both },
            ],
            foot_tex: None,
        }
    }
}

impl Profile {
    /// The cross-section of a road type at an arm: `inward` when the spline runs into the
    /// junction (its end is there), `mirror` when it is laid mirrored. Lanes, kerbs and
    /// footways are read from its paths and drawn profile.
    pub fn read(model: &SplineModel, inward: bool, mirror: bool) -> Profile {
        let s = if inward != mirror { -1.0 } else { 1.0 };
        let def = &model.def;
        let mut lanes: Vec<Lane> = def
            .paths
            .iter()
            .filter(|p| p.kind == 0 || p.kind == 1 || p.kind == 2)
            .map(|p| {
                let way = match (p.direction, inward) {
                    (2, _) => Way::Both,
                    (0, false) | (1, true) => Way::Out,
                    _ => Way::In,
                };
                Lane { x: p.start[0] as f64 * s, z: p.start[2] as f64, width: p.width as f64, kind: p.kind, way: if p.kind == 1 { Way::Both } else { way } }
            })
            .collect();
        lanes.sort_by(|a, b| a.x.total_cmp(&b.x));
        // the drawn surfaces: (x0, x1, z0, z1, texture, u0, u1, v per metre), x0 < x1
        type Band = (f64, f64, f64, f64, usize, f64, f64, f64);
        let mut bands: Vec<Band> = Vec::new();
        for prof in &def.profiles {
            for w in prof.points.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                let (xa, xb) = (a.x as f64 * s, b.x as f64 * s);
                let (a, b, xa, xb) = if xa <= xb { (a, b, xa, xb) } else { (b, a, xb, xa) };
                bands.push((xa, xb, a.z as f64, b.z as f64, prof.texture, a.u as f64, b.u as f64, a.v_scale as f64));
            }
        }
        let cars: Vec<&Lane> = lanes.iter().filter(|l| l.kind == 0).collect();
        let road_z = if cars.is_empty() { bands.iter().filter(|b| b.0 <= 0.0 && b.1 >= 0.0).map(|b| b.2.min(b.3)).fold(f64::INFINITY, f64::min) } else { cars.iter().map(|l| l.z).sum::<f64>() / cars.len() as f64 };
        let road_z = if road_z.is_finite() { road_z } else { 0.0 };
        // the roadway: the level surfaces at the lanes' height, joined, round the lanes
        let lane_lo = cars.iter().map(|l| l.x - l.width / 2.0).fold(f64::INFINITY, f64::min);
        let lane_hi = cars.iter().map(|l| l.x + l.width / 2.0).fold(f64::NEG_INFINITY, f64::max);
        let (mid_lo, mid_hi) = if lane_lo.is_finite() { (lane_lo, lane_hi) } else { (-(model.half_width as f64).max(1.0), (model.half_width as f64).max(1.0)) };
        let mut flat: Vec<(f64, f64)> = bands.iter().filter(|b| (b.2 - road_z).abs() < 0.04 && (b.3 - road_z).abs() < 0.04 && b.1 - b.0 > 0.01).map(|b| (b.0, b.1)).collect();
        flat.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for (a, b) in flat {
            match merged.last_mut() {
                Some(m) if a <= m.1 + 0.05 => m.1 = m.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        let centre = (mid_lo + mid_hi) / 2.0;
        let (mut left, mut right) = merged.iter().find(|m| m.0 <= centre + 0.01 && m.1 >= centre - 0.01).copied().unwrap_or((mid_lo, mid_hi));
        // (lanes painted on a roadway narrower than they are still lie on the plate)
        left = left.min(mid_lo).min(-0.5);
        right = right.max(mid_hi).max(0.5);
        // a side: (kerb height, footway width, its picture) from the surfaces past the edge
        let side = |edge: f64, out: f64| -> (f64, f64, Option<FootTex>) {
            let past = |b: &Band| if out > 0.0 { (b.0 - edge, b.1 - edge) } else { (edge - b.1, edge - b.0) };
            let near: Vec<_> = bands.iter().filter(|b| { let (a, _) = past(b); a > -0.05 && a < 0.8 }).collect();
            let top = near.iter().map(|b| b.2.max(b.3)).fold(road_z, f64::max);
            let kerb = top - road_z;
            let walkers = lanes.iter().filter(|l| l.kind == 1 && (l.x - edge) * out > 0.0).map(|l| (l.x - edge).abs() * 2.0).fold(0.0, f64::max);
            if kerb < 0.03 {
                return (0.0, walkers.min(8.0), None);
            }
            // (the footway: the surfaces at the kerb's height running on from it)
            let mut reach = 0.0f64;
            let mut tops: Vec<_> = bands.iter().filter(|b| (b.2 - top).abs() < 0.06 && (b.3 - top).abs() < 0.06).map(|b| (past(b), b)).filter(|((a, _), _)| *a > -0.05).collect();
            tops.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
            let mut tex = None;
            let mut widest = 0.2;
            for ((a, b), band) in tops {
                if a > reach + 0.05 {
                    break;
                }
                // (the widest surface's picture: the paving, not the narrow top of the kerb)
                if b - a > widest {
                    widest = b - a;
                    // (u at the kerb's side and at the outer side of this surface)
                    let (u_in, u_out) = if out > 0.0 { (band.5, band.6) } else { (band.6, band.5) };
                    let file = def.textures.get(band.4).and_then(|_| model.materials.get(band.4)).and_then(|m| m.texture.clone());
                    // (the kerb's own face, where the profile has one: its u at the foot)
                    let face = bands.iter().find(|f| (f.0 - edge).abs() < 0.1 && (f.1 - edge).abs() < 0.1 && f.4 == band.4);
                    let (u_top, u_foot) = face.map(|f| if f.2 < f.3 { (f.6, f.5) } else { (f.5, f.6) }).unwrap_or((u_in, u_in));
                    tex = file.map(|file| FootTex { file, u_kerb: u_in, u_outer: u_out, u_top, u_foot, v_per_m: band.7.max(0.01) });
                }
                reach = reach.max(b);
            }
            (kerb, reach.max(walkers).min(8.0), tex)
        };
        let (kr, wr, tr) = side(right, 1.0);
        let (kl, wl, tl) = side(left, -1.0);
        Profile { left, right, walk_left: wl, walk_right: wr, kerb: kr.max(kl), road_z, lanes, foot_tex: tr.or(tl) }
    }

    pub fn cars(&self, way: Way) -> impl Iterator<Item = &Lane> {
        self.lanes.iter().filter(move |l| l.kind == 0 && (l.way == way || l.way == Way::Both))
    }

    /// Lanes coming in and going out.
    pub fn lane_counts(&self) -> (usize, usize) {
        (self.cars(Way::In).count(), self.cars(Way::Out).count())
    }

    pub fn roadway_width(&self) -> f64 {
        self.right - self.left
    }

    /// The footway lane on a side (`right`), the one nearest the kerb.
    pub fn walk_lane(&self, right: bool) -> Option<&Lane> {
        let edge = if right { self.right } else { self.left };
        self.lanes.iter().filter(|l| l.kind == 1 && (l.x > edge) == right && (l.x - edge).abs() > 0.05).min_by(|a, b| (a.x - edge).abs().total_cmp(&(b.x - edge).abs()))
    }
}

/// A lane at an arm's stop line, as the person lays it out: where it lies across the arm (m,
/// right of its middle looking out), how wide it is, which way it goes, and the arrows painted
/// on it (which ways traffic may turn from it). Turn lanes are lanes more here than the road
/// has: the roadway widens to them over the arm's taper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GateLane {
    /// Its name within its arm (paths are kept by it).
    pub id: u32,
    pub x: f64,
    pub width: f64,
    pub way: Way,
    /// [`arrow`] bits; None: as the lane's place and the arms round give.
    pub arrows: Option<u8>,
    /// Who it is for.
    pub kind: LaneKind,
}

impl Default for GateLane {
    fn default() -> Self {
        GateLane { id: 0, x: 0.0, width: 3.0, way: Way::In, arrows: None, kind: LaneKind::General }
    }
}

/// Who a lane at the stop line is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LaneKind {
    #[default]
    General,
    /// Buses only: its surface red, its ways through those of any lane.
    Bus,
    /// Bicycles: its surface green; no car's way runs along it (OMSI has no cyclists).
    Cycle,
}

/// How traffic at the junction is ruled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Control {
    /// Nobody gives way: who comes first goes first (ways that cross block each other).
    #[default]
    Open,
    /// The main road's arms go first; the others give way.
    Priority,
    /// Traffic lights: one light for each arm's lanes in, green in its stages.
    Lights,
}

/// A stage of the light program: the arms whose lanes in have green, and for how long.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stage {
    pub arms: Vec<u32>,
    pub secs: f64,
}

impl Default for Stage {
    fn default() -> Self {
        Stage { arms: Vec::new(), secs: 20.0 }
    }
}

/// The ways an arrow on a lane points.
pub mod arrow {
    pub const LEFT: u8 = 1;
    pub const STRAIGHT: u8 = 2;
    pub const RIGHT: u8 = 4;
    /// Back the way it came.
    pub const BACK: u8 = 8;
}

/// A corner's kerb drawn freely: a curve leaving this arm's kerb `ta` m out from the centre and
/// meeting the next arm's kerb `tb` m out, its pull along each kerb `la` and `lb` (a cubic
/// Bézier's handles).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Free {
    pub ta: f64,
    pub la: f64,
    pub tb: f64,
    pub lb: f64,
}

/// An island in the roadway the person draws: raised with a kerb (a refuge, a splitter, a
/// traffic island), or only painted (hatched).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Island {
    pub id: u32,
    /// Its outline (the junction's frame), either way round.
    #[serde(with = "pts")]
    pub pts: Vec<DVec2>,
    pub raised: bool,
    /// Its corners rounded this much (m).
    pub round: f64,
    /// Not raised: a patch of another surface laid on the road (cobbles, a coloured box)
    /// rather than hatching.
    pub area: bool,
    /// The picture of its top or its patch (a file); None: the footways' (or plain).
    pub surface: Option<String>,
}

impl Default for Island {
    fn default() -> Self {
        Island { id: 0, pts: Vec::new(), raised: true, round: 0.5, area: false, surface: None }
    }
}

/// A zebra crossing put anywhere: from `a` to `b` (where walkers step on and off), `width`
/// along the road.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crossing {
    pub id: u32,
    #[serde(with = "pt")]
    pub a: DVec2,
    #[serde(with = "pt")]
    pub b: DVec2,
    pub width: f64,
}

impl Default for Crossing {
    fn default() -> Self {
        Crossing { id: 0, a: DVec2::ZERO, b: DVec2::X * 6.0, width: 3.0 }
    }
}

/// A point kept as `[x, y]`.
mod pt {
    use glam::DVec2;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(p: &DVec2, s: S) -> Result<S::Ok, S::Error> {
        [p.x, p.y].serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DVec2, D::Error> {
        let [x, y] = <[f64; 2]>::deserialize(d)?;
        Ok(DVec2::new(x, y))
    }
}

/// Points kept as `[[x, y], …]`.
mod pts {
    use glam::DVec2;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(p: &[DVec2], s: S) -> Result<S::Ok, S::Error> {
        p.iter().map(|q| [q.x, q.y]).collect::<Vec<_>>().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<DVec2>, D::Error> {
        Ok(<Vec<[f64; 2]>>::deserialize(d)?.into_iter().map(|[x, y]| DVec2::new(x, y)).collect())
    }
}

/// A way through the junction from a lane coming in to a lane going out: (arm, lane) ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LinkKey {
    pub from: (u32, u32),
    pub to: (u32, u32),
}

/// One road running out of the junction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arm {
    /// Its name in the junction (paths are kept by it).
    pub id: u32,
    /// The way it leaves the junction.
    pub heading: f64,
    /// Its middle line runs this far right of the centre (m): roads that do not all meet at
    /// one point.
    pub shift: f64,
    /// From the centre to its end (m); None: as short as its corners and markings allow.
    pub length: Option<f64>,
    /// The road type that joins it (`Splines\...sli`).
    pub road: String,
    pub profile: Profile,
    /// The kerb's radius round the corner to the next arm clockwise (m).
    pub corner: f64,
    /// That corner drawn freely instead (see [`Free`]).
    pub corner_free: Option<Free>,
    /// A slip lane of this width (m) cut off by an island round that corner.
    pub slip: Option<f64>,
    /// The footway round that corner this wide (m) rather than the roads' own.
    pub corner_walk: Option<f64>,
    pub crosswalk: bool,
    /// Where the crossing's near edge lies, m out from the centre; None: by the corners.
    pub crosswalk_at: Option<f64>,
    /// How wide the crossing is along the road; None: the junction's.
    pub crosswalk_w: Option<f64>,
    pub stop_line: bool,
    /// Where the stop line lies, m out from the centre; None: after the crossing.
    pub stop_at: Option<f64>,
    /// The lanes at the stop line; empty: the road's own.
    pub lanes: Vec<GateLane>,
    /// How long the stop line's layout holds before it turns into the road's (m); and how
    /// long that change takes. None: as the lanes need (none when they are the road's).
    pub hold: Option<f64>,
    pub taper: Option<f64>,
    /// How the arm climbs going out (rise per metre; − falls): arms at different heights.
    pub grade: f64,
    /// The kerb round the corner after this arm this high (m) rather than the roads' own.
    pub corner_kerb: Option<f64>,
}

impl Default for Arm {
    fn default() -> Self {
        Arm {
            id: 0,
            heading: 0.0,
            shift: 0.0,
            length: None,
            road: String::new(),
            profile: Profile::default(),
            corner: 6.0,
            corner_free: None,
            slip: None,
            corner_walk: None,
            crosswalk: true,
            crosswalk_at: None,
            crosswalk_w: None,
            stop_line: true,
            stop_at: None,
            lanes: Vec::new(),
            hold: None,
            taper: None,
            grade: 0.0,
            corner_kerb: None,
        }
    }
}

impl Arm {
    pub fn dir(&self) -> DVec2 {
        roads::dir(self.heading)
    }

    pub fn right_v(&self) -> DVec2 {
        roads::right(self.heading)
    }

    /// A point of the arm: `t` out along it, `x` across (right of its middle).
    pub fn at(&self, t: f64, x: f64) -> DVec2 {
        self.dir() * t + self.right_v() * (self.shift + x)
    }

    /// Where a point lies along the arm and across it: (t, x).
    pub fn local(&self, p: DVec2) -> (f64, f64) {
        (p.dot(self.dir()), p.dot(self.right_v()) - self.shift)
    }

    /// The lanes at the stop line: the person's, or the road's own (named 1, 2, … from the
    /// left).
    pub fn gate_lanes(&self) -> Vec<GateLane> {
        if !self.lanes.is_empty() {
            return self.lanes.clone();
        }
        let mut cars: Vec<&Lane> = self.profile.lanes.iter().filter(|l| l.kind == 0).collect();
        cars.sort_by(|a, b| a.x.total_cmp(&b.x));
        cars.iter().enumerate().map(|(i, l)| GateLane { id: i as u32 + 1, x: l.x, width: l.width, way: if l.way == Way::Out { Way::Out } else { Way::In }, arrows: None, kind: LaneKind::General }).collect()
    }

    /// The lanes made the person's own, to be changed (the road's own taken as they are).
    pub fn own_lanes(&mut self) -> &mut Vec<GateLane> {
        if self.lanes.is_empty() {
            self.lanes = self.gate_lanes();
        }
        &mut self.lanes
    }

    /// A name for a new lane of this arm.
    pub fn new_lane_id(&self) -> u32 {
        self.gate_lanes().iter().map(|l| l.id).max().unwrap_or(0) + 1
    }

    /// The crossing's width along the road.
    pub fn crosswalk_width(&self, j: &Junction) -> f64 {
        self.crosswalk_w.unwrap_or(j.crosswalk_width)
    }
}

/// The whole junction: what the creator edits and what is kept beside the object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Junction {
    pub version: u32,
    /// Round the centre clockwise (see [`Junction::sort`]).
    pub arms: Vec<Arm>,
    /// How wide the zebra crossings are along the road (m).
    pub crosswalk_width: f64,
    /// The roadway's slope: rise per metre east and north. Set from the roads' heights.
    pub slope: [f64; 2],
    /// Traffic keeps left (the map's).
    pub left_hand: bool,
    pub islands: Vec<Island>,
    pub crossings: Vec<Crossing>,
    /// Ways through the junction taken away from those the lanes' arrows give, and added.
    pub cut: Vec<LinkKey>,
    pub added: Vec<LinkKey>,
    /// Ways drawn bent: the pull of their curve at the start and the end (m).
    pub bends: Vec<(LinkKey, [f64; 2])>,
    /// The last name given to an arm, island or crossing.
    pub last_id: u32,
    /// Its name, saved as an object of its own (`Sceneryobjects\openMapper\Junctions\<name>`).
    pub name: String,
    pub control: Control,
    /// The main road's arms (with [`Control::Priority`]).
    pub major: Vec<u32>,
    /// The light program (with [`Control::Lights`]); empty: opposite arms together.
    pub stages: Vec<Stage>,
    /// Between stages: yellow, then red all round (s).
    pub yellow: f64,
    pub all_red: f64,
    /// The roadway's picture (a file); None: the editor's junction asphalt.
    pub asphalt: Option<String>,
    /// The kerb lowered where a crossing meets the footway, with a ramp either side.
    pub dropped_kerbs: bool,
    /// Trams turn from every arm with track into every other (else only straight on).
    pub tram_turns: bool,
}

impl Default for Junction {
    fn default() -> Self {
        Junction {
            version: 3,
            arms: Vec::new(),
            crosswalk_width: 3.0,
            slope: [0.0, 0.0],
            left_hand: false,
            islands: Vec::new(),
            crossings: Vec::new(),
            cut: Vec::new(),
            added: Vec::new(),
            bends: Vec::new(),
            last_id: 0,
            name: String::new(),
            control: Control::Open,
            major: Vec::new(),
            stages: Vec::new(),
            yellow: 3.0,
            all_red: 2.0,
            asphalt: None,
            dropped_kerbs: true,
            tram_turns: true,
        }
    }
}

/// Whether an object is a junction the creator wrote (`Sceneryobjects\openMapper\<map>\cj_…`);
/// the old junction editor's custom junctions (`…\openMapper\Junctions\cj_…`) are not.
pub fn is_creator_object(file: &str) -> bool {
    let f = file.to_lowercase();
    f.contains("\\openmapper\\") && f.contains("\\cj_") && !f.contains("\\openmapper\\junctions\\")
}

/// Whether an object is a junction saved from the editor under a name
/// (`Sceneryobjects\openMapper\Junctions\<name>\…`, not the old editor's `cj_…`).
pub fn is_saved_junction(file: &str) -> bool {
    let f = file.to_lowercase();
    f.contains("\\openmapper\\junctions\\") && !f.contains("\\openmapper\\junctions\\cj_")
}

/// The least angle between two neighbouring arms the creator lets them have (degrees).
pub const MIN_GAP: f64 = 20.0;

impl Junction {
    /// The arms in order round the centre clockwise from north; gives back where each one went.
    pub fn sort(&mut self) -> Vec<usize> {
        self.name_all();
        for a in &mut self.arms {
            a.heading = roads::norm_deg(a.heading);
        }
        let mut order: Vec<usize> = (0..self.arms.len()).collect();
        order.sort_by(|&a, &b| self.arms[a].heading.total_cmp(&self.arms[b].heading));
        let arms = std::mem::take(&mut self.arms);
        let mut slots = vec![0; arms.len()];
        let mut arms: Vec<Option<Arm>> = arms.into_iter().map(Some).collect();
        for (new, &old) in order.iter().enumerate() {
            self.arms.push(arms[old].take().unwrap());
            slots[old] = new;
        }
        slots
    }

    /// A new name for an arm, island or crossing.
    pub fn new_id(&mut self) -> u32 {
        let top = self.arms.iter().map(|a| a.id).chain(self.islands.iter().map(|i| i.id)).chain(self.crossings.iter().map(|c| c.id)).max().unwrap_or(0);
        self.last_id = self.last_id.max(top) + 1;
        self.last_id
    }

    /// Everything without a name (or with one another has) given one.
    pub fn name_all(&mut self) {
        let mut seen = std::collections::HashSet::new();
        for k in 0..self.arms.len() {
            if self.arms[k].id == 0 || !seen.insert(self.arms[k].id) {
                let id = self.new_id();
                self.arms[k].id = id;
                seen.insert(id);
            }
        }
        let mut seen = std::collections::HashSet::new();
        for k in 0..self.islands.len() {
            if self.islands[k].id == 0 || !seen.insert(self.islands[k].id) {
                let id = self.new_id();
                self.islands[k].id = id;
                seen.insert(id);
            }
        }
        let mut seen = std::collections::HashSet::new();
        for k in 0..self.crossings.len() {
            if self.crossings[k].id == 0 || !seen.insert(self.crossings[k].id) {
                let id = self.new_id();
                self.crossings[k].id = id;
                seen.insert(id);
            }
        }
    }

    /// The arm of a name, by its place in the order round.
    pub fn arm_at(&self, id: u32) -> Option<usize> {
        self.arms.iter().position(|a| a.id == id)
    }

    /// A junction of `n` arms of one road type evenly round, the first heading `first`.
    pub fn even(n: usize, first: f64, road: &str, profile: &Profile) -> Junction {
        let mut j = Junction::default();
        for i in 0..n {
            j.arms.push(Arm { heading: roads::norm_deg(first + 360.0 * i as f64 / n as f64), road: road.to_string(), profile: profile.clone(), ..Default::default() });
        }
        j.sort();
        j
    }

    /// The narrowest gap between neighbouring arms (degrees).
    pub fn sharpest(&self) -> f64 {
        let n = self.arms.len();
        (0..n).map(|i| roads::norm_deg(self.arms[(i + 1) % n].heading - self.arms[i].heading)).map(|g| if g == 0.0 && n > 1 { 0.0 } else { g }).fold(360.0, f64::min)
    }

    pub fn spec_path(sco: &Path) -> PathBuf {
        sco.with_extension("junction.json")
    }

    /// What a junction object was made from, when the creator made it.
    pub fn read(sco: &Path) -> Option<Junction> {
        let text = std::fs::read_to_string(Self::spec_path(sco)).ok()?;
        serde_json::from_str(&text).map_err(|e| log::warn!("{}: {e}", sco.display())).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road type as the road maker writes it, read as an OMSI spline.
    pub(crate) fn model(spec: &crate::road_maker::RoadSpec) -> SplineModel {
        let text = spec.sli();
        let cfg = omsi_cfg::CfgFile::from_str("t.sli", &text);
        let def = omsi_scenery::sli::Spline::parse(&cfg);
        let half = def.profiles.iter().flat_map(|p| p.points.iter()).map(|p| p.x.abs()).fold(0.0, f32::max);
        let materials = def.textures.iter().map(|t| crate::assets::Material { texture: Some(PathBuf::from(&t.file)), color: [1.0; 4], alpha: crate::assets::Alpha::Opaque, glow: None }).collect();
        SplineModel { def, materials, half_width: half }
    }

    #[test]
    fn a_road_types_lanes_kerbs_and_footways_are_read_the_way_the_arm_looks() {
        let spec = crate::road_maker::RoadSpec { lanes_fwd: 2, lanes_back: 1, lane_width: 3.0, footway: 2.5, footway_right: Some(4.0), kerb: 0.15, roadway_tex: "a.png".into(), footway_tex: "f.png".into(), ..Default::default() };
        let m = model(&spec);
        // the spline starts at the junction and runs out: its own right is the arm's right
        let p = Profile::read(&m, false, false);
        assert!((p.left + 4.5).abs() < 1e-3 && (p.right - 4.5).abs() < 1e-3, "{p:?}");
        assert!((p.kerb - 0.15).abs() < 1e-3 && (p.road_z - 0.1).abs() < 1e-3, "{p:?}");
        assert!((p.walk_left - 2.5).abs() < 1e-3 && (p.walk_right - 4.0).abs() < 1e-3, "{p:?}");
        // (two lanes with the spline's way: going out of the junction)
        assert_eq!(p.lane_counts(), (1, 2));
        assert!(p.cars(Way::Out).all(|l| l.x > -1e-6) && p.cars(Way::In).all(|l| l.x < 0.0));
        let ft = p.foot_tex.clone().expect("the footway's picture");
        assert!((ft.u_kerb - 0.953).abs() < 1e-3 && (ft.u_outer - 0.187).abs() < 1e-3 && (ft.u_top - 0.953).abs() < 1e-3 && (ft.u_foot - 0.995).abs() < 1e-3, "{ft:?}");
        assert!(p.walk_lane(true).unwrap().x > 4.5 && p.walk_lane(false).unwrap().x < -4.5);
        // the same road arriving (its end at the junction): sides and ways swap
        let q = Profile::read(&m, true, false);
        assert!((q.walk_left - 4.0).abs() < 1e-3 && (q.walk_right - 2.5).abs() < 1e-3);
        assert_eq!(q.lane_counts(), (2, 1));
        assert!(q.cars(Way::In).all(|l| l.x < 1e-6));
    }

    #[test]
    fn a_country_road_has_no_kerb_and_arms_are_kept_in_order_round() {
        let spec = crate::road_maker::RoadSpec { footway: 0.0, kerb: 0.0, roadway_tex: "a.png".into(), ..Default::default() };
        let p = Profile::read(&model(&spec), false, false);
        assert_eq!((p.kerb, p.walk_left, p.walk_right), (0.0, 0.0, 0.0));
        let mut j = Junction::default();
        for h in [200.0, -10.0, 90.0] {
            j.arms.push(Arm { heading: h, ..Default::default() });
        }
        let slots = j.sort();
        assert_eq!(j.arms.iter().map(|a| a.heading).collect::<Vec<_>>(), vec![90.0, 200.0, 350.0]);
        assert_eq!(slots, vec![1, 2, 0]);
        assert!((j.sharpest() - 100.0).abs() < 1e-9);
        let even = Junction::even(5, 10.0, "r", &Profile::default());
        assert!((even.sharpest() - 72.0).abs() < 1e-9);
        // the creator's own objects, not the old editor's custom junctions or automatic plates
        assert!(is_creator_object("Sceneryobjects\\openMapper\\My_map\\cj_0a1b\\cj_0a1b.sco"));
        assert!(!is_creator_object("Sceneryobjects\\openMapper\\Junctions\\cj_My_T\\cj_My_T.sco"));
        assert!(!is_creator_object("Sceneryobjects\\openMapper\\My_map\\junction_00ff.sco"));
    }
}
