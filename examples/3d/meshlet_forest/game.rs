//! The flight game over the island (`GAME=1`): a white-tailed tropicbird flown with the
//! gamepad (or keyboard), a menu with free flight and a time attack through rings up the
//! Papenoo valley, synthesised wind, music and the bird's call, and motion blur.
//!
//! Gamepad (DualSense): the left stick banks and pitches (the bird turns by banking, up to 70
//! degrees, and levels itself when the stick is let go; up dives, as in a plane, `Invert
//! pitch` in the settings), L2/R2 barrel roll left/right, Cross or R1 flap (speed), Circle or
//! L1 brake, Triangle lands on a beach (when low over one) and takes off again, right stick
//! turns the camera round the bird (it stays where left), Options pause. Keyboard: arrows or
//! WASD, Space flap, Shift brake, Q/E barrel roll, L land / take off, Escape pause; menus with
//! the arrows and Enter.

use super::origin::{MapOrigin, OriginShifted};
use super::{bird, env_or, sounds, tahiti};
use bevy::{
    audio::AddAudioSource,
    camera::visibility::DynamicSkinnedMeshBounds,
    core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass},
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    post_process::motion_blur::MotionBlur,
    prelude::*,
};
use std::f32::consts::TAU;

/// The journey (`docs/trade_wind/journey.md`): the story mode. Child modules, so they share
/// this file's bird, controls and perches.
#[path = "journey.rs"]
mod journey;
#[path = "journey_air.rs"]
mod journey_air;
#[path = "journey_life.rs"]
mod journey_life;

/// The game replaces the free camera when `GAME=1`.
pub fn enabled() -> bool {
    env_or("GAME", 0u8) != 0
}

const START_HEIGHT: f32 = 130.0;
const CEILING: f32 = 2000.0;
const RING_RADIUS: f32 = 9.0;
/// The bird is drawn larger than life (a real one spans about 1 m) so it reads on screen.
const BIRD_SCALE: f32 = 2.2;

#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    /// A title card while the island loads and its trees stream in around the first view, so
    /// the menu opens on a finished scene.
    #[default]
    Loading,
    Menu,
    Settings,
    /// The time attack's track list.
    Tracks,
    /// Music and sound effects levels.
    Audio,
    /// Free flight: the map of Tahiti and its starting spots.
    Spots,
    /// The journey's chapters, any of which can be begun.
    Chapters,
    /// A few seconds at the start before the flight, the trees streaming in around it.
    Takeoff,
    Playing,
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Free,
    TimeAttack,
    /// The story: see `journey.rs`.
    Journey,
}

/// The air around the bird in the journey, worked out each frame by `journey_air`, and what
/// the flight model keeps of it: its stamina.
#[derive(Resource)]
struct Air {
    /// Rising air, metres per second (negative: sinking).
    lift: f32,
    /// What the wind carries the bird along by, metres per second (render axes).
    wind: Vec3,
    /// Sink relative to still, dry air (rain adds to it).
    sink: f32,
    /// 0 to 100. Flapping spends it; gliding, rising air, a perch and a fish give it back.
    stamina: f32,
    /// The speed a level glide settles at, metres per second: 70 km/h low down and in lift,
    /// less above 20 m where nothing gives the bird energy, more while a chain of crests lasts.
    cruise: f32,
    /// Surfing the swell (design section 4): clean crests crossed in a row, seconds since the
    /// last, where the bird was against the nearest crest last frame (radians of the wave),
    /// how many crests it has ever taken (what hears and shows them counts on from there),
    /// and the upward kick of the last, metres per second, dying away.
    chain: u32,
    since_crest: f32,
    crest_side: f32,
    crests: u32,
    pop: f32,
    /// Metres above the water (or the ground, or the canopy) last frame.
    above: f32,
    /// Over the sea, away from land.
    at_sea: bool,
    /// A wingtip is in the water (0 to 1); the bird struck the water this frame.
    wingtip: f32,
    hit: bool,
    /// What the bird is carried along with when it hovers by something that moves (the canoe).
    carry: Vec3,
    /// The wind asked, 0 to 1 (the journey's): it is louder then.
    asked: f32,
}

impl Default for Air {
    fn default() -> Self {
        Self { lift: 0.0, wind: Vec3::ZERO, sink: 1.0, stamina: 100.0, cruise: 19.4, chain: 0, since_crest: 0.0, crest_side: 0.0, crests: 0, pop: 0.0, above: 100.0, at_sea: false, wingtip: 0.0, hit: false, carry: Vec3::ZERO, asked: 0.0 }
    }
}

/// Somewhere the journey's bird can perch that is not a beach: a branch, a ledge, the canoe's
/// mast. `at` in map coordinates (the bird's body centre when on it), kept current every frame
/// by whoever owns it (the canoe moves).
#[derive(Clone, Copy)]
struct PerchSpot {
    id: u32,
    at: Vec3,
    heading: Vec3,
}

#[derive(Resource, Default)]
struct PerchSpots(Vec<PerchSpot>);

/// What the journey asks of the chase camera.
#[derive(Resource, Default)]
struct CameraCue {
    /// Where the look button turns the camera to (render coordinates).
    goal: Option<Vec3>,
    /// A reveal: the camera leaves the bird to hold this point (render coordinates), by this
    /// share (0 to 1).
    reveal: Option<(Vec3, f32)>,
    /// The camera held at a place of its own (the epilogue): position and what it looks at.
    fixed: Option<(Vec3, Vec3)>,
    /// The fixed camera is there at once and does not ease to its place (a test camera on
    /// something that moves), with this field of view in degrees if not zero.
    snap: bool,
    fov: f32,
}

#[derive(Resource)]
pub struct GameSettings {
    pub motion_blur: bool,
    /// Borderless fullscreen on the window's screen (the render resolution unchanged).
    pub fullscreen: bool,
    pub invert_pitch: bool,
    /// 0: off, 1: island strum, 2: lagoon, 3: drift.
    pub music: u8,
    /// Music and sound effects (wind, the bird's call) levels, 0 to 10.
    pub music_level: u8,
    pub sfx_level: u8,
    /// The height the world is rendered at, in pixels (720, 900 or 1080), before the upscale
    /// to the window's 1440.
    pub render_height: u32,
}

/// What the flight is: whether one is under way (the menu then offers to resume), and a new
/// one asked for by the menu.
#[derive(Resource, Default)]
struct Flight {
    active: Option<Mode>,
    pending: Option<Mode>,
}

/// This frame's controls, from the gamepad or the keyboard, with presses edge-detected.
#[derive(Resource, Default)]
struct Controls {
    stick: Vec2,
    /// The right stick: the camera looks around the bird.
    look: Vec2,
    flap: f32,
    brake: f32,
    roll_left: bool,
    roll_right: bool,
    /// Land when low over a beach; take off again when resting.
    land: bool,
    confirm: bool,
    back: bool,
    pause: bool,
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    held: [bool; 10],
    /// The journey's own layout (design section 16): flap on the right trigger (or R1, Space),
    /// tuck and dive on the left (Shift), flare and brake (Circle, L1, Ctrl), call (Cross, E;
    /// `call_held` while down), skim or perch (Square, F), look at the goal (Triangle, Q).
    trigger: f32,
    dive: f32,
    slow: f32,
    call: bool,
    call_held: bool,
    act: bool,
    goal: bool,
    held_more: [bool; 2],
}

#[derive(Resource)]
struct Sounds {
    wind_speed: sounds::Shared,
    wind_volume: sounds::Shared,
    music_volume: sounds::Shared,
    music_track: sounds::Shared,
    call: Handle<sounds::BirdCall>,
}

#[derive(Component)]
struct Bird {
    speed: f32,
    /// Angle still to turn in a barrel roll, and its direction.
    roll_left: f32,
    roll_dir: f32,
    flap_phase: f32,
    flapping: f32,
    /// In the air, coming down, resting on the ground or taking off.
    perch: Perch,
    /// 0: wings spread; 1: folded along the body (resting).
    fold: f32,
    /// The landing flare, 0 to 1: wings spread wide and forward, beating back to brake.
    flare: f32,
    /// Where the legs are in their clip: 0 tucked under the tail, 1 down and forward with the
    /// webs spread, 1.3 taking the weight, 2 folded beside the resting body.
    legs: f32,
    /// Low enough over a beach to land (shown on the HUD).
    can_land: bool,
    /// On the sand: where it is in a push along on its belly (radians), how far it has gone
    /// since the last mark it left, and whether it has yet to leave its hollow where it lies.
    push: f32,
    pushed: f32,
    hollow_due: bool,
    /// The journey's perch it is on or coming down to ([`PerchSpot::id`]), if not a beach.
    hold: Option<u32>,
}

impl Bird {
    fn new(speed: f32, flapping: f32) -> Self {
        Bird { speed, roll_left: 0.0, roll_dir: 0.0, flap_phase: 0.0, flapping, perch: Perch::Flying, fold: 0.0, flare: 0.0, legs: 0.0, can_land: false, push: 0.0, pushed: 0.0, hollow_due: false, hold: None }
    }
}

/// Landing and taking off. Both follow a cubic curve from where the bird is (at its velocity) to
/// where it ends (at its velocity there), over `duration` seconds.
#[derive(Clone, Copy, Default, Debug)]
enum Perch {
    #[default]
    Flying,
    Landing { t: f32, duration: f32, curve: [Vec3; 4], start: Quat },
    /// On the ground, on its belly as tropicbirds rest (their legs are too weak to stand on),
    /// facing `heading`, `since` seconds after touching down, turning at `turn` radians a second.
    Resting { heading: Vec3, since: f32, turn: f32 },
    /// `t` starts negative: a crouch while the wings open, then the hop at 0.
    TakingOff { t: f32, duration: f32, curve: [Vec3; 4] },
}

/// The crouch before a takeoff, while the wings open, in seconds.
const TAKEOFF_CROUCH: f32 = 0.4;

/// Highest the bird may be above the ground (or the sea next to it) to start a landing.
const LAND_REACH: f32 = 40.0;
/// The bird's body centre above the ground when it rests, by model.
#[derive(Resource)]
struct RestHeight(f32);

/// A cubic Hermite curve (start, start velocity, end, end velocity, velocities per second
/// scaled by the duration) at `s` in 0 to 1: position and velocity (per second).
fn hermite(c: &[Vec3; 4], duration: f32, s: f32) -> (Vec3, Vec3) {
    let (s2, s3) = (s * s, s * s * s);
    let p = c[0] * (2.0 * s3 - 3.0 * s2 + 1.0) + c[1] * duration * (s3 - 2.0 * s2 + s) + c[2] * (-2.0 * s3 + 3.0 * s2) + c[3] * duration * (s3 - s2);
    let v = (c[0] * (6.0 * s2 - 6.0 * s) + c[1] * duration * (3.0 * s2 - 4.0 * s + 1.0) + c[2] * (-6.0 * s2 + 6.0 * s) + c[3] * duration * (3.0 * s2 - 2.0 * s)) / duration;
    (p, v)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the bird can come down: beaches only for now. Dry sand (above the swash, so never the
/// sea, the lagoon or a river), clear of trees, not steep.
/// The map, asked where things are drawn: in render coordinates, which the moving origin
/// (`origin.rs`) keeps small. Everything the game holds at run time (the bird, the camera, the
/// rings, the starting spots) is in render coordinates; the map itself is not.
#[derive(Clone, Copy)]
struct Land<'a> {
    dem: &'a tahiti::Dem,
    o: Vec2,
}

impl<'a> Land<'a> {
    fn new(island: &'a tahiti::Island, origin: &MapOrigin) -> Self {
        Self { dem: &island.dem, o: origin.offset }
    }
    fn ground(&self, x: f32, z: f32) -> f32 {
        self.dem.ground(x + self.o.x, z + self.o.y)
    }
    fn sand(&self, x: f32, z: f32) -> f32 {
        self.dem.sand(x + self.o.x, z + self.o.y)
    }
    fn forest_cover(&self, x: f32, z: f32) -> f32 {
        self.dem.forest_cover(x + self.o.x, z + self.o.y)
    }
}

/// Moves what the game holds in render coordinates when the origin moves.
fn shift_game(mut shifted: MessageReader<OriginShifted>, mut course: Option<ResMut<Course>>, mut birds: Query<&mut Bird>) {
    for OriginShifted(delta) in shifted.read() {
        let d = Vec3::new(delta.x, 0.0, delta.y);
        if let Some(course) = course.as_mut() {
            for track in &mut course.tracks {
                track.start.translation -= d;
                for ring in &mut track.rings {
                    ring.0 -= d;
                }
            }
            for spot in &mut course.spots {
                spot.1.translation -= d;
            }
            for ring in &mut course.rings {
                ring.0 -= d;
            }
            course.start.translation -= d;
        }
        // (a curve is two points, 0 and 2, and their tangents)
        for mut bird in &mut birds {
            match &mut bird.perch {
                Perch::Landing { curve, .. } | Perch::TakingOff { curve, .. } => {
                    curve[0] -= d;
                    curve[2] -= d;
                }
                _ => {}
            }
        }
    }
}

fn landable(dem: Land, x: f32, z: f32) -> bool {
    let g = dem.ground(x, z);
    if g < 0.3 || dem.sand(x, z) < 0.6 || dem.forest_cover(x, z) > 0.12 {
        return false;
    }
    let d = 0.75;
    let gx = dem.ground(x + d, z) - dem.ground(x - d, z);
    let gz = dem.ground(x, z + d) - dem.ground(x, z - d);
    Vec2::new(gx, gz).length() / (2.0 * d) < 0.4
}

/// The ground's normal at `x`, `z` (over a bird's length).
fn ground_normal(dem: Land, x: f32, z: f32) -> Vec3 {
    let d = 0.3;
    let gx = dem.ground(x + d, z) - dem.ground(x - d, z);
    let gz = dem.ground(x, z + d) - dem.ground(x, z - d);
    Vec3::new(-gx, 2.0 * d, -gz).normalize()
}

/// Where a landing from `p` heading `forward` at `speed` would touch down: the beach ahead
/// nearest to a comfortable glide's reach, or none. (A beach is a band some tens of metres
/// wide, so the way ahead is searched closely.)
fn touchdown(dem: Land, p: Vec3, forward: Vec3, speed: f32) -> Option<Vec3> {
    let surface = dem.ground(p.x, p.z).max(0.0);
    if p.y - surface > LAND_REACH {
        return None;
    }
    let level = forward.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let reach = (speed * 1.1 + (p.y - surface) * 1.3).clamp(6.0, 80.0);
    let steps = (reach * 1.7 / 1.5) as usize;
    (3..=steps)
        .map(|i| i as f32 * 1.5)
        .filter(|d| {
            let q = p + level * *d;
            landable(dem, q.x, q.z)
        })
        .min_by(|a, b| (a - reach).abs().total_cmp(&(b - reach).abs()))
        .map(|d| {
            let q = p + level * d;
            q.with_y(dem.ground(q.x, q.z))
        })
}

#[derive(Component)]
struct Wing {
    side: f32,
    outer: bool,
}

#[derive(Component)]
struct Streamer {
    side: f32,
    mid: bool,
}

#[derive(Component)]
struct TailJoint;

/// How low the bird may skim over the sea (its centre above the mean water level).
const SKIM_FLOOR: f32 = 0.6;

/// A bit of the bird's trail on the sea: a streak of foam spreading on the water, or a drop of
/// spray thrown up behind it, glinting in the sun.
#[derive(Component)]
struct TrailBit {
    age: f32,
    life: f32,
    velocity: Vec3,
    spray: bool,
    size: f32,
}

#[derive(Resource)]
struct TrailAssets {
    foam: Handle<Mesh>,
    drop: Handle<Mesh>,
    /// Fading steps, from opaque to gone.
    foam_fade: Vec<Handle<StandardMaterial>>,
    drop_fade: Vec<Handle<StandardMaterial>>,
}

/// The rigged model's file, under the assets folder.
const RIGGED_BIRD: &str = "trade_wind/bird/tropicbird_rigged.glb";
/// Its wingspan in its own units, and the scale giving the real bird's (about 0.92 m).
const RIGGED_SPAN: f32 = 9.7;
const RIGGED_SCALE: f32 = 0.95 / RIGGED_SPAN;
/// Its body's centre (the root bone) in its own units.
const RIGGED_CENTRE: Vec3 = Vec3::new(-0.41, 1.1, -1.94);

#[derive(Component)]
struct RiggedBird;

/// The same model made ready for the ground by `docs/trade_wind/tropicbird_ground.py`
/// (straightened, centred, at the real size): the wing fold as shape keys and legs, with the
/// clips `Fold` (1 s) and `Legs` (2 s), in that order in the file. Used when it is there.
const GROUND_BIRD: &str = "trade_wind/bird/tropicbird_ground.glb";

/// The ground model's clips, sought by the game (never left to play): the fold by
/// [`Bird::fold`], the legs by [`Bird::legs`].
#[derive(Resource)]
struct BirdClips {
    graph: Handle<AnimationGraph>,
    fold: AnimationNodeIndex,
    legs: AnimationNodeIndex,
}

/// A bone of the rigged model the game moves: its rest rotation, and its parent's rotation in
/// the model (so a turn about one of the bird's axes is applied in the bone's own frame).
#[derive(Component)]
struct BoneRest {
    rest: Quat,
    parent: Quat,
}

impl BoneRest {
    /// The rest pose turned by `turn`, a rotation about the bird's own axes.
    fn pose(rest: Option<&BoneRest>, turn: Quat) -> Quat {
        match rest {
            Some(b) => b.parent.inverse() * turn * b.parent * b.rest,
            None => turn,
        }
    }
}

/// The chase camera's distances relative to the large stand-in bird (the real-size one is
/// followed closer).
#[derive(Resource)]
struct CameraScale(f32);

#[derive(Component)]
struct Ring(usize);

/// A time attack track: ring centres and the direction to fly through each, where the flight
/// starts, and the best time flown on it.
struct Track {
    name: String,
    rings: Vec<(Vec3, Vec3)>,
    start: Transform,
    best: Option<f32>,
}

/// The time attack: the tracks, the one being flown (its rings and start copied here) and the
/// run in progress.
#[derive(Resource)]
struct Course {
    tracks: Vec<Track>,
    current: usize,
    /// Free flight's starting spots round the island (name, start), the one picked, and the
    /// map they are shown on (world rectangle: min x, min z, width, depth).
    spots: Vec<(String, Transform)>,
    spot: usize,
    map: Handle<Image>,
    map_rect: Vec4,
    rings: Vec<(Vec3, Vec3)>,
    start: Transform,
    next: usize,
    time: f32,
    penalty: f32,
    missed: u32,
    best: Option<f32>,
    message: Option<(String, f32)>,
}

#[derive(Component)]
struct MenuRoot;
#[derive(Component)]
struct MenuItem(usize);
#[derive(Component)]
struct SpotMarker(usize);
#[derive(Component)]
struct Hud;
#[derive(Component)]
struct HudText;
#[derive(Component)]
struct HudCentre;
#[derive(Resource, Default)]
struct Selected(usize);

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        if !enabled() {
            return;
        }
        app.init_state::<Screen>()
            .insert_resource(GameSettings {
                motion_blur: env_or("GAME_BLUR", 1u8) != 0,
                fullscreen: env_or("GAME_FULLSCREEN", 0u8) != 0,
                invert_pitch: false,
                music: 2,
                music_level: 7,
                sfx_level: 10,
                render_height: env_or("HEIGHT", 720u32),
            })
            .init_resource::<Flight>()
            .init_resource::<Controls>()
            .init_resource::<Selected>()
            .init_resource::<Air>()
            .init_resource::<PerchSpots>()
            .init_resource::<CameraCue>()
            .add_plugins(journey::JourneyPlugin)
            .add_audio_source::<sounds::Wind>()
            .add_audio_source::<sounds::Music>()
            .add_audio_source::<sounds::BirdCall>()
            .add_systems(
                PostUpdate,
                shift_game.after(super::origin::rebase).before(bevy::transform::TransformSystems::Propagate),
            )
            .add_systems(Startup, (setup, trail_assets))
            .add_systems(Last, log_pose.run_if(|| std::env::var("GAME_LOG").is_ok()))
            .add_systems(Update, (read_controls, build_course).chain())
            .add_systems(OnEnter(Screen::Loading), spawn_loading)
            .add_systems(OnExit(Screen::Loading), despawn::<LoadingRoot>)
            .add_systems(Update, loading.after(build_course).run_if(in_state(Screen::Loading)))
            .add_systems(OnEnter(Screen::Menu), spawn_menu)
            .add_systems(OnEnter(Screen::Settings), spawn_menu)
            .add_systems(OnEnter(Screen::Tracks), spawn_menu)
            .add_systems(OnEnter(Screen::Audio), spawn_menu)
            .add_systems(OnExit(Screen::Tracks), despawn::<MenuRoot>)
            .add_systems(OnEnter(Screen::Spots), spawn_menu)
            .add_systems(OnExit(Screen::Spots), despawn::<MenuRoot>)
            .add_systems(OnEnter(Screen::Chapters), spawn_menu)
            .add_systems(OnExit(Screen::Chapters), despawn::<MenuRoot>)
            .add_systems(OnEnter(Screen::Takeoff), spawn_takeoff)
            .add_systems(OnExit(Screen::Takeoff), despawn::<LoadingRoot>)
            .add_systems(Update, takeoff.after(read_controls).run_if(in_state(Screen::Takeoff)))
            .add_systems(OnExit(Screen::Audio), despawn::<MenuRoot>)
            .add_systems(OnEnter(Screen::Results), spawn_menu)
            .add_systems(OnExit(Screen::Menu), despawn::<MenuRoot>)
            .add_systems(OnExit(Screen::Settings), despawn::<MenuRoot>)
            .add_systems(OnExit(Screen::Results), despawn::<MenuRoot>)
            .add_systems(
                Update,
                (menu_input, menu_highlight)
                    .chain()
                    .after(read_controls)
                    .run_if(not(in_state(Screen::Playing)))
                    .run_if(not(in_state(Screen::Loading)))
                    .run_if(not(in_state(Screen::Takeoff))),
            )
            .add_systems(OnEnter(Screen::Playing), start_flight)
            .add_systems(OnExit(Screen::Playing), (despawn::<Hud>, quiet))
            .add_systems(
                Update,
                (fly, autopilot, rig_bird, animate_bird, bird_clips, water_trail, chase_camera, rings, hud, pause)
                    .chain()
                    .after(read_controls)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(Update, (apply_settings, switch_resolution, apply_resolution).chain());
    }
}

fn despawn<T: Component>(mut commands: Commands, q: Query<Entity, With<T>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    asset_server: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut winds: ResMut<Assets<sounds::Wind>>,
    mut musics: ResMut<Assets<sounds::Music>>,
    mut calls: ResMut<Assets<sounds::BirdCall>>,
) {
    // Sounds: wind and music loop for the whole session, their volumes set by the game
    let wind_speed = sounds::Shared::new(0.0);
    let wind_volume = sounds::Shared::new(0.0);
    let music_volume = sounds::Shared::new(0.5);
    let music_track = sounds::Shared::new(1.0);
    commands.spawn((
        AudioPlayer(winds.add(sounds::Wind { speed: wind_speed.clone(), volume: wind_volume.clone() })),
        PlaybackSettings::LOOP,
    ));
    commands.spawn((AudioPlayer(musics.add(sounds::Music { volume: music_volume.clone(), track: music_track.clone() })), PlaybackSettings::LOOP));
    if let Ok(dir) = std::env::var("MUSIC_DUMP") {
        use bevy::audio::Decodable;
        for track in 0..3 {
            let m = sounds::Music { volume: sounds::Shared::new(0.5), track: sounds::Shared::new(track as f32) };
            sounds::dump(&format!("{dir}/music_{track}.wav"), m.decoder(), 20.0);
        }
        let w = sounds::Wind { speed: sounds::Shared::new(45.0), volume: sounds::Shared::new(1.0) };
        sounds::dump(&format!("{dir}/wind_fast.wav"), w.decoder(), 6.0);
        sounds::dump(&format!("{dir}/call.wav"), sounds::BirdCall.decoder(), 1.0);
    }
    commands.insert_resource(Sounds { wind_speed, wind_volume, music_volume, music_track, call: calls.add(sounds::BirdCall) });

    let bird_entity = commands
        .spawn((
            Bird::new(22.0, 0.0),
            Transform::from_xyz(0.0, START_HEIGHT, 0.0),
            Visibility::Hidden,
        ))
        .id();
    // The rigged, textured model (CharForge, `assets/trade_wind/bird/tropicbird_rigged.glb`),
    // at the real bird's size; `BIRD_MODEL=blender` for the one from `bird.rs`
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    let rigged = format!("{root}/assets/{RIGGED_BIRD}");
    let model = env_or("BIRD_MODEL", "rigged".to_string());
    if model == "rigged" && std::path::Path::new(&format!("{root}/assets/{GROUND_BIRD}")).exists() {
        commands.spawn((
            RiggedBird,
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(GROUND_BIRD))),
            Transform::IDENTITY,
            Visibility::Inherited,
            ChildOf(bird_entity),
        ));
        let (graph, nodes) = AnimationGraph::from_clips([
            asset_server.load(GltfAssetLabel::Animation(0).from_asset(GROUND_BIRD)),
            asset_server.load(GltfAssetLabel::Animation(1).from_asset(GROUND_BIRD)),
        ]);
        commands.insert_resource(BirdClips { graph: graphs.add(graph), fold: nodes[0], legs: nodes[1] });
        commands.insert_resource(CameraScale(0.95 / 4.5));
        // (its belly is 6 cm under its centre; it sinks a little into the sand)
        commands.insert_resource(RestHeight(env_or("BIRD_REST_Y", 0.055)));
        return;
    }
    // (`BIRD_MODEL=flight`: the flight model as it came, without legs or a wing fold)
    if (model == "rigged" || model == "flight") && std::path::Path::new(&rigged).exists() {
        let s = RIGGED_SCALE;
        commands.spawn((
            RiggedBird,
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(RIGGED_BIRD))),
            // (its body centred on the bird's position)
            Transform::from_translation(-RIGGED_CENTRE * s).with_scale(Vec3::splat(s)),
            Visibility::Inherited,
            ChildOf(bird_entity),
        ));
        commands.insert_resource(CameraScale(RIGGED_SPAN * s / 4.5));
        commands.insert_resource(RestHeight(env_or("BIRD_REST_Y", 0.075)));
        return;
    }
    commands.insert_resource(CameraScale(1.0));
    commands.insert_resource(RestHeight(env_or("BIRD_REST_Y", 0.18)));
    // The white-tailed tropicbird (Phaethon lepturus) from `bird.rs`: one skinned mesh, its
    // feathers in a generated colour and normal atlas, the bill's colour in its vertices
    let (feather_colour, feather_relief) = bird::textures(2048);
    let feathers = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(images.add(feather_colour)),
        normal_map_texture: Some(images.add(feather_relief)),
        perceptual_roughness: 0.6,
        reflectance: 0.35,
        // Feathers' sheen: highlights stretched across the barbs, along each feather (the
        // atlas runs the feathers along v, the tangents along u). `BIRD_ANISO` to test
        anisotropy_strength: env_or("BIRD_ANISO", 0.0f32),
        anisotropy_rotation: std::f32::consts::FRAC_PI_2,
        // `BIRD_MASK=1`: cut out the gaps between the feather tips (alpha-tested)
        alpha_mode: if env_or("BIRD_MASK", 0u8) != 0 { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque },
        ..default()
    });
    let gloss = materials.add(StandardMaterial { base_color: Color::srgb(0.01, 0.01, 0.012), perceptual_roughness: 0.12, ..default() });
    let eye = meshes.add(bird::eye());
    let positions = bird::joint_positions();
    let inverse_bindposes = bindposes.add(SkinnedMeshInverseBindposes::from(
        positions.iter().map(|p| Mat4::from_translation(-*p)).collect::<Vec<_>>(),
    ));
    // The skeleton: the root scaled to the bird's size, each joint at its offset from its parent
    let mut joints: Vec<Entity> = Vec::with_capacity(bird::JOINTS);
    for j in 0..bird::JOINTS {
        let (parent, local) = match bird::PARENT[j] {
            Some(p) => (joints[p], positions[j] - positions[p]),
            None => (bird_entity, Vec3::ZERO),
        };
        let mut transform = Transform::from_translation(local);
        if j == 0 {
            transform.scale = Vec3::splat(BIRD_SCALE);
        }
        let mut e = commands.spawn((transform, Visibility::Inherited, ChildOf(parent)));
        match j {
            1 | 2 => e.insert(Wing { side: 1.0, outer: j == 2 }),
            3 | 4 => e.insert(Wing { side: -1.0, outer: j == 4 }),
            5 => e.insert(TailJoint),
            6 | 7 => e.insert(Streamer { side: 1.0, mid: j == 7 }),
            8 | 9 => e.insert(Streamer { side: -1.0, mid: j == 9 }),
            _ => &mut e,
        };
        joints.push(e.id());
    }
    commands.spawn((
        Mesh3d(meshes.add(bird::mesh())),
        MeshMaterial3d(feathers),
        SkinnedMesh { inverse_bindposes, joints: joints.clone() },
        DynamicSkinnedMeshBounds,
        Transform::default(),
        Visibility::Inherited,
        ChildOf(bird_entity),
    ));
    for side in [-1.0f32, 1.0] {
        commands.spawn((
            Mesh3d(eye.clone()),
            MeshMaterial3d(gloss.clone()),
            Transform::from_translation(bird::EYE * Vec3::new(side, 1.0, 1.0)),
            ChildOf(joints[0]),
        ));
    }
}
/// Gamepad (Apple's GameController, else Bevy's) or keyboard, into [`Controls`].
fn read_controls(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut c: ResMut<Controls>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    let mut stick = Vec2::ZERO;
    let mut look = Vec2::ZERO;
    let (mut flap, mut brake) = (0.0f32, 0.0f32);
    let (mut trigger, mut dive, mut slow, mut goal) = (0.0f32, 0.0f32, 0.0f32, false);
    // Held this frame: call, skim or perch
    let mut held_more = [false; 2];
    // Held this frame: roll left, roll right, confirm, back, pause, up, down, left, right, land
    let mut held = [false; 10];
    // (Apple's GameController sees the pad: Bevy's reader is then not asked, or a centred stick
    // there would wipe this one's right stick and buttons)
    #[allow(unused_mut)]
    let mut apple_pad = false;
    #[cfg(target_os = "macos")]
    if let Some((p, _)) = super::mac_gamepad::poll() {
        apple_pad = true;
        stick = Vec2::new(p.left[0], p.left[1]);
        look = Vec2::new(p.right[0], p.right[1]);
        flap = if p.a || p.r1 { 1.0 } else { 0.0 };
        brake = if p.b || p.l1 { 1.0 } else { 0.0 };
        held = [p.l2 > 0.5, p.r2 > 0.5, p.a, p.b, p.menu, p.up, p.down, p.dpad_left, p.dpad_right, p.y];
        trigger = p.r2.max(if p.r1 { 1.0 } else { 0.0 });
        dive = p.l2;
        slow = if p.b || p.l1 { 1.0 } else { 0.0 };
        goal = p.y;
        held_more = [p.a, p.x];
    }
    if !apple_pad
        && let Some(g) = gamepads.iter().next()
    {
        stick = g.left_stick();
        look = g.right_stick();
        if g.pressed(GamepadButton::South) || g.pressed(GamepadButton::RightTrigger) {
            flap = 1.0;
        }
        if g.pressed(GamepadButton::East) || g.pressed(GamepadButton::LeftTrigger) {
            brake = 1.0;
        }
        held[0] |= g.get(GamepadButton::LeftTrigger2).unwrap_or(0.0) > 0.5;
        held[1] |= g.get(GamepadButton::RightTrigger2).unwrap_or(0.0) > 0.5;
        held[2] |= g.pressed(GamepadButton::South);
        held[3] |= g.pressed(GamepadButton::East);
        held[4] |= g.pressed(GamepadButton::Start);
        held[5] |= g.pressed(GamepadButton::DPadUp);
        held[6] |= g.pressed(GamepadButton::DPadDown);
        held[7] |= g.pressed(GamepadButton::DPadLeft);
        held[8] |= g.pressed(GamepadButton::DPadRight);
        held[9] |= g.pressed(GamepadButton::North);
        trigger = g.get(GamepadButton::RightTrigger2).unwrap_or(0.0).max(if g.pressed(GamepadButton::RightTrigger) { 1.0 } else { 0.0 });
        dive = g.get(GamepadButton::LeftTrigger2).unwrap_or(0.0);
        slow = if g.pressed(GamepadButton::East) || g.pressed(GamepadButton::LeftTrigger) { 1.0 } else { 0.0 };
        goal = g.pressed(GamepadButton::North);
        held_more = [g.pressed(GamepadButton::South), g.pressed(GamepadButton::West)];
    }
    let key = |k: &[KeyCode]| k.iter().any(|k| keys.pressed(*k));
    let axis = |neg: &[KeyCode], pos: &[KeyCode]| (key(pos) as i32 - key(neg) as i32) as f32;
    let kx = axis(&[KeyCode::ArrowLeft, KeyCode::KeyA], &[KeyCode::ArrowRight, KeyCode::KeyD]);
    let ky = axis(&[KeyCode::ArrowDown, KeyCode::KeyS], &[KeyCode::ArrowUp, KeyCode::KeyW]);
    if kx != 0.0 || ky != 0.0 {
        stick = Vec2::new(kx, ky);
    }
    if key(&[KeyCode::Space]) {
        flap = 1.0;
    }
    if key(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        brake = 1.0;
    }
    held[0] |= key(&[KeyCode::KeyQ]);
    held[1] |= key(&[KeyCode::KeyE]);
    held[2] |= key(&[KeyCode::Enter]);
    held[3] |= key(&[KeyCode::Backspace]);
    held[4] |= key(&[KeyCode::Escape]);
    held[5] |= key(&[KeyCode::ArrowUp, KeyCode::KeyW]);
    held[6] |= key(&[KeyCode::ArrowDown, KeyCode::KeyS]);
    held[7] |= key(&[KeyCode::ArrowLeft, KeyCode::KeyA]);
    held[8] |= key(&[KeyCode::ArrowRight, KeyCode::KeyD]);
    held[9] |= key(&[KeyCode::KeyL]);
    if key(&[KeyCode::Space]) {
        trigger = 1.0;
    }
    if key(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        dive = 1.0;
    }
    if key(&[KeyCode::ControlLeft, KeyCode::ControlRight]) {
        slow = 1.0;
    }
    goal |= key(&[KeyCode::KeyQ]);
    held_more[0] |= key(&[KeyCode::KeyE]);
    held_more[1] |= key(&[KeyCode::KeyF]);
    let pressed = |i: usize| held[i] && !c.held[i];
    let pressed_more = |i: usize| held_more[i] && !c.held_more[i];
    // (a dead zone: a resting stick drifts by a few percent)
    let dead = |v: f32| if v.abs() < 0.08 { 0.0 } else { (v - 0.08 * v.signum()) / 0.92 };
    *c = Controls {
        stick: Vec2::new(dead(stick.x), dead(stick.y)),
        look: Vec2::new(dead(look.x), dead(look.y)),
        flap,
        brake,
        roll_left: pressed(0),
        roll_right: pressed(1),
        land: pressed(9),
        confirm: pressed(2),
        back: pressed(3),
        pause: pressed(4),
        up: pressed(5),
        down: pressed(6),
        left: pressed(7),
        right: pressed(8),
        held,
        trigger,
        dive,
        slow,
        call: pressed_more(0),
        call_held: held_more[0],
        act: pressed_more(1),
        goal,
        held_more,
    };
}

/// Spacing of the rings along a track, and the most rings a track has (about 5 km: some three
/// minutes at the bird's cruising speed).
const RING_SPACING: f32 = 230.0;
const MAX_RINGS: usize = 22;

/// A track along `path` (world x, z): resampled every [`RING_SPACING`], smoothed so it takes the
/// land's bends without zigzagging, the rings `clearance` metres over the ground or canopy and the
/// line between them clear of it. `keep_end`: a path longer than a track keeps its end (a climb
/// to a summit) rather than its start. The flight starts 500 m before the first ring, facing it.
fn track_along(dem: &tahiti::Dem, name: &str, path: &[Vec2], clearance: f32, keep_end: bool) -> Option<Track> {
    if path.len() < 2 {
        return None;
    }
    let mut along = vec![path[0]];
    let mut carried = 0.0;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut d = a.distance(b);
        let mut from = a;
        while carried + d >= RING_SPACING {
            let t = (RING_SPACING - carried) / d;
            from = from.lerp(b, t);
            along.push(from);
            d = from.distance(b);
            carried = 0.0;
        }
        carried += d;
    }
    if along.len() > MAX_RINGS {
        along = if keep_end { along[along.len() - MAX_RINGS..].to_vec() } else { along[..MAX_RINGS].to_vec() };
    }
    if along.len() < 6 {
        return None;
    }
    let smooth: Vec<Vec2> = (0..along.len())
        .map(|i| {
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(along.len() - 1);
            (along[lo] + along[i] * 2.0 + along[hi]) / 4.0
        })
        .collect();
    let surface = |p: Vec2| dem.ground(p.x, p.y).max(0.0) + 24.0 * dem.forest_cover(p.x, p.y) * 0.85;
    let mut heights: Vec<f32> = smooth.iter().map(|p| surface(*p) + clearance).collect();
    for _ in 0..3 {
        for i in 0..smooth.len().saturating_sub(1) {
            for k in 1..10 {
                let t = k as f32 / 10.0;
                let p = smooth[i].lerp(smooth[i + 1], t);
                let line = heights[i] + (heights[i + 1] - heights[i]) * t;
                let need = surface(p) + 15.0;
                if line < need {
                    heights[i] += need - line;
                    heights[i + 1] += need - line;
                }
            }
        }
    }
    let rings: Vec<(Vec3, Vec3)> = (0..smooth.len())
        .map(|i| {
            let p = Vec3::new(smooth[i].x, heights[i], smooth[i].y);
            let prev = if i > 0 { Vec3::new(smooth[i - 1].x, heights[i - 1], smooth[i - 1].y) } else { p };
            let next = if i + 1 < smooth.len() { Vec3::new(smooth[i + 1].x, heights[i + 1], smooth[i + 1].y) } else { p };
            (p, (next - prev).normalize_or(Vec3::NEG_Z))
        })
        .collect();
    let (first, dir) = rings[0];
    let flat = dir.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let back = first - flat * 500.0;
    let start_height = (surface(back.xz()) + 40.0).max(first.y).max(if keep_end { 0.0 } else { START_HEIGHT });
    let start = Transform::from_translation(back.with_y(start_height)).looking_at(first, Vec3::Y);
    let length: f32 = rings.windows(2).map(|w| w[0].0.distance(w[1].0)).sum::<f32>() + 500.0;
    info!("Game: track {name}, {} rings over {:.1} km (about {:.0} s at 28 m/s), from {:.0}.", rings.len(), length / 1000.0, length / 28.0, start.translation);
    Some(Track { name: name.into(), rings, start, best: None })
}

/// Gradient of a field of the elevation model at `p` (central differences `h` metres apart).
fn gradient(f: impl Fn(f32, f32) -> f32, p: Vec2, h: f32) -> Vec2 {
    Vec2::new(f(p.x + h, p.y) - f(p.x - h, p.y), f(p.x, p.y + h) - f(p.x, p.y - h)) / (2.0 * h)
}

/// The Papenoo, Tahiti's largest river: from the sea up its valley between the cliffs.
fn papenoo_path(dem: &tahiti::Dem) -> Option<Vec<Vec2>> {
    let river = dem.rivers.rivers.iter().max_by(|a, b| a.points.last().map_or(0.0, |p| p.area).total_cmp(&b.points.last().map_or(0.0, |p| p.area)))?;
    Some(river.points.iter().rev().map(|p| p.xz).collect())
}

/// Along the coast from the Papenoo's mouth, 180 m off the shore, low over the sea: each step
/// turns as far towards the land as it can while keeping that distance, so it follows the
/// shoreline round its points and bays.
fn coast_path(dem: &tahiti::Dem, from: Vec2) -> Vec<Vec2> {
    let off = 180.0;
    let coast = |x: f32, z: f32| dem.coast_distance(x, z);
    // Out to sea to the line, then along it, the land on the left
    let mut p = from;
    for _ in 0..60 {
        if coast(p.x, p.y) >= off {
            break;
        }
        p += gradient(coast, p, 30.0).normalize_or(Vec2::NEG_Y) * 20.0;
    }
    let seaward = gradient(coast, p, 30.0).normalize_or(Vec2::NEG_Y);
    let mut heading = Vec2::new(seaward.y, -seaward.x);
    let turn = |v: Vec2, a: f32| Vec2::new(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
    // Which way the land is from the heading
    let side = if turn(heading, 1.5708).dot(-seaward) > 0.0 { 1.0 } else { -1.0 };
    let step = 110.0;
    let mut path = vec![p];
    for _ in 0..70 {
        let mut moved = false;
        for k in 0..19 {
            let a = side * (90.0 - 10.0 * k as f32).to_radians();
            let d = turn(heading, a);
            let q = p + d * step;
            if coast(q.x, q.y) >= off - 20.0 {
                heading = d;
                p = q;
                moved = true;
                break;
            }
        }
        if !moved {
            break;
        }
        path.push(p);
    }
    path
}

/// From the sea up to a summit: the highest point within 6 km of the coast, and the way down
/// from it by steepest descent (a valley, with a little momentum through its bends), flown
/// upwards.
fn summit_path(dem: &tahiti::Dem) -> Vec<Vec2> {
    let half = dem.half_extent();
    let mut summit = (Vec2::ZERO, f32::MIN);
    let stride = 4;
    // (on Tahiti, whatever other islands the map holds)
    let (i0, j0, columns, rows) = dem.main;
    for j in (j0..j0 + rows).step_by(stride) {
        for i in (i0..i0 + columns).step_by(stride) {
            let x = (i as f32 + 0.5) * dem.east - half.x;
            let z = (j as f32 + 0.5) * dem.south - half.y;
            let h = dem.model(x, z);
            if h > summit.1 && dem.inland_distance(x, z) < 6000.0 {
                summit = (Vec2::new(x, z), h);
            }
        }
    }
    let height = |x: f32, z: f32| dem.model(x, z);
    let mut p = summit.0;
    let mut heading = -gradient(height, p, 90.0).normalize_or(Vec2::X);
    let mut path = vec![p];
    for _ in 0..400 {
        let down = -gradient(height, p, 90.0).normalize_or(heading);
        heading = (heading * 0.6 + down * 0.4).normalize_or(down);
        p += heading * 50.0;
        path.push(p);
        if dem.model(p.x, p.y) <= 0.0 {
            break;
        }
    }
    path.reverse();
    path
}

/// Free flight's starting spots: five points round the coast (the Papenoo's mouth, where the
/// time attack starts, and four found along rays from the island's middle), each 700 m out to sea,
/// 130 m up, facing the island; and the map they are picked on: the island's relief, shaded from
/// the north-west, its lagoon and the deep sea.
fn spots_and_map(dem: &tahiti::Dem, papenoo: Transform, images: &mut Assets<Image>) -> (Vec<(String, Transform)>, Handle<Image>, Vec4) {
    let half = dem.half_extent();
    // The land's middle and extent
    let (mut sum, mut count) = (Vec2::ZERO, 0.0f32);
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    let stride = 6;
    // (the middle is Tahiti's, the extent that of all the land on the map)
    let (i0, j0, columns, rows) = dem.main;
    for j in (0..dem.height).step_by(stride) {
        for i in (0..dem.width).step_by(stride) {
            let p = Vec2::new((i as f32 + 0.5) * dem.east - half.x, (j as f32 + 0.5) * dem.south - half.y);
            if dem.model(p.x, p.y) > 0.5 {
                if (i0..i0 + columns).contains(&i) && (j0..j0 + rows).contains(&j) {
                    sum += p;
                    count += 1.0;
                }
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
    }
    let middle = sum / count.max(1.0);
    let face = |at: Vec3| {
        let target = Vec3::new(middle.x, START_HEIGHT, middle.y);
        Transform::from_translation(at).looking_at(target, Vec3::Y)
    };
    let mut spots = vec![("North shore, the Papenoo".to_string(), papenoo)];
    // Out from the middle until 1.5 km of open sea: the coast is the last land before it
    for (name, yaw) in [("West coast, Papeete", 285.0f32), ("South-west coast", 215.0), ("East coast", 65.0)] {
        let dir = Vec2::new(yaw.to_radians().sin(), -yaw.to_radians().cos());
        let mut coast = middle;
        let mut sea_run = 0.0;
        let mut d = 0.0;
        while d < 60_000.0 && sea_run < 1500.0 {
            let p = middle + dir * d;
            if dem.model(p.x, p.y) > 0.5 {
                coast = p;
                sea_run = 0.0;
            } else {
                sea_run += 100.0;
            }
            d += 100.0;
        }
        let at = coast + dir * 700.0;
        spots.push((name.to_string(), face(Vec3::new(at.x, START_HEIGHT, at.y))));
    }
    // Tahiti Iti: off Teahupo'o, as the photograph of the break (`VIEW=teahupoo`), looking up
    // the coast past the Hava'e pass
    let yaw = 21.0f32.to_radians();
    let teahupoo = Transform::from_xyz(11_700.0, START_HEIGHT, 18_450.0).looking_to(Vec3::new(yaw.sin(), 0.0, -yaw.cos()), Vec3::Y);
    spots.insert(3, ("Tahiti Iti, Teahupo'o".to_string(), teahupoo));
    // The other islands, where the map has them: 700 m off the shore that faces Tahiti
    for (name, lat, lon) in [("Moorea", -17.535, -149.83), ("Tetiaroa", -17.005, -149.56), ("Maiao", -17.655, -150.63)] {
        let centre = dem.world_at(lat, lon);
        let dir = (middle - centre).normalize_or(Vec2::X);
        let (mut coast, mut sea_run, mut d) = (None, 0.0, 0.0);
        while d < 15_000.0 && sea_run < 1500.0 {
            let p = centre + dir * d;
            if dem.model(p.x, p.y) > 0.5 {
                coast = Some(p);
                sea_run = 0.0;
            } else {
                sea_run += 100.0;
            }
            d += 100.0;
        }
        if let Some(coast) = coast {
            let at = coast + dir * 700.0;
            let at = Vec3::new(at.x, START_HEIGHT, at.y);
            let spot = Transform::from_translation(at).looking_at(Vec3::new(centre.x, START_HEIGHT, centre.y), Vec3::Y);
            spots.push((name.to_string(), spot));
        }
    }
    // The map: the land's extent and 2 km round it, 520 pixels wide
    let lo = lo - Vec2::splat(2000.0);
    let size = (hi + Vec2::splat(2000.0)) - lo;
    let w = 520usize;
    let h = ((w as f32) * size.y / size.x).round() as usize;
    let mut data = vec![0u8; w * h * 4];
    let light = Vec3::new(-0.6, 0.7, -0.4).normalize();
    for y in 0..h {
        for x in 0..w {
            let p = lo + Vec2::new((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32) * size;
            let height = dem.model(p.x, p.y);
            let c = if height > 0.5 {
                let e = size.x / w as f32;
                let gx = (dem.model(p.x + e, p.y) - dem.model(p.x - e, p.y)) / (2.0 * e);
                let gz = (dem.model(p.x, p.y + e) - dem.model(p.x, p.y - e)) / (2.0 * e);
                let n = Vec3::new(-gx, 1.0, -gz).normalize();
                let shade = (n.dot(light) * 0.75 + 0.35).clamp(0.2, 1.2);
                // Green lowlands to olive and brown heights
                let t = (height / 1800.0).clamp(0.0, 1.0);
                let base = Vec3::new(0.22, 0.42, 0.18).lerp(Vec3::new(0.45, 0.42, 0.28), t);
                base * shade
            } else {
                let coast = dem.coast_distance(p.x, p.y);
                let lagoon = coast < dem.reef_distance(p.x, p.y);
                if lagoon {
                    Vec3::new(0.25, 0.62, 0.66)
                } else {
                    Vec3::new(0.05, 0.16, 0.3).lerp(Vec3::new(0.03, 0.08, 0.18), (coast / 6000.0).clamp(0.0, 1.0))
                }
            };
            let srgb = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
            data[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[srgb(c.x), srgb(c.y), srgb(c.z), 255]);
        }
    }
    let image = Image::new(
        bevy::render::render_resource::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    (spots, images.add(image), Vec4::new(lo.x, lo.y, size.x, size.y))
}

/// The time attack's tracks, once the island is loaded; the menu's backdrop at the first one's
/// start.
fn build_course(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    island: Option<Res<tahiti::Island>>,
    course: Option<Res<Course>>,
    mut flight: ResMut<Flight>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    origin: Res<MapOrigin>,
) {
    let (Some(island), None) = (island, course) else {
        return;
    };
    let dem = &island.dem;
    let Some(papenoo) = papenoo_path(dem) else {
        return;
    };
    let mut tracks = Vec::new();
    tracks.extend(track_along(dem, "Papenoo valley", &papenoo, 35.0, false));
    tracks.extend(track_along(dem, "North coast", &coast_path(dem, papenoo[0]), 22.0, false));
    tracks.extend(track_along(dem, "Summit climb", &summit_path(dem), 45.0, true));
    if tracks.is_empty() {
        return;
    }
    let (mut spots, map, map_rect) = spots_and_map(dem, tracks[0].start, &mut images);
    // Found on the map, kept where they are drawn (see `Land`)
    let o = origin.vec3();
    for track in &mut tracks {
        track.start.translation -= o;
        for ring in &mut track.rings {
            ring.0 -= o;
        }
    }
    for spot in &mut spots {
        spot.1.translation -= o;
    }
    let (rings, start) = (tracks[0].rings.clone(), tracks[0].start);
    commands.insert_resource(Course {
        tracks,
        current: 0,
        spots,
        spot: 0,
        map,
        map_rect,
        rings,
        start,
        next: 0,
        time: 0.0,
        penalty: 0.0,
        missed: 0,
        best: None,
        message: None,
    });
    // The menu's backdrop: the view from the start, out at sea towards the valley
    if let Ok(mut camera) = cameras.single_mut() {
        *camera = Transform::from_translation(start.translation - start.forward() * 8.0 + Vec3::Y * 2.0)
            .looking_at(start.translation + start.forward() * 40.0, Vec3::Y);
    }
    // `GAME_START=free` or `time` (`GAME_TRACK` its index): straight into a flight
    match env_or("GAME_START", String::new()).as_str() {
        "free" => flight.pending = Some(Mode::Free),
        "time" => flight.pending = Some(Mode::TimeAttack),
        _ => {}
    }
    // `JOURNEY=chapter[,beat]`: straight into the journey there
    if std::env::var("JOURNEY").is_ok() {
        flight.pending = Some(Mode::Journey);
    }
    // `GAME_CHAPTER=n`: as if chapter n had been picked in the menu's list of chapters
    if let Ok(n) = std::env::var("GAME_CHAPTER")
        && let Ok(n) = n.parse::<usize>()
    {
        journey::start_at(n);
        flight.pending = Some(Mode::Journey);
    }
    // (the loading screen then goes to the menu, or straight into that flight)
}

impl Course {
    /// Makes track `i` the one flown.
    fn select(&mut self, i: usize) {
        let i = i.min(self.tracks.len() - 1);
        self.current = i;
        self.rings = self.tracks[i].rings.clone();
        self.start = self.tracks[i].start;
        self.best = self.tracks[i].best;
    }
}

/// Where a flight of `mode` starts: the picked spot, or the time attack track's start.
fn flight_start(mode: Mode, course: &Course) -> Transform {
    match mode {
        Mode::Free => course.spots.get(course.spot).map_or(course.start, |s| s.1),
        Mode::TimeAttack | Mode::Journey => course.start,
    }
}

/// How long the takeoff card holds, for the trees round the start to stream in (`TAKEOFF_SECS`).
fn takeoff_secs() -> f32 {
    env_or("TAKEOFF_SECS", 6.0f32)
}

/// The takeoff card, and the camera already at the start behind the bird's place, so the trees
/// and terrain there stream in while it shows.
fn spawn_takeoff(
    mut commands: Commands,
    flight: Res<Flight>,
    course: Option<Res<Course>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    let (Some(mode), Some(course)) = (flight.pending, course) else {
        return;
    };
    let start = flight_start(mode, &course);
    if let Ok(mut camera) = cameras.single_mut() {
        camera.translation = start.translation - start.forward() * 8.0 + Vec3::Y * 2.0;
        camera.look_at(start.translation, Vec3::Y);
    }
    let place = match mode {
        Mode::Free => course.spots.get(course.spot).map_or(String::new(), |s| s.0.clone()),
        Mode::TimeAttack => course.tracks.get(course.current).map_or(String::new(), |t| t.name.clone()),
        Mode::Journey => String::new(),
    };
    commands
        .spawn((
            LoadingRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(18.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.01, 0.025, 0.045)),
            GlobalZIndex(10),
        ))
        .with_children(|m| {
            m.spawn((Text::new(place), TextFont { font_size: bevy::text::FontSize::Px(48.0), ..default() }, TextColor(Color::srgb(1.0, 0.97, 0.9))));
            m.spawn((
                Text::new("Taking off"),
                TextFont { font_size: bevy::text::FontSize::Px(20.0), ..default() },
                TextColor(Color::srgba(0.85, 0.88, 0.9, 0.8)),
            ));
            m.spawn((
                Node { width: Val::Px(360.0), height: Val::Px(4.0), margin: UiRect::top(Val::Px(12.0)), ..default() },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
            ))
            .with_children(|b| {
                b.spawn((LoadingBar, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(1.0, 0.8, 0.35))));
            });
        });
}

fn takeoff(
    time: Res<Time>,
    mut elapsed: Local<f32>,
    mut next: ResMut<NextState<Screen>>,
    mut bars: Query<&mut Node, With<LoadingBar>>,
) {
    *elapsed += time.delta_secs();
    let progress = (*elapsed / takeoff_secs().max(0.1)).min(1.0);
    for mut bar in &mut bars {
        bar.width = Val::Percent(progress * 100.0);
    }
    if progress >= 1.0 {
        *elapsed = 0.0;
        next.set(Screen::Playing);
    }
}

#[derive(Component)]
struct LoadingRoot;
#[derive(Component)]
struct LoadingBar;
#[derive(Component)]
struct LoadingText;

fn spawn_loading(mut commands: Commands) {
    commands
        .spawn((
            LoadingRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(18.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.01, 0.025, 0.045)),
            // Above the menu and HUD
            GlobalZIndex(10),
        ))
        .with_children(|m| {
            m.spawn((Text::new("TRADE WIND"), TextFont { font_size: bevy::text::FontSize::Px(64.0), ..default() }, TextColor(Color::srgb(1.0, 0.97, 0.9))));
            m.spawn((
                LoadingText,
                Text::new("Raising the island from the sea"),
                TextFont { font_size: bevy::text::FontSize::Px(20.0), ..default() },
                TextColor(Color::srgba(0.85, 0.88, 0.9, 0.8)),
            ));
            m.spawn((
                Node { width: Val::Px(360.0), height: Val::Px(4.0), margin: UiRect::top(Val::Px(12.0)), ..default() },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)),
            ))
            .with_children(|b| {
                b.spawn((LoadingBar, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(1.0, 0.8, 0.35))));
            });
        });
}

/// The loading screen's clock: from when the island is in (its course built), `LOADING_SECS`
/// (10) for the forest to stream in around the first view; then the menu, or the flight that
/// `GAME_START` asked for.
fn loading(
    time: Res<Time>,
    course: Option<Res<Course>>,
    flight: Res<Flight>,
    mut since: Local<Option<f32>>,
    mut next: ResMut<NextState<Screen>>,
    mut bars: Query<&mut Node, With<LoadingBar>>,
    mut texts: Query<&mut Text, With<LoadingText>>,
) {
    let now = time.elapsed_secs();
    let progress = match (course, *since) {
        (None, _) => 0.08 * (1.0 - (-now / 20.0).exp()),
        (Some(_), None) => {
            *since = Some(now);
            0.08
        }
        (Some(_), Some(start)) => 0.08 + 0.92 * ((now - start) / env_or("LOADING_SECS", 15.0f32).max(0.1)).min(1.0),
    };
    for mut bar in &mut bars {
        bar.width = Val::Percent(progress * 100.0);
    }
    for mut text in &mut texts {
        let label = if progress < 0.08 + 1e-4 {
            "Raising the island from the sea"
        } else if progress < 0.55 {
            "Growing the forest"
        } else {
            "Waiting for the trade wind"
        };
        if text.0 != label {
            text.0 = label.into();
        }
    }
    if progress >= 1.0 {
        // (`GAME_MENU=spots` opens the free flight map instead of the menu, to look at it)
        next.set(if flight.pending.is_some() {
            Screen::Playing
        } else if env_or("GAME_MENU", String::new()) == "spots" {
            Screen::Spots
        } else if env_or("GAME_MENU", String::new()) == "chapters" {
            Screen::Chapters
        } else {
            Screen::Menu
        });
    }
}

fn level_bar(level: u8) -> String {
    let filled = level.min(10) as usize;
    format!("{}{}  {:>3} %", "\u{25A0}".repeat(filled), "\u{25A1}".repeat(10 - filled), level.min(10) as u32 * 10)
}

fn menu_items(screen: Screen, flight: &Flight, settings: &GameSettings, course: Option<&Course>) -> Vec<String> {
    let on = |b: bool| if b { "On" } else { "Off" };
    match screen {
        Screen::Settings => vec![
            format!("Motion blur: {}", on(settings.motion_blur)),
            format!("Invert pitch: {}", on(settings.invert_pitch)),
            format!("Display: {}", if settings.fullscreen { "Fullscreen" } else { "Windowed" }),
            format!("Render resolution: {}p  (shown at 1440p)", settings.render_height),
            "Audio".into(),
            "Back".into(),
        ],
        Screen::Audio => vec![
            format!("Music: {}", ["Off", "Island strum", "Lagoon", "Drift"][settings.music as usize % 4]),
            format!("Music volume   {}", level_bar(settings.music_level)),
            format!("Effects volume   {}", level_bar(settings.sfx_level)),
            "Back".into(),
        ],
        Screen::Tracks => {
            let mut items: Vec<String> = course
                .map(|c| {
                    c.tracks
                        .iter()
                        .map(|t| match t.best {
                            Some(b) => format!("{}   best {}", t.name, clock(b)),
                            None => t.name.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            items.push("Back".into());
            items
        }
        Screen::Results => vec!["Fly again".into(), "Menu".into()],
        Screen::Chapters => {
            let mut items: Vec<String> = journey::CHAPTERS.iter().map(|c| c.to_string()).collect();
            items.push("Back".into());
            items
        }
        Screen::Spots => {
            let mut items: Vec<String> = course.map(|c| c.spots.iter().map(|s| s.0.clone()).collect()).unwrap_or_default();
            items.push("Back".into());
            items
        }
        _ => {
            let mut items = Vec::new();
            if flight.active.is_some() {
                items.push("Resume".to_string());
            }
            items.push(if journey::saved_chapter() > 0 { "Continue the journey" } else { "The journey" }.to_string());
            if journey::saved_chapter() > 0 {
                items.push("The journey, from the start".to_string());
            }
            items.extend(["Chapters", "Free flight", "Time attack", "Settings", "Quit"].map(String::from));
            items
        }
    }
}

fn spawn_menu(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    flight: Res<Flight>,
    settings: Res<GameSettings>,
    course: Option<Res<Course>>,
    mut selected: ResMut<Selected>,
    origin: Res<MapOrigin>,
) {
    selected.0 = 0;
    let screen = *screen.get();
    let (title, subtitle) = match screen {
        Screen::Settings => ("Settings".to_string(), String::new()),
        Screen::Audio => ("Audio".to_string(), "Left and right to change a level".to_string()),
        Screen::Tracks => ("Time attack".to_string(), "Pick a track".to_string()),
        Screen::Spots => ("Free flight".to_string(), "Pick where to start".to_string()),
        Screen::Chapters => ("The journey".to_string(), "Begin at any chapter".to_string()),
        Screen::Results => {
            let c = course.as_deref();
            let total = c.map_or(0.0, |c| c.time + c.penalty);
            let best = c.and_then(|c| c.best).map_or(String::new(), |b| format!("   best {}", clock(b)));
            (
                format!("Finish  {}", clock(total)),
                format!("{} rings missed (+{:.0} s){best}", c.map_or(0, |c| c.missed), c.map_or(0.0, |c| c.penalty)),
            )
        }
        _ => ("TRADE WIND".to_string(), "Tahiti, as a white-tailed tropicbird".to_string()),
    };
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(14.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.02, 0.05, 0.35)),
        ))
        .with_children(|m| {
            m.spawn((Text::new(title), TextFont { font_size: bevy::text::FontSize::Px(64.0), ..default() }, TextColor(Color::srgb(1.0, 0.97, 0.9))));
            if !subtitle.is_empty() {
                m.spawn((Text::new(subtitle), TextFont { font_size: bevy::text::FontSize::Px(22.0), ..default() }, TextColor(Color::srgb(0.85, 0.88, 0.9))));
            }
            m.spawn(Node { height: Val::Px(24.0), ..default() });
            // Free flight: the map, its spots marked
            if let (Screen::Spots, Some(c)) = (screen, course.as_deref()) {
                let width = 520.0;
                let height = width * c.map_rect.w / c.map_rect.z;
                m.spawn((
                    Node {
                        width: Val::Px(width),
                        height: Val::Px(height),
                        margin: UiRect::bottom(Val::Px(18.0)),
                        border_radius: BorderRadius::all(Val::Px(10.0)),
                        ..default()
                    },
                    ImageNode::new(c.map.clone()),
                ))
                .with_children(|map| {
                    for (i, (_, start)) in c.spots.iter().enumerate() {
                        let u = (start.translation.x + origin.offset.x - c.map_rect.x) / c.map_rect.z;
                        let v = (start.translation.z + origin.offset.y - c.map_rect.y) / c.map_rect.w;
                        map.spawn((
                            SpotMarker(i),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Percent(u * 100.0),
                                top: Val::Percent(v * 100.0),
                                width: Val::Px(14.0),
                                height: Val::Px(14.0),
                                margin: UiRect { left: Val::Px(-7.0), top: Val::Px(-7.0), ..default() },
                                border: UiRect::all(Val::Px(2.0)),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                            BackgroundColor(Color::srgb(1.0, 1.0, 1.0)),
                            BorderColor::all(Color::srgb(0.1, 0.1, 0.1)),
                        ));
                    }
                });
            }
            for (i, item) in menu_items(screen, &flight, &settings, course.as_deref()).into_iter().enumerate() {
                m.spawn((MenuItem(i), Text::new(item), TextFont { font_size: bevy::text::FontSize::Px(34.0), ..default() }, TextColor(Color::WHITE)));
            }
            m.spawn(Node { height: Val::Px(30.0), ..default() });
            m.spawn((
                Text::new("D-pad or arrows to choose, Cross or Enter to select"),
                TextFont { font_size: bevy::text::FontSize::Px(16.0), ..default() },
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6)),
            ));
        });
}

fn menu_highlight(
    selected: Res<Selected>,
    screen: Res<State<Screen>>,
    flight: Res<Flight>,
    settings: Res<GameSettings>,
    course: Option<Res<Course>>,
    mut items: Query<(&MenuItem, &mut Text, &mut TextColor)>,
    mut markers: Query<(&SpotMarker, &mut Node, &mut BackgroundColor)>,
) {
    for (marker, mut node, mut colour) in &mut markers {
        let chosen = marker.0 == selected.0;
        let size = if chosen { 22.0 } else { 14.0 };
        node.width = Val::Px(size);
        node.height = Val::Px(size);
        node.margin = UiRect { left: Val::Px(-size / 2.0), top: Val::Px(-size / 2.0), ..default() };
        colour.0 = if chosen { Color::srgb(1.0, 0.8, 0.35) } else { Color::srgb(1.0, 1.0, 1.0) };
    }
    let labels = menu_items(*screen.get(), &flight, &settings, course.as_deref());
    for (item, mut text, mut colour) in &mut items {
        let label = labels.get(item.0).cloned().unwrap_or_default();
        let chosen = item.0 == selected.0;
        text.0 = if chosen { format!(">  {label}  <") } else { label };
        colour.0 = if chosen { Color::srgb(1.0, 0.8, 0.35) } else { Color::srgba(1.0, 1.0, 1.0, 0.85) };
    }
}

fn menu_input(
    controls: Res<Controls>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
    mut selected: ResMut<Selected>,
    mut flight: ResMut<Flight>,
    mut settings: ResMut<GameSettings>,
    mut course: Option<ResMut<Course>>,
    mut exit: MessageWriter<AppExit>,
) {
    let screen = *screen.get();
    let items = menu_items(screen, &flight, &settings, course.as_deref());
    if controls.up {
        selected.0 = (selected.0 + items.len() - 1) % items.len();
    }
    if controls.down {
        selected.0 = (selected.0 + 1) % items.len();
    }
    // Levels: left and right (and select, which steps up and wraps round)
    if screen == Screen::Audio && (controls.left || controls.right) {
        let step = |v: u8| if controls.right { (v + 1).min(10) } else { v.saturating_sub(1) };
        match selected.0 {
            1 => settings.music_level = step(settings.music_level),
            2 => settings.sfx_level = step(settings.sfx_level),
            _ => {}
        }
    }
    if controls.back || controls.pause {
        match screen {
            Screen::Audio => next.set(Screen::Settings),
            Screen::Settings | Screen::Results | Screen::Tracks | Screen::Spots | Screen::Chapters => next.set(Screen::Menu),
            Screen::Menu if flight.active.is_some() => next.set(Screen::Playing),
            _ => {}
        }
        return;
    }
    if !controls.confirm {
        return;
    }
    let label = items[selected.0].as_str();
    match screen {
        Screen::Settings => match selected.0 {
            0 => settings.motion_blur = !settings.motion_blur,
            1 => settings.invert_pitch = !settings.invert_pitch,
            2 => settings.fullscreen = !settings.fullscreen,
            3 => {
                settings.render_height = match settings.render_height {
                    h if h < 900 => 900,
                    h if h < 1080 => 1080,
                    _ => 720,
                }
            }
            4 => next.set(Screen::Audio),
            _ => next.set(Screen::Menu),
        },
        Screen::Audio => match selected.0 {
            0 => settings.music = (settings.music + 1) % 4,
            1 => settings.music_level = (settings.music_level + 1) % 11,
            2 => settings.sfx_level = (settings.sfx_level + 1) % 11,
            _ => next.set(Screen::Settings),
        },
        Screen::Tracks => {
            let count = course.as_ref().map_or(0, |c| c.tracks.len());
            if selected.0 < count {
                if let Some(c) = course.as_mut() {
                    c.select(selected.0);
                }
                flight.pending = Some(Mode::TimeAttack);
                next.set(Screen::Takeoff);
            } else {
                next.set(Screen::Menu);
            }
        }
        Screen::Chapters => {
            if selected.0 < journey::CHAPTERS.len() {
                journey::start_at(selected.0);
                flight.pending = Some(Mode::Journey);
                next.set(Screen::Playing);
            } else {
                next.set(Screen::Menu);
            }
        }
        Screen::Spots => {
            let count = course.as_ref().map_or(0, |c| c.spots.len());
            if selected.0 < count {
                if let Some(c) = course.as_mut() {
                    c.spot = selected.0;
                }
                flight.pending = Some(Mode::Free);
                next.set(Screen::Takeoff);
            } else {
                next.set(Screen::Menu);
            }
        }
        Screen::Results => {
            if selected.0 == 0 {
                flight.pending = Some(Mode::TimeAttack);
                next.set(Screen::Takeoff);
            } else {
                flight.active = None;
                next.set(Screen::Menu);
            }
        }
        _ => match label {
            "Resume" => next.set(Screen::Playing),
            "The journey" | "Continue the journey" => {
                flight.pending = Some(Mode::Journey);
                next.set(Screen::Playing);
            }
            "The journey, from the start" => {
                journey::forget_save();
                flight.pending = Some(Mode::Journey);
                next.set(Screen::Playing);
            }
            "Chapters" => next.set(Screen::Chapters),
            "Free flight" => next.set(Screen::Spots),
            "Time attack" => next.set(Screen::Tracks),
            "Settings" => next.set(Screen::Settings),
            "Quit" => {
                exit.write(AppExit::Success);
            }
            _ => {}
        },
    }
}

/// The render resolution follows the setting (with MetalFX: the image the 3D camera draws
/// into is resized, and the scaler remade for it).
#[cfg(target_os = "macos")]
fn apply_resolution(settings: Res<GameSettings>, mut images: ResMut<Assets<Image>>, fx: Option<ResMut<crate::metalfx::MetalFxImages>>) {
    if let Some(mut fx) = fx
        && fx.input_size.y != settings.render_height.min(fx.output_size.y)
    {
        crate::metalfx::set_input_height(&mut images, &mut fx, settings.render_height);
    }
}

#[cfg(not(target_os = "macos"))]
fn apply_resolution() {}

/// `RENDER_SWITCH=height`: the setting is changed to that 25 seconds in, as the menu would
/// (to check the change while running, where no key can be pressed).
fn switch_resolution(time: Res<Time>, mut settings: ResMut<GameSettings>) {
    if time.elapsed_secs() > 25.0
        && let Ok(h) = std::env::var("RENDER_SWITCH")
        && let Ok(h) = h.parse::<u32>()
        && settings.render_height != h
    {
        settings.render_height = h;
    }
}

/// Motion blur and music follow the settings.
fn apply_settings(
    mut commands: Commands,
    settings: Res<GameSettings>,
    flight: Res<Flight>,
    air: Res<Air>,
    screen: Res<State<Screen>>,
    cameras: Query<(Entity, Has<MotionBlur>), With<Camera3d>>,
    sounds: Option<Res<Sounds>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut ui_scale: ResMut<UiScale>,
) {
    use bevy::window::{MonitorSelection, WindowMode};
    if let Ok(mut window) = windows.single_mut() {
        let mode = if settings.fullscreen { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
        if window.mode != mode {
            window.mode = mode;
        }
        // The menus and HUD keep their size relative to the screen (laid out for 1440 high)
        let scale = window.physical_height() as f32 / 1440.0;
        if scale > 0.0 && (ui_scale.0 - scale).abs() > 1e-3 {
            ui_scale.0 = scale;
        }
    }
    let playing = *screen.get() == Screen::Playing;
    for (camera, has) in &cameras {
        let want = settings.motion_blur && playing;
        if want && !has {
            commands.entity(camera).insert((
                MotionBlur { shutter_angle: 0.25, samples: 3, ..default() },
                DepthPrepass,
                MotionVectorPrepass,
            ));
        } else if !want && has {
            commands.entity(camera).remove::<MotionBlur>();
        }
    }
    if let Some(s) = sounds {
        // (the journey has its own score: the tunes of the other modes are not played over it)
        let tunes = settings.music > 0 && flight.active != Some(Mode::Journey);
        s.music_volume.set(if tunes { 0.7 * settings.music_level as f32 / 10.0 } else { 0.0 });
        // The wind only while flying, at the effects level
        s.wind_volume.set(if playing { settings.sfx_level as f32 / 10.0 * (1.0 + 0.7 * air.asked) } else { 0.0 });
        s.music_track.set(settings.music.saturating_sub(1) as f32);
    }
}

fn start_flight(
    mut commands: Commands,
    island: Option<Res<tahiti::Island>>,
    rest: Option<Res<RestHeight>>,
    settings: Res<GameSettings>,
    mut flight: ResMut<Flight>,
    course: Option<ResMut<Course>>,
    mut birds: Query<(&mut Bird, &mut Transform, &mut Visibility), Without<Camera3d>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    rings: Query<Entity, With<Ring>>,
    sounds: Res<Sounds>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    origin: Res<MapOrigin>,
) {
    let island = island.as_ref().map(|i| Land::new(i, &origin));
    sounds.wind_volume.set(1.0);
    spawn_hud(&mut commands);
    let Some(mode) = flight.pending.take() else {
        // Resuming
        return;
    };
    let Some(mut course) = course else {
        return;
    };
    flight.active = Some(mode);
    if mode == Mode::Journey {
        commands.insert_resource(journey::Begin);
    }
    if let Ok(track) = std::env::var("GAME_TRACK") {
        if let Ok(i) = track.parse::<usize>() {
            course.select(i);
        }
    }
    let Ok((mut bird, mut transform, mut visibility)) = birds.single_mut() else {
        return;
    };
    // `GAME_SPOT=n`: free flight from the n-th starting spot (5 Moorea, 6 Tetiaroa, 7 Maiao)
    if let Ok(spot) = std::env::var("GAME_SPOT")
        && let Ok(i) = spot.parse::<usize>()
    {
        course.spot = i.min(course.spots.len().saturating_sub(1));
    }
    *transform = flight_start(mode, &course);
    // `GAME_POSE=x,y,z,yaw`: start there (map coordinates), heading `yaw` degrees (0 north,
    // 90 east), level
    if let Ok(pose) = std::env::var("GAME_POSE") {
        let v: Vec<f32> = pose.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if v.len() == 4 {
            let yaw = v[3].to_radians();
            transform.translation = origin.render(Vec3::new(v[0], v[1], v[2]));
            transform.look_to(Vec3::new(yaw.sin(), 0.0, -yaw.cos()), Vec3::Y);
        }
    }
    // `GAME_SKIM=1`: start skimming the sea (to look at the water trail)
    if env_or("GAME_SKIM", 0u8) != 0 {
        transform.translation.y = SKIM_FLOOR + 0.15;
        // (heading out to sea, away from the island)
        transform.rotate_y(std::f32::consts::PI);
        let level = transform.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        transform.look_to(level, Vec3::Y);
    }
    *bird = Bird::new(24.0, 1.0);
    // `GAME_REST=1`: start resting on the first beach ahead (to look at the bird on the
    // ground, and at takeoffs)
    if env_or("GAME_REST", 0u8) != 0
        && let Some(island) = island.as_ref()
    {
        let level = transform.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        let found = (0..4000).map(|i| transform.translation + level * (i as f32 * 1.0)).find(|q| landable(*island, q.x, q.z));
        if let Some(q) = found {
            transform.translation = q.with_y(island.ground(q.x, q.z) + rest.as_ref().map_or(0.075, |r| r.0));
            transform.look_to(level, Vec3::Y);
            info!("GAME_REST: resting at {} (render), ground {:.2}, sand {:.2}.", transform.translation, island.ground(q.x, q.z), island.sand(q.x, q.z));
            bird.perch = Perch::Resting { heading: level, since: 5.0, turn: 0.0 };
            bird.fold = 1.0;
            bird.legs = 2.0;
            bird.speed = 0.0;
        } else {
            warn!("GAME_REST: no beach ahead of the start");
        }
    }
    *visibility = Visibility::Inherited;
    if let Ok(mut camera) = cameras.single_mut() {
        camera.translation = transform.translation - transform.forward() * 8.0 + Vec3::Y * 2.0;
        camera.look_at(transform.translation, Vec3::Y);
    }
    // The tropicbird's call as it sets off
    commands.spawn((
        AudioPlayer(sounds.call.clone()),
        PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(settings.sfx_level as f32 / 10.0)),
    ));
    for e in &rings {
        commands.entity(e).despawn();
    }
    course.next = 0;
    course.time = 0.0;
    course.penalty = 0.0;
    course.missed = 0;
    course.message = None;
    if mode == Mode::TimeAttack {
        course.message = Some(("Fly through the rings!".into(), 2.5));
        let torus = meshes.add(Torus { minor_radius: 0.45, major_radius: RING_RADIUS }.mesh().minor_resolution(12).major_resolution(48));
        let last = course.rings.len() - 1;
        for (i, (centre, dir)) in course.rings.iter().enumerate() {
            let colour = if i == last { Color::srgb(1.0, 0.3, 0.25) } else { Color::srgb(1.0, 0.78, 0.25) };
            commands.spawn((
                Ring(i),
                Mesh3d(torus.clone()),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: colour,
                    emissive: LinearRgba::from(colour) * 6.0,
                    unlit: true,
                    ..default()
                })),
                Transform::from_translation(*centre).with_rotation(Quat::from_rotation_arc(Vec3::Y, *dir)),
                bevy::light::NotShadowCaster,
            ));
        }
    }
}

fn quiet(sounds: Res<Sounds>) {
    sounds.wind_volume.set(0.0);
}

fn pause(controls: Res<Controls>, mut next: ResMut<NextState<Screen>>) {
    if controls.pause {
        next.set(Screen::Menu);
    }
}

/// The flight: an arcade model of a gliding seabird. Roll and pitch from the stick, turns
/// from the bank, speed from flapping, gravity along the path (dives gain speed, climbs lose
/// it) and drag; a stall drops the nose; the canopy, the sea and the 2000 m ceiling bound it.
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    controls: Res<Controls>,
    settings: Res<GameSettings>,
    island: Option<Res<tahiti::Island>>,
    sounds: Res<Sounds>,
    rest: Option<Res<RestHeight>>,
    mut course: Option<ResMut<Course>>,
    mut birds: Query<(&mut Bird, &mut Transform)>,
    origin: Res<MapOrigin>,
    mut marks: ResMut<tahiti::SandMarks>,
    flight: Res<Flight>,
    mut air: ResMut<Air>,
    spots: Res<PerchSpots>,
    swell: Res<journey_air::Swell>,
) {
    let dem = island.as_ref().map(|i| i.dem.clone());
    let island = island.as_ref().map(|i| Land::new(i, &origin));
    let dt = time.delta_secs().min(0.05);
    let journey = flight.active == Some(Mode::Journey);
    air.hit = false;
    // What it leaves in the sand at `p` (render coordinates), heading along `h`
    // (off unless `SAND_MARKS=1`, with the shuffle that makes most of them: set aside for now.
    // The marks are shapes drawn into the sand's shading, not sand that is moved)
    static SAND_MARKS: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| env_or("SAND_MARKS", 0u8) != 0);
    let mut press = |p: Vec3, h: Vec3, kind: f32| {
        if *SAND_MARKS {
            marks.press(Vec2::new(p.x, p.z) + origin.offset, Vec2::new(h.x, h.z).normalize_or(Vec2::X), kind);
        }
    };
    let Ok((mut bird, mut t)) = birds.single_mut() else {
        return;
    };
    let rest_y = rest.map_or(0.075, |r| r.0);
    // The journey's perch it holds, where that is now (the canoe moves)
    let hold = bird.hold.and_then(|id| spots.0.iter().find(|s| s.id == id).copied());
    let take_off = controls.land || (journey && (controls.act || controls.trigger > 0.5));
    // The wings fold a moment after touching down, held up first as the body settles, and open
    // in the crouch before a takeoff; eased both ways
    bird.fold = match bird.perch {
        Perch::Resting { since, .. } => smoothstep(0.3, 1.3, since),
        Perch::TakingOff { t, .. } => 1.0 - smoothstep(-TAKEOFF_CROUCH, -0.05, t),
        _ => bird.fold * (-8.0 * dt).exp(),
    };
    // The legs: tucked in flight; down and forward with the flare, the webs spread; flat as
    // they take the weight; folded beside the body once it has settled. Taking off, they push
    // (back through the weight-bearing pose) and trail, then tuck
    bird.legs = match bird.perch {
        Perch::Flying => bird.legs * (-5.0 * dt).exp(),
        Perch::Landing { t, duration, .. } => {
            let s = t / duration;
            smoothstep(0.3, 0.72, s) + 0.3 * smoothstep(0.9, 1.0, s)
        }
        Perch::Resting { since, .. } => 1.3 + 0.7 * smoothstep(0.1, 1.1, since),
        Perch::TakingOff { t, duration, .. } => {
            if t < 0.0 {
                2.0 - 0.7 * smoothstep(-TAKEOFF_CROUCH, -0.05, t)
            } else {
                let s = t / duration;
                1.3 - 0.3 * smoothstep(0.0, 0.12, s) - smoothstep(0.2, 0.7, s)
            }
        }
    };
    let above_ground = |p: Vec3| p.with_y(island.as_ref().map_or(p.y, |i| p.y.max(i.ground(p.x, p.z) + rest_y)));
    match bird.perch {
        Perch::Landing { t: elapsed, duration, mut curve, start } => {
            if let Some(h) = hold {
                curve[2] = origin.render(h.at);
                curve[3] = h.heading * 1.5;
            }
            // Down the curve to the touchdown point: a glide, then the flare (nose up, wings
            // spread forward), braking beats, and the belly set down on the ground
            let elapsed = elapsed + dt;
            let s = (elapsed / duration).min(1.0);
            let (p, v) = hermite(&curve, duration, s);
            t.translation = above_ground(p);
            bird.speed = v.length();
            // (the flare holds through touchdown: the wings stay up a moment, then fold)
            bird.flare = smoothstep(0.4, 0.75, s);
            bird.flapping = smoothstep(0.55, 0.7, s) * (1.0 - smoothstep(0.9, 1.0, s));
            let level = v.with_y(0.0).normalize_or(curve[3].with_y(0.0).normalize_or(Vec3::NEG_Z));
            let slope = (v.y / v.length().max(0.1)).clamp(-1.0, 1.0).asin();
            let pitch = slope * (1.0 - smoothstep(0.5, 0.9, s)) + 0.6 * bird.flare * (1.0 - smoothstep(0.88, 1.0, s));
            let target = Transform::IDENTITY.looking_to(level, Vec3::Y).rotation * Quat::from_rotation_x(pitch);
            t.rotation = start.slerp(target, smoothstep(0.0, 0.35, s));
            if s >= 1.0 && hold.is_none() {
                // (the feet took the weight a little behind where the belly comes to rest)
                press(t.translation - level * 0.06, level, tahiti::SandMarks::FEET);
                bird.hollow_due = true;
            }
            bird.perch = if s >= 1.0 { Perch::Resting { heading: level, since: 0.0, turn: 0.0 } } else { Perch::Landing { t: elapsed, duration, curve, start } };
            sounds.wind_speed.set(bird.speed);
            return;
        }
        Perch::Resting { heading, since, turn } => {
            air.stamina = (air.stamina + 10.0 * dt).min(100.0);
            // On one of the journey's perches: carried with it, facing as it faces
            if let Some(h) = hold {
                let since = since + dt;
                bird.speed = 0.0;
                bird.flare *= (-6.0 * dt).exp();
                bird.flapping *= (-6.0 * dt).exp();
                bird.can_land = false;
                let at = origin.render(h.at);
                t.translation = t.translation.lerp(at, 1.0 - (-18.0 * dt).exp());
                if t.translation.distance(at) > 6.0 {
                    t.translation = at;
                }
                let face = Transform::IDENTITY.looking_to(h.heading.with_y(0.0).normalize_or(Vec3::NEG_Z), Vec3::Y).rotation;
                t.rotation = t.rotation.slerp(face, 1.0 - (-6.0 * dt).exp());
                bird.perch = Perch::Resting { heading: h.heading, since, turn: 0.0 };
                if take_off && since > 0.8 {
                    let p = t.translation;
                    let level = h.heading.with_y(0.0).normalize_or(Vec3::NEG_Z);
                    let away = (level + Vec3::Y * 0.35).normalize();
                    bird.perch = Perch::TakingOff { t: -TAKEOFF_CROUCH, duration: 1.5, curve: [p, Vec3::Y * 3.0 + level * 1.0, p + level * 12.0 + Vec3::Y * 5.0, away * 15.0] };
                    bird.hold = None;
                }
                sounds.wind_speed.set(0.0);
                return;
            }
            // On its belly, lying with the ground, breathing; the stick turns it round on the
            // spot, the turn easing in and out
            let since = since + dt;
            bird.speed = 0.0;
            bird.flare *= (-6.0 * dt).exp();
            bird.flapping *= (-6.0 * dt).exp();
            bird.can_land = false;
            let turn = turn + (-controls.stick.x * 1.3 - turn) * (1.0 - (-5.0 * dt).exp());
            let heading = Quat::from_rotation_y(turn * dt) * heading;
            // Stick forward: it pushes itself along on its belly with both feet, as
            // tropicbirds do (their legs cannot carry them), a lunge at a time, leaving a
            // furrow and its feet's prints either side
            // (`GAME_SHUFFLE=1`, a test: as if the stick were held forward and a little aside)
            static SHUFFLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| env_or("GAME_SHUFFLE", 0u8) != 0);
            let forward = if !*SAND_MARKS { 0.0 } else if *SHUFFLE { 1.0 } else { (-controls.stick.y).max(0.0) };
            let mut lunge = 0.0;
            if forward > 0.2 && since > 1.3 {
                bird.push += dt * std::f32::consts::TAU * 1.5;
                lunge = 0.5 - 0.5 * bird.push.cos();
                let step = heading * (0.75 * forward * lunge * dt);
                let next = t.translation + step;
                if island.as_ref().is_none_or(|i| landable(*i, next.x, next.z)) {
                    if bird.hollow_due {
                        press(t.translation, heading, tahiti::SandMarks::HOLLOW);
                        bird.hollow_due = false;
                    }
                    t.translation.x = next.x;
                    t.translation.z = next.z;
                    bird.pushed += step.length();
                    if bird.pushed > 0.18 {
                        bird.pushed = 0.0;
                        press(t.translation - heading * 0.12, heading, tahiti::SandMarks::PUSH);
                    }
                }
            } else {
                bird.push = 0.0;
                // (once it has settled, the hollow it lies in)
                if since > 0.7 && bird.hollow_due {
                    press(t.translation, heading, tahiti::SandMarks::HOLLOW);
                    bird.hollow_due = false;
                }
                if bird.pushed > 0.0 {
                    bird.pushed = 0.0;
                    bird.hollow_due = true;
                }
            }
            // (the legs push back through the weight-bearing pose with each lunge)
            bird.legs -= 0.7 * lunge * forward;
            let (x, z) = (t.translation.x, t.translation.z);
            let (ground, normal) = island.as_ref().map_or((t.translation.y - rest_y, Vec3::Y), |i| (i.ground(x, z), ground_normal(*i, x, z)));
            // (settling on touchdown: the belly sinks a little into the sand and comes back up)
            let settle = -0.25 * rest_y * (since * 9.0).min(std::f32::consts::PI).sin() * (-since * 2.0).exp() + 0.25 * rest_y * lunge * forward;
            let breath = 0.03 * rest_y * (since * 1.6).sin();
            // (straight up from the ground, not along its normal: on a slope that moved the
            // target downhill a little every frame, and the bird crept down the beach into the sea)
            let target = Vec3::new(x, ground + rest_y + settle + breath, z);
            t.translation = t.translation.lerp(target, 1.0 - (-14.0 * dt).exp());
            let lie = Transform::IDENTITY.looking_to(heading.reject_from(normal).normalize_or(heading), normal).rotation;
            t.rotation = t.rotation.slerp(lie, 1.0 - (-6.0 * dt).exp());
            bird.perch = Perch::Resting { heading, since, turn };
            if take_off {
                // A crouch while the wings open, then a hop and a few strong beats up and away,
                // calling
                let p = t.translation;
                let away = (heading + Vec3::Y * 0.35).normalize();
                let curve = [p, Vec3::Y * 3.0 + heading * 1.0, p + heading * 12.0 + Vec3::Y * 5.0, away * 15.0];
                bird.perch = Perch::TakingOff { t: -TAKEOFF_CROUCH, duration: 1.5, curve };
                if bird.hollow_due {
                    press(p, heading, tahiti::SandMarks::HOLLOW);
                    bird.hollow_due = false;
                }
                // (and where the feet push off)
                press(p - heading * 0.07, heading, tahiti::SandMarks::FEET);
                commands.spawn((
                    AudioPlayer(sounds.call.clone()),
                    PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(settings.sfx_level as f32 / 10.0)),
                ));
            }
            sounds.wind_speed.set(0.0);
            return;
        }
        Perch::TakingOff { t: elapsed, duration, curve } => {
            let elapsed = elapsed + dt;
            if elapsed < 0.0 {
                // The crouch: the body dips and the nose lifts as the wings open, the first beat
                // starting just before the hop
                let k = smoothstep(-TAKEOFF_CROUCH, 0.0, elapsed);
                let dip = (k * std::f32::consts::PI).sin();
                t.translation = curve[0] - Vec3::Y * 0.3 * rest_y * dip;
                let level = curve[3].with_y(0.0).normalize_or(Vec3::NEG_Z);
                let crouch = Transform::IDENTITY.looking_to(level, Vec3::Y).rotation * Quat::from_rotation_x(0.2 * k);
                t.rotation = t.rotation.slerp(crouch, 1.0 - (-10.0 * dt).exp());
                bird.flapping = smoothstep(-0.15, 0.0, elapsed);
                bird.perch = Perch::TakingOff { t: elapsed, duration, curve };
                return;
            }
            let s = (elapsed / duration).min(1.0);
            let (p, v) = hermite(&curve, duration, s);
            t.translation = above_ground(p);
            bird.speed = v.length();
            bird.flapping = 1.0;
            let heading = v.normalize_or(Vec3::NEG_Z);
            // (the nose follows the climb, a little behind the hop)
            let target = Transform::IDENTITY.looking_to(heading.with_y(heading.y * 0.6).normalize(), Vec3::Y).rotation;
            t.rotation = t.rotation.slerp(target, 1.0 - (-8.0 * dt).exp());
            if s >= 1.0 {
                bird.perch = Perch::Flying;
                bird.speed = bird.speed.max(14.0);
                t.look_to(heading, Vec3::Y);
            } else {
                bird.perch = Perch::TakingOff { t: elapsed, duration, curve };
            }
            sounds.wind_speed.set(bird.speed);
            return;
        }
        Perch::Flying => {}
    }
    // The journey's perches: the nearest within reach, ahead or not
    if journey && controls.act {
        let here = origin.map(t.translation);
        let near = spots
            .0
            .iter()
            .filter(|s| (s.at.xz() - here.xz()).length() < 90.0 && (s.at.y - here.y).abs() < 60.0)
            .min_by(|a, b| a.at.distance(here).total_cmp(&b.at.distance(here)));
        if let Some(spot) = near {
            let p = t.translation;
            let to = origin.render(spot.at);
            let duration = (2.0 * p.distance(to) / (bird.speed + 1.5)).clamp(1.4, 5.0);
            bird.perch = Perch::Landing { t: 0.0, duration, curve: [p, *t.forward() * bird.speed, to, spot.heading * 1.5], start: t.rotation };
            bird.hold = Some(spot.id);
            bird.roll_left = 0.0;
            return;
        }
    }
    // Landing: low over a beach, the land button brings the bird down a little way ahead
    let spot = island.as_ref().and_then(|i| touchdown(*i, t.translation, *t.forward(), bird.speed));
    bird.can_land = spot.is_some();
    if controls.land || (journey && controls.act && spot.is_some()) {
        if let Some(to) = spot {
            let p = t.translation;
            let level = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
            let to = to + Vec3::Y * rest_y;
            let duration = (2.0 * p.distance(to) / (bird.speed + 1.5)).clamp(1.2, 4.0);
            bird.perch = Perch::Landing { t: 0.0, duration, curve: [p, *t.forward() * bird.speed, to, level * 1.5], start: t.rotation };
            bird.roll_left = 0.0;
            return;
        } else if let Some(c) = course.as_mut().filter(|_| !journey) {
            let high = island.as_ref().is_some_and(|i| t.translation.y - i.ground(t.translation.x, t.translation.z).max(0.0) > LAND_REACH);
            let why = if high { "Too high to land: come down below 40 m" } else { "No beach ahead to land on" };
            c.message = Some((why.into(), 1.5));
        }
    }
    let pitch_in = controls.stick.y * if settings.invert_pitch { 1.0 } else { -1.0 };
    let roll_in = controls.stick.x;
    let forward = *t.forward();
    // Barrel roll
    if !journey && bird.roll_left <= 0.0 && (controls.roll_left || controls.roll_right) {
        bird.roll_left = TAU;
        bird.roll_dir = if controls.roll_right { 1.0 } else { -1.0 };
    }
    // The stick sets a bank angle (up to 70 degrees), held while it is held; let go, the wings
    // level. The bird turns by banking, as a real one does
    let bank_now = (-t.right().y).clamp(-1.0, 1.0).asin();
    let mut roll_rate = ((roll_in * 1.22 - bank_now) * 5.0).clamp(-3.5, 3.5);
    if bird.roll_left > 0.0 {
        let step = (9.0 * dt).min(bird.roll_left);
        bird.roll_left -= step;
        roll_rate = bird.roll_dir * step / dt.max(1e-4);
        let right = *t.right();
        t.translation += right * bird.roll_dir * 6.0 * dt;
    }
    let mut pitch_rate = pitch_in * 1.5;
    // The journey's flight (design section 4): flapping is paid for in stamina, a tuck noses
    // down, and the air itself rises and sinks
    let ceiling = if journey { 2700.0 } else { CEILING };
    let (flap_in, brake_in, tuck) = if journey {
        (if air.stamina > 0.0 { controls.trigger } else { 0.0 }, controls.slow, controls.dive)
    } else {
        (controls.flap, controls.brake, 0.0)
    };
    if journey {
        if tuck > 0.0 && forward.y > -0.75 {
            pitch_rate -= tuck * 0.9;
        }
        if flap_in > 0.0 {
            air.stamina = (air.stamina - 4.0 * flap_in * dt).max(0.0);
        } else {
            air.stamina = (air.stamina + if air.lift > 0.5 || air.chain > 0 { 3.0 } else { 1.0 } * dt).min(100.0);
        }
    }
    // Flaring (the brake held): the bird can slow right down, to a hover on beating wings
    // while it has the strength, beside the canoe's deck or over anything it wants to look at
    let hover = if journey && brake_in > 0.5 && air.stamina > 0.0 { 1.0 - smoothstep(6.0, 11.0, bird.speed) } else { 0.0 };
    if hover > 0.0 {
        air.stamina = (air.stamina - 2.5 * hover * dt).max(0.0);
    }
    // No loops: the nose stops short of straight up or down
    if (forward.y > 0.94 && pitch_rate > 0.0) || (forward.y < -0.94 && pitch_rate < 0.0) {
        pitch_rate = 0.0;
    }
    // Stall: too slow, the nose drops
    if bird.speed < 10.0 && hover <= 0.0 {
        pitch_rate -= (10.0 - bird.speed) * 0.25;
    }
    // Near the ceiling, the nose is pushed down
    if t.translation.y > ceiling - 150.0 {
        pitch_rate -= ((t.translation.y - (ceiling - 150.0)) / 150.0).min(1.0) * 1.2 * forward.y.max(0.0).sqrt().max(0.3);
    }
    let right = *t.right();
    t.rotate(Quat::from_axis_angle(forward, roll_rate * dt));
    t.rotate(Quat::from_axis_angle(right, pitch_rate * dt));
    // A banked bird turns: g tan(bank) / speed, about the vertical
    let bank = (-t.right().y).clamp(-0.98, 0.98).asin();
    // (a wingtip in the water pulls the turn tighter)
    air.wingtip = if air.at_sea && air.above < 1.3 && bank.abs() > 0.45 && bird.speed > 12.0 { 1.0 } else { (air.wingtip - 4.0 * dt).max(0.0) };
    let yaw_rate = (9.81 * bank.tan().clamp(-3.0, 3.0) / bird.speed.max(8.0) + roll_in * 0.25) * (1.0 + 0.6 * air.wingtip);
    if bird.roll_left <= 0.0 {
        t.rotate(Quat::from_rotation_y(-yaw_rate * dt));
    }
    // Speed
    let forward = *t.forward();
    // The journey's glide (design section 4): low over the sea or the land, and in rising air,
    // a level glide holds 70 km/h; above 20 m with nothing under the wings it slowly loses
    // speed, so that energy has to be found: in the swell, in lift, in height spent. A chain
    // of crests holds the speed each one gave, while it lasts
    let top = 27.8 + 2.78 * air.chain.min(6) as f32;
    if journey {
        let to = if air.chain > 0 { top * 0.94 } else if air.above < 20.0 || air.lift > 0.5 { 19.4 } else { 14.5 };
        let down = if air.cruise > 19.4 { 2.5 } else { 0.3 };
        air.cruise += (to - air.cruise).clamp(-down * dt, 8.0 * dt);
    }
    let thrust = if journey { 0.0045 * air.cruise * air.cruise + flap_in * 5.0 } else { 2.2 + flap_in * 9.0 };
    let drag = 0.0045 * bird.speed * bird.speed * (1.0 + brake_in * 2.5) * (1.0 - 0.45 * tuck) + if journey { brake_in * 3.0 } else { 0.0 };
    bird.speed += (thrust - drag - 9.81 * forward.y * 0.9) * dt;
    bird.speed = bird.speed.clamp(if journey && brake_in > 0.5 { 1.5 } else { 7.0 }, 80.0);
    // (a tired bird beats slowly; one with nothing left holds its wings out)
    let beat = if journey { flap_in * (0.55 + 0.45 * (air.stamina / 30.0).min(1.0)) } else { flap_in };
    bird.flapping += ((beat.max(if bird.speed < 14.0 && (!journey || air.stamina > 0.0) { 0.8 } else { 0.0 })) - bird.flapping) * (4.0 * dt).min(1.0);
    t.translation += forward * bird.speed * dt;
    if journey {
        // Gliding sinks 1.4 m/s (14 to 1 at cruise), more in rain; flapping climbs 3; the
        // air's own rise or fall and the wind's drift on top
        // (close over the water the air under the wings bears the bird up: the sink falls
        // away in the last few metres, as it does for every seabird that skims)
        let cushion = if air.at_sea { 0.3 + 0.7 * smoothstep(1.0, 7.0, air.above) } else { 1.0 };
        air.pop *= (-2.2 * dt).exp();
        t.translation.y += (air.lift - 1.4 * air.sink * cushion * (1.0 - hover) + 3.0 * flap_in + air.pop) * dt;
        t.translation += (air.wind + air.carry * hover) * dt;
    }
    if hover > 0.0 {
        // (hovering: the body nose-up on beating wings)
        bird.flare += (0.7 * hover - bird.flare) * (5.0 * dt).min(1.0);
        bird.flapping = bird.flapping.max(hover);
    } else if matches!(bird.perch, Perch::Flying) {
        bird.flare *= (-5.0 * dt).exp();
    }
    // Bounds: the ceiling, the canopy and the sea (brushing them slows and lifts the bird)
    t.translation.y = t.translation.y.min(ceiling);
    if let Some(island) = island {
        let (x, z) = (t.translation.x, t.translation.z);
        // Over land, clear of the canopy; over the sea, the bird may skim to 60 cm off the water (the swell)
        let ground = island.ground(x, z);
        let margin = if ground < 0.0 { SKIM_FLOOR } else { 1.5 };
        // (over the sea, the swell under the bird is the surface)
        let here = origin.map(t.translation).xz();
        let sea = if ground < 0.0 { swell.height_at(dem.as_deref(), here) } else { 0.0 };
        let surface = ground.max(0.0) + sea + 24.0 * island.forest_cover(x, z) * 0.85 + margin;
        air.above = t.translation.y - (surface - margin);
        air.at_sea = ground < -1.0;
        if journey {
            surf(&mut air, &mut bird, &swell, here, dt);
        }
        if t.translation.y < surface {
            // (flown into the water, not laid along it: it costs speed and the chain)
            if journey && ground < 0.0 && forward.y * bird.speed < -4.0 {
                bird.speed *= 0.6;
                air.chain = 0;
                air.hit = true;
            }
            t.translation.y = surface;
            bird.speed *= 1.0 - 0.8 * dt;
            let f = *t.forward();
            if f.y < 0.0 {
                let target = f.with_y(0.05).normalize();
                let up = *t.up();
                t.look_to(target, up);
            }
        }
    }
    sounds.wind_speed.set(bird.speed);
}

/// Surfing the swell (design section 4). Within 8 m of the water, a crest crossed within 3 m
/// of its top kicks the bird upward and gives it 20 km/h; each clean crest in a row raises the
/// speed it may keep, from 100 to 160 km/h. The chain breaks above 20 m, or when a crest is
/// missed (the time to the next one and half as much again, and never less than 4 seconds).
fn surf(air: &mut Air, bird: &mut Bird, swell: &journey_air::Swell, here: Vec2, dt: f32) {
    use std::f32::consts::TAU;
    air.since_crest += dt;
    if !air.at_sea || swell.amplitude < 0.3 {
        air.chain = 0;
        air.crest_side = 0.0;
        return;
    }
    let theta = swell.theta(here);
    let side = theta - (theta / TAU).round() * TAU;
    let crossed = air.crest_side != 0.0 && side.signum() != air.crest_side.signum() && side.abs() < 1.0 && air.crest_side.abs() < 1.0;
    air.crest_side = if side == 0.0 { 1e-4 } else { side };
    if crossed && air.above < 3.0 {
        air.chain += 1;
        air.crests += 1;
        air.since_crest = 0.0;
        let top = 27.8 + 2.78 * air.chain.min(6) as f32;
        bird.speed = (bird.speed + 5.5).min(top.max(bird.speed));
        air.pop = 2.6;
    }
    // (how long until the next crest comes under, at the speed the bird closes on the train)
    let closing = (bird.speed - swell.speed).abs().max(6.0);
    if air.above > 20.0 || air.since_crest > (1.5 * swell.length / closing).max(4.0) {
        air.chain = 0;
    }
}

/// Once the rigged model's scene is in, the bones the game moves get their parts: the
/// shoulders (humerus) and hands of both wings, the tail's base and its streamer.
/// A foam patch's size at age fraction `k`: a streak along the flight, spreading sideways.
fn foam_scale(size: f32, k: f32) -> Vec3 {
    Vec3::new(size * (1.0 + 4.0 * k), 1.0, size * 3.0 * (1.0 + 0.6 * k))
}

fn trail_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // A patch of foam: soft-edged, mottled with bubbles and gaps
    let n = 128usize;
    let hash = |x: i32, y: i32| (((x * 374761393 + y * 668265263) as u32 ^ 0x5bd1e995).wrapping_mul(1274126177) >> 8) as f32 / (1u32 << 24) as f32;
    let noise = |x: f32, y: f32| {
        let (xi, yi) = (x.floor() as i32, y.floor() as i32);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        let a = hash(xi, yi) + (hash(xi + 1, yi) - hash(xi, yi)) * sx;
        let b = hash(xi, yi + 1) + (hash(xi + 1, yi + 1) - hash(xi, yi + 1)) * sx;
        a + (b - a) * sy
    };
    let mut data = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32 * 2.0 - 1.0, y as f32 / n as f32 * 2.0 - 1.0);
            let r = (u * u + v * v).sqrt();
            let edge = (1.0 - r).clamp(0.0, 1.0).powf(0.8);
            let mottle = 0.55 * noise(x as f32 / 9.0, y as f32 / 9.0) + 0.3 * noise(x as f32 / 4.0, y as f32 / 4.0) + 0.15 * noise(x as f32 / 2.0, y as f32 / 2.0);
            let a = (edge * (mottle * 1.6 - 0.35)).clamp(0.0, 1.0);
            data[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let foam_texture = images.add(Image::new(
        bevy::render::render_resource::Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    ));
    let steps = 8;
    let foam_fade = (0..steps)
        .map(|i| {
            let a = 0.6 * (1.0 - i as f32 / steps as f32);
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.95, 0.97, 1.0, a),
                base_color_texture: Some(foam_texture.clone()),
                perceptual_roughness: 0.85,
                alpha_mode: AlphaMode::Blend,
                // (a touch of its own light: churned water is brighter than the sea around it)
                emissive: LinearRgba::rgb(0.15, 0.16, 0.18) * a,
                ..default()
            })
        })
        .collect();
    let drop_fade = (0..steps)
        .map(|i| {
            let a = 1.0 - i as f32 / steps as f32;
            materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, a),
                alpha_mode: AlphaMode::Blend,
                // Drops catch the low sun and sparkle (bloom picks them up)
                emissive: LinearRgba::rgb(2.0, 1.6, 1.2) * a,
                ..default()
            })
        })
        .collect();
    commands.insert_resource(TrailAssets {
        foam: meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5)).mesh()),
        drop: meshes.add(Sphere::new(0.5).mesh().ico(1).unwrap()),
        foam_fade,
        drop_fade,
    });
}

/// Skimming the sea (within about a metre of it), the bird leaves a wake of foam that spreads
/// and fades over a few seconds and throws up spray behind it, more the lower and faster.
fn water_trail(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<TrailAssets>>,
    island: Option<Res<tahiti::Island>>,
    birds: Query<(&Bird, &Transform)>,
    mut bits: Query<(Entity, &mut TrailBit, &mut Transform, &mut MeshMaterial3d<StandardMaterial>), Without<Bird>>,
    mut carry: Local<f32>,
    mut seed: Local<u32>,
    origin: Res<MapOrigin>,
    air: Res<Air>,
    swell: Res<journey_air::Swell>,
) {
    let dem = island.as_ref().map(|i| i.dem.clone());
    let island = island.as_ref().map(|i| Land::new(i, &origin));
    let Some(assets) = assets else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    // Age, move and fade what is out there
    for (e, mut bit, mut t, mut mat) in &mut bits {
        bit.age += dt;
        if bit.age >= bit.life {
            commands.entity(e).despawn();
            continue;
        }
        let k = bit.age / bit.life;
        if bit.spray {
            bit.velocity.y -= 9.81 * dt;
            t.translation += bit.velocity * dt;
            if t.translation.y < swell.height_at(dem.as_deref(), origin.map(t.translation).xz()) - 0.1 {
                bit.age = bit.life;
            }
            t.scale = Vec3::splat(bit.size * (1.0 - 0.5 * k));
        } else {
            // The wake spreads sideways as it fades, and rides the swell that passes under it
            t.scale = foam_scale(bit.size, k);
            if origin.map(t.translation).y < 3.0 {
                t.translation.y = swell.height_at(dem.as_deref(), origin.map(t.translation).xz()) + 0.06;
            }
        }
        let fade = if bit.spray { &assets.drop_fade } else { &assets.foam_fade };
        let step = ((k * fade.len() as f32) as usize).min(fade.len() - 1);
        if mat.0 != fade[step] {
            mat.0 = fade[step].clone();
        }
    }
    let (Ok((bird, b)), Some(island)) = (birds.single(), island) else {
        return;
    };
    let p = b.translation;
    if island.ground(p.x, p.z) >= 0.0 {
        return;
    }
    let height = air.above - SKIM_FLOOR;
    let sea = p.y - air.above;
    let mut strength = (1.0 - height / 1.0).clamp(0.0, 1.0).powf(0.7) * ((bird.speed - 8.0) / 25.0).clamp(0.3, 1.0);
    // (a wingtip cutting the water throws its own spray; striking the water, a burst of it)
    strength = strength.max(0.8 * air.wingtip).max(if air.hit { 1.0 } else { 0.0 });
    if air.hit {
        *carry += 0.2;
    }
    if strength <= 0.0 {
        *carry = 0.0;
        return;
    }
    let mut rand = || {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let forward = b.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    let side = forward.cross(Vec3::Y);
    *carry += dt;
    while *carry > 0.025 {
        *carry -= 0.025;
        let at = Vec3::new(p.x, sea + 0.06, p.z) - forward * 0.2 - b.right().with_y(0.0) * (-b.right().y).signum() * 0.9 * air.wingtip;
        // (each patch a little turned and shifted, so they merge into one wake)
        let size = 0.25 + 0.25 * strength;
        let twist = (rand() - 0.5) * 0.6;
        commands.spawn((
            TrailBit { age: 0.0, life: 1.5 + 1.5 * strength, velocity: Vec3::ZERO, spray: false, size },
            Mesh3d(assets.foam.clone()),
            MeshMaterial3d(assets.foam_fade[0].clone()),
            Transform::from_translation(at + side * (rand() - 0.5) * 0.15)
                .looking_to(Quat::from_rotation_y(twist) * forward, Vec3::Y)
                .with_scale(foam_scale(size, 0.0)),
            bevy::light::NotShadowCaster,
        ));
        let drops = (2.0 + 8.0 * strength) as usize;
        for _ in 0..drops {
            let lateral = (rand() - 0.5) * 2.0;
            let velocity = -forward * bird.speed * (0.05 + 0.1 * rand()) + side * lateral * 1.5 + Vec3::Y * (1.0 + 3.0 * strength * rand());
            let size = 0.01 + 0.02 * rand();
            commands.spawn((
                TrailBit { age: 0.0, life: 0.5 + 0.6 * rand(), velocity, spray: true, size },
                Mesh3d(assets.drop.clone()),
                MeshMaterial3d(assets.drop_fade[0].clone()),
                Transform::from_translation(at + side * lateral * 0.25 + Vec3::Y * 0.05).with_scale(Vec3::splat(size)),
                bevy::light::NotShadowCaster,
            ));
        }
    }
}

fn rig_bird(
    mut commands: Commands,
    mut done: Local<bool>,
    roots: Query<&GlobalTransform, With<RiggedBird>>,
    bones: Query<(Entity, &Name, &Transform, &ChildOf)>,
    globals: Query<&GlobalTransform>,
    skinned: Query<&MeshMaterial3d<StandardMaterial>, With<SkinnedMesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if *done {
        return;
    }
    let Ok(root) = roots.single() else {
        return;
    };
    let find = |n: &str| bones.iter().find(|b| b.1.as_str() == n);
    // (wait for the scene, and for its transforms to be propagated)
    let Some(probe) = find("bone_15") else {
        return;
    };
    if globals.get(probe.0).is_ok_and(|g| *g == GlobalTransform::IDENTITY) {
        return;
    }
    let root_rotation = root.compute_transform().rotation;
    let parts: [(&str, u8); 7] = [("bone_15", 0), ("bone_17", 1), ("bone_22", 2), ("bone_24", 3), ("bone_5", 4), ("bone_7", 5), ("bone_9", 6)];
    for (name, part) in parts {
        let Some((entity, _, transform, parent)) = find(name) else {
            warn!("Bird: the rigged model has no {name}");
            continue;
        };
        let parent_rotation = globals.get(parent.parent()).map_or(Quat::IDENTITY, |g| root_rotation.inverse() * g.compute_transform().rotation);
        let mut e = commands.entity(entity);
        e.insert(BoneRest { rest: transform.rotation, parent: parent_rotation });
        match part {
            0 => e.insert(Wing { side: 1.0, outer: false }),
            1 => e.insert(Wing { side: 1.0, outer: true }),
            2 => e.insert(Wing { side: -1.0, outer: false }),
            3 => e.insert(Wing { side: -1.0, outer: true }),
            4 => e.insert(TailJoint),
            5 => e.insert(Streamer { side: 1.0, mid: false }),
            _ => e.insert(Streamer { side: 1.0, mid: true }),
        };
    }
    // Its wings and tail are thin single sheets: drawn from both sides, or they show holes
    for handle in &skinned {
        if let Some(mut m) = materials.get_mut(&handle.0) {
            m.double_sided = true;
            m.cull_mode = None;
        }
    }
    info!("Bird: rigged model's bones found.");
    *done = true;
}

fn animate_bird(
    time: Res<Time>,
    controls: Res<Controls>,
    mut birds: Query<&mut Bird>,
    mut wings: Query<(&Wing, &mut Transform, Option<&BoneRest>), (Without<Streamer>, Without<TailJoint>)>,
    mut streamers: Query<(&Streamer, &mut Transform, Option<&BoneRest>), (Without<Wing>, Without<TailJoint>)>,
    mut tails: Query<(&mut Transform, Option<&BoneRest>), (With<TailJoint>, Without<Wing>, Without<Streamer>)>,
    mut wave: Local<f32>,
    clips: Option<Res<BirdClips>>,
) {
    let Ok(mut bird) = birds.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    // About four beats a second flapping; a slow, shallow sway gliding
    // (a tropicbird's beats are steady and fairly shallow, about three a second)
    // (a landing's braking beats are quicker and deeper)
    let rate = 3.3 * bird.flapping + 0.5 * (1.0 - bird.flapping) + 1.2 * bird.flare * bird.flapping;
    bird.flap_phase = (bird.flap_phase + rate * TAU * dt) % TAU;
    let amplitude = 0.5 * bird.flapping + 0.03 + 0.2 * bird.flare * bird.flapping;
    let beat = bird.flap_phase.sin() * amplitude;
    // Gliding: the wings held a little up, the hands swept back the faster it goes; braking
    // spreads them forward, and the landing flare more, held high
    let glide = 1.0 - bird.flapping;
    let dihedral = 0.07 * glide + 0.25 * bird.flare;
    let sweep = (0.06 + 0.22 * ((bird.speed - 20.0) / 35.0).clamp(0.0, 1.0)) * glide - 0.12 * controls.brake - 0.35 * bird.flare;
    // Resting, the wings fold along the body: the arm back and a little down, the hand back
    // along the flank, its tip reaching the tail
    let (fold_arm, fold_hand, fold_drop) = (env_or("BIRD_FOLD_ARM", 1.05f32), env_or("BIRD_FOLD_HAND", 1.0f32), env_or("BIRD_FOLD_DROP", 0.12f32));
    for (wing, mut t, rest) in &mut wings {
        let turn = if wing.outer {
            // The hand lags the arm and flexes more on the upstroke; it sweeps back gliding
            let flex = beat * 0.55 + (bird.flap_phase - 0.7).sin() * amplitude * 0.35;
            Quat::from_rotation_y(-wing.side * sweep) * Quat::from_rotation_z(wing.side * (flex - 0.03 * glide))
        } else {
            // The arm also twists a little forward on the downstroke
            Quat::from_rotation_z(wing.side * (beat + dihedral)) * Quat::from_rotation_x(0.08 * bird.flap_phase.cos() * bird.flapping)
        };
        // (the ground model folds its wings itself, in shape keys made from the spread wing: its
        // bones go back to where they were made)
        let folded = if clips.is_some() {
            Quat::IDENTITY
        } else if wing.outer {
            Quat::from_rotation_y(-wing.side * fold_hand)
        } else {
            Quat::from_rotation_y(-wing.side * fold_arm) * Quat::from_rotation_z(-wing.side * fold_drop)
        };
        t.rotation = BoneRest::pose(rest, turn.slerp(folded, bird.fold));
    }
    // The streamers ripple in the airflow, the middle lagging the base
    // (on the ground they drift slowly in the breeze; the phase is integrated so the rate can
    // change without a jump)
    let air = 1.0 - bird.fold;
    *wave += (1.2 + (3.8 + bird.speed * 0.12) * air) * dt;
    let wave = *wave;
    for (streamer, mut t, bone) in &mut streamers {
        let phase = wave + streamer.side * 0.7 + if streamer.mid { 1.3 } else { 0.0 };
        let reach = (if streamer.mid { 0.09 } else { 0.035 }) * (0.4 + 0.6 * air);
        t.rotation = BoneRest::pose(bone, Quat::from_rotation_x(phase.sin() * reach) * Quat::from_rotation_y(streamer.side * (0.02 + 0.02 * (phase * 0.7).cos())));
    }
    // The tail steers: it tips with the pitch and twists with the turn
    for (mut t, bone) in &mut tails {
        let steer = 1.0 - bird.fold;
        t.rotation = BoneRest::pose(bone, Quat::from_rotation_x(-controls.stick.y * 0.25 * steer) * Quat::from_rotation_z(-controls.stick.x * 0.3 * steer));
    }
}

/// Sets the ground model's clips to where the bird is in its fold and with its legs.
fn bird_clips(
    mut commands: Commands,
    clips: Option<Res<BirdClips>>,
    birds: Query<&Bird>,
    mut players: Query<(Entity, &mut AnimationPlayer, Has<AnimationGraphHandle>)>,
    morphs: Query<&bevy::mesh::morph::MorphWeights>,
    parts: Query<(&Name, &Transform)>,
    mut frames: Local<u32>,
) {
    let (Some(clips), Ok(bird)) = (clips, birds.single()) else {
        return;
    };
    // (`BIRD_DEBUG=1`: what the clips have set, once, a few seconds in)
    *frames += 1;
    if *frames == 240 && env_or("BIRD_DEBUG", 0u8) != 0 {
        let weights: Vec<Vec<f32>> = morphs.iter().map(|m| m.weights().to_vec()).collect();
        let foot = parts.iter().find(|p| p.0.as_str() == "Foot_R").map(|p| (p.1.rotation, p.1.scale));
        info!("Bird: fold {:.2} legs {:.2}; {} players; shape keys {weights:?}; right foot {foot:?}", bird.fold, bird.legs, players.iter().count());
    }
    // (`BIRD_CLIPS=0`: the clips left alone, to tell their faults from the model's)
    if env_or("BIRD_CLIPS", 1u8) == 0 {
        return;
    }
    for (entity, mut player, has_graph) in &mut players {
        if !has_graph {
            commands.entity(entity).insert(AnimationGraphHandle(clips.graph.clone()));
        }
        for (node, time) in [(clips.fold, bird.fold.clamp(0.0, 1.0) * 0.999), (clips.legs, bird.legs.clamp(0.0, 2.0) * 0.999)] {
            if !player.is_playing_animation(node) {
                player.play(node).pause();
            }
            if let Some(active) = player.animation_mut(node) {
                active.set_seek_time(time);
            }
        }
    }
}

/// `GAME_AUTO=height,km/h`: the bird flies itself straight ahead at that height over the ground
/// and the canopy and at that speed, whatever the controls say: a low, fast flight over the
/// forest that can be repeated, for stills of what only shows in motion (with `SCREENSHOT` and
/// `FRAMES`).
fn autopilot(
    time: Res<Time>,
    mut auto: Local<Option<Option<(f32, f32)>>>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    mut birds: Query<(&mut Bird, &mut Transform)>,
) {
    let auto = *auto.get_or_insert_with(|| {
        let text = std::env::var("GAME_AUTO").ok()?;
        let mut parts = text.split(',').map(|p| p.trim().parse::<f32>().ok());
        Some((parts.next()??, parts.next()?? / 3.6))
    });
    let (Some((height, speed)), Some(island), Ok((mut bird, mut t))) = (auto, island, birds.single_mut()) else {
        return;
    };
    if !matches!(bird.perch, Perch::Flying) {
        return;
    }
    let land = Land::new(&island, &origin);
    let dt = time.delta_secs().min(0.05);
    let level = t.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    // (`fly` has moved the bird already: only the height and the speed are taken over)
    let ahead = t.translation + level * speed * 0.5;
    let over = |p: Vec3| land.ground(p.x, p.z).max(0.0) + 24.0 * land.forest_cover(p.x, p.z);
    let wanted = over(t.translation).max(over(ahead)) + height;
    t.translation.y += (wanted - t.translation.y) * (1.0 - (-3.0 * dt).exp());
    t.look_to(level, Vec3::Y);
    bird.speed = speed;
}

/// The camera behind and a little above the bird, lagging slightly, keeping the horizon
/// mostly level through rolls; wider at speed.
/// `GAME_LOG=1`: once a second, where the bird and the camera are (render coordinates), the
/// origin's offset and the screen, to find a frame that goes wrong without a picture of it.
fn log_pose(
    time: Res<Time<Real>>,
    mut next: Local<f32>,
    screen: Res<State<Screen>>,
    origin: Res<MapOrigin>,
    birds: Query<(&Bird, &Transform, &Visibility), Without<Camera3d>>,
    cameras: Query<(&Transform, &Projection, &Camera), With<Camera3d>>,
    all: Query<(Entity, &GlobalTransform, Option<&Name>)>,
    mut commands: Commands,
) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    // Anything placed nowhere (a NaN in a transform becomes NaN pixels, which bloom and the
    // temporal anti-aliasing spread over the frame)
    let mut bad = 0;
    for (entity, transform, name) in &all {
        if !transform.to_matrix().is_finite() {
            bad += 1;
            if bad <= 4 {
                info!("GAME_LOG: not finite: {entity} {name:?} {:?}", transform.to_matrix());
                commands.entity(entity).log_components();
            }
        }
    }
    if bad > 0 {
        info!("GAME_LOG: {bad} transforms not finite");
    }
    let bird = birds.single().ok().map(|(b, t, v)| (t.translation, t.rotation, b.speed, *v));
    let camera = cameras.single().ok().map(|(t, p, c)| {
        let (fov, near) = match p {
            Projection::Perspective(p) => (p.fov, p.near),
            _ => (f32::NAN, f32::NAN),
        };
        (t.translation, t.rotation, fov, near, c.is_active)
    });
    info!("GAME_LOG: {:?} origin {} bird {:?} camera {:?}", screen.get(), origin.offset, bird, camera);
}

fn chase_camera(
    time: Res<Time>,
    controls: Res<Controls>,
    scale: Option<Res<CameraScale>>,
    flight: Res<Flight>,
    cue: Res<CameraCue>,
    mut cued: Local<f32>,
    mut rolling: Local<f32>,
    mut orbit: Local<Vec2>,
    island: Option<Res<tahiti::Island>>,
    birds: Query<(&Bird, &Transform), Without<Camera3d>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
    origin: Res<MapOrigin>,
    air: Res<Air>,
    swell: Res<journey_air::Swell>,
    mut framing: Local<(f32, f32)>,
) {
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
        return;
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
        return;
    }
    // The right stick turns the camera round the bird freely, all the way round and from below to
    // above it, and it stays where it is left (relative to the bird's heading)
    orbit.x = (orbit.x + controls.look.x * 2.2 * dt).rem_euclid(std::f32::consts::TAU);
    orbit.y = (orbit.y + controls.look.y * 1.4 * dt).clamp(-0.6, 1.1);
    // (high enough to see the bird's back and spread wings, not their edges)
    // (the journey's camera sits closer and lower, and drops back as the bird gathers speed)
    // The journey's (design section 15): about 3 m behind and 1 m above; skimming, within 8 m
    // of the water, it drops to just over the bird's back and tilts up a little, so the
    // surface rushes under the frame; in a dive it falls back to about 6 m
    let fast = ((bird.speed - 19.4) / 25.0).clamp(0.0, 1.0);
    let skim_now = if journey && air.at_sea && matches!(bird.perch, Perch::Flying) { 1.0 - smoothstep(3.0, 8.0, air.above) } else { 0.0 };
    let dive_now = if journey { smoothstep(0.25, 0.7, -forward.y) * smoothstep(20.0, 32.0, bird.speed) } else { 0.0 };
    framing.0 += (skim_now - framing.0) * (1.0 - (-2.5 * dt).exp());
    framing.1 += (dive_now - framing.1) * (1.0 - (-2.5 * dt).exp());
    let (skim, dive) = *framing;
    let behind = if journey { -forward * (3.9 + 0.7 * fast + 2.4 * dive) + Vec3::Y * (1.3 - 0.6 * skim + 0.3 * dive) } else { -forward * 5.5 + Vec3::Y * 2.6 } * k_cam;
    let level = forward.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let side = level.cross(Vec3::Y);
    let offset = Quat::from_rotation_y(-orbit.x) * Quat::from_axis_angle(side, -orbit.y) * behind;
    let desired = b.translation + offset;
    // (the journey's camera keeps close at any speed: an easy follow left the bird a speck
    // ten metres ahead at 160 km/h)
    let k = 1.0 - (-if journey { 20.0 } else { 7.0 } * dt).exp();
    c.translation = c.translation.lerp(desired, k);
    if let Some(island) = island {
        // (over land it may come down near a resting bird; over the sea it stays clear of the swell)
        let g = island.ground(c.translation.x, c.translation.z);
        let ground = if g > 0.0 { g + 0.35 } else { 0.45 + swell.height_at(dem.as_deref(), origin.map(c.translation).xz()).max(0.0) };
        c.translation.y = c.translation.y.max(ground);
    }
    // The view leans a little with the bird's bank, but not with a barrel roll: during one (and
    // easing back after) the horizon stays put
    let rolling_now = if bird.roll_left > 0.0 { 1.0 } else { 0.0 };
    *rolling += (rolling_now - *rolling) * (1.0 - (-8.0 * dt).exp());
    let up = Vec3::Y.lerp(*b.up(), 0.2 * (1.0 - *rolling)).normalize();
    // Behind, it looks ahead of the bird; swung round, at the bird
    let round = orbit.x.min(std::f32::consts::TAU - orbit.x);
    let swung = (round / 1.2).max(orbit.y.abs() / 0.6).min(1.0);
    let mut target = (b.translation + (forward * 10.0 - Vec3::Y * (0.6 - 1.3 * skim)) * k_cam).lerp(b.translation, swung);
    // The journey's cues: the look button swings the view to the goal; a reveal lifts the
    // camera off the bird to hold what it has come upon. The bird stays in hand throughout
    let wanted = if !journey {
        None
    } else if let Some((point, share)) = cue.reveal {
        Some((point, share))
    } else {
        cue.goal.filter(|_| controls.goal).map(|g| (g, 1.0))
    };
    *cued += (wanted.map_or(0.0, |w| w.1) - *cued) * (1.0 - (-2.5 * dt).exp());
    if let Some((point, _)) = wanted.or(cue.goal.map(|g| (g, 0.0)).filter(|_| *cued > 0.01)) {
        let towards = (point - b.translation).normalize_or(forward);
        let flat = towards.with_y(0.0).normalize_or(forward);
        let lifted = b.translation - flat * (6.0 * k_cam) + Vec3::Y * (2.6 * k_cam);
        c.translation = c.translation.lerp(lifted, *cued * k);
        target = target.lerp(b.translation + towards * 200.0, *cued);
    }
    let look = Transform::from_translation(c.translation).looking_at(target, up);
    c.rotation = c.rotation.slerp(look.rotation, (1.0 - (-10.0 * dt).exp()).min(1.0));
    if let Projection::Perspective(p) = projection.as_mut() {
        // (the journey's: 62 degrees in a level glide, opening to 90 at top speed)
        let wide = ((bird.speed - 20.0) / 40.0).clamp(0.0, 1.0);
        let wanted = if journey { 62.0 + 28.0 * fast * fast.sqrt() } else { 50.0 + 18.0 * wide };
        p.fov += (wanted.to_radians() - p.fov) * (1.0 - (-3.0 * dt).exp());
    }
}

fn rings(
    time: Res<Time>,
    flight: Res<Flight>,
    mut course: Option<ResMut<Course>>,
    birds: Query<&Transform, With<Bird>>,
    rings: Query<(&Ring, &MeshMaterial3d<StandardMaterial>, &mut Visibility)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut next: ResMut<NextState<Screen>>,
    mut previous: Local<Option<Vec3>>,
    mut shifted: MessageReader<OriginShifted>,
) {
    // (the bird's last position is in render coordinates: it moves with the origin)
    for OriginShifted(delta) in shifted.read() {
        if let Some(p) = previous.as_mut() {
            *p -= Vec3::new(delta.x, 0.0, delta.y);
        }
    }
    let (Some(course), Ok(b)) = (course.as_mut(), birds.single()) else {
        return;
    };
    let dt = time.delta_secs();
    if let Some((_, left)) = &mut course.message {
        *left -= dt;
        if *left <= 0.0 {
            course.message = None;
        }
    }
    if flight.active != Some(Mode::TimeAttack) {
        *previous = None;
        return;
    }
    course.time += dt;
    let pos = b.translation;
    let before = previous.replace(pos).unwrap_or(pos);
    let n = course.next;
    if n >= course.rings.len() {
        return;
    }
    let (centre, dir) = course.rings[n];
    // Crossing the ring's plane this frame: through it, or past it
    let (s0, s1) = ((before - centre).dot(dir), (pos - centre).dot(dir));
    if s0 < 0.0 && s1 >= 0.0 {
        let t = s0 / (s0 - s1);
        let at = before.lerp(pos, t);
        let off = (at - centre).reject_from(dir).length();
        let passed = off <= RING_RADIUS;
        if !passed {
            course.missed += 1;
            course.penalty += 3.0;
            course.message = Some(("Missed  +3 s".into(), 1.2));
        }
        course.next += 1;
        if course.next == course.rings.len() {
            let total = course.time + course.penalty;
            course.best = Some(course.best.map_or(total, |b| b.min(total)));
            let (current, best) = (course.current, course.best);
            course.tracks[current].best = best;
            next.set(Screen::Results);
        }
    }
    // The next ring bright, the one after dimmer, passed ones gone
    for (ring, mat, mut vis) in rings {
        *vis = if ring.0 < course.next { Visibility::Hidden } else { Visibility::Inherited };
        if let Some(mut m) = materials.get_mut(&mat.0) {
            let glow = if ring.0 == course.next { 8.0 } else if ring.0 == course.next + 1 { 2.5 } else { 0.8 };
            let base = m.base_color.to_linear();
            m.emissive = base * glow;
        }
    }
}

fn spawn_hud(commands: &mut Commands) {
    commands
        .spawn((
            Hud,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        ))
        .with_children(|h| {
            h.spawn((
                HudText,
                Node { position_type: PositionType::Absolute, left: Val::Px(24.0), top: Val::Px(18.0), ..default() },
                Text::new(""),
                TextFont { font_size: bevy::text::FontSize::Px(24.0), ..default() },
                TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
            ));
            h.spawn((
                HudCentre,
                Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(30.0), justify_content: JustifyContent::Center, ..default() },
                Text::new(""),
                TextFont { font_size: bevy::text::FontSize::Px(40.0), ..default() },
                TextColor(Color::srgb(1.0, 0.85, 0.4)),
                TextLayout::justify(Justify::Center),
            ));
        });
}

fn clock(seconds: f32) -> String {
    format!("{}:{:04.1}", (seconds / 60.0).floor() as u32, seconds % 60.0)
}

fn hud(
    flight: Res<Flight>,
    course: Option<Res<Course>>,
    birds: Query<(&Bird, &Transform)>,
    mut text: Query<&mut Text, (With<HudText>, Without<HudCentre>)>,
    mut centre: Query<&mut Text, (With<HudCentre>, Without<HudText>)>,
) {
    let Ok((bird, t)) = birds.single() else {
        return;
    };
    let mut line = format!("{:>3.0} km/h   {:>4.0} m", bird.speed * 3.6, t.translation.y);
    // The journey shows no numbers (`JOURNEY_HUD=1`: the debug overlay)
    if flight.active == Some(Mode::Journey) {
        let text_now = if journey::debug_hud() { format!("{line}\n{}", journey::debug_line()) } else { String::new() };
        for mut tx in &mut text {
            tx.0 = text_now.clone();
        }
        for mut tx in &mut centre {
            tx.0 = String::new();
        }
        return;
    }
    if let (Some(Mode::TimeAttack), Some(c)) = (flight.active, course.as_deref()) {
        let to_next = c.rings.get(c.next).map_or(0.0, |r| r.0.distance(t.translation));
        line = format!(
            "{}   ring {}/{}   {:.0} m to the next\n{line}",
            clock(c.time + c.penalty),
            (c.next + 1).min(c.rings.len()),
            c.rings.len(),
            to_next
        );
    }
    match bird.perch {
        Perch::Resting { .. } => line.push_str("\nResting   [Triangle / L] take off"),
        Perch::Flying if bird.can_land => line.push_str("\n[Triangle / L] land"),
        _ => {}
    }
    for mut tx in &mut text {
        tx.0 = line.clone();
    }
    let message = course.as_deref().and_then(|c| c.message.as_ref()).map_or(String::new(), |m| m.0.clone());
    for mut tx in &mut centre {
        tx.0 = message.clone();
    }
}
