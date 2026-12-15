//! The camera that follows the bird, and the player's turn round her.
//!
//! It is worked out in two steps. First where it is with nobody's hand on it: behind her and a little above,
//! further back the faster she flies, coming after her turns and dives with a slight lag, the horizon mostly level
//! through rolls. Then the turn the right stick has given it (or the mouse, its right button held), laid over the
//! whole of that: the eye and what it looks at are taken round the bird together, so that she keeps her size and
//! her place in the picture, and all the way round is all the way round at any speed.
//!
//! (The turn used to be given to the place the eye was making for, a metre from her, while the eye itself trailed
//! her by what she flies in a seventh of a second: some three metres in a glide, seven at 180 km/h. The stick moved
//! it twenty degrees off her tail and no further, and less the faster she went.)

use super::*;
use std::f32::consts::PI;

/// How far over or under her the eye may be taken, in radians: short of straight up and down, where the picture
/// would turn over.
const STEEPEST: f32 = 1.4;

/// The camera from one frame to the next.
#[derive(Resource, Default)]
pub(super) struct Chase {
    /// From the bird to the eye as it follows her, before the turn (metres), and how the eye looks from there.
    arm: Vec3,
    view: Quat,
    /// The player's turn (radians): round her towards her left, 0 behind her, and up; and how fast it goes.
    turn: Vec2,
    turning: Vec2,
    /// It is on its way back behind her.
    homing: bool,
    /// How far the ground, the crowns or the sea under the eye hold it up.
    held_up: f32,
    /// What is still to go from where the eye was found to where it belongs ([`Chase::left`]).
    gap: (Vec3, Quat),
    /// Where the eye and the bird were left last frame (render coordinates). An eye found somewhere else has been
    /// moved by something else since (a new flight, the photo mode) and comes over from there.
    left: Option<(Vec3, Vec3)>,
}

impl Chase {
    /// The player's hand: `asked` radians a second each way, or back behind her.
    fn steer(&mut self, asked: Vec2, behind: bool, dt: f32) {
        self.homing |= behind;
        // (a press on a stick moves it a little: only a real push takes the camera back)
        if self.homing && !behind && asked.length() > 0.9 {
            self.homing = false;
        }
        if self.homing {
            // (a spring damped just enough: it sets off gently and arrives gently)
            const PULL: f32 = 5.0;
            let push = self.turning + self.turn * PULL;
            let fade = (-PULL * dt).exp();
            self.turn = (self.turn + push * dt) * fade;
            self.turning = (self.turning - push * PULL * dt) * fade;
            if self.turn.length() < 0.002 && self.turning.length() < 0.01 {
                (self.turn, self.turning, self.homing) = (Vec2::ZERO, Vec2::ZERO, false);
            }
        } else {
            self.turning += (asked - self.turning) * (1.0 - (-14.0 * dt).exp());
            let mut step = self.turning * dt;
            // (it lies on the ground or the water already)
            if self.held_up > 0.05 {
                step.y = step.y.max(0.0);
            }
            self.turn += step;
        }
        // (back behind her is always the short way)
        self.turn.x = (self.turn.x + PI).rem_euclid(TAU) - PI;
        self.turn.y = self.turn.y.clamp(-STEEPEST, STEEPEST);
    }

    /// How far round her the eye is: 0 behind her, 1 from some seventy degrees on.
    fn swung(&self) -> f32 {
        smoothstep(0.0, 1.2, self.turn.x.abs())
    }

    /// The turn, or a `share` of it, as a rotation about the bird of all that the camera is without it. `level`:
    /// how far over her the eye stands in level flight (radians).
    fn round(&self, share: f32, level: f32) -> Quat {
        let turn = self.turn * share;
        if turn == Vec2::ZERO {
            return Quat::IDENTITY;
        }
        let away = self.arm.with_y(0.0).normalize_or(Vec3::Z);
        let over = self.arm.normalize_or(Vec3::Z).y.clamp(-1.0, 1.0).asin();
        // (behind her the eye goes with the slope she flies; from the side and from before her she dives and climbs
        // across a level picture)
        let to = (over + (level - over) * self.swung() + turn.y).clamp(-STEEPEST, STEEPEST);
        Quat::from_rotation_y(-turn.x) * Quat::from_axis_angle(away.cross(Vec3::Y), to - over)
    }
}

/// Where the camera waits for a flight to begin: further back than it will follow from.
pub(super) fn from_the_start(bird: &Transform) -> Transform {
    Transform::from_translation(bird.translation - bird.forward() * 5.0 + Vec3::Y * 1.25).looking_at(bird.translation, Vec3::Y)
}

pub(super) fn chase_camera(
    time: Res<Time>,
    controls: Res<Controls>,
    scale: Option<Res<CameraScale>>,
    flight: Res<Flight>,
    cue: Res<CameraCue>,
    mut chase: ResMut<Chase>,
    (mut cued, mut rolling): (Local<f32>, Local<f32>),
    island: Option<Res<tahiti::Island>>,
    birds: Query<(&Bird, &Transform), Without<Camera3d>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
    origin: Res<MapOrigin>,
    air: Res<Air>,
    (swell, water): (Res<journey_air::Swell>, Res<afloat::SeaLevel>),
    (mut framing, mut settled, mut closing, mut near): (Local<(f32, f32, f32)>, Local<f32>, Local<(f32, f32)>, Local<Option<f32>>),
    view: interface::ViewOptions,
    mut shifted: MessageReader<OriginShifted>,
) {
    for OriginShifted(delta) in shifted.read() {
        if let Some((eye, bird)) = &mut chase.left {
            let delta = Vec3::new(delta.x, 0.0, delta.y);
            *eye -= delta;
            *bird -= delta;
        }
    }
    // (the photo mode has the camera)
    if view.photo.on {
        return;
    }
    let dem = island.as_ref().map(|i| i.dem.clone());
    let island = island.as_ref().map(|i| Land::new(i, &origin));
    let (Ok((bird, b)), Ok((mut c, mut projection))) = (birds.single(), cameras.single_mut()) else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let forward = *b.forward();
    let k_cam = scale.map_or(1.0, |s| s.0);
    let journey = flight.active == Some(Mode::Journey);
    // The epilogue's camera stands where it is put
    if let Some((eye, target)) = cue.fixed.filter(|_| journey) {
        let look = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        let k = if cue.snap { 1.0 } else { 1.0 - (-3.0 * dt).exp() };
        c.translation = c.translation.lerp(eye, k);
        c.rotation = c.rotation.slerp(look.rotation, k);
        if let Projection::Perspective(p) = projection.as_mut() {
            p.fov = if cue.fov > 0.0 { cue.fov } else { 50.0 }.to_radians();
        }
        chase.left = None;
        return;
    }
    // `EYE=x,y,z,yaw[,pitch]`: the camera stands there (map coordinates), wherever the bird is; a `+` before y:
    // so far over the ground there; `beach:` before it all: on the beach nearest to that, its yaw turned from
    // the way along the shore with the sea on the right
    if let Ok(eye) = std::env::var("EYE") {
        let (eye, beach) = eye.strip_prefix("beach:").map_or((eye.as_str(), false), |rest| (rest, true));
        let over_ground = beach || eye.split(',').nth(1).is_some_and(|y| y.trim().starts_with('+'));
        let mut v: Vec<f32> = eye.split(',').filter_map(|p| p.trim().trim_start_matches('+').parse().ok()).collect();
        if v.len() >= 4 {
            if let Some(dem) = dem.as_ref().filter(|_| over_ground) {
                if beach {
                    let (at, out) = crate::beach_near(dem, Vec2::new(v[0], v[2]));
                    (v[0], v[2]) = (at.x, at.y);
                    // (with the sea on the right one looks along (y, -x) of the way out)
                    v[3] += out.y.atan2(out.x).to_degrees();
                }
                v[1] += dem.ground(v[0], v[2]).max(0.0);
            }
            let (yaw, pitch) = (v[3].to_radians(), v.get(4).copied().unwrap_or(0.0).to_radians());
            c.translation = origin.render(Vec3::new(v[0], v[1], v[2]));
            c.look_to(Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()), Vec3::Y);
            chase.left = None;
            return;
        }
    }
    // `BIRD_CAM=side|front|top|close`: a still view framing the bird, to look at the model
    let debug = env_or("BIRD_CAM", String::new());
    if !debug.is_empty() {
        let offset = match debug.as_str() {
            "front" => forward * 5.0 + Vec3::Y * 1.0,
            "top" => Vec3::Y * 5.5 + forward * 0.5,
            "close" => *b.right() * 2.4 + Vec3::Y * 1.6 + forward * 0.3,
            _ => *b.right() * 5.0 + Vec3::Y * 0.8 + forward * 1.2,
        } * k_cam;
        // (from straight above, "up" on screen is the bird's forward)
        let up = if debug == "top" { forward } else { Vec3::Y };
        *c = Transform::from_translation(b.translation + offset).looking_at(b.translation, up);
        chase.left = None;
        return;
    }
    // The right stick turns it round the bird freely, all the way round and from under her to over her; it stays
    // where it is left (relative to the bird's heading) until a press on the stick takes it back behind her
    chase.steer(controls.look * Vec2::new(2.2, 1.4), controls.behind, dt);

    // Where it follows from. Free flight's camera: 2.8 m from her in a glide, 3.9 at 180 km/h. (That was 4 and 7:
    // "a bit closer to the bird".) High enough to see her back and spread wings, not their edges.
    // The journey's (design section 15) sits closer and lower: skimming, within 8 m of the water, it drops to just
    // over the bird's back and tilts up a little, so the surface rushes under the frame; in a dive it falls back
    // to about 6 m. Free flight has it too, for who wants it: its button eases over from its own to this one
    // (not for the seaplane: just over its back is inside its hull; its button is the cockpit's)
    let nearer = if journey || (view.settings.camera_near && !super::seaplane::chosen()) { 1.0 } else { 0.0 };
    let near = near.get_or_insert(nearer);
    *near = if journey { 1.0 } else { *near + (nearer - *near) * (1.0 - (-4.5 * dt).exp()) };
    let near = *near;
    let fast = ((bird.speed - 19.4) / 25.0).clamp(0.0, 1.0);
    let skim_now = if near > 0.01 && air.at_sea && matches!(bird.perch, Perch::Flying) { 1.0 - smoothstep(3.0, 8.0, air.above) } else { 0.0 };
    let dive_now = if near > 0.01 { smoothstep(0.25, 0.7, -forward.y) * smoothstep(20.0, 32.0, bird.speed) } else { 0.0 };
    framing.0 += (skim_now - framing.0) * (1.0 - (-2.5 * dt).exp());
    framing.1 += (dive_now - framing.1) * (1.0 - (-2.5 * dt).exp());
    let (skim, dive) = (framing.0 * near, framing.1 * near);
    let blend = |far: f32, close: f32| far + (close - far) * near;
    // (how far it falls behind with her speed, in metres)
    let trail = blend(0.105 * bird.speed / (1.0 + bird.speed / 60.0), 0.033 * bird.speed);
    let back = blend(5.0, 3.9 + 0.7 * fast + 2.4 * dive) * k_cam + trail;
    let over = blend(2.1, 1.3 - 0.6 * skim + 0.3 * dive) * k_cam;
    let behind = Vec3::Y * over - forward * back;
    let level = forward.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let side = level.cross(Vec3::Y);
    // A perched bird is seen from the open side, above the grass: behind it if there is air
    // there, else from the first quarter round it that has (on a cliff ledge facing the sea the
    // camera stood in the rock and the trees behind, the first frame of chapter 5 black; among
    // the summit's ferns it saw only stems)
    let resting = journey && matches!(bird.perch, Perch::Resting { .. });
    let mut turn_wanted = 0.0f32;
    let mut rise_wanted = 0.0f32;
    if resting && let Some(island) = &island {
        // (how far under the ground, with room to spare, the camera would be turned `a` round
        // the bird and raised `rise`)
        let short = |a: f32, rise: f32| {
            let r = Quat::from_rotation_y(a) * Quat::from_rotation_y(-chase.turn.x);
            let p = b.translation + r * behind + Vec3::Y * rise;
            let mid = b.translation + r * behind * 0.5 + Vec3::Y * rise * 0.5;
            (island.ground(p.x, p.z) + 1.5 - p.y).max(island.ground(mid.x, mid.z) + 0.9 - mid.y)
        };
        // Behind it and higher, looking over it the way it faces (out to sea from a cliff's
        // ledge), if a few metres up will do; else round it to the first open side
        let need = short(0.0, 0.0);
        if need > 0.0 && need < 7.0 {
            rise_wanted = need + 0.8;
        } else if need >= 7.0 {
            let tries = [0.8, -0.8, 1.6, -1.6, 2.4, -2.4, PI];
            turn_wanted = tries.iter().copied().find(|&a| short(a, 0.0) < 0.0).unwrap_or_else(|| tries.iter().copied().min_by(|x, y| short(*x, 0.0).total_cmp(&short(*y, 0.0))).unwrap_or(0.0));
        }
    }
    framing.2 += (turn_wanted - framing.2) * (1.0 - (-2.0 * dt).exp());
    // On a perch the eye stands off her, over one shoulder, and sees what she sits on and what she
    // looks out over: from the mast the canoe under her, its bows and its people
    let on_canoe = bird.hold.is_some_and(|id| (journey_life::PERCH_MAST..=journey_life::PERCH_PROW).contains(&id));
    *settled += (if resting && bird.hold.is_some() { 1.0 } else { 0.0 } - *settled) * (1.0 - (-if resting { 1.6 } else { 3.0 } * dt).exp());
    let (off, drop) = if on_canoe { (-level * 2.2 + side * 0.75 + Vec3::Y * 1.15, 2.0) } else { (-level * 1.7 + side * 0.5 + Vec3::Y * 0.62, 0.7) };
    let wanted = Quat::from_rotation_y(framing.2) * behind.lerp(off, *settled) + Vec3::Y * rise_wanted;

    // It goes along with her own flight exactly, and after the rest with a lag: her turns, the slip of a roll, the
    // wind, a crown brushed. (It used to lag behind all of it. How far it was from her then went with the frame
    // rate, and she swelled and shrank as frames came early or late)
    let new = chase.left.is_none();
    let elsewhere = chase.left.is_none_or(|(eye, _)| eye.distance_squared(c.translation) > 1e-4);
    let moved = chase.left.map_or(forward * bird.speed * dt, |(_, bird)| b.translation - bird);
    let flown = forward * moved.dot(forward).max(0.0);
    let ease = (-(8.0 + 12.0 * near) * dt).exp();
    chase.arm = if new { wanted } else { wanted + (chase.arm - (moved - flown) - wanted) * ease };

    // What it looks at, from the bird: ahead of her, or on a perch what she looks out over; turned away from a rock
    // behind her, at herself. (Raised over a perched bird, it looks down as much as it rose, so the bird stays in frame)
    let ahead = (forward * 10.0 - Vec3::Y * blend(0.24, 0.6 - 1.3 * skim)) * k_cam - Vec3::Y * rise_wanted * 1.4;
    let out = level * 7.5 - Vec3::Y * drop;
    let aside = framing.2.rem_euclid(TAU);
    let mut target = ahead.lerp(out, *settled) * (1.0 - (aside.min(TAU - aside) / 1.2).min(1.0));
    // The journey's cues: the look button swings the view to the goal; a reveal lifts the
    // camera off the bird to hold what it has come upon. The bird stays in hand throughout
    let shown = if !journey {
        None
    } else if let Some((point, share)) = cue.reveal {
        Some((point, share))
    } else {
        cue.goal.filter(|_| controls.goal).map(|g| (g, 1.0))
    };
    *cued += (shown.map_or(0.0, |w| w.1) - *cued) * (1.0 - (-2.5 * dt).exp());
    // (the lens: closing over the whole of a reveal, opening again in a second or so)
    let close = journey && cue.close > 0.0 && cue.reveal.is_some_and(|(_, share)| share > 0.99);
    if close {
        closing.1 = cue.close;
    }
    closing.0 += (if close { 1.0 } else { 0.0 } - closing.0) * (1.0 - (-if close { 0.42 } else { 1.8 } * dt).exp());
    const LENS: f32 = 62.0;
    let lens = LENS + (closing.1 - LENS) * closing.0 * closing.0.min(1.0);
    let lens = if closing.1 > 0.0 && closing.0 > 0.004 { lens } else { LENS };
    if let Some((point, _)) = shown.or(cue.goal.map(|g| (g, 0.0)).filter(|_| *cued > 0.01)) {
        let further = (LENS * 0.5).to_radians().tan() / (lens * 0.5).to_radians().tan();
        let towards = (point - b.translation).normalize_or(forward);
        let flat = towards.with_y(0.0).normalize_or(forward);
        let lifted = -flat * (6.0 * further * k_cam) + Vec3::Y * (2.6 * k_cam / further.sqrt());
        chase.arm = chase.arm.lerp(lifted, *cued * (1.0 - ease));
        target = target.lerp(towards * 200.0, *cued);
    }

    // And all of it taken round her by the player's turn (a reveal has the camera to itself)
    let round = chase.round((1.0 - *cued).max(0.0), over.atan2(back));
    let mut eye = b.translation + round * chase.arm;
    if elsewhere {
        chase.gap = (c.translation + flown - eye, Quat::IDENTITY);
    }
    chase.gap.0 *= ease;
    eye += chase.gap.0;
    if let Some(island) = island {
        // (over land it may come down near a resting bird; over the sea it stays clear of the swell)
        let g = island.ground(eye.x, eye.z);
        let (floor, crowns) = if g > 0.0 {
            // (in flight over the forest, over its crowns as she is: those under the eye, and those it will be over
            // in a moment, for from beside her it meets trees that she does not)
            let flying = !resting && matches!(bird.perch, Perch::Flying);
            let soon = eye + forward * bird.speed * 0.12;
            let crowns = if flying { island.crowns(eye.x, eye.z).max(island.crowns(soon.x, soon.z)) + 0.6 } else { f32::MIN };
            (g + if resting { 1.5 } else { 0.35 }, crowns)
        } else {
            // (over the waves: the sea she skims, or the one right under the eye)
            // (where it is not read yet, clear of the highest there may be)
            // (the highest about the eye: a storm's crests are sharper than the points they are read at,
            // and between two of them the eye was in the wave)
            let place = origin.map(eye).xz();
            let way = (b.translation - eye).xz().normalize_or(Vec2::X);
            let across = Vec2::new(-way.y, way.x);
            let top = [Vec2::ZERO, way * 1.1, way * -0.9, across * 0.9, across * -0.9].map(|d| water.height(&swell, dem.as_deref(), place + d)).into_iter().fold(f32::MIN, f32::max);
            let under = top + 0.12 * swell.amplitude + if water.read(place) { 0.0 } else { 1.3 };
            let skimmed = if air.at_sea && air.above < 20.0 { air.sea + 0.42 } else { f32::MIN };
            ((under + 0.3).max(skimmed), f32::MIN)
        };
        let held = chase.held_up;
        let up_to = crowns - eye.y;
        chase.held_up = if up_to > held { held + (up_to - held) * (1.0 - (-14.0 * dt).exp()) } else { (held * ease).max(up_to) };
        chase.held_up = chase.held_up.max(floor - eye.y).max(0.0);
        eye.y += chase.held_up;
    }
    // The view leans a little with the bird's bank, but not with a barrel roll: during one (and
    // easing back after) the horizon stays put. Nor from the side, where her bank is no lean of the picture
    let rolling_now = if bird.roll_left > 0.0 { 1.0 } else { 0.0 };
    *rolling += (rolling_now - *rolling) * (1.0 - (-8.0 * dt).exp());
    let up = Vec3::Y.lerp(*b.up(), 0.2 * (1.0 - *rolling) * (1.0 - chase.swung())).normalize();
    let look = Transform::IDENTITY.looking_to(b.translation + round * target - eye, up).rotation;
    // (its lag is that of the view behind her: the player's turn is followed at once)
    let look = round.inverse() * look;
    let turned = 1.0 - (-10.0 * dt).exp();
    chase.view = if new { look } else { chase.view.slerp(look, turned) };
    let looks = round * chase.view;
    if elsewhere {
        chase.gap.1 = c.rotation * looks.inverse();
    }
    chase.gap.1 = chase.gap.1.slerp(Quat::IDENTITY, turned);
    c.translation = eye;
    c.rotation = (chase.gap.1 * looks).normalize();
    chase.left = Some((eye, b.translation));
    if let Projection::Perspective(p) = projection.as_mut() {
        // (the journey's: 62 degrees in a level glide, opening to 90 at top speed)
        let wide = ((bird.speed - 20.0) / 40.0).clamp(0.0, 1.0);
        let wanted = (50.0 + 18.0 * wide).lerp(LENS + 28.0 * fast * fast.sqrt() * if view.settings.calm_camera { 0.5 } else { 1.0 }, near);
        let wanted = wanted + (lens - wanted) * (closing.0 * 3.0).min(1.0);
        p.fov += (wanted.to_radians() - p.fov) * (1.0 - (-if closing.0 > 0.01 { 8.0 } else { 3.0 } * dt).exp());
    }
}

/// `CAMERA_LOG=1`: every frame, where the camera is from the bird and where she is in the picture.
pub(super) fn log(
    time: Res<Time>,
    mut flown: Local<f32>,
    birds: Query<(&Bird, &Transform), Without<Camera3d>>,
    cameras: Query<(&Transform, &Projection), With<Camera3d>>,
) {
    let (Ok((bird, b)), Ok((c, Projection::Perspective(lens)))) = (birds.single(), cameras.single()) else { return };
    if crate::film::waiting() {
        return;
    }
    let dt = time.delta_secs();
    *flown += dt;
    let from = c.translation - b.translation;
    let level = b.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    let side = level.cross(Vec3::Y);
    // (0 behind her, 90 on her left, 180 before her)
    let round = (-from.dot(side)).atan2(-from.dot(level)).to_degrees().rem_euclid(360.0);
    let over = from.normalize_or_zero().y.asin().to_degrees();
    let seen = c.rotation.inverse() * -from;
    let half = (lens.fov * 0.5).tan();
    let (x, y) = (seen.x / -seen.z / (half * lens.aspect_ratio), seen.y / -seen.z / half);
    println!(
        "CAM {:.3} dt {:.1} kmh {:.0} dist {:.3} round {round:.1} over {over:.1} x {x:.3} y {y:.3} fov {:.1} size {:.3}",
        *flown, dt * 1000.0, bird.speed * 3.6, from.length(), lens.fov.to_degrees(), 0.95 / from.length() / (2.0 * half)
    );
}
