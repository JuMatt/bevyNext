//! Seabirds about their islands: white terns in pairs over the palms, brown noddies low along the
//! lagoon, boobies, and frigatebirds hanging high over them all. Most by far on the atoll's bird
//! islands, Tahuna Iti and Tahuna Rahi, as it is; a few at every motu and reef pass.
//!
//! A colony is one mesh with all its birds in it, and nothing is worked out for them but in the
//! vertex shader (`trade_wind_seabirds.wesl`): where each is along its round, which way it leans,
//! where its wings are. Five hundred cost what one does. They make way for the player's bird.

use super::{env_or, origin::MapOrigin, tahiti, MeshBuilder};
use bevy::{
    camera::{primitives::Aabb, visibility::NoFrustumCulling},
    light::NotShadowCaster,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

/// What moves them.
#[derive(Asset, TypePath, AsBindGroup, Clone, Default)]
pub struct Flight {
    /// The time now, the time at the last frame, how far the birds' rounds go from the middle
    /// (metres), how high the ground and its trees stand there.
    #[uniform(100)]
    clock: Vec4,
    /// Where the player's bird is from the colony's middle, and how near it may come.
    #[uniform(101)]
    visitor: Vec4,
}

impl MaterialExtension for Flight {
    fn vertex_shader() -> ShaderRef {
        "shaders/trade_wind_seabirds.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/trade_wind_seabirds_prepass.wesl".into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/trade_wind_seabirds_prepass.wesl".into()
    }
}

pub type SeabirdMaterial = ExtendedMaterial<StandardMaterial, Flight>;

/// A colony, where it is on the map.
#[derive(Component)]
struct Colony {
    at: Vec2,
    reach: f32,
    material: Handle<SeabirdMaterial>,
}

/// Latitude, longitude, how far they range (metres), and how many of each: terns, noddies, boobies,
/// frigatebirds.
const COLONIES: &[(f64, f64, f32, [u32; 4])] = &[
    // Tahuna Rahi and Tahuna Iti, the atoll's islands of birds
    (-17.0288, -149.5486, 230.0, [190, 170, 70, 24]),
    (-17.0410, -149.5454, 190.0, [220, 190, 80, 28]),
    // The other motus, along the lagoon
    (-16.9880, -149.5780, 300.0, [36, 30, 6, 3]),
    (-16.9870, -149.5510, 300.0, [40, 34, 6, 3]),
    (-17.0080, -149.5900, 240.0, [34, 24, 4, 2]),
    (-17.0290, -149.5640, 300.0, [40, 34, 10, 4]),
    // Over the passes and the reefs of the high islands, a few
    (-17.4830, -149.8530, 260.0, [18, 34, 8, 3]),
    (-17.5350, -149.5850, 260.0, [14, 34, 6, 2]),
    (-17.8665, -149.2560, 280.0, [18, 40, 10, 4]),
    (-17.6010, -149.6200, 260.0, [18, 30, 6, 2]),
    (-17.4950, -149.4940, 260.0, [18, 34, 6, 2]),
];

/// Colonies further from the camera than this are not drawn: a frigatebird is a pixel there.
const SEEN: f32 = 3200.0;

pub struct SeabirdsPlugin;

impl Plugin for SeabirdsPlugin {
    fn build(&self, app: &mut App) {
        // (`SEABIRDS=0`: none)
        if env_or("SEABIRDS", 1u8) == 0 {
            return;
        }
        app.add_plugins(MaterialPlugin::<SeabirdMaterial>::default()).add_systems(Update, (settle, fly).chain());
    }
}

fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// A kind of bird: its size and its colours (linear).
struct Build {
    /// From wing tip to wing tip, and from bill to tail, in metres.
    span: f32,
    length: f32,
    /// How thick its body is, for its length.
    stout: f32,
    /// The wing's breadth at its root, for its span, and how far its hand sweeps back.
    chord: f32,
    sweep: f32,
    /// How deep its tail is forked, 0 to 1.
    fork: f32,
    back: Vec3,
    belly: Vec3,
    head: Vec3,
    bill: Vec3,
    wing: Vec3,
    /// The outer wing and its hind edge.
    tip: Vec3,
}

/// The kinds, in the order [`COLONIES`] counts them, and the shader flies them.
fn build(kind: usize, own: f32) -> Build {
    let white = Vec3::splat(0.82);
    match kind {
        // The white tern: all white but a ring round its eye, which makes it look large and dark
        0 => Build { span: 0.74, length: 0.3, stout: 0.2, chord: 0.15, sweep: 0.3, fork: 0.35, back: white, belly: white, head: white, bill: Vec3::splat(0.02), wing: white, tip: white },
        // The brown noddy: sooty, with a pale cap
        1 => {
            let soot = Vec3::new(0.045, 0.036, 0.03);
            Build { span: 0.84, length: 0.4, stout: 0.18, chord: 0.15, sweep: 0.28, fork: 0.1, back: soot, belly: soot, head: Vec3::splat(0.42), bill: Vec3::splat(0.01), wing: soot * 1.1, tip: soot * 0.6 }
        }
        // Boobies: brown ones with a white belly, and red-footed ones, white with dark flight feathers
        2 if own < 0.5 => {
            let brown = Vec3::new(0.07, 0.042, 0.026);
            Build { span: 1.45, length: 0.74, stout: 0.17, chord: 0.13, sweep: 0.26, fork: -0.5, back: brown, belly: white, head: brown, bill: Vec3::new(0.42, 0.4, 0.2), wing: brown, tip: brown * 0.7 }
        }
        2 => Build { span: 1.4, length: 0.72, stout: 0.17, chord: 0.13, sweep: 0.26, fork: -0.5, back: white, belly: white, head: Vec3::new(0.8, 0.74, 0.55), bill: Vec3::new(0.2, 0.32, 0.45), wing: white, tip: Vec3::splat(0.02) },
        // Frigatebirds: black, all wing and tail; the hens with a white breast
        _ => {
            let black = Vec3::new(0.012, 0.012, 0.015);
            Build { span: 2.2, length: 0.95, stout: 0.11, chord: 0.105, sweep: 0.4, fork: 0.85, back: black, belly: if own < 0.5 { white * 0.9 } else { black }, head: black, bill: Vec3::splat(0.3), wing: black, tip: black }
        }
    }
}

/// One bird into the colony's mesh: in its own space, its bill towards -z, its wings spread along x.
/// The first texture coordinate carries its number and how far out along a wing a point is (0 on the
/// body, left below 0); the second its kind and where its shoulder is.
fn bird(mesh: &mut MeshBuilder, marks: &mut Vec<[f32; 2]>, colours: &mut Vec<[f32; 4]>, number: u32, kind: usize) {
    let own = hash(number * 31 + 7, 5);
    let b = build(kind, own);
    let shoulder = b.length * b.stout * 0.42;
    let mut point = |p: Vec3, n: Vec3, along: f32, colour: Vec3, mesh: &mut MeshBuilder| -> u32 {
        marks.push([kind as f32, shoulder]);
        colours.push([colour.x, colour.y, colour.z, 1.0]);
        mesh.vertex(p, n.normalize_or(Vec3::Y), [number as f32, along])
    };
    // The body: rings from the bill to the root of the tail (where along it, how thick, how high)
    const RINGS: [(f32, f32, f32); 9] = [(-0.5, 0.02, 0.06), (-0.40, 0.14, 0.06), (-0.36, 0.42, 0.09), (-0.28, 0.5, 0.10), (-0.2, 0.46, 0.05), (-0.06, 0.95, 0.0), (0.1, 0.9, 0.0), (0.26, 0.5, 0.02), (0.36, 0.16, 0.04)];
    const SIDES: usize = 7;
    let (thick, long) = (b.length * b.stout * 0.5, b.length);
    let mut before: Option<u32> = None;
    for (r, &(z, w, up)) in RINGS.iter().enumerate() {
        let first = mesh.positions.len() as u32;
        for s in 0..=SIDES {
            let a = s as f32 / SIDES as f32 * core::f32::consts::TAU;
            let n = Vec3::new(a.sin(), a.cos(), 0.0);
            let at = Vec3::new(n.x * thick * w, n.y * thick * w * 0.92 + up * long, z * long);
            let colour = if r <= 1 {
                b.bill
            } else if r <= 3 {
                b.head
            } else {
                b.belly.lerp(b.back, ((n.y + 0.35) / 0.5).clamp(0.0, 1.0))
            };
            point(at, n + Vec3::Z * if r < 5 { -0.35 } else { 0.25 }, 0.0, colour, mesh);
        }
        if let Some(last) = before {
            for s in 0..SIDES as u32 {
                mesh.indices.extend_from_slice(&[last + s, first + s, last + s + 1, last + s + 1, first + s, first + s + 1]);
            }
        }
        before = Some(first);
    }
    // The eye of a white tern: a dark spot each side
    if kind == 0 {
        for side in [-1.0f32, 1.0] {
            let c = Vec3::new(side * thick * 0.5, 0.105 * long, -0.335 * long);
            let r = 0.02 * long;
            let p = [Vec3::new(0.0, r, 0.0), Vec3::new(0.0, -r * 0.6, -r), Vec3::new(0.0, -r * 0.6, r)].map(|d| point(c + d, Vec3::X * side, 0.0, Vec3::splat(0.01), mesh));
            mesh.indices.extend_from_slice(&p);
        }
    }
    // The wings: from the shoulder to the wrist the arm, then the hand, swept back to its point
    for side in [-1.0f32, 1.0] {
        const STATIONS: usize = 8;
        let half = b.span * 0.5 - shoulder;
        let root = b.span * b.chord;
        let mut before: Option<[u32; 3]> = None;
        for k in 0..=STATIONS {
            let t = k as f32 / STATIONS as f32;
            let reach = shoulder + half * t;
            // (the arm goes forward to the wrist, the hand back from it)
            let wrist = 0.42;
            let lead = if t < wrist { -0.1 * b.span * (t / wrist) } else { -0.1 * b.span + b.sweep * b.span * 0.5 * ((t - wrist) / (1.0 - wrist)).powf(1.3) };
            let chord = root * if t < wrist { 1.0 - 0.06 * t / wrist } else { (0.94 * (1.0 - ((t - wrist) / (1.0 - wrist)).powf(1.7))).max(0.03) };
            let z = -0.12 * long + lead;
            let outer = ((t - 0.45) / 0.35).clamp(0.0, 1.0);
            let front = b.wing.lerp(b.tip, outer * 0.6);
            let hind = b.wing.lerp(b.tip, (0.35 + outer).min(1.0));
            let row = [(0.0f32, front), (0.45, front.lerp(hind, 0.3)), (1.0, hind)].map(|(c, colour)| {
                let camber = root * 0.09 * (1.0 - (2.0 * c - 0.7).powi(2)).max(0.0) * (1.0 - t * 0.6);
                point(Vec3::new(side * reach, 0.035 * long + camber, z + chord * c), Vec3::new(0.0, 1.0, (c - 0.4) * 0.4), side * t.max(0.001), colour, mesh)
            });
            if let Some(last) = before {
                for c in 0..2 {
                    if side > 0.0 {
                        mesh.indices.extend_from_slice(&[last[c], last[c + 1], row[c], row[c], last[c + 1], row[c + 1]]);
                    } else {
                        mesh.indices.extend_from_slice(&[last[c], row[c], last[c + 1], last[c + 1], row[c], row[c + 1]]);
                    }
                }
            }
            before = Some(row);
        }
    }
    // The tail: two blades, parted by its fork (below 0 it comes to a point instead)
    for side in [-1.0f32, 1.0] {
        let reach = long * if kind == 3 { 0.42 } else { 0.2 };
        let wide = long * 0.1;
        let (inner, outer) = if b.fork >= 0.0 { (1.0 - b.fork, 1.0) } else { (1.0, 1.0 + b.fork) };
        let p = [
            Vec3::new(0.0, 0.035 * long, 0.3 * long),
            Vec3::new(side * wide * 0.35, 0.035 * long, 0.3 * long),
            Vec3::new(side * wide * 1.2, 0.035 * long, 0.3 * long + reach * outer),
            Vec3::new(side * wide * 0.2, 0.035 * long, 0.3 * long + reach * inner * 0.9),
        ]
        .map(|p| point(p, Vec3::Y, 0.0, b.back.lerp(b.tip, 0.5), mesh));
        if side > 0.0 {
            mesh.indices.extend_from_slice(&[p[0], p[2], p[1], p[0], p[3], p[2]]);
        } else {
            mesh.indices.extend_from_slice(&[p[0], p[1], p[2], p[0], p[2], p[3]]);
        }
    }
}

/// Puts the colonies on the map, once there is one.
fn settle(
    mut commands: Commands,
    mut done: Local<bool>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SeabirdMaterial>>,
) {
    let Some(island) = island.filter(|_| !*done) else { return };
    *done = true;
    let dem = &island.dem;
    for (number, &(lat, lon, reach, counts)) in COLONIES.iter().enumerate() {
        let at = dem.world_at(lat, lon);
        let mut builder = MeshBuilder::default();
        let (mut marks, mut colours) = (Vec::new(), Vec::new());
        let mut own = number as u32 * 1000;
        for (kind, &count) in counts.iter().enumerate() {
            for _ in 0..count {
                bird(&mut builder, &mut marks, &mut colours, own, kind);
                own += 1;
            }
        }
        let mesh = builder.into_mesh().with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, marks).with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        // (they fly clear of what stands there)
        let top = dem.ground(at.x, at.y).max(0.0) + dem.canopy_height(at.x, at.y).min(16.0);
        let material = materials.add(SeabirdMaterial {
            base: StandardMaterial { perceptual_roughness: 0.85, reflectance: 0.2, double_sided: true, cull_mode: None, diffuse_transmission: 0.25, ..default() },
            extension: Flight { clock: Vec4::new(0.0, 0.0, reach, top), visitor: Vec4::new(0.0, -1000.0, 0.0, 45.0) },
        });
        commands.spawn((
            Colony { at, reach, material: material.clone() },
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            Transform::from_xyz(at.x, 0.0, at.y),
            // (the mesh holds them all in one place: where they are only the shader knows)
            Aabb { center: Vec3::new(0.0, 120.0, 0.0).into(), half_extents: Vec3::new(reach * 1.6, 160.0, reach * 1.6).into() },
            NoFrustumCulling,
            NotShadowCaster,
            Visibility::Hidden,
            ChildOf(origin.root),
        ));
    }
}

/// Tells them the time and where the player's bird is.
fn fly(
    time: Res<Time>,
    origin: Res<MapOrigin>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    visitor: Query<&Transform, With<super::game::Bird>>,
    mut colonies: Query<(&Colony, &mut Visibility)>,
    mut materials: ResMut<Assets<SeabirdMaterial>>,
) {
    let Some(camera) = cameras.iter().next() else { return };
    let eye = origin.map(camera.translation());
    let bird = visitor.iter().next().map(|t| origin.map(t.translation));
    let now = time.elapsed_secs_wrapped();
    for (colony, mut shown) in &mut colonies {
        let near = eye.xz().distance(colony.at) < SEEN + colony.reach;
        shown.set_if_neq(if near { Visibility::Inherited } else { Visibility::Hidden });
        if !near {
            continue;
        }
        let Some(mut material) = materials.get_mut(&colony.material) else { continue };
        let flight = &mut material.extension;
        // (the last frame's time is what they moved by on the screen; none where the clock started over)
        flight.clock.y = if flight.clock.x > 0.0 && flight.clock.x <= now { flight.clock.x } else { now };
        flight.clock.x = now;
        if let Some(p) = bird {
            flight.visitor = Vec3::new(p.x - colony.at.x, p.y, p.z - colony.at.y).extend(45.0);
        }
    }
}
