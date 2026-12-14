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

/// How far the walker's eyes have opened for the shade he stands in, in stops (`day_grade`): none out in the open and
/// none in the air, where the picture is exposed for the day.
#[derive(Resource, Default)]
pub struct Eyes(pub f32);

/// Stops the eyes open by under a closed wood.
const OPENED: f32 = 3.2;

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
            pitch: if down_from.is_none() { way.y.clamp(-1.0, 1.0).asin() } else { 0.0 },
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

/// What stands in a walker's way of a plant: the middle of its trunk `up` metres over its foot, where it stands, and how
/// thick it is there. (What is thinner than a wrist does not, nor do shrubs and ferns)
fn trunk(kinds: &[tahiti::TreeKind], kind: usize, at: &Transform, up: f32) -> Option<(Vec3, f32)> {
    let thick = match kinds[kind].grown.map(|grown| grown.sort) {
        _ if kinds[kind].palm => 0.17,
        Some(tahiti::Sort::Mape) => 0.5,
        Some(tahiti::Sort::Albizia) => 0.5,
        Some(tahiti::Sort::Purau) => 0.26,
        Some(tahiti::Sort::Small) => 0.15,
        _ => return None,
    };
    // (palms lean, some so far that their trunk is a metre off its foot at the height of a man's chest)
    let middle = if kinds[kind].palm {
        let seed = kinds[..kind].iter().filter(|k| k.palm).count() as u32;
        crate::palms::spine(seed, (up / crate::palms::height(seed)).min(1.0))
    } else {
        Vec3::Y * up
    };
    Some((at.transform_point(middle), thick * at.scale.x))
}

/// Where a walk begins: on the beach nearest to a point of the map, on dry sand, looking along the shore with the water
/// on one side and the palms on the other, towards `to` rather than away from it; and with nothing right in front
/// of his eyes. (Map coordinates)
pub(super) fn on_the_beach(dem: &tahiti::Dem, kinds: &[tahiti::TreeKind], near: Vec2, to: Vec2) -> Option<Transform> {
    let land = Land { dem, o: Vec2::ZERO };
    let dry = |p: Vec2| landable(land, p.x, p.y) && dem.ground(p.x, p.y) > 0.8 && dem.sand(p.x, p.y) > 0.8;
    let first = (1..600).find_map(|k| {
        let ring = k as f32 * 8.0;
        let n = 12 + k;
        (0..n).map(|i| near + Vec2::from_angle(i as f32 / n as f32 * TAU) * ring).find(|p| dry(*p))
    })?;
    // What stands round there
    const ABOUT: f32 = 130.0;
    let (from, till) = (((first - ABOUT - 60.0) / tahiti::BLOCK).floor().as_ivec2(), ((first + ABOUT + 60.0) / tahiti::BLOCK).floor().as_ivec2());
    let mut trunks: Vec<(Vec2, Vec2, bool)> = Vec::new();
    let mut thickets: Vec<(Vec2, f32)> = Vec::new();
    for z in from.y..=till.y {
        for x in from.x..=till.x {
            for (kind, plants) in crate::planting::plant_block(dem, kinds, (x, z), true).into_iter().flatten() {
                for at in plants.instances.iter() {
                    match (trunk(kinds, kind, at, 1.0), trunk(kinds, kind, at, 4.0)) {
                        (Some((low, _)), Some((high, _))) => trunks.push((low.xz(), high.xz(), kinds[kind].palm)),
                        _ => thickets.push((at.translation.xz(), kinds[kind].grown.map_or(2.0, |g| g.radius) * at.scale.x)),
                    }
                }
            }
        }
    }
    let d = |q: Vec2| dem.inland_distance(q.x, q.y) - dem.coast_distance(q.x, q.y);
    let mut best: Option<(f32, Vec2, Vec2)> = None;
    for k in 0..4000 {
        let at = first + Vec2::from_angle(k as f32 * 2.399_963) * (k as f32 / 4000.0).sqrt() * ABOUT;
        if !dry(at) || trunks.iter().any(|t| t.0.distance(at) < 4.0 || t.1.distance(at) < 4.0) || thickets.iter().any(|t| t.0.distance(at) < t.1 + 2.0) {
            continue;
        }
        let inland = Vec2::new(d(at + Vec2::X * 15.0) - d(at - Vec2::X * 15.0), d(at + Vec2::Y * 15.0) - d(at - Vec2::Y * 15.0)).normalize_or(Vec2::X);
        let along = Vec2::new(-inland.y, inland.x);
        let along = if along.dot(to - at) < 0.0 { -along } else { along };
        for turn in [-0.25, -0.1, 0.05, 0.2] {
            let look = (along + inland * turn).normalize();
            let seen = |p: Vec2| (p - at).normalize_or_zero().dot(look) > 0.76;
            if trunks.iter().any(|t| (seen(t.0) || seen(t.1)) && t.0.distance(at).min(t.1.distance(at)) < 9.0) {
                continue;
            }
            // (palms to walk towards, and not too far from where one looked first)
            let palms = trunks.iter().filter(|t| t.2 && seen(t.0) && t.0.distance(at) < 60.0).count().min(9) as f32;
            let score = palms - at.distance(first) / 60.0;
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, at, look));
            }
        }
    }
    let (_, at, look) = best.unwrap_or((0.0, first, (to - first).normalize_or(Vec2::X)));
    info!("On foot: from the beach at {at:.0} (map).");
    Some(Transform::from_xyz(at.x, dem.ground(at.x, at.y), at.y).looking_to(Vec3::new(look.x, 0.0, look.y), Vec3::Y))
}

/// For tests, `WALK_EDGE=height[,pitch]`: the place nearest to `at` (render coordinates) whose ground is `height`
/// metres over the sea, along which way its shore falls, and how many degrees up to look.
pub(super) fn at_the_edge(land: Land, at: Vec2) -> Option<(Vec2, f32)> {
    let asked = std::env::var("WALK_EDGE").ok()?;
    let mut asked = asked.split(',').filter_map(|v| v.trim().parse::<f32>().ok());
    let (height, pitch) = (asked.next()?, asked.next().unwrap_or(0.0));
    let found = (0..60_000).map(|k| at + Vec2::from_angle(k as f32 * 2.399_963) * (k as f32 / 60_000.0).sqrt() * 90.0).find(|p| (land.ground(p.x, p.y) - height).abs() < 0.015)?;
    let fall = Vec2::new(land.ground(found.x + 0.5, found.y) - land.ground(found.x - 0.5, found.y), land.ground(found.x, found.y + 0.5) - land.ground(found.x, found.y - 0.5));
    let up = fall.normalize_or_zero();
    let map = found + land.o;
    info!(
        "WALK_EDGE: at {map:.1} (map), {:.2} m over the sea, rising {:.2} towards {:.0} degrees, surf {:.2}.",
        land.ground(found.x, found.y),
        fall.length(),
        up.x.atan2(-up.y).to_degrees(),
        land.dem.surf(map.x, map.y)
    );
    Some((found, pitch.to_radians()))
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
    (swell, water, kit): (Res<journey_air::Swell>, Res<afloat::SeaLevel>, Option<Res<crate::props::Kit>>),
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

    // Trunks stand in his way, where they are between his knees and his chest
    if let Some(forest) = &forest
        && let Some(trees) = forest.standing(to + origin.offset - 4.0, to + origin.offset + 4.0, false, to + origin.offset)
    {
        for (kind, stands) in &trees {
            for tree in stands.iter() {
                // (a foot far off, or a crown's width: no need to look closer)
                if (tree.translation.xz() - to - origin.offset).abs().max_element() > 5.0 {
                    continue;
                }
                let up = (w.feet.y + 1.0 - tree.translation.y).clamp(0.0, 6.0);
                let Some((middle, thick)) = trunk(&forest.kinds, *kind, tree, up) else { continue };
                let off = to + origin.offset - middle.xz();
                let clear = thick + 0.3;
                if off.length_squared() < clear * clear && (middle.y - w.feet.y).abs() < 2.5 {
                    let out = off.normalize_or(-facing);
                    to = middle.xz() + out * clear - origin.offset;
                    w.pace -= out * w.pace.dot(out).min(0.0);
                }
            }
        }
    }

    // Boulders and logs: what is no higher than a step is stepped on, as is the top of one he has jumped onto
    let mut floor = ground(to);
    let about = to + origin.offset;
    for solid in kit.iter().flat_map(|kit| kit.solids_about(about, 0.3)) {
        let off = to + origin.offset - solid.at.xz();
        let in_it = off.length() / (solid.radius + 0.25);
        if in_it >= 1.0 {
            continue;
        }
        let top = solid.at.y + solid.height * (1.0 - in_it * in_it).sqrt().min(0.97);
        if top < w.feet.y + 0.6 {
            floor = floor.max(top);
        } else {
            let out = off.normalize_or(-facing);
            to = solid.at.xz() + out * (solid.radius + 0.25) - origin.offset;
            w.pace -= out * w.pace.dot(out).min(0.0);
            floor = floor.max(ground(to));
        }
    }

    // Up and down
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

/// His eyes open in the wood and close again as he comes out of it. By how much of the sky the crowns over him leave
/// open, not by what is in the picture: they do not change as he looks about.
pub(super) fn adapt(
    time: Res<Time>,
    flight: Res<Flight>,
    forest: Option<Res<tahiti::Forest>>,
    origin: Res<MapOrigin>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut eyes: ResMut<Eyes>,
    mut lod: ResMut<bevy::pbr::experimental::meshlet::MeshletLodSettings>,
    mut open: Local<f32>,
    mut next: Local<f32>,
) {
    let on_foot = flight.on_foot && flight.active.is_some();
    // The crowns over him open: their leaves and branches against the sky, no dark lump behind them. (Over a second
    // or two, as he comes down from a flight)
    let crowns = (lod.open_crowns + if on_foot { 40.0 } else { -60.0 } * time.delta_secs().min(0.1)).clamp(0.0, 55.0);
    if crowns != lod.open_crowns {
        lod.open_crowns = crowns;
    }
    *next -= time.delta_secs();
    if !on_foot {
        *open = 1.0;
    } else if *next <= 0.0
        && let (Some(forest), Ok(eye)) = (&forest, cameras.single())
    {
        // (four times a second)
        *next = 0.25;
        let eye = origin.map(eye.translation);
        const ABOUT: f32 = 26.0;
        if let Some(trees) = forest.standing(eye.xz() - ABOUT, eye.xz() + ABOUT, false, eye.xz()) {
            // The crowns over him as shapes: the middle, and how far they reach out and up
            let mut crowns: Vec<(Vec3, Vec3, f32)> = Vec::new();
            for (kind, stands) in &trees {
                let kind = &forest.kinds[*kind];
                if kind.grown.is_some_and(|g| matches!(g.sort, tahiti::Sort::Scrub | tahiti::Sort::Fern)) {
                    continue;
                }
                for tree in stands.iter() {
                    let (out, up) = (kind.crown.w * tree.scale.x, kind.crown.w * tree.scale.x * if kind.palm { 0.35 } else { 0.6 });
                    let middle = tree.transform_point(kind.crown.truncate());
                    if middle.xz().distance(eye.xz()) < ABOUT + out {
                        crowns.push((middle, Vec3::new(out, up, out), if kind.palm { 0.5 } else { 0.1 }));
                    }
                }
            }
            // How much gets through them, twenty ways up
            const WAYS: usize = 20;
            *open = (0..WAYS)
                .map(|k| {
                    let up = 0.35 + 0.65 * (k as f32 + 0.5) / WAYS as f32;
                    let round = k as f32 * 2.399_963;
                    let way = Vec3::new(round.cos() * (1.0 - up * up).sqrt(), up, round.sin() * (1.0 - up * up).sqrt());
                    crowns
                        .iter()
                        .filter(|(middle, size, _)| {
                            let (from, along) = ((eye - *middle) / *size, way / *size);
                            let (a, b, c) = (along.length_squared(), from.dot(along), from.length_squared() - 1.0);
                            let root = b * b - a * c;
                            root > 0.0 && root.sqrt() - b > 0.0
                        })
                        .fold(1.0, |left, crown| left * crown.2)
                })
                .sum::<f32>()
                / WAYS as f32;
        }
    }
    let wanted = if on_foot { OPENED * (1.0 - smoothstep(0.02, 0.55, *open)) } else { 0.0 };
    // (quicker to close than to open, as eyes are)
    let rate = if wanted > eyes.0 { 0.9 } else { 2.2 };
    let next = eyes.0 + (wanted - eyes.0) * (1.0 - (-rate * time.delta_secs().min(0.1)).exp());
    if (next - eyes.0).abs() > 1e-4 {
        eyes.0 = next;
    }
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
