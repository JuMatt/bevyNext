//! A boil: a school of small fish driven up against the surface from below (chapter 2's bird pile,
//! design section 8: "inside the pile: fish burst everywhere").
//!
//! The sea breaks open in places a few metres wide, each for a second or two and running the way the
//! school flees: the small ones leap out of it in sprays, silver, hardly longer than a hand, and what
//! hunts them cuts through after them, a dark back and a tail, and goes in again. The water they
//! throw is the sea's own ([`Spray`]), and the white of it stays where they were.

use super::{afloat::{SeaLevel, Spray}, journey_air::Swell, journey_life::{Creature, Kind}};
use crate::{origin::MapOrigin, tahiti};
use bevy::prelude::*;

/// One of the school's leapers, or of their hunters: a child of the boil.
#[derive(Component)]
struct Leaper {
    hunter: bool,
    /// Which of the places where the sea is open it leaps in.
    place: usize,
    at: Vec3,
    vel: Vec3,
    /// Seconds since it came out; under the water until then.
    out: f32,
    size: f32,
}

/// Where the sea is breaking open: where (map), which way it runs, how fast, how wide; for how long still.
#[derive(Clone, Copy, Default)]
struct Burst {
    at: Vec2,
    way: Vec2,
    speed: f32,
    size: f32,
    left: f32,
}

const PLACES: usize = 7;
const SMALL: usize = 210;
const HUNTERS: usize = 14;

#[derive(Resource)]
struct Fish {
    mesh: Handle<Mesh>,
    silver: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
}

/// A fish a metre long, its head towards -Z: a spindle deeper than it is broad, a forked tail, two fins.
/// Dark above and silver below, by its vertices' colours.
fn fish() -> Mesh {
    const RINGS: usize = 11;
    const SIDES: usize = 10;
    let (mut positions, mut normals, mut colours, mut indices): (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 4]>, Vec<u32>) = Default::default();
    let colour = |up: f32| {
        let k = super::smoothstep(-0.1, 0.45, up);
        let (belly, back) = (Vec3::new(0.86, 0.88, 0.90), Vec3::new(0.045, 0.085, 0.13));
        let c = belly.lerp(back, k);
        [c.x, c.y, c.z, 1.0]
    };
    for i in 0..RINGS {
        let s = i as f32 / (RINGS - 1) as f32;
        // (blunt before, fine behind)
        let deep = 0.135 * (s * 3.4).min(1.0).powf(0.55) * (1.0 - super::smoothstep(0.42, 1.0, s) * 0.90);
        let broad = deep * 0.62;
        for k in 0..SIDES {
            let a = k as f32 / SIDES as f32 * std::f32::consts::TAU;
            positions.push([a.sin() * broad, a.cos() * deep, s * 0.88 - 0.5]);
            normals.push(Vec3::new(a.sin() / broad.max(0.01), a.cos() / deep.max(0.01), 0.0).normalize().to_array());
            colours.push(colour(a.cos()));
        }
    }
    for i in 0..RINGS - 1 {
        for k in 0..SIDES {
            let (a, b) = ((i * SIDES + k) as u32, (i * SIDES + (k + 1) % SIDES) as u32);
            let (c, d) = (a + SIDES as u32, b + SIDES as u32);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    let mut fin = |points: [[f32; 3]; 3], side: Vec3, up: f32| {
        for turned in [1.0, -1.0] {
            let base = positions.len() as u32;
            for p in points {
                positions.push(p);
                normals.push((side * turned).to_array());
                colours.push(colour(up));
            }
            indices.extend(if turned > 0.0 { [base, base + 1, base + 2] } else { [base, base + 2, base + 1] });
        }
    };
    fin([[0.0, 0.0, 0.34], [0.0, 0.19, 0.53], [0.0, 0.015, 0.42]], Vec3::X, 1.0);
    fin([[0.0, 0.0, 0.34], [0.0, -0.17, 0.52], [0.0, -0.015, 0.42]], Vec3::X, 1.0);
    fin([[0.0, 0.11, -0.12], [0.0, 0.21, 0.02], [0.0, 0.10, 0.06]], Vec3::X, 1.0);
    fin([[0.0, -0.10, 0.06], [0.0, -0.18, 0.17], [0.0, -0.07, 0.16]], Vec3::X, 1.0);
    let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; positions.len()]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_indices(bevy::mesh::Indices::U32(indices));
    mesh
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Fish {
        mesh: meshes.add(fish()),
        silver: materials.add(StandardMaterial { base_color: Color::WHITE, metallic: 0.55, perceptual_roughness: 0.28, reflectance: 0.7, double_sided: true, cull_mode: None, ..default() }),
        dark: materials.add(StandardMaterial { base_color: Color::srgb(0.7, 0.75, 0.8), perceptual_roughness: 0.22, reflectance: 0.6, double_sided: true, cull_mode: None, ..default() }),
    });
}

/// Gives a new boil its fish.
fn stock(mut commands: Commands, fish: Option<Res<Fish>>, boils: Query<(Entity, &Creature), Added<Creature>>) {
    let Some(fish) = fish else { return };
    for (boil, creature) in &boils {
        if creature.kind != Kind::Boil {
            continue;
        }
        for k in 0..SMALL + HUNTERS {
            let hunter = k >= SMALL;
            let own = (k as f32 * 0.618_034).fract();
            commands.spawn((
                ChildOf(boil),
                Leaper { hunter, place: k % PLACES, at: Vec3::ZERO, vel: Vec3::ZERO, out: -0.2 - 1.5 * own, size: if hunter { 0.75 + 0.35 * own } else { 0.15 + 0.08 * own } },
                Mesh3d(fish.mesh.clone()),
                MeshMaterial3d(if hunter { fish.dark.clone() } else { fish.silver.clone() }),
                Transform::from_scale(Vec3::splat(0.001)),
                Visibility::Hidden,
                bevy::light::NotShadowCaster,
            ));
        }
    }
}

fn boil(
    time: Res<Time>,
    origin: Res<MapOrigin>,
    (mut sea, swell, island): (ResMut<SeaLevel>, Res<Swell>, Option<Res<tahiti::Island>>),
    mut spray: Spray,
    cameras: Query<&Transform, (With<Camera3d>, Without<Leaper>, Without<Creature>)>,
    boils: Query<(&Creature, &Transform, &Children), Without<Leaper>>,
    mut leapers: Query<(&mut Leaper, &mut Transform, &mut Visibility), Without<Creature>>,
    mut places: Local<[Burst; PLACES]>,
    mut was: Local<Vec3>,
) {
    let dt = time.delta_secs().min(0.05);
    let Ok(eye) = cameras.single() else { return };
    let dem = island.as_ref().map(|i| &*i.dem);
    for (creature, root, children) in &boils {
        if creature.kind != Kind::Boil {
            continue;
        }
        // (the birds leave for land and it with them: the fish are not in it any more)
        let moving = creature.at.distance(*was) / dt.max(1e-3) > 3.0;
        *was = creature.at;
        let eye_map = origin.map(eye.translation);
        let off = eye_map.distance(creature.at);
        let seen = off < 700.0 && !moving;
        let hunted = places.map(|p| p.left > 0.0);
        for (k, p) in places.iter_mut().enumerate() {
            p.left -= dt;
            if p.left < -0.15 - 0.7 * ((k as f32) * 0.37).fract() || p.at.distance(creature.at.xz()) > creature.scale * 1.6 {
                // (most of them near the middle, where the birds are thickest)
                let (a, r, w) = (spray.random() * std::f32::consts::TAU, spray.random().powf(0.8) * creature.scale, spray.random() * std::f32::consts::TAU);
                *p = Burst {
                    at: creature.at.xz() + Vec2::from_angle(a) * r,
                    way: Vec2::from_angle(w),
                    speed: 2.5 + 3.5 * spray.random(),
                    size: 1.1 + 2.2 * spray.random(),
                    left: 1.2 + 1.9 * spray.random(),
                };
            }
            if p.left > 0.0 {
                p.at += p.way * p.speed * dt;
                if seen {
                    sea.ask(p.at);
                    // The water worked white under them
                    let h = sea.height(&swell, dem, p.at);
                    let at = origin.render(Vec3::new(p.at.x, h, p.at.y));
                    let (a, r) = (spray.random() * std::f32::consts::TAU, p.size * spray.random().sqrt());
                    let spot = at + Vec3::new(a.cos(), 0.0, a.sin()) * r;
                    spray.foam(spot, 0.45 + 0.5 * p.size * 0.5, 0.28);
                    if off < 350.0 {
                        spray.burst(spot, 0.35, 9, Vec3::new(p.way.x, 0.0, p.way.y) * p.speed * 0.4 + Vec3::Y * 1.7, 0.9, 0.017, 0.5);
                    }
                }
            }
        }
        for child in children.iter() {
            let Ok((mut f, mut t, mut visible)) = leapers.get_mut(child) else { continue };
            let p = places[f.place];
            f.out += dt;
            if f.out < 0.0 {
                continue;
            }
            let level = origin.render(creature.at.with_y(0.0)).y;
            if f.vel == Vec3::ZERO {
                // Out of the water, where the sea is open, on the way the rest go
                if !seen || p.left < 0.25 || !hunted[f.place] {
                    f.out = -0.05 - 0.3 * spray.random();
                    continue;
                }
                let (a, r) = (spray.random() * std::f32::consts::TAU, p.size * spray.random().sqrt());
                let from = p.at + Vec2::from_angle(a) * r;
                let h = sea.height(&swell, dem, from);
                let wide = Vec3::new(spray.random() - 0.5, 0.0, spray.random() - 0.5);
                let way = Vec3::new(p.way.x, 0.0, p.way.y);
                f.at = Vec3::new(from.x, h, from.y);
                f.vel = if f.hunter {
                    way * (5.0 + 2.5 * spray.random()) + wide * 3.0 + Vec3::Y * (2.3 + 1.6 * spray.random())
                } else {
                    way * (p.speed * 0.6 + 1.2 * spray.random()) + wide * 2.6 + Vec3::Y * (2.0 + 2.2 * spray.random().powi(2))
                };
                f.out = 0.0;
                let at = origin.render(f.at);
                if f.hunter {
                    spray.splash(at, 0.75 * f.size, f.vel.with_y(0.0) * 0.5);
                } else if off < 250.0 {
                    spray.burst(at, 0.05, 5, f.vel * 0.45 + Vec3::Y * 0.5, 0.5, 0.010, 0.35);
                }
                *visible = Visibility::Inherited;
            }
            let step = f.vel * dt;
            f.at += step;
            f.vel.y -= 9.8 * dt;
            let at = origin.render(f.at);
            t.translation = at - root.translation;
            t.scale = Vec3::splat(f.size);
            // (it goes in as it comes out, along its way; the small ones flick as they fly)
            let flick = if f.hunter { 0.0 } else { 0.35 * (f.out * 46.0 + f.size * 300.0).sin() };
            t.rotation = Transform::IDENTITY.looking_to(f.vel.normalize_or(Vec3::NEG_Z), Vec3::Y).rotation * Quat::from_rotation_y(flick);
            let surface = if f.out > 0.12 { sea.height(&swell, dem, f.at.xz()) + level } else { f32::MIN };
            if f.out > 1.6 || (f.vel.y < 0.0 && at.y < surface - 0.1 * f.size) {
                if f.hunter {
                    spray.splash(at.with_y(surface), 0.9 * f.size, f.vel.with_y(0.0) * 0.4);
                } else if off < 250.0 {
                    spray.burst(at.with_y(surface), 0.04, 4, Vec3::Y * 1.0, 0.45, 0.009, 0.3);
                    spray.foam(at.with_y(surface), 0.12, 0.8);
                }
                f.vel = Vec3::ZERO;
                f.place = (f.place + 1 + (spray.random() * 3.0) as usize) % PLACES;
                f.out = if f.hunter { -0.5 - 2.2 * spray.random() } else { -0.03 - 0.45 * spray.random() };
                *visible = Visibility::Hidden;
            }
        }
    }
}

pub struct BoilPlugin;

impl Plugin for BoilPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, (stock, boil).chain().after(super::journey_life::creatures).run_if(in_state(super::Screen::Playing)));
    }
}
