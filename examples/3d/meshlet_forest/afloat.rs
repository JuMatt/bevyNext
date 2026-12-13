//! The sea as what flies, floats and swims meets it.
//!
//! [`SeaLevel`] is its height. The wind's waves are summed on the GPU (`bevy_fft`): under the bird, the
//! canoe and whatever else asks, they are read back from there, two or three frames late, and run on to
//! now by how fast they were rising. The swell and the reefs' breakers on top of them are the CPU's
//! own sum ([`Swell`]). (Until it was read back, everything rode the swell alone: the canoe half a metre
//! too high so that the waves would not wash over its deck, the eye behind a skimming bird now and then
//! under the water, black, and a bird on a drifting log drowned in every storm wave.)
//!
//! [`Spray`] is the water thrown off it: drops that the library flies, lights and lands on the GPU,
//! each leaving its foam where it falls, in the same foam the breaking waves leave.

use super::{journey_air::{calm, Swell}, Air, Bird, Flight, Mode};
use crate::{env_or, origin::{MapOrigin, OriginShifted}, tahiti};
use bevy::{ecs::system::SystemParam, prelude::*};
use bevy_fft::{
    particles::{WaterParticle, WaterParticleSettings, WaterParticleSpawns, WaterParticlesPlugin},
    prelude::{OceanQueries, OceanSample},
};
use std::collections::VecDeque;

/// A patch of the sea whose height is read: a grid turned along a heading, in map coordinates.
#[derive(Clone, Copy)]
struct Patch {
    /// The grid's first point, its long side's way, points along and across, metres between them.
    corner: Vec2,
    along: Vec2,
    n: (usize, usize),
    step: f32,
}

impl Patch {
    fn about(middle: Vec2, along: Vec2, n: (usize, usize), step: f32) -> Self {
        let across = Vec2::new(-along.y, along.x);
        let half = Vec2::new(n.0 as f32 - 1.0, n.1 as f32 - 1.0) * 0.5 * step;
        Self { corner: middle - along * half.x - across * half.y, along, n, step }
    }

    fn points(self) -> impl Iterator<Item = Vec2> {
        let across = Vec2::new(-self.along.y, self.along.x);
        (0..self.n.0 * self.n.1).map(move |k| self.corner + self.along * ((k % self.n.0) as f32 * self.step) + across * ((k / self.n.0) as f32 * self.step))
    }

    /// The height (and how fast it rises) at `p` from the samples at [`Self::points`]; none outside.
    fn read(&self, samples: &[(f32, f32)], p: Vec2) -> Option<Vec2> {
        let across = Vec2::new(-self.along.y, self.along.x);
        let q = Vec2::new((p - self.corner).dot(self.along), (p - self.corner).dot(across)) / self.step;
        let most = Vec2::new(self.n.0 as f32 - 1.0, self.n.1 as f32 - 1.0);
        if q.cmplt(Vec2::splat(-0.5)).any() || q.cmpgt(most + 0.5).any() {
            return None;
        }
        let q = q.clamp(Vec2::ZERO, most - 1e-3);
        let (i, j, f) = (q.x as usize, q.y as usize, q - q.floor());
        let at = |i: usize, j: usize| samples.get(j * self.n.0 + i).map_or(Vec2::ZERO, |s| Vec2::new(s.0, s.1));
        let row = |j: usize| at(i, j) * (1.0 - f.x) + at(i + 1, j) * f.x;
        Some(row(j) * (1.0 - f.y) + row(j + 1) * f.y)
    }
}

/// The sea's height, where something needs it. Ask for a place with [`SeaLevel::ask`] each frame it
/// is needed (the bird, the eye behind her and the canoe need not: the sea about them is always read).
#[derive(Resource, Default)]
pub struct SeaLevel {
    /// Single points asked for since the last were sent (map coordinates).
    asked: Vec<Vec2>,
    /// What each frame's points were, until they come back.
    sent: VecDeque<(u32, Vec<Patch>, Vec<Vec2>)>,
    patches: Vec<(Patch, Vec<(f32, f32)>)>,
    singles: Vec<(Vec2, f32, f32)>,
    frame: u32,
    /// Frames up to this one were asked for before the origin moved, and are of no use.
    stale: u32,
    /// Seconds since what is held was sampled.
    age: f32,
}

impl SeaLevel {
    /// The sea will be needed at `p` (map coordinates).
    pub fn ask(&mut self, p: Vec2) {
        if self.asked.len() < 300 {
            self.asked.push(p);
        }
    }

    /// How old what is held is, in seconds (it comes back from the GPU two or three frames late).
    pub fn age(&self) -> f32 {
        self.age
    }

    /// The wind's waves at `p`, as they are on the open sea, if they are read there.
    fn waves(&self, p: Vec2) -> Option<f32> {
        let now = |v: Vec2| v.x + v.y * self.age.min(0.2);
        for (patch, samples) in &self.patches {
            if let Some(v) = patch.read(samples, p) {
                return Some(now(v));
            }
        }
        let near = self.singles.iter().min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p)))?;
        (near.0.distance(p) < 4.0).then(|| now(Vec2::new(near.1, near.2)))
    }

    /// Whether the sea is read at `p` (map coordinates), or only its swell is known there.
    pub fn read(&self, p: Vec2) -> bool {
        self.waves(p).is_some()
    }

    /// The height of the sea's surface at `p` (map coordinates), metres over the still water: the
    /// waves, the swell and the reefs' breakers, as the water's shader draws them (`water_displace_surface`).
    pub fn height(&self, swell: &Swell, dem: Option<&tahiti::Dem>, p: Vec2) -> f32 {
        let waves = self.waves(p).unwrap_or(0.0);
        waves * if waves != 0.0 { dem.map_or(1.0, |d| calm(d, p)) } else { 0.0 } + swell.height_at(dem, p)
    }

    /// How a hull `long` by `broad` metres (halves) lies on the sea at `at`, its bows along `heading`:
    /// its height, how much its bows are up (slope), how much its right side is up (slope). A hull is
    /// carried by all the water under it, so it heeds the waves longer than itself.
    pub fn bed(&self, swell: &Swell, dem: Option<&tahiti::Dem>, at: Vec2, heading: Vec2, long: f32, broad: f32) -> Vec3 {
        let right = Vec2::new(-heading.y, heading.x);
        let (mut mean, mut fore, mut side, mut ll, mut bb) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in -4..=4 {
            for j in -1..=1 {
                let (l, b) = (i as f32 / 4.0 * long, j as f32 * broad);
                let h = self.height(swell, dem, at + heading * l + right * b);
                mean += h;
                fore += h * l;
                side += h * b;
                ll += l * l;
                bb += b * b;
            }
        }
        Vec3::new(mean / 27.0, fore / ll, side / bb)
    }
}

/// What came back from the GPU since last frame.
pub fn take(time: Res<Time>, queries: Option<Res<OceanQueries>>, mut sea: ResMut<SeaLevel>, mut shifts: MessageReader<OriginShifted>) {
    sea.age += time.delta_secs();
    let Some(queries) = queries else { return };
    if shifts.read().next().is_some() {
        sea.stale = queries.frame() + 1;
    }
    let Some(results) = queries.results() else { return };
    if results.frame == sea.frame || results.frame <= sea.stale {
        return;
    }
    let Some(k) = sea.sent.iter().position(|s| s.0 == results.frame) else { return };
    let (frame, patches, singles) = sea.sent.remove(k).unwrap();
    sea.sent.retain(|s| s.0 > frame);
    if results.samples.len() < patches.iter().map(|p| p.n.0 * p.n.1).sum::<usize>() + singles.len() {
        return;
    }
    let mut samples = results.samples.iter().map(|s: &OceanSample| (s.height, s.velocity.y));
    sea.patches = patches.into_iter().map(|p| (p, samples.by_ref().take(p.n.0 * p.n.1).collect())).collect();
    sea.singles = singles.into_iter().zip(samples).map(|(p, s)| (p, s.0, s.1)).collect();
    sea.frame = frame;
    sea.age = time.elapsed_secs() - results.time;
}

/// The points to read this frame: the sea about the bird and the eye behind her, under the canoe, and
/// wherever else it was asked for.
pub fn send(
    queries: Option<ResMut<OceanQueries>>,
    mut sea: ResMut<SeaLevel>,
    origin: Res<MapOrigin>,
    birds: Query<(&Bird, &Transform)>,
    life: Option<Res<super::journey_life::Life>>,
) {
    let Some(mut queries) = queries else { return };
    let mut patches = Vec::new();
    if let Ok((bird, t)) = birds.single() {
        let way = t.forward().xz().normalize_or(Vec2::X);
        // (where she will be when it comes back, and the eye behind her: it trails by ten metres at
        // her top speed, and was off the end of a patch laid before her, and then in a wave)
        let at = origin.map(t.translation).xz() + way * (bird.speed * 0.08 - 3.5);
        if t.translation.y < 60.0 {
            patches.push(Patch::about(at, way, (21, 15), 1.5));
        }
    }
    if let Some(canoe) = life.as_ref().map(|l| &l.canoe).filter(|c| c.shown) {
        patches.push(Patch::about(canoe.at + canoe.heading * canoe.speed * 0.08, canoe.heading, (12, 6), 2.0));
    }
    let singles = std::mem::take(&mut sea.asked);
    let offset = origin.offset;
    let points: Vec<Vec2> = patches.iter().flat_map(|p| p.points()).chain(singles.iter().copied()).map(|p| p - offset).collect();
    // (the submission that will carry them)
    let frame = queries.frame().wrapping_add(1).max(1);
    queries.set_points(points);
    sea.sent.retain(|s| s.0 != frame);
    sea.sent.push_back((frame, patches, singles));
    while sea.sent.len() > 64 {
        sea.sent.pop_front();
    }
}

/// Water thrown up. Places are the world's (render coordinates).
#[derive(SystemParam)]
pub struct Spray<'w, 's> {
    spawns: ResMut<'w, WaterParticleSpawns>,
    seed: Local<'s, u32>,
}

impl Spray<'_, '_> {
    pub fn random(&mut self) -> f32 {
        *self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Any way at all, no longer than 1.
    fn any(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.random(), self.random(), self.random()) * 2.0 - 1.0;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }

    pub fn drop(&mut self, position: Vec3, velocity: Vec3, size: f32, life: f32) {
        if self.spawns.0.len() < 7000 {
            self.spawns.0.push(WaterParticle { position, size, velocity, life });
        }
    }

    /// `n` drops from about `at` (within `about` metres), all going `velocity` give or take `spread`.
    pub fn burst(&mut self, at: Vec3, about: f32, n: usize, velocity: Vec3, spread: f32, size: f32, life: f32) {
        for _ in 0..n {
            let (from, jitter, s, l) = (self.any() * about, self.any() * spread, self.random(), self.random());
            // (many fine drops, a few large ones)
            self.drop(at + from.with_y(from.y.abs()), velocity + jitter, size * (0.45 + 1.1 * s * s), life * (0.6 + 0.8 * l));
        }
    }

    /// A splash of something `power` metres across gone into the water at `at` (or come out of it), on
    /// its way at `along`: a crown thrown out and up, a jet in its middle, and white water under it.
    pub fn splash(&mut self, at: Vec3, power: f32, along: Vec3) {
        let root = power.sqrt();
        let n = (90.0 * power).clamp(12.0, 1800.0) as usize;
        let turn = self.random() * std::f32::consts::TAU;
        for k in 0..n {
            let a = k as f32 * 2.399963;
            // (the crown's points: more water where the rim breaks into fingers)
            let finger = 0.75 + 0.25 * (a * 3.0 + turn).sin() * (a * 7.0 + turn * 2.0).cos();
            let (r, u, s, l) = (self.random(), self.random(), self.random(), self.random());
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let up = (2.2 + 2.6 * u) * root * finger;
            let velocity = along * (0.25 + 0.5 * r) + out * (0.5 + 1.5 * r) * root + Vec3::Y * if k % 5 == 0 { up * 1.35 } else { up };
            let from = out * power * (0.12 + 0.22 * r) + Vec3::Y * 0.03;
            self.drop(at + from, velocity, (0.012 + 0.03 * s * s) * root.clamp(0.8, 2.4), (0.5 + 0.6 * l) * root.clamp(1.0, 3.0));
        }
        self.foam(at, power * 0.6, 0.75);
    }

    /// White water laid on the sea within `radius` of `at`, this much of it covered: drops that start
    /// under the surface, going down, land at once and leave only their foam.
    pub fn foam(&mut self, at: Vec3, radius: f32, share: f32) {
        // (each foams a texel of the finest of the foam's maps, 12.5 cm)
        let n = (radius * radius * 200.0 * share).clamp(1.0, 1600.0) as usize;
        let turn = self.random() * std::f32::consts::TAU;
        for _ in 0..n {
            // (thinning to its rim, and the rim not a circle: as dense to its edge as in its middle it
            // lay on the sea like a piece cut out of paper)
            let (a, s) = (self.random() * std::f32::consts::TAU, self.random().sqrt() * 1.45);
            if self.random() < (s / 1.45).powi(3) {
                continue;
            }
            let r = s * radius * (1.0 + 0.22 * (a * 3.0 + turn).sin() + 0.14 * (a * 7.0 - turn * 2.0).sin());
            self.drop(Vec3::new(at.x + r * a.cos(), -12.0, at.z + r * a.sin()), Vec3::NEG_Y, 0.13, 1.0);
        }
    }

    /// Fine mist, drifting with the air: a whale's breath, the foot of a fall. `size` metres a puff.
    pub fn mist(&mut self, at: Vec3, about: f32, n: usize, velocity: Vec3, spread: f32, size: f32, life: f32) {
        for _ in 0..n {
            let (from, jitter, s, l) = (self.any() * about, self.any() * spread, self.random(), self.random());
            self.drop(at + from, velocity + jitter, -size * (0.6 + 0.8 * s), life * (0.6 + 0.8 * l));
        }
    }
}

/// The drops' air and light, and the sea they land on, as they are now: the wind, the sky by how high
/// the sun is, the swell; and in a strong wind the spray torn off the breaking crests.
fn weather(
    mut settings: ResMut<WaterParticleSettings>,
    time: Res<Time>,
    flight: Res<Flight>,
    journey: Res<super::journey::Journey>,
    swell: Res<Swell>,
    origin: Res<MapOrigin>,
    island: Option<Res<tahiti::Island>>,
    lights: Query<(&Transform, &DirectionalLight), Without<Bird>>,
    birds: Query<&Transform, With<Bird>>,
    _air: Res<Air>,
) {
    let story = flight.active == Some(Mode::Journey);
    let (to, speed, dark, rain) = if story {
        (journey.env.wind_to, journey.env.wind_speed, journey.sky.dark, journey.sky.rain)
    } else {
        (Vec2::new(-0.94, -0.34), 9.0, 0.0, 0.0)
    };
    let high = lights.iter().next().map_or(1.0, |(t, _)| t.back().y);
    // (clear noon: some 20 000 lux of sky; a tenth of it with the sun on the horizon, and the storm's
    // gloom takes most of what there is)
    let sky = 16_000.0 * (0.07 + 0.93 * (high * 1.6).clamp(0.0, 1.0)) * (1.0 - 0.75 * dark);
    let blue = Vec3::new(0.80, 0.97, 1.22).lerp(Vec3::ONE, dark.max(rain));
    settings.ambient = LinearRgba::rgb(sky * blue.x, sky * blue.y, sky * blue.z);
    // (the wind over the water: less than the wind above it)
    let gust = 1.0 + 0.25 * (time.elapsed_secs() * 0.7).sin();
    settings.wind = Vec3::new(to.x, 0.0, to.y) * speed * 0.6 * gust;
    settings.swell = Vec4::new(swell.to.x, swell.to.y, swell.amplitude, swell.k());
    settings.swell_phase = Vec4::new(swell.phase, origin.offset.x, origin.offset.y, swell.group);
    settings.calm = match (&island, birds.single()) {
        (Some(island), Ok(t)) => calm(&island.dem, origin.map(t.translation).xz()),
        _ => 1.0,
    };
    // Off the breaking crests: none in the trade wind's sea, a smoking one in the squall
    let torn = ((speed - 10.0) / 5.0).clamp(0.0, 1.0);
    settings.crest_spray.rate = env_or("CREST_SPRAY", 26.0) * torn;
}

/// `SEA_LEVEL=1`: small balls on the sea where it is thought to be, about the bird and under the canoe.
fn shown(
    mut commands: Commands,
    mut balls: Query<(&mut Transform, &Ball)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    sea: Res<SeaLevel>,
    swell: Res<Swell>,
    origin: Res<MapOrigin>,
    island: Option<Res<tahiti::Island>>,
    birds: Query<&Transform, (With<Bird>, Without<Ball>)>,
    life: Res<super::journey_life::Life>,
) {
    let Ok(bird) = birds.single() else { return };
    if balls.is_empty() {
        let mesh = meshes.add(Sphere::new(0.07).mesh().ico(2).unwrap());
        let red = materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.05, 0.02), unlit: true, ..default() });
        for k in 0..195 {
            commands.spawn((Ball(k), Mesh3d(mesh.clone()), MeshMaterial3d(red.clone()), Transform::IDENTITY, bevy::light::NotShadowCaster));
        }
    }
    let dem = island.as_ref().map(|i| &*i.dem);
    let here = origin.map(bird.translation).xz();
    let way = bird.forward().xz().normalize_or(Vec2::X);
    let (canoe, heading) = (life.canoe.at, life.canoe.heading);
    for (mut t, ball) in &mut balls {
        let (i, j) = ((ball.0 % 15) as f32 - 7.0, (ball.0 / 15) as f32);
        let p = if j < 9.0 {
            here + way * (j * 1.5) + Vec2::new(-way.y, way.x) * i * 1.2
        } else {
            canoe + heading * i * 1.5 + Vec2::new(-heading.y, heading.x) * (j - 10.5) * 2.4
        };
        let h = sea.height(&swell, dem, p);
        t.translation = origin.render(Vec3::new(p.x, h, p.y));
    }
}

#[derive(Component)]
struct Ball(usize);

pub struct AfloatPlugin;

impl Plugin for AfloatPlugin {
    fn build(&self, app: &mut App) {
        let mut settings = WaterParticleSettings { capacity: 1 << 15, stretch_time: 1.0 / 45.0, anisotropy: 0.55, foam_per_drop: 0.9, min_pixels: 1.2, ..default() };
        // (thin: what is mist is many puffs over one another, and few thick ones were balls of wool)
        settings.mist.opacity *= 0.42;
        settings.crest_spray.speed = 2.2;
        settings.crest_spray.spread = 1.1;
        settings.crest_spray.size = 0.035;
        settings.crest_spray.lifetime = 1.1;
        settings.crest_spray.half_distance = 45.0;
        app.insert_resource(settings)
            .add_plugins(WaterParticlesPlugin)
            .init_resource::<SeaLevel>()
            .add_systems(PreUpdate, take)
            .add_systems(Update, (send, weather).after(super::chase_camera).run_if(in_state(super::Screen::Playing)));
        if env_or("SEA_LEVEL", 0u8) != 0 {
            app.add_systems(Update, shown.after(super::chase_camera).run_if(in_state(super::Screen::Playing)));
        }
    }
}
