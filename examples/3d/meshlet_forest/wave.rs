//! The wave at Teahupo'o (chapter 6, "beside the breaking wave"; and in free flight): a swell from the
//! south-west that stands up on the reef's edge east of the pass, throws its lip out over a hollow and
//! runs along the coral towards the channel as fast as a tropicbird flies, in sets of three.
//!
//! The wave itself is a sheet of water moved in its shader (`trade_wind_wave.wesl`); here are where the
//! reef's edge is, when each wave comes, and the water it throws: spray blown back off the lip, the
//! burst where it lands, the white it leaves.

use super::{afloat::Spray, journey_life::Life};
use crate::{env_or, origin::{MapOrigin, OriginShifted}, sounds::ShotKind, tahiti};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

/// The crest's angle with the reef's edge, its speed (metres a second), its height.
const ANGLE: f32 = 0.49;
const SPEED: f32 = 8.6;
const TALL: f32 = 7.2;
/// Metres of reef it breaks along, to the channel's edge.
const REEF: f32 = 250.0;
/// Seconds between the waves of a set, from one set to the next, and before one breaks that it is there.
const APART: f32 = 13.5;
const SETS: f32 = 56.0;
const COMING: f32 = 9.0;
const WAVES: usize = 3;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WaveWater {
    #[uniform(100)]
    now: Vec4,
    #[uniform(100)]
    reef: Vec4,
    #[uniform(100)]
    way: Vec4,
    #[uniform(100)]
    last: Vec4,
}

impl MaterialExtension for WaveWater {
    fn vertex_shader() -> ShaderRef {
        "shaders/trade_wind_wave.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_wave.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/trade_wind_wave.wesl".into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/trade_wind_wave.wesl".into()
    }
}

type WaveMaterial = ExtendedMaterial<StandardMaterial, WaveWater>;

/// The story asks for a set of waves now: the first stands up at once.
pub static CALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Component)]
struct Sheet(usize);

/// The wave's place and time.
#[derive(Resource, Default)]
pub struct HeroWave {
    /// The reef's edge (map x, z): where a wave first breaks, the way it runs from there to the channel,
    /// and the way the wave itself runs. Found once the island is there.
    reef: Option<(Vec2, Vec2, Vec2)>,
    clock: f32,
    ages: [f32; WAVES],
    roared: [bool; WAVES],
    carry: f32,
}

impl HeroWave {
    /// How hard it is breaking now, 0 to 1: what the canoe waits for the end of.
    pub fn breaking(&self) -> Option<f32> {
        self.reef?;
        Some(self.ages.iter().map(|a| super::smoothstep(-3.0, 0.0, *a) * (1.0 - super::smoothstep(13.0, 17.0, *a))).fold(0.0, f32::max))
    }

    /// Where the middle of the reef it breaks on is (map).
    pub fn middle(&self) -> Option<Vec2> {
        self.reef.map(|(from, along, _)| from + along * REEF * 0.6)
    }
}

/// The reef's edge east of the pass, as straight as can be: the crest's line traced from the channel out to
/// sea, and a line laid through it.
pub fn find(dem: &tahiti::Dem) -> Option<(Vec2, Vec2, Vec2)> {
    // (the pass, and the way through it to the land: `Dem::reef_distance`)
    let pass = Vec2::new(12_430.0, 16_675.0);
    let inward = Vec2::new(0.366, -0.930);
    let east = Vec2::new(-inward.y, inward.x);
    let mut edge = Vec::new();
    for k in 0..40 {
        let aside = 25.0 + k as f32 * 4.0;
        // From the sea in: the first place that is not outside the crest
        let hit = (0..260).map(|n| 1250.0 - n as f32 * 4.0).map(|out| pass + east * aside - inward * out).find(|p| dem.reef_offset(p.x, p.y) < 0.0);
        if let Some(p) = hit {
            edge.push(p);
        }
    }
    if edge.len() < 12 {
        return None;
    }
    // (from the channel's edge outwards, the first few hundred metres of it)
    let from = edge[..5].iter().sum::<Vec2>() / 5.0;
    let far: Vec<Vec2> = edge.iter().copied().filter(|p| (180.0..340.0).contains(&p.distance(from))).collect();
    let far = if far.is_empty() { *edge.last()? } else { far.iter().sum::<Vec2>() / far.len() as f32 };
    let along = (from - far).normalize_or(-inward);
    // The wave runs in over the reef at an angle to its edge, towards the channel and the land
    let over = { let side = Vec2::new(-along.y, along.x); if side.dot(east) > 0.0 { side } else { -side } };
    // (its end is where there is coral to break on: near the pass the reef is open, its edge deep)
    let from = (0..80)
        .map(|k| from - along * (k as f32 * 5.0))
        .find(|p| [12.0, 30.0, 50.0].iter().all(|d| { let q = *p + over * *d; -dem.ground(q.x, q.y) < 2.4 }))
        .unwrap_or(from);
    let way = (over * ANGLE.cos() + along * ANGLE.sin()).normalize();
    Some((from - along * REEF, along, way))
}

/// [`find`], worked out once.
pub fn find_once(dem: &tahiti::Dem) -> Option<(Vec2, Vec2, Vec2)> {
    static FOUND: std::sync::OnceLock<Option<(Vec2, Vec2, Vec2)>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| find(dem))
}

fn sheet() -> Mesh {
    const LONG: usize = 286;
    const ROUND: usize = 110;
    let (mut positions, mut normals, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..=LONG {
        // (finest where it breaks)
        let s = i as f32 / LONG as f32 * 2.0 - 0.62;
        let x = if s < 0.0 { -178.0 * (0.45 * s / 0.62 - 0.55 * (s / 0.62).powi(2)).abs() } else { 110.0 * (0.45 * s / 1.38 + 0.55 * (s / 1.38).powi(2)) };
        for k in 0..=ROUND {
            positions.push([x, k as f32 / ROUND as f32, 0.0]);
            normals.push([0.0f32, 1.0, 0.0]);
            uvs.push([0.0f32, 0.0]);
        }
    }
    for i in 0..LONG as u32 {
        for k in 0..ROUND as u32 {
            let (a, b) = (i * (ROUND as u32 + 1) + k, (i + 1) * (ROUND as u32 + 1) + k);
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

fn run(
    mut commands: Commands,
    time: Res<Time>,
    origin: Res<MapOrigin>,
    island: Option<Res<tahiti::Island>>,
    settings: Res<super::GameSettings>,
    mut wave: ResMut<HeroWave>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WaveMaterial>>,
    mut sheets: Query<(&Sheet, &MeshMaterial3d<WaveMaterial>, &mut Visibility, &mut Transform)>,
    cameras: Query<&Transform, (With<Camera3d>, Without<Sheet>)>,
    mut shifts: MessageReader<OriginShifted>,
    mut spray: Spray,
    mut life: ResMut<Life>,
) {
    let (Some(island), Ok(eye)) = (island, cameras.single()) else { return };
    let dt = time.delta_secs().min(0.05);
    let wave = &mut *wave;
    let shifted = shifts.read().map(|s| s.0).fold(Vec2::ZERO, |a, b| a + b);
    if wave.reef.is_none() {
        let Some(found) = find(&island.dem) else { return };
        info!("Wave: the reef's edge by the pass from {:.0} {:.0}, running {:.2} {:.2}; the wave runs {:.2} {:.2}.", found.0.x, found.0.y, found.1.x, found.1.y, found.2.x, found.2.y);
        wave.reef = Some(found);
        let mesh = meshes.add(sheet());
        for k in 0..WAVES {
            let material = materials.add(WaveMaterial {
                base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.12, reflectance: 0.5, diffuse_transmission: 0.4, double_sided: true, cull_mode: None, ..default() },
                extension: WaveWater { now: Vec4::ZERO, reef: Vec4::ZERO, way: Vec4::ZERO, last: Vec4::ZERO },
            });
            commands.spawn((Sheet(k), Mesh3d(mesh.clone()), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Hidden, bevy::camera::visibility::NoFrustumCulling, bevy::light::NotShadowCaster));
        }
        return;
    }
    let Some((start, along, way)) = wave.reef else { return };
    // (calm: the same waves, the sets further apart)
    let period = if settings.calm_passes { SETS * 1.8 } else { SETS };
    // `WAVE_AGE=seconds`: one wave held at that age, to look at
    let held = std::env::var("WAVE_AGE").ok().and_then(|v| v.parse::<f32>().ok());
    wave.clock = (wave.clock + dt) % period;
    if CALLED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        wave.clock = COMING - 2.0;
    }
    let middle = origin.render(Vec3::new(start.x + along.x * REEF * 0.6, 0.0, start.y + along.y * REEF * 0.6));
    let near = eye.translation.distance(middle) < 5000.0;
    let angle = ANGLE.sin();
    let ends = REEF * angle / SPEED;
    for (sheet, material, mut visible, mut t) in &mut sheets {
        let k = sheet.0;
        let before = wave.ages[k];
        let mut age = wave.clock - APART * k as f32 - COMING;
        if let Some(held) = held {
            age = if k == 0 { held } else { -100.0 };
        }
        wave.ages[k] = age;
        let there = super::smoothstep(-COMING, -1.0, age) * (1.0 - super::smoothstep(ends + 9.0, ends + 15.0, age));
        let on = near && there > 0.01;
        visible.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if !on {
            wave.roared[k] = false;
            continue;
        }
        t.translation = middle;
        let from = origin.render(Vec3::new(start.x, 0.0, start.y));
        // (no two the same height)
        let tall = env_or("WAVE_TALL", TALL) * [0.86, 1.0, 0.92][k % 3];
        if let Some(mut m) = materials.get_mut(&material.0) {
            m.extension.now = Vec4::new(age, tall, there, if (age - before).abs() < 0.2 { before } else { age });
            m.extension.reef = Vec4::new(from.x, from.z, along.x, along.y);
            m.extension.way = Vec4::new(way.x, way.y, SPEED, angle);
            m.extension.last = Vec4::new(from.x + shifted.x, from.z + shifted.y, REEF, from.y);
        }
        if age > 0.0 && !wave.roared[k] {
            wave.roared[k] = true;
            life.hear(ShotKind::Splash, 4.0, origin.map(middle));
        }
        throw(wave, &mut spray, &island.dem, &origin, eye.translation, (start, along, way), age, tall * there, ends, dt);
    }
}

/// The water a wave throws: off its lip, blown back over its shoulder by the wind off the land; up from
/// where the lip lands; the white it leaves on the reef.
fn throw(wave: &mut HeroWave, spray: &mut Spray, dem: &tahiti::Dem, origin: &MapOrigin, eye: Vec3, (start, along, way): (Vec2, Vec2, Vec2), age: f32, tall: f32, ends: f32, dt: f32) {
    if age < 0.2 || age > ends + 7.0 || tall < 1.0 {
        return;
    }
    let angle = ANGLE.sin();
    let crest = { let c = Vec2::new(way.y, -way.x); if c.dot(along) > 0.0 { c } else { -c } };
    let breaks = start + along * (age * SPEED / angle);
    let spent = (age * SPEED / angle - REEF).max(0.0) * angle;
    let off = origin.render(Vec3::new(breaks.x, 0.0, breaks.y)).distance(eye);
    let few = (1.0 - (off - 150.0) / 1200.0).clamp(0.12, 1.0);
    let forward = Vec3::new(way.x, 0.0, way.y);
    // A place on the wave: `past` metres past the reef's edge there, `ahead` of its crest, `up`
    let at = |past: f32, ahead: f32, up: f32| {
        let p = breaks - crest * ((past + spent) / angle) + way * ahead;
        origin.render(Vec3::new(p.x, up, p.y))
    };
    wave.carry += dt * 60.0;
    while wave.carry > 1.0 {
        wave.carry -= 1.0;
        // Off the lip, all along the part that is thrown
        for _ in 0..(26.0 * few) as usize {
            let past = -2.5 + 17.0 * spray.random();
            let thrown = ((past + 1.0) / 13.0).clamp(0.0, 1.0);
            let h = tall * (1.0 - 0.16 * super::smoothstep(4.0, 14.0, past));
            let place = at(past, h * 1.12 * thrown + 0.1, h - h * 0.94 * thrown * thrown + 0.15);
            let up = 2.0 + 2.6 * spray.random();
            spray.burst(place, 0.35, 4, forward * (SPEED * 0.35) + Vec3::Y * up, 1.5, 0.055, 1.2);
        }
        // The veil the wind off the land draws from the crest and trails behind it
        for _ in 0..(7.0 * few).ceil() as usize {
            // (thickest where the lip is thrown, thin along the shoulder)
            let past = -13.0 + 27.0 * spray.random().max(spray.random());
            let place = at(past, -0.4 - 1.4 * spray.random(), tall * (0.98 + 0.10 * spray.random()));
            let up = 1.6 + 2.6 * spray.random();
            let size = 1.5 + 2.2 * spray.random();
            spray.mist(place, 0.9, 1, forward * (SPEED * -0.15) + Vec3::Y * up, 1.0, size, 1.9);
        }
        // Where it lands: thrown up as high as it fell from
        for _ in 0..(20.0 * few) as usize {
            let past = 11.5 + 10.0 * spray.random();
            let place = at(past, tall * (1.05 + 0.55 * spray.random()), 0.5);
            let up = 4.0 + 7.5 * spray.random().powi(2);
            spray.burst(place, 0.7, 9, forward * (SPEED * 0.9) + Vec3::Y * up, 2.0, 0.085, 1.4);
        }
        for _ in 0..(4.0 * few).ceil() as usize {
            let past = 12.0 + 18.0 * spray.random();
            let place = at(past, tall * 0.8, 1.6);
            let up = 2.5 + 3.5 * spray.random();
            spray.mist(place, 1.2, 1, forward * (SPEED * 0.6) + Vec3::Y * up, 1.2, 2.8, 1.9);
        }
        // The white left behind, over the reef
        for _ in 0..(3.0 * few).ceil() as usize {
            let past = 16.0 + 60.0 * spray.random();
            let place = at(past, -tall * (0.5 + 1.8 * spray.random()), 0.0);
            let m = origin.map(place);
            if dem.ground(m.x, m.z) < -0.2 {
                let wide = 1.6 + 1.6 * spray.random();
                spray.foam(place, wide, 0.16);
            }
        }
    }
}

pub struct WavePlugin;

impl Plugin for WavePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<WaveMaterial>::default())
            .init_resource::<HeroWave>()
            .add_systems(Update, run.after(super::chase_camera).run_if(in_state(super::Screen::Playing)));
    }
}
