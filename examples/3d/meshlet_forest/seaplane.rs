//! The seaplane: a Grumman G-21A Goose to fly in free flight instead of the bird ("about fulfilling a
//! fantasy, not a pure fly simulator"). Its model is `assets/trade_wind/goose/goose.glb`, built by
//! `docs/trade_wind/goose.py` in Blender: the hull, wing, engines, floats and tail, and the cockpit
//! with its instruments; the parts that move are named nodes.
//!
//! It is flown as the bird is, from the same entity (`Bird`, whose transform it moves, and the
//! same chase camera, farther off): the stick sets a bank, held while held, the wings level when it
//! is let go, and a bank turns it; the stick's other axis pitches; the flap button (Cross, R1, Space)
//! opens the throttles and the brake (Circle, L1, Shift) closes them; the barrel rolls' (L2 and R2,
//! Q and E) are the rudder. It goes where its nose
//! points, faster with more throttle and downhill, slower uphill, and below some 30 m/s it sinks
//! and drops its nose. Wherever there is water it floats, taxis, takes off past some 30 m/s with
//! the stick back, and lands, any landing it can float from; onto land it does not: it starts
//! over at the spot the flight began from. The camera button puts the eye in the pilot's seat and
//! back out; there the right stick turns the head.
//!
//! `GAME_AIRCRAFT=seaplane` chooses it without the menu (tests); `SEAPLANE_VIEW=cockpit` starts in the
//! pilot's seat, `SEAPLANE_START=water` afloat under the spot.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// The model.
const GOOSE: &str = "trade_wind/goose/goose.glb";

/// The pilot's eye in the model's frame (`EYE` in `goose.py`: 0.38 m left of the middle, 2.18 m
/// aft of the bow, 1.60 m over the keel; the model's origin is 4.10 m aft and 1.40 m up).
const EYE: Vec3 = Vec3::new(-0.38, 0.20, -1.92);

/// The keel under the model's origin, metres, and how deep the hull floats at rest.
const KEEL: f32 = 1.40;
const DRAFT: f32 = 0.45;

/// Mass (kg), the engines' thrust at full throttle standing (N), and the air's drag (N per
/// (m/s)^2): some 85 m/s flat out level, 300 km/h, about the Goose's.
const MASS: f32 = 3600.0;
const THRUST: f32 = 10000.0;
/// Its drag in the air (N per (m/s)^2): with [`THRUST`]'s fall with speed, level flight at full
/// throttle settles at 323 km/h and at nine tenths (the cruise, where a flight begins) at 306,
/// the G-21's 201 and 191 mph.
const AIR_DRAG: f32 = 0.686;
/// The cruise's throttle and speed, where a flight in the air begins.
const CRUISE_THROTTLE: f32 = 0.9;
const CRUISE: f32 = 85.0;
/// Below this airspeed (m/s) the wing gives way.
const STALL: f32 = 29.0;

static SEAPLANE: AtomicBool = AtomicBool::new(false);

/// Whether free flight is flown in the seaplane.
pub fn chosen() -> bool {
    SEAPLANE.load(Ordering::Relaxed) || env_or("GAME_AIRCRAFT", String::new()) == "seaplane"
}

pub fn choose(on: bool) {
    SEAPLANE.store(on, Ordering::Relaxed);
}

/// A free flight in the seaplane is under way.
pub fn flying(flight: Res<Flight>) -> bool {
    aboard(&flight)
}

/// The same, for a system that has the flight at hand.
pub fn aboard(flight: &Flight) -> bool {
    chosen() && flight.active == Some(Mode::Free) && !flight.on_foot
}

/// ... and seen from the pilot's seat.
pub fn in_cockpit(flight: Res<Flight>, plane: Option<Res<Plane>>) -> bool {
    chosen() && flight.active == Some(Mode::Free) && !flight.on_foot && plane.is_some_and(|p| p.cockpit)
}

/// A free flight has just begun (`start_flight` says so): the seaplane takes it from there.
#[derive(Resource)]
pub struct NewFlight;

/// The model, a child of the bird's entity.
#[derive(Component)]
pub struct GooseModel;

/// The seaplane's state.
#[derive(Resource)]
pub struct Plane {
    /// The throttles' lever, 0 to 1, and the engines' turns a minute.
    pub throttle: f32,
    pub rpm: f32,
    /// Its velocity (render axes, m/s), its speed along its nose (kept apart: worked out again
    /// from the velocity, which has the sink in it, each frame took some off, and a climb out
    /// lost 11 m/s a second), and whether it floats.
    pub velocity: Vec3,
    pub airspeed: f32,
    pub on_water: bool,
    /// The controls as the surfaces have them: aileron, elevator, rudder (-1 to 1).
    pub surfaces: Vec3,
    /// The propellers' angle (radians).
    pub prop: f32,
    /// From the pilot's seat, and the head's turn there (yaw, pitch).
    pub cockpit: bool,
    pub look: Vec2,
    /// Where this flight began (render coordinates): a crash starts it again there.
    pub start: Transform,
    /// The bird's own camera scale, kept while the seaplane flies.
    pub bird_scale: Option<f32>,
    /// The sea under it (height, bows-up slope, right-side-up slope) last frame.
    pub bed: Vec3,
    /// Climb rate (m/s), for the instruments, smoothed.
    pub vario: f32,
    /// Seconds since it last touched the water hard (a spray's time).
    pub splash: f32,
    /// It came down onto the water this frame (how fast it was coming down, m/s), or left it.
    pub touched: Option<f32>,
    pub lifted: bool,
}

impl Default for Plane {
    fn default() -> Self {
        Self {
            throttle: CRUISE_THROTTLE,
            rpm: 650.0 + 1550.0 * CRUISE_THROTTLE,
            velocity: Vec3::ZERO,
            airspeed: 0.0,
            on_water: false,
            surfaces: Vec3::ZERO,
            prop: 0.0,
            cockpit: false,
            look: Vec2::ZERO,
            start: Transform::IDENTITY,
            bird_scale: None,
            bed: Vec3::ZERO,
            vario: 0.0,
            splash: 10.0,
            touched: None,
            lifted: false,
        }
    }
}

/// The model's moving parts, found by name once it has loaded: each with its rest transform.
#[derive(Resource, Default)]
pub struct GooseParts {
    found: bool,
    parts: Vec<(String, Entity, Transform)>,
}

pub struct SeaplanePlugin;

impl Plugin for SeaplanePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Plane>()
            .init_resource::<GooseParts>()
            .add_audio_source::<sounds::Engine>()
            .add_systems(Update, (begin, show, find_parts, shift).chain().run_if(in_state(Screen::Playing)))
            .add_systems(Update, engine_sound);
    }
}

/// The engines' sound (spawned with the first flight in the seaplane).
#[derive(Resource)]
struct EngineSound {
    rpm: sounds::Shared,
    volume: sounds::Shared,
    inside: sounds::Shared,
    synthesised: bool,
}

/// A new free flight in the seaplane: in the air where the bird would have been, at its cruise
/// (306 km/h, nine tenths of the throttle); the eye behind it.
fn begin(mut commands: Commands, new: Option<Res<NewFlight>>, flight: Res<Flight>, mut plane: ResMut<Plane>, mut birds: Query<&mut Transform, With<Bird>>) {
    if new.is_none() {
        return;
    }
    commands.remove_resource::<NewFlight>();
    if !(chosen() && flight.active == Some(Mode::Free) && !flight.on_foot) {
        return;
    }
    let Ok(mut t) = birds.single_mut() else { return };
    let keep = plane.bird_scale;
    // (`SEAPLANE_VIEW=cockpit`: from the pilot's seat from the start)
    let cockpit = plane.cockpit || env_or("SEAPLANE_VIEW", String::new()) == "cockpit";
    *plane = Plane { velocity: *t.forward() * CRUISE, airspeed: CRUISE, throttle: CRUISE_THROTTLE, rpm: 650.0 + 1550.0 * CRUISE_THROTTLE, start: *t, bird_scale: keep, cockpit, ..default() };
    // `SEAPLANE_START=water`: afloat under the spot, the engines idling, the nose level
    if env_or("SEAPLANE_START", String::new()) == "water" {
        let dir = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        t.look_to(dir, Vec3::Y);
        t.translation.y = KEEL - DRAFT;
        plane.on_water = true;
        plane.velocity = Vec3::ZERO;
        plane.airspeed = 0.0;
        plane.throttle = 0.15;
        plane.rpm = 900.0;
    }
}

/// The Goose in the bird's place while it flies, the bird in its own otherwise; the camera farther
/// off for it.
fn show(
    mut commands: Commands,
    server: Res<AssetServer>,
    flight: Res<Flight>,
    mut plane: ResMut<Plane>,
    scale: Option<ResMut<CameraScale>>,
    birds: Query<Entity, With<Bird>>,
    mut models: Query<&mut Visibility, (With<GooseModel>, Without<RiggedBird>)>,
    mut rigged: Query<&mut Visibility, (With<RiggedBird>, Without<GooseModel>)>,
) {
    let on = chosen() && flight.active == Some(Mode::Free) && !flight.on_foot;
    if on && models.is_empty() {
        let Ok(bird) = birds.single() else { return };
        commands.spawn((
            GooseModel,
            WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(GOOSE))),
            Transform::IDENTITY,
            Visibility::Inherited,
            ChildOf(bird),
        ));
    }
    for mut v in &mut models {
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
    for mut v in &mut rigged {
        v.set_if_neq(if on { Visibility::Hidden } else { Visibility::Inherited });
    }
    if let Some(mut scale) = scale {
        if on && plane.bird_scale.is_none() {
            plane.bird_scale = Some(scale.0);
            // (the chase camera's distances are a bird's, 2.8 m behind her at her own scale of
            // 0.21: some 28 m behind a fifteen-metre wing)
            scale.0 = 2.6;
        } else if !on && let Some(s) = plane.bird_scale.take() {
            scale.0 = s;
        }
    }
}

/// Finds the model's moving parts once its scene is in.
fn find_parts(mut parts: ResMut<GooseParts>, models: Query<Entity, With<GooseModel>>, children: Query<&Children>, names: Query<(&Name, &Transform), With<Children>>) {
    if parts.found {
        return;
    }
    let Ok(model) = models.single() else { return };
    let mut found = Vec::new();
    for e in children.iter_descendants(model) {
        if let Ok((name, t)) = names.get(e) {
            let n = name.as_str();
            // (the nodes only, which have their meshes as children: the meshes bear the same names)
            if n.starts_with("prop_") || n.starts_with("aileron_") || n == "elevator" || n == "rudder" || n.starts_with("needle_")
                || n.starts_with("yoke_") || n.starts_with("lever_") || n == "attitude_ball" || n == "heading_card"
            {
                found.push((n.to_string(), e, *t));
            }
        }
    }
    if found.len() >= 8 {
        info!("Seaplane: {} moving parts found in the model.", found.len());
        parts.parts = found;
        parts.found = true;
    }
}

/// The start spot moves with the origin.
fn shift(mut shifted: MessageReader<OriginShifted>, mut plane: ResMut<Plane>) {
    for OriginShifted(d) in shifted.read() {
        plane.start.translation -= Vec3::new(d.x, 0.0, d.y);
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The flight: in the air, on the water, between the two.
#[allow(clippy::too_many_arguments)]
pub fn fly(
    time: Res<Time>,
    controls: Res<Controls>,
    settings: Res<GameSettings>,
    mut plane: ResMut<Plane>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    (swell, level): (Res<journey_air::Swell>, Res<afloat::SeaLevel>),
    mut birds: Query<(&mut Bird, &mut Transform)>,
) {
    let Ok((mut bird, mut t)) = birds.single_mut() else { return };
    let plane = &mut *plane;
    let dt = time.delta_secs().clamp(1e-4, 0.05);
    let land = island.as_ref().map(|i| Land::new(i, &origin));
    let dem = island.as_ref().map(|i| &*i.dem);

    // The camera button: the pilot's seat, or behind
    if controls.camera {
        plane.cockpit = !plane.cockpit;
        plane.look = Vec2::ZERO;
    }
    // Throttles: the flap button opens them (Cross, R1, Space), the brake closes them (Circle, L1,
    // Shift), a second and a half end to end. (Not the triggers: in free flight they are the barrel
    // rolls', the rudder here; on both, right rudder opened the throttles)
    let up = controls.flap;
    let down = controls.brake;
    plane.throttle = (plane.throttle + (up - down) * 0.6 * dt).clamp(0.0, 1.0);
    // `SEAPLANE_AUTO=takeoff`: a pilot for tests, from the water (with `SEAPLANE_START=water`):
    // the throttles open, the nose comes up past 31 m/s, it climbs out to 120 m and levels
    let auto = env_or("SEAPLANE_AUTO", String::new());
    let mut auto_stick: Option<Vec2> = None;
    if auto == "land" {
        // down at 2.5 m/s on a third of the throttle, flaring over the last few metres
        plane.throttle = (plane.throttle - 0.3 * dt).max(0.3);
        if !plane.on_water {
            let height = t.translation.y - KEEL - plane.bed.x;
            let want = if height < 5.0 { -1.0 } else { -2.5 };
            let pull = ((want - plane.velocity.y) * 0.25).clamp(-0.5, 0.5);
            auto_stick = Some(Vec2::new(0.0, -pull * if settings.invert_pitch { -1.0 } else { 1.0 }));
        } else {
            plane.throttle = 0.0;
            auto_stick = Some(Vec2::ZERO);
        }
    }
    if auto == "taxi" {
        plane.throttle = 0.32;
        auto_stick = Some(Vec2::ZERO);
    }
    if auto == "takeoff" {
        plane.throttle = (plane.throttle + 0.5 * dt).min(1.0);
        let speed = plane.velocity.length();
        let height = t.translation.y - KEEL;
        let climb = t.forward().y;
        let pull = if plane.on_water { if speed > STALL + 2.0 { 0.6 } else { 0.0 } } else if height < 120.0 { ((0.16 - climb) * 4.0).clamp(-0.6, 0.6) } else { (-climb * 4.0).clamp(-0.5, 0.5) };
        // (the stick's y is pushed for nose down)
        auto_stick = Some(Vec2::new(0.0, -pull * if settings.invert_pitch { -1.0 } else { 1.0 }));
    }
    let target_rpm = 650.0 + 1550.0 * plane.throttle;
    plane.rpm += (target_rpm - plane.rpm) * (1.0 - (-dt / 0.9).exp());
    plane.prop = (plane.prop + plane.rpm / 60.0 * TAU * dt) % TAU;

    let stick = auto_stick.unwrap_or(controls.stick);
    let pitch_in = stick.y * if settings.invert_pitch { 1.0 } else { -1.0 };
    let roll_in = stick.x;
    // (the barrel rolls' buttons, held: `roll_left` and `roll_right` are their presses alone)
    let rudder_in = (controls.held[1] as u8 as f32) - (controls.held[0] as u8 as f32);
    // (the surfaces follow the controls in a tenth of a second)
    let k = 1.0 - (-dt / 0.1).exp();
    plane.surfaces += (Vec3::new(roll_in, pitch_in, rudder_in) - plane.surfaces) * k;

    let forward = *t.forward();
    let speed = plane.airspeed.max(0.0);
    let here = Vec2::new(t.translation.x, t.translation.z);
    let map_here = here + origin.offset;
    let heading = forward.xz().normalize_or(Vec2::NEG_Y);
    let ground = land.map_or(-50.0, |l| l.ground(here.x, here.y));
    // The sea under the hull: its height and slopes (the waves the bird's sea readings have)
    let bed = level.bed(&swell, dem, map_here, heading, 4.5, 0.8);
    plane.bed = bed;
    let water = bed.x;
    let over_water = ground < water - 0.3;
    // Thrust falls off as the propellers' bite does with speed
    // (and grows slowly off idle: a little throttle taxis, it does not fly)
    let thrust = THRUST * ((plane.rpm - 600.0) / 1600.0).clamp(0.0, 1.0).powf(1.5) * (1.0 - 0.45 * (speed / 90.0).min(1.0));

    if plane.on_water {
        // Afloat: the water's drag, a hump up to some 15 m/s, then on the step it planes
        let hump = smooth(3.0, 10.0, speed) * (1.0 - smooth(13.0, 21.0, speed));
        let water_drag = 45.0 * speed + 25.0 * speed * hump + 1.9 * speed * speed;
        let accel = (thrust - water_drag - AIR_DRAG * speed * speed) / MASS;
        let new_speed = (speed + accel * dt).max(0.0);
        // Steering: the stick and the rudder, more of it slow (water rudder, one engine against the other)
        let steer = (roll_in * 0.35 + rudder_in * 0.25) * (0.4 + 0.6 * (1.0 - smooth(10.0, 30.0, speed)));
        t.rotate_y(-steer * dt);
        // Attitude: the bows up on the hump, level on the step; the stick lifts the nose; the waves
        let planing = smooth(10.0, 22.0, speed);
        let hump_pitch = 0.09 * smooth(3.0, 9.0, speed) * (1.0 - planing);
        let pull = pitch_in.max(0.0) * 0.14 * smooth(15.0, 28.0, speed);
        let pitch = hump_pitch + 0.03 * planing + pull + bed.y.atan() * 0.8;
        let roll = (bed.z.atan() * 0.6).clamp(-0.12, 0.12);
        let yaw_dir = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        let level_rot = Transform::IDENTITY.looking_to(yaw_dir, Vec3::Y).rotation;
        let want = level_rot * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(-roll);
        t.rotation = t.rotation.slerp(want, 1.0 - (-dt * 6.0).exp());
        // Height: floating at rest, rising onto the step as it gathers speed
        let float_y = water + KEEL - DRAFT + 0.38 * planing;
        t.translation.y += (float_y - t.translation.y) * (1.0 - (-dt * 8.0).exp());
        let dir = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        plane.velocity = dir * new_speed;
        plane.airspeed = new_speed;
        t.translation += plane.velocity * dt;
        // Aground: it stops (a beach, a reef's sand)
        if let Some(l) = land {
            let bow = t.translation + dir * 5.0;
            if l.ground(bow.x, bow.z) > water - 0.6 {
                plane.velocity *= 0.2;
                plane.airspeed *= 0.2;
                t.translation -= dir * new_speed * dt;
            }
        }
        // Off: fast enough and the stick back, or very fast with the throttles open (a landing,
        // throttles back, runs on along the water)
        if new_speed > STALL + 1.0 && (pitch_in > 0.25 || (new_speed > STALL + 8.0 && plane.throttle > 0.6)) {
            plane.on_water = false;
            plane.lifted = true;
            plane.velocity += Vec3::Y * 1.5;
        }
        plane.splash += dt;
    } else {
        // In the air: the stick sets a bank (up to 60 degrees), held while held; let go, the wings
        // level; the bank turns it as it would a real one
        let authority = smooth(10.0, 35.0, speed);
        let bank_now = (-t.right().y).clamp(-1.0, 1.0).asin();
        let roll_rate = ((roll_in * 1.05 - bank_now) * 2.2).clamp(-1.6, 1.6) * authority.max(0.3);
        let lift = smooth(STALL * 0.75, STALL * 1.1, speed);
        let mut pitch_rate = pitch_in * 0.75 * authority;
        // stalled, the nose drops
        pitch_rate -= (1.0 - lift) * 0.5 * (forward.y + 0.35).max(0.0);
        let turn = 9.81 * bank_now.tan().clamp(-2.0, 2.0) / speed.max(20.0) + rudder_in * 0.18 * authority;
        t.rotate_local_x(pitch_rate * dt);
        t.rotate_local_z(-roll_rate * dt);
        t.rotate_y(-turn * dt);
        // Speed: thrust against drag, gravity along the path
        let f = *t.forward();
        let accel = (thrust - AIR_DRAG * speed * speed) / MASS - 9.81 * f.y;
        // (and in a dive no faster than some 400 km/h)
        let new_speed = (speed + accel * dt).clamp(0.0, 110.0);
        // where it points, and a sink as the wing gives way
        let sink_target = (1.0 - lift) * 14.0;
        let sink_now = (f.y * plane.airspeed - plane.velocity.y).max(0.0);
        let sink = sink_now + (sink_target - sink_now) * (1.0 - (-dt * 1.5).exp());
        plane.airspeed = new_speed;
        plane.velocity = f * new_speed - Vec3::Y * sink;
        t.translation += plane.velocity * dt;
        // Down on the water: touch and float, however it came (a hard one throws spray); not while
        // it is climbing away from it
        let keel = t.translation.y - KEEL;
        if over_water && keel < water + 0.05 && plane.velocity.y < 0.5 {
            plane.on_water = true;
            plane.touched = Some(-plane.velocity.y);
            if plane.velocity.y < -3.5 || bank_now.abs() > 0.3 {
                plane.velocity *= 0.55;
                plane.airspeed *= 0.55;
                plane.splash = 0.0;
            }
            // level it onto the water
            let dir = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
            t.look_to(dir, Vec3::Y);
        }
        // Onto land (or trees): it starts over where the flight began
        if let Some(l) = land {
            let canopy = l.canopy_height(t.translation.x, t.translation.z).max(0.0);
            let top = ground + canopy;
            if !over_water && keel < top {
                *t = plane.start;
                plane.velocity = *t.forward() * CRUISE;
                plane.airspeed = CRUISE;
                plane.throttle = CRUISE_THROTTLE;
            }
        }
    }
    plane.vario += (plane.velocity.y - plane.vario) * (1.0 - (-dt * 2.0).exp());
    bird.speed = plane.velocity.length();
    // `SEAPLANE_LOG=1`: how it goes, once a second
    if std::env::var_os("SEAPLANE_LOG").is_some() && (time.elapsed_secs() - dt).floor() != time.elapsed_secs().floor() {
        info!(
            "Seaplane: {:5.1} m/s, keel {:6.1} m over the water, climbing {:5.1} m/s, pitch {:5.1} deg, throttle {:.2}, {:4.0} rpm, {}",
            plane.velocity.length(),
            t.translation.y - KEEL - water,
            plane.velocity.y,
            t.forward().y.asin().to_degrees(),
            plane.throttle,
            plane.rpm,
            if plane.on_water { "afloat" } else { "flying" }
        );
    }
}

/// What it does to the water: the hull presses on it from the bows to the step (the wake's wedge
/// behind it), its bows throw spray out to either side, most on the hump, less once it is up on the
/// step; foam behind the step; a splash where it comes down, a bigger one when it comes down hard.
pub fn wake(
    time: Res<Time>,
    mut plane: ResMut<Plane>,
    ripples: Option<ResMut<bevy_fft::ripples::Ripples>>,
    mut spray: afloat::Spray,
    birds: Query<&Transform, With<Bird>>,
) {
    let Ok(t) = birds.single() else { return };
    let dt = time.delta_secs().clamp(1e-4, 0.05);
    let water = plane.bed.x;
    let (forward, right) = (t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z), t.right().with_y(0.0).normalize_or(Vec3::X));
    let speed = plane.airspeed;
    // (points on the hull at the water: `s` metres aft of the bow, `x` to the right)
    let at = |s: f32, x: f32| t.translation.with_y(water) + forward * (4.10 - s) + right * x;
    if let Some(down) = plane.touched.take() {
        let hard = (down / 4.0).clamp(0.3, 2.5);
        spray.splash(at(4.6, 0.0) + Vec3::Y * 0.05, 1.5 + 2.5 * hard, plane.velocity * 0.6);
        for x in [-0.9, 0.9] {
            spray.burst(at(3.0, x), 0.6, (60.0 * hard) as usize, right * x.signum() * 4.0 + Vec3::Y * 3.0 * hard + forward * speed * 0.4, 2.0, 0.035, 1.3);
        }
    }
    if std::mem::take(&mut plane.lifted) {
        for x in [-0.8, 0.8] {
            spray.burst(at(5.3, x), 0.5, 40, right * x.signum() * 2.5 + Vec3::Y * 2.0 + forward * speed * 0.3, 1.5, 0.03, 1.0);
        }
    }
    if !plane.on_water {
        return;
    }
    // The hull pressing on the water, its draft less as it rises onto the step
    let planing = smooth(10.0, 22.0, speed);
    if let Some(mut ripples) = ripples {
        let head = 0.32 - 0.2 * planing;
        for k in 0..6 {
            let s = 0.9 + k as f32 * (4.4 / 5.0) + 1.2 * planing;
            let p = at(s, 0.0);
            ripples.pushes.push(bevy_fft::ripples::RipplePush { at: p.xz(), from: (p - plane.velocity * dt).xz(), radius: 0.85, head });
        }
    }
    if speed < 4.0 {
        return;
    }
    // Spray off the bows: a sheet out and up either side, left behind as it goes
    let hump = smooth(4.0, 11.0, speed) * (1.0 - 0.6 * smooth(16.0, 28.0, speed));
    // (a sheet of drops some centimetres across seen from 30 m back, and a veil of mist over it)
    let n = (hump * 5000.0 * dt).round() as usize + 2;
    let s_spray = 1.4 + 2.4 * planing;
    for x in [-1.0f32, 1.0] {
        let from = at(s_spray, x * 0.78) + Vec3::Y * 0.05;
        let out = right * x * (2.5 + 0.18 * speed) + Vec3::Y * (1.6 + 0.12 * speed * hump) + forward * speed * 0.55;
        spray.burst(from, 0.5, n, out, 1.4 + 0.05 * speed, 0.07, 0.9 + 0.5 * hump);
        spray.mist(from + Vec3::Y * 0.3, 0.8, (hump * 400.0 * dt).round() as usize + 1, out * 0.6, 1.2, 0.9, 1.4);
    }
    // White water behind the step
    if spray.random() < (speed / 8.0).min(1.0) * dt * 30.0 {
        spray.foam(at(6.0 + 1.5 * planing, 0.0), 1.2 + 0.04 * speed, 0.6);
    }
}

/// From the pilot's seat: the eye fixed in the cockpit, turned by the right stick, a wider view.
pub fn cockpit_camera(
    time: Res<Time>,
    controls: Res<Controls>,
    mut plane: ResMut<Plane>,
    birds: Query<&Transform, (With<Bird>, Without<Camera3d>)>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    let (Ok(b), Ok((mut c, mut projection))) = (birds.single(), cameras.single_mut()) else { return };
    let dt = time.delta_secs().min(0.05);
    // The head turns while the stick is held, and comes back ahead when it is let go
    let look = controls.look;
    if look.length() > 0.15 {
        plane.look += Vec2::new(-look.x, look.y) * 1.8 * dt;
    } else {
        plane.look *= (-dt * 2.5).exp();
    }
    plane.look = plane.look.clamp(Vec2::new(-2.4, -0.9), Vec2::new(2.4, 0.7));
    let eye = b.transform_point(EYE);
    // (a little down by default: the instruments' top row in view, the horizon well up)
    let head = b.rotation * Quat::from_rotation_y(plane.look.x) * Quat::from_rotation_x(plane.look.y - 0.13);
    *c = Transform::from_translation(eye).with_rotation(head);
    if let Projection::Perspective(p) = projection.as_mut() {
        p.fov = 68f32.to_radians();
        p.near = 0.05;
    }
}

/// The model's parts: the propellers turning, the surfaces as the controls have them, the levers,
/// the wheels in the cockpit and the instruments.
pub fn animate(
    plane: Res<Plane>,
    parts: Res<GooseParts>,
    origin: Res<MapOrigin>,
    birds: Query<&Transform, (With<Bird>, Without<GooseModel>)>,
    mut nodes: Query<(&mut Transform, &mut Visibility), (Without<Bird>, Without<Camera3d>)>,
) {
    if !parts.found {
        return;
    }
    let Ok(b) = birds.single() else { return };
    let f = *b.forward();
    let speed_kt = plane.velocity.length() * 1.944;
    let alt_ft = (b.translation.y - KEEL + 0.0 * origin.offset.x).max(0.0) * 3.281;
    let vsi_fpm = plane.vario * 196.85;
    let heading = f.x.atan2(-f.z);
    let pitch = f.y.clamp(-1.0, 1.0).asin();
    let bank = (-b.right().y).clamp(-1.0, 1.0).asin();
    let turns = |a: f32| -a * TAU;
    for (name, e, rest) in &parts.parts {
        let Ok((mut t, mut v)) = nodes.get_mut(*e) else { continue };
        let n = name.as_str();
        // (the needles turn about their dial's normal: the node's own y; clockwise as seen)
        let needle = |a: f32| rest.rotation * Quat::from_rotation_y(turns(a));
        let rotation = match n {
            "prop_left" | "prop_right" | "prop_disc_left" | "prop_disc_right" => rest.rotation * Quat::from_rotation_z(if n.ends_with("left") { plane.prop } else { -plane.prop }),
            "aileron_left" => rest.rotation * Quat::from_rotation_x(plane.surfaces.x * 0.3),
            "aileron_right" => rest.rotation * Quat::from_rotation_x(-plane.surfaces.x * 0.3),
            "elevator" => rest.rotation * Quat::from_rotation_x(-plane.surfaces.y * 0.35),
            "rudder" => rest.rotation * Quat::from_rotation_y(plane.surfaces.z * 0.4),
            "needle_airspeed" | "needle_airspeed2" => needle(-0.42 + 0.84 * ((speed_kt - 40.0) / 180.0).clamp(0.0, 1.0)),
            "needle_altimeter" | "needle_altimeter2" => needle((alt_ft / 1000.0).fract()),
            "needle_altimeter_short" | "needle_altimeter2_short" => needle((alt_ft / 10000.0).fract()),
            "needle_vsi" | "needle_vsi2" => needle((vsi_fpm / 2000.0).clamp(-1.0, 1.0) * 0.35),
            "needle_rpm_left" | "needle_rpm_right" => needle(-0.38 + 0.76 * (plane.rpm / 3000.0).clamp(0.0, 1.0)),
            "needle_mp" | "needle_mp_2" => needle(-0.38 + 0.76 * ((15.0 + 20.0 * plane.throttle - 10.0) / 50.0)),
            "needle_turn" => needle((bank * 0.5).clamp(-0.2, 0.2)),
            "needle_fuel" => needle(0.12),
            "needle_clock" => needle(0.0),
            "needle_clock_short" => needle(if journey::free_midday() { 2.0 / 12.0 } else { 6.2 / 12.0 }),
            "heading_card" => rest.rotation * Quat::from_rotation_y(heading),
            "attitude_ball" => rest.rotation * Quat::from_rotation_y(bank) * Quat::from_rotation_x(-pitch),
            "yoke_left" | "yoke_right" => rest.rotation * Quat::from_rotation_y(-plane.surfaces.x * 0.8),
            "lever_throttle_left" | "lever_throttle_right" => rest.rotation * Quat::from_rotation_x(-0.45 + 0.9 * plane.throttle),
            "lever_prop_left" | "lever_prop_right" | "lever_mixture_left" | "lever_mixture_right" => rest.rotation * Quat::from_rotation_x(0.35),
            other if other.starts_with("needle_") => needle(0.05),
            _ => rest.rotation,
        };
        t.rotation = rotation;
        // The blades while they can be seen turning; a blurred disc when they cannot
        if n.starts_with("prop_disc_") {
            v.set_if_neq(if plane.rpm > 450.0 { Visibility::Inherited } else { Visibility::Hidden });
        } else if n == "prop_left" || n == "prop_right" {
            v.set_if_neq(if plane.rpm > 450.0 { Visibility::Hidden } else { Visibility::Inherited });
        }
        if n.starts_with("yoke_") {
            // pulled back and pushed forward along its column
            t.translation = rest.translation + rest.rotation * Vec3::Y * (-plane.surfaces.y * 0.06);
        }
    }
}

/// The engines heard: recorded radials (`recordings::Engines`) when their loops are there, the
/// synthesised ones (`sounds::Engine`) when not; from the pilot's seat, the cabin's drone. The
/// air past it is the bird's wind, at the plane's airspeed (`apply_settings` sets its level).
fn engine_sound(
    mut commands: Commands,
    flight: Res<Flight>,
    settings: Res<GameSettings>,
    plane: Res<Plane>,
    state: Res<State<Screen>>,
    sound: Option<Res<EngineSound>>,
    clips: Res<recordings::Clips>,
    mut sources: ResMut<Assets<sounds::Engine>>,
    mut recorded: ResMut<Assets<recordings::Engines>>,
    winds: Option<Res<Sounds>>,
) {
    let on = aboard(&flight) && *state.get() == Screen::Playing;
    if on && let Some(w) = winds {
        w.wind_speed.set(plane.airspeed);
    }
    let Some(sound) = sound else {
        // (the choice waits for the loops' decoding, a second or two after the start)
        if on && clips.decoded() {
            let (rpm, volume, inside) = (sounds::Shared::new(plane.rpm), sounds::Shared::new(0.0), sounds::Shared::new(0.0));
            let synthesised = !clips.have(&recordings::ENGINE_LOOPS);
            // (endless: played once, not looped, see `sounds`)
            if synthesised {
                commands.spawn((AudioPlayer(sources.add(sounds::Engine { rpm: rpm.clone(), volume: volume.clone(), inside: inside.clone() })), PlaybackSettings::ONCE));
            } else {
                commands.spawn((AudioPlayer(recorded.add(recordings::Engines::new(&clips, rpm.clone(), inside.clone(), volume.clone()))), PlaybackSettings::ONCE));
            }
            commands.insert_resource(EngineSound { rpm, volume, inside, synthesised });
        }
        return;
    };
    // (the synthesised engines stop at rpm 0; the recorded keep their pitch and fall silent)
    sound.rpm.set(if on || !sound.synthesised { plane.rpm } else { 0.0 });
    let level = if sound.synthesised { 0.75 } else { 1.0 };
    sound.volume.set(if on { level * settings.sfx_level as f32 / 10.0 } else { 0.0 });
    sound.inside.set(if plane.cockpit { 1.0 } else { 0.0 });
}
