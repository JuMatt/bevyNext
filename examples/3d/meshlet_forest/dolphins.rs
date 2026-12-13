//! Dolphins: spinners, the slender long-beaked ones of these islands, in pods.
//!
//! What is moved is a dolphin's shoulders: under the water they steer, as fast as a dolphin can turn and
//! pull; out of it they fall as anything does. The rest of the body goes where the shoulders have been,
//! as a swimmer's does: each joint of its spine is put on the way they took, as far back as it is, so
//! that she arches over her leap and goes in through the hole her head has made. On top of that comes
//! the beat of the tail, growing down the body.
//!
//! What they do is drawn from the clock, two by two: a pair breathes together and leaps together. One
//! leap in a few is the one they are named for, steep and high, three or four times round before she is
//! back in. They come up to meet a bird that skims over them, and when she calls.
//!
//! And the water feels them ([`Ripples`], [`Spray`]): it humps over a back just under it, parts round
//! one that breaks it, opens and closes where one goes in, and runs off them in the air.
//!
//! The model is `docs/trade_wind/dolphin.py`'s.

use super::{
    afloat::{SeaLevel, Spray},
    journey_air::Swell,
    journey_life::{Creature, Kind, Life, MODELS},
    smoothstep, Bird, Controls, Flight, Mode, Perch, Screen,
};
use crate::{env_or, origin::MapOrigin, sounds::ShotKind, tahiti};
use bevy::{
    gltf::GltfAssetLabel,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
    world_serialization::WorldAssetRoot,
};
use bevy_fft::ripples::{RipplePush, RippleSplash, Ripples};
use std::{collections::VecDeque, f32::consts::TAU};

/// The joints of the spine, metres behind the beak's tip (`SPINE` in `dolphin.py`), and half the
/// body's height at each.
const SPINE: [f32; 8] = [0.30, 0.62, 0.90, 1.14, 1.35, 1.53, 1.69, 1.83];
const GIRTH: [f32; 8] = [0.090, 0.140, 0.146, 0.126, 0.100, 0.076, 0.050, 0.026];
/// Where the shoulders are, and the flippers on them: across and up.
const SHOULDERS: f32 = 0.47;
const FLIPPER: Vec2 = Vec2::new(0.098, -0.072);
/// How far the body behind them reaches.
const TRAIL: f32 = 1.83 - SHOULDERS;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    /// Under the water, in her place in the pod.
    Swim,
    /// Up for air: the head, the back and the fin roll through the surface, one after the other.
    Breathe { over: bool },
    /// Down a little and then up, as hard as she can.
    Run { up: bool },
    Air { level: f32 },
    /// Back in, on her way down.
    Under,
}

/// Her skin's part of her material: where the sea is about her (`trade_wind_dolphin.wesl`).
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct Skin {
    /// Its height at `at.xz` and how it slopes along x and z.
    #[uniform(100)]
    water: Vec4,
    /// And in y and w the map's place of the world's origin, what is left of it over 512 m.
    #[uniform(101)]
    at: Vec4,
}

impl MaterialExtension for Skin {
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_dolphin.wesl".into()
    }
}

type DolphinSkin = ExtendedMaterial<StandardMaterial, Skin>;

#[derive(Component)]
pub struct Dolphin {
    joints: Option<[Entity; 10]>,
    skin: Option<Handle<DolphinSkin>>,
    act: Act,
    /// Seconds since that began.
    since: f32,
    /// The shoulders: where on the map (its height over the sea at rest, waves and all), how fast along
    /// which way, level and up.
    at: Vec3,
    speed: f32,
    heading: Vec2,
    pitch: f32,
    turning: f32,
    /// Where they have been, the latest first.
    way: VecDeque<Vec3>,
    /// The tail's beat: where in it, and how hard.
    beat: f32,
    effort: f32,
    /// Turned about herself, how fast, and how fast in this leap.
    roll: f32,
    spinning: f32,
    /// The leap under way: how fast up, how fast along, how many times round.
    leap: Vec3,
    /// The last breath and the last leap of the pair she has taken part in.
    breath: i32,
    leapt: i32,
    /// Seconds until she leaps of herself (a greeting), and before she greets again.
    soon: f32,
    greeted: f32,
    /// How much she is running with a bird over her, 0 to 1.
    racing: f32,
    /// How far each joint was over the water a frame ago, and where.
    over: [f32; 8],
    were: [Vec3; 8],
    blown: bool,
    own: f32,
    level: f32,
}

impl Dolphin {
    fn new(at: Vec3, own: f32) -> Self {
        Self {
            joints: None,
            skin: None,
            act: Act::Swim,
            since: 0.0,
            at,
            speed: 3.0,
            heading: Vec2::from_angle(own * TAU),
            pitch: 0.0,
            turning: 0.0,
            way: VecDeque::new(),
            beat: own * TAU,
            effort: 0.6,
            roll: 0.0,
            spinning: 0.0,
            leap: Vec3::ZERO,
            breath: i32::MIN,
            leapt: i32::MIN,
            soon: -1.0,
            greeted: 0.0,
            racing: 0.0,
            over: [-1.0; 8],
            were: [at; 8],
            blown: false,
            own,
            level: 0.0,
        }
    }

    fn act(&mut self, act: Act) {
        self.act = act;
        self.since = 0.0;
    }

    fn forward(&self) -> Vec3 {
        let (s, c) = self.pitch.sin_cos();
        Vec3::new(self.heading.x * c, s, self.heading.y * c)
    }

    /// Where the shoulders were `back` metres ago.
    fn passed(&self, back: f32) -> Vec3 {
        let mut left = back;
        let mut from = self.at;
        for &p in &self.way {
            let step = from.distance(p);
            if step >= left {
                return from.lerp(p, left / step.max(1e-5));
            }
            left -= step;
            from = p;
        }
        // (no way yet: straight behind her)
        from - self.forward() * left
    }
}

fn hash(k: u32) -> f32 {
    let mut v = k.wrapping_mul(0x9e37_79b1) ^ 0x5bd1_e995;
    v ^= v >> 15;
    v = v.wrapping_mul(0x85eb_ca6b);
    v ^= v >> 13;
    (v & 0xff_ffff) as f32 / 16_777_216.0
}

/// How a pod goes about: 0 feeding or travelling, 1 at the canoe's bows, 2 resting in a bay.
struct Pod {
    middle: Vec2,
    way: Vec2,
    speed: f32,
    /// The fastest one of them catches up.
    most: f32,
    /// Seconds from one breath of a pair to its next, from one time it may leap to the next, and how
    /// often it then does.
    breath: f32,
    leap: f32,
    often: f32,
}

fn pod(mode: u8, home: Vec2, now: f32, life: &Life) -> Pod {
    let canoe = &life.canoe;
    if mode == 1 && canoe.shown && canoe.speed > 1.5 {
        return Pod { middle: canoe.at, way: canoe.heading, speed: canoe.speed, most: canoe.speed + 4.5, breath: 4.2, leap: 7.5, often: 0.6 };
    }
    let home = if mode == 1 { canoe.at } else { home };
    // (a slow figure of eight about their home)
    let (wide, deep, pace, rest) = if mode == 2 { (32.0, 18.0, 0.034, true) } else { (70.0, 42.0, 0.034, false) };
    let a = now * pace + hash(home.x.to_bits()) * TAU;
    let place = |a: f32| home + Vec2::new(wide * a.cos(), deep * (2.0 * a + 0.6).sin());
    let go = (place(a + 0.01) - place(a)) / (0.01 / pace);
    Pod {
        middle: place(a),
        way: go.normalize_or(Vec2::X),
        speed: go.length(),
        most: if rest { 3.4 } else { 6.8 },
        breath: if rest { 8.0 } else { 5.0 },
        leap: if rest { 21.0 } else { 8.5 },
        often: if rest { 0.45 } else { 0.55 },
    }
}

/// Her place in the pod: metres to its right and ahead of its middle.
fn station(mode: u8, index: usize, now: f32, own: f32) -> Vec2 {
    let drift = Vec2::new((now * 0.23 + own * 40.0).sin(), (now * 0.17 + own * 70.0).sin());
    if mode == 1 {
        // Before the bows, from side to side of them as the fancy takes her
        const LANES: [(f32, f32); 6] = [(-1.6, 11.8), (1.9, 12.6), (-4.4, 9.6), (4.7, 10.4), (0.2, 15.2), (-2.8, 14.2)];
        let (across, ahead) = LANES[index % LANES.len()];
        return Vec2::new(across, ahead) + drift * Vec2::new(1.3, 1.2);
    }
    let (pair, second) = ((index / 2) as f32, (index % 2) as f32);
    Vec2::new((pair % 3.0 - 1.0) * 3.7 + (second * 2.0 - 1.0) * 0.62, -(pair / 3.0).floor() * 4.6 - (pair % 3.0) * 1.5 - second * 0.35) + drift * Vec2::new(0.5, 0.8)
}

/// Gives a new dolphin her body.
fn stock(mut commands: Commands, server: Res<AssetServer>, new: Query<(Entity, &Creature), Added<Creature>>) {
    for (entity, creature) in &new {
        if let Kind::Dolphin(_) = creature.kind {
            let own = hash(creature.index as u32 * 97 + creature.home.x.to_bits() % 977);
            commands.entity(entity).insert((Dolphin::new(creature.at.with_y(-1.3), own), WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(format!("{MODELS}/spinner.glb"))))));
        }
    }
}

/// Free flight's pods: off the coasts its flights start from, in Moorea's bay, outside the atoll.
fn free_pods(
    mut commands: Commands,
    flight: Res<Flight>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    birds: Query<&Transform, With<Bird>>,
    ours: Query<(Entity, &Creature), With<FreePod>>,
    mut homes: Local<Vec<(Vec2, u8, usize)>>,
) {
    let free = flight.active == Some(Mode::Free) && env_or("DOLPHINS", 1u8) != 0;
    let (Some(island), Ok(bird), true) = (island, birds.single(), free) else {
        for (entity, _) in &ours {
            commands.entity(entity).despawn();
        }
        return;
    };
    if homes.is_empty() {
        let dem = &island.dem;
        // (each put where the water is deep, seawards of the place named until it is)
        for (lat, lon, mode, n) in [
            (-17.5150, -149.6020, 0, 8),
            (-17.4905, -149.8525, 2, 10),
            (-17.7050, -149.6120, 0, 7),
            (-17.8790, -149.2640, 0, 6),
            (-17.4970, -149.4100, 0, 8),
            (-17.0420, -149.5450, 0, 8),
            (-17.6300, -150.6100, 0, 6),
        ] {
            let mut at = dem.world_at(lat, lon);
            let out = Vec2::new(dem.coast_distance(at.x + 60.0, at.y) - dem.coast_distance(at.x - 60.0, at.y), dem.coast_distance(at.x, at.y + 60.0) - dem.coast_distance(at.x, at.y - 60.0)).normalize_or(Vec2::NEG_X);
            let deep = if mode == 2 { 8.0 } else { 25.0 };
            for _ in 0..60 {
                if dem.sea_depth(at.x, at.y) > deep {
                    break;
                }
                at += out * 30.0;
            }
            info!("Dolphins: a pod of {n} at {:.0} {:.0}, {:.0} m of water.", at.x, at.y, dem.sea_depth(at.x, at.y));
            homes.push((at, mode, n));
        }
    }
    let here = origin.map(bird.translation).xz();
    for &(home, mode, n) in homes.iter() {
        let far = home.distance(here);
        let there = ours.iter().filter(|(_, c)| c.home.xz() == home).count();
        if far < 1800.0 && there == 0 {
            for index in 0..n {
                let h = |k: u32| hash(index as u32 * 31 + k);
                let at = Vec3::new(home.x + (h(1) - 0.5) * 20.0, -1.2, home.y + (h(2) - 0.5) * 20.0);
                commands.spawn((FreePod, Creature::new(Kind::Dolphin(mode), at, Vec3::new(home.x, 0.0, home.y), index), Transform::default(), Visibility::Inherited));
            }
        } else if far > 2300.0 && there > 0 {
            for (entity, c) in &ours {
                if c.home.xz() == home {
                    commands.entity(entity).despawn();
                }
            }
        }
    }
}

#[derive(Component)]
struct FreePod;

#[expect(clippy::too_many_arguments)]
fn swim(
    mut commands: Commands,
    time: Res<Time>,
    controls: Res<Controls>,
    origin: Res<MapOrigin>,
    (mut sea, swell, island): (ResMut<SeaLevel>, Res<Swell>, Option<Res<tahiti::Island>>),
    mut life: ResMut<Life>,
    mut spray: Spray,
    mut ripples: ResMut<Ripples>,
    cameras: Query<&Transform, (With<Camera3d>, Without<Creature>, Without<Bird>)>,
    birds: Query<(&Bird, &Transform), Without<Creature>>,
    mut all: Query<(Entity, &mut Creature, &mut Dolphin, &mut Transform), Without<Bird>>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut parts: Query<&mut Transform, (Without<Creature>, Without<Bird>, Without<Camera3d>)>,
    (plain, standard, mut skins): (Query<&MeshMaterial3d<StandardMaterial>>, Res<Assets<StandardMaterial>>, ResMut<Assets<DolphinSkin>>),
) {
    let dt = time.delta_secs().clamp(1e-4, 0.05);
    let now = time.elapsed_secs();
    let dem = island.as_ref().map(|i| &*i.dem);
    let (Ok(eye), Ok((bird, bird_at))) = (cameras.single(), birds.single()) else { return };
    let eye = origin.map(eye.translation);
    let here = origin.map(bird_at.translation);
    let ahead = bird_at.forward().xz().normalize_or(Vec2::X);
    for (entity, mut c, mut d, mut t) in &mut all {
        let Kind::Dolphin(mode) = c.kind else { continue };
        let d = &mut *d;
        c.age += dt;
        if d.joints.is_none() {
            let mut found = [Entity::PLACEHOLDER; 10];
            for e in children.iter_descendants(entity) {
                let Ok(name) = names.get(e) else { continue };
                match name.as_str() {
                    "flipper_l" => found[8] = e,
                    "flipper_r" => found[9] = e,
                    spine => {
                        if let Some(k) = spine.strip_prefix("spine_").and_then(|k| k.parse::<usize>().ok()).filter(|k| *k < 8) {
                            found[k] = e;
                        }
                    }
                }
            }
            // (her own skin, as the water lies otherwise on each)
            if found.iter().all(|e| *e != Entity::PLACEHOLDER) {
                for e in children.iter_descendants(entity) {
                    if let Ok(material) = plain.get(e)
                        && let Some(base) = standard.get(&material.0)
                    {
                        let skin = d.skin.get_or_insert_with(|| skins.add(DolphinSkin { base: base.clone(), extension: Skin::default() })).clone();
                        commands.entity(e).remove::<MeshMaterial3d<StandardMaterial>>().insert(MeshMaterial3d(skin));
                    }
                }
                if d.skin.is_some() {
                    d.joints = Some(found);
                }
            }
        }
        let off = c.at.distance(eye);
        let near = off < 260.0;
        if off < 700.0 {
            sea.ask(d.at.xz());
        }
        let level = if off < 700.0 { sea.height(&swell, dem, d.at.xz()) } else { swell.height_at(dem, d.at.xz()) };
        // (the waves carry up and down what is in the water with them, the less the deeper it is: her,
        // and the way her body is to follow. Left where it was, it stood in the air as a wave fell away)
        let rise = if c.age > 0.5 { (level - d.level).clamp(-0.4, 0.4) } else { 0.0 };
        let with_water = |y: f32| if y < level + 0.12 { rise * (0.16 * (y - level).min(0.0)).exp() } else { 0.0 };
        if !matches!(d.act, Act::Air { .. }) {
            d.at.y += with_water(d.at.y);
        }
        for p in &mut d.way {
            p.y += with_water(p.y);
        }
        for p in &mut d.were {
            p.y += with_water(p.y);
        }
        d.level = level;
        let depth = d.at.y - level;
        let floor = dem.map_or(-99.0, |dem| dem.ground(d.at.x, d.at.z));
        d.since += dt;

        // ---- what she does next ------------------------------------------------------------------
        let pod = pod(mode, c.home.xz(), now, &life);
        let pair = (c.index / 2) as u32 + (c.home.x.to_bits() % 997) * 7;
        let own = d.own;
        let due = |period: f32, salt: u32| ((now - (c.index % 2) as f32 * (0.08 + 0.14 * own)) / period + hash(pair * 13 + salt)).floor() as i32;
        // A bird low over them: they turn to run with her, as they do before a ship's bows, and come
        // out beside her and before her, so timed that she sees them up as she gets there; and when
        // she calls
        d.greeted -= dt;
        let to_her = d.at.xz() - here.xz();
        let (along, across) = (to_her.dot(ahead), to_her.perp_dot(ahead).abs());
        let low = matches!(bird.perch, Perch::Flying) && here.y - level < 22.0;
        let with_her = low && along > -45.0 && along < 85.0 && across < 48.0;
        d.racing += (if with_her { 1.0 } else { 0.0 } - d.racing) * (1.0 - (-if with_her { 1.8 } else { 0.5 } * dt).exp());
        let reaches = along - (bird.speed - 7.0).max(0.0) * 1.35;
        let comes = low && reaches > 3.0 && reaches < 34.0 && across < 26.0;
        let calls = controls.call && to_her.length() < 170.0;
        if (comes || calls) && d.greeted < 0.0 && d.soon < 0.0 && off < 260.0 {
            d.greeted = if low { 2.6 + 2.6 * own } else { 7.0 + 5.0 * own };
            if hash(c.index as u32 * 71 + (now * 3.0) as u32) < if mode == 2 { 0.55 } else { 0.75 } {
                d.soon = if calls { 0.3 + 1.1 * own } else { 0.5 * own };
            }
        }
        let greet = d.soon >= 0.0 && d.soon < dt;
        if d.soon >= 0.0 {
            d.soon -= dt;
        }
        if d.act == Act::Swim {
            let (breath, leap) = (due(pod.breath, 1), due(pod.leap, 2));
            let first = d.breath == i32::MIN;
            let leaps = greet || (leap != d.leapt && !first && hash(pair * 31 + leap as u32) < pod.often);
            if leaps && off < 900.0 && floor < level - 3.5 {
                // (of a pair one may spin)
                let spins = hash(c.index as u32 * 17 + leap as u32 * 5 + now as u32) < if mode == 1 { 0.16 } else { 0.28 };
                let h = |k: u32| hash(c.index as u32 * 53 + leap as u32 * 19 + k);
                d.leap = if spins {
                    Vec3::new(3.6 + 0.8 * h(1) + 2.0 * d.racing, 5.9 + 0.7 * h(2), 2.5 + (h(3) * 2.4).floor())
                } else {
                    Vec3::new(5.6 + 1.6 * h(1) + 1.8 * d.racing, 4.3 + 1.2 * h(2) + 0.6 * d.racing, 0.0)
                };
                d.act(Act::Run { up: false });
            } else if breath != d.breath {
                if !first {
                    d.act(Act::Breathe { over: false });
                }
                d.breath = breath;
            }
            d.leapt = leap;
        }

        // ---- and how she gets there ------------------------------------------------------------------
        let right = Vec2::new(-pod.way.y, pod.way.x);
        let place = station(mode, c.index, now, own);
        let wanted = pod.middle + right * place.x + pod.way * place.y;
        // (to it in her own time, and on her way all the while: she does not stop and turn for it)
        let short = ((wanted - d.at.xz()) * 0.45).clamp_length_max((pod.most - pod.speed).max(1.5));
        let mut go = pod.way * (pod.speed + short.dot(pod.way).max(-0.4 * pod.speed)) + right * short.dot(right);
        // (out to where it is deep)
        if floor > level - 2.6
            && let Some(dem) = dem
        {
            let down = Vec2::new(dem.ground(d.at.x - 8.0, d.at.z) - dem.ground(d.at.x + 8.0, d.at.z), dem.ground(d.at.x, d.at.z - 8.0) - dem.ground(d.at.x, d.at.z + 8.0));
            go += down.normalize_or_zero() * 5.0;
        }
        let go = go.clamp_length_max(pod.most);
        let go = go.lerp(ahead * (8.8 + 1.0 * own) + right * (place.x * 0.12), d.racing * if mode == 1 { 0.0 } else { 0.92 });
        let was = d.at;
        match d.act {
            Act::Air { level: left } => {
                d.leap.y -= 9.81 * dt;
                let v = Vec3::new(d.heading.x * d.leap.x, d.leap.y, d.heading.y * d.leap.x);
                d.at += v * dt;
                d.speed = v.length();
                d.pitch = v.y.atan2(d.leap.x);
                d.turning *= (-4.0 * dt).exp();
                if d.leap.y < 0.0 && d.at.y < level.max(left - 2.0) {
                    d.act(Act::Under);
                }
            }
            act => {
                // Faster or slower, as hard as a tail can
                let (aim, pull) = match act {
                    Act::Run { .. } => (Vec2::new(d.leap.x, d.leap.y).length() * 1.04, 11.0),
                    Act::Under => (go.length().max(2.0), 4.0 - 2.0 * d.racing),
                    _ => (go.length().max(if mode == 2 { 1.3 } else { 2.2 }), 3.2),
                };
                d.speed += (aim - d.speed).clamp(-pull * dt, pull * dt);
                // Round, level
                let angle = d.heading.angle_to(go.normalize_or(d.heading));
                let turn = (angle * 1.7).clamp(-1.5, 1.5) * if matches!(act, Act::Run { .. }) { 0.35 } else { 1.0 };
                d.turning += (turn - d.turning) * (1.0 - (-5.0 * dt).exp());
                d.heading = Vec2::from_angle(d.turning * dt).rotate(d.heading).normalize_or(Vec2::X);
                // Up and down
                let cruise = -(0.75 + 0.7 * own) * (1.0 - 0.35 * d.racing) - 0.22 * (now * 0.45 + own * 9.0).sin();
                let cruise = cruise.max(floor - level + 0.8).min(-0.35);
                let (pitch, quick) = match act {
                    Act::Swim => (((cruise - depth) / (d.speed * 0.7 + 0.9)).clamp(-0.4, 0.4), 2.2),
                    Act::Breathe { over: false } => (0.34, 2.6),
                    Act::Breathe { over: true } => (-0.36, 2.0 + 0.28 * d.speed),
                    Act::Run { up: false } => (-0.5, 3.4),
                    Act::Run { up: true } => (d.leap.y.atan2(d.leap.x) + 0.06, 4.2),
                    _ => (if depth > -1.0 { -0.35 } else { 0.0 }, 2.4),
                };
                d.pitch += (pitch - d.pitch).clamp(-quick * dt, quick * dt);
                d.at += d.forward() * (d.speed * dt);
                let depth = d.at.y - level;
                match act {
                    Act::Breathe { over: false } if depth > -0.045 => d.act = Act::Breathe { over: true },
                    Act::Breathe { over: true } if depth < -0.5 => d.act(Act::Swim),
                    Act::Breathe { .. } if d.since > 4.0 => d.act(Act::Swim),
                    Act::Run { up: false } if d.since > 0.85 - 0.45 * d.racing || depth < -2.0 || d.at.y < floor + 1.2 => d.act = Act::Run { up: true },
                    Act::Run { up: true } if depth > -0.04 => {
                        d.leapt = due(pod.leap, 2);
                        d.act(Act::Air { level });
                    }
                    Act::Run { .. } if d.since > 3.5 => d.act(Act::Under),
                    Act::Under if d.since > 0.6 && depth < -0.6 => d.act(Act::Swim),
                    _ => {}
                }
                // (never out of it but by a leap)
                if !matches!(d.act, Act::Air { .. }) && d.at.y > level + 0.07 {
                    d.at.y = level + 0.07;
                    d.pitch = d.pitch.min(0.0);
                }
                if d.at.y < floor + 0.35 {
                    d.at.y = floor + 0.35;
                    d.pitch = d.pitch.max(0.0);
                }
            }
        }
        // Round and round: started as she leaves the water, held by it as soon as she is back
        let rounds = d.leap.z;
        let spin = if matches!(d.act, Act::Air { .. }) && rounds > 0.0 { rounds * TAU / (2.0 * 6.2 / 9.81) * if own > 0.5 { 1.0 } else { -1.0 } } else { 0.0 };
        d.spinning += (spin - d.spinning) * (1.0 - (-if spin != 0.0 { 9.0 } else { 5.0 } * dt).exp());
        d.roll += d.spinning * dt;
        if spin == 0.0 {
            // Upright again the short way, and leaning into her turns; at the bows she lies on her side now
            // and then to look up
            let lie = if mode == 1 && d.act == Act::Swim { 0.9 * smoothstep(0.55, 0.9, (now * 0.21 + own * 30.0).sin()) * (own - 0.5).signum() } else { 0.0 };
            let lean = (d.turning * 0.55).clamp(-0.7, 0.7) + lie;
            let turns = ((d.roll - lean) / TAU).round() * TAU;
            d.roll += (lean + turns - d.roll) * (1.0 - (-3.0 * dt).exp());
        }
        c.at = d.at;
        c.vel = (d.at - was) / dt;
        if env_or("DOLPHIN_LOG", 0u8) != 0 && c.index < 2 {
            info!("DOLPHIN {} at {:.0} {:.0}, {along:.0} m ahead of her and {across:.0} aside, {:?} since {:.2} depth {:.2} level {:.2} speed {:.1} pitch {:.2} roll {:.1} racing {:.2}", c.index, d.at.x, d.at.z, d.act, d.since, d.at.y - level, level, d.speed, d.pitch, d.roll, d.racing);
        }

        // ---- her body -------------------------------------------------------------------------------
        if d.way.front().is_none_or(|p| p.distance(was) > 0.035) {
            d.way.push_front(was);
            while d.way.len() > 90 {
                d.way.pop_back();
            }
        }
        if !near && off > 900.0 {
            continue;
        }
        let airborne = matches!(d.act, Act::Air { .. });
        let front = d.forward();
        // Joint by joint down the way she came, no joint bent further than a spine bends
        let mut spine = [Vec3::ZERO; 8];
        spine[0] = d.at + front * (SHOULDERS - SPINE[0]);
        let mut back = -front;
        let mut last = d.at;
        for j in 1..8 {
            let length = SPINE[j] - if j == 1 { SHOULDERS } else { SPINE[j - 1] };
            let to = (d.passed(SPINE[j] - SHOULDERS) - last).normalize_or(back);
            let most = length * (if airborne { 0.75 } else { 1.25 }) * (0.8 + 0.12 * j as f32);
            let angle = back.angle_between(to);
            if angle > 1e-4 {
                back = back.lerp(to, (most / angle).min(1.0)).normalize_or(back);
            }
            last += back * length;
            spine[j] = last;
        }
        // The beat of the tail: harder the faster she goes, let be now and then, hardly at all in the air
        let wanted = match d.act {
            Act::Run { .. } => 1.5,
            Act::Air { .. } => 0.32,
            Act::Breathe { .. } => 0.55,
            _ => {
                let glide = smoothstep(-0.2, 0.5, (now * 0.8 + own * 50.0).sin());
                (0.35 + 0.14 * d.speed) * (0.35 + 0.65 * glide)
            }
        };
        d.effort += (wanted - d.effort) * (1.0 - (-4.0 * dt).exp());
        d.beat += TAU * (0.55 + 0.26 * d.speed.min(9.0)) * dt * if airborne { 0.55 } else { 1.0 };
        let mut body = spine;
        let up_at = |j: usize, roll: f32| -> (Vec3, Vec3) {
            let a = if j == 0 { d.at + front * 0.3 } else { spine[j - 1] };
            let b = if j == 7 { spine[7] } else { spine[j + 1] };
            let way = (a - b).normalize_or(front);
            let up = (Vec3::Y - way * way.y).normalize_or(Vec3::new(-d.heading.x, 0.0, -d.heading.y));
            (way, Quat::from_axis_angle(way, roll) * up)
        };
        // (a spin starts at her head and runs down her)
        let rolled = |j: usize| d.roll - d.spinning * 0.028 * j as f32;
        for j in 0..8 {
            let share = ((SPINE[j] - 0.55) / 1.28).max(0.0);
            let swing = 0.155 * d.effort * share * share * (d.beat - 2.3 * SPINE[j] / 1.9).sin() - 0.012 * d.effort * (1.0 - share) * d.beat.sin();
            body[j] = spine[j] + up_at(j, rolled(j)).1 * swing;
        }
        let middle = body[3];
        t.translation = origin.render(middle);
        t.rotation = Quat::IDENTITY;
        t.scale = Vec3::splat(c.scale * (0.96 + 0.1 * own));
        let size = t.scale.x;
        if let Some(joints) = d.joints {
            let frame = |j: usize| -> Quat {
                let a = if j == 0 { body[0] + (d.at - spine[1]).normalize_or(front) * 0.3 } else { body[j - 1] };
                let b = if j == 7 { body[7] } else { body[j + 1] };
                let way = (a - b).normalize_or(front);
                let up = (up_at(j, rolled(j)).1).reject_from(way).normalize_or(Vec3::Y);
                Quat::from_mat3(&Mat3::from_cols(way.cross(up), up, -way))
            };
            for j in 0..8 {
                let mut turn = frame(j);
                if j == 7 {
                    // (the flukes give to the water: they trail the tail that swings them)
                    turn *= Quat::from_rotation_x(0.42 * d.effort.min(1.3) * (d.beat - 2.3 * 0.96).cos());
                }
                if let Ok(mut part) = parts.get_mut(joints[j]) {
                    *part = Transform { translation: (body[j] - middle) / size, rotation: turn, scale: Vec3::ONE };
                }
            }
            let shoulders = frame(0).slerp(frame(1), 0.5);
            for (k, side) in [(8usize, -1.0f32), (9, 1.0)] {
                // Held out to steer by, the inner one lower in a turn; close to her in the air
                let tuck = if airborne { 0.35 } else { 0.0 };
                let trim = 0.18 * (now * 1.3 + own * 20.0 + side).sin() * 0.4 - side * d.turning * 0.22 - (d.pitch * 0.25).clamp(-0.2, 0.2);
                if let Ok(mut part) = parts.get_mut(joints[k]) {
                    *part = Transform {
                        translation: (d.at - middle) / size + shoulders * Vec3::new(side * FLIPPER.x, FLIPPER.y, 0.0),
                        rotation: shoulders * Quat::from_rotation_x(trim) * Quat::from_rotation_y(-side * tuck),
                        scale: Vec3::ONE,
                    };
                }
            }
        }

        // ---- and the water ----------------------------------------------------------------------------
        if off > 420.0 {
            continue;
        }
        let tail = body[7];
        sea.ask(tail.xz());
        let tail_level = sea.height(&swell, dem, tail.xz());
        let level_at = |j: usize| level + (tail_level - level) * ((SPINE[j] - SHOULDERS) / TRAIL).clamp(0.0, 1.0);
        if let Some(mut skin) = d.skin.as_ref().and_then(|skin| skins.get_mut(skin)) {
            let (from, to) = (origin.render(d.at), origin.render(tail));
            let along = (to - from).xz();
            let slope = along / along.length_squared().max(0.05) * (tail_level - level);
            let on_map = Vec2::new(origin.offset.x.rem_euclid(512.0), origin.offset.y.rem_euclid(512.0));
            skin.extension = Skin { water: Vec4::new(level, slope.x, slope.y, 0.0), at: Vec4::new(from.x, on_map.x, from.z, on_map.y) };
        }
        let heading = Vec3::new(d.heading.x, 0.0, d.heading.y);
        let aside = heading.cross(Vec3::Y);
        let quick = (d.speed / 3.2).min(1.6);
        let far = smoothstep(260.0, 90.0, off);
        for j in 0..8 {
            let l = level_at(j);
            let over = body[j].y - l;
            let before = std::mem::replace(&mut d.over[j], over);
            let from = std::mem::replace(&mut d.were[j], body[j]);
            let r = GIRTH[j];
            let at = Vec3::new(body[j].x, l, body[j].z);
            let moved = (body[j] - from) / dt;
            if from.distance(body[j]) > 1.5 {
                continue;
            }
            // Under it but near, she lifts it as she goes by; breaking it, she presses it aside
            let out = ((over + r) / (2.0 * r)).clamp(0.0, 1.0);
            if off < 90.0 && out < 1.0 && over > -1.3 && j % 2 == 0 {
                let lifted = -0.075 * (-(-over - r).max(0.0) / 0.45).exp();
                let head = (lifted + (0.11 - lifted) * smoothstep(0.02, 0.5, out)) * quick * (r / 0.13).min(1.1);
                ripples.pushes.push(RipplePush { at: origin.render(at).xz(), from: origin.render(from).xz(), radius: 0.26 + r * 1.3, head });
            }
            let place = origin.render(at);
            if !near {
                continue;
            }
            // Where she goes through the surface: up out of it, or down into it
            let through = (over > 0.0) != (j + 1 < 8 && body[j + 1].y > level_at(j + 1)) && j < 7;
            if through && d.speed > 1.5 {
                let hole = place + heading * 0.04;
                let steep = (moved.y.abs() / 4.0).min(1.5);
                let n = (dt * far * (110.0 + 520.0 * steep)) as usize + usize::from(spray.random() < 0.3);
                for _ in 0..n {
                    let a = spray.random() * TAU;
                    let (out, up, s, life) = (spray.random(), spray.random(), spray.random(), spray.random());
                    let round = aside * a.cos() + heading * a.sin();
                    let throw = if moved.y > 0.0 { moved * (0.18 + 0.3 * up) + round * (0.35 + 0.9 * out) } else { round * (0.6 + 1.5 * out) + heading * d.speed * 0.12 + Vec3::Y * (0.7 + 2.7 * up * up) * steep.max(0.35) };
                    spray.drop(hole + round * r * 1.1 + Vec3::Y * 0.02, throw, 0.007 + 0.02 * s * s, 0.35 + 0.55 * life);
                }
                spray.foam(hole, 0.22 + 0.2 * steep, 0.22 + 0.2 * steep);
            } else if out > 0.12 && out < 0.97 && !airborne {
                // Rolling through it: a line of white along either flank, and a few drops off her back
                for side in [-1.0f32, 1.0] {
                    if spray.random() < 0.5 {
                        spray.foam(place + aside * side * (r * 0.95 + 0.03), 0.07, 0.6);
                    }
                }
                if spray.random() < 9.0 * quick * dt {
                    let (up, across) = (spray.random(), spray.random() - 0.5);
                    spray.burst(place + aside * across * r * 2.0, 0.04, 2, moved * 0.45 + Vec3::Y * (0.5 + 0.9 * up), 0.35, 0.008, 0.35);
                }
            }
            // One part after the other in, or out
            let splash = origin.render(at).xz();
            if before < 0.0 && over >= 0.0 && (j == 0 || j == 2) {
                let hard = (moved.y / 4.0).clamp(0.12, 1.4);
                ripples.splashes.push(RippleSplash { at: splash, radius: 0.34 + 0.2 * hard, height: (0.03 + 0.11 * hard) * if j == 0 { 0.5 } else { 1.0 } });
                if j == 2 && hard > 0.6 {
                    spray.burst(place, 0.22, (70.0 * far) as usize, moved * 0.34 + Vec3::Y * 0.5, 1.1, 0.018, 0.8);
                    spray.foam(place, 0.6, 0.4);
                    life.hear(ShotKind::Splash, 0.10, at);
                }
            }
            if before > 0.0 && over <= 0.0 {
                let hard = (-moved.y / 4.0).clamp(0.08, 1.6);
                let spun = d.spinning.abs() > 4.0;
                if j == 0 || j == 2 || j == 7 {
                    let share = [0.45, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.45][j];
                    ripples.splashes.push(RippleSplash { at: splash, radius: 0.36 + 0.16 * hard + if spun { 0.16 } else { 0.0 }, height: -(0.025 + 0.115 * hard) * share });
                }
                if hard > 0.5 && (j == 1 || j == 7) {
                    let power = if j == 7 { 0.22 } else { 0.42 } * hard * if spun { 2.6 } else { 1.0 };
                    spray.splash(place, power * far.max(0.4), heading * d.speed * 0.35);
                    if j == 1 {
                        life.hear(ShotKind::Splash, if spun { 0.42 } else { 0.22 }, at);
                    }
                }
            }
        }
        if !near {
            continue;
        }
        // Her breath: short, as soon as the crown of her head is out
        let crown = body[0] + Vec3::Y * 0.08;
        let clear = crown.y - level > 0.05;
        if clear && !d.blown && !airborne {
            let at = origin.render(crown);
            spray.mist(at, 0.04, 7, Vec3::Y * 2.5 + heading * d.speed * 0.45, 0.5, 0.1, 0.75);
            spray.burst(at, 0.04, 14, Vec3::Y * 2.4 + heading * d.speed * 0.4, 0.7, 0.008, 0.5);
            life.hear(ShotKind::Blow, 0.16, crown);
        }
        d.blown = clear;
        // Water runs off her in the air, and flies from her as she spins
        if airborne && d.since < 1.3 {
            let wet = (1.0 - d.since / 1.3) * far;
            let n = (dt * (150.0 + 22.0 * d.spinning.abs()) * wet) as usize + usize::from(spray.random() < 0.4);
            for _ in 0..n {
                let j = (spray.random() * 7.99) as usize;
                let a = spray.random() * TAU;
                let (way, up) = up_at(j, rolled(j) + a);
                let around = way.cross(up) * d.spinning * (GIRTH[j] + 0.1);
                let (s, l) = (spray.random(), spray.random());
                let from = body[j] + up * (GIRTH[j] + if d.spinning.abs() > 4.0 { 0.12 * spray.random() } else { 0.0 });
                if from.y > level {
                    spray.drop(origin.render(from), c.vel * 0.94 - around * 0.8 + up * 0.35, 0.006 + 0.016 * s * s, 0.5 + 0.5 * l);
                }
            }
        }
    }
}

/// Puts the ripples where they are to be seen: about what touches the water nearest to the eye.
fn centre_ripples(mut ripples: ResMut<Ripples>, cameras: Query<&Transform, With<Camera3d>>, mut was: Local<Option<Vec2>>, mut shifts: MessageReader<crate::origin::OriginShifted>) {
    for _ in shifts.read() {
        ripples.moved_origin += 1;
        *was = None;
    }
    let Ok(eye) = cameras.single() else { return };
    let eye = eye.translation.xz();
    let (mut sum, mut weight) = (Vec2::ZERO, 0.0);
    for at in ripples.pushes.iter().map(|p| p.at).chain(ripples.splashes.iter().map(|s| s.at)) {
        let w = 1.0 / (1.0 + (at - eye).length_squared() * 0.004);
        sum += at * w;
        weight += w;
    }
    if weight > 0.0 {
        // (no further off than its waves can be drawn)
        let wanted = eye + (sum / weight - eye).clamp_length_max(38.0);
        let from = was.filter(|p| p.distance(wanted) < 40.0).unwrap_or(wanted);
        ripples.center = from.lerp(wanted, 0.08);
        *was = Some(ripples.center);
        let middle = ripples.center;
        let inside = |p: Vec2| (p - middle).abs().max_element() < 31.0;
        ripples.pushes.retain(|p| inside(p.at));
        ripples.splashes.retain(|s| inside(s.at));
    }
}

/// `DOLPHIN_CAM=metres,height,bearing[,which]`: the eye keeps that far from one of them, to look at her.
fn watch(origin: Res<MapOrigin>, all: Query<(&Creature, &Dolphin), Without<Camera3d>>, mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>, time: Res<Time>, mut held: Local<Option<(Vec3, Vec3)>>) {
    let Ok(text) = std::env::var("DOLPHIN_CAM") else { return };
    let v: Vec<f32> = text.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let [far, high, bearing, ..] = v[..] else { return };
    let which = v.get(3).map_or(0, |w| *w as usize);
    let Ok((mut eye, mut lens)) = cameras.single_mut() else { return };
    let Some((c, d)) = all.iter().filter(|(c, _)| c.index == which).min_by(|a, b| a.1.at.distance_squared(origin.map(eye.translation)).total_cmp(&b.1.at.distance_squared(origin.map(eye.translation)))) else { return };
    let _ = c;
    let (at, way) = held.get_or_insert((d.at, Vec3::new(d.heading.x, 0.0, d.heading.y)));
    let k = 1.0 - (-2.5 * time.delta_secs()).exp();
    *at += Vec3::new(d.heading.x, 0.0, d.heading.y) * d.speed * time.delta_secs();
    *at = at.lerp(d.at.with_y(d.level), k);
    *way = way.lerp(Vec3::new(d.heading.x, 0.0, d.heading.y), k * 0.3).normalize_or(Vec3::X);
    let from = *at - Quat::from_rotation_y(-bearing.to_radians()) * *way * far + Vec3::Y * high;
    *eye = Transform::from_translation(origin.render(from)).looking_at(origin.render(*at + Vec3::Y * 0.3), Vec3::Y);
    if let Projection::Perspective(p) = lens.as_mut() {
        p.fov = 42f32.to_radians();
    }
}

/// `DOLPHIN_LOG=2`: small red balls on the sea where it is thought to be, along the first one's way.
fn marks(mut commands: Commands, origin: Res<MapOrigin>, (mut sea, swell, island): (ResMut<SeaLevel>, Res<Swell>, Option<Res<tahiti::Island>>), all: Query<(&Creature, &Dolphin)>, mut balls: Query<&mut Transform, With<Mark>>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    if env_or("DOLPHIN_LOG", 0u8) < 2 {
        return;
    }
    if balls.is_empty() {
        let mesh = meshes.add(Sphere::new(0.06).mesh().ico(2).unwrap());
        let red = materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.05, 0.02), unlit: true, ..default() });
        for _ in 0..9 {
            commands.spawn((Mark, Mesh3d(mesh.clone()), MeshMaterial3d(red.clone()), Transform::IDENTITY, bevy::light::NotShadowCaster));
        }
    }
    let dem = island.as_ref().map(|i| &*i.dem);
    let Some((_, d)) = all.iter().find(|(c, _)| c.index == 0) else { return };
    for (k, mut t) in balls.iter_mut().enumerate() {
        let p = d.at.xz() + d.heading * (k as f32 - 4.0) * 0.8;
        sea.ask(p);
        let h = sea.height(&swell, dem, p);
        t.translation = origin.render(Vec3::new(p.x, h, p.y));
        if k == 4 {
            info!("MARK waves {:.2} read {} {:.3} s ago, swell {:.2} in all {h:.2}", h - swell.height_at(dem, p), sea.read(p), sea.age(), swell.height_at(dem, p));
        }
    }
}

#[derive(Component)]
struct Mark;

pub struct DolphinsPlugin;

impl Plugin for DolphinsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((bevy_fft::ripples::RipplesPlugin, MaterialPlugin::<DolphinSkin>::default()))
            .add_systems(Update, (free_pods, stock, swim).chain().after(super::journey_life::creatures).before(super::chase_camera).run_if(in_state(Screen::Playing)))
            .add_systems(Update, watch.after(super::chase_camera).before(centre_ripples).run_if(in_state(Screen::Playing)))
            .add_systems(Update, marks.after(swim).run_if(in_state(Screen::Playing)))
            .add_systems(Update, centre_ripples.after(super::chase_camera).after(super::water_trail).run_if(in_state(Screen::Playing)));
    }
}
