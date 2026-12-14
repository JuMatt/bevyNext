//! The coconut palms: their trunks, and crowns of some thirty fronds each, from the young ones that
//! stand up out of the heart, over those that arch out and hang from their middle on, to the old
//! ones along the trunk.
//!
//! A frond is a rib bent by its own weight, with a hundred leaflets a side, each a strip a hand's
//! breadth wide that leaves the rib upwards and hangs at its end. From afar that is a blade with a
//! cut edge. Both are made here from the same shape, and lit by the same normals, so that the one can
//! go over into the other leaflet by leaflet (`MeshletMesh::from_foliage`), with no distance at which
//! a palm is exchanged for another.

use super::MeshBuilder;
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    pbr::experimental::meshlet::{MeshletFoliage, MeshletLeafLevel, MeshletMesh, MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::f32::consts::{PI, TAU};

/// How many palms there are to plant.
pub const PALMS: u32 = 5;

fn hash(seed: u32, k: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ k.wrapping_mul(0x85EB_CA77) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Height in metres of the palm of `seed`: twelve to twenty, one in five a young one, half that.
pub fn height(seed: u32) -> f32 {
    if seed % 5 == 4 { 6.0 + hash(seed, 1) * 3.0 } else { 12.0 + hash(seed, 1) * 8.0 }
}

/// How far the palm of `seed` leans: its crown stands 0.8 times this times its height to the
/// side (+x) of its foot. Odd seeds lean hard, the palms of the water's edge.
pub fn lean(seed: u32) -> f32 {
    [0.1, 0.42, 0.2, 0.62, 0.14][seed as usize % 5]
}

/// The middle of its crown, and how far that reaches, for what is told of it in its shader.
pub fn crown(seed: u32) -> Vec4 {
    Vec4::new(0.8 * lean(seed) * height(seed), height(seed), 0.0, 4.8)
}

/// Where the trunk's middle is at `t` of its way up.
pub fn spine(seed: u32, t: f32) -> Vec3 {
    let (height, lean) = (height(seed), lean(seed));
    // (it leans and curves back up towards the light; always towards +x: the planting turns that out
    // to sea along the shore, where coconut palms lean over the water for its light)
    Vec3::new(height * lean * (t * 1.6 - t * t * 0.8), height * t, 0.0)
}

/// The trunk.
pub fn trunk(seed: u32) -> Mesh {
    let mut b = MeshBuilder::default();
    let height = height(seed);
    const RINGS: usize = 48;
    const SIDES: usize = 12;
    for r in 0..=RINGS {
        let t = r as f32 / RINGS as f32;
        let centre = spine(seed, t);
        let (below, above) = (t * height, (1.0 - t) * height);
        // (slender; a swollen foot; the last half metre wrapped in the fibres of the fronds' feet)
        let foot = 1.0 - (below / 1.4).min(1.0);
        let radius = 0.165 - 0.045 * t + 0.16 * foot * foot + 0.09 * smooth(0.75, 0.1, above) - 0.07 * smooth(0.12, 0.0, above);
        let up = (spine(seed, (t + 0.01).min(1.0)) - spine(seed, (t - 0.01).max(0.0))).normalize();
        let side = up.cross(Vec3::Z).normalize_or(Vec3::X);
        let other = up.cross(side);
        for s in 0..=SIDES {
            let a = s as f32 / SIDES as f32 * TAU;
            let n = side * a.cos() + other * a.sin();
            // (the leaf scars' rings are the bark texture's: a photographed coconut trunk)
            b.vertex(centre + n * radius, n, [s as f32 / SIDES as f32, below / 1.1]);
        }
    }
    for r in 0..RINGS {
        for s in 0..SIDES {
            let a = (r * (SIDES + 1) + s) as u32;
            let c = a + (SIDES + 1) as u32;
            b.indices.extend_from_slice(&[a, c, a + 1, a + 1, c, c + 1]);
        }
    }
    b.into_mesh()
}

/// Columns of the fronds' texture: what is drawn in what colour ([`texture`]).
const COLUMNS: usize = 128;
const RIB: f32 = 2.0;
const GREEN: [f32; 2] = [5.0, 94.0];
const YELLOWING: [f32; 2] = [98.0, 109.0];
const DRY: [f32; 2] = [113.0, 118.0];
const NUTS: [f32; 2] = [121.0, 126.0];

fn column(range: [f32; 2], t: f32) -> f32 {
    (mix(range[0], range[1], t) + 0.5) / COLUMNS as f32
}

/// One frond: its rib, and how its leaflets stand on it.
struct Frond {
    seed: u32,
    /// 0 the youngest, 1 the oldest.
    age: f32,
    dry: bool,
    /// Along the rib, from its foot to its tip: where it is, which way it goes, which way its
    /// leaflets leave it to the side and which way is its upper face.
    points: Vec<[Vec3; 4]>,
    length: f32,
}

/// A place on a frond's blade: where it is, and the normal it is lit by.
type Place = (Vec3, Vec3);

impl Frond {
    const STATIONS: usize = 64;
    /// Where the leaflets begin: the stalk before that is bare.
    const STALK: f32 = 0.19;

    fn new(seed: u32, at: Vec3, azimuth: f32, age: f32, dry: bool) -> Self {
        let h = |k: u32| hash(seed, k);
        let degrees = PI / 180.0;
        let length = 5.7 * mix(0.6, 1.0, smooth(0.0, 0.3, age)) * (0.9 + 0.2 * h(1)) * if dry { 0.85 } else { 1.0 };
        // Which way it sets out, and how far its weight has bent it down by its end
        let start = if dry { -58.0 } else { 84.0 - 112.0 * age.powf(1.1) + 12.0 * (h(2) - 0.5) } * degrees;
        let bend = if dry { 26.0 } else { 34.0 + 76.0 * smooth(0.05, 0.5, age) - 26.0 * smooth(0.7, 1.0, age) + 16.0 * (h(3) - 0.5) } * degrees;
        // It swings aside a little, and turns about itself, one half of its leaflets hanging lower
        let aside = (h(4) - 0.5) * 0.55;
        let turn = (h(5) - 0.5) * 0.35;
        let turned = (h(6) - 0.5) * 1.5;
        let mut points = Vec::with_capacity(Self::STATIONS + 1);
        let mut p = at;
        for k in 0..=Self::STATIONS {
            let t = k as f32 / Self::STATIONS as f32;
            let up = (start - bend * t.powf(1.5)).max(-87.0 * degrees);
            let a = azimuth + aside * t * t;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let along = out * up.cos() + Vec3::Y * up.sin();
            let flat = Vec3::new(-a.sin(), 0.0, a.cos());
            let over = flat.cross(along);
            let over = if over.dot(Vec3::Y * up.cos() - out * up.sin()) < 0.0 { -over } else { over };
            let (s, c) = (turn + turned * t * t).sin_cos();
            points.push([p, along, flat * c + over * s, over * c - flat * s]);
            p += along * (length / Self::STATIONS as f32);
        }
        Self { seed, age, dry, points, length }
    }

    fn at(&self, t: f32) -> [Vec3; 4] {
        let x = t.clamp(0.0, 1.0) * Self::STATIONS as f32;
        let k = (x as usize).min(Self::STATIONS - 1);
        let (a, b, f) = (self.points[k], self.points[k + 1], x - k as f32);
        std::array::from_fn(|i| a[i].lerp(b[i], f))
    }

    /// How long a leaflet is at `u` of the way from the first to the last, in metres.
    fn leaflet(&self, u: f32) -> f32 {
        let longest = 1.12 * self.length / 5.7;
        longest * mix(0.42, 1.0, smooth(0.0, 0.3, u)) * mix(1.0, 0.3, smooth(0.42, 1.03, u)) * if self.dry { 0.8 } else { 1.0 }
    }

    /// A leaflet at `u` along the rib on `side` (-1 or 1): `count` places along its middle line, from
    /// the rib to its tip, `reach` times as long as it would be. `stray`: how it differs from its
    /// neighbours, three numbers round 0, half a unit either way.
    fn line<const N: usize>(&self, u: f32, side: f32, reach: f32, stray: Vec3) -> [Place; N] {
        let t = Self::STALK + (1.0 - Self::STALK) * u;
        let [p, along, across, over] = self.at(t);
        let young = 1.0 - smooth(0.05, 0.5, self.age);
        // Out to the side near the stalk, more and more forward towards the tip; up from the rib in
        // a shallow trough; and down again by its own weight, the older the more
        let angle = mix(1.08, 0.36, u.powf(1.4)) * (1.0 + 0.16 * stray.x);
        let lift = mix(0.14, 0.55, young) - 0.25 * u + 0.42 * stray.y;
        let lift = if self.dry { -0.9 + 0.5 * stray.y } else { lift };
        let hang = (mix(1.55, 0.45, young) + 0.5 * stray.z) * if self.dry { 1.6 } else { 1.0 };
        let way = along * angle.cos() + (across * side * lift.cos() + over * lift.sin()) * angle.sin();
        let long = self.leaflet(u) * reach;
        let step = long / (N - 1) as f32;
        let mut at = p;
        std::array::from_fn(|k| {
            let f = k as f32 / (N - 1) as f32;
            let d = (way - Vec3::Y * hang * (f * reach + 0.12).powf(1.35)).normalize();
            let here = at;
            let ahead = (way - Vec3::Y * hang * (f * reach + 0.5 * reach / (N - 1) as f32 + 0.12).powf(1.35)).normalize();
            at += ahead * step;
            // (the face it turns to the sky; leaning up, so that a crown is lit as a mass and not as
            // paper on edge)
            let face = d.cross(along).normalize_or(over);
            let face = if face.dot(over) < 0.0 { -face } else { face };
            (here, (face + Vec3::Y * 0.28).normalize())
        })
    }

    fn colour(&self, tone: f32) -> f32 {
        if self.dry {
            column(DRY, tone)
        } else if self.age > 0.86 && hash(self.seed, 8) < 0.5 {
            column(YELLOWING, tone)
        } else {
            column(GREEN, tone)
        }
    }
}

/// Every frond of the palm of `seed`.
fn fronds(seed: u32) -> Vec<Frond> {
    let h = |k: u32| hash(seed, k);
    let top = spine(seed, 1.0);
    let living = 27 + (h(20) * 7.0) as u32;
    let dry = 2 + (h(21) * 2.0) as u32;
    (0..living + dry)
        .map(|k| {
            let own = seed * 1000 + k * 16 + 3;
            // Spread round the crown by the golden angle, as fronds grow
            let azimuth = k as f32 * 2.399_963 + (hash(own, 11) - 0.5) * 0.35;
            let age = ((k as f32 + (hash(own, 12) - 0.5) * 1.4) / (living - 1) as f32).clamp(0.0, 1.0);
            let out = Vec3::new(azimuth.cos(), 0.0, azimuth.sin());
            let from = top + out * mix(0.02, 0.13, age.sqrt()) + Vec3::Y * mix(0.1, -0.42, age);
            Frond::new(own, from, azimuth, age, k >= living)
        })
        .collect()
}

/// Leaflets on each side of a frond.
const LEAFLETS: usize = 98;
/// The widest a leaflet is, in metres.
const WIDE: f32 = 0.056;

/// The share of its greatest width a leaflet has at `f` of its length.
fn taper(f: f32) -> f32 {
    (f / 0.1 + 0.45).min(1.0) * (1.0 - f).max(0.0).powf(0.62)
}

/// Which way a leaflet is wide, at a place on its middle line.
fn broad(line: &[Place], k: usize, along: Vec3) -> Vec3 {
    let (a, b) = (line[k.max(1) - 1].0, line[(k + 1).min(line.len() - 1)].0);
    let way = (b - a).normalize_or(Vec3::Y);
    way.cross(line[k].1).normalize_or(along)
}

/// The foliage of the palm of `seed`: its leaflets, its ribs and nuts, and the blades it is from afar.
pub fn foliage(seed: u32) -> MeshletMesh {
    let fronds = fronds(seed);
    let mut levels = [(10usize, 8usize), (6, 4), (4, 2)].map(|(points, _)| MeshletLeafLevel {
        points,
        triangles: match points {
            // (strips of two points a row; the last, a kite folded across its middle)
            4 => vec![[0, 1, 2], [2, 1, 3]],
            _ => (0..points as u32 / 2 - 1).flat_map(|r| [[2 * r, 2 * r + 2, 2 * r + 1], [2 * r + 1, 2 * r + 2, 2 * r + 3]]).collect(),
        },
        vertices: Vec::new(),
        until: 0.0,
    });
    let mut runs = Vec::new();
    let mut count = 0u32;
    for frond in &fronds {
        // The order they go in as the palm gets further away: every so many, all along the frond (the
        // golden ratio strews them evenly, however many are left)
        let mut order: Vec<usize> = (0..LEAFLETS * 2).collect();
        order.sort_by_key(|&k| ((k as f64 * 0.618_033_988_75).fract() * 1e9) as u64);
        for k in order {
            let (side, j) = ([-1.0f32, 1.0][k % 2], k / 2);
            let own = frond.seed * 977 + k as u32 * 7;
            let stray = Vec3::new(hash(own, 1), hash(own, 2), hash(own, 3)) - 0.5;
            let u = (j as f32 + 0.5 + (hash(own, 4) - 0.5) * 0.6) / LEAFLETS as f32;
            let reach = 0.88 + 0.24 * hash(own, 5);
            let along = frond.at(Frond::STALK + (1.0 - Frond::STALK) * u)[1];
            let tone = frond.colour(hash(own, 6));
            let wide = WIDE * mix(0.62, 1.0, frond.leaflet(u) / 1.12);
            let row = |out: &mut Vec<[f32; 8]>, place: Place, w: Vec3, f: f32| {
                for s in [-1.0f32, 1.0] {
                    let p = place.0 + w * s;
                    out.push([p.x, p.y, p.z, place.1.x, place.1.y, place.1.z, tone, f]);
                }
            };
            let fine: [Place; 5] = frond.line(u, side, reach, stray);
            for (r, &place) in fine.iter().enumerate() {
                let f = r as f32 / 4.0;
                row(&mut levels[0].vertices, place, broad(&fine, r, along) * wide * 0.5 * taper(f).max(0.04), f);
            }
            for r in [0usize, 2, 4] {
                let f = r as f32 / 4.0;
                // (as wide in all as the finer strip)
                row(&mut levels[1].vertices, fine[r], broad(&fine, r, along) * wide * 0.5 * (taper(f) * 1.06).max(0.04), f);
            }
            let (stem, middle, tip) = (fine[0], fine[2], fine[4]);
            let w = broad(&fine, 2, along) * wide * 0.5 * 1.42;
            for (place, at, f) in [(stem, stem.0, 0.0), (middle, middle.0 - w, 0.5), (middle, middle.0 + w, 0.5), (tip, tip.0, 1.0)] {
                levels[2].vertices.push([at.x, at.y, at.z, place.1.x, place.1.y, place.1.z, tone, f]);
            }
            count += 1;
        }
        runs.push(count);
    }
    // (from some forty metres on a leaflet is thinner than a pixel, and a frond of nothing else is
    // full of holes that crawl as one flies: by then its blades are whole behind them, and only then
    // do the leaflets go. `MeshletFoliage`: errors, of which two pixels' worth are allowed)
    levels[0].until = 0.045;
    levels[1].until = THIN[0];
    MeshletMesh::from_foliage(
        &MeshletFoliage {
            shell: &blades(&fronds),
            shell_in: [0.07, THIN[0]],
            shell_error: [1.5, 2.5],
            shell_simplify: 0.02,
            core_simplify: 0.004,
            core: &ribs(seed, &fronds),
            // (the nuts are to be seen for a while yet)
            core_until: 0.45,
            core_coarser: &[],
            shade: None,
            levels: &levels,
            patches: &runs,
            thin: THIN,
            keep_size: true,
        },
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    )
    .expect("a palm's foliage converts to a meshlet mesh")
}

/// The errors between which the leaflets go.
const THIN: [f32; 2] = [0.145, 0.75];

/// The fronds from afar: each two blades along its rib, their edges cut into teeth.
fn blades(fronds: &[Frond]) -> Mesh {
    let mut b = MeshBuilder::default();
    const TEETH: usize = 34;
    for frond in fronds {
        for side in [-1.0f32, 1.0] {
            let mut before: Option<[u32; 4]> = None;
            for k in 0..=TEETH {
                let u = (k as f32 / TEETH as f32).powf(1.04);
                let own = frond.seed * 31 + k as u32 * 5 + side as i32 as u32;
                // (between two bundles of leaflets the sky shows to half their length)
                let reach = if k % 2 == 1 { 0.93 + 0.14 * hash(own, 1) } else { 0.5 + 0.12 * hash(own, 1) };
                let stray = (Vec3::new(hash(own, 2), hash(own, 3), hash(own, 4)) - 0.5) * 0.5;
                let line: [Place; 4] = frond.line(u, side, reach, stray);
                let tone = frond.colour(0.3 + 0.4 * hash(own, 5));
                let row: [u32; 4] = std::array::from_fn(|r| b.vertex(line[r].0, line[r].1, [tone, r as f32 / 3.0 * reach]));
                if let Some(last) = before {
                    for r in 0..3 {
                        b.indices.extend_from_slice(&[last[r], row[r], last[r + 1], last[r + 1], row[r], row[r + 1]]);
                    }
                }
                before = Some(row);
            }
        }
        // (its bare stalk)
        let mut before: Option<[u32; 2]> = None;
        for k in 0..=2 {
            let [p, _, across, over] = frond.at(Frond::STALK * 1.1 * k as f32 / 2.0);
            let w = across * mix(0.06, 0.04, k as f32 / 2.0);
            let row = [b.vertex(p - w, over, [column([RIB; 2], 0.0), 0.2]), b.vertex(p + w, over, [column([RIB; 2], 0.0), 0.2])];
            if let Some(last) = before {
                b.indices.extend_from_slice(&[last[0], row[0], last[1], last[1], row[0], row[1]]);
            }
            before = Some(row);
        }
    }
    b.into_mesh()
}

/// What is seen between the leaflets: the ribs, and the nuts under the crown.
fn ribs(seed: u32, fronds: &[Frond]) -> Mesh {
    let mut b = MeshBuilder::default();
    for frond in fronds {
        const ROWS: usize = 14;
        let colour = if frond.dry { column(DRY, 0.4) } else { column([RIB; 2], 0.0) };
        let mut before: Option<[u32; 4]> = None;
        for k in 0..=ROWS {
            let t = k as f32 / ROWS as f32;
            let [p, _, across, over] = frond.at(t);
            // (broad and hollow where it clasps the trunk, a thread at the tip)
            let w = mix(0.034, 0.005, t.powf(0.7)) + 0.05 * smooth(0.1, 0.0, t);
            let corners = [(-across * w, -across * 0.7 + over * 0.7), (over * w * 0.5, over), (across * w, across * 0.7 + over * 0.7), (-over * w * 0.9, -over)];
            let row: [u32; 4] = std::array::from_fn(|r| b.vertex(p + corners[r].0, corners[r].1.normalize(), [colour, t]));
            if let Some(last) = before {
                for r in 0..4 {
                    let s = (r + 1) % 4;
                    b.indices.extend_from_slice(&[last[r], last[s], row[r], row[r], last[s], row[s]]);
                }
            }
            before = Some(row);
        }
    }
    // The nuts: two to four bunches, some green, some ripening
    let h = |k: u32| hash(seed, 300 + k);
    let top = spine(seed, 1.0);
    let bunches = 2 + (h(1) * 2.9) as u32;
    for bunch in 0..bunches {
        let azimuth = (bunch as f32 + 0.6 * h(10 + bunch)) / bunches as f32 * TAU;
        let out = Vec3::new(azimuth.cos(), 0.0, azimuth.sin());
        let ripe = h(20 + bunch);
        for nut in 0..5 + (h(30 + bunch) * 6.0) as u32 {
            let n = |k: u32| hash(seed * 131 + bunch * 17 + nut, 400 + k);
            let centre = top
                + out * (0.27 + 0.2 * n(1))
                + Vec3::new(n(2) - 0.5, 0.0, n(3) - 0.5) * 0.34
                - Vec3::Y * (0.4 + 0.42 * n(4));
            let r = 0.095 + 0.03 * n(5);
            let first = b.positions.len() as u32;
            const LAT: usize = 6;
            const LON: usize = 9;
            let colour = column(NUTS, (ripe + 0.3 * (n(6) - 0.5)).clamp(0.0, 1.0));
            for i in 0..=LAT {
                let v = i as f32 / LAT as f32 * PI;
                for k in 0..=LON {
                    let u = k as f32 / LON as f32 * TAU;
                    let n = Vec3::new(v.sin() * u.cos(), v.cos(), v.sin() * u.sin());
                    b.vertex(centre + n * r * Vec3::new(1.0, 1.22, 1.0), n, [colour, 0.5]);
                }
            }
            for i in 0..LAT as u32 {
                for k in 0..LON as u32 {
                    let a = first + i * (LON as u32 + 1) + k;
                    let c = a + LON as u32 + 1;
                    b.indices.extend_from_slice(&[a, a + 1, c, a + 1, c + 1, c]);
                }
            }
        }
    }
    b.into_mesh()
}

/// The fronds' colours: columns by what it is ([`GREEN`] and the rest), rows from a leaflet's foot to
/// its tip, paler at the one, dry at the other.
pub fn texture() -> Image {
    const ROWS: usize = 64;
    let mut data = vec![0u8; COLUMNS * ROWS * 4];
    let place = |x: f32, range: [f32; 2]| ((x - range[0]) / (range[1] - range[0])).clamp(0.0, 1.0);
    for y in 0..ROWS {
        for x in 0..COLUMNS {
            let (c, v) = (x as f32, y as f32 / (ROWS - 1) as f32);
            let blade = |c: Vec3| {
                let c = c * mix(1.22, 1.0, smooth(0.0, 0.3, v));
                c.lerp(Vec3::new(0.2, 0.15, 0.06), smooth(0.9, 1.0, v) * 0.5)
            };
            let colour = if c <= GREEN[0] - 1.5 {
                // (the rib: a pale yellow green, browner at its foot)
                Vec3::new(0.13, 0.1, 0.045).lerp(Vec3::new(0.135, 0.165, 0.048), smooth(0.0, 0.16, v))
            } else if c <= GREEN[1] + 1.5 {
                // (the deep, glossy green of coconut leaflets, some paler)
                blade(Vec3::new(0.026, 0.048, 0.013).lerp(Vec3::new(0.08, 0.117, 0.033), place(c, GREEN)))
            } else if c <= YELLOWING[1] + 1.5 {
                blade(Vec3::new(0.11, 0.13, 0.03).lerp(Vec3::new(0.22, 0.175, 0.05), place(c, YELLOWING)))
            } else if c <= DRY[1] + 1.2 {
                Vec3::new(0.16, 0.105, 0.055).lerp(Vec3::new(0.3, 0.21, 0.115), place(c, DRY))
            } else {
                Vec3::new(0.07, 0.11, 0.025).lerp(Vec3::new(0.28, 0.14, 0.035), place(c, NUTS))
            };
            let to_srgb = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
            data[(y * COLUMNS + x) * 4..(y * COLUMNS + x) * 4 + 4].copy_from_slice(&[to_srgb(colour.x), to_srgb(colour.y), to_srgb(colour.z), 255]);
        }
    }
    let mut image = Image::new(
        Extent3d { width: COLUMNS as u32, height: ROWS as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}
