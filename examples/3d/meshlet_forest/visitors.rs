//! Birds of her own kind that come out to meet her in free flight as she comes in to an island
//! from the open sea (the user, 15 December: "only when i approach a island ..., they need to stay
//! around 30 seconds, and enter and exit the camera gracefully").
//!
//! Once she has been out over open water, more than [`OPEN_SEA`] from any land, and comes in
//! towards a coast, [`MEET`] metres off it, two or three come: the first time in a flight, and
//! about one time in two after that. Each sets out from where the picture does not show it, behind
//! her and above, wide on its own side, and comes up on her in a long, shallow glide, overtaking, to
//! its place beside her and a little ahead, where the camera has it in the picture; it calls on the
//! way. It keeps that place for half a minute, drifting about it, then banks away outwards and
//! falls behind, out of the picture, one after the other. A bird is only ever taken away where the
//! picture does not have it, or too far off to be seen.
//!
//! They are the story's flock birds (`journey_life.rs`): the player's model, its wings worked by
//! `journey_life::rigs`.
//!
//! `VISITORS=0`: never; `VISITORS=2`: at every approach (tests). `VISITORS_LOG=1`: what they do; `2`:
//! where each is about her, four times a second.

use super::{
    afloat::SeaLevel,
    journey_air::Swell,
    journey_life::{Creature, Kind, Life, Rig},
    seaplane, smoothstep, Bird, Flight, Mode, Perch, Screen,
};
use crate::{env_or, origin::MapOrigin, sounds::ShotKind, tahiti};
use bevy::{gltf::GltfAssetLabel, prelude::*, world_serialization::WorldAssetRoot};
use std::f32::consts::TAU;

/// Out at sea: farther than this from any land, metres. Only then does coming in count.
const OPEN_SEA: f32 = 1800.0;
/// Coming in: this near a coast, metres, and closing on it.
const MEET: f32 = 1200.0;
/// Not when she is higher than this over the sea, metres.
const HIGHEST: f32 = 400.0;
/// After the first approach of a flight, how often they come.
const CHANCE: f32 = 0.5;
/// Seconds from setting out to being in its place beside her (the first; the others a little
/// after), and how long they keep their places.
const COMING: f32 = 8.0;
const STAYING: f32 = 30.0;

/// The places beside her, by slot: metres across (right positive), metres up, and how far out
/// in the picture, as a share of half its width; each is as far ahead of her as that needs.
const PLACES: [(f32, f32, f32); 3] = [(2.6, 0.4, 0.62), (-3.3, 1.0, 0.6), (4.4, 1.7, 0.56)];

#[derive(Component)]
pub struct Visitor {
    slot: usize,
    /// Where it set out from about her: across, along her way, up.
    from: Vec3,
    /// When it is in its place, and when it leaves it (seconds after it set out).
    arrive: f32,
    leave: f32,
    called: bool,
    arrived: bool,
    /// Leaving: the way it goes off.
    away: Option<Vec3>,
    seed: f32,
}

#[derive(Default)]
struct Watch {
    /// She has been out on the open sea since they last came, or were last not to.
    armed: bool,
    /// The coast's distance last frame, and how fast she is closing on it (smoothed).
    coast: Option<f32>,
    closing: f32,
    /// How many times this flight she has come in to land from the open sea.
    approaches: u32,
    /// Her way, smoothed: what the places beside her are laid out along.
    way: Option<Vec3>,
    /// How far behind her the camera is, smoothed.
    behind: f32,
    /// Where she was last frame (map coordinates), and how fast she went since (smoothed).
    was: Option<Vec3>,
    moving: Vec3,
    rng: u32,
}

fn random(state: &mut u32, now: f32) -> f32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) ^ now.to_bits();
    let mut h = *state;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[expect(clippy::too_many_arguments)]
fn visit(
    mut commands: Commands,
    time: Res<Time>,
    (screen, flight, model, origin): (Res<State<Screen>>, Res<Flight>, Res<Model>, Res<MapOrigin>),
    (island, water, swell): (Option<Res<tahiti::Island>>, Res<SeaLevel>, Res<Swell>),
    mut life: ResMut<Life>,
    birds: Query<(&Bird, &Transform), Without<Visitor>>,
    cameras: Query<(&Transform, &Projection), (With<Camera3d>, Without<Visitor>)>,
    mut visitors: Query<(Entity, &mut Visitor, &mut Creature, &mut Transform)>,
    mut watch: Local<Watch>,
) {
    // Only in free flight; gone with it
    if flight.active != Some(Mode::Free) {
        for (entity, ..) in &visitors {
            commands.entity(entity).despawn();
        }
        let rng = watch.rng;
        *watch = Watch { rng, ..default() };
        return;
    }
    if *screen.get() != Screen::Playing {
        return;
    }
    let (Some(island), Ok((bird, b)), Ok((eye, Projection::Perspective(lens)))) = (island, birds.single(), cameras.single()) else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    if dt <= 0.0 {
        return;
    }
    let now = time.elapsed_secs();
    let log = env_or("VISITORS_LOG", 0u8) != 0;
    let dem = &*island.dem;
    let here = origin.map(b.translation);
    let flying = matches!(bird.perch, Perch::Flying) && !flight.on_foot && !seaplane::aboard(&flight);
    let forward = *b.forward();
    let moved = watch.was.map_or(forward * bird.speed, |was| (here - was) / dt);
    watch.was = Some(here);
    watch.moving = if watch.moving == Vec3::ZERO { moved } else { watch.moving.lerp(moved, 1.0 - (-12.0 * dt).exp()) };
    let way = watch.way.map_or(forward, |w| w.lerp(forward, 1.0 - (-2.5 * dt).exp()).normalize_or(forward));
    watch.way = Some(way);
    let level = way.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let right = level.cross(Vec3::Y);
    // How far behind her the camera is, while it is behind her (the right stick takes it round her)
    if watch.behind <= 0.0 {
        watch.behind = 3.5;
    }
    let from_her = eye.translation - b.translation;
    let back = -from_her.dot(level);
    if back > 0.8 * from_her.length() && from_her.length() < 20.0 {
        watch.behind += (back.clamp(1.5, 8.0) - watch.behind) * (1.0 - (-1.5 * dt).exp());
    }
    let (tan_v, tan_h) = ((lens.fov * 0.5).tan(), (lens.fov * 0.5).tan() * lens.aspect_ratio);
    // Whether the picture has a point (map coordinates), `margin` metres about it counted in
    let seen = |p: Vec3, margin: f32| {
        let rel = eye.rotation.inverse() * (origin.render(p) - eye.translation);
        let depth = -rel.z;
        depth > 0.2 && (rel.x.abs() - margin) / depth < tan_h && (rel.y.abs() - margin) / depth < tan_v
    };
    // The lowest a bird goes: over the sea's waves, over the trees
    let floor = |p: Vec3| {
        let ground = dem.ground(p.x, p.z);
        if ground > 0.0 { ground + dem.canopy_height(p.x, p.z) * 0.85 + 1.2 } else { water.height(&swell, Some(dem), p.xz()) + 0.6 }
    };
    let at_her = |o: Vec3| here + right * o.x + way * o.y + Vec3::Y * o.z;
    // A slot's place beside her, about which it drifts in its own time
    let behind = watch.behind;
    let place = |slot: usize, seed: f32| {
        let (across, up, share) = PLACES[slot % PLACES.len()];
        let along = (across.abs() / (tan_h.atan() * share).tan() - behind).clamp(0.5, 14.0);
        Vec3::new(
            across + across.signum() * 0.35 * (now * 0.5 + seed * 7.0).sin(),
            along + 0.9 * (now * 0.23 + seed * 11.0).sin(),
            up + 0.3 * (now * 0.67 + seed * 5.0).sin(),
        )
    };

    // Coming in from the open sea
    let coast = dem.coast_distance(here.x, here.z);
    let at_sea = dem.model(here.x, here.z) <= 0.5;
    if let Some(was) = watch.coast {
        watch.closing += ((was - coast) / dt - watch.closing) * (1.0 - (-1.0 * dt).exp());
    }
    watch.coast = Some(coast);
    if at_sea && coast > OPEN_SEA && !watch.armed {
        watch.armed = true;
        if log {
            info!("Visitors: out on the open sea, {coast:.0} m from land.");
        }
    }
    let asked = env_or("VISITORS", 1u8);
    if watch.armed && flying && at_sea && coast < MEET && here.y < HIGHEST && watch.closing > 0.35 * bird.speed.max(5.0) && asked != 0 {
        watch.armed = false;
        watch.approaches += 1;
        let first = watch.approaches == 1;
        let comes = asked >= 2 || first || random(&mut watch.rng, now) < CHANCE;
        let n = if random(&mut watch.rng, now) < 0.5 { 2 } else { 3 };
        if log {
            info!(
                "Visitors: coming in to land, {coast:.0} m off, {:.0} m up, closing at {:.1} m/s: approach {}, {}.",
                here.y,
                watch.closing,
                watch.approaches,
                if !comes { "none come".to_string() } else if visitors.is_empty() { format!("{n} come") } else { "some still here".to_string() }
            );
        }
        if comes && visitors.is_empty() {
            for slot in 0..n {
                let side = PLACES[slot].0.signum();
                let seed = random(&mut watch.rng, now);
                let jitter = Vec3::new(side * 4.0 * random(&mut watch.rng, now), -8.0 * random(&mut watch.rng, now), 4.0 * random(&mut watch.rng, now));
                // From out of the picture: behind her and above, wide on its own side, or failing
                // that the other ways round (the camera may be looking anywhere)
                let ways = [
                    Vec3::new(side * 16.0, -45.0, 12.0),
                    Vec3::new(side * 24.0, -38.0, 5.0),
                    Vec3::new(side * 10.0, -55.0, 22.0),
                    Vec3::new(side * 36.0, -12.0, 16.0),
                    Vec3::new(-side * 16.0, -45.0, 12.0),
                    Vec3::new(side * 30.0, 40.0, 30.0),
                    Vec3::new(side * 6.0, -75.0, 30.0),
                ];
                let unseen = ways.iter().map(|w| *w + jitter).find(|&o| !seen(at_her(o), 3.0) && at_her(o).y > floor(at_her(o)) + 2.0);
                let from = unseen.unwrap_or(ways[ways.len() - 1]);
                let at = at_her(from);
                let arrive = COMING + 1.8 * slot as f32 + 0.8 * random(&mut watch.rng, now);
                let leave = arrive + STAYING - 2.0 + 1.7 * slot as f32 + 1.2 * random(&mut watch.rng, now);
                let mut creature = Creature::new(Kind::Flock, at, at, slot);
                creature.vel = forward * bird.speed;
                creature.phase = seed * TAU;
                let k = super::RIGGED_SCALE;
                let root = commands
                    .spawn((
                        Visitor { slot, from, arrive, leave, called: false, arrived: false, away: None, seed },
                        creature,
                        Transform::from_translation(origin.render(at)).looking_to(forward, Vec3::Y),
                        Visibility::Inherited,
                    ))
                    .id();
                let model = commands
                    .spawn((
                        ChildOf(root),
                        model.0.clone(),
                        Transform::from_translation(-super::RIGGED_CENTRE * k).with_scale(Vec3::splat(k)),
                        Visibility::Inherited,
                    ))
                    .id();
                commands.entity(root).insert(Rig::new(model, seed * TAU, random(&mut watch.rng, now) * TAU));
                if log {
                    info!(
                        "Visitors: {slot} sets out from {:.0} across, {:.0} along, {:.0} up{}; in its place in {arrive:.1} s, off in {leave:.1} s.",
                        from.x,
                        from.y,
                        from.z,
                        if unseen.is_some() { "" } else { " (seen: nowhere else to come from)" }
                    );
                }
            }
        }
    }

    // Each: coming up on her, beside her, going
    let speed = bird.speed.max(8.0);
    for (entity, mut v, mut c, mut t) in &mut visitors {
        c.age += dt;
        let age = c.age;
        // (she has come down, or is on foot: they go now)
        if !flying && v.away.is_none() && v.leave > age {
            v.leave = age + 0.4 * v.slot as f32;
        }
        let mut chase = 0.0;
        if v.away.is_none() && age < v.leave {
            let p = place(v.slot, v.seed);
            // (along her way first, inwards and down to its place after: it comes up wide of her)
            let u = (age / v.arrive).clamp(0.0, 1.0);
            let s = ((u - 0.3) / 0.7).clamp(0.0, 1.0);
            let (along, inwards) = (smoothstep(0.0, 1.0, u), smoothstep(0.3, 1.0, u));
            let o = Vec3::new(v.from.x + (p.x - v.from.x) * inwards, v.from.y + (p.y - v.from.y) * along, v.from.z + (p.z - v.from.z) * inwards);
            // (and how fast that moves about her, so that it keeps to its way, not behind it)
            let rate = if u < 1.0 { Vec3::new((p.x - v.from.x) * 6.0 * s * (1.0 - s) / 0.7, (p.y - v.from.y) * 6.0 * u * (1.0 - u), (p.z - v.from.z) * 6.0 * s * (1.0 - s) / 0.7) / v.arrive } else { Vec3::ZERO };
            let mut wanted = at_her(o);
            wanted.y = wanted.y.max(floor(wanted));
            let to = wanted - c.at;
            chase = ((to.length() - 2.5) / 5.0).clamp(0.0, 1.0);
            let lead = forward * bird.speed + right * rate.x + way * rate.y + Vec3::Y * rate.z;
            let wanted_vel = (lead + to * if u < 1.0 { 1.2 } else { 2.0 }).clamp_length_max(speed * 1.35 + 10.0);
            c.vel = c.vel.lerp(wanted_vel, 1.0 - (-3.0 * dt).exp());
            // (`VISITORS_LOG=2`: four times a second, where each is about her and where it is meant to be)
            if env_or("VISITORS_LOG", 0u8) >= 2 && (age * 4.0).floor() != ((age - dt) * 4.0).floor() {
                let rel = c.at - here;
                let vrel = c.vel - forward * bird.speed;
                info!(
                    "Visitors: {} t {age:.2} u {u:.2} at {:.1} {:.1} {:.1} meant {:.1} {:.1} {:.1} off {:.1} v {:.1} {:.1} {:.1} her {:.1} m/s, moved {:.1}",
                    v.slot,
                    rel.dot(right),
                    rel.dot(way),
                    rel.y,
                    o.x,
                    o.y,
                    o.z,
                    to.length(),
                    vrel.dot(right),
                    vrel.dot(way),
                    vrel.y,
                    bird.speed,
                    moved.length()
                );
            }
            if u >= 1.0 && !v.arrived {
                v.arrived = true;
                if log {
                    info!("Visitors: {} in its place, {:.1} across, {:.1} along, {:.1} up; in the picture: {}.", v.slot, p.x, p.y, p.z, seen(c.at, -0.5));
                }
            }
        } else {
            // Away: banking out on its own side and falling behind, climbing a little
            let side = PLACES[v.slot % PLACES.len()].0.signum();
            let away = *v.away.get_or_insert_with(|| (Quat::from_rotation_y(-side * 0.95) * level + Vec3::Y * 0.12).normalize());
            c.vel = c.vel.lerp(away * (speed * 0.9).max(13.0), 1.0 - (-1.1 * dt).exp());
            let off = (origin.render(c.at) - eye.translation).length();
            if (!seen(c.at, 1.0) && off > 25.0) || off > 1500.0 || age > v.leave + 90.0 {
                if log {
                    info!("Visitors: {} gone, {off:.0} m from the eye, {:.0} s after it set out; in the picture: {}.", v.slot, age, seen(c.at, 0.0));
                }
                commands.entity(entity).despawn();
                continue;
            }
        }
        let step = c.vel * dt;
        c.at += step;
        let lowest = floor(c.at);
        if c.at.y < lowest {
            c.at.y = lowest;
            c.vel.y = c.vel.y.max(0.0);
        }
        // Its wings: as hers beat, to catch up or climb, a few beats of its own now and then, and
        // strongly as it turns away
        let climb = (c.vel.y / 2.5).clamp(0.0, 1.0);
        let own = if (now * 0.17 + v.seed * 3.0).fract() < 0.16 { 0.7 } else { 0.0 };
        let turning = if v.away.is_some() && age - v.leave < 1.6 { 0.8 } else { 0.0 };
        c.effort = bird.flapping.clamp(0.0, 1.0).max(chase).max(climb).max(own).max(turning);
        t.translation = origin.render(c.at);
        if c.vel.length_squared() > 1e-4 {
            let facing = Transform::IDENTITY.looking_to(c.vel.normalize(), Vec3::Y).rotation;
            t.rotation = t.rotation.slerp(facing, 1.0 - (-8.0 * dt).exp());
        }
        // It calls as it comes up on her
        if !v.called && age > v.arrive * 0.6 {
            v.called = true;
            life.hear(ShotKind::Reply, [0.9, 1.04, 1.17][v.slot % 3], c.at);
        }
    }
}

/// A visitor whose meshes are drawn whether the picture has them or not (they are few). What
/// draws a mesh is made the first time it is drawn, a few frames' work: made as it sets out, out
/// of the picture, the bird is whole the moment it comes in, not some frames after.
#[derive(Component)]
struct Unculled;

fn uncull(mut commands: Commands, visitors: Query<(Entity, &Rig), (With<Visitor>, Without<Unculled>)>, children: Query<&Children>, meshes: Query<(), With<Mesh3d>>) {
    for (entity, rig) in &visitors {
        let Some(model) = rig.model else { continue };
        let found: Vec<Entity> = children.iter_descendants(model).filter(|e| meshes.contains(*e)).collect();
        if found.is_empty() {
            continue;
        }
        for e in found {
            commands.entity(e).insert(bevy::camera::visibility::NoFrustumCulling);
        }
        commands.entity(entity).insert(Unculled);
    }
}

/// The model, loaded once at the start and kept: loaded only as they set out, it waited behind the
/// island's trees streaming in, and the first test's birds were in their places some seconds before
/// they were drawn there.
#[derive(Resource)]
struct Model(WorldAssetRoot);

fn load_model(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Model(WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(super::RIGGED_BIRD)))));
}

fn free(flight: Res<Flight>) -> bool {
    flight.active == Some(Mode::Free)
}

pub struct VisitorsPlugin;

impl Plugin for VisitorsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_model).add_systems(
            Update,
            (
                visit.after(super::autopilot).before(super::chase_camera),
                super::journey_life::rigs.after(visit).before(super::chase_camera).run_if(in_state(Screen::Playing)).run_if(free),
                uncull.run_if(free),
            ),
        );
    }
}
