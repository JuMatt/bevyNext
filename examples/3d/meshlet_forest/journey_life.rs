//! Everything alive or afloat in the journey (`docs/trade_wind/journey.md`): the canoe and its
//! crew, the flock, the bird pile and its frigatebird, flying fish, dolphins, the whales, rays,
//! drift, and the props of the epilogue's valley.
//!
//! The story (`journey.rs`) asks for things through [`Life`] (its `spawn` list and its
//! switches) and reads what happened from `Life::events`. Nothing here knows the chapters.
//! All positions are map coordinates; each system writes the render transform from them.

use super::journey_air::Thermal;
use super::afloat::{SeaLevel, Spray};
use super::{Bird, Controls, GameSettings, Perch, PerchSpot, PerchSpots, Sounds};
use crate::origin::MapOrigin;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// The asset folder of the journey's models (built by script in Blender).
use crate::sounds::ShotKind;

const MODELS: &str = "trade_wind/journey";

/// Ids of the perches this file keeps current in [`PerchSpots`].
pub const PERCH_MAST: u32 = 1;
pub const PERCH_SPAR_L: u32 = 2;
pub const PERCH_SPAR_R: u32 = 3;
pub const PERCH_PROW: u32 = 4;
pub const PERCH_LOG: u32 = 20;

/// The tag of a splash that is a whale's breath.
const BREATH: u32 = 901;

/// The bird's body above a perch's surface when it rests there.
pub const PERCH_REST: f32 = 0.08;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// One of the player's flock.
    Flock,
    /// A white tern circling its patch of sea or shore: it joins when called from near by.
    Wild,
    /// A flock bird the squall takes: off downwind, calling.
    Leaving,
    /// A white bird rising through the cloud to the summit: it joins when called.
    Rising,
    /// A bird of the pile: 0 a tern, 1 a booby (it dives), 2 a noddy.
    Pile(u8),
    Frigate,
    /// Dark seabirds passing low and fast, all one way.
    Passing,
    FlyingFish,
    /// 0: about its home; 1: at the canoe's bows.
    Dolphin(u8),
    Whale,
    Calf,
    Ray,
    Coconut,
    Log,
    /// A boil of bait fish at the surface: silver flashes, dark backs.
    Boil,
    ForestBird,
    Splash,
    /// A model that only stands there (the epilogue's valley).
    Prop,
    /// A camp fire on the sand.
    Fire,
}

/// Something the story asks to be put in the world.
#[derive(Clone)]
pub struct Spawn {
    pub kind: Kind,
    pub at: Vec3,
    pub n: usize,
    /// How far apart the `n` are scattered, metres.
    pub spread: f32,
    /// For [`Kind::Prop`]: the model's name; others have their own.
    pub scene: &'static str,
    /// Props are removed by tag ([`Life::drop_tags`]).
    pub tag: u32,
    pub yaw: f32,
    pub scale: f32,
    pub vel: Vec3,
}

impl Spawn {
    pub fn new(kind: Kind, at: Vec3) -> Self {
        Self { kind, at, n: 1, spread: 0.0, scene: "", tag: 0, yaw: 0.0, scale: 1.0, vel: Vec3::ZERO }
    }
    pub fn many(mut self, n: usize, spread: f32) -> Self {
        self.n = n;
        self.spread = spread;
        self
    }
    pub fn going(mut self, vel: Vec3) -> Self {
        self.vel = vel;
        self
    }
    pub fn prop(scene: &'static str, at: Vec3, yaw: f32, scale: f32, tag: u32) -> Self {
        Self { scene, yaw, scale, tag, ..Self::new(Kind::Prop, at) }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LifeEvent {
    /// A wild bird answered the call and joined.
    Joined,
    /// A fish taken from the surface.
    Caught,
    /// The frigatebird took the fish.
    Stolen,
    /// The frigatebird gave up.
    Shaken,
    Breached,
    /// The canoe's crew looked up at a call.
    Hailed,
    /// Birds that answered but stay where they are.
    Answered,
    /// The bird called.
    Called,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum CanoeMode {
    /// Along its course, keeping up with the bird's own progress along it.
    #[default]
    Course,
    /// Steering for the bird.
    Follow,
    /// To a point, then waiting there.
    To(Vec2),
    Hold,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Sails {
    #[default]
    Full,
    /// One small triangle, in the squall.
    Storm,
    /// Furled: at anchor, or on the beach.
    Down,
}

/// The canoe: where it is and what it is doing. The story sets `course`, `mode`, `sails`,
/// `shown`; [`canoe`] sails it.
pub struct Canoe {
    pub at: Vec2,
    pub heading: Vec2,
    pub speed: f32,
    pub course: Vec<Vec2>,
    /// Metres sailed along the course.
    pub along: f32,
    pub mode: CanoeMode,
    pub sails: Sails,
    pub shown: bool,
    /// Seconds the crew still has its eyes on the bird after a call.
    pub attention: f32,
    /// Seconds a call has tightened its line still last (design section 12: "they steer for
    /// you, and a call tightens their line"): it keeps closer behind the bird and turns sharper.
    pub tight: f32,
    /// Its fastest, metres per second (far more than a real canoe's: it must never keep the
    /// player waiting).
    pub top_speed: f32,
    /// Hauled up a beach: no bobbing, level on the sand at this height.
    pub beached: Option<f32>,
    entity: Option<Entity>,
}

impl Default for Canoe {
    fn default() -> Self {
        Self {
            at: Vec2::ZERO,
            heading: Vec2::X,
            speed: 0.0,
            course: Vec::new(),
            along: 0.0,
            mode: CanoeMode::Hold,
            sails: Sails::Full,
            shown: false,
            attention: 0.0,
            tight: 0.0,
            top_speed: 22.0,
            beached: None,
            entity: None,
        }
    }
}

impl Canoe {
    /// The canoe put at `at`, heading along `heading`, at rest.
    pub fn place(&mut self, at: Vec2, heading: Vec2) {
        self.at = at;
        self.heading = heading.normalize_or(Vec2::X);
        self.speed = 0.0;
        self.along = 0.0;
        self.beached = None;
        self.shown = true;
    }
    /// A course to sail from where it is, through `points`.
    pub fn sail(&mut self, points: &[Vec2]) {
        self.course = std::iter::once(self.at).chain(points.iter().copied()).collect();
        self.along = 0.0;
        self.mode = CanoeMode::Course;
    }
    pub fn position(&self) -> Vec3 {
        Vec3::new(self.at.x, 0.0, self.at.y)
    }
    /// Length of the course, and the point `along` metres down it.
    fn course_point(&self, along: f32) -> (Vec2, Vec2) {
        let mut left = along.max(0.0);
        for w in self.course.windows(2) {
            let len = w[0].distance(w[1]);
            if left <= len || len == 0.0 {
                let dir = (w[1] - w[0]).normalize_or(self.heading);
                return (w[0] + dir * left.min(len), dir);
            }
            left -= len;
        }
        (self.course.last().copied().unwrap_or(self.at), self.heading)
    }
    pub fn course_length(&self) -> f32 {
        self.course.windows(2).map(|w| w[0].distance(w[1])).sum()
    }
    /// Metres along the course of the point on it nearest to `p`.
    fn progress_of(&self, p: Vec2) -> f32 {
        let (mut best, mut best_d, mut run) = (0.0, f32::MAX, 0.0);
        for w in self.course.windows(2) {
            let ab = w[1] - w[0];
            let len = ab.length();
            let t = if len > 0.0 { ((p - w[0]).dot(ab) / (len * len)).clamp(0.0, 1.0) } else { 0.0 };
            let d = p.distance(w[0] + ab * t);
            if d < best_d {
                best_d = d;
                best = run + len * t;
            }
            run += len;
        }
        best
    }
    pub fn arrived(&self) -> bool {
        match self.mode {
            CanoeMode::Course => self.along >= self.course_length() - 5.0,
            CanoeMode::To(p) => self.at.distance(p) < 12.0,
            _ => false,
        }
    }
}

/// What the story and the world's creatures tell each other.
#[derive(Resource, Default)]
pub struct Life {
    pub canoe: Canoe,
    /// How many birds the flock should have: the story sets it down in the squall, and the
    /// extra ones leave.
    pub flock_wanted: usize,
    pub flock: usize,
    pub spawn: Vec<Spawn>,
    /// Remove every creature and prop (a chapter is over).
    pub clear: bool,
    pub drop_tags: Vec<u32>,
    pub events: Vec<LifeEvent>,
    /// A fish in the bill: what the frigatebird is after.
    pub carrying: bool,
    /// Where the pile wheels: its birds and its boil follow this.
    pub pile_at: Vec3,
    /// Boils of fish (centre, radius) and schools of flying fish in the air, kept current.
    pub boils: Vec<(Vec3, f32)>,
    pub schools: Vec<Vec3>,
    pub coconut: Option<Vec3>,
    pub coconut_hauled: bool,
    pub whale: Option<Vec3>,
    /// Set by the story: the whale breaches.
    pub breach: bool,
    /// The frigatebird is let loose on a bird carrying a fish.
    pub frigate_hunts: bool,
    /// Lift the flock marks by circling in it.
    pub marked: Option<Thermal>,
    /// How many courses of the stone platform stand (-1: none of it).
    pub marae_stage: i32,
    /// Flock birds settle by the player's perch instead of circling it: on these places (the top of
    /// what is under their feet, and the way they face), or beside her when there are none.
    pub roost: bool,
    pub seats: Vec<(Vec3, Vec3)>,
    /// How many times faster than life the canoe sails (the story's test speed, less one).
    pub hurry: f32,
    /// What made a sound this frame (what, how big, where): played by the journey's `world_sound`.
    pub heard: Vec<(ShotKind, f32, Vec3)>,
}

impl Life {
    pub fn hear(&mut self, kind: ShotKind, size: f32, at: Vec3) {
        self.heard.push((kind, size, at));
    }
}

#[derive(Component)]
pub struct Creature {
    pub kind: Kind,
    pub at: Vec3,
    pub vel: Vec3,
    pub home: Vec3,
    pub phase: f32,
    pub age: f32,
    pub state: u8,
    pub timer: f32,
    pub index: usize,
    pub tag: u32,
    pub scale: f32,
    pub yaw: f32,
    /// How hard it is working, 0 (gliding) to 1 (beating to climb or catch up): what its
    /// wings show.
    pub effort: f32,
}

/// A bird drawn with the player's own model (the flock is her kind): its bones, found once
/// its scene is in, and where its wings are in their beat. Moved by [`rigs`].
#[derive(Component, Default)]
pub struct Rig {
    found: bool,
    /// Shoulder and hand of each wing, the tail's base, the streamer's base and middle: each
    /// with its rest rotation and its parent's rotation in the model.
    bones: [Option<(Entity, Quat, Quat)>; 7],
    pub model: Option<Entity>,
    /// The model it has when it sits ([`super::perched`]).
    pub stood: Option<Entity>,
    phase: f32,
    flapping: f32,
    fold: f32,
    bank: f32,
    wave: f32,
    last: Vec3,
}

impl Rig {
    /// Its wings are shut.
    pub fn shut(&self) -> bool {
        self.fold > 0.965
    }
}

/// The parts of a sea animal's model that move (`<name>_fluke` or `_tail`, `_fin_l`, `_fin_r`),
/// with their rest rotations. Moved by [`limbs`].
#[derive(Component, Default)]
pub struct Limbs {
    found: bool,
    tail: Option<(Entity, Quat)>,
    fins: [Option<(Entity, Quat)>; 2],
}

/// The wings of a bird model (`<name>_wing_l`, `<name>_wing_r`), beaten by [`wings`].
#[derive(Component, Default)]
pub struct Wings {
    found: bool,
    left: Option<Entity>,
    right: Option<Entity>,
    /// Beats a second, how far (radians), and how much of the time it glides, wings out.
    pub rate: f32,
    pub reach: f32,
    pub glide: f32,
    phase: f32,
    /// Folded back (a dive).
    pub tuck: f32,
}

/// A flash of silver or a dark back in a boil: a child that swells and goes.
#[derive(Component)]
pub struct Glint {
    phase: f32,
    rate: f32,
    size: Vec3,
}

/// The canoe's sails as cloth (design sections 5 and 14: "two cloth sails"): the model's sail
/// with its cloth moved in the vertex shader (`trade_wind_sail.wesl`) by the wind and the gusts,
/// filling and slackening, waves running back through it, flogging when it is slack. Quantity
/// of motion over correctness, as the design takes from the Ghost of Tsushima talk; a mesh
/// rewritten on the CPU each frame never reached the GPU in this fork (see the rain).
#[derive(Asset, TypePath, bevy::render::render_resource::AsBindGroup, Clone)]
pub struct SailCloth {
    /// The sail's shape: width, height, where its foot is (local y), 0 a claw or 1 a triangle.
    #[uniform(100)]
    shape: Vec4,
    /// How full it is, the gust, the time, the wind's strength.
    #[uniform(101)]
    wind: Vec4,
}

impl bevy::pbr::MaterialExtension for SailCloth {
    fn vertex_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_sail.wesl".into()
    }
    fn prepass_vertex_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_sail_prepass.wesl".into()
    }
    fn prepass_fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_sail_prepass.wesl".into()
    }
}

pub type SailMaterial = bevy::pbr::ExtendedMaterial<StandardMaterial, SailCloth>;

/// The sails' shapes as `docs/trade_wind/journey_assets/canoe.py` builds them: the fore and
/// aft crab claws (half their span, height; the foot at the tack, the objects' origin) and the
/// storm's triangle (its foot a metre under the object's origin).
const SAIL_SHAPES: [Vec4; 3] = [Vec4::new(2.2, 9.0, 0.0, 0.0), Vec4::new(2.0, 8.1, 0.0, 0.0), Vec4::new(1.0, 1.92, -1.0, 1.0)];

/// Puts the sails' cloth on [`SailMaterial`] once the canoe's model is in, and gives it the
/// wind each frame.
pub fn sail_cloth(
    mut commands: Commands,
    time: Res<Time>,
    life: Res<Life>,
    seas: Res<super::journey_air::Swell>,
    hulls: Query<&CanoeParts>,
    children: Query<&Children>,
    cloths_found: Query<(&bevy::gltf::GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
    standard: Res<Assets<StandardMaterial>>,
    mut cloths: ResMut<Assets<SailMaterial>>,
    mut made: Local<[Option<Handle<SailMaterial>>; 3]>,
) {
    let Some(Ok(parts)) = life.canoe.entity.map(|e| hulls.get(e)) else {
        return;
    };
    let now = time.elapsed_secs();
    let c = &life.canoe;
    // (the swell is the wind's measure here: higher in a fresh wind and the storm)
    let strength = (seas.amplitude / 1.1).clamp(0.3, 1.6);
    for (k, sail) in parts.sails.iter().enumerate() {
        let Some(sail) = *sail else { continue };
        if made[k].is_none() {
            for part in children.iter_descendants(sail) {
                let Ok((name, material)) = cloths_found.get(part) else { continue };
                if name.0 != "canoe_sail" {
                    continue;
                }
                let base = standard.get(&material.0).cloned().unwrap_or_default();
                let handle = made[k].get_or_insert_with(|| cloths.add(SailMaterial { base, extension: SailCloth { shape: SAIL_SHAPES[k], wind: Vec4::ZERO } })).clone();
                commands.entity(part).remove::<MeshMaterial3d<StandardMaterial>>().insert(MeshMaterial3d(handle));
            }
        }
        let Some(handle) = &made[k] else { continue };
        let Some(mut m) = cloths.get_mut(handle) else { continue };
        let gust = (now * 0.43 + k as f32 * 1.9).sin() * 0.6 + (now * 1.13 + k as f32 * 0.7).sin() * 0.4;
        // (drawing when it sails; slack when beached or held; the storm's scrap strains and
        // shakes)
        let full = if c.beached.is_some() { 0.0 } else if k == 2 { 0.75 } else if c.speed > 1.0 { 1.0 } else { 0.55 };
        m.extension.wind = Vec4::new(full, gust, now, if k == 2 { strength * 1.4 } else { strength });
    }
}

/// Parts of the canoe's model, found by name once its scene is in.
#[derive(Component, Default)]
pub struct CanoeParts {
    found: bool,
    perches: [Option<Entity>; 4],
    /// Where each perch is on the hull (found once, from the model), and where the hull was
    /// drawn last frame (what the model's parts are still placed by when they are read).
    perch_at: [Option<Vec3>; 4],
    perch_try: [(Vec3, u32); 4],
    drawn: Option<Transform>,
    sails: [Option<Entity>; 3],
    heads: Vec<(Entity, Quat)>,
    arm: Option<(Entity, Quat)>,
    steer: Option<(Entity, Quat)>,
    /// Each of the crew, whole: they keep their balance as the hull rolls.
    people: Vec<(Entity, Quat, u32)>,
    /// Metres towards the next patch of foam in the wake, and drops towards the next off the bows.
    wake: f32,
    bows: f32,
    /// How the hull lies now: its height, how far its bows and its right side are up (slopes).
    ride: Vec3,
}

/// A camp fire's flames and sparks (`trade_wind_fire.wesl`): quads turned to the eye, the
/// flame drawn in each from noise, added to what is behind.
#[derive(Asset, TypePath, bevy::render::render_resource::AsBindGroup, Clone)]
pub struct FireMaterial {
    /// Its own phase, height, width (metres), 0 a flame or 1 sparks.
    #[uniform(0)]
    flame: Vec4,
}

impl Material for FireMaterial {
    fn vertex_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_fire.wesl".into()
    }
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_fire.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// A quad for a flame (its corner in x, y), and a cluster of quads for sparks (each with its
/// own number in z).
fn fire_meshes() -> (Mesh, Mesh) {
    let quad = |positions: &mut Vec<[f32; 3]>, indices: &mut Vec<u32>, z: f32| {
        let k = positions.len() as u32;
        positions.extend([[-0.5, -0.5, z], [0.5, -0.5, z], [0.5, 0.5, z], [-0.5, 0.5, z]]);
        indices.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
    };
    let make = |count: usize| {
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for n in 0..count {
            quad(&mut positions, &mut indices, (n as f32 + 0.5) / count as f32);
        }
        let len = positions.len();
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; len]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; len]);
        mesh.insert_indices(bevy::mesh::Indices::U32(indices));
        mesh
    };
    (make(1), make(18))
}

#[derive(Resource)]
pub struct LifeAssets {
    quad: Handle<Mesh>,
    silver: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    ray: Handle<Mesh>,
    ray_skin: Handle<StandardMaterial>,
    /// A camp fire: a flame's quad, the sparks' quads, the wood.
    flame: Handle<Mesh>,
    sparks: Handle<Mesh>,
    log: Handle<Mesh>,
    charred: Handle<StandardMaterial>,
}

pub fn setup_life(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let (flame, sparks) = fire_meshes();
    // A ray seen from above: a dark kite with a whip of a tail
    let mut ray = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
    let p: Vec<[f32; 3]> = vec![
        [0.0, 0.0, -0.75],
        [-0.85, 0.0, 0.05],
        [0.0, 0.0, 0.55],
        [0.85, 0.0, 0.05],
        [-0.035, 0.0, 0.5],
        [0.035, 0.0, 0.5],
        [0.0, 0.0, 1.9],
    ];
    ray.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; p.len()]);
    ray.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; p.len()]);
    ray.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
    ray.insert_indices(bevy::mesh::Indices::U32(vec![0, 1, 2, 0, 2, 3, 4, 6, 5]));
    commands.insert_resource(LifeAssets {
        flame: meshes.add(flame),
        sparks: meshes.add(sparks),
        log: meshes.add(Cylinder::new(0.06, 0.9).mesh()),
        // (charred, the fire's own light on it, embers glowing faintly in its cracks)
        charred: materials.add(StandardMaterial { base_color: Color::srgb(0.025, 0.02, 0.016), perceptual_roughness: 0.95, reflectance: 0.2, emissive: LinearRgba::rgb(0.08, 0.015, 0.0), ..default() }),
        quad: meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5)).mesh()),
        silver: materials.add(StandardMaterial {
            base_color: Color::srgba(0.9, 0.95, 1.0, 0.85),
            perceptual_roughness: 0.15,
            metallic: 0.6,
            emissive: LinearRgba::rgb(0.35, 0.4, 0.45),
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
        dark: materials.add(StandardMaterial {
            base_color: Color::srgb(0.02, 0.03, 0.045),
            perceptual_roughness: 0.25,
            ..default()
        }),
        ray: meshes.add(ray),
        // (the sea is drawn opaque: what swims under it is drawn on it, dim and soft, as it
        // is seen through a metre of water)
        ray_skin: materials.add(StandardMaterial {
            base_color: Color::srgba(0.02, 0.035, 0.045, 0.62),
            perceptual_roughness: 0.5,
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
    });
}

fn hash(n: u32) -> f32 {
    let mut v = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    v ^= v >> 15;
    v = v.wrapping_mul(0x2C1B_3C6D);
    v ^= v >> 12;
    (v & 0xFF_FFFF) as f32 / 0x100_0000 as f32
}

fn model(server: &AssetServer, name: &str) -> WorldAssetRoot {
    WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(format!("{MODELS}/{name}.glb"))))
}

/// A rotation that faces `dir` (level or not), pitched as it is.
fn facing(dir: Vec3) -> Quat {
    Transform::IDENTITY.looking_to(dir.normalize_or(Vec3::NEG_Z), Vec3::Y).rotation
}

fn set_spot(spots: &mut PerchSpots, spot: PerchSpot) {
    match spots.0.iter_mut().find(|s| s.id == spot.id) {
        Some(s) => *s = spot,
        None => spots.0.push(spot),
    }
}

pub fn drop_spot(spots: &mut PerchSpots, id: u32) {
    spots.0.retain(|s| s.id != id);
}

/// Sails the canoe, moves its model, turns its crew's heads, and keeps its four perches
/// current. Before the flight model, which may be riding one of them.
pub fn canoe(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    mut life: ResMut<Life>,
    origin: Res<MapOrigin>,
    mut spots: ResMut<PerchSpots>,
    seas: Res<super::journey_air::Swell>,
    island: Option<Res<crate::tahiti::Island>>,
    birds: Query<&Transform, (With<Bird>, Without<CanoeParts>)>,
    mut hulls: Query<(&mut Transform, &mut Visibility, &mut CanoeParts), Without<Bird>>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut parts: Query<(&mut Transform, &GlobalTransform), (Without<Bird>, Without<CanoeParts>)>,
    mut shown: Query<&mut Visibility, (Without<CanoeParts>, Without<Bird>)>,
    (level, mut spray): (Res<SeaLevel>, Spray),
) {
    let real = time.delta_secs().min(0.05);
    let dt = real * (1.0 + life.hurry);
    let now = time.elapsed_secs();
    let bird = birds.single().map_or(Vec3::ZERO, |t| origin.map(t.translation));
    let c = &mut life.canoe;
    if !c.shown {
        if let Some(e) = c.entity
            && let Ok((_, mut v, _)) = hulls.get_mut(e)
        {
            *v = Visibility::Hidden;
        }
        for id in [PERCH_MAST, PERCH_SPAR_L, PERCH_SPAR_R, PERCH_PROW] {
            drop_spot(&mut spots, id);
        }
        return;
    }
    let entity = *c.entity.get_or_insert_with(|| {
        commands.spawn((model(&server, "canoe"), Transform::IDENTITY, Visibility::Inherited, CanoeParts::default())).id()
    });
    // Sailing
    c.attention = (c.attention - dt).max(0.0);
    let (target, wanted_speed) = match c.mode {
        CanoeMode::Course if c.course.len() >= 2 => {
            // As far along its course as the bird is, less a little: it follows, it does
            // not lead, and it is never more than a minute's flight behind
            let lead = c.progress_of(bird.xz());
            let gap = lead - c.along;
            let left = c.course_length() - c.along;
            let mut speed = ((gap - 120.0) * 0.06).max(if gap > 40.0 { 2.5 } else { 0.0 });
            // (the bird at the course's end: the canoe comes all the way up to it. It stopped
            // its following distance short, and never arrived)
            if lead > c.course_length() - 90.0 {
                speed = speed.max((left * 0.25).clamp(1.2, 8.0));
            }
            let speed = speed.min(c.top_speed);
            let (ahead, _) = c.course_point(c.along + 30.0);
            (ahead, speed.min(c.course_length() - c.along))
        }
        CanoeMode::Follow => {
            let d = c.at.distance(bird.xz());
            let keep = if c.tight > 0.0 { 55.0 } else { 90.0 };
            // (well behind, it is faster still: a bird at a fast glide outruns 22 m/s, and the
            // canoe must never keep the player waiting)
            let catch_up = 1.0 + 0.45 * ((d - 250.0) / 400.0).clamp(0.0, 1.0);
            (bird.xz(), ((d - keep) * 0.08).clamp(0.0, c.top_speed * catch_up))
        }
        CanoeMode::To(p) => (p, ((c.at.distance(p) - 6.0) * 0.12).clamp(0.0, c.top_speed)),
        _ => (c.at + c.heading * 30.0, 0.0),
    };
    c.speed += (wanted_speed - c.speed) * (1.0 - (-0.9 * dt).exp());
    if c.beached.is_none() {
        let to = (target - c.at).normalize_or(c.heading);
        // (it turns as a long hull does: slowly, and only under way)
        let sharp = if c.tight > 0.0 { 1.4 } else { 0.5 };
        let turn = (1.0 - (-sharp * dt).exp()) * (c.speed / 4.0).clamp(0.05, 1.0);
        c.tight = (c.tight - dt).max(0.0);
        c.heading = c.heading.lerp(to, turn).normalize_or(c.heading);
        let step = c.heading * c.speed * dt;
        c.at += step;
        if c.mode == CanoeMode::Course {
            c.along = c.progress_of(c.at).max(c.along);
        }
    }
    // The model: riding the swell, heeled a little by its sails
    let Ok((mut hull, mut visible, mut found)) = hulls.get_mut(entity) else {
        return;
    };
    *visible = Visibility::Inherited;
    let swell = if c.beached.is_some() { 0.0 } else { 1.0 };
    // (the water under it lifts it and tips it: the waves longer than itself; and it has weight,
    // it comes to each a little late)
    let dem = island.as_ref().map(|i| &*i.dem);
    let bed = if c.beached.is_some() { Vec3::ZERO } else { level.bed(&seas, dem, c.at, c.heading, 7.5, 2.0) };
    if found.ride.distance(bed) > 4.0 {
        found.ride = bed;
    }
    let was = found.ride;
    found.ride += (bed - was) * (1.0 - (-5.0 * real).exp());
    let pitch = found.ride.y.atan() * 0.85 + 0.008 * (now * 0.9 + 1.3).sin() * swell;
    let roll = (0.012 * (now * 0.7).sin() + 0.04 * (c.speed / 10.0).min(1.0)) * swell + found.ride.z.atan() * 0.8;
    // (how fast the bows are going down: what throws the spray)
    let plunge = if real > 0.0 { ((was.y - found.ride.y) / real * 2.2).clamp(0.0, 1.0) } else { 0.0 };
    let at = Vec3::new(c.at.x, c.beached.unwrap_or(0.22) + found.ride.x, c.at.y);
    hull.translation = origin.render(at);
    hull.rotation = facing(Vec3::new(c.heading.x, 0.0, c.heading.y)) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll);
    // Its parts, once the scene is in
    if !found.found {
        let mut any = false;
        for e in children.iter_descendants(entity) {
            let Ok(name) = names.get(e) else { continue };
            any = true;
            let rest = parts.get(e).map_or(Quat::IDENTITY, |p| p.0.rotation);
            match name.as_str() {
                "perch_mast" => found.perches[0] = Some(e),
                "perch_spar_l" => found.perches[1] = Some(e),
                "perch_spar_r" => found.perches[2] = Some(e),
                "perch_prow" => found.perches[3] = Some(e),
                "sail_fore" => found.sails[0] = Some(e),
                "sail_aft" => found.sails[1] = Some(e),
                "sail_storm" => found.sails[2] = Some(e),
                "crew_0_arm" => found.arm = Some((e, rest)),
                "steer" => found.steer = Some((e, rest)),
                n if n.starts_with("crew_") && n.ends_with("_head") => found.heads.push((e, rest)),
                n if n.strip_prefix("crew_").is_some_and(|k| k.parse::<u32>().is_ok()) => found.people.push((e, rest, n[5..].parse().unwrap_or(0))),
                _ => {}
            }
        }
        found.found = any && found.perches[0].is_some();
    }
    // Sails: full, the storm's scrap, or down
    let sails = [c.sails == Sails::Full, c.sails == Sails::Full, c.sails == Sails::Storm];
    for (k, (e, on)) in found.sails.iter().zip(sails).enumerate() {
        let Some(e) = e else { continue };
        if let Ok(mut v) = shown.get_mut(*e) {
            *v = if on { Visibility::Inherited } else { Visibility::Hidden };
        }
        // They breathe: the belly fills and slackens with the gusts (the model's sails are
        // set square to the hull, their belly along it), and each swings a little on its mast
        // (the cloth itself fills and flogs in its shader, `sail_cloth`)
        if let Ok((mut t, _)) = parts.get_mut(*e) {
            let fill = if c.beached.is_some() { 0.0 } else { 1.0 };
            t.rotation = Quat::from_rotation_y(0.035 * (now * 0.31 + k as f32 * 2.3).sin() * fill);
        }
    }
    // Heads turn to the bird when it is close or has called; the navigator's arm goes up
    let near = bird.distance(at) < 45.0 || c.attention > 0.0;
    for (i, (e, rest)) in found.heads.iter().enumerate() {
        if let Ok((mut t, global)) = parts.get_mut(*e) {
            // (left alone they look about them: the sea, the sail, one another)
            let i = i as f32;
            let glance = 0.32 * (now * 0.21 + i * 1.7).sin() + 0.2 * (now * 0.53 + i * 2.9).sin();
            let nod = 0.07 * (now * 0.31 + i).sin() - 0.03;
            let mut wanted = *rest * Quat::from_rotation_y(glance) * Quat::from_rotation_x(nod);
            if near {
                // (in the space the head rests in: each of the crew sits facing their own way)
                let to = (origin.render(bird) - global.translation()).normalize_or(Vec3::Y);
                let parent = global.rotation() * t.rotation.inverse();
                let local = (parent * *rest).inverse() * to;
                let yaw = (-local.x).atan2(-local.z).clamp(-1.25, 1.25);
                let pitch = local.y.clamp(-0.3, 0.75).asin();
                wanted = *rest * Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
            }
            t.rotation = t.rotation.slerp(wanted, 1.0 - (-4.0 * real).exp());
        }
    }
    // Their bodies lean against the hull's roll and pitch, each a little in their own time
    // And each at their work (the model's people are whole: a body moves about its seat, what
    // it holds with it): the paddler in the water strokes, reaching forward and pulling back
    // with a twist, while the canoe moves; the sail's handler hauls at the sheet now and
    // then; the man at the mast shifts his weight; the youth at the bow leans out to look
    let under_way = c.beached.is_none() && c.speed > 1.0;
    for (i, (e, rest, who)) in found.people.iter().enumerate() {
        if let Ok((mut t, _)) = parts.get_mut(*e) {
            let i = i as f32;
            let own_roll = 0.014 * (now * 0.8 + i * 2.1).sin() * swell;
            let own_pitch = 0.012 * (now * 0.63 + i * 1.3).sin() * swell;
            let work = match who {
                2 if under_way => {
                    let stroke = now * std::f32::consts::TAU / 1.7;
                    Quat::from_rotation_x(0.2 * stroke.sin() - 0.04) * Quat::from_rotation_y(0.16 * (stroke - 0.6).sin())
                }
                3 => Quat::from_rotation_x(-0.07 * ((now * 0.37).sin().max(0.0)).powi(2) - 0.02 * (now * 1.3).sin()),
                4 => Quat::from_rotation_z(0.035 * (now * 0.45).sin()) * Quat::from_rotation_x(0.02 * (now * 0.31).sin()),
                7 => Quat::from_rotation_x(0.05 * (now * 0.23).sin().max(0.0)),
                _ => Quat::IDENTITY,
            };
            t.rotation = Quat::from_rotation_x(-0.7 * pitch + own_pitch) * Quat::from_rotation_z(-0.7 * roll + own_roll) * *rest * work;
        }
    }
    if let Some((e, rest)) = found.arm
        && let Ok((mut t, _)) = parts.get_mut(e)
    {
        let up = if c.attention > 0.0 { 1.0 } else { 0.0 };
        // (raised forward and up, towards the bird)
        let wanted = rest * Quat::from_rotation_x(2.4 * up + 0.06 * (now * 0.9).sin() * up);
        t.rotation = t.rotation.slerp(wanted, 1.0 - (-3.0 * real).exp());
    }
    if let Some((e, rest)) = found.steer
        && let Ok((mut t, _)) = parts.get_mut(e)
    {
        t.rotation = rest * Quat::from_rotation_y(0.12 * (now * 0.6).sin() + 0.05 * (now * 1.7).sin() * (c.speed / 8.0).min(1.0));
    }
    // Under way: the stems part the water and throw it up, more as they come down on a wave; foam
    // slides down the hulls' flanks and lies astern
    if c.beached.is_none() && c.speed > 1.0 && real > 0.0 {
        let strength = ((c.speed - 1.0) / 7.0).clamp(0.0, 1.0);
        let heading3 = Vec3::new(c.heading.x, 0.0, c.heading.y);
        let side = heading3.cross(Vec3::Y);
        let middle = origin.render(at);
        // (the story's own clock may run faster in a test; the wake does not)
        let gone = c.speed * real;
        found.bows += strength * (70.0 + 1500.0 * plunge * plunge) * real;
        let drops = found.bows.floor();
        found.bows -= drops;
        for k in 0..drops as usize {
            let hull_side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let (across, out, up, size, life) = (spray.random() * 2.0 - 1.0, spray.random(), spray.random(), spray.random(), spray.random());
            let stem = hull.transform_point(Vec3::new(hull_side * 1.62, -0.1, -8.6 + 1.4 * spray.random()));
            let velocity = heading3 * c.speed * (0.35 + 0.35 * out) + side * across.signum() * (0.5 + 2.4 * out) * (0.5 + plunge) + Vec3::Y * (0.6 + 3.6 * up * up * (0.35 + plunge));
            spray.drop(stem + side * across * 0.25, velocity, 0.012 + 0.035 * size * size, 0.6 + 0.7 * life);
        }
        found.wake += gone;
        while found.wake > 0.35 {
            found.wake -= 0.35;
            let back = spray.random() * gone;
            for hull_side in [-1.0f32, 1.0] {
                for flank in [-1.0f32, 1.0] {
                    let (along, off) = (7.0 * spray.random() - 1.0, 0.36 + 0.3 * spray.random());
                    spray.foam(middle + heading3 * (along - back) + side * (hull_side * 1.62 + flank * off), 0.12 + 0.14 * strength, 0.35 * strength);
                }
                // (churned where the hull has passed and the two sides of the water close)
                let (astern, off) = (8.8 + back + spray.random(), hull_side * 1.62 + 0.5 * (spray.random() - 0.5));
                spray.foam(middle - heading3 * astern + side * off, 0.3 + 0.25 * strength, 0.5 * strength);
            }
        }
    }
    // The perches: from the model's own markers, or where a canoe of its size has them
    let fallback = [Vec3::new(0.0, 9.79, -2.6), Vec3::new(-2.2, 10.27, -3.33), Vec3::new(2.2, 10.27, -3.33), Vec3::new(-1.6, 1.26, -9.55)];
    let heading3 = Vec3::new(c.heading.x, 0.0, c.heading.y);
    for (i, id) in [PERCH_MAST, PERCH_SPAR_L, PERCH_SPAR_R, PERCH_PROW].into_iter().enumerate() {
        // (its place on the hull, kept: read from the model each frame it was a frame behind
        // the hull, and a bird on the mast hung in the air beside it as the canoe rode a swell)
        if found.perch_at[i].is_none()
            && let Some(drawn) = found.drawn
            && let Some(at) = found.perches[i].and_then(|e| parts.get(e).ok()).map(|p| p.1.translation()).filter(|p| *p != Vec3::ZERO)
        {
            // (taken once it has read the same for a few frames running: a scene just spawned
            // has its parts where the last frame's transforms left them, which is nowhere)
            let local = drawn.compute_affine().inverse().transform_point3(at);
            let (last, steady) = found.perch_try[i];
            found.perch_try[i] = (local, if local.distance(last) < 0.01 && local.length() < 30.0 { steady + 1 } else { 0 });
            if found.perch_try[i].1 >= 5 {
                found.perch_at[i] = Some(local);
            }
        }
        let render = hull.transform_point(found.perch_at[i].unwrap_or(fallback[i]));
        set_spot(&mut spots, PerchSpot { id, at: origin.map(render) + Vec3::Y * PERCH_REST, heading: heading3 });
    }
    found.drawn = Some(*hull);
}

/// Puts in the world what the story asked for, and takes out what it is done with.
pub fn spawner(
    mut commands: Commands,
    server: Res<AssetServer>,
    assets: Res<LifeAssets>,
    mut life: ResMut<Life>,
    mut spots: ResMut<PerchSpots>,
    creatures: Query<(Entity, &Creature)>,
    (level, mut spray, seas, island): (Res<SeaLevel>, Spray, Res<super::journey_air::Swell>, Option<Res<crate::tahiti::Island>>),
    origin: Res<MapOrigin>,
    mut fires: ResMut<Assets<FireMaterial>>,
) {
    let dem = island.as_ref().map(|i| &*i.dem);
    if life.clear {
        life.clear = false;
        for (e, _) in &creatures {
            commands.entity(e).despawn();
        }
        life.flock = 0;
        life.boils.clear();
        life.schools.clear();
        life.coconut = None;
        life.coconut_hauled = false;
        life.whale = None;
        life.breach = false;
        life.frigate_hunts = false;
        life.carrying = false;
        life.marked = None;
        life.marae_stage = -1;
        drop_spot(&mut spots, PERCH_LOG);
    }
    if !life.drop_tags.is_empty() {
        let tags = std::mem::take(&mut life.drop_tags);
        for (e, c) in &creatures {
            if c.tag != 0 && tags.contains(&c.tag) {
                commands.entity(e).despawn();
            }
        }
    }
    let wanted = std::mem::take(&mut life.spawn);
    let mut serial = creatures.iter().count() as u32 * 7 + 13;
    for s in wanted {
        for i in 0..s.n {
            serial += 1;
            let h = |k: u32| hash(serial * 31 + k);
            let scatter = Vec3::new(h(1) - 0.5, 0.0, h(2) - 0.5) * 2.0 * s.spread;
            let mut creature = Creature {
                kind: s.kind,
                at: s.at + scatter,
                vel: s.vel,
                home: s.at,
                phase: h(3) * TAU,
                age: 0.0,
                state: 0,
                timer: h(4) * 8.0,
                index: i,
                tag: s.tag,
                scale: s.scale,
                yaw: s.yaw,
                effort: 0.0,
            };
            let bird_wings = |rate: f32, reach: f32, glide: f32| Wings { rate, reach, glide, phase: h(5) * TAU, ..default() };
            let base = (Transform::from_scale(Vec3::splat(s.scale)), Visibility::Inherited);
            match s.kind {
                Kind::ForestBird => {
                    // (Tahiti's forest birds are dark: the monarch, black; the fruit dove and
                    // the kingfisher dark green and blue at a distance. The white tern's model
                    // made white specks of them: the noddy's, smaller, beating fast)
                    let small = (Transform::from_scale(Vec3::splat(s.scale * 0.75)), Visibility::Inherited);
                    commands.spawn((creature, model(&server, "noddy"), small, bird_wings(7.5, 0.8, 0.25)));
                }
                Kind::Flock | Kind::Wild | Kind::Leaving | Kind::Rising => {
                    if s.kind == Kind::Flock {
                        creature.index = life.flock;
                        life.flock += 1;
                    }
                    if s.kind == Kind::Wild || s.kind == Kind::Rising {
                        creature.at.y += (h(6) - 0.5) * 12.0;
                    }
                    // Her own kind: the player's model, its wings worked by `rigs`
                    let k = super::RIGGED_SCALE;
                    let root = commands.spawn((creature, base.0, base.1, Rig { phase: h(5) * TAU, wave: h(7) * TAU, ..default() })).id();
                    let scene = commands
                        .spawn((
                            ChildOf(root),
                            WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(super::RIGGED_BIRD))),
                            Transform::from_translation(-super::RIGGED_CENTRE * k).with_scale(Vec3::splat(k)),
                            Visibility::Inherited,
                        ))
                        .id();
                    let stood = super::perched::spawn(&mut commands, &server, root, serial);
                    commands.entity(root).insert(Rig { phase: h(5) * TAU, wave: h(7) * TAU, model: Some(scene), stood: Some(stood), ..default() });
                }
                Kind::Pile(v) => {
                    let name = ["tern", "booby", "noddy"][v as usize % 3];
                    commands.spawn((creature, model(&server, name), base, bird_wings([4.6, 3.0, 4.2][v as usize % 3], 0.7, 0.5)));
                }
                Kind::Frigate => {
                    commands.spawn((creature, model(&server, "frigate"), base, bird_wings(1.6, 0.45, 0.85)));
                }
                Kind::Passing => {
                    commands.spawn((creature, model(&server, "noddy"), base, bird_wings(5.0, 0.7, 0.2)));
                }
                Kind::FlyingFish => {
                    commands.spawn((creature, model(&server, "flying_fish"), base));
                }
                Kind::Dolphin(_) => {
                    commands.spawn((creature, model(&server, "dolphin"), base, Limbs::default()));
                }
                Kind::Whale | Kind::Calf => {
                    commands.spawn((creature, model(&server, "whale"), base, Limbs::default()));
                }
                Kind::Coconut => {
                    commands.spawn((creature, model(&server, "coconut"), base));
                }
                Kind::Log => {
                    commands.spawn((creature, model(&server, "drift_log"), base));
                }
                Kind::Ray => {
                    commands.spawn((creature, Mesh3d(assets.ray.clone()), MeshMaterial3d(assets.ray_skin.clone()), base, bevy::light::NotShadowCaster));
                }
                Kind::Boil => {
                    let radius = s.spread.max(20.0);
                    creature.at = s.at;
                    creature.scale = radius;
                    let root = commands.spawn((creature, Transform::IDENTITY, Visibility::Inherited)).id();
                    // Silver flashes where the bait fish turn, the dark backs of what hunts them
                    for g in 0..90u32 {
                        let hh = |k: u32| hash(serial * 131 + g * 17 + k);
                        let r = radius * hh(1).sqrt();
                        let a = hh(2) * TAU;
                        let back = g % 9 == 0;
                        commands.spawn((
                            ChildOf(root),
                            Mesh3d(assets.quad.clone()),
                            MeshMaterial3d(if back { assets.dark.clone() } else { assets.silver.clone() }),
                            Transform::from_xyz(r * a.cos(), if back { 0.12 } else { 0.07 }, r * a.sin()).with_rotation(Quat::from_rotation_y(hh(3) * TAU)),
                            Glint {
                                phase: hh(4) * TAU,
                                rate: if back { 0.5 + hh(5) * 0.5 } else { 1.5 + hh(5) * 3.0 },
                                size: if back { Vec3::new(0.5, 1.0, 1.6 + hh(6)) } else { Vec3::new(0.5 + hh(6) * 1.2, 1.0, 0.3 + hh(7) * 0.7) },
                            },
                            bevy::light::NotShadowCaster,
                        ));
                    }
                }
                Kind::Splash if s.tag == BREATH => {
                    // A whale's breath: a bushy column of mist, gone on the wind in a few seconds
                    let at = origin.render(creature.at);
                    for k in 0..26 {
                        let up = 0.4 + 0.6 * spray.random();
                        let lean = Vec3::new(spray.random() - 0.5, 0.0, spray.random() - 0.5) * 1.6;
                        spray.mist(at, 0.15, 2, (Vec3::Y * 11.0 * up + lean * up) * s.scale.sqrt(), 0.6, (0.5 + 0.05 * k as f32) * s.scale, 2.2);
                    }
                    spray.burst(at, 0.15, (160.0 * s.scale) as usize, Vec3::Y * 7.0 * s.scale.sqrt(), 1.6, 0.02, 0.9);
                }
                Kind::Splash => {
                    // Water thrown up by something gone into it, or come out: `scale` metres across
                    let at = creature.at.with_y(level.height(&seas, dem, creature.at.xz()));
                    spray.splash(origin.render(at), s.scale, s.vel);
                    if s.scale > 2.0 {
                        spray.mist(origin.render(at) + Vec3::Y * 0.6, s.scale * 0.5, 14, Vec3::Y * 4.0 + s.vel * 0.5, 2.5, s.scale * 0.5, 1.8);
                    }
                }
                Kind::Prop => {
                    commands.spawn((creature, model(&server, s.scene), base));
                }
                Kind::Fire => {
                    // Wood laid in a star, tongues of flame licking up from it at their own
                    // pace, sparks going up on the heat, and the light they throw
                    let root = commands.spawn((creature, base)).id();
                    for g in 0..5u32 {
                        let hh = |k: u32| hash(serial * 57 + g * 13 + k);
                        let turn = Quat::from_rotation_y(g as f32 / 5.0 * TAU + hh(1)) * Quat::from_rotation_z(1.42);
                        commands.spawn((ChildOf(root), Mesh3d(assets.log.clone()), MeshMaterial3d(assets.charred.clone()), Transform::from_rotation(turn).with_translation(turn * Vec3::new(0.0, 0.3, 0.0) + Vec3::Y * 0.07)));
                    }
                    for g in 0..4u32 {
                        let hh = |k: u32| hash(serial * 91 + g * 17 + k);
                        let flame = fires.add(FireMaterial { flame: Vec4::new(hh(1) * 40.0, 0.7 + 0.6 * hh(2), 0.45 + 0.3 * hh(3), 0.0) });
                        commands.spawn((
                            ChildOf(root),
                            Mesh3d(assets.flame.clone()),
                            MeshMaterial3d(flame),
                            Transform::from_xyz((hh(4) - 0.5) * 0.35, 0.05, (hh(5) - 0.5) * 0.35),
                            bevy::light::NotShadowCaster,
                            bevy::camera::visibility::NoFrustumCulling,
                        ));
                    }
                    let sparks = fires.add(FireMaterial { flame: Vec4::new(hash(serial * 7) * 30.0, 1.0, 1.0, 1.0) });
                    commands.spawn((ChildOf(root), Mesh3d(assets.sparks.clone()), MeshMaterial3d(sparks), Transform::from_xyz(0.0, 0.1, 0.0), bevy::light::NotShadowCaster, bevy::camera::visibility::NoFrustumCulling));
                    commands.spawn((ChildOf(root), PointLight { color: Color::srgb(1.0, 0.55, 0.2), intensity: 900_000.0, range: 30.0, ..default() }, Transform::from_xyz(0.0, 1.4, 0.0)));
                }
            }
        }
    }
}

/// The flashes of a boil.
pub fn glints(time: Res<Time>, mut glints: Query<(&Glint, &mut Transform)>) {
    let now = time.elapsed_secs();
    for (g, mut t) in &mut glints {
        let k = (now * g.rate + g.phase).sin().max(0.0).powi(3);
        t.scale = g.size * k.max(0.001);
    }
}

/// Beats the wings of the bird models.
pub fn wings(
    time: Res<Time>,
    mut birds: Query<(Entity, &mut Wings)>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut parts: Query<&mut Transform, Without<Wings>>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut w) in &mut birds {
        if !w.found {
            for e in children.iter_descendants(entity) {
                let Ok(name) = names.get(e) else { continue };
                if name.as_str().ends_with("wing_l") {
                    w.left = Some(e);
                } else if name.as_str().ends_with("wing_r") {
                    w.right = Some(e);
                }
            }
            w.found = w.left.is_some() && w.right.is_some();
            if !w.found {
                continue;
            }
        }
        w.phase += dt * w.rate * TAU;
        // (bursts of beats between glides, each bird in its own time)
        let cycle = (w.phase / (TAU * 9.0)).fract();
        let beating = if cycle < w.glide { 0.0 } else { 1.0 };
        let angle = (w.phase.sin() * w.reach * beating + 0.12) * (1.0 - w.tuck);
        let sweep = 1.1 * w.tuck;
        for (side, part) in [(1.0f32, w.left), (-1.0, w.right)] {
            if let Some(e) = part
                && let Ok(mut t) = parts.get_mut(e)
            {
                // (the model's front is -Z, its left wing towards -X: a beat turns about Z,
                // a tuck sweeps the wing back about Y)
                t.rotation = Quat::from_rotation_z(-side * angle) * Quat::from_rotation_y(-side * sweep);
            }
        }
    }
}

/// Works the wings, tail and streamers of the birds drawn with the player's model, as
/// `animate_bird` does hers: beating by how hard each is working, the hands lagging the arms,
/// swept back in a fast glide, folded at rest; and banks each into its turns.
pub fn rigs(
    time: Res<Time>,
    mut rigs: Query<(&Creature, &mut Rig)>,
    children: Query<&Children>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    mut bones: Query<&mut Transform, Without<Creature>>,
    skinned: Query<&MeshMaterial3d<StandardMaterial>, With<bevy::mesh::skinning::SkinnedMesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs().min(0.05);
    const NAMES: [&str; 7] = ["bone_15", "bone_17", "bone_22", "bone_24", "bone_5", "bone_7", "bone_9"];
    for (c, mut r) in &mut rigs {
        let Some(model) = r.model else { continue };
        if !r.found {
            for e in children.iter_descendants(model) {
                if let Ok(name) = names.get(e)
                    && let Some(k) = NAMES.iter().position(|n| *n == name.as_str())
                    && let Ok(rest) = bones.get(e).map(|t| t.rotation)
                {
                    // (its parent's rotation in the model: a turn about one of the bird's
                    // axes is applied in the bone's own frame)
                    let mut parent = Quat::IDENTITY;
                    let mut up = parents.get(e).map(|p| p.parent()).ok();
                    while let Some(u) = up.filter(|u| *u != model) {
                        parent = bones.get(u).map_or(Quat::IDENTITY, |t| t.rotation) * parent;
                        up = parents.get(u).map(|p| p.parent()).ok();
                    }
                    r.bones[k] = Some((e, rest, parent));
                }
                // Its wings and tail are thin single sheets: drawn from both sides
                if let Ok(handle) = skinned.get(e)
                    && materials.get(&handle.0).is_some_and(|m| !m.double_sided)
                    && let Some(mut m) = materials.get_mut(&handle.0)
                {
                    m.double_sided = true;
                    m.cull_mode = None;
                }
            }
            r.found = r.bones[..4].iter().all(|b| b.is_some());
            if !r.found {
                continue;
            }
        }
        let resting = c.effort < 0.0;
        r.flapping += (c.effort.clamp(0.0, 1.0) - r.flapping) * (1.0 - (-5.0 * dt).exp());
        r.fold += (if resting { 1.0 } else { 0.0 } - r.fold) * (1.0 - (-3.0 * dt).exp());
        let f = r.flapping;
        let speed = c.vel.length();
        r.phase = (r.phase + (3.3 * f + 0.5 * (1.0 - f)) * TAU * dt) % TAU;
        let amplitude = 0.5 * f + 0.03;
        let beat = r.phase.sin() * amplitude;
        let glide = 1.0 - f;
        let dihedral = 0.07 * glide;
        let sweep = (0.06 + 0.22 * ((speed - 20.0) / 35.0).clamp(0.0, 1.0)) * glide;
        let pose = |bone: Option<(Entity, Quat, Quat)>, turn: Quat| bone.map(|(e, rest, parent)| (e, parent.inverse() * turn * parent * rest));
        let mut set = Vec::with_capacity(7);
        for (k, side) in [(0usize, 1.0f32), (2, -1.0)] {
            let arm = Quat::from_rotation_z(side * (beat + dihedral)) * Quat::from_rotation_x(0.08 * r.phase.cos() * f);
            let flex = beat * 0.55 + (r.phase - 0.7).sin() * amplitude * 0.35;
            let hand = Quat::from_rotation_y(-side * sweep) * Quat::from_rotation_z(side * (flex - 0.03 * glide));
            let arm_folded = Quat::from_rotation_y(-side * 1.05) * Quat::from_rotation_z(-side * 0.12);
            let hand_folded = Quat::from_rotation_y(-side * 1.0);
            set.push(pose(r.bones[k], arm.slerp(arm_folded, r.fold)));
            set.push(pose(r.bones[k + 1], hand.slerp(hand_folded, r.fold)));
        }
        // Banking into the turn: by how hard its path bends
        let forward = c.vel.with_y(0.0).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(Vec3::Y);
        let bend = if r.last == Vec3::ZERO { 0.0 } else { ((c.vel - r.last) / dt.max(1e-3)).dot(right) };
        r.last = c.vel;
        let wanted = (bend / 9.8).clamp(-2.0, 2.0).atan() * (1.0 - r.fold);
        r.bank += (wanted - r.bank) * (1.0 - (-2.5 * dt).exp());
        let lean = Quat::from_rotation_z(-r.bank);
        // The tail tips with the climb and twists with the turn; the streamers ripple
        let air = 1.0 - r.fold;
        r.wave += (1.2 + (3.8 + speed * 0.12) * air) * dt;
        set.push(pose(r.bones[4], Quat::from_rotation_x(-(c.vel.y / 12.0).clamp(-0.25, 0.25) * air) * Quat::from_rotation_z(-r.bank * 0.3)));
        for (k, mid) in [(5usize, false), (6, true)] {
            let phase = r.wave + 0.7 + if mid { 1.3 } else { 0.0 };
            let reach = (if mid { 0.09 } else { 0.035 }) * (0.4 + 0.6 * air);
            set.push(pose(r.bones[k], Quat::from_rotation_x(phase.sin() * reach) * Quat::from_rotation_y(0.02 + 0.02 * (phase * 0.7).cos())));
        }
        for (e, rotation) in set.into_iter().flatten() {
            if let Ok(mut t) = bones.get_mut(e) {
                t.rotation = rotation;
            }
        }
        if let Ok(mut t) = bones.get_mut(model) {
            t.rotation = lean;
            t.translation = lean * (-super::RIGGED_CENTRE * super::RIGGED_SCALE);
        }
    }
}

/// Moves the flukes, tails and fins of the sea animals.
pub fn limbs(
    time: Res<Time>,
    mut animals: Query<(Entity, &Creature, &mut Limbs)>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut parts: Query<&mut Transform, Without<Creature>>,
) {
    let now = time.elapsed_secs();
    for (entity, c, mut l) in &mut animals {
        if !l.found {
            for e in children.iter_descendants(entity) {
                let (Ok(name), Ok(rest)) = (names.get(e), parts.get(e).map(|t| t.rotation)) else { continue };
                let name = name.as_str();
                if name.ends_with("_fluke") || name.ends_with("_tail") {
                    l.tail = Some((e, rest));
                } else if name.ends_with("_fin_l") {
                    l.fins[0] = Some((e, rest));
                } else if name.ends_with("_fin_r") {
                    l.fins[1] = Some((e, rest));
                }
            }
            l.found = l.tail.is_some();
            if !l.found {
                continue;
            }
        }
        let (tail, fins) = match c.kind {
            // (two beats to each leap: down as it leaves the water, down again as it goes in)
            Kind::Dolphin(_) => (0.38 * (c.phase * 2.0).sin(), 0.0),
            // The breach: the flukes drive her out, the long fins flung wide as she turns
            _ if c.state == 1 => (0.45 * (c.age * 5.0).sin() * (1.0 - c.age / 3.6).max(0.0), 1.1 * (c.age / 1.2).min(1.0)),
            _ => (0.17 * (now * 1.1 + c.phase).sin(), 0.13 * (now * 0.7 + c.phase).sin()),
        };
        if let Some((e, rest)) = l.tail
            && let Ok(mut t) = parts.get_mut(e)
        {
            t.rotation = rest * Quat::from_rotation_x(tail);
        }
        for (k, side) in [(0usize, -1.0f32), (1, 1.0)] {
            if let Some((e, rest)) = l.fins[k]
                && let Ok(mut t) = parts.get_mut(e)
            {
                t.rotation = rest * Quat::from_rotation_z(side * fins);
            }
        }
    }
}

/// The call and the skim.
pub fn verbs(
    mut commands: Commands,
    controls: Res<Controls>,
    settings: Res<GameSettings>,
    sounds: Res<Sounds>,
    origin: Res<MapOrigin>,
    mut life: ResMut<Life>,
    mut air: ResMut<super::Air>,
    birds: Query<(&Bird, &Transform)>,
) {
    let Ok((bird, t)) = birds.single() else {
        return;
    };
    let here = origin.map(t.translation);
    if controls.call {
        commands.spawn((
            AudioPlayer(sounds.call.clone()),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(settings.sfx_level as f32 / 10.0)),
        ));
        life.events.push(LifeEvent::Called);
        if life.canoe.shown && life.canoe.position().distance(here) < 420.0 {
            life.canoe.attention = 14.0;
            life.events.push(LifeEvent::Hailed);
            let canoe = life.canoe.position();
            life.hear(ShotKind::Conch, 1.0, canoe);
        }
    }
    // Skim: low over a boil, or among flying fish in the air, the bill takes one
    // (no button: flying through them is enough, design section 3)
    if matches!(bird.perch, Perch::Flying) && here.y < 7.0 && !life.carrying {
        let in_boil = life.boils.iter().any(|(c, r)| c.xz().distance(here.xz()) < *r);
        let in_school = life.schools.iter().any(|s| s.distance(here) < 11.0);
        if in_boil || in_school {
            life.carrying = true;
            life.events.push(LifeEvent::Caught);
            air.stamina = (air.stamina + 40.0).min(100.0);
            life.spawn.push(Spawn { scale: 0.3, ..Spawn::new(Kind::Splash, here.with_y(0.0)) });
            life.hear(ShotKind::Splash, 0.12, here);
            life.hear(ShotKind::Chime, 1.0, here);
        }
    }
}

/// Where each of the flock flies about its leader: metres to the right, ahead and above. Beside
/// and ahead of her, where the eye behind her sees them, the nearest just inside the picture's
/// sides, the rest strung out before them (they kept station behind her, which is behind the
/// camera: twelve birds, and the sky looked empty).
const STATIONS: [(f32, f32, f32); 12] = [
    (2.7, 1.6, 0.15),
    (-3.1, 2.3, -0.05),
    (4.4, 4.3, 0.5),
    (-5.0, 5.1, 0.4),
    (1.9, 8.2, 1.0),
    (-7.2, 8.1, 0.2),
    (7.2, 7.4, 0.25),
    (-2.6, 10.6, 1.3),
    (9.8, 11.6, 0.9),
    (-10.2, 12.0, 1.1),
    (5.0, 13.0, 0.5),
    (-6.0, 15.0, 0.9),
];

/// Every creature's life, one frame of it.
pub fn creatures(
    mut commands: Commands,
    time: Res<Time>,
    controls: Res<Controls>,
    origin: Res<MapOrigin>,
    mut life: ResMut<Life>,
    mut spots: ResMut<PerchSpots>,
    birds: Query<(&Bird, &Transform), Without<Creature>>,
    mut all: Query<(Entity, &mut Creature, &mut Transform, Option<&mut Wings>, &mut Visibility)>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut shown: Query<&mut Visibility, Without<Creature>>,
    seas: Res<super::journey_air::Swell>,
    island: Option<Res<crate::tahiti::Island>>,
    mut pile_was: Local<Option<Vec3>>,
    mut water: ResMut<SeaLevel>,
) {
    let dt = time.delta_secs().min(0.05);
    let now = time.elapsed_secs();
    let dem = island.as_ref().map(|i| &*i.dem);
    let Ok((bird, bird_t)) = birds.single() else {
        return;
    };
    let here = origin.map(bird_t.translation);
    let ahead = *bird_t.forward();
    let right = *bird_t.right();
    let perched = !matches!(bird.perch, Perch::Flying);
    let level = ahead.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let called = controls.call;
    let life = &mut *life;
    life.boils.clear();
    life.schools.clear();
    // How fast the pile is under way, when it leaves for land (its birds fly with it: each could
    // do 17 metres a second about a middle that did 30, and they were soon a kilometre behind)
    let pile_way = pile_was.map_or(Vec3::ZERO, |was| (life.pile_at - was) / dt.max(1e-3)).clamp_length_max(90.0);
    *pile_was = Some(life.pile_at);
    let streaming = ((pile_way.length() - 3.0) / 5.0).clamp(0.0, 1.0);
    let mut flock_seen = 0;
    let mut joined = 0;
    for (entity, mut c, mut t, mut wings, mut visible) in &mut all {
        c.age += dt;
        let mut look = None;
        match c.kind {
            Kind::Flock => {
                flock_seen += 1;
                // The squall takes those the story no longer counts
                if c.index >= life.flock_wanted {
                    c.kind = Kind::Leaving;
                    c.timer = 0.0;
                    continue;
                }
                let rank = (c.index / 2 + 1) as f32;
                let side = if c.index % 2 == 0 { 1.0 } else { -1.0 };
                // (each drifts about its place in its own time, now gaining on her, now dropping
                // back beside her: a flock, not a formation)
                let (across, along, up) = STATIONS[c.index % STATIONS.len()];
                let across = across + 0.7 * (now * 0.47 + c.phase).sin();
                let along = along + 1.5 * (now * 0.21 + c.phase * 1.7).sin();
                let up = up + 0.35 * (now * 0.61 + c.phase * 2.3).sin();
                let mut wanted = here + right.with_y(0.0).normalize_or(level.cross(Vec3::Y)) * across + ahead * along + Vec3::Y * up;
                // (over the swell under it, and over the trees)
                let floor = match dem.map(|d| (d, d.ground(wanted.x, wanted.z))) {
                    Some((d, g)) if g > 0.0 => g + d.canopy_height(wanted.x, wanted.z) * 0.85 + 1.2,
                    _ => water.height(&seas, dem, wanted.xz()) + 0.5,
                };
                wanted.y = wanted.y.max(floor);
                let mut speed_cap = bird.speed * 1.35 + 8.0;
                // Circling in the lift the player has not found yet, or over fish
                let marked = life.marked.filter(|m| (m.at - here.xz()).length() > m.radius * 0.7 && c.index % 2 == 0);
                let boil = life.boils.first().copied().filter(|b| b.0.distance(here) > 160.0 && b.0.distance(here) < 900.0 && c.index % 3 == 1);
                if let Some(m) = marked {
                    let a = now * 0.35 + c.phase;
                    wanted = Vec3::new(m.at.x + a.cos() * m.radius * 0.5, (here.y + 30.0).clamp(m.bottom + 20.0, m.top - 10.0) + 12.0 * (now * 0.2 + c.phase).sin(), m.at.y + a.sin() * m.radius * 0.5);
                    speed_cap = 26.0;
                } else if let Some((b, r)) = boil {
                    let a = now * 0.5 + c.phase;
                    wanted = b + Vec3::new(a.cos() * r * 0.6, 9.0 + 4.0 * (now + c.phase).sin(), a.sin() * r * 0.6);
                    speed_cap = 24.0;
                } else if perched {
                    let a = now * 0.45 + c.phase;
                    let r = if life.roost { 1.2 + 0.5 * rank } else { 14.0 + 3.0 * rank };
                    let up = if life.roost { 0.3 } else { 5.0 + 2.0 * (c.index % 4) as f32 };
                    wanted = here + Vec3::new(a.cos() * r, up, a.sin() * r);
                    speed_cap = 16.0;
                    if life.roost {
                        wanted = here + right.with_y(0.0) * (side * rank * 0.5) + Vec3::Y * 0.02;
                        if let Some(&(at, facing)) = life.seats.get(c.index) {
                            // (each comes in when the one before it is down, from in front and over
                            // the branch; on it, it is still)
                            let wait = 0.8 * c.index as f32;
                            c.timer = if c.state == 1 { c.timer + dt } else { 0.0 };
                            c.state = 1;
                            if c.timer < wait {
                                wanted = at + Vec3::new(a.cos() * 11.0, 4.0 + 0.6 * rank, a.sin() * 11.0);
                            } else {
                                let left = c.at.distance(at + Vec3::Y * PERCH_REST);
                                wanted = at + Vec3::Y * (PERCH_REST + (left * 0.35).min(1.5)) + facing * (left * 0.12).min(0.8);
                                speed_cap = 3.0 + left * 1.1;
                                if left < 0.22 {
                                    c.at = c.at.lerp(at + Vec3::Y * PERCH_REST, 1.0 - (-9.0 * dt).exp());
                                    c.vel = Vec3::ZERO;
                                    c.effort = -1.0;
                                    t.translation = origin.render(c.at);
                                    t.rotation = t.rotation.slerp(Transform::IDENTITY.looking_to(facing, Vec3::Y).rotation, 1.0 - (-5.0 * dt).exp());
                                    continue;
                                }
                            }
                        }
                    }
                }
                if !perched {
                    c.state = 0;
                }
                let to = wanted - c.at;
                // (the leader's own way, and what closes the gap: chasing the place alone,
                // they trailed a dozen metres behind it)
                let station = marked.is_none() && boil.is_none() && !perched;
                let lead = if station { ahead * bird.speed } else { Vec3::ZERO };
                let v = (lead + to * 2.2).clamp_length_max(speed_cap);
                c.vel = c.vel.lerp(v, 1.0 - (-3.0 * dt).exp());
                let step = c.vel * dt;
                c.at += step;
                look = Some(if c.vel.length() > 2.0 { c.vel } else { level });
                // She beats when the leader beats, when she climbs, and to catch up; settled
                // by the leader's perch she folds (-1)
                let chase = ((to.length() - 2.5) / 5.0).clamp(0.0, 1.0);
                let climb = (c.vel.y / 2.5).clamp(0.0, 1.0);
                c.effort = if perched && life.roost && to.length() < 0.6 { -1.0 } else { bird.flapping.max(chase).max(climb) };
                if let Some(w) = wings.as_mut() {
                    w.tuck = if perched && life.roost && to.length() < 0.6 { 1.0 } else { 0.0 };
                }
            }
            Kind::Wild | Kind::Rising => {
                // Circling its patch (or climbing to it): it answers a call from near by
                let a = now * 0.5 + c.phase;
                let r = 22.0 + 10.0 * (c.phase * 3.0).sin();
                let centre = if c.kind == Kind::Rising { Vec3::new(c.home.x, (c.home.y - 260.0 + c.age * 9.0).min(c.home.y), c.home.z) } else { c.home };
                let wanted = centre + Vec3::new(a.cos() * r, 5.0 * (now * 0.3 + c.phase).sin(), a.sin() * r);
                let v = ((wanted - c.at) * 1.5).clamp_length_max(16.0);
                c.vel = c.vel.lerp(v, 1.0 - (-2.0 * dt).exp());
                let step = c.vel * dt;
                c.at += step;
                look = Some(c.vel);
                // (circling: a few beats, a glide; climbing: beating all the way)
                let burst = if ((now * 0.23 + c.phase).fract()) < 0.45 { 1.0 } else { 0.0 };
                c.effort = if c.kind == Kind::Rising && c.at.y < c.home.y - 8.0 { 1.0 } else { burst };
                if (c.at.distance(here) < 32.0 || (called && c.at.distance(here) < 120.0)) && !perched && life.flock + joined < 12 {
                    c.kind = Kind::Flock;
                    c.index = life.flock + joined;
                    joined += 1;
                    life.events.push(LifeEvent::Joined);
                    life.hear(ShotKind::Reply, 0.9 + 0.3 * hash(c.index as u32 * 7 + 3), c.at);
                }
            }
            Kind::Leaving => {
                // Downwind and away, lost in the rain
                c.timer += dt;
                let away = Vec3::new(-0.6, 0.25, 0.75) * 30.0;
                c.vel = c.vel.lerp(away, 1.0 - (-0.8 * dt).exp());
                let step = c.vel * dt;
                c.at += step;
                look = Some(c.vel);
                c.effort = 1.0;
                if c.timer > 16.0 {
                    commands.entity(entity).despawn();
                    continue;
                }
            }
            Kind::ForestBird => {
                // A flutter over the canopy at the call, then back into the leaves
                let a = now * 1.1 + c.phase;
                let wanted = c.home + Vec3::new(a.cos() * 9.0, 3.0 + 2.0 * (now * 2.0 + c.phase).sin() - (c.age - 9.0).max(0.0) * 2.0, a.sin() * 9.0);
                c.vel = ((wanted - c.at) * 2.0).clamp_length_max(11.0);
                let step = c.vel * dt;
                c.at += step;
                look = Some(c.vel);
                if c.age > 14.0 {
                    commands.entity(entity).despawn();
                    continue;
                }
            }
            Kind::Pile(v) => {
                // Wheeling over the fish in a column; the boobies fold and drop on them
                // (close and low: a column a stone's throw across, thickest over the fish)
                let r = 6.0 + 30.0 * hash(c.index as u32 * 7 + 3);
                let h = 3.0 + 75.0 * hash(c.index as u32 * 13 + 5).powi(2);
                let spin = if c.index % 2 == 0 { 1.0 } else { -1.0 } * (9.0 + 5.0 * hash(c.index as u32 + 9)) / r;
                c.phase += spin * dt;
                let mut wanted = life.pile_at + Vec3::new(c.phase.cos() * r, h + 3.0 * (c.phase * 2.0).sin(), c.phase.sin() * r);
                c.timer -= dt;
                let mut tuck = 0.0;
                if v == 1 {
                    if c.state == 0 && c.timer < 0.0 && h < 60.0 {
                        c.state = 1;
                        c.timer = 1.3;
                    }
                    if c.state == 1 {
                        wanted.y = 0.3;
                        tuck = 1.0;
                        if c.at.y < 1.2 || c.timer < 0.0 {
                            c.state = 0;
                            c.timer = 7.0 + 9.0 * hash(c.index as u32 + (now as u32));
                            life.spawn.push(Spawn { scale: 0.8, ..Spawn::new(Kind::Splash, c.at.with_y(0.0)) });
                            life.hear(ShotKind::Splash, 0.16, c.at);
                        }
                    }
                }
                // (under way the column comes apart into a stream: every bird for land, each at its
                // own height, strung out before and behind)
                if streaming > 0.0 {
                    let own = |k: u32| hash(c.index as u32 * 31 + k + v as u32 * 977);
                    let towards = pile_way.with_y(0.0).normalize_or(Vec3::X);
                    let place = life.pile_at
                        + towards * ((own(1) - 0.45) * 190.0 + 6.0 * (now * 0.23 + c.phase).sin())
                        + towards.cross(Vec3::Y) * ((own(2) - 0.5) * 110.0 * (0.4 + 0.6 * own(4)) + 4.0 * (now * 0.31 + c.phase).sin())
                        + Vec3::Y * (2.5 + 38.0 * own(3).powi(2) + 1.2 * (now * 0.7 + c.phase).sin());
                    wanted = wanted.lerp(place, streaming);
                    tuck = 0.0;
                    c.state = 0;
                }
                let v_max = if c.state == 1 { 38.0 } else { 17.0 };
                let v = pile_way + ((wanted - c.at) * 2.5).clamp_length_max(v_max);
                c.vel = c.vel.lerp(v, 1.0 - (-4.0 * dt).exp());
                let step = c.vel * dt;
                c.at += step;
                look = Some(c.vel);
                if let Some(w) = wings.as_mut() {
                    w.tuck = tuck;
                }
                // (larger than life far off, so that the pile can be read from a kilometre; the
                // birds about her their own size)
                let far = ((c.at.distance(here) - 25.0) / 150.0).clamp(0.0, 1.0);
                t.scale = Vec3::splat(1.0 + (c.scale - 1.0) * far);
            }
            Kind::Frigate => {
                // High over the pile, until a bird carries a fish: then after it. A dive or
                // hard turns shake it; else it takes the fish. Nothing worse.
                let hunting = life.frigate_hunts && life.carrying && !perched;
                if hunting && c.state == 0 {
                    c.state = 1;
                    c.timer = 0.0;
                }
                if c.state == 1 {
                    c.timer += dt;
                    let wanted = here - level * 1.5 + Vec3::Y * 0.8;
                    let v = ((wanted - c.at) * 1.6).clamp_length_max(27.5);
                    c.vel = c.vel.lerp(v, 1.0 - (-2.5 * dt).exp());
                    if c.at.distance(here) < 3.2 {
                        life.carrying = false;
                        life.events.push(LifeEvent::Stolen);
                        c.state = 2;
                    } else if !life.carrying || c.timer > 22.0 || (c.timer > 4.0 && c.at.distance(here) > 60.0) {
                        life.events.push(LifeEvent::Shaken);
                        c.state = 2;
                    }
                } else {
                    let a = now * 0.12 + c.phase;
                    let wanted = life.pile_at + Vec3::new(a.cos() * 60.0, 190.0, a.sin() * 60.0);
                    let v = ((wanted - c.at) * 0.8).clamp_length_max(18.0);
                    c.vel = c.vel.lerp(v, 1.0 - (-1.0 * dt).exp());
                    if c.state == 2 && c.at.y > 150.0 {
                        c.state = 0;
                    }
                }
                let step = c.vel * dt;
                c.at += step;
                look = Some(c.vel);
            }
            Kind::Passing => {
                let step = c.vel * dt;
                c.at += step;
                c.at.y = c.home.y + 0.6 * (now * 1.3 + c.phase).sin();
                look = Some(c.vel);
                if c.age > 90.0 {
                    commands.entity(entity).despawn();
                    continue;
                }
            }
            Kind::FlyingFish => {
                // The school runs ahead; each fish bursts out, glides a wave's length, and
                // goes back in
                let run = c.vel * dt;
                c.home += run;
                let hop = ((now + c.phase) / 3.2).fract();
                let flying = hop < 0.5;
                let glide = hop / 0.5;
                let dir = c.vel.normalize_or(Vec3::X);
                let side = dir.cross(Vec3::Y);
                let spread = (hash(c.index as u32 * 5 + 1) - 0.5) * 14.0;
                c.at = c.home + side * spread + dir * (glide * 22.0 - 11.0 + (c.index % 5) as f32 * 2.5) + Vec3::Y * (0.15 + 1.1 * (glide * PI).sin());
                *visible = if flying { Visibility::Inherited } else { Visibility::Hidden };
                look = Some(dir + Vec3::Y * (0.5 - glide) * 0.5);
                if flying && c.index == 0 {
                    life.schools.push(c.home);
                }
                if c.index == 0 && (now * 2.0 + c.phase).fract() < dt * 2.0 && flying {
                    life.spawn.push(Spawn { scale: 0.12, vel: c.vel * 0.3, ..Spawn::new(Kind::Splash, c.at.with_y(0.0)) });
                    life.hear(ShotKind::Splash, 0.02, c.at);
                }
                if c.age > 240.0 {
                    commands.entity(entity).despawn();
                    continue;
                }
            }
            Kind::Dolphin(mode) => {
                // Porpoising: out in an arc, in, out again
                let centre = if mode == 1 {
                    let canoe = &life.canoe;
                    let h3 = Vec3::new(canoe.heading.x, 0.0, canoe.heading.y);
                    let s = h3.cross(Vec3::Y);
                    canoe.position() + h3 * (13.0 + (c.index % 3) as f32 * 4.0) + s * ((c.index as f32 - 2.0) * 3.5)
                } else {
                    let a = now * 0.16 + c.phase;
                    c.home + Vec3::new(a.cos() * 45.0, 0.0, a.sin() * 45.0)
                };
                let to = (centre - c.at).with_y(0.0);
                let v = (to * 1.2).clamp_length_max(if mode == 1 { life.canoe.speed + 5.0 } else { 7.0 });
                c.vel = c.vel.lerp(v, 1.0 - (-2.0 * dt).exp());
                let flat = c.vel.with_y(0.0);
                c.at += flat * dt;
                c.phase += dt * 2.3;
                let arc = c.phase.sin();
                c.at.y = -0.45 + 1.1 * arc.max(-0.2);
                let dir = flat.normalize_or(Vec3::X);
                look = Some(dir + Vec3::Y * c.phase.cos() * 0.7);
                if arc > 0.0 && (c.phase - dt * 2.3).sin() <= 0.0 {
                    life.spawn.push(Spawn { scale: 0.7, vel: c.vel * 0.5, ..Spawn::new(Kind::Splash, c.at.with_y(0.0)) });
                    life.hear(ShotKind::Splash, 0.24, c.at);
                }
            }
            Kind::Whale | Kind::Calf => {
                let calf = c.kind == Kind::Calf;
                if !calf {
                    life.whale = Some(c.at.with_y(0.0));
                }
                let drift = Vec3::new((now * 0.05 + c.phase).cos(), 0.0, (now * 0.05 + c.phase).sin()) * 0.6;
                c.home += drift * dt;
                let mut wanted = c.home + if calf { Vec3::new(7.0, 0.0, 4.0) } else { Vec3::ZERO };
                // She comes up to breathe: her back rolls through the surface as she blows,
                // then she lies just under it
                let since = (if calf { 12.0 } else { 17.0 }) - c.timer;
                let up = (-((since - 1.2) / 3.2).powi(2)).exp().max((-((c.timer - 1.0) / 2.5).powi(2)).exp());
                wanted.y = if calf { -0.75 } else { -2.0 } + if calf { 0.55 } else { 1.7 } * up + 0.2 * (now * 0.5 + c.phase).sin();
                let mut pitch = 0.05 * (now * 0.5 + c.phase).cos() - 0.12 * up * (since - 1.2).clamp(-1.0, 1.0);
                let mut roll = 0.0;
                c.timer -= dt;
                // The breath: a bushy blow every so often
                if c.state == 0 && c.timer < 0.0 {
                    c.timer = if calf { 12.0 } else { 17.0 };
                    let blow = c.at + Vec3::Y * 1.8;
                    life.spawn.push(Spawn { tag: BREATH, scale: if calf { 0.45 } else { 1.0 }, ..Spawn::new(Kind::Splash, blow) });
                    life.hear(ShotKind::Blow, if calf { 0.5 } else { 1.0 }, blow);
                }
                if !calf && life.breach && c.state == 0 {
                    c.state = 1;
                    c.age = 0.0;
                    life.breach = false;
                }
                if c.state == 1 {
                    // The breach: two thirds of her out of the sea, turning, and down on her back
                    let k = c.age / 3.6;
                    wanted.y = -5.0 + 9.3 * (k * PI).sin();
                    // (white water where she leaves the sea)
                    if (c.age - dt) < 0.9 && c.age >= 0.9 {
                        life.spawn.push(Spawn { scale: 2.6, ..Spawn::new(Kind::Splash, c.at.with_y(0.0)).many(4, 2.2) });
                        life.hear(ShotKind::Splash, 0.6, c.at);
                    }
                    pitch = 1.15 * (1.0 - k * 1.5).max(-0.2);
                    roll = k * 2.2;
                    if k >= 1.0 {
                        c.state = 2;
                        c.timer = 40.0;
                        life.events.push(LifeEvent::Breached);
                        life.spawn.push(Spawn { scale: 4.4, ..Spawn::new(Kind::Splash, c.at.with_y(0.0)).many(5, 3.2) });
                        life.hear(ShotKind::Splash, 1.0, c.at);
                    }
                    c.at.y = wanted.y;
                } else if c.state == 2 && c.timer < 0.0 {
                    c.state = 0;
                }
                let to = wanted - c.at;
                c.at += to * (1.0 - (-1.4 * dt).exp());
                let dir = drift.normalize_or(Vec3::X);
                t.rotation = facing(dir) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll);
            }
            Kind::Ray => {
                let a = now * 0.11 + c.phase;
                let r = 14.0 + 9.0 * (c.phase * 2.0).sin();
                let next = c.home + Vec3::new(a.cos() * r, 0.0, (a * 1.3).sin() * r);
                look = Some((next - c.at).with_y(0.0));
                c.at = next.with_y(0.1);
                // (its wings beat slowly: the kite narrows and widens)
                t.scale = Vec3::new(c.scale * (1.0 + 0.12 * (now * 1.3 + c.phase).sin()), 1.0, c.scale);
            }
            Kind::Coconut => {
                c.at.y = 0.02 + 0.08 * (now * 1.1 + c.phase).sin();
                life.coconut = Some(c.at);
                t.rotation = Quat::from_rotation_y(c.phase + now * 0.1) * Quat::from_rotation_x(0.3 * (now * 0.8).sin());
                if life.coconut_hauled {
                    life.coconut = None;
                    commands.entity(entity).despawn();
                    continue;
                }
            }
            Kind::Log => {
                c.at.y = 0.22 + 0.12 * (now * 0.7 + c.phase).sin();
                t.rotation = Quat::from_rotation_y(c.yaw + 0.05 * (now * 0.2).sin()) * Quat::from_rotation_z(0.05 * (now * 0.9).sin());
                let dir = t.rotation * Vec3::NEG_Z;
                set_spot(&mut spots, PerchSpot { id: PERCH_LOG, at: c.at + Vec3::Y * (0.45 + PERCH_REST + water.height(&seas, dem, c.at.xz())), heading: dir });
            }
            Kind::Boil => {
                c.at = life.pile_at.with_y(0.0);
                life.boils.push((c.at, c.scale));
                t.translation = origin.render(c.at) + Vec3::Y * seas.height(c.at.xz());
                continue;
            }
            Kind::Splash => {
                // (spray is not a creature: the spawner turns it into drops and foam)
                commands.entity(entity).despawn();
                continue;
            }
            Kind::Fire => {
                t.translation = origin.render(c.at);
                continue;
            }
            Kind::Prop => {
                t.translation = origin.render(c.at);
                t.rotation = Quat::from_rotation_y(c.yaw);
                // The stone platform rises a course at a time
                if c.scene_is_marae() {
                    for e in children.iter_descendants(entity) {
                        if let Ok(name) = names.get(e)
                            && let Some(n) = name.as_str().strip_prefix("marae_").and_then(|n| n.parse::<i32>().ok())
                            && let Ok(mut v) = shown.get_mut(e)
                        {
                            *v = if n <= life.marae_stage { Visibility::Inherited } else { Visibility::Hidden };
                        }
                    }
                }
                continue;
            }
        }
        // (what floats or swims rides the swell; `c.at` stays its place on a still sea)
        let afloat = matches!(c.kind, Kind::Coconut | Kind::Log | Kind::Whale | Kind::Calf | Kind::Dolphin(_) | Kind::Ray | Kind::FlyingFish);
        // (on the sea as it is drawn, within sight: the waves are read there for the next frame)
        if afloat && c.at.distance(here) < 700.0 {
            water.ask(c.at.xz());
        }
        let ride = if afloat { water.height(&seas, dem, c.at.xz()) } else { 0.0 };
        t.translation = origin.render(c.at) + Vec3::Y * ride;
        if let Some(dir) = look
            && dir.length_squared() > 1e-4
        {
            let wanted = facing(dir);
            t.rotation = t.rotation.slerp(wanted, 1.0 - (-8.0 * dt).exp());
        }
    }
    life.flock = (flock_seen + joined).min(12);
    if joined > 0 {
        life.flock_wanted = life.flock_wanted.max(life.flock);
    }
}

impl Creature {
    fn scene_is_marae(&self) -> bool {
        self.tag == MARAE_TAG
    }
}

/// The tag of the epilogue's stone platform (its courses are shown by `Life::marae_stage`).
pub const MARAE_TAG: u32 = 900;
