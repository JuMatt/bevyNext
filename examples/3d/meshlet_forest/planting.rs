//! Where the grown plants stand (`docs/trade_wind/grow_trees.py`): a closed cover of crowns over
//! every slope that holds soil, as the island's is from the air.
//!
//! The plants go in by size. The large crowns first, as close as they grow; then the middling
//! ones where those leave room, the small ones between them, and shrubs and fern thickets wherever
//! the ground is still open: crests, walls, clearings. Distances are measured along the ground,
//! not on the map, so a slope of sixty degrees carries twice as many plants as the map shows and
//! closes as a plain does.
//!
//! Everything is drawn from hashes of places on the map and looked up with a margin round the
//! block, so a block comes out the same whichever is planted first, and its large trees the same
//! whether or not the small plants are wanted too.

use super::tahiti::{BlockTrees, Dem, DrawnGround, Sort, TreeKind, BLOCK, BLOCK_CELLS, TREE_CELL, dry_foot, fbm, flutes, palm_density};
use bevy::{pbr::experimental::meshlet::MeshletCell, prelude::*};

/// The ground is sampled this many metres apart, and what grows there every other sample.
const STEP: f32 = 4.0;
/// How far round a place its ground is compared with, to tell crests from hollows, in metres.
const RING: f32 = 28.0;

/// What grows at a place.
#[derive(Clone, Copy, Default)]
struct Place {
    /// The forest's cover, 0 to 1 ([`Dem::forest_cover`]).
    cover: f32,
    /// How tall it grows, 0 to 1.
    stature: f32,
    /// Rise over run, over some sixteen metres.
    slope: f32,
    /// Metres above the ground [`RING`] metres round it: crests above 0, hollows below.
    ridge: f32,
    /// How far anything may grow here at all (no sea, river, beach, village).
    wild: f32,
    /// Coconut palms ([`palm_density`]).
    palm: f32,
    height: f32,
}

/// A block's ground, with a margin.
struct Lay {
    corner: Vec2,
    side: usize,
    ground: Vec<f32>,
    /// Every other sample each way.
    places: Vec<Place>,
}

impl Lay {
    fn new(dem: &Dem, key: (i32, i32), margin: f32) -> Self {
        let margin = ((margin + RING) / (2.0 * STEP)).ceil() * 2.0 * STEP;
        let corner = Vec2::new(key.0 as f32, key.1 as f32) * BLOCK - margin;
        let side = ((BLOCK + 2.0 * margin) / STEP) as usize + 1;
        let at = |i: usize, j: usize| corner + Vec2::new(i as f32, j as f32) * STEP;
        let mut ground = Vec::with_capacity(side * side);
        for j in 0..side {
            for i in 0..side {
                let p = at(i, j);
                ground.push(dem.ground_at(p.x, p.y, STEP));
            }
        }
        let half = side.div_ceil(2);
        let ring = (RING / STEP) as usize;
        let mut places = vec![Place::default(); half * half];
        let g = |i: isize, j: isize| ground[j.clamp(0, side as isize - 1) as usize * side + i.clamp(0, side as isize - 1) as usize];
        for hj in 0..half {
            for hi in 0..half {
                let (i, j) = (hi as isize * 2, hj as isize * 2);
                let p = at(i as usize, j as usize);
                let height = g(i, j);
                if height < 0.6 || dem.model(p.x, p.y) <= 0.5 {
                    continue;
                }
                let slope = Vec2::new(g(i + 2, j) - g(i - 2, j), g(i, j + 2) - g(i, j - 2)).length() / (4.0 * STEP);
                let (r, d) = (ring as isize, (ring as f32 * 0.707) as isize);
                let around = (g(i + r, j) + g(i - r, j) + g(i, j + r) + g(i, j - r) + g(i + d, j + d) + g(i - d, j + d) + g(i + d, j - d) + g(i - d, j - d)) / 8.0;
                let inland = dem.inland_distance(p.x, p.y);
                let dry = ((dem.rivers.clearance(p.x, p.y) - 0.5) / 0.3).clamp(0.0, 1.0);
                let open = dem.glade(p.x, p.y).min(dem.bare(p.x, p.y));
                places[hj * half + hi] = Place {
                    cover: dem.forest_cover(p.x, p.y),
                    stature: dem.stature(p.x, p.y),
                    slope,
                    ridge: height - around,
                    wild: dry * ((open - 0.4) / 0.4).clamp(0.0, 1.0) * ((inland - 28.0) / 25.0).clamp(0.0, 1.0) * (1.0 - dem.mud(p.x, p.y)),
                    palm: palm_density(dem, p.x, p.y),
                    height,
                };
            }
        }
        Self { corner, side, ground, places }
    }

    fn ground(&self, p: Vec2) -> f32 {
        let q = ((p - self.corner) / STEP).clamp(Vec2::ZERO, Vec2::splat(self.side as f32 - 1.001));
        let (i, j) = (q.x as usize, q.y as usize);
        let f = q - Vec2::new(i as f32, j as f32);
        let row = |j: usize| self.ground[j * self.side + i] * (1.0 - f.x) + self.ground[j * self.side + i + 1] * f.x;
        row(j) * (1.0 - f.y) + row(j + 1) * f.y
    }

    /// The ground's normal, over some eight metres.
    fn normal(&self, p: Vec2) -> Vec3 {
        let d = STEP;
        let x = self.ground(p + Vec2::X * d) - self.ground(p - Vec2::X * d);
        let z = self.ground(p + Vec2::Y * d) - self.ground(p - Vec2::Y * d);
        Vec3::new(-x, 2.0 * d, -z).normalize()
    }

    fn place(&self, p: Vec2) -> Place {
        let half = self.side.div_ceil(2);
        let q = ((p - self.corner) / (2.0 * STEP)).round().clamp(Vec2::ZERO, Vec2::splat(half as f32 - 1.0));
        self.places[q.y as usize * half + q.x as usize]
    }
}

/// A plant that stands, or may.
#[derive(Clone, Copy)]
struct Plant {
    at: Vec3,
    /// Its crown's radius.
    radius: f32,
    kind: usize,
    scale: f32,
    seed: u32,
}

/// Plants looked up by where they are.
struct Near {
    corner: Vec2,
    cell: f32,
    side: usize,
    first: Vec<u32>,
    next: Vec<u32>,
    plants: Vec<Plant>,
}

impl Near {
    fn new(corner: Vec2, size: f32, cell: f32) -> Self {
        let side = (size / cell) as usize + 2;
        Self { corner, cell, side, first: vec![u32::MAX; side * side], next: Vec::new(), plants: Vec::new() }
    }

    fn slot(&self, p: Vec2) -> (isize, isize) {
        let q = (p - self.corner) / self.cell;
        (q.x.floor() as isize, q.y.floor() as isize)
    }

    fn push(&mut self, plant: Plant) {
        let (i, j) = self.slot(plant.at.xz());
        if i < 0 || j < 0 || i as usize >= self.side || j as usize >= self.side {
            return;
        }
        let slot = j as usize * self.side + i as usize;
        self.next.push(self.first[slot]);
        self.first[slot] = self.plants.len() as u32;
        self.plants.push(plant);
    }

    /// Whether `test` holds for any plant within `reach` (on the map) of `p`.
    fn any(&self, p: Vec2, reach: f32, mut test: impl FnMut(&Plant) -> bool) -> bool {
        let (i0, j0) = self.slot(p - reach);
        let (i1, j1) = self.slot(p + reach);
        for j in j0.max(0)..=j1.min(self.side as isize - 1) {
            for i in i0.max(0)..=i1.min(self.side as isize - 1) {
                let mut k = self.first[j as usize * self.side + i as usize];
                while k != u32::MAX {
                    if test(&self.plants[k as usize]) {
                        return true;
                    }
                    k = self.next[k as usize];
                }
            }
        }
        false
    }
}

fn mix(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^ (v >> 16)
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The sizes of plants, the largest first: how far apart they stand along the ground, and how far
/// outside the block they must be known for the smaller ones' sake.
const GAPS: [f32; 4] = [7.4, 5.0, 3.1, 1.9];
const MARGINS: [f32; 4] = [38.0, 23.0, 11.0, 0.0];
/// The same when the two smallest sizes are left out.
const MARGINS_FAR: [f32; 2] = [17.0, 0.0];

/// The plants of a block, by cell, and by kind in each. The small trees, the shrubs and the ferns
/// only where `fine`.
pub fn plant_block(dem: &Dem, kinds: &[TreeKind], key: (i32, i32), fine: bool) -> BlockTrees {
    let cells = (BLOCK_CELLS * BLOCK_CELLS) as usize;
    let margins: &[f32] = if fine { &MARGINS } else { &MARGINS_FAR };
    let lay = Lay::new(dem, key, margins[0] + GAPS[0]);
    if lay.places.iter().all(|place| place.wild <= 0.0 && place.cover <= 0.0 && place.palm <= 0.0) {
        return vec![Vec::new(); cells];
    }
    let of = |sort: Sort| -> Vec<usize> { (0..kinds.len()).filter(|&k| kinds[k].grown.is_some_and(|g| g.sort == sort)).collect() };
    let [mape, purau, albizia, small, scrub, fern] = [Sort::Mape, Sort::Purau, Sort::Albizia, Sort::Small, Sort::Scrub, Sort::Fern].map(of);
    let palms: Vec<usize> = (0..kinds.len()).filter(|&k| kinds[k].palm).collect();
    let corner = Vec2::new(key.0 as f32, key.1 as f32) * BLOCK;
    let reach = margins[0] + 1.0;
    let mut standing = Near::new(corner - reach, BLOCK + 2.0 * reach, 8.0);

    for (size, &margin) in margins.iter().enumerate() {
        let gap = GAPS[size];
        let spacing = gap * 0.5;
        let reach = margin + gap;
        let mut wanted = Near::new(corner - reach, BLOCK + 2.0 * reach, gap);
        let from = ((corner - reach) / spacing).floor().as_ivec2();
        let to = ((corner + BLOCK + reach) / spacing).ceil().as_ivec2();
        for gj in from.y..to.y {
            for gi in from.x..to.x {
                let seed = mix((gi as u32).wrapping_mul(73_856_093) ^ (gj as u32).wrapping_mul(19_349_663) ^ (size as u32 * 0x9e37_79b9));
                let h = |k: u32| mix(seed ^ k.wrapping_mul(0x85eb_ca6b)) as f32 / u32::MAX as f32;
                let p = (Vec2::new(gi as f32, gj as f32) + Vec2::new(h(1), h(2))) * spacing;
                let place = lay.place(p);
                if place.height < 0.6 {
                    continue;
                }
                let Place { cover, stature, slope, ridge, wild, palm, height } = place;
                // (an atoll's motus have what the sea and the birds bring: coconuts in groves, a low wood
                // of a few kinds between them, pale shrubs; no albizia, no ferns)
                let motu = if dem.on_atoll(p.x, p.y) { 1.0 } else { 0.0 };
                let grove = if motu > 0.0 { Dem::grove(p.x, p.y) } else { 0.0 };
                // Where a tree has come down: light gets in, and low growth with it
                let gap = smooth(0.2, 0.3, fbm(p.x / 38.0 - 21.0, p.y / 38.0 + 8.0, 2));
                let cover = cover * (1.0 - [0.9, 0.7, 0.3, 0.0][size] * gap);
                // Crests carry no tall trees: wind, and a soil a hand deep
                let crest = smooth(3.0, 11.0, ridge) * smooth(60.0, 260.0, height);
                let hollow = smooth(2.0, 12.0, -ridge);
                // (patches of one kind of tree, hundreds of metres across: slopes are not mixed
                // evenly, and their greens differ from a distance)
                let patch = fbm(p.x / 260.0 + 11.0, p.y / 260.0 - 5.0, 3);
                // (and stands of one age: old woods of wide crowns, younger ones of small ones)
                let age = 0.76 + 0.54 * smooth(-0.14, 0.2, fbm(p.x / 210.0 + 31.0, p.y / 210.0 + 9.0, 2));
                let pick = |group: &[usize]| group[((h(4) * group.len() as f32) as usize).min(group.len() - 1)];
                let (group, chance, grow) = match size {
                    0 => {
                        let chance = smooth(0.2, 0.6, cover) * smooth(1.25, 0.75, slope) * (1.0 - crest) * smooth(0.3, 0.65, stature);
                        // Albizia stands in drifts on the open lower slopes
                        let drift = (1.0 - motu) * smooth(0.12, 0.24, patch) * smooth(750.0, 450.0, height) * smooth(1.0, 0.6, slope);
                        let chance = chance * (1.0 - grove);
                        // (one in a dozen stands over the rest)
                        let giant = if h(8) < 0.08 { 0.45 } else { 0.0 };
                        (if h(3) < 0.75 * drift { &albizia } else { &mape }, chance * 0.9, (0.7 + 0.5 * h(6) + 0.1 * hollow) * age + giant)
                    }
                    1 => {
                        if h(3) < palm * 1.6 && !palms.is_empty() {
                            (&palms, 1.0, 0.85 + 0.3 * h(6))
                        } else {
                            let chance = smooth(0.1, 0.4, cover) * smooth(1.9, 1.2, slope) * (1.0 - 0.65 * crest) * smooth(0.12, 0.35, stature);
                            let pale = 0.55 + 1.6 * fbm(p.x / 170.0 - 7.0, p.y / 170.0 + 3.0, 2);
                            let (group, grow) = if h(3) < pale { (&purau, 0.8 + 0.5 * h(6)) } else { (&mape, 0.56 + 0.22 * h(6)) };
                            (group, chance * (1.0 - 0.85 * grove), grow * (0.5 + 0.5 * age))
                        }
                    }
                    2 => (&small, smooth(0.04, 0.3, cover) * smooth(2.9, 2.0, slope) * (1.0 - 0.4 * crest) * (1.0 - 0.75 * grove), 0.75 + 0.6 * h(6)),
                    _ => {
                        // Whatever is left: ferns on the crests and the sunny steeps, shrubs
                        // else; nothing on bare walls
                        let holds = smooth(4.4, 3.0, slope);
                        let ferny = 0.3 + 0.45 * crest + 1.5 * fbm(p.x / 60.0 + 3.0, p.y / 60.0 - 1.0, 3) + 0.2 * smooth(0.7, 1.4, slope);
                        // (under a grove light gets to the ground: a low growth with sand between)
                        let under = 1.0 - 0.5 * motu * grove;
                        (if h(3) + motu < ferny { &fern } else { &scrub }, wild * holds * under * (0.55 + 0.45 * smooth(0.35, 0.0, cover)), (0.7 + 0.6 * h(6)) * (1.0 - 0.25 * motu))
                    }
                };
                if group.is_empty() || h(5) >= chance {
                    continue;
                }
                let kind = pick(group);
                // Lower up the mountain, and on steep ground
                let tall = if kinds[kind].palm { 1.0 } else { stature.max(0.3).powf([1.0, 0.8, 0.5, 0.25][size]) * (1.0 - 0.3 * smooth(0.6, 1.7, slope)) };
                let scale = grow * tall;
                let radius = kinds[kind].grown.map_or(3.4, |g| g.radius) * scale;
                let at = Vec3::new(p.x, lay.ground(p), p.y);
                // Room among the larger ones: crowns meet and lean into each other a little
                let blocked = size > 0
                    && standing.any(p, 12.0, |other| at.distance(other.at) < other.radius * if size == 3 { 0.86 } else { 0.74 } + radius * 0.42);
                if !blocked {
                    wanted.push(Plant { at, radius, kind, scale, seed });
                }
            }
        }
        // Of two too close to each other the one with the lower number goes
        let mut kept = Vec::new();
        for plant in &wanted.plants {
            let p = plant.at.xz();
            if p.cmplt(corner - margin).any() || p.cmpge(corner + BLOCK + margin).any() {
                continue;
            }
            let beaten = wanted.any(p, gap, |other| {
                let d = plant.at.distance_squared(other.at);
                let need = gap * ((plant.scale + other.scale) * 0.5).clamp(0.5, 1.15);
                other.seed > plant.seed && d > 0.0 && d < need * need
            });
            if !beaten {
                kept.push(*plant);
            }
        }
        for plant in kept {
            standing.push(plant);
        }
    }

    let drawn = DrawnGround::new(dem, corner, BLOCK);
    let mut out: Vec<Vec<Vec<Transform>>> = vec![vec![Vec::new(); kinds.len()]; cells];
    for plant in &standing.plants {
        let p = plant.at.xz();
        if p.cmplt(corner).any() || p.cmpge(corner + BLOCK).any() {
            continue;
        }
        let h = |k: u32| mix(plant.seed ^ k.wrapping_mul(0x85eb_ca6b)) as f32 / u32::MAX as f32;
        let inland = dem.inland_distance(p.x, p.y);
        if inland < 120.0 && !dry_foot(dem, p.x, p.y, 0.8) {
            continue;
        }
        let cell = ((p - corner) / TREE_CELL).as_ivec2().clamp(IVec2::ZERO, IVec2::splat(BLOCK_CELLS - 1));
        let sort = kinds[plant.kind].grown.map(|g| g.sort);
        let low = matches!(sort, Some(Sort::Scrub | Sort::Fern));
        // Trees stand up, their crowns leaning a little out from a slope; what hugs the ground
        // lies along it
        let normal = lay.normal(p);
        let lean = if sort.is_none() { 0.0 } else if low { 0.8 } else { 0.22 };
        let up = Vec3::Y.lerp(normal, lean).normalize();
        let turn = if sort.is_none() && inland < 45.0 {
            // (palms lean out over the water: the mesh leans towards +x)
            let d = |qx: f32, qz: f32| dem.inland_distance(qx, qz);
            let sea = Vec2::new(d(p.x - 20.0, p.y) - d(p.x + 20.0, p.y), d(p.x, p.y - 20.0) - d(p.x, p.y + 20.0));
            (-sea.y).atan2(sea.x) + (h(7) - 0.5) * 1.2
        } else {
            h(7) * core::f32::consts::TAU
        };
        // (and as deep as the ground is drawn from afar, where that cuts a crest off: a tree by some
        // of its trunk at most, what is low by a hand or two)
        // (on a wall deeper: that is hardly further into it)
        let ground = dem.ground(p.x, p.y);
        let wall = smooth(1.2, 2.6, lay.place(p).slope);
        let deepest = if low { 0.5 + 6.0 * wall } else { (5.0 + 7.0 * wall) * plant.scale };
        // (nothing on a blade of rock too thin to be drawn at all from afar)
        let missing = ground - drawn.lowest(p);
        if missing > deepest + 1.5 {
            continue;
        }
        let sink = if low { 0.12 } else { 0.3 } + missing.clamp(0.0, deepest);
        // (a wall's ribs and chutes are carved sideways, and what grows on it goes with them)
        let aside = if wall > 0.0 { flutes(dem, p.x, p.y, 7.5) } else { Vec2::ZERO };
        out[(cell.y * BLOCK_CELLS + cell.x) as usize][plant.kind].push(
            Transform::from_xyz(p.x + aside.x, ground - sink, p.y + aside.y)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(turn))
                .with_scale(Vec3::splat(plant.scale)),
        );
    }
    out.into_iter()
        .map(|cell| cell.into_iter().enumerate().filter(|(_, trees)| !trees.is_empty()).map(|(kind, trees)| (kind, MeshletCell::new(trees))).collect())
        .collect()
}

/// `PLANT_LIST=x,z`: logs, once, the plants of each kind nearest to that place on the map, and for
/// each where to stand to see its crown from `PLANT_FAR` metres off (8): `EYE` (a test's).
pub fn list(island: Option<Res<super::tahiti::Island>>, forest: Option<Res<super::tahiti::Forest>>, mut done: Local<bool>) {
    let (Some(island), Some(forest), false) = (island, forest, *done) else { return };
    *done = true;
    let Ok(at) = std::env::var("PLANT_LIST") else { return };
    let v: Vec<f32> = at.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let [x, z] = v[..] else { return };
    let place = Vec2::new(x, z);
    let far = super::env_or("PLANT_FAR", 8.0f32);
    let key = (place / BLOCK).floor().as_ivec2();
    let mut found: Vec<Vec<(f32, Transform)>> = vec![Vec::new(); forest.kinds.len()];
    for dj in -1..=1 {
        for di in -1..=1 {
            for (kind, cell) in plant_block(&island.dem, &forest.kinds, (key.x + di, key.y + dj), true).into_iter().flatten() {
                found[kind].extend(cell.instances.iter().map(|t| (t.translation.xz().distance(place), *t)));
            }
        }
    }
    let crowns: Vec<(Vec3, f32)> = found
        .iter()
        .enumerate()
        .flat_map(|(kind, plants)| {
            let crown = forest.kinds[kind].crown;
            plants.iter().map(move |(_, t)| (t.transform_point(crown.truncate()), crown.w * t.scale.x))
        })
        .collect();
    for (kind, plants) in found.iter_mut().enumerate() {
        plants.sort_by(|a, b| a.0.total_cmp(&b.0));
        let name = forest.kinds[kind].grown.map_or("palm", |g| super::tahiti::GROWN[g.number]);
        let crown = forest.kinds[kind].crown;
        let mut shown = 0;
        for (d, t) in plants.iter() {
            let centre = t.transform_point(crown.truncate());
            let radius = crown.w * t.scale.x;
            // (from any side nothing else stands on)
            let clear = [28.0f32, 40.0, 52.0].into_iter().flat_map(|pitch| (0..12).map(move |k| (pitch, k as f32 * 30.0))).find(|&(pitch, yaw)| {
                let (p, y) = (pitch.to_radians(), yaw.to_radians());
                let off = Vec3::new(-y.sin() * p.cos(), p.sin(), y.cos() * p.cos());
                let (from, to) = (centre + off * (radius * 0.8 + far), centre + off * radius * 0.8);
                island.dem.ground(from.x, from.z) + 1.0 < from.y
                    && crowns.iter().filter(|(c, _)| c.distance(centre) > 0.01).all(|&(c, r)| {
                        let s = ((c - from).dot(to - from) / (to - from).length_squared()).clamp(0.0, 1.0);
                        c.distance(from.lerp(to, s)) > r * 0.95
                    })
            });
            let Some((pitch, yaw)) = clear else { continue };
            let (p, y) = (pitch.to_radians(), yaw.to_radians());
            let eye = centre + Vec3::new(-y.sin() * p.cos(), p.sin(), y.cos() * p.cos()) * (radius * 0.8 + far);
            info!("PLANT_LIST: {name} {d:.0} m off, crown {radius:.1} m, EYE={:.1},{:.1},{:.1},{yaw:.0},-{pitch:.0}", eye.x, eye.y, eye.z);
            shown += 1;
            if shown == 2 {
                break;
            }
        }
    }
}
