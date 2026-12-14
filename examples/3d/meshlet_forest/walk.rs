//! On foot: the island through a walker's eyes, to look at it from near and go about in its forest.
//!
//! It is free flight with nobody in the air (`Flight::on_foot`): the same sky, hour, sea and sounds. The bird is
//! hidden and kept where the walker is, for all that goes by her place.
//!
//! The left stick or WASD walks, the right stick or the mouse looks, a trigger, a shoulder button or Shift runs, Cross
//! or Space jumps. Deep water is swum. Square or F sets one down from a flight, under the bird, and takes one back
//! into the air. `GAME_START=walk`: straight onto the first beach; `GAME_POSE` there, if it says where.

use super::*;
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

/// The eye over the feet, and how much of a walker the water may cover before he swims, in metres.
const EYE: f32 = 1.7;
const WADE: f32 = 1.3;
/// Metres a second: a brisk walk, and a run. (An island is large: both are a little more than life)
const WALK: f32 = 2.6;
const RUN: f32 = 7.5;
/// Rise over run that can be climbed. Steeper than that one goes along it, not up.
const CLIMB: f32 = 1.7;

#[derive(Resource, Default)]
pub(super) struct Walker {
    /// Where the feet are (render coordinates), how fast they go over the ground and up or down.
    feet: Vec3,
    pace: Vec2,
    fall: f32,
    aloft: bool,
    /// Where he looks: 0 north, clockwise, and up (radians).
    yaw: f32,
    pitch: f32,
    /// Where in a stride he is, radians.
    stride: f32,
    jump_held: bool,
    /// The view he comes down from out of a flight: from where, how far on the way (0 to 1), how long it takes.
    down: Option<(Transform, f32, f32)>,
}

impl Walker {
    pub(super) fn stand(&mut self, at: &Transform, down_from: Option<Transform>) {
        let way = at.forward();
        *self = Self {
            feet: at.translation,
            yaw: way.x.atan2(-way.z),
            down: down_from.map(|from| (from, 0.0, (1.0 + from.translation.distance(at.translation) / 120.0).min(3.5))),
            ..default()
        };
    }

    fn facing(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub(super) fn view(&self) -> Transform {
        Transform::from_translation(self.feet + Vec3::Y * EYE).with_rotation(Quat::from_rotation_y(-self.yaw) * Quat::from_rotation_x(self.pitch))
    }
}

/// Where a walk begins: on the beach nearest to a point of the map, on dry sand clear of trees, looking along the
/// shore with the water on one side and the trees on the other, towards `to` rather than away from it. (Map coordinates)
pub(super) fn on_the_beach(dem: &tahiti::Dem, near: Vec2, to: Vec2) -> Option<Transform> {
    let land = Land { dem, o: Vec2::ZERO };
    let dry = |p: Vec2| landable(land, p.x, p.y) && dem.ground(p.x, p.y) > 0.8 && dem.sand(p.x, p.y) > 0.8;
    let at = (1..600).find_map(|k| {
        let ring = k as f32 * 8.0;
        let n = 12 + k;
        (0..n).map(|i| near + Vec2::from_angle(i as f32 / n as f32 * TAU) * ring).find(|p| dry(*p))
    })?;
    let d = |q: Vec2| dem.inland_distance(q.x, q.y) - dem.coast_distance(q.x, q.y);
    let inland = Vec2::new(d(at + Vec2::X * 15.0) - d(at - Vec2::X * 15.0), d(at + Vec2::Y * 15.0) - d(at - Vec2::Y * 15.0)).normalize_or(Vec2::X);
    let along = Vec2::new(-inland.y, inland.x);
    let along = if along.dot(to - at) < 0.0 { -along } else { along };
    let look = (along + inland * 0.15).normalize();
    Some(Transform::from_xyz(at.x, dem.ground(at.x, at.y), at.y).looking_to(Vec3::new(look.x, 0.0, look.y), Vec3::Y))
}

pub(super) fn on_foot(flight: Res<Flight>) -> bool {
    flight.on_foot
}

/// Down from a flight to stand under the bird, and from there back into the air.
pub(super) fn up_or_down(
    controls: Res<Controls>,
    photo: Res<interface::PhotoMode>,
    mut flight: ResMut<Flight>,
    mut walker: ResMut<Walker>,
    mut chase: ResMut<chase::Chase>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    mut birds: Query<(&mut Bird, &mut Transform, &mut Visibility), Without<Camera3d>>,
    cameras: Query<&Transform, With<Camera3d>>,
) {
    if flight.active != Some(Mode::Free) || !controls.act || photo.on {
        return;
    }
    let (Some(island), Ok((mut bird, mut t, mut visible)), Ok(eye)) = (island, birds.single_mut(), cameras.single()) else { return };
    let land = Land::new(&island, &origin);
    if flight.on_foot {
        // (over the crowns, if she sets off under them)
        let p = walker.feet;
        let level = walker.facing();
        let over = (p.y + 2.5).max(if land.ground(p.x, p.z) > 0.0 { land.crowns(p.x, p.z) + 2.0 } else { 2.0 });
        *t = Transform::from_translation(p.with_y(over)).looking_to(level + Vec3::Y * 0.3, Vec3::Y);
        *bird = Bird::new(16.0, 1.0);
        *visible = Visibility::Inherited;
        *chase = default();
        flight.on_foot = false;
    } else {
        let p = t.translation;
        let level = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        let at = Transform::from_translation(p.with_y(land.ground(p.x, p.z).max(-WADE))).looking_to(level, Vec3::Y);
        walker.stand(&at, Some(*eye));
        *visible = Visibility::Hidden;
        flight.on_foot = true;
    }
}

pub(super) fn walk(
    time: Res<Time>,
    controls: Res<Controls>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<AccumulatedMouseMotion>,
    settings: Res<GameSettings>,
    photo: Res<interface::PhotoMode>,
    island: Option<Res<tahiti::Island>>,
    forest: Option<Res<tahiti::Forest>>,
    origin: Res<MapOrigin>,
    (swell, water): (Res<journey_air::Swell>, Res<afloat::SeaLevel>),
    mut walker: ResMut<Walker>,
    mut air: ResMut<Air>,
    sounds: Res<Sounds>,
    mut birds: Query<(&mut Bird, &mut Transform, &mut Visibility), Without<Camera3d>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
    mut shifted: MessageReader<OriginShifted>,
) {
    let w = &mut *walker;
    for OriginShifted(delta) in shifted.read() {
        let delta = Vec3::new(delta.x, 0.0, delta.y);
        w.feet -= delta;
        if let Some((from, ..)) = &mut w.down {
            from.translation -= delta;
        }
    }
    let (Some(island), Ok((mut bird, mut b, mut visible)), Ok((mut c, mut projection))) = (island, birds.single_mut(), cameras.single_mut()) else {
        return;
    };
    // (the photo mode has the camera)
    if photo.on {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let land = Land::new(&island, &origin);
    let ground = |p: Vec2| land.ground(p.x, p.y);

    // Looking about: the stick gently round its middle, the mouse as it goes
    let look = controls.look * (0.35 + 0.65 * controls.look.length().min(1.0));
    w.yaw = (w.yaw + look.x * 2.7 * dt + mouse.delta.x * 0.0022).rem_euclid(TAU);
    w.pitch = (w.pitch + look.y * 1.9 * dt - mouse.delta.y * 0.0022).clamp(-1.45, 1.45);

    // The water: over the knees it slows him, deep enough it carries him
    let here = w.feet.xz();
    let g = ground(here);
    let level = if g < 0.0 { water.height(&swell, Some(&island.dem), here + origin.offset) } else { f32::MIN };
    let depth = (level - g).max(0.0);
    let swims = depth > WADE;

    // Where he wants to go, and what the slope leaves of it
    let pad = |button: interface::Pad| controls.pad[button as usize] > 0.4;
    let runs = [interface::Pad::L1, interface::Pad::R1, interface::Pad::L2, interface::Pad::R2].into_iter().any(pad) || interface::key_down(&keys, KeyCode::ShiftLeft);
    let facing = w.facing().xz();
    let aside = Vec2::new(-facing.y, facing.x);
    let mut wish = (facing * controls.stick.y + aside * controls.stick.x).clamp_length_max(1.0);
    let reach = 0.6;
    let uphill = Vec2::new(ground(here + Vec2::X * reach) - ground(here - Vec2::X * reach), ground(here + Vec2::Y * reach) - ground(here - Vec2::Y * reach)) / (2.0 * reach);
    let steep = uphill.length();
    if steep > CLIMB && !swims {
        let up = uphill / steep;
        wish -= up * wish.dot(up).max(0.0);
    }
    let rise = uphill.dot(wish.normalize_or_zero());
    let speed = if swims {
        if runs { 2.6 } else { 1.5 }
    } else {
        // (as far along the ground as on the flat, less for the climb)
        (if runs { RUN } else { WALK }) * (1.0 - 0.6 * (depth / WADE)) / ((1.0 + rise * rise).sqrt() * (1.0 + 0.8 * rise.max(0.0)))
    };
    let grip = if w.aloft { 1.5 } else if swims { 3.0 } else { 10.0 };
    w.pace += (wish * speed - w.pace) * (1.0 - (-grip * dt).exp());
    // (a wall lets nobody stand on it)
    if steep > CLIMB + 0.5 && !swims && !w.aloft {
        w.pace -= uphill / steep * (steep - CLIMB - 0.5).min(2.0) * 9.0 * dt;
    }
    let mut to = here + w.pace * dt;

    // Trunks stand in his way. (What is thinner than a wrist does not, nor do shrubs and ferns)
    if let Some(trees) = forest.as_ref().and_then(|f| f.standing(to + origin.offset - 3.0, to + origin.offset + 3.0, false, to + origin.offset)) {
        let on_map = to + origin.offset;
        for (kind, stands) in &trees {
            let Some(kind) = forest.as_ref().and_then(|f| f.kinds.get(*kind)) else { continue };
            let thick = match kind.grown.map(|grown| grown.sort) {
                _ if kind.palm => 0.17,
                Some(tahiti::Sort::Mape) => 0.5,
                Some(tahiti::Sort::Albizia) => 0.5,
                Some(tahiti::Sort::Purau) => 0.26,
                Some(tahiti::Sort::Small) => 0.15,
                _ => continue,
            };
            for tree in stands.iter() {
                let off = on_map - tree.translation.xz();
                let clear = thick * tree.scale.x + 0.3;
                if off.length_squared() < clear * clear && (tree.translation.y - w.feet.y).abs() < 8.0 {
                    let out = off.normalize_or(-facing);
                    to = tree.translation.xz() + out * clear - origin.offset;
                    w.pace -= out * w.pace.dot(out).min(0.0);
                }
            }
        }
    }

    // Up and down
    let floor = ground(to);
    let jump = controls.pad[interface::Pad::A as usize] > 0.5 || keys.pressed(KeyCode::Space);
    let mut y = w.feet.y;
    if swims {
        w.aloft = false;
        w.fall = 0.0;
        y += (level - WADE - y) * (1.0 - (-6.0 * dt).exp());
    } else if w.aloft {
        w.fall -= 11.5 * dt;
        y += w.fall * dt;
        if y <= floor {
            (y, w.aloft, w.fall) = (floor, false, 0.0);
        }
    } else if jump && !w.jump_held {
        (w.aloft, w.fall) = (true, 4.4);
        y += w.fall * dt;
    } else if floor < y - 0.8 && w.down.is_none() {
        (w.aloft, w.fall) = (true, 0.0);
    } else {
        y += (floor - y) * (1.0 - (-18.0 * dt).exp());
    }
    w.jump_held = jump;
    w.feet = Vec3::new(to.x, y.max(floor), to.y);

    // His eyes, with a step in them
    let pace = w.pace.length();
    w.stride = (w.stride + pace.min(4.5) * dt * 4.2) % TAU;
    let bob = if w.aloft || swims || settings.calm_camera { 0.0 } else { 0.016 * (w.stride).sin() * (pace / WALK).min(1.0) };
    let mut view = w.view();
    view.translation.y += bob;
    if let Some((from, on, takes)) = &mut w.down {
        *on += dt / *takes;
        let s = smoothstep(0.0, 1.0, *on);
        view.translation = from.translation.lerp(view.translation, s);
        view.rotation = from.rotation.slerp(view.rotation, s);
        if *on >= 1.0 {
            w.down = None;
        }
    }
    *c = view;
    if let Projection::Perspective(p) = projection.as_mut() {
        p.fov += (62.0_f32.to_radians() - p.fov) * (1.0 - (-5.0 * dt).exp());
    }

    // The bird, for who asks where she is: with him, not seen
    b.translation = w.feet + Vec3::Y;
    b.rotation = Quat::from_rotation_y(-w.yaw);
    bird.speed = 0.0;
    bird.perch = Perch::Flying;
    visible.set_if_neq(Visibility::Hidden);
    air.at_sea = g < -1.0;
    air.above = 1.0;
    sounds.wind_speed.set(3.0 + 0.6 * pace);
}

/// The mouse looks about while he walks: the pointer is held, and let go in the menus, in the photo mode and when
/// the window is not in front. (Never in a test: it is somebody's mouse)
pub(super) fn hold_the_mouse(
    flight: Res<Flight>,
    screen: Res<State<Screen>>,
    photo: Res<interface::PhotoMode>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    static TEST: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("SCREENSHOT").is_some());
    let Ok((window, mut cursor)) = windows.single_mut() else { return };
    let hold = flight.on_foot && *screen.get() == Screen::Playing && !photo.on && window.focused && !*TEST;
    let grab = if hold { CursorGrabMode::Locked } else { CursorGrabMode::None };
    if cursor.grab_mode != grab {
        cursor.grab_mode = grab;
        cursor.visible = !hold;
    }
}
