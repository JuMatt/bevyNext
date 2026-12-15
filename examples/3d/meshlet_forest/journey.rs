//! The journey: the story mode (`docs/trade_wind/journey.md`, after the design "Trade Wind —
//! The Tern and the Canoe"). A white tern leads a lost voyaging canoe to land: a prologue, six
//! chapters of one day each, an epilogue. No words but the chapter cards, no fail state.
//!
//! This file holds the journey's state, its clock and sky, and the chapters: each a list of
//! beats, each beat a few lines that say what is in the world, what the bird must do, and what
//! follows. The air is in `journey_air.rs`, everything alive in `journey_life.rs`.

use super::journey_air::{self as airs, AirEnv, GustFront, Thermal};
use super::journey_life::{self as life, CanoeMode, Kind, Life, LifeEvent, Sails, Spawn};
use super::{Air, Bird, CameraCue, Controls, Flight, Hud, Mode, Perch, PerchSpot, PerchSpots, Screen};
use crate::origin::MapOrigin;
use crate::{env_or, props::Coat, tahiti};
use bevy::audio::AddAudioSource;
use bevy::prelude::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Ids of the story's own perches (the canoe's and the log's are `journey_life`'s).
const PERCH_ROOST: u32 = 10;
const PERCH_BRANCH: u32 = 11;
const PERCH_LEDGE: u32 = 12;
const PERCH_SUMMIT: u32 = 13;
const PERCH_NEST: u32 = 14;

const NAMES: [&str; 8] = [
    "",
    "I   THE EMPTY SEA",
    "II   THE BIRD PILE",
    "III   THE GREEN ISLAND",
    "IV   THE CROSSING",
    "V   THE MOUNTAIN THAT MAKES THE CLOUDS",
    "VI   THE PASS",
    "",
];

static SAVED: AtomicUsize = AtomicUsize::new(usize::MAX);
static DEBUG: Mutex<String> = Mutex::new(String::new());

fn save_path() -> std::path::PathBuf {
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(root).join("assets/trade_wind/cache/journey.save")
}

/// The furthest chapter the journey has ever come to (the pause's arc offers those again),
/// and whether it has ever been flown to its end (the title's free flight is then the
/// journey's own, after the credits).
static REACHED: AtomicUsize = AtomicUsize::new(0);
static FINISHED: AtomicUsize = AtomicUsize::new(0);

/// The chapter the journey was left in (0: not begun, or finished).
pub fn saved_chapter() -> usize {
    let cached = SAVED.load(Ordering::Relaxed);
    if cached != usize::MAX {
        return cached;
    }
    // (the file: the chapter it was left in, then the furthest ever reached, then 1 once the
    // journey has been finished; an older save has only the first)
    let text = std::fs::read_to_string(save_path()).unwrap_or_default();
    let mut numbers = text.split_whitespace().filter_map(|n| n.parse::<usize>().ok());
    let read = numbers.next().unwrap_or(0);
    REACHED.store(numbers.next().unwrap_or(0).max(read), Ordering::Relaxed);
    FINISHED.store(numbers.next().unwrap_or(0).min(1), Ordering::Relaxed);
    SAVED.store(read, Ordering::Relaxed);
    read
}

/// The journey has been flown to the end of its credits, now or before (`GAME_FINISHED=1`: as
/// if it had, for this run).
pub fn finished() -> bool {
    saved_chapter();
    FINISHED.load(Ordering::Relaxed) != 0 || env_or("GAME_FINISHED", 0u8) != 0
}

/// The credits are over: kept, with the save. (Every chapter has then been reached.)
pub fn mark_finished() {
    saved_chapter();
    FINISHED.store(1, Ordering::Relaxed);
    REACHED.fetch_max(6, Ordering::Relaxed);
    save(saved_chapter());
}

/// The furthest chapter ever reached (0: none; 7: the epilogue), whatever is being played now.
pub fn reached() -> usize {
    saved_chapter();
    REACHED.load(Ordering::Relaxed)
}

fn save(chapter: usize) {
    let furthest = reached().max(chapter);
    SAVED.store(chapter, Ordering::Relaxed);
    REACHED.store(furthest, Ordering::Relaxed);
    // (not from a test run: a journey started from the command line, flown on the autopilot or
    // taken as stills wrote the player's own save, and once it had flown to the credits the
    // title's free flight became the journey's, in its daylight skies)
    let testing = ["JOURNEY", "JOURNEY_AUTO", "SCREENSHOT", "STILL_IMAGE", "GAME_CHAPTER"].iter().any(|v| std::env::var(v).is_ok());
    if testing {
        return;
    }
    let _ = std::fs::write(save_path(), format!("{chapter} {furthest} {}", FINISHED.load(Ordering::Relaxed)));
}

/// The chapters as the menu lists them (`start_at` takes the index).
pub const CHAPTERS: [&str; 8] = [
    "Prologue   The storm",
    "I   The Empty Sea",
    "II   The Bird Pile",
    "III   The Green Island",
    "IV   The Crossing",
    "V   The Mountain that Makes the Clouds",
    "VI   The Pass",
    "Epilogue   The branch",
];

/// The chapter the menu asked for (`usize::MAX`: none, the saved one).
static WANTED: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The journey's next start is at this chapter, whatever was saved.
pub fn start_at(chapter: usize) {
    WANTED.store(chapter, Ordering::Relaxed);
}

pub fn forget_save() {
    save(0);
}

pub fn debug_hud() -> bool {
    env_or("JOURNEY_HUD", 0u8) != 0
}

pub fn debug_line() -> String {
    DEBUG.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Asks for the journey to begin (or go on from its saved chapter): inserted by the menu's
/// flight start, taken by [`begin`].
#[derive(Resource)]
pub struct Begin;

/// Where the bird should be going: what the look button points at, and what the test
/// autopilot flies to.
#[derive(Clone, Copy, Default)]
pub struct Objective {
    pub at: Vec3,
    pub radius: f32,
    /// Press skim-or-perch there.
    pub act: bool,
    /// Call there.
    pub call: bool,
    /// Circle it instead of holding course through it.
    pub circle: bool,
    /// Nothing to fly to: stay perched.
    pub stay: bool,
}

/// What is cut into the sea of cloud (chapter 6, design section 12: "the dive off the summit, down a
/// canyon in the cloud"; "a long ridge, dropping out of the cloud into clear air"). Map x, z.
#[derive(Clone, Copy, PartialEq)]
pub struct Cut {
    /// The canyon's middle, from its head to its mouth.
    pub way: [Vec2; 8],
    /// Half its width, and how deep it goes under the cloud's crests at its head and at its mouth.
    pub width: f32,
    pub depth: Vec2,
    /// A point of the cloud's edge, and the way out of it.
    pub edge: Vec2,
    pub out: Vec2,
}

/// The sky of the moment: what the weather system brings the world to.
#[derive(Clone, Copy)]
pub struct Sky {
    /// How far one sees, metres (haze, rain, cloud).
    pub visibility: f32,
    pub fog: Vec3,
    /// The cumulus layer: its coverage threshold (lower is more cloud; 1.1 none) and base.
    pub cover: f32,
    pub cloud_base: f32,
    /// 0 to 1: the storm's gloom, on top of the hour's own light.
    pub dark: f32,
    pub rain: f32,
    /// The share of the sun's light that gets through the murk (0: a grey day, no shadows and no
    /// road of light on the sea).
    pub sun: f32,
    /// The tower of cloud over Tahiti.
    pub tower: bool,
    /// A floor of cloud seen from above it, if any: the altitude of its crests over the high
    /// island (lower out to sea, see [`cloud_floor`]).
    pub floor: Option<f32>,
    /// A canyon through the sea of cloud and the edge it opens at, if the story has cut them.
    pub cut: Option<Cut>,
    /// The squall's wall: a point on its foot and the way it moves (map x, z).
    pub wall: Option<(Vec2, Vec2)>,
    /// A row of small cumulus from one point to another (map x, z), drawn by the cloud layer.
    pub row: Option<(Vec2, Vec2)>,
    /// A line of foam on the sea from one point to another (map x, z), drawn by the water.
    pub foam: Option<(Vec2, Vec2)>,
}

impl Sky {
    fn fair() -> Self {
        Self { visibility: 110_000.0, fog: Vec3::new(0.62, 0.74, 0.86), cover: 1.0, cloud_base: 1300.0, dark: 0.0, rain: 0.0, sun: 1.0, tower: false, floor: None, cut: None, wall: None, row: None, foam: None }
    }
}

#[derive(Resource)]
pub struct Journey {
    pub chapter: usize,
    pub beat: usize,
    /// Seconds she has rested on the beat's perch ([`Ctx::rested`]).
    rest: f32,
    /// Started at a later beat (a test): the clock jumps to its hour.
    snap_clock: bool,
    /// Seconds in the beat, and four counters a beat may use, cleared when it changes.
    pub t: f32,
    pub acc: [f32; 4],
    first: bool,
    /// The hour of the day, and the hour the beat brings it to.
    pub clock: f32,
    pub clock_to: f32,
    fade: f32,
    fade_to: f32,
    change: Option<(usize, usize)>,
    settle: f32,
    card: Option<(String, f32)>,
    title: f32,
    /// The credits, rolling: seconds since they began (negative: not rolling).
    credits: f32,
    prompt: Option<(&'static str, f32)>,
    seen: u32,
    pub objective: Objective,
    pub env: AirEnv,
    pub sky: Sky,
    sky_now: Sky,
    reveal: Option<(Vec3, f32)>,
    /// The lens it closes to, degrees (0: none).
    close: f32,
    /// Nothing is seen (1) but black, and all is heard: between the prologue's flashes.
    black: f32,
    lightning: f32,
    /// How many times the lightning has struck.
    strikes: u32,
    /// Where it strikes (map) and the way towards its light, if the story has a place for it.
    strike: Option<(Vec3, Vec3)>,
    /// The colour of the murk as drawn (the rain is seen against it).
    veil: Vec3,
    places: Option<Places>,
    speed: f32,
    auto: bool,
    log: bool,
    /// Signs found for the crew in chapter 1: the fish, the coconut, the cloud.
    signs: [bool; 3],
    flock_goal: usize,
    /// The score (`sounds::Score`): the theme's hearings (a count, with which form in its
    /// fraction: .1 its opening, .2 complete, .3 in full), the strings' swells, the held
    /// strings of the last dive (0 to 1), and the silence the story asks for.
    theme: f32,
    swells: u32,
    dive: f32,
    silence: bool,
    /// The wind asked (design section 4): 0 to 1, up while the look button is held and for a
    /// few seconds after; and how long the bird has flown away from where it is going (a
    /// minute of it, and a gust crosses its path unasked).
    pub asked: f32,
    astray: f32,
    /// Seconds until flying fish next burst from a wave ahead of a fast, low bird.
    fish_due: f32,
    /// The epilogue's view: where it is between the egg (0) and the valley (1), how long the
    /// look stick has been left alone, and which way the view turns by itself.
    gaze: f32,
    gaze_idle: f32,
    gaze_way: f32,
    /// Free flight after the credits: which of its eight skies (0 to 7; it opens on the
    /// sunset, 6, or the midday, 7, as the menu chose), and the sights found
    /// (a bit each, as `SIGHTS` lists them).
    free_sky: usize,
    sights: u64,
    /// Sets of waves at the reef passes (chapter 6, design section 12): seconds into the
    /// rhythm, and how hard the surf is breaking now (0 a lull, 1 a set; negative: no sets,
    /// the reef's own steady surf).
    set_clock: f32,
    pub sets: f32,
}

impl Default for Journey {
    fn default() -> Self {
        Self {
            chapter: 0,
            beat: 0,
            rest: 0.0,
            snap_clock: false,
            t: 0.0,
            acc: [0.0; 4],
            first: true,
            clock: 12.0,
            clock_to: 12.0,
            fade: 1.0,
            fade_to: 0.0,
            change: None,
            settle: 0.0,
            card: None,
            title: 0.0,
            credits: -1.0,
            set_clock: 0.0,
            sets: -1.0,
            prompt: None,
            seen: 0,
            objective: Objective::default(),
            env: AirEnv::default(),
            sky: Sky::fair(),
            sky_now: Sky::fair(),
            reveal: None,
            close: 0.0,
            black: 0.0,
            lightning: 0.0,
            strikes: 0,
            strike: None,
            veil: Vec3::ZERO,
            places: None,
            speed: env_or("JOURNEY_SPEED", 1.0_f32).max(0.1),
            auto: env_or("JOURNEY_AUTO", 0u8) != 0,
            log: env_or("JOURNEY_LOG", 0u8) != 0,
            signs: [false; 3],
            flock_goal: 0,
            theme: 0.0,
            swells: 0,
            dive: 0.0,
            silence: false,
            asked: 0.0,
            astray: 0.0,
            fish_due: 12.0,
            gaze: 0.0,
            gaze_idle: 10.0,
            gaze_way: 1.0,
            free_sky: env_or("FREE_SKY", 6usize) % FREE_SKIES,
            sights: sights_saved(),
        }
    }
}

/// The places of the story, found on the map once (`Dem::world_at` of their latitude and
/// longitude, then the ground looked at for a beach, a summit, a ledge).
struct Places {
    maiao_beach: Vec3,
    maiao_roost: Vec3,
    sea_start: Vec2,
    pile: Vec2,
    moorea_off: Vec2,
    pass_out: Vec2,
    pass_mid: Vec2,
    pass_in: Vec2,
    bay: Vec2,
    bay_branch: Vec3,
    rotui_face: Vec3,
    rotui_top: Vec3,
    thermal: Vec2,
    ridge: Vec3,
    whales: Vec2,
    camp: Vec3,
    camp_roost: Vec3,
    moorea_east: Vec2,
    tahiti_west: Vec2,
    ledge: Vec3,
    valley: Vec<Vec3>,
    falls: Vec3,
    summit: Vec3,
    iti_ridge: Vec<Vec3>,
    te_pari: Vec2,
    lead: Vec<Vec2>,
    havae: [Vec2; 4],
    landing: Vec3,
    nest_tree: Vec3,
    /// Where the egg lies on its bare branch, and the turn that points the branch out to sea.
    nest: Vec3,
    nest_yaw: f32,
    village: Vec3,
    tahiti_top: Vec3,
    /// The rocks put at the ledge and on the summit.
    rocks: Vec<crate::props::Placed>,
    /// The dead trees she roosts in: on Maiao, by the bay, over the camp.
    snags: [Snag; 3],
    /// Where the flock settles on the summit, the way each faces.
    summit_seats: Vec<(Vec3, Vec3)>,
}

/// A dead tree standing over the forest (`docs/trade_wind/snag.py`), where a bird that comes in from
/// the sea can settle: the top of a canopy is no place for long wings, and the roosts were points in
/// the air over one.
struct Snag {
    base: Vec3,
    yaw: f32,
    scale: f32,
    /// Where birds sit, the top of the branch under their feet, and the way each faces; hers first.
    seats: Vec<(Vec3, Vec3)>,
}

/// How high the model's perch is.
const SNAG_PERCH: f32 = 24.0;

impl Snag {
    /// One in the forest about `near`, its perch well over the crowns and with an open view to `view`.
    fn find(dem: &tahiti::Dem, near: Vec2, reach: f32, view: Vec2) -> Self {
        let step = (reach / 24.0).clamp(5.0, 15.0);
        let n = (reach / step) as i32;
        let over = |h: f32| ((h + 6.5) / SNAG_PERCH).clamp(0.6, 1.15);
        let mut best = (f32::MIN, near);
        for j in -n..=n {
            for i in -n..=n {
                let q = near + Vec2::new(i as f32, j as f32) * step;
                let (g, cover) = (dem.ground(q.x, q.y), dem.forest_cover(q.x, q.y));
                let off = q.distance(near);
                if g < 1.5 || cover < 0.45 || off > reach || dem.slope(q.x, q.y) > 0.9 || dem.rivers.nearest(q.x, q.y).is_some_and(|(d, _, half, _)| d < half + 6.0) {
                    continue;
                }
                let eye = g + SNAG_PERCH * over(dem.canopy_height(q.x, q.y));
                let way = (view - q).normalize_or(Vec2::X);
                // (how far under the eye the highest thing before it stays, as a slope)
                let open = (1..24)
                    .map(|k| {
                        let d = k as f32 * 18.0;
                        let p = q + way * d;
                        (eye - dem.ground(p.x, p.y) - dem.canopy_height(p.x, p.y)) / d
                    })
                    .fold(f32::MAX, f32::min);
                // (and whether `view` itself is seen, not hidden behind the trees before it)
                let far = view.distance(q).max(1.0);
                let low = dem.ground(view.x, view.y).max(0.0) + 1.5;
                let sees = (1..40)
                    .map(|k| {
                        let s = k as f32 / 40.0;
                        let p = q + (view - q) * s;
                        if s * far < 4.0 || (1.0 - s) * far < 6.0 { f32::MAX } else { eye + (low - eye) * s - dem.ground(p.x, p.y) - dem.canopy_height(p.x, p.y) }
                    })
                    .fold(f32::MAX, f32::min);
                let score = open.clamp(-0.6, 0.12) * 3.0 - off / reach * 0.5 + cover * 0.2 + (sees / 8.0).clamp(-1.0, 0.25) * 0.8;
                if score > best.0 {
                    best = (score, q);
                }
            }
        }
        let q = best.1;
        let way = (view - q).normalize_or(Vec2::X);
        let (base, yaw, scale) = (Vec3::new(q.x, dem.ground(q.x, q.y), q.y), (-way.x).atan2(-way.y), over(dem.canopy_height(q.x, q.y)));
        let turn = Quat::from_rotation_y(yaw);
        let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
        let text = std::fs::read_to_string(std::path::PathBuf::from(root).join("assets/trade_wind/journey/snag.seats")).unwrap_or_default();
        let mut seats: Vec<(Vec3, Vec3)> = text
            .lines()
            .filter_map(|line| {
                let v: Vec<f32> = line.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                let [x, y, z, a, b] = v[..] else { return None };
                Some((base + turn * (Vec3::new(x, y, z) * scale), turn * Vec3::new(a, 0.0, b)))
            })
            .collect();
        if seats.is_empty() {
            seats.push((base + turn * (Vec3::new(0.14, SNAG_PERCH, -5.65) * scale), turn * Vec3::NEG_Z));
        }
        Self { base, yaw, scale, seats }
    }

    fn prop(&self) -> Spawn {
        Spawn::prop("snag", self.base, self.yaw, self.scale, 70)
    }
}

/// The highest ground within `reach` of `p`.
fn peak_near(dem: &tahiti::Dem, p: Vec2, reach: f32) -> Vec3 {
    // The elevation model's highest point (the drawn ground's crags and teeth, tens of metres
    // of made-up relief, could put a lesser summit's tooth above it), then the drawn ground's
    // top within 60 m of it
    let mut best = (dem.model(p.x, p.y), p);
    let n = (reach / 25.0) as i32;
    for j in -n..=n {
        for i in -n..=n {
            let q = p + Vec2::new(i as f32, j as f32) * 25.0;
            let h = dem.model(q.x, q.y);
            if h > best.0 {
                best = (h, q);
            }
        }
    }
    let mut top = Vec3::new(best.1.x, dem.ground(best.1.x, best.1.y), best.1.y);
    for j in -12..=12 {
        for i in -12..=12 {
            let q = best.1 + Vec2::new(i as f32, j as f32) * 5.0;
            let h = dem.ground(q.x, q.y);
            if q.distance(best.1) <= 60.0 && h > top.y {
                top = Vec3::new(q.x, h, q.y);
            }
        }
    }
    top
}

/// The beach nearest to `p`: sand a metre or so above the sea.
fn beach_near(dem: &tahiti::Dem, p: Vec2, reach: f32) -> Vec3 {
    let mut best = (f32::MAX, Vec3::new(p.x, dem.ground(p.x, p.y).max(0.5), p.y));
    let n = (reach / 12.0) as i32;
    for j in -n..=n {
        for i in -n..=n {
            let q = p + Vec2::new(i as f32, j as f32) * 12.0;
            let g = dem.ground(q.x, q.y);
            if (0.7..2.2).contains(&g) && dem.sand(q.x, q.y) > 0.6 {
                let d = q.distance(p);
                if d < best.0 {
                    best = (d, Vec3::new(q.x, g, q.y));
                }
            }
        }
    }
    best.1
}

/// The way to the nearest sea from `at` (map x, z): where a bird on the shore looks out (the
/// ledge's bird faced a point on the coast that lay inland of it, and the camera behind it
/// looked into the trees).
fn seaward_of(dem: &tahiti::Dem, at: Vec2) -> Vec2 {
    // (the way with the most open sea over the next two kilometres, the nearer the more: at the
    // water's edge many ways reach the sea in a step, and the first of them ran along the beach)
    let mut best = (f32::MIN, Vec2::NEG_X);
    for k in 0..72 {
        let way = Vec2::from_angle(k as f32 / 72.0 * std::f32::consts::TAU);
        let open: f32 = (1..80).map(|n| if dem.model(at.x + way.x * n as f32 * 25.0, at.y + way.y * n as f32 * 25.0) < 0.5 { 1.0 / (1.0 + n as f32 * 0.05) } else { 0.0 }).sum();
        if open > best.0 {
            best = (open, way);
        }
    }
    best.1
}

/// Chapter 3's wind: from the bay towards the high ridge, the way the chapter goes (design
/// section 4: in every chapter the wind blows towards its goal), across Rotui on the way.
fn green_wind(bay: Vec2, ridge: Vec3) -> Vec2 {
    (ridge.xz() - bay).normalize_or(Vec2::Y)
}

impl Places {
    fn find(dem: &tahiti::Dem) -> Self {
        let at = |lat: f64, lon: f64| dem.world_at(lat, lon);
        let maiao = at(-17.655, -150.630);
        let maiao_beach = beach_near(dem, maiao + Vec2::new(-1500.0, 0.0), 2500.0);
        let pass_out = at(-17.4760, -149.8530);
        let pass_in = at(-17.4900, -149.8525);
        let bay = at(-17.5040, -149.8520);
        let rotui_top = peak_near(dem, at(-17.5075, -149.838), 900.0);
        let ridge = peak_near(dem, at(-17.553, -149.822), 1500.0);
        // (chapter 3's wind blows from the bay to the high ridge, the chapter's way, and
        // Rotui's windward face is the one it strikes)
        let wind_to = green_wind(bay, ridge);
        let face = rotui_top.xz() - wind_to * 650.0;
        let camp = beach_near(dem, at(-17.5165, -149.851), 1500.0);
        // Tahiti: a ledge on the west coast, steep and near the sea
        let coast = at(-17.605, -149.622);
        let mut ledge = (0.0f32, Vec3::new(coast.x, dem.ground(coast.x, coast.y).max(2.0), coast.y));
        for j in -60..=60 {
            for i in -60..=60 {
                let q = coast + Vec2::new(i as f32, j as f32) * 25.0;
                let g = dem.ground(q.x, q.y);
                let inland = dem.inland_distance(q.x, q.y);
                // (a sea cliff, not a river's gorge, which is steeper but has trees and no sea:
                // clear of rivers, the ground falling away to the sea in front of it)
                let clear_of_rivers = dem.rivers.clearance(q.x, q.y) > 0.95 && dem.rivers.nearest(q.x, q.y).is_none_or(|(d, _, half, _)| d > half + 60.0);
                // (the west coast is a plain, with no sea cliff in the model: a low black rock at
                // the shore, the sea in front of it, "a grey, dripping dawn on an empty shore")
                let way = seaward_of(dem, q);
                let falls_away = dem.model(q.x + way.x * 50.0, q.y + way.y * 50.0) < g - 2.0;
                if (3.0..16.0).contains(&g) && (8.0..70.0).contains(&inland) && clear_of_rivers && falls_away {
                    // (the forest is kept off it: `tahiti::BARE`, which must be moved with it)
                    let score = dem.slope(q.x, q.y) - q.distance(coast) / 6000.0;
                    if score > ledge.0 {
                        ledge = (score, Vec3::new(q.x, g, q.y));
                    }
                }
            }
        }
        // The valley of chapter 5: the river that reaches the sea nearest the Punaruu's mouth,
        // from its mouth inland
        let mouth = at(-17.6355, -149.6105);
        let river = dem
            .rivers
            .rivers
            .iter()
            .filter(|r| r.points.len() > 120 && r.points.last().is_some_and(|p| p.level < 2.0))
            .min_by(|a, b| a.points.last().unwrap().xz.distance(mouth).total_cmp(&b.points.last().unwrap().xz.distance(mouth)));
        let mut valley = Vec::new();
        let mut falls = None;
        if let Some(river) = river {
            let pts: Vec<_> = river.points.iter().rev().collect();
            for (k, p) in pts.iter().enumerate() {
                if k % 60 == 0 {
                    valley.push(Vec3::new(p.xz.x, p.level, p.xz.y));
                }
                if p.plunge > 20.0 && falls.is_none() && k > pts.len() / 3 {
                    falls = Some(Vec3::new(p.xz.x, p.level, p.xz.y));
                }
            }
        }
        if valley.len() < 3 {
            valley = (0..6).map(|k| { let q = mouth + Vec2::new(900.0 * k as f32, 0.0); Vec3::new(q.x, dem.ground(q.x, q.y).max(0.0), q.y) }).collect();
        }
        let falls = falls.unwrap_or(valley[valley.len() * 3 / 4]);
        let summit = peak_near(dem, at(-17.6233, -149.495), 3500.0);
        // The rocks: the ledge's at the water's edge, the summit's on its top; and where she stands on each
        let seaward = seaward_of(dem, ledge.1.xz());
        let edge = (0..120).map(|k| ledge.1.xz() + seaward * k as f32).find(|q| dem.ground(q.x, q.y) < 0.5).unwrap_or(ledge.1.xz());
        let mut rocks = heap(dem, edge, seaward, Coat::Wet, &LEDGE_ROCKS);
        let stand = crate::props::stand_on(&rocks, edge - seaward * 0.6, 3.4, seaward).unwrap_or(ledge.1);
        ledge.1 = stand;
        let out = (at(-17.8930, -149.1800) - summit.xz()).normalize_or(Vec2::X);
        let mut top = heap(dem, summit.xz(), out, Coat::Weathered, &SUMMIT_ROCKS);
        let highest = crate::props::stand_on(&top, summit.xz() + out * 0.4, 2.6, out).unwrap_or(summit);
        // (and where the flock can, about her: none between her and the eye behind her)
        let mut summit_seats: Vec<(Vec3, Vec3)> = Vec::new();
        let beside = Vec2::new(-out.y, out.x);
        for (k, (aside, ahead)) in [
            (-0.75, 0.15), (0.85, 0.25), (-1.35, -0.15), (1.45, 0.0), (-1.0, 0.85), (0.45, 1.05), (-2.0, 0.3), (2.0, 0.45), (1.3, 1.0), (-0.3, 1.5), (-1.7, 1.3), (2.6, 0.2), (-2.7, -0.1), (1.0, 2.0), (-1.1, 2.2), (3.1, 1.0), (-3.2, 1.2),
        ]
        .into_iter()
        .enumerate()
        {
            let about = highest.xz() + beside * aside + out * ahead;
            if let Some(seat) = crate::props::stand_on(&top, about, 0.42, out)
                && seat.y > dem.ground(seat.x, seat.z) + 0.05
                && seat.distance(highest) > 0.55
                && summit_seats.iter().all(|s| s.0.distance(seat) > 0.55)
            {
                let facing = Quat::from_rotation_y(0.9 * (k as f32 * 1.7).sin()) * Vec3::new(out.x, 0.0, out.y);
                summit_seats.push((seat, facing));
            }
        }
        info!("Journey: {} places for the flock on the summit.", summit_seats.len());
        top.extend(ferns_about(dem, summit.xz(), highest, &SUMMIT_ROCKS, out));
        rocks.extend(top);
        let taravao = at(-17.735, -149.300);
        let iti = peak_near(dem, at(-17.810, -149.225), 2500.0);
        // The valley mouth inside the Hava'e pass: the flattest low ground of its glade for
        // the people's houses, the beach in front of it for the canoe, and the tree of the
        // last chapter between the two
        let glade = at(-17.856137, -149.251059);
        let mut flat = (f32::MAX, glade);
        for j in -16..=16 {
            for i in -16..=16 {
                let q = glade + Vec2::new(i as f32, j as f32) * 12.0;
                let g = dem.ground(q.x, q.y);
                if !(1.2..14.0).contains(&g) || q.distance(glade) > 85.0 {
                    continue;
                }
                // (how far the ground departs from level over a house's length and a hamlet's)
                let tilt = [(18.0, 0.0), (-18.0, 0.0), (0.0, 18.0), (0.0, -18.0), (45.0, 0.0), (-45.0, 0.0), (0.0, 45.0), (0.0, -45.0)]
                    .iter()
                    .map(|d: &(f32, f32)| (dem.ground(q.x + d.0, q.y + d.1) - g).abs())
                    .fold(0.0, f32::max);
                if tilt < flat.0 {
                    flat = (tilt, q);
                }
            }
        }
        let green = flat.1;
        let landing = beach_near(dem, glade, 260.0);
        let inland = (green - landing.xz()).normalize_or(Vec2::NEG_Y);
        let rise = landing.xz() + inland * (green.distance(landing.xz()) * 0.5).clamp(22.0, 60.0);
        let nest_tree = Vec3::new(rise.x, dem.ground(rise.x, rise.y), rise.y);
        // The way in: up the deep water beside the reef the wave runs along, a hundred metres off it, to the
        // pass and through it to the beach
        let throat = at(-17.85983, -149.25263);
        let within = landing.xz() + (throat - landing.xz()).normalize_or(Vec2::Y) * 75.0;
        let havae = super::wave::find(dem).map_or([at(-17.8680, -149.2552), at(-17.86235, -149.25367), throat, within], |(start, along, way)| {
            let off = { let side = Vec2::new(-along.y, along.x); if side.dot(way) > 0.0 { -side } else { side } } * 100.0;
            [start - along * 190.0 + off, start + along * 130.0 + off, throat, within]
        });
        for w in havae.windows(2) {
            let depths: Vec<i32> = (0..=8).map(|k| w[0].lerp(w[1], k as f32 / 8.0)).map(|p| -dem.ground(p.x, p.y).round() as i32).collect();
            info!("Journey: the way in through the pass, {:.0} {:.0} to {:.0} {:.0}: {depths:?} m deep.", w[0].x, w[0].y, w[1].x, w[1].y);
        }
        let off_maiao = (maiao_beach.xz() - maiao).normalize_or(Vec2::NEG_X);
        let snags = [
            Snag::find(dem, maiao_beach.xz() - off_maiao * 150.0, 400.0, maiao_beach.xz() + off_maiao * 400.0),
            Snag::find(dem, at(-17.5060, -149.8580), 500.0, bay),
            Snag::find(dem, camp.xz(), 170.0, camp.xz()),
        ];
        Self {
            maiao_beach,
            maiao_roost: snags[0].seats[0].0,
            sea_start: maiao + Vec2::new(-46_000.0, 3000.0),
            pile: maiao + Vec2::new(-9000.0, 1500.0),
            moorea_off: pass_out + Vec2::new(-2600.0, -3000.0),
            pass_out,
            pass_mid: at(-17.4830, -149.8530),
            pass_in,
            bay,
            bay_branch: snags[1].seats[0].0,
            rotui_face: Vec3::new(face.x, dem.ground(face.x, face.y) + 60.0, face.y),
            rotui_top,
            thermal: at(-17.535, -149.835),
            ridge,
            whales: at(-17.535, -149.742),
            camp,
            camp_roost: snags[2].seats[0].0,
            moorea_east: at(-17.53, -149.735),
            tahiti_west: at(-17.603, -149.640),
            ledge: ledge.1,
            valley,
            falls,
            summit: highest,
            iti_ridge: vec![
                Vec3::new(taravao.x, 420.0, taravao.y),
                iti + Vec3::Y * 150.0,
            ],
            te_pari: at(-17.8930, -149.1800),
            lead: vec![at(-17.8990, -149.2050), at(-17.8930, -149.2330), at(-17.8760, -149.2560)],
            // (out at sea, the pass, inside it, and the lagoon off the landing beach)
            havae,
            landing,
            nest_tree,
            // (the tree turned so its bare branch runs along the shore: seen from the seaward
            // side it crosses the view, with the valley behind it)
            nest: nest_tree + Vec3::new(-inland.y, 0.0, inland.x) * 3.27 + Vec3::Y * 5.05,
            nest_yaw: inland.y.atan2(-inland.x),
            village: Vec3::new(green.x, dem.ground(green.x, green.y), green.y),
            tahiti_top: summit,
            rocks,
            snags,
            summit_seats,
        }
    }
}

/// A heap of rocks about `at`, their front towards `front` (map x, z): for each the piece, its size over
/// the scan's own, how far forward and to the right, how deep in the ground, its turn.
fn heap(dem: &tahiti::Dem, at: Vec2, front: Vec2, coat: Coat, rocks: &[(&'static str, f32, f32, f32, f32, f32)]) -> Vec<crate::props::Placed> {
    let right = Vec2::new(-front.y, front.x);
    let turn = (-front.x).atan2(-front.y);
    rocks
        .iter()
        .map(|&(piece, size, forward, aside, sunk, yaw)| {
            let p = at + front * forward + right * aside;
            // (the lowest ground under it: on a slope a rock let in by its middle hung out over the fall)
            let ground = (0..8)
                .map(|k| p + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4) * size * 0.75)
                .chain([p])
                .map(|q| dem.ground(q.x, q.y))
                .fold(f32::MAX, f32::min)
                .lerp(dem.ground(p.x, p.y), 0.5)
                .max(-1.6);
            crate::props::Placed { piece, coat, at: Transform::from_xyz(p.x, ground - sunk, p.y).with_rotation(Quat::from_rotation_y(turn + yaw)).with_scale(Vec3::splat(size)) }
        })
        .collect()
}

/// Ferns in the lee of a summit's rocks and down its sides: knee-high, so what stands on the rocks (a
/// bird of forty centimetres) sees over them. Thickest at the rocks' feet.
fn ferns_about(dem: &tahiti::Dem, at: Vec2, stand: Vec3, rocks: &[(&'static str, f32, f32, f32, f32, f32)], front: Vec2) -> Vec<crate::props::Placed> {
    let right = Vec2::new(-front.y, front.x);
    let stones: Vec<(Vec2, f32)> = rocks.iter().map(|r| (at + front * r.2 + right * r.3, r.1)).collect();
    let pick = |k: usize, n: f32| ((k as f32 * 12.9898 + n * 78.233).sin() * 43758.547).rem_euclid(1.0);
    (0..900)
        .filter_map(|k| {
            let p = at + Vec2::from_angle(pick(k, 1.0) * std::f32::consts::TAU) * (1.2 + 19.0 * pick(k, 2.0));
            let near = stones.iter().map(|(q, size)| p.distance(*q) / size).fold(f32::MAX, f32::min);
            // (in clumps, none on a rock, none where she stands)
            let clump = 0.5 + 0.5 * (p.x * 0.9 + (p.y * 0.7).sin() * 2.0).sin() * (p.y * 1.1 + (p.x * 0.6).sin() * 2.0).cos();
            if near < 0.75 || p.distance(stand.xz()) < 2.0 || pick(k, 3.0) > (1.7 - 0.5 * near).clamp(0.12, 0.8) * clump.max(0.2) * 1.3 {
                return None;
            }
            let ground = dem.ground(p.x, p.y);
            let lean = Vec3::new(dem.ground(p.x - 0.5, p.y) - dem.ground(p.x + 0.5, p.y), 1.6, dem.ground(p.x, p.y - 0.5) - dem.ground(p.x, p.y + 0.5)).normalize();
            let piece = ["fern_a", "fern_b", "fern_c", "fern_d"][(pick(k, 4.0) * 3.99) as usize];
            let turn = Quat::from_rotation_arc(Vec3::Y, lean) * Quat::from_rotation_y(pick(k, 5.0) * std::f32::consts::TAU);
            Some(crate::props::Placed { piece, coat: Coat::Scanned, at: Transform::from_xyz(p.x, ground - 0.05, p.y).with_rotation(turn).with_scale(Vec3::splat(0.5 + 0.6 * pick(k, 6.0))) })
        })
        .collect()
}

/// Black rocks on the shore where the storm lets her go (design section 10: "surf, then a black
/// cliff; land on a ledge"): the west coast is a plain of sand, so the rocks are put there, a stack
/// as high as a house with its foot in the swash.
const LEDGE_ROCKS: [(&str, f32, f32, f32, f32, f32); 11] = [
    ("moss_rock_11", 4.2, -0.6, 0.0, 1.0, 0.25),
    ("moss_rock_13", 4.4, -3.8, -6.4, 1.2, 2.5),
    ("moss_rock_04", 3.3, -4.6, 5.2, 1.3, 1.1),
    ("moss_rock_10", 3.4, 4.6, -2.0, 1.3, 0.5),
    ("moss_rock_07", 3.0, 5.0, 4.2, 0.9, 2.9),
    ("moss_rock_05", 2.5, 8.6, -5.2, 1.5, 0.4),
    ("moss_rock_08", 3.0, 2.6, -8.2, 0.9, 1.6),
    ("moss_rock_12", 2.4, 8.2, 1.0, 1.1, 2.1),
    ("moss_rock_06", 2.9, -6.8, 0.4, 1.0, 0.8),
    ("moss_rock_03", 2.6, 1.0, 9.0, 1.2, 0.35),
    ("moss_rock_09", 2.2, 11.5, -1.5, 0.9, 1.2),
];

/// The top of the mountain that makes the clouds: bare rock and moss, the highest there is.
const SUMMIT_ROCKS: [(&str, f32, f32, f32, f32, f32); 10] = [
    ("moss_rock_11", 2.6, 0.0, 0.0, 0.5, 0.4),
    ("moss_rock_10", 2.2, 0.6, -0.4, -1.9, 1.9),
    ("moss_rock_13", 2.5, 2.6, 3.6, 0.8, 0.2),
    ("moss_rock_04", 1.9, -1.8, -3.6, 0.8, 2.3),
    ("moss_rock_02", 1.5, 4.8, -2.6, 0.5, 0.9),
    ("moss_rock_08", 2.2, -3.6, 2.8, 0.4, 1.2),
    ("moss_rock_12", 1.8, 6.2, 1.4, 0.4, 2.7),
    ("moss_rock_05", 1.2, -5.4, -1.0, 0.4, 0.1),
    ("moss_rock_09", 1.6, 2.6, -5.6, 0.4, 1.7),
    ("moss_rock_07", 1.6, -2.4, 6.6, 0.4, 0.6),
];

pub struct JourneyPlugin;

fn active(flight: Res<Flight>) -> bool {
    flight.active == Some(Mode::Journey)
}

impl Plugin for JourneyPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<WeatherMaterial>::default(), MaterialPlugin::<RainMaterial>::default(), MaterialPlugin::<WindMaterial>::default(), MaterialPlugin::<life::SailMaterial>::default(), MaterialPlugin::<life::FireMaterial>::default()))
            .add_audio_source::<crate::sounds::Storm>()
            .add_audio_source::<crate::sounds::Scene>()
            .add_audio_source::<crate::sounds::Shot>()
            .add_systems(Startup, (storm_sound, world_sound_setup))
            .add_systems(Update, world_sound.after(super::chase_camera).after(rain))
            .add_audio_source::<crate::sounds::Score>()
            .add_systems(Startup, score_setup)
            .add_systems(Update, score_state.after(super::fly))
            .add_systems(Update, sea_state)
            .add_systems(Update, pass_sets.run_if(in_state(Screen::Playing)))
            .add_systems(Update, call_ring.after(super::fly).run_if(in_state(Screen::Playing)))
            .add_systems(Update, wind_shown.after(super::chase_camera).after(swell_state))
            .init_resource::<airs::Swell>()
            .add_systems(Update, swell_state.before(super::read_controls))
            .init_resource::<Journey>()
            .init_resource::<Life>()
            .add_systems(Startup, life::setup_life)
            .add_systems(
                Update,
                (begin, life::canoe, air, auto_controls)
                    .chain()
                    .after(super::read_controls)
                    .before(super::fly)
                    .run_if(in_state(Screen::Playing))
                    .run_if(active),
            )
            .add_systems(
                Update,
                (auto_steer, life::verbs, life::creatures, life::rigs, life::limbs, story, life::spawner, life::wings, cues)
                    .chain()
                    .after(super::fly)
                    .before(super::chase_camera)
                    .run_if(in_state(Screen::Playing))
                    .run_if(active),
            )
            .add_systems(Update, (weather, rain, interface).chain().after(super::chase_camera).run_if(in_state(Screen::Playing)).run_if(active))
            .add_systems(Update, life::sail_cloth.after(life::canoe).run_if(in_state(Screen::Playing)).run_if(active))
            .add_systems(Update, keep_perches_clear.run_if(in_state(Screen::Playing)).run_if(active))
            .add_systems(Update, canopy_wind.run_if(in_state(Screen::Playing)))
            .add_systems(OnExit(Screen::Playing), leave)
            .add_systems(Update, restore)
            .add_systems(Update, free_hour.after(restore));
    }
}

/// Free flight's hour, chosen in its menu: the bench's own sunset, or midday.
static FREE_MIDDAY: AtomicBool = AtomicBool::new(false);

/// Whether free flight is flown at midday (`FREE_TIME=midday` for a test run).
pub fn free_midday() -> bool {
    FREE_MIDDAY.load(Ordering::Relaxed) || env_or("FREE_TIME", String::new()) == "midday"
}

pub fn set_free_midday(midday: bool) {
    FREE_MIDDAY.store(midday, Ordering::Relaxed);
}

/// Free flight's midday: the sun two hours past its height, 39 degrees up in the north-west: full
/// day, and still the light and shade that give the mountains their form (at half past noon it
/// stood over them and flattened them). The hour's light is the journey's (`sun_at`).
const FREE_MIDDAY_CLOCK: f32 = 14.0;

/// Free flight (the menu's, before the journey's end) at its chosen hour: the sun put where
/// the hour has it, the sky's light, the clouds' and the island's lighting bakes after it (each
/// hour its own: `SunBake` keeps the other to swap back at once); the bench's sunset kept to
/// come back to. (The journey's own free flight, after the credits, has its skies for it.)
///
/// It is put there as the takeoff card comes up, for all that follows the sun to be ready behind it: the
/// shade of the land and of the forest, the shadow maps, the light from voxels. (Put there when the flight
/// had begun, they caught up with it in front of the player, the far ones after half a minute)
fn free_hour(
    flight: Res<Flight>,
    screen: Res<State<Screen>>,
    mut lights: Query<(&mut Transform, &mut DirectionalLight), Without<Camera3d>>,
    mut bake: ResMut<tahiti::SunBake>,
    mut refresh: ResMut<crate::sky_light::SkyLightRefresh>,
    mut clouds: ResMut<Assets<crate::CloudMaterial>>,
    mut state: Local<(Option<bool>, Option<(Transform, f32)>)>,
) {
    let (applied, bench) = &mut *state;
    let taking_off = *screen.get() == Screen::Takeoff && flight.pending == Some(Mode::Free);
    let free = taking_off || flight.active == Some(Mode::Free);
    // While the title is up, midday's bakes are made ready (see `SunBake::ahead`)
    bake.ahead = flight.active.is_none().then(|| {
        let towards = sun_at(FREE_MIDDAY_CLOCK).0;
        towards.with_y(towards.y.max(0.03)).normalize()
    });
    let wanted = free && free_midday();
    if (free && *applied == Some(wanted)) || (!free && *applied != Some(true)) {
        if !free {
            *applied = None;
        }
        return;
    }
    let towards = if wanted {
        if bench.is_none() {
            *bench = lights.iter().next().map(|(t, l)| (*t, l.illuminance));
        }
        let (towards, light) = sun_at(FREE_MIDDAY_CLOCK);
        for (mut t, mut sun) in &mut lights {
            *t = Transform::default().looking_to(-towards, Vec3::Y);
            sun.illuminance = light_consts::lux::RAW_SUNLIGHT * light;
        }
        towards
    } else {
        let Some((t0, lux)) = *bench else {
            *applied = if free { Some(false) } else { None };
            return;
        };
        for (mut t, mut sun) in &mut lights {
            *t = t0;
            sun.illuminance = lux;
        }
        t0.rotation * Vec3::Z
    };
    let towards_cloud = towards.with_y(towards.y.max(0.03)).normalize();
    let ids: Vec<_> = clouds.ids().collect();
    for id in ids {
        if let Some(mut material) = clouds.get_mut(id) {
            material.sun = towards_cloud.extend(material.sun.w);
            // (a fair trade-wind sky: more cloud by day than under the sunset)
            if free && env_or("CLOUDS", 0.0) == 0.0 {
                material.params.x = if wanted { 0.55 } else { 0.7 };
            }
        }
    }
    bake.wanted = Some(towards.with_y(towards.y.max(0.03)).normalize());
    refresh.0 = true;
    *applied = if free { Some(wanted) } else { None };
}

/// Leaving the flight (the menu): the world goes back to how the other modes expect it.
fn leave(mut cue: ResMut<CameraCue>) {
    *cue = CameraCue::default();
}

/// The world as the other modes have it, kept from before the journey touched it.
#[derive(Resource)]
struct Before {
    sun: Transform,
    illuminance: f32,
    cover: f32,
    cloud_base: f32,
}

/// When the flight is no longer the journey (its credits are over, or free flight was chosen
/// from the menu): its canoe, creatures and weather go, and the sun is put back.
fn restore(
    mut commands: Commands,
    flight: Res<Flight>,
    before: Option<Res<Before>>,
    mut was: Local<bool>,
    mut life: ResMut<Life>,
    mut spots: ResMut<PerchSpots>,
    mut config: ResMut<crate::Config>,
    mut lights: Query<(&mut Transform, &mut DirectionalLight), Without<Camera3d>>,
    cameras: Query<Entity, With<Camera3d>>,
    mut bake: ResMut<tahiti::SunBake>,
    mut refresh: ResMut<crate::sky_light::SkyLightRefresh>,
    mut clouds: ResMut<Assets<crate::CloudMaterial>>,
    creatures: Query<Entity, Or<(With<life::Creature>, With<life::CanoeParts>)>>,
    mut extras: Query<&mut Visibility, Or<(With<Rain>, With<Weather>, With<Bolt>)>>,
) {
    let on = flight.active == Some(Mode::Journey);
    if on || !*was {
        *was = on;
        return;
    }
    *was = false;
    for e in &creatures {
        commands.entity(e).despawn();
    }
    *life = Life::default();
    spots.0.clear();
    for mut v in &mut extras {
        *v = Visibility::Hidden;
    }
    for camera in &cameras {
        commands.entity(camera).remove::<DistanceFog>();
    }
    commands.insert_resource(crate::cumulus::Seeing(f32::MAX));
    let Some(before) = before else {
        return;
    };
    for (mut t, mut sun) in &mut lights {
        *t = before.sun;
        sun.illuminance = before.illuminance;
    }
    let towards = before.sun.rotation * Vec3::Z;
    config.cloud_base = before.cloud_base;
    let ids: Vec<_> = clouds.ids().collect();
    for id in ids {
        if let Some(mut material) = clouds.get_mut(id) {
            material.params.x = before.cover;
            material.sun = towards.extend(material.sun.w);
            material.slab.x = before.cloud_base;
            material.slab.y = config.cloud_thickness;
        }
    }
    bake.wanted = Some(towards);
    refresh.0 = true;
}

/// Starts the journey: finds its places, and opens the chapter it was left in (or the one
/// `JOURNEY=chapter[,beat]` names).
fn begin(mut commands: Commands, wanted: Option<Res<Begin>>, mut j: ResMut<Journey>, island: Option<Res<tahiti::Island>>) {
    if wanted.is_none() {
        return;
    }
    let Some(island) = island else {
        return;
    };
    commands.remove_resource::<Begin>();
    if j.places.is_none() {
        let p = Places::find(&island.dem);
        let d = &island.dem;
        info!(
            "Journey: landing {} village {} (forest {:.2}, glade {:.2}) nest tree {} summit {} ledge {} (forest {:.2}, slope {:.2}, at {:?}) falls {}.",
            p.landing, p.village, d.forest_cover(p.village.x, p.village.z), d.glade(p.village.x, p.village.z), p.nest_tree, p.summit, p.ledge, d.forest_cover(p.ledge.x, p.ledge.z), d.slope(p.ledge.x, p.ledge.z), d.lat_lon(p.ledge.xz()), p.falls
        );
        crate::props::place(p.rocks.clone());
        j.places = Some(p);
    }
    let asked: Vec<usize> = std::env::var("JOURNEY").ok().map(|s| s.split(',').filter_map(|p| p.trim().parse().ok()).collect()).unwrap_or_default();
    // (the menu's choice of chapter first, then the test's, then where it was left)
    let picked = WANTED.swap(usize::MAX, Ordering::Relaxed);
    let (chapter, beat) = if picked != usize::MAX {
        (if picked == FREE { FREE } else { picked.min(7) }, 0)
    } else {
        (asked.first().copied().unwrap_or_else(saved_chapter).min(7), asked.get(1).copied().unwrap_or(0))
    };
    j.fade = 1.0;
    j.fade_to = 1.0;
    j.change = Some((chapter, beat));
    j.settle = 0.0;
}

/// The air at the bird, for the flight model.
fn air(time: Res<Time>, j: Res<Journey>, island: Option<Res<tahiti::Island>>, origin: Res<MapOrigin>, mut air: ResMut<Air>, mut life: ResMut<Life>, birds: Query<&Transform, With<Bird>>) {
    let Ok(t) = birds.single() else {
        return;
    };
    let here = origin.map(t.translation);
    let dem = island.as_ref().map(|i| &*i.dem);
    air.lift = airs::lift_at(dem, &j.env, here);
    air.wind = airs::push_at(&j.env, here, time.elapsed_secs());
    air.sink = 1.0 + 0.3 * j.env.rain;
    // The canoe: a short lift off its sails, and a bird hovering by it is carried along with it
    air.carry = Vec3::ZERO;
    if life.canoe.shown {
        let canoe = life.canoe.position();
        let off = (here - canoe).xz().length();
        if off < 22.0 && (4.0..30.0).contains(&(here.y - canoe.y)) {
            air.lift += 2.6 * (1.0 - off / 22.0);
        }
        if off < 80.0 {
            air.carry = origin_free(life.canoe.heading * life.canoe.speed);
        }
    }
    life.marked = airs::marked_lift(&j.env, here, 400.0);
}

fn origin_free(v: Vec2) -> Vec3 {
    Vec3::new(v.x, 0.0, v.y)
}

/// `JOURNEY_AUTO=1`: presses what the objective needs pressed.
fn auto_controls(time: Res<Time>, j: Res<Journey>, origin: Res<MapOrigin>, mut controls: ResMut<Controls>, birds: Query<(&Bird, &Transform)>, mut wait: Local<f32>) {
    if !j.auto || j.fade > 0.5 {
        return;
    }
    let Ok((bird, t)) = birds.single() else {
        return;
    };
    // (`JOURNEY_ASK=1`: the wind is asked all the while, to look at it)
    if env_or("JOURNEY_ASK", 0u8) != 0 {
        controls.goal = true;
    }
    *wait -= time.delta_secs();
    let here = origin.map(t.translation);
    let o = j.objective;
    let close = here.distance(o.at) < o.radius.max(20.0);
    match bird.perch {
        Perch::Resting { since, .. } => {
            if !o.stay && since > 1.5 && !(o.act && close) {
                controls.trigger = 1.0;
            }
        }
        Perch::Flying => {
            if o.act && close && *wait < 0.0 {
                controls.act = true;
                *wait = 1.5;
            }
        }
        _ => {}
    }
    if o.call && close && *wait < 0.0 {
        controls.call = true;
        *wait = 2.5;
    }
}

/// `JOURNEY_AUTO=1`: flies the bird to the objective (by hand of God: it turns and climbs
/// as needed, to check the chapters can be played through, not to play them well).
fn auto_steer(time: Res<Time>, j: Res<Journey>, origin: Res<MapOrigin>, mut birds: Query<(&mut Bird, &mut Transform)>, swell: Res<airs::Swell>, air: Res<Air>, island: Option<Res<tahiti::Island>>, mut told: Local<(u32, f32)>) {
    if !j.auto || j.fade > 0.5 {
        return;
    }
    let Ok((mut bird, mut t)) = birds.single_mut() else {
        return;
    };
    if !matches!(bird.perch, Perch::Flying) {
        return;
    }
    // `SURF_TEST=height`: the bird is held that many metres over the swell, flying with it,
    // and the flight model does the rest: what each crest gives is logged
    if let Ok(height) = std::env::var("SURF_TEST").map(|h| h.parse::<f32>().unwrap_or(2.0)) {
        let here = origin.map(t.translation);
        let level = Vec3::new(swell.to.x, 0.0, swell.to.y);
        t.look_to(level, Vec3::Y);
        let sea = swell.height(here.xz());
        t.translation.y += (sea + height - here.y) * (6.0 * time.delta_secs()).min(1.0);
        told.1 += time.delta_secs();
        if air.crests != told.0 || told.1 > 3.0 {
            told.0 = air.crests;
            told.1 = 0.0;
            info!("Surf: crests {} chain {} speed {:.1} m/s ({:.0} km/h) cruise {:.1} above {:.1} m.", air.crests, air.chain, bird.speed, bird.speed * 3.6, air.cruise, air.above);
        }
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let o = j.objective;
    if o.stay {
        return;
    }
    let mut target = origin.render(o.at);
    if o.circle {
        let a = time.elapsed_secs() * 0.5;
        target += Vec3::new(a.cos(), 0.0, a.sin()) * o.radius.max(25.0) * 0.6;
    }
    // (`JOURNEY_JUMP=1`: long legs are skipped, to get a still of what is at their end)
    if (target - t.translation).length() > 1500.0 && env_or("JOURNEY_JUMP", 0u8) != 0 {
        let back = (t.translation - target).with_y(0.0).normalize_or(Vec3::X);
        t.translation = target + back * 700.0 + Vec3::Y * 40.0;
    }
    // (over what stands in the way, as anyone would fly: straight at its goal it went through hills)
    if let Some(island) = &island {
        let here = origin.map(t.translation);
        let way = (target - t.translation).with_y(0.0);
        let (far, way) = (way.length(), way.normalize_or(Vec3::X));
        let clear = (1..=14)
            .map(|k| k as f32 * 30.0)
            .filter(|d| *d < far - 60.0)
            .map(|d| {
                let p = here + way * d;
                let g = island.dem.ground(p.x, p.z);
                if g > 1.0 { g + island.dem.canopy_height(p.x, p.z) + 32.0 - d * 0.12 } else { f32::MIN }
            })
            .fold(f32::MIN, f32::max);
        if clear > here.y {
            target.y = target.y.max(t.translation.y + (clear - here.y).min(60.0));
        }
    }
    let to = target - t.translation;
    let flat = to.with_y(0.0);
    let wanted = flat.normalize_or(*t.forward());
    let now = t.forward().with_y(0.0).normalize_or(wanted);
    let turned = now.lerp(wanted, (2.2 * dt).min(1.0)).normalize_or(wanted);
    // (level, nose to the target's height when near)
    let pitch = (to.y / flat.length().max(30.0)).clamp(-0.5, 0.5);
    t.look_to(Vec3::new(turned.x, pitch, turned.z).normalize(), Vec3::Y);
    let climb = (to.y).clamp(-25.0, 25.0) * (1.5 * dt).min(1.0) * j.speed.min(3.0);
    t.translation.y += climb;
    bird.speed = bird.speed.max(26.0);
    let extra = *t.forward() * bird.speed * (j.speed - 1.0).max(0.0) * dt;
    if flat.length() > 60.0 {
        t.translation += extra;
    }
}

/// Where the camera's cues point.
fn cues(
    time: Res<Time>,
    mut j: ResMut<Journey>,
    origin: Res<MapOrigin>,
    life: Res<Life>,
    mut cue: ResMut<CameraCue>,
    creatures: Query<&life::Creature>,
    birds: Query<&Transform, With<Bird>>,
) {
    let dt = time.delta_secs();
    // The look button: the goal, or the canoe when there is none
    let goal = if j.objective.stay && life.canoe.shown { life.canoe.position() + Vec3::Y * 4.0 } else { j.objective.at };
    // (chapter 4 has no objective, design section 10: the look turns to nothing there; the
    // autopilot alone still has one, to get through the chapter in tests)
    cue.goal = if j.chapter == 4 { None } else { Some(origin.render(goal)) };
    // `JOURNEY_CAM=<what>[,distance[,height[,bearing in degrees[,field of view]]]]`: a test
    // camera that stands off something and looks at it: `canoe`, `crew`, `bird`, `pile`,
    // `site`, `nest`, `at` (the objective), or the nearest creature of a kind (`flock`, `wild`,
    // `frigate`, `passing`, `fish`, `dolphin`, `whale`, `calf`, `ray`, `coconut`, `log`,
    // `forest`, `rising`, `booby`, `noddy`, `splash`, `prop`)
    if let Ok(text) = std::env::var("JOURNEY_CAM") {
        let mut parts = text.split(',');
        let what = parts.next().unwrap_or("canoe");
        let numbers: Vec<f32> = parts.filter_map(|v| v.trim().parse().ok()).collect();
        let here = birds.single().map_or(Vec3::ZERO, |t| origin.map(t.translation));
        let kind_of = |k: Kind| match k {
            Kind::Flock => "flock",
            Kind::Wild => "wild",
            Kind::Leaving => "leaving",
            Kind::Rising => "rising",
            Kind::Pile(0) => "tern",
            Kind::Pile(1) => "booby",
            Kind::Pile(_) => "noddy",
            Kind::Frigate => "frigate",
            Kind::Passing => "passing",
            Kind::FlyingFish => "fish",
            Kind::Dolphin(_) => "dolphin",
            Kind::Whale => "whale",
            Kind::Calf => "calf",
            Kind::Ray => "ray",
            Kind::Coconut => "coconut",
            Kind::Log => "log",
            Kind::Boil => "boil",
            Kind::ForestBird => "forest",
            Kind::Splash => "splash",
            Kind::Prop => "prop",
            Kind::Fire => "fire",
        };
        let canoe = life.canoe.position();
        let (target, far, up) = match what {
            "canoe" => (Some(canoe + Vec3::Y * 3.0), 16.0, 0.35),
            "crew" => (Some(canoe + Vec3::Y * 2.0), 6.0, 0.35),
            "bird" => (Some(here), 2.5, 0.25),
            "pile" => (Some(life.pile_at + Vec3::Y * 40.0), 190.0, 0.0),
            "site" => (j.places.as_ref().map(|p| p.village), 100.0, 0.8),
            "nest" => (j.places.as_ref().map(|p| p.nest), 2.2, 0.2),
            "at" => (Some(j.objective.at), 60.0, 0.3),
            kind => (
                creatures.iter().filter(|c| kind_of(c.kind) == kind).min_by(|a, b| a.at.distance(here).total_cmp(&b.at.distance(here))).map(|c| c.at),
                6.0,
                0.3,
            ),
        };
        let far = numbers.first().copied().unwrap_or(far);
        let height = numbers.get(1).copied().unwrap_or(far * up);
        // (`JOURNEY_ORBIT=degrees a second`: the camera goes round what it looks at)
        let bearing = (numbers.get(2).copied().unwrap_or(40.0) + env_or("JOURNEY_ORBIT", 0.0_f32) * time.elapsed_secs()).to_radians();
        cue.fov = numbers.get(3).copied().unwrap_or(0.0);
        cue.snap = true;
        if let Some(target) = target {
            let at = origin.render(target);
            cue.fixed = Some((at + Vec3::new(bearing.sin() * far, height, bearing.cos() * far), at));
        }
    }
    cue.reveal = None;
    cue.close = j.close;
    if let Some((point, left)) = j.reveal {
        let share = (left.min(1.5) / 1.5).min(1.0);
        cue.reveal = Some((origin.render(point), share));
        j.reveal = if left - dt > 0.0 { Some((point, left - dt)) } else { None };
    }
}

/// What a chapter's beat sees and can change.
struct Ctx<'a> {
    j: &'a mut Journey,
    life: &'a mut Life,
    p: &'a Places,
    dem: &'a tahiti::Dem,
    spots: &'a mut PerchSpots,
    air: &'a mut Air,
    cue: &'a mut CameraCue,
    here: Vec3,
    forward: Vec3,
    flying: bool,
    resting: bool,
    hold: Option<u32>,
    /// The bird's airspeed, metres per second.
    speed: f32,
    /// The look stick.
    look: Vec2,
    /// Left (-1) or right (1) pressed on the D-pad this frame.
    sky_step: i32,
    dt: f32,
    events: Vec<LifeEvent>,
    place: Option<Place>,
    /// What to add to a map position to have it where it is drawn.
    drawn: Vec3,
}

enum Place {
    Air(Vec3, Vec3),
    Perch(u32),
    /// Thrown about by the storm: where, how she is turned, and how far her wings are shut.
    Tumbled(Vec3, Quat, f32),
}

impl Ctx<'_> {
    fn next(&mut self) {
        self.j.beat += 1;
        self.j.t = 0.0;
        self.j.rest = 0.0;
        self.j.acc = [0.0; 4];
        self.j.first = true;
        if self.j.log {
            info!("Journey: chapter {} beat {} at {:.0} s.", self.j.chapter, self.j.beat, 0.0);
        }
    }
    /// True the first time a beat runs.
    fn first(&mut self) -> bool {
        std::mem::replace(&mut self.j.first, false)
    }
    fn near(&self, p: Vec3, r: f32) -> bool {
        self.here.distance(p) < r
    }
    fn over(&self, p: Vec2, r: f32) -> bool {
        self.here.xz().distance(p) < r
    }
    fn happened(&self, e: LifeEvent) -> bool {
        self.events.contains(&e)
    }
    fn sea(p: Vec2, y: f32) -> Vec3 {
        Vec3::new(p.x, y, p.y)
    }
    fn go(&mut self, at: Vec3, radius: f32) -> &mut Objective {
        self.j.objective = Objective { at, radius, ..default() };
        &mut self.j.objective
    }
    /// A first-use prompt: shown once in the journey.
    fn prompt(&mut self, bit: u32, text: &'static str) {
        if self.j.seen & (1 << bit) == 0 {
            self.j.seen |= 1 << bit;
            self.j.prompt = Some((text, 5.0));
        }
    }
    fn perch(&mut self, id: u32, at: Vec3, heading: Vec3) {
        let spot = PerchSpot { id, at, heading: heading.with_y(0.0).normalize_or(Vec3::NEG_Z) };
        match self.spots.0.iter_mut().find(|s| s.id == id) {
            Some(s) => *s = spot,
            None => self.spots.0.push(spot),
        }
    }
    /// She has sat on perch `id` for `seconds` of this beat.
    fn rested(&mut self, id: u32, seconds: f32) -> bool {
        if self.on(id) {
            self.j.rest += self.dt;
        }
        self.j.rest > seconds
    }
    /// A roost offered: her place in the `k`th dead tree, and the flock's about her.
    fn roost(&mut self, id: u32, k: usize) {
        let snag = &self.p.snags[k];
        let (at, facing) = snag.seats[0];
        self.life.seats = snag.seats[1..].to_vec();
        self.life.roost = true;
        self.perch(id, at + Vec3::Y * life::PERCH_REST, facing);
    }
    fn on(&self, id: u32) -> bool {
        self.resting && self.hold == Some(id)
    }
    fn on_canoe(&self) -> bool {
        self.resting && self.hold.is_some_and(|h| (life::PERCH_MAST..=life::PERCH_PROW).contains(&h))
    }
    /// The day is over: night, and the next chapter.
    fn finish(&mut self) {
        if self.j.change.is_none() {
            self.j.change = Some((self.j.chapter + 1, 0));
            self.j.fade_to = 1.0;
        }
    }
    fn reveal(&mut self, at: Vec3, seconds: f32) {
        self.j.close = 0.0;
        self.j.reveal = Some((at, seconds));
        // (the strings rise with every reveal)
        if seconds > 5.0 {
            self.j.swells += 1;
        }
    }
    /// The theme is heard: 1 its opening phrase, 2 complete, 3 in full.
    /// The same, the lens closing in on it to `degrees`: something far, and large.
    fn reveal_close(&mut self, at: Vec3, seconds: f32, degrees: f32) {
        self.reveal(at, seconds);
        self.j.close = degrees;
    }
    fn theme(&mut self, form: u32) {
        self.j.theme = self.j.theme.floor() + 1.0 + 0.1 * form as f32;
    }
    fn canoe_mast(&self) -> Vec3 {
        self.life.canoe.position() + Vec3::Y * 9.5
    }
    /// The flock is at least `n`: birds that were to have joined on the way and were not
    /// passed near enough come in now (the flock is how progress shows, and cannot be missed).
    fn ensure_flock(&mut self, n: usize) {
        if self.life.flock < n {
            let more = n - self.life.flock;
            self.life.flock_wanted = n;
            self.life.spawn.push(Spawn::new(Kind::Flock, self.here + Vec3::Y * 6.0 - self.forward.with_y(0.0) * 30.0).many(more, 8.0));
        }
    }
    fn flock(&mut self, n: usize) {
        self.life.flock_wanted = n;
        self.life.spawn.push(Spawn::new(Kind::Flock, self.here + Vec3::Y * 3.0).many(n, 5.0));
    }
}

/// The story: a frame of the chapter under way, and the change from one chapter to the next.
fn story(
    time: Res<Time>,
    mut j: ResMut<Journey>,
    mut life: ResMut<Life>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    mut spots: ResMut<PerchSpots>,
    mut air: ResMut<Air>,
    mut cue: ResMut<CameraCue>,
    mut birds: Query<(&mut Bird, &mut Transform)>,
    mut next: ResMut<NextState<Screen>>,
    mut flight: ResMut<Flight>,
    controls: Res<Controls>,
) {
    let (Some(island), Ok((mut bird, mut t))) = (island, birds.single_mut()) else {
        return;
    };
    let Some(places) = j.places.take() else {
        return;
    };
    let real = time.delta_secs().min(0.05);
    let dt = real * j.speed;
    let events = std::mem::take(&mut life.events);
    life.hurry = j.speed - 1.0;
    let mut c = Ctx {
        j: &mut j,
        life: &mut life,
        p: &places,
        dem: &island.dem,
        spots: &mut spots,
        air: &mut air,
        cue: &mut cue,
        here: origin.map(t.translation),
        forward: *t.forward(),
        flying: matches!(bird.perch, Perch::Flying),
        resting: matches!(bird.perch, Perch::Resting { since, .. } if since > 0.6),
        hold: bird.hold,
        speed: bird.speed,
        look: controls.look,
        sky_step: controls.right as i32 - controls.left as i32,
        dt,
        events,
        place: None,
        drawn: origin.render(Vec3::ZERO),
    };
    // Between chapters: black, the new one set up, a moment for the world to stream in, then light
    c.j.fade += (c.j.fade_to - c.j.fade).clamp(-real / 1.6, real / 1.2);
    if let Some((chapter, beat)) = c.j.change {
        if c.j.fade >= 0.999 {
            if chapter > 7 && chapter != FREE {
                // The credits are over: back to the menu, the journey told (the title's free
                // flight is now the journey's own)
                save(0);
                mark_finished();
                c.j.places = None;
                c.j.change = None;
                flight.active = None;
                next.set(Screen::Menu);
                j.places = Some(places);
                return;
            }
            c.j.change = None;
            c.j.chapter = chapter;
            c.j.beat = 0;
            c.j.t = 0.0;
            c.j.rest = 0.0;
            c.j.acc = [0.0; 4];
            c.j.first = true;
            c.j.settle = 2.5;
            c.j.reveal = None;
            c.j.credits = -1.0;
            c.cue.fixed = None;
            c.cue.snap = false;
            c.cue.fov = 0.0;
            c.j.black = 0.0;
            c.j.strike = None;
            if (1..=6).contains(&chapter) {
                save(chapter);
            }
            enter(&mut c, chapter);
            c.j.beat = beat;
            c.j.snap_clock = beat > 0;
            // (a test start late in the last chapter: the flock that came at its first beat)
            if chapter == 6 && beat >= 1 {
                c.flock(c.j.flock_goal);
            }
            // (a test start at the falls or over them, not on the ledge by the sea)
            if chapter == 5 && beat >= 3 {
                let at = c.p.falls.with_y(if beat == 3 { c.p.falls.y + 160.0 } else { 1010.0 });
                c.j.env.thermals.push(Thermal { at: at.xz(), radius: 260.0, strength: 4.5, bottom: c.p.falls.y - 40.0, top: 2100.0 });
                let at = if beat >= 5 { c.p.summit + (at - c.p.summit).with_y(0.0).normalize_or(Vec3::X) * 1500.0 + Vec3::Y * 190.0 } else { at };
                c.place = Some(Place::Air(at, (c.p.summit - at).with_y(0.0)));
            }
            // (a test start late in the last chapter: by the canoe, not on the summit)
            if chapter == 6 && beat >= 2 {
                c.place = Some(Place::Air(Ctx::sea(c.p.te_pari, 90.0) + Vec3::new(500.0, 0.0, 200.0), Vec3::NEG_X));
            }
            // (and from the pass on: the canoe already led to its mouth)
            if chapter == 6 && beat >= 4 {
                let off = c.p.lead[c.p.lead.len() - 1];
                c.life.canoe.place(off, (c.p.havae[0] - off).normalize_or(Vec2::NEG_X));
                c.life.canoe.sails = Sails::Full;
                c.place = Some(Place::Air(Ctx::sea(off, 30.0), Vec3::NEG_X));
            }
            // `JOURNEY_VIEW=ridge` (with `JOURNEY=3,5`) or `above` (with `JOURNEY=5,5`): the two
            // pictures the look is judged by, set up whole: the hour, the sky, the bird in
            // the air where the picture is taken from, looking at what it shows
            match std::env::var("JOURNEY_VIEW").as_deref() {
                Ok("ridge") => {
                    // (mid-morning, as the photograph it is judged by: the sun 38 degrees up and
                    // level with the eye's left, raking the ridges into lit faces and black
                    // shade; towards noon it stood nearly overhead and flattened them.
                    // `JOURNEY_HOUR`)
                    c.j.clock_to = env_or("JOURNEY_HOUR", 9.8);
                    c.j.sky = Sky { cover: 0.72, cloud_base: 1450.0, tower: true, visibility: 240_000.0, ..Sky::fair() };
                    let at = c.p.ridge + Vec3::Y * 90.0;
                    // (the canoe small in the lagoon below, on the way to Tahiti: where the
                    // line from the ridge to Tahiti leaves the land, a little way out)
                    let way = (c.p.tahiti_top.xz() - at.xz()).normalize();
                    let shore = (0..400).map(|k| at.xz() + way * (k as f32 * 50.0)).find(|q| c.dem.model(q.x, q.y) < 0.0).unwrap_or(c.p.bay);
                    c.life.canoe.place(shore + way * 260.0, Vec2::new(way.y, -way.x));
                    c.life.canoe.mode = CanoeMode::Hold;
                    // (and the flock below the eye)
                    c.life.flock_wanted = 8;
                    c.life.spawn.push(Spawn::new(Kind::Flock, at + Vec3::new(way.x, 0.0, way.y) * 60.0 - Vec3::Y * 30.0).many(8, 25.0));
                    c.place = Some(Place::Air(at, (c.p.tahiti_top - at).with_y(-250.0)));
                }
                Ok("above") => {
                    // (mid-afternoon, the sun low in the north-west, to the right and a little
                    // behind: the picture is lit from one side, its folds in long shadow; the
                    // summit dark ahead)
                    c.j.clock_to = 16.2;
                    c.j.sky = Sky { floor: Some(FLOOR_TOP), cover: 1.1, visibility: 150_000.0, ..Sky::fair() };
                    let at = c.p.summit + Vec3::new(450.0, 130.0, -1110.0);
                    c.place = Some(Place::Air(at, (c.p.summit - at).with_y(-160.0)));
                }
                _ => {}
            }
            c.j.clock = c.j.clock_to;
            c.j.sky_now = c.j.sky;
            if c.j.log {
                info!("Journey: chapter {chapter} begins.");
            }
        }
    } else if c.j.settle > 0.0 {
        c.j.settle -= real;
        if c.j.settle <= 0.0 {
            c.j.fade_to = 0.0;
            if c.j.chapter < NAMES.len() && !NAMES[c.j.chapter].is_empty() {
                c.j.card = Some((NAMES[c.j.chapter].to_string(), 5.0));
            }
        }
    } else {
        c.j.t += dt;
        // Something every few seconds (design section 4): low and fast over the open sea,
        // flying fish burst from the wave face ahead; flying through them takes one
        if matches!(c.j.chapter, 1 | 2 | 4) && c.flying && c.air.at_sea && c.air.above < 12.0 && c.speed > 22.0 && c.j.sky.rain < 0.5 {
            c.j.fish_due -= dt;
            if c.j.fish_due < 0.0 {
                c.j.fish_due = 9.0 + 8.0 * (c.j.t * 1.7).sin().abs();
                let way = c.forward.with_y(0.0).normalize_or(Vec3::X);
                let side = way.cross(Vec3::Y) * 14.0 * (c.j.t * 3.1).sin();
                let at = c.here.with_y(0.0) + way * (c.speed * 4.5).max(110.0) + side;
                c.life.spawn.push(Spawn::new(Kind::FlyingFish, at).many(12, 8.0).going(way * 9.0));
            }
        }
        // (`JOURNEY_VIEW`: the picture's moment is held, its beat never run on: no reveal takes
        // the camera, no hour or sky is changed under it)
        let held = std::env::var("JOURNEY_VIEW").is_ok_and(|v| !v.is_empty());
        match c.j.chapter {
            _ if held => {}
            0 => prologue(&mut c),
            1 => empty_sea(&mut c),
            2 => bird_pile(&mut c),
            3 => green_island(&mut c),
            4 => crossing(&mut c),
            5 => mountain(&mut c),
            6 => the_pass(&mut c),
            FREE => free_flight(&mut c),
            _ => epilogue(&mut c),
        }
    }
    // The clock goes to the beat's hour, slowly enough to watch the light change
    let step = (c.j.clock_to - c.j.clock).clamp(-dt / 30.0, dt / 30.0);
    c.j.clock += step;
    // (a test started at a later beat has that beat's light at once)
    if c.j.snap_clock && c.j.t > 0.0 {
        c.j.clock = c.j.clock_to;
        c.j.snap_clock = false;
    }
    if let Ok(mut line) = DEBUG.lock() {
        *line = format!(
            "chapter {} beat {} t {:.0}  clock {:.1}  stamina {:.0}  lift {:+.1}  flock {}/{}  canoe {:.0} m",
            c.j.chapter,
            c.j.beat,
            c.j.t,
            c.j.clock,
            c.air.stamina,
            c.air.lift,
            c.life.flock,
            c.life.flock_wanted,
            c.life.canoe.position().distance(c.here)
        );
    }
    // (`JOURNEY_HEIGHTS=1`: every second, what is under her: the ground, the canopy, her height over both)
    if env_or("JOURNEY_HEIGHTS", 0u8) != 0 && c.j.t.floor() != (c.j.t - dt).floor() {
        let (g, h) = (c.dem.ground(c.here.x, c.here.z), c.dem.canopy_height(c.here.x, c.here.z));
        info!("Heights: t {:.0} at {:.0} {:.0} {:.0}: ground {g:.0}, canopy {h:.1}, over it {:.1}, slope {:.2}, speed {:.0}.", c.j.t, c.here.x, c.here.y, c.here.z, c.here.y - g - h, c.dem.slope(c.here.x, c.here.z), c.speed);
    }
    if c.j.log && c.j.t > dt && (c.j.t / 10.0).floor() != ((c.j.t - dt) / 10.0).floor() {
        info!("Journey: {} canoe at {:.0} of {:.0} m, top {:.1}, going {:.1} {:?}, beat count {:.0}, sets {:.2}, bird {:.0} {:.0} {:.0}.", debug_line(), c.life.canoe.along, c.life.canoe.course_length(), c.life.canoe.top_speed, c.life.canoe.speed, c.life.canoe.mode, c.j.acc[1], c.j.sets, c.here.x, c.here.y, c.here.z);
    }
    // The bird put where the chapter starts
    match c.place.take() {
        Some(Place::Air(at, heading)) => {
            t.translation = origin.render(at);
            t.look_to(heading.normalize_or(Vec3::NEG_Z), Vec3::Y);
            *bird = Bird::new(22.0, 0.0);
        }
        Some(Place::Tumbled(at, turned, shut)) => {
            *bird = Bird::new(14.0, 0.0);
            bird.fold = shut;
            t.translation = origin.render(at);
            t.rotation = turned;
        }
        Some(Place::Perch(id)) => {
            *bird = Bird::new(0.0, 0.0);
            bird.hold = Some(id);
            bird.fold = 1.0;
            bird.legs = 2.0;
            let spot = c.spots.0.iter().find(|s| s.id == id).copied();
            let heading = spot.map_or(Vec3::NEG_Z, |s| s.heading);
            if let Some(s) = spot {
                t.translation = origin.render(s.at);
            }
            bird.perch = Perch::Resting { heading, since: 5.0, turn: 0.0 };
        }
        None => {}
    }
    j.places = Some(places);
}

/// Sets a chapter up: what is cleared, where the canoe and the bird are, the hour and the sky.
fn enter(c: &mut Ctx, chapter: usize) {
    c.life.clear = true;
    c.life.spawn.clear();
    c.life.flock_wanted = 0;
    c.life.roost = false;
    c.life.seats.clear();
    c.j.dive = 0.0;
    c.j.silence = chapter == 5;
    c.spots.0.retain(|s| s.id < 10);
    c.j.sky = Sky::fair();
    c.j.env = airs::trade(9.0);
    c.air.stamina = 100.0;
    let p = c.p;
    let east = Vec2::new(1.0, 0.0);
    match chapter {
        0 => {
            // Night, the storm's last hour, far out at sea
            c.j.clock_to = 4.6;
            c.j.sky = Sky { visibility: 700.0, fog: Vec3::new(0.16, 0.19, 0.24), cover: 0.3, dark: 1.0, rain: 1.0, sun: 0.0, ..Sky::fair() };
            c.j.env = AirEnv { rain: 1.0, gusts: 5.0, ..airs::toward(Vec2::X, 14.0) };
            c.life.canoe.place(p.sea_start + east * 1800.0, east);
            c.life.canoe.shown = false;
            c.place = Some(Place::Air(Ctx::sea(p.sea_start, 30.0), Vec3::X));
        }
        1 => {
            c.j.clock_to = 7.5;
            c.j.sky = Sky { visibility: 9000.0, fog: Vec3::new(0.5, 0.54, 0.58), cover: 0.35, sun: 0.035, ..Sky::fair() };
            c.j.env = airs::toward(Vec2::X, 9.0);
            if !c.life.canoe.shown || c.life.canoe.at.distance(p.sea_start) > 20_000.0 {
                c.life.canoe.place(p.sea_start + east * 2400.0, east);
            }
            c.life.canoe.sails = Sails::Full;
            let from = c.life.canoe.at;
            c.life.canoe.sail(&[from + east * 30_000.0]);
            c.place = Some(Place::Perch(life::PERCH_MAST));
            c.j.signs = [false; 3];
        }
        2 => {
            c.j.clock_to = 8.3;
            c.j.sky = Sky { cover: 0.62, cloud_base: 900.0, tower: true, ..Sky::fair() };
            c.j.env = airs::toward(p.maiao_beach.xz() - p.pile, 9.5);
            // (two minutes' flying: from seven kilometres off it was five, over nothing but sea)
            c.life.canoe.place(p.pile + Vec2::new(-3300.0, 420.0), east);
            c.life.canoe.mode = CanoeMode::Hold;
            c.life.pile_at = Ctx::sea(p.pile, 0.0);
            // The pile: terns, boobies and noddies over a boil of fish
            c.life.spawn.push(Spawn::new(Kind::Boil, c.life.pile_at).many(1, 42.0));
            // (drawn twice life size: a bird a metre across is a speck at the distance
            // the pile has to be read from)
            c.life.spawn.push(Spawn { scale: 2.0, ..Spawn::new(Kind::Pile(0), c.life.pile_at + Vec3::Y * 30.0).many(120, 60.0) });
            c.life.spawn.push(Spawn { scale: 1.6, ..Spawn::new(Kind::Pile(1), c.life.pile_at + Vec3::Y * 30.0).many(60, 60.0) });
            c.life.spawn.push(Spawn { scale: 2.0, ..Spawn::new(Kind::Pile(2), c.life.pile_at + Vec3::Y * 20.0).many(80, 60.0) });
            c.life.spawn.push(Spawn::new(Kind::Frigate, c.life.pile_at + Vec3::Y * 190.0));
            c.life.spawn.push(p.snags[0].prop());
            c.place = Some(Place::Perch(life::PERCH_MAST));
        }
        3 => {
            c.j.clock_to = 6.5;
            // (the clear morning of the target picture: Tahiti green across the channel, not a
            // blue ghost; 110 km of haze hid nearly half of it at 35 km)
            c.j.sky = Sky { cover: 0.95, tower: true, visibility: 240_000.0, ..Sky::fair() };
            c.j.env = airs::toward(green_wind(p.bay, p.ridge), 9.0);
            c.life.canoe.place(p.moorea_off, (p.pass_out - p.moorea_off).normalize());
            c.life.canoe.mode = CanoeMode::Hold;
            c.life.spawn.push(p.snags[1].prop());
            c.life.spawn.push(p.snags[2].prop());
            c.place = Some(Place::Perch(life::PERCH_MAST));
            c.j.flock_goal = 3;
        }
        4 => {
            c.j.clock_to = 8.0;
            c.j.sky = Sky { tower: true, ..Sky::fair() };
            // (the calm before the squall: what air there is blows across to Tahiti, so that
            // a spent bird is carried east, design section 10)
            c.j.env = airs::toward(p.tahiti_west - p.moorea_east, 3.0);
            let to = (p.tahiti_west - p.moorea_east).normalize();
            c.life.canoe.place(p.moorea_east, to);
            c.life.canoe.sail(&[p.tahiti_west]);
            c.place = Some(Place::Perch(life::PERCH_MAST));
            c.j.flock_goal = 12;
        }
        5 => {
            c.j.clock_to = 6.9;
            c.j.sky = Sky { visibility: 7000.0, fog: VALLEY_MIST, cover: 0.2, cloud_base: 950.0, sun: 0.85, ..Sky::fair() };
            // (the valley wind: up the valley from the sea to the summit, design section 11)
            c.j.env = airs::toward(p.summit.xz() - p.ledge.xz(), 6.0);
            c.life.canoe.shown = false;
            let seaward = seaward_of(c.dem, p.ledge.xz());
            c.perch(PERCH_LEDGE, p.ledge + Vec3::Y * life::PERCH_REST, Vec3::new(seaward.x, 0.0, seaward.y));
            c.place = Some(Place::Perch(PERCH_LEDGE));
        }
        6 => {
            c.j.clock_to = 15.6;
            // (the sea of cloud with a canyon down it from the summit towards the isthmus, where it ends)
            let cut = Cut::down_to(c.dem, p.iti_ridge[0].xz());
            c.j.sky = Sky { floor: Some(FLOOR_TOP), cut: Some(cut), cover: 1.1, visibility: 150_000.0, ..Sky::fair() };
            c.life.canoe.place(p.te_pari, Vec2::new(-1.0, 0.0));
            c.life.canoe.mode = CanoeMode::Hold;
            c.life.canoe.sails = Sails::Storm;
            let out = (Ctx::sea(p.te_pari, 0.0) - p.summit).with_y(0.0).normalize_or(Vec3::X);
            c.perch(PERCH_SUMMIT, p.summit + Vec3::Y * life::PERCH_REST, out);
            c.place = Some(Place::Perch(PERCH_SUMMIT));
            c.j.flock_goal = 12;
        }
        FREE => {
            // After the credits: the whole map, under any of its skies, the flock still there
            // (the hour chosen in the menu: its sunset or its midday sky)
            if std::env::var("FREE_SKY").is_err() {
                c.j.free_sky = if free_midday() { FREE_MIDDAY_SKY } else { FREE_SUNSET_SKY };
            }
            let (sky, env, clock) = free_sky(c.j.free_sky);
            c.j.sky = sky;
            c.j.env = env;
            c.j.clock_to = clock;
            let ashore = p.landing - (p.landing - p.nest_tree).with_y(0.0).normalize_or(Vec3::X) * 6.0;
            c.life.canoe.place(ashore.xz(), Vec2::X);
            c.life.canoe.beached = Some(ashore.y.max(0.6) + 0.5);
            c.life.canoe.sails = Sails::Down;
            c.life.canoe.mode = CanoeMode::Hold;
            let at = free_start().unwrap_or(p.landing + Vec3::new(0.0, 120.0, 900.0));
            c.place = Some(Place::Air(at, p.landing - at));
            c.j.flock_goal = 12;
        }
        _ => {
            c.j.clock_to = 7.0;
            c.life.canoe.shown = false;
            let out = (p.landing - p.nest_tree).with_y(0.0).normalize_or(Vec3::X);
            c.perch(PERCH_NEST, p.nest + Vec3::Y * 0.09, out);
            c.place = Some(Place::Perch(PERCH_NEST));
        }
    }
}

/// The prologue: lightning over black water, then a grey dawn, no land, no strength left, and
/// a sail.
fn prologue(c: &mut Ctx) {
    let p = c.p;
    match c.j.beat {
        0 => {
            // Black, the wind and the rain and nothing else. Then lightning shows her, tumbling over
            // black water: three times, each flash closer (design section 7). She is the storm's for
            // now, and the camera stands where each flash will find her
            c.air.stamina = c.air.stamina.min(35.0);
            c.go(Ctx::sea(p.sea_start + Vec2::X * 2400.0, 12.0), 100.0);
            let t = c.j.t;
            let blown = |t: f32| {
                let sway = Vec3::new(14.0 * t + 2.5 * (1.3 * t).sin(), 11.0 + 3.0 * (0.9 * t + 0.6).sin() + 1.2 * (2.3 * t).sin(), 7.0 * (0.45 * t).sin());
                Vec3::new(p.sea_start.x, 0.0, p.sea_start.y) + sway
            };
            let turned = |t: f32| {
                Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2 + 0.8 * (0.7 * t).sin())
                    * Quat::from_rotation_x(0.55 * (1.7 * t + 0.4).sin())
                    * Quat::from_rotation_z(1.9 * t + 0.7 * (2.9 * t).sin())
            };
            c.place = Some(Place::Tumbled(blown(t), turned(t), 0.22 + 0.2 * (3.7 * t).sin()));
            // (when; how far off the eye stands, and how high over her, to have her against the black of
            // the water; which way; its lens)
            const FLASHES: [(f32, f32, f32, f32, f32); 3] = [(4.0, 12.0, 2.2, 2.6, 42.0), (9.0, 4.6, 3.0, 0.6, 44.0), (13.6, 1.15, 1.2, 3.9, 50.0)];
            // (where the bolt stands beside the way the eye looks, and where the light on her comes
            // from: over the eye's shoulder, so that she is white and the water under her black)
            const LIGHT: [(f32, f32, f32); 3] = [(-0.30, 2.5, 0.75), (0.35, -2.4, 0.9), (-0.5, 2.3, 0.7)];
            // (each is three strokes in three quarters of a second)
            const STROKES: [(f32, f32); 3] = [(0.0, 1.0), (0.24, 0.8), (0.46, 0.95)];
            let hold = env_or("JOURNEY_FLASH_HOLD", 0usize);
            let near = FLASHES.iter().position(|f| t < f.0 + 1.6).unwrap_or(2);
            let (at, off, high, way, lens) = FLASHES[near];
            let found = blown(at + 0.3);
            let eye = Vec3::new(found.x + way.cos() * off, found.y + high, found.z + way.sin() * off);
            c.cue.fixed = Some((eye + c.drawn, found.lerp(blown(t), 0.8) + c.drawn));
            c.cue.snap = true;
            c.cue.fov = lens;
            let looking = (found - eye).with_y(0.0).normalize_or(Vec3::X);
            let (bolt, side, steep) = LIGHT[near];
            c.j.strike = Some((
                eye.with_y(0.0) + Quat::from_rotation_y(bolt) * looking * 470.0,
                (Quat::from_rotation_y(side) * looking + Vec3::Y * steep).normalize(),
            ));
            for (n, (after, strength)) in FLASHES.iter().flat_map(|f| STROKES.map(|s| (f.0 + s.0, s.1))).enumerate() {
                if t >= after && c.j.acc[0] < n as f32 + 0.5 {
                    c.j.acc[0] = n as f32 + 1.0;
                    c.j.lightning = strength;
                    if n % 3 == 0 {
                        c.j.strikes += 1;
                    }
                }
            }
            let since = t - at;
            c.j.black = if since < 0.0 { 1.0 } else { super::smoothstep(0.75, 1.3, since) };
            // (`JOURNEY_FLASH_HOLD=1..3`: a flash's moment held, to look at)
            if hold > 0 {
                c.j.t = FLASHES[hold.min(3) - 1].0 + 0.12;
                c.j.lightning = 0.9;
                c.j.black = 0.0;
            }
            if t > 17.5 {
                c.cue.fixed = None;
                c.cue.snap = false;
                c.cue.fov = 0.0;
                c.j.strike = None;
                c.place = Some(Place::Air(blown(t).with_y(16.0), Vec3::X));
                c.next();
            }
        }
        1 => {
            // Dawn: grey, the rain gone, and far ahead the only upright thing in the world
            if c.first() {
                c.j.clock = 6.2;
                c.j.clock_to = 7.0;
                c.j.sky = Sky { visibility: 8000.0, fog: Vec3::new(0.45, 0.48, 0.52), cover: 0.3, sun: 0.0, ..Sky::fair() };
                // (the storm gone while all was black)
                c.j.sky_now = c.j.sky;
                c.j.env = airs::toward(Vec2::X, 9.0);
                c.life.canoe.shown = true;
                let from = c.life.canoe.at;
                c.life.canoe.sail(&[from + Vec2::X * 30_000.0]);
                c.life.canoe.mode = CanoeMode::Hold;
                c.air.stamina = 14.0;
            }
            // (the grey comes up out of the black)
            c.j.black = 1.0 - super::smoothstep(0.4, 5.0, c.j.t);
            let mast = c.canoe_mast();
            c.go(mast, 70.0).act = true;
            if c.j.t > 6.0 {
                c.prompt(0, "RIGHT TRIGGER   FLAP");
            }
            if c.near(mast, 160.0) {
                c.prompt(1, "SQUARE   PERCH");
            }
            if c.on_canoe() {
                c.j.title = 7.0;
                c.next();
            }
        }
        _ => {
            c.j.objective.stay = true;
            if c.j.t > 8.0 {
                c.finish();
            }
        }
    }
}

/// The chapter number that stands for free flight after the credits.
pub const FREE: usize = 9;

/// The credits, a line (or two, split by `|`) at a time over the epilogue's last view.
/// (Placeholder wording, to be settled by the author.)
const CREDITS: [&str; 6] = [
    "THE TERN AND THE CANOE",
    "A JOURNEY ACROSS THE SOCIETY ISLANDS",
    "DESIGN, CODE, SOUND|MADE BY HAND",
    "BUILT WITH BEVY",
    "TYPE|MONA SANS",
    "FOR THE NAVIGATORS|WHO FOLLOWED THE BIRDS TO LAND",
];
const CREDIT_SECS: f32 = 5.0;

/// Where free flight starts, if the menu chose a place (map coordinates), taken once.
static FREE_START: Mutex<Option<Vec3>> = Mutex::new(None);

/// Free flight, as the journey flies (the swell, the wind, the flock): from `at`.
pub fn free_flight_from(at: Option<Vec3>) {
    if let Ok(mut start) = FREE_START.lock() {
        *start = at;
    }
    start_at(FREE);
}

fn free_start() -> Option<Vec3> {
    FREE_START.lock().ok().and_then(|mut s| s.take())
}

/// The skies of free flight (the six of the chapters, a sunset and a midday): the sky, its air,
/// its hour.
fn free_sky(which: usize) -> (Sky, AirEnv, f32) {
    match which {
        0 => (Sky { visibility: 9000.0, fog: Vec3::new(0.5, 0.54, 0.58), cover: 0.35, ..Sky::fair() }, airs::trade(9.0), 7.5),
        // (fewer clouds, their base higher: at 900 m they lay on the forest of every hill)
        1 => (Sky { cover: 0.42, cloud_base: 1200.0, tower: true, ..Sky::fair() }, airs::trade(9.5), 10.0),
        2 => (Sky { cover: 0.5, cloud_base: 1600.0, tower: true, ..Sky::fair() }, airs::trade(9.0), 11.5),
        3 => (
            Sky { visibility: 330.0, fog: Vec3::new(0.2, 0.24, 0.24), cover: 0.2, dark: 0.55, rain: 1.0, ..Sky::fair() },
            AirEnv { rain: 1.0, gusts: 6.0, ..airs::trade(13.0) },
            16.0,
        ),
        4 => (Sky { floor: Some(FLOOR_TOP), cover: 1.1, ..Sky::fair() }, airs::trade(8.0), 13.0),
        5 => (Sky { cover: 0.9, ..Sky::fair() }, airs::trade(9.0), 16.6),
        // Sunset, the first sky free flight opens on (the user: "I still want sunset"), a few
        // clouds catching the light
        6 => (Sky { cover: 0.3, cloud_base: 1500.0, ..Sky::fair() }, airs::trade(8.0), 17.6),
        // Midday, the menu's other hour: a fair sky, few clouds, high
        _ => (Sky { cover: 0.38, cloud_base: 1500.0, ..Sky::fair() }, airs::trade(9.0), FREE_MIDDAY_CLOCK),
    }
}

/// How many skies free flight goes through ([`free_sky`]), and which are its sunset and midday.
const FREE_SKIES: usize = 8;
const FREE_SUNSET_SKY: usize = 6;
const FREE_MIDDAY_SKY: usize = 7;

/// The sights of free flight (design section 13: "about thirty real sights, such as a whale, a
/// waterfall, a reef pass and each summit"): a name for the notes, latitude, longitude, and
/// how near counts, metres. Found by flying there; a chime, and it is kept.
pub const SIGHTS: [(&str, f64, f64, f32); 30] = [
    ("Orohena", -17.6097, -149.4953, 900.0),
    ("Aorai", -17.607, -149.497, 700.0),
    ("Te Tara o Maiao, the Diadem", -17.588, -149.508, 700.0),
    ("Mount Marau", -17.609, -149.553, 700.0),
    ("Fautaua falls", -17.577, -149.527, 600.0),
    ("Point Venus", -17.495, -149.494, 600.0),
    ("Papenoo valley", -17.560, -149.430, 900.0),
    ("Faarumai falls", -17.541, -149.398, 600.0),
    ("Arahoho blowhole", -17.522, -149.375, 500.0),
    ("Lake Vaihiria", -17.682, -149.415, 700.0),
    ("The isthmus of Taravao", -17.735, -149.300, 900.0),
    ("Mount Roonui", -17.807, -149.203, 900.0),
    ("Te Pari", -17.855, -149.170, 900.0),
    ("Passe Havae, Teahupoo", -17.867, -149.262, 600.0),
    ("Tautira", -17.747, -149.160, 700.0),
    ("Vaipoiri", -17.840, -149.300, 600.0),
    ("The pass of Papeete", -17.535, -149.585, 600.0),
    ("The pass of Taapuna", -17.602, -149.621, 600.0),
    ("Punaruu valley", -17.640, -149.560, 800.0),
    ("Tohivea", -17.553, -149.824, 700.0),
    ("Mount Rotui", -17.508, -149.838, 600.0),
    ("Mouaputa, the pierced mountain", -17.535, -149.800, 600.0),
    ("Mouaroa", -17.546, -149.855, 600.0),
    ("Opunohu Bay", -17.505, -149.853, 700.0),
    ("Paopao Bay", -17.497, -149.820, 700.0),
    ("The pass of Tareu", -17.483, -149.853, 600.0),
    ("Maiao", -17.657, -150.630, 1500.0),
    ("Tetiaroa", -17.005, -149.560, 1500.0),
    ("Tahuna Iti, the island of birds", -17.035, -149.545, 700.0),
    ("The humpbacks of the channel", -17.500, -149.740, 1500.0),
];

fn sights_path() -> std::path::PathBuf {
    save_path().with_file_name("journey.sights")
}

fn sights_saved() -> u64 {
    std::fs::read_to_string(sights_path()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

/// How many of the sights have been found, and how many there are.
pub fn sights_found() -> (usize, usize) {
    (sights_saved().count_ones() as usize, SIGHTS.len())
}

/// Free flight after the credits (design section 13): no story, the whole map, the flock.
/// Left and right on the D-pad change the sky; sights are found by flying to them.
fn free_flight(c: &mut Ctx) {
    if c.first() {
        c.flock(12);
        // (the mother and calf are in the channel all season)
        let whales = c.dem.world_at(-17.500, -149.740);
        c.life.spawn.push(Spawn::new(Kind::Whale, Ctx::sea(whales, -1.5)));
        c.life.spawn.push(Spawn { scale: 0.36, ..Spawn::new(Kind::Calf, Ctx::sea(whales, -0.5)) });
    }
    c.j.objective = Objective { at: c.here + c.forward.with_y(0.0) * 2000.0, radius: 10.0, ..default() };
    if c.sky_step != 0 {
        c.j.free_sky = (c.j.free_sky as i32 + c.sky_step).rem_euclid(FREE_SKIES as i32) as usize;
        let (sky, env, clock) = free_sky(c.j.free_sky);
        c.j.sky = sky;
        c.j.env = env;
        c.j.clock_to = clock;
    }
    // A sight a second is looked for (thirty of them: each is tried every half minute at most)
    let k = (c.j.t as usize) % SIGHTS.len();
    if c.j.sights & (1 << k) == 0 {
        let (_, lat, lon, near) = SIGHTS[k];
        if c.over(c.dem.world_at(lat, lon), near) {
            c.j.sights |= 1 << k;
            let _ = std::fs::write(sights_path(), c.j.sights.to_string());
            c.life.hear(crate::sounds::ShotKind::Chime, 1.0, c.here);
            if c.j.log {
                info!("Journey: sight found: {} ({} of {}).", SIGHTS[k].0, c.j.sights.count_ones(), SIGHTS.len());
            }
        }
    }
}

/// Chapter 1, the empty sea (design section 7): ten minutes with one job, to make surfing
/// the swell feel good. It ends at the cloud tower; nothing gates it.
fn empty_sea(c: &mut Ctx) {
    let east = Vec3::X;
    let ahead = c.life.canoe.position() + east * 900.0;
    match c.j.beat {
        0 => {
            // Leave the mast: glide, bank, flap
            c.go(ahead + Vec3::Y * 30.0, 150.0);
            if c.flying && c.here.distance(c.life.canoe.position()) > 260.0 {
                c.next();
            }
        }
        1 => {
            // The first swell: down its face and over the crest, speed for nothing. Three
            // crests in a row and the music opens (the score follows the chain itself)
            c.go(c.here.with_y(3.0) + east * 400.0, 150.0);
            if c.j.t > 4.0 {
                c.prompt(2, "LEFT TRIGGER   DIVE TO THE SWELL");
            }
            c.j.acc[0] = c.j.acc[0].max(c.air.chain as f32);
            if c.j.acc[0] >= 3.0 || c.j.t > 170.0 {
                c.next();
            }
        }
        2 => {
            // Flying fish burst from the wave face ahead: through them, and the first fish
            if c.first() {
                let at = c.here.with_y(0.0) + c.forward.with_y(0.0).normalize_or(east) * 190.0;
                c.life.spawn.push(Spawn::new(Kind::FlyingFish, at).many(14, 9.0).going(east * 9.0));
                c.j.fish_due = 14.0;
            }
            let school = c.life.schools.first().copied().unwrap_or(c.here + east * 100.0);
            c.go(school.with_y(2.5), 22.0);
            if c.happened(LifeEvent::Caught) {
                c.j.signs[0] = true;
                c.life.carrying = false;
                c.next();
            }
            // (they do not get away for good: another school if this one is lost)
            if c.life.schools.is_empty() && c.j.t > 3.0 {
                c.j.fish_due = c.j.fish_due.min(2.0);
            }
        }
        3 => {
            // Ask the wind: the spray thickens and streaks away down the swell. A line of foam
            // leads the same way, to the end of which the haze lifts (design section 7)
            if c.first() {
                c.j.sky = Sky { visibility: 30_000.0, fog: Vec3::new(0.55, 0.62, 0.7), cover: 0.7, sun: 0.6, ..Sky::fair() };
                c.j.clock_to = 10.5;
                let from = c.here.xz() + c.forward.xz().normalize_or(east.xz()) * 60.0;
                c.j.sky.foam = Some((from, c.life.canoe.position().xz() + east.xz() * 5200.0));
            }
            c.go(c.life.canoe.position() + east * 4000.0 + Vec3::Y * 4.0, 300.0);
            if c.j.t > 3.0 {
                c.prompt(4, "TRIANGLE (HOLD)   ASK THE WIND");
            }
            if c.j.asked > 0.8 {
                c.j.acc[0] += c.dt;
            }
            if c.j.acc[0] > 3.0 || c.j.t > 90.0 {
                c.next();
            }
        }
        4 => {
            // The cloud tower: the haze lifts, and a tower of cloud stands ahead, too still to
            // be weather. The camera rises to hold it; the theme, for the first time
            if c.first() {
                c.j.clock_to = 13.0;
                let foam = c.j.sky.foam;
                c.j.sky = Sky { tower: true, cover: 0.85, foam, ..Sky::fair() };
            }
            c.go(ahead + Vec3::Y * 40.0, 200.0);
            if c.j.t > 16.0 && c.j.acc[0] == 0.0 {
                c.j.acc[0] = 1.0;
                let tower = c.p.tahiti_top + Vec3::Y * 3500.0;
                c.reveal_close(tower, 12.0, 25.0);
                c.theme(1);
                c.j.signs[2] = true;
            }
            if c.j.t > 34.0 {
                c.next();
            }
        }
        _ => {
            // Dusk falls on the surf back to the mast
            if c.first() {
                c.j.clock_to = 17.5;
            }
            let mast = c.canoe_mast();
            c.go(mast, 70.0).act = true;
            if c.near(mast, 200.0) {
                c.prompt(1, "SQUARE   PERCH");
            }
            if c.on_canoe() && c.j.t > 6.0 {
                c.finish();
            }
        }
    }
}

/// Chapter 2: company, the call, and the first land.
fn bird_pile(c: &mut Ctx) {
    let p = c.p;
    let pile = c.life.pile_at;
    match c.j.beat {
        0 => {
            // A lone seabird overhead, outbound: morning birds come from land. Back along its line
            if c.first() {
                // A row of small clouds runs downwind toward the smudge of birds, with lift
                // under it: surf and climb along it (design section 8)
                let from = c.life.canoe.position().xz() + (pile.xz() - c.life.canoe.position().xz()).normalize_or(Vec2::X) * 400.0;
                let to = pile.xz() - (pile.xz() - from).normalize_or(Vec2::X) * 900.0;
                c.j.sky.row = Some((from, to));
                let along = to - from;
                let n = (along.length() / 550.0) as usize;
                for k in 0..=n {
                    let at = from + along * (k as f32 / n.max(1) as f32);
                    c.j.env.thermals.push(Thermal { at, radius: 190.0, strength: 1.9, bottom: 8.0, top: c.j.sky.cloud_base });
                }
                let at = c.life.canoe.position() + Vec3::new(900.0, 45.0, 60.0);
                c.life.spawn.push(Spawn::new(Kind::Passing, at).going(Vec3::new(-17.0, 0.0, -1.0)));
                c.life.canoe.mode = CanoeMode::Follow;
            }
            c.go(pile + Vec3::Y * 60.0, 400.0);
            if c.over(pile.xz(), 2500.0) {
                c.next();
            }
        }
        1 => {
            // The pile on the horizon; the approach
            c.go(pile + Vec3::Y * 25.0, 150.0);
            if c.over(pile.xz(), 220.0) {
                c.next();
            }
        }
        2 => {
            // Inside the pile: fish burst everywhere; through a burst, and one is taken
            c.go(pile + Vec3::Y * 2.5, 60.0);
            if c.happened(LifeEvent::Caught) {
                c.life.carrying = false;
                c.next();
            }
        }
        3 => {
            // Company: pass close to a white bird and it falls in behind. Three join
            if c.first() {
                c.life.spawn.push(Spawn::new(Kind::Wild, pile + Vec3::new(60.0, 22.0, 30.0)).many(5, 25.0));
            }
            let o = c.go(pile + Vec3::new(60.0, 22.0, 30.0), 25.0);
            o.circle = true;
            if c.j.t > 12.0 {
                c.prompt(3, "CROSS   CALL");
            }
            if c.life.flock >= 3 {
                c.next();
            }
        }
        4 => {
            // The frigatebird: it wants the fish. Dive and jink, or lose it. Nothing worse
            if c.first() {
                c.life.frigate_hunts = true;
            }
            c.go(pile + Vec3::Y * 2.5, 60.0);
            if c.happened(LifeEvent::Stolen) || c.happened(LifeEvent::Shaken) || c.j.t > 80.0 {
                c.life.frigate_hunts = false;
                c.life.carrying = false;
                c.next();
            }
        }
        5 => {
            // Dolphins along the school's edge; the flock circles under a small cloud: the
            // first climb on air the birds have marked
            if c.first() {
                c.life.spawn.push(Spawn::new(Kind::Dolphin(0), pile + Vec3::new(-90.0, 0.0, 40.0)).many(6, 20.0));
                let at = pile.xz() + Vec2::new(420.0, -260.0);
                c.j.env.thermals.push(Thermal { at, radius: 130.0, strength: 3.2, bottom: 5.0, top: 480.0 });
                c.j.acc[1] = at.x;
                c.j.acc[2] = at.y;
            }
            let o = c.go(Vec3::new(c.j.acc[1], 300.0, c.j.acc[2]), 110.0);
            o.circle = true;
            // (offered, not asked: the run to land does not wait for the climb)
            if c.here.y > 140.0 || c.j.t > 45.0 {
                c.next();
            }
        }
        6 => {
            // Late afternoon: the whole pile lifts and streams east. Follow it
            if c.first() {
                c.j.clock_to = 16.6;
                c.j.env.thermals.clear();
            }
            let to = (p.maiao_beach.xz() + Vec2::new(-1500.0, 0.0) - pile.xz()).normalize_or(Vec2::X);
            if pile.xz().distance(p.maiao_beach.xz()) > 1700.0 {
                // (as fast as she flies, so that she is in the midst of it all the way, hundreds
                // of birds about her; it slows for her when she falls behind)
                let lead = (pile.xz() - c.here.xz()).dot(to);
                let pace = if lead > 900.0 { 5.0 } else { (c.speed + (45.0 - lead) * 0.35).clamp(7.0, 46.0) };
                c.life.pile_at += Vec3::new(to.x, 0.0, to.y) * pace * c.dt;
            }
            c.go(pile + Vec3::new(to.x, 0.0, to.y) * 300.0 + Vec3::Y * 9.0, 300.0);
            if pile.xz().distance(p.maiao_beach.xz()) < 1800.0 && c.over(pile.xz(), 1200.0) {
                c.next();
            }
        }
        _ => {
            // Landfall at dusk: a low wooded hill behind its ring of pale water. Roost in a tree
            if c.first() {
                c.j.clock_to = 17.5;
                c.life.canoe.mode = CanoeMode::To(p.maiao_beach.xz() + (c.life.canoe.at - p.maiao_beach.xz()).normalize_or(Vec2::NEG_X) * 260.0);
                c.roost(PERCH_ROOST, 0);
            }
            c.go(p.maiao_roost, 80.0).act = true;
            if c.rested(PERCH_ROOST, 9.0) {
                c.finish();
            }
        }
    }
}

/// Chapter 3: Moorea. Plenty, and climbing on rising air.
fn green_island(c: &mut Ctx) {
    let p = c.p;
    match c.j.beat {
        0 => {
            // Dawn approach from the north-west; the flock lifts off the mast
            if c.first() {
                c.flock(c.j.flock_goal);
                c.life.spawn.push(Spawn::new(Kind::Dolphin(1), c.life.canoe.position()).many(6, 12.0));
                // (and the canoe gets under way with her, the dolphins at its bows)
                c.life.canoe.sail(&[p.pass_out, p.pass_mid, p.pass_in, p.bay]);
            }
            c.go(Ctx::sea(p.pass_out, 30.0), 300.0);
            if c.flying && c.over(p.pass_out, 600.0) {
                c.next();
            }
        }
        1 => {
            // The pass into Opunohu Bay: fly ahead down the dark-blue channel between the
            // breakers; the canoe follows the line
            if c.first() {
                c.life.canoe.sail(&[p.pass_out, p.pass_mid, p.pass_in, p.bay]);
                // (full morning by the bay: its rays and its sand are for seeing)
                c.j.clock_to = 8.2;
            }
            c.go(Ctx::sea(p.bay, 12.0), 200.0);
            if c.life.canoe.arrived() || (c.over(p.bay, 250.0) && c.j.t > 120.0) {
                c.life.canoe.mode = CanoeMode::Hold;
                c.life.canoe.sails = Sails::Down;
                c.next();
            }
        }
        2 => {
            // The bay: rays over the sand, and the first landing in forest, on a branch
            // above the water
            if c.first() {
                c.life.spawn.push(Spawn::new(Kind::Ray, Ctx::sea(p.bay, -0.7)).many(7, 120.0));
                c.life.spawn.push(Spawn::new(Kind::Dolphin(2), Ctx::sea(p.pass_in, 0.0)).many(10, 20.0));
                c.roost(PERCH_BRANCH, 1);
            }
            c.go(p.bay_branch, 80.0).act = true;
            if c.rested(PERCH_BRANCH, 7.0) {
                c.next();
            }
        }
        3 => {
            // Ridge lift: the trade wind strikes Mount Rotui. Up its windward face without
            // a wingbeat
            if c.first() {
                c.j.clock_to = 9.3;
            }
            let high = c.here.y > p.rotui_top.y - 120.0;
            if high {
                c.go(p.rotui_top + Vec3::Y * 40.0, 150.0);
            } else {
                c.go(p.rotui_face.with_y(c.here.y + 60.0), 200.0).circle = true;
            }
            if c.near(p.rotui_top + Vec3::Y * 30.0, 260.0) {
                c.next();
            }
        }
        4 => {
            // Thermals: late morning, cumulus over the valley head. Five more birds on the way
            if c.first() {
                c.j.clock_to = 11.4;
                c.j.sky.cover = 0.72;
                c.j.sky.cloud_base = 1450.0;
                c.j.env.thermals.push(Thermal { at: p.thermal, radius: 260.0, strength: 4.2, bottom: 150.0, top: 1420.0 });
                c.life.spawn.push(Spawn::new(Kind::Wild, Ctx::sea(p.thermal, 700.0)).many(5, 60.0));
            }
            let o = c.go(Ctx::sea(p.thermal, 1250.0), 200.0);
            o.circle = true;
            o.call = true;
            if c.here.y > p.ridge.y + 20.0 || c.here.y > 1230.0 {
                c.next();
            }
        }
        5 => {
            // The high ridge: the channel opens below, and beyond it Tahiti, its top lost in
            // the tower of cloud
            if c.first() {
                c.ensure_flock(8);
            }
            c.go(p.ridge + Vec3::Y * 60.0, 220.0);
            if c.near(p.ridge + Vec3::Y * 60.0, 420.0) {
                c.j.acc[0] += c.dt;
                if c.j.acc[1] == 0.0 {
                    c.j.acc[1] = 1.0;
                    c.reveal_close(c.p.tahiti_top + Vec3::Y * 800.0, 10.0, 42.0);
                }
            }
            if c.j.acc[0] > 10.0 {
                c.next();
            }
        }
        6 => {
            // Humpbacks at the reef edge: a mother and calf. Dive to them
            if c.first() {
                c.j.clock_to = 15.5;
                c.life.spawn.push(Spawn::new(Kind::Whale, Ctx::sea(p.whales, -1.5)));
                c.life.spawn.push(Spawn { scale: 0.36, ..Spawn::new(Kind::Calf, Ctx::sea(p.whales, -0.5)) });
            }
            let whale = c.life.whale.unwrap_or(Ctx::sea(p.whales, 0.0));
            c.go(whale + Vec3::Y * 14.0, 120.0);
            if c.near(whale, 170.0) && c.j.acc[0] == 0.0 {
                c.j.acc[0] = 1.0;
                c.life.breach = true;
            }
            if c.happened(LifeEvent::Breached) {
                c.j.acc[1] = c.j.t;
            }
            if c.j.acc[1] > 0.0 && c.j.t > c.j.acc[1] + 8.0 {
                c.next();
            }
        }
        _ => {
            // Dusk: the crew camps on the beach. Roost above them
            if c.first() {
                c.ensure_flock(8);
                // (four more white birds come in to the branch: the flock is twelve)
                c.life.spawn.push(Spawn::new(Kind::Wild, c.p.camp_roost + Vec3::Y * 14.0).many(4, 9.0));
                // The camp's fires on the sand: dry sand, clear of the stream that crosses the
                // beach (one burned in its water)
                let dry = |q: Vec2| {
                    c.dem.ground(q.x, q.y) > 0.7 && c.dem.rivers.nearest(q.x, q.y).is_none_or(|(d, _, half, _)| d > half + 4.0)
                };
                let mut lit = 0;
                for k in 0..24 {
                    let a = k as f32 * 2.1;
                    let q = c.p.camp.xz() + Vec2::new(a.cos(), a.sin()) * (4.0 + 1.5 * (k % 5) as f32);
                    if dry(q) {
                        c.life.spawn.push(Spawn::new(Kind::Fire, Vec3::new(q.x, c.dem.ground(q.x, q.y), q.y)));
                        lit += 1;
                        if lit == 3 {
                            break;
                        }
                    }
                }
                c.j.clock_to = 17.5;
                c.life.canoe.mode = CanoeMode::To(p.camp.xz() + (p.bay - p.camp.xz()).normalize_or(Vec2::NEG_Y) * 40.0);
                c.roost(PERCH_ROOST, 2);
            }
            c.go(p.camp_roost, 80.0).act = true;
            // (until the last of them is down beside her and the fires are all there is to see by)
            if c.rested(PERCH_ROOST, 16.0) {
                c.finish();
            }
        }
    }
}

/// Chapter 4: the channel, and everything taken away.
fn crossing(c: &mut Ctx) {
    let p = c.p;
    let course = (p.tahiti_west - p.moorea_east).normalize();
    let line = |d: f32| Ctx::sea(p.moorea_east + course * d, 0.0);
    // The wall comes on, and goes on over her
    if let Some((at, dir)) = c.j.sky.wall.as_mut() {
        // (faster than she flies: it cannot be outrun)
        *at += *dir * 42.0 * c.dt;
        let at = *at;
        if let Some(g) = c.j.env.gust.as_mut() {
            g.at = at + Vec2::Y * 900.0;
        }
    }
    match c.j.beat {
        0 => {
            // Departure with the full flock and dolphins at the bow: the best flying so far
            if c.first() {
                c.flock(c.j.flock_goal);
                c.life.spawn.push(Spawn::new(Kind::Dolphin(1), c.life.canoe.position()).many(6, 8.0));
            }
            c.go(line(5200.0) + Vec3::Y * 60.0, 400.0);
            if c.over(line(5000.0).xz(), 900.0) || (c.here.xz() - p.moorea_east).dot(course) > 4600.0 {
                c.next();
            }
        }
        1 => {
            // The squall line: a dark wall to the north, a white line at its foot. The wind
            // backs, and the gust front throws the bird upward
            if c.first() {
                let from = c.here.xz() + Vec2::new(0.0, -3400.0);
                c.reveal_close(Vec3::new(from.x, 500.0, from.y), 6.0, 46.0);
                c.j.sky.wall = Some((from, Vec2::Y));
                c.j.env = AirEnv { wind_to: Vec2::Y, wind_speed: 12.0, waves: true, gust: Some(GustFront { at: from, towards: Vec2::Y }), ..default() };
            }
            let wall = c.j.sky.wall.map_or(c.here.xz(), |w| w.0);
            let _ = course;
            if c.j.acc[1] == 0.0 {
                c.j.acc[1] = c.here.x;
                c.j.acc[2] = c.here.z;
            }
            c.go(Vec3::new(c.j.acc[1], 380.0, c.j.acc[2]), 300.0).circle = true;
            // (its bulk comes between her and the morning)
            c.j.sky.sun = 0.06 + 0.94 * super::smoothstep(500.0, 2900.0, c.here.z - wall.y);
            if wall.y > c.here.z - 150.0 {
                c.next();
            }
        }
        2 => {
            // The wall hits: rain, gusts, the world down to a few hundred metres. The flock
            // peels away one bird at a time. The call still works; nothing answers
            if c.first() {
                c.j.sky = Sky { visibility: 420.0, fog: Vec3::new(0.118, 0.145, 0.168), cover: 0.2, dark: 0.68, rain: 1.0, sun: 0.0, tower: false, wall: c.j.sky.wall, ..Sky::fair() };
                c.j.env = AirEnv { wind_to: Vec2::new(0.25, 0.97), wind_speed: 13.0, drift: 0.35, waves: true, rain: 1.0, gusts: 6.0, ..default() };
                c.life.canoe.sails = Sails::Storm;
                c.j.clock_to = 13.0;
            }
            // (the wall itself, once it is all about her, is the storm's own sky)
            if c.j.t > 5.0 {
                c.j.sky.wall = None;
            }
            c.j.acc[0] += c.dt;
            if c.j.acc[0] > 3.4 && c.life.flock_wanted > 0 {
                c.j.acc[0] = 0.0;
                c.life.flock_wanted -= 1;
            }
            c.go(c.life.canoe.position() + Vec3::Y * 15.0, 120.0);
            if c.life.flock_wanted == 0 && c.j.t > 30.0 {
                c.next();
            }
        }
        3 => {
            // Losing the canoe: three flashes show the sail, each further off
            if c.first() {
                c.life.canoe.mode = CanoeMode::Hold;
                c.j.clock_to = 16.5;
            }
            for (k, (at, far)) in [(3.0f32, 260.0f32), (9.0, 620.0), (15.0, 1150.0)].into_iter().enumerate() {
                if c.j.t >= at && c.j.acc[0] < k as f32 + 0.5 {
                    c.j.acc[0] = k as f32 + 1.0;
                    c.j.lightning = 1.0;
                    c.j.strikes += 1;
                    let away = Vec2::new(-0.5, 0.86);
                    c.life.canoe.at = c.here.xz() + away * far;
                    c.life.canoe.shown = true;
                    c.reveal(c.life.canoe.position() + Vec3::Y * 4.0, 2.2);
                }
            }
            c.go(c.here + Vec3::new(course.x, 0.0, course.y) * 400.0, 100.0);
            if c.j.t > 21.0 {
                c.life.canoe.shown = false;
                c.next();
            }
        }
        4 => {
            // Alone. Low in the troughs, where the wind is weaker. A drifting trunk: one rest
            if c.first() {
                let at = c.here.with_y(0.0) + Vec3::new(course.x, 0.0, course.y) * 520.0;
                c.life.spawn.push(Spawn { yaw: 0.7, ..Spawn::new(Kind::Log, at) });
                c.j.acc[1] = at.x;
                c.j.acc[2] = at.z;
                c.j.env.drift = 0.6;
                // (the day goes while she is out there: night by the time there is a shore)
                c.j.clock_to = 17.9;
            }
            // (the wind carries her east whatever she does: the chapter cannot be failed)
            c.j.env.wind_to = Vec2::new(course.x, course.y);
            let log = Vec3::new(c.j.acc[1], 0.6, c.j.acc[2]);
            if c.j.acc[0] == 0.0 {
                c.go(log, 70.0).act = true;
                if c.on(life::PERCH_LOG) {
                    c.j.acc[3] += c.dt;
                }
                if c.j.acc[3] > 6.0 || c.j.t > 90.0 {
                    c.j.acc[0] = 1.0;
                }
            } else {
                c.go(Ctx::sea(p.tahiti_west, 8.0), 400.0);
            }
            if c.over(p.tahiti_west, 3200.0) || c.j.t > 420.0 {
                c.next();
            }
        }
        _ => {
            // Night. Surf, then a black cliff. A ledge. Rain, and no music
            if c.first() {
                c.j.silence = true;
                c.j.clock_to = 19.2;
                c.j.sky = Sky { visibility: 900.0, fog: Vec3::new(0.15, 0.18, 0.225), cover: 0.2, dark: 0.8, rain: 0.6, sun: 0.0, ..Sky::fair() };
                c.j.env.rain = 0.6;
                c.j.env.gusts = 3.0;
                c.j.env.drift = 0.0;
                let seaward = seaward_of(c.dem, p.ledge.xz());
                c.perch(PERCH_LEDGE, p.ledge + Vec3::Y * life::PERCH_REST, Vec3::new(seaward.x, 0.0, seaward.y));
            }
            c.go(p.ledge, 85.0).act = true;
            if c.on(PERCH_LEDGE) && c.j.t > 5.0 {
                c.finish();
            }
        }
    }
}

/// The mist in chapter 5's valley: silver, a little blue, over wet greens and black rock.
const VALLEY_MIST: Vec3 = Vec3::new(0.50, 0.575, 0.64);

/// Chapter 5: alone on the big island, up through the cloud and out above it.
fn mountain(c: &mut Ctx) {
    let p = c.p;
    let base = 950.0;
    // (the cloud's top where the bird is: higher toward the summit)
    let top = cloud_floor(FLOOR_TOP, p.summit.xz(), c.here.xz()).1;
    // In the cloud there is only white, and a brighter patch overhead
    let in_cloud = c.here.y > base && c.here.y < top;
    if c.j.beat >= 3 {
        let (visibility, fog) = if in_cloud {
            (70.0 + 6.0 * (c.here.y - top).abs().min(60.0), Vec3::new(0.82, 0.84, 0.86))
        } else if c.here.y >= top {
            (150_000.0, Vec3::new(0.62, 0.74, 0.86))
        } else {
            (7000.0, VALLEY_MIST)
        };
        c.j.sky.visibility = visibility;
        c.j.sky.fog = fog;
        c.j.sky.floor = Some(FLOOR_TOP);
    }
    match c.j.beat {
        0 => {
            // Dawn on the ledge. Call, and only the echo comes back
            c.j.objective = Objective { at: c.here, radius: 50.0, call: true, stay: true, ..default() };
            if c.happened(LifeEvent::Called) {
                c.j.acc[0] += 1.0;
            }
            if (c.j.acc[0] >= 1.0 && c.j.t > 6.0) || c.j.t > 40.0 || !c.resting {
                c.next();
            }
        }
        1 => {
            // The valley mouth; inland along the river as the sun warms the slopes
            if c.first() {
                c.j.silence = false;
                c.j.clock_to = 8.4;
                // The valley wind: rising air all the way up it, strongest under the cloud
                for v in &p.valley {
                    c.j.env.thermals.push(Thermal { at: v.xz(), radius: 230.0, strength: 1.8, bottom: v.y, top: base + 30.0 });
                }
            }
            let mouth = p.valley[0];
            c.go(mouth + Vec3::Y * 60.0, 300.0);
            if c.over(mouth.xz(), 500.0) {
                c.next();
            }
        }
        2 => {
            // Forest birds answer the call, but do not follow. This is their home
            let k = (c.j.acc[1] as usize + 1).min(p.valley.len() - 1);
            let at = p.valley[k] + Vec3::Y * 110.0;
            c.go(at, 260.0).call = true;
            // (nearer than the goal's own radius, so that the call it asks for is made on the way)
            if c.over(at.xz(), 200.0) {
                c.j.acc[1] += 1.0;
            }
            if c.happened(LifeEvent::Called) && c.dem.forest_cover(c.here.x, c.here.z) > 0.4 && c.j.acc[2] < 3.0 {
                c.j.acc[2] += 1.0;
                let canopy = c.dem.ground(c.here.x, c.here.z) + 22.0;
                let heard_at = c.here + c.forward.with_y(0.0) * 40.0;
                if c.j.log {
                    info!("Journey: forest birds answer.");
                }
                c.life.hear(crate::sounds::ShotKind::Reply, 1.17, heard_at);
                c.life.spawn.push(Spawn { scale: 0.55, ..Spawn::new(Kind::ForestBird, Vec3::new(c.here.x, canopy, c.here.z) + c.forward.with_y(0.0) * 40.0).many(6, 25.0) });
            }
            if c.over(p.falls.xz(), 900.0) || c.j.acc[1] as usize >= p.valley.len() - 2 {
                c.next();
            }
        }
        3 => {
            // The amphitheatre of waterfalls: spray blown upward marks the lift. Spiral up
            // the wall
            if c.first() {
                c.j.clock_to = 10.5;
                c.j.env.thermals.push(Thermal { at: p.falls.xz(), radius: 260.0, strength: 4.5, bottom: p.falls.y - 40.0, top: top + 260.0 });
            }
            let o = c.go(Vec3::new(p.falls.x, base - 20.0, p.falls.z), 200.0);
            o.circle = true;
            if c.here.y > base - 30.0 {
                c.next();
            }
        }
        4 => {
            // Into the cloud. Toward the brightest patch
            let o = c.go(Vec3::new(p.falls.x, top + 120.0, p.falls.z), 200.0);
            o.circle = true;
            if c.here.y > top + 25.0 {
                c.next();
            }
        }
        5 => {
            // Above the cloud: hard light, a floor of cloud to every horizon, a few dark
            // summits standing out of it like islands (the afternoon's low sun from one side,
            // long shadows in its folds: the white and gold of the design's palette)
            if c.first() {
                c.j.clock_to = 15.2;
                c.j.sky.cover = 1.1;
                c.j.env.thermals.push(Thermal { at: p.summit.xz(), radius: 600.0, strength: 3.0, bottom: top - 100.0, top: p.summit.y + 260.0 });
                c.reveal(p.summit + Vec3::Y * 40.0, 7.0);
                c.theme(2);
            }
            c.go(p.summit + Vec3::Y * 80.0, 300.0);
            if c.over(p.summit.xz(), 700.0) {
                c.next();
            }
        }
        6 => {
            // The summit: the highest rock in the game. One by one, white specks rise through
            // the cloud. Call, and they answer
            if c.first() {
                let out = (Ctx::sea(p.te_pari, 0.0) - p.summit).with_y(0.0).normalize_or(Vec3::X);
                c.perch(PERCH_SUMMIT, p.summit + Vec3::Y * life::PERCH_REST, out);
                c.life.seats = p.summit_seats.clone();
                c.life.roost = true;
            }
            let o = c.go(p.summit, 85.0);
            o.act = true;
            if c.on(PERCH_SUMMIT) {
                c.j.objective.stay = true;
                c.j.objective.call = true;
                if c.j.acc[0] == 0.0 {
                    c.j.acc[0] = 1.0;
                    c.life.flock_wanted = 12;
                    c.life.spawn.push(Spawn::new(Kind::Rising, p.summit + Vec3::Y * 22.0).many(12, 55.0));
                }
                c.j.acc[1] += c.dt;
            }
            // (once they have answered, time for them to come down about her)
            if c.life.flock >= 8 {
                c.j.acc[2] += c.dt;
            }
            if c.j.acc[2] > 17.0 || c.j.acc[1] > 75.0 {
                c.next();
            }
        }
        _ => {
            // A glint far to the south-east: a sail, close under the cliffs at the end of
            // the island
            if c.first() {
                c.reveal(Ctx::sea(p.te_pari, 0.0), 8.0);
            }
            c.j.objective.stay = true;
            if c.j.t > 10.0 {
                c.finish();
            }
        }
    }
}

/// Chapter 6: the reward, then one careful job.
fn the_pass(c: &mut Ctx) {
    let p = c.p;
    match c.j.beat {
        0 => {
            // The dive off the summit with the whole flock: the fastest the bird ever flies
            // (the strings hold and climb all the way down)
            if c.first() {
                c.flock(c.j.flock_goal);
                c.j.dive = 1.0;
                // (the wind down the long ridge to Tahiti Iti, a little across it from the
                // north so that its northern flank gives lift: design section 4, the wind
                // blows towards the chapter's goal)
                let down = (p.iti_ridge[1].xz() - p.summit.xz()).normalize_or(Vec2::Y);
                c.j.env = airs::toward(down * 0.75 + Vec2::Y * 0.5, 9.0);
            }
            // Down the canyon, its bends one after the other, and out of the cloud
            let cut = Cut::down_to(c.dem, p.iti_ridge[0].xz());
            let k = c.j.acc[1];
            if k < 12.0 {
                let along = (k + 1.0) / 12.0;
                let (at, run, depth) = cut.middle(along);
                let crest = cloud_floor(FLOOR_TOP, p.summit.xz(), at).0;
                let rock = c.dem.ground(at.x, at.y) + 110.0;
                c.go(Vec3::new(at.x, (crest - depth + 260.0).max(rock), at.y), 260.0);
                if (c.here.xz() - at).dot(run) > -120.0 && c.over(at, 1500.0) || c.over(at, 280.0) || (c.here.xz() - cut.edge).dot(cut.out) > 0.0 {
                    c.j.acc[1] += 1.0;
                }
            } else {
                c.go(p.iti_ridge[0], 900.0);
            }
            // (a fast wind down it with her)
            let inside = (c.here.xz() - cut.edge).dot(cut.out) < 0.0;
            c.j.env.drift = if inside && k > 0.0 { 0.45 } else { 0.0 };
            if c.over(p.iti_ridge[0].xz(), 2500.0) {
                c.next();
            }
        }
        1 => {
            // The long ridge to Tahiti Iti: kilometres without a wingbeat
            if c.first() {
                c.j.dive = 0.0;
                c.j.env.drift = 0.0;
                // (the cloud stays where it was, a wall of it over the island behind her)
                c.j.sky.cover = 0.9;
            }
            c.go(p.iti_ridge[1], 700.0);
            if c.over(p.iti_ridge[1].xz(), 1500.0) {
                c.next();
            }
        }
        2 => {
            // Te Pari: the canoe under the cliffs, its sail torn. Circle the mast; the
            // navigator stands up
            if c.first() {
                c.j.sky.floor = None;
            }
            let mast = c.canoe_mast();
            let o = c.go(mast + Vec3::Y * 10.0, 60.0);
            o.circle = true;
            o.call = true;
            if c.near(mast, 110.0) {
                c.j.acc[0] += c.dt;
                c.life.canoe.attention = 8.0;
            }
            if c.j.acc[0] > 7.0 {
                c.next();
            }
        }
        3 => {
            // Lead them west along the cliffs, clear of the swell off the rock. They steer
            // for the bird; a call tightens their line
            if c.first() {
                c.j.clock_to = 16.9;
                c.life.canoe.sails = Sails::Full;
                c.life.canoe.mode = CanoeMode::Follow;
                // (now west along the cliffs to the pass: the wind turns with the way)
                c.j.env = airs::toward(p.havae[0] - p.te_pari, 9.0);
            }
            // (a call from near them: they close up behind her and follow her line closely)
            if c.happened(LifeEvent::Called) && c.near(c.life.canoe.position(), 350.0) {
                c.life.canoe.tight = 10.0;
                c.life.canoe.attention = 4.0;
            }
            let k = (c.j.acc[1] as usize).min(p.lead.len() - 1);
            let loose = c.life.canoe.tight <= 0.0;
            c.go(Ctx::sea(p.lead[k], 14.0), 220.0).call = loose;
            if c.over(p.lead[k], 350.0) && c.life.canoe.at.distance(p.lead[k]) < 900.0 {
                c.j.acc[1] += 1.0;
            }
            if c.j.acc[1] as usize >= p.lead.len() {
                c.next();
            }
        }
        4 => {
            // The pass at Teahupoo: the wave breaks beside the channel. The dark-blue water,
            // at mast height; the canoe comes through behind
            if c.first() {
                c.life.canoe.sail(&p.havae);
            }
            // (a line flown high or wide of the channel: the canoe waits outside for a better)
            let course = &c.life.canoe.course;
            let off = course.windows(2).map(|w| {
                let ab = w[1] - w[0];
                let t = ((c.here.xz() - w[0]).dot(ab) / ab.length_squared().max(1.0)).clamp(0.0, 1.0);
                c.here.xz().distance(w[0] + ab * t)
            }).fold(f32::MAX, f32::min);
            let good = off < 170.0 && c.here.y < 40.0;
            // (the canoe goes in only between sets; once it has gone in, it keeps on, as long as
            // the line is good. A set or a bad line: it waits outside for the next lull)
            let lull = c.j.sets < 0.35;
            if good && (lull || c.j.acc[2] > 0.0) {
                c.j.acc[2] = 1.0;
            } else if !good {
                c.j.acc[2] = 0.0;
            }
            c.life.canoe.top_speed = if c.j.acc[2] > 0.0 { 14.0 } else { 0.5 };
            // As they come up beside the reef a set stands up on it, and the view turns back to them: the
            // canoe in the dark water and the wave running beside it (the one image this chapter is for)
            let canoe = c.life.canoe.position();
            let abreast = (c.life.canoe.at - p.havae[0]).dot((p.havae[1] - p.havae[0]).normalize_or(Vec2::NEG_Y));
            if c.j.acc[3] == 0.0 && c.j.acc[2] > 0.0 && abreast > 60.0 {
                c.j.acc[3] = 1.0;
                super::wave::CALLED.store(true, Ordering::Relaxed);
            }
            if c.j.acc[3] == 1.0 && abreast > 170.0 {
                c.j.acc[3] = 2.0;
                c.reveal_close(canoe, 11.0, 40.0);
            }
            if c.j.acc[3] == 2.0
                && let Some((at, _)) = c.j.reveal.as_mut()
                && let Some((from, along, _)) = super::wave::find_once(c.dem)
            {
                // (held between the sail and the wave)
                let breaks = from + along * (abreast - 100.0).clamp(0.0, 250.0);
                *at = canoe.lerp(Vec3::new(breaks.x, 2.0, breaks.y), 0.4) + Vec3::Y * 2.0;
            }
            c.go(Ctx::sea(p.havae[3], 9.0), 150.0);
            if c.life.canoe.arrived() {
                c.life.canoe.top_speed = 22.0;
                c.next();
            }
        }
        5 => {
            // The lagoon at sunset: the canoe grounds at the valley mouth
            // (it is through the pass: the theme, in full)
            if c.first() {
                c.theme(3);
                c.j.clock_to = 17.25;
                let off = p.landing.xz() + (p.havae[3] - p.landing.xz()).normalize_or(Vec2::Y) * 14.0;
                c.life.canoe.mode = CanoeMode::To(off);
                c.life.spawn.push(Spawn::prop("nest_tree", p.nest_tree, p.nest_yaw, 1.0, 50));
                let out = (p.landing - p.nest_tree).with_y(0.0).normalize_or(Vec3::X);
                c.perch(PERCH_NEST, p.nest + Vec3::Y * 0.09, out);
            }
            c.go(p.landing + Vec3::Y * 20.0, 200.0);
            if c.life.canoe.arrived() || c.j.t > 150.0 {
                c.life.canoe.mode = CanoeMode::Hold;
                c.life.canoe.sails = Sails::Down;
                c.next();
            }
        }
        _ => {
            // The tree: a bare branch on the slope above them. One of the flock lands beside
            // (the mast will do as well: the day ends with her at rest beside them)
            c.go(p.nest, 85.0).act = true;
            if c.on(PERCH_NEST) || c.on_canoe() {
                c.life.roost = true;
                c.j.acc[0] += c.dt;
            }
            if c.j.acc[0] > 9.0 {
                c.finish();
            }
        }
    }
}

/// The epilogue: one branch, and a thousand years.
fn epilogue(c: &mut Ctx) {
    let p = c.p;
    let towards_sea = (p.landing - p.nest_tree).with_y(0.0).normalize_or(Vec3::X);
    let side = towards_sea.cross(Vec3::Y);
    let on_ground = |dem: &tahiti::Dem, q: Vec3| q.with_y(dem.ground(q.x, q.z).max(0.6));
    // The camera stands just seaward of the bare branch, which crosses its view; beyond the
    // egg lies the valley. It drifts slowly from the one to the other and back
    // (design section 13: the player can only look around and call. The look stick turns the
    // view from the egg to the valley and back; left alone, it turns by itself)
    if c.look.x.abs() > 0.15 {
        c.j.gaze = (c.j.gaze + c.look.x * 0.45 * c.dt).clamp(0.0, 1.0);
        c.j.gaze_idle = 0.0;
    } else {
        c.j.gaze_idle += c.dt;
        if c.j.gaze_idle > 4.0 {
            if c.j.gaze >= 1.0 {
                c.j.gaze_way = -1.0;
            } else if c.j.gaze <= 0.0 {
                c.j.gaze_way = 1.0;
            }
            c.j.gaze = (c.j.gaze + c.j.gaze_way * 0.085 * c.dt).clamp(0.0, 1.0);
        }
    }
    let swing = c.j.gaze * c.j.gaze * (3.0 - 2.0 * c.j.gaze);
    // Each time the valley is looked back at, it has moved on: a stage ends once the valley
    // has been seen and the view has left it (or after a long while, looked at or not)
    if swing > 0.7 {
        c.j.acc[2] = 1.0;
    }
    let nest = p.nest;
    // (the way the branch runs out from the trunk)
    let branch = (nest - p.nest_tree).with_y(0.0).normalize_or(side);
    // The hamlet: on the open grass inland of the tree, where the view from the branch is
    // clear of its crown. Places in it are given along the shore (the way the branch points)
    // and inland
    let inland = -towards_sea;
    let site = p.nest_tree + inland * 44.0 + branch * 13.0;
    let spot = |dem: &tahiti::Dem, along: f32, back: f32| on_ground(dem, site + branch * along + inland * back);
    let eye = nest + towards_sea * (1.15 + 0.5 * swing) + branch * (0.25 - 0.3 * swing) + Vec3::Y * (0.16 + 0.75 * swing);
    let target = (nest - branch * 0.12 + Vec3::Y * 0.06).lerp(site + Vec3::Y * 2.0, (swing * 1.15).min(1.0) * 0.92);
    if c.j.beat != 7 {
        c.cue.fixed = Some((eye + c.drawn, target + c.drawn));
    }
    c.j.objective.stay = true;
    // Days and nights go by with each slow turn
    let stage = 22.0;
    let moved_on = (c.j.acc[2] > 0.0 && swing < 0.3 && c.j.t > 7.0) || c.j.t > stage * 2.2;
    match c.j.beat {
        0 => {
            // The egg, alone on the bare branch
            if c.first() {
                c.life.spawn.push(Spawn::prop("nest_tree", p.nest_tree, p.nest_yaw, 1.0, 50));
                c.life.spawn.push(Spawn::prop("egg", nest - branch * 0.28 + Vec3::Y * 0.004, 0.3, 1.35, 51));
                let ashore = p.landing - towards_sea * 6.0;
                c.life.canoe.place(ashore.xz(), Vec2::new(side.x, side.z));
                c.life.canoe.beached = Some(ashore.y.max(0.6) + 0.5);
                c.life.canoe.sails = Sails::Down;
                c.life.canoe.mode = CanoeMode::Hold;
                c.j.clock_to = 9.0;
            }
            if moved_on {
                c.next();
            }
        }
        1 => {
            // Houses
            if c.first() {
                c.j.clock_to = 16.0;
                let facing = towards_sea.x.atan2(towards_sea.z);
                for (k, off) in [(0.0, 0.0), (18.0, 10.0), (-15.0, 13.0)].into_iter().enumerate() {
                    c.life.spawn.push(Spawn::prop("fare", spot(c.dem, off.0, off.1), facing + [0.2, -0.5, 0.6][k], 1.0, 60));
                }
            }
            if moved_on {
                c.next();
            }
        }
        2 => {
            // Planted terraces
            if c.first() {
                c.j.clock_to = 10.0;
                let facing = towards_sea.x.atan2(towards_sea.z);
                for (k, off) in [(31.0, 27.0), (7.0, 33.0), (-20.0, 36.0)].into_iter().enumerate() {
                    c.life.spawn.push(Spawn::prop("terrace", spot(c.dem, off.0, off.1), facing + [0.1, -0.15, 0.25][k], 1.0, 61));
                }
            }
            if moved_on {
                c.next();
            }
        }
        3 => {
            // A stone platform, rising course by course
            if c.first() {
                c.j.clock_to = 15.0;
                c.life.spawn.push(Spawn::prop("marae", spot(c.dem, 40.0, 2.0), towards_sea.x.atan2(towards_sea.z) + 0.35, 1.0, life::MARAE_TAG));
                c.life.marae_stage = 0;
            }
            c.life.marae_stage = ((c.j.t / (stage * 1.6) * 5.0) as i32).min(4);
            if c.j.t > stage * 1.7 {
                c.next();
            }
        }
        4 => {
            // More canoes have come: more houses stand
            if c.first() {
                c.j.clock_to = 8.0;
                let facing = towards_sea.x.atan2(towards_sea.z);
                for (k, off) in [(-33.0, 27.0), (27.0, -9.0), (44.0, 30.0)].into_iter().enumerate() {
                    c.life.spawn.push(Spawn::prop("fare", spot(c.dem, off.0, off.1), facing + [-0.4, 0.9, 0.1][k], [0.8, 0.7, 0.9][k], 62));
                }
            }
            if moved_on {
                c.next();
            }
        }
        5 => {
            // The chick: hatched, growing
            if c.first() {
                c.j.clock_to = 14.0;
                c.life.drop_tags.push(51);
                c.life.spawn.push(Spawn::prop("chick", nest - branch * 0.3, towards_sea.x.atan2(towards_sea.z) + std::f32::consts::PI, 1.6, 52));
            }
            if moved_on {
                c.next();
            }
        }
        6 => {
            // One morning it lets go of the branch
            if c.first() {
                c.j.clock_to = 7.4;
                c.life.drop_tags.push(52);
            }
            if c.j.t > 3.0 {
                c.cue.fixed = None;
                c.place = Some(Place::Air(nest + towards_sea * 2.0 + Vec3::Y * 0.5, towards_sea - Vec3::Y * 0.1));
                c.next();
            }
        }
        7 => {
            // Thirty seconds as the chick: its first glide, out over the lagoon
            c.j.objective = Objective { at: p.landing + towards_sea * 400.0 + Vec3::Y * 12.0, radius: 100.0, ..default() };
            if c.j.t > 30.0 {
                c.next();
            }
        }
        8 => {
            // The years blur. The forest grows back over the platform
            if c.first() {
                c.j.clock_to = 16.5;
                c.life.drop_tags.extend([60, 61, 62]);
                c.life.canoe.shown = false;
                c.life.marae_stage = 4;
                for (k, off) in [(-9.0, -5.0), (10.0, 4.0), (-3.0, 12.0), (14.0, -11.0), (-15.0, 8.0), (-40.0, 3.0), (-26.0, 16.0)].into_iter().enumerate() {
                    let q = spot(c.dem, 40.0 + off.0, 2.0 + off.1);
                    c.life.spawn.push(Spawn::prop("nest_tree", q, k as f32 * 1.3, 0.8 + 0.1 * k as f32, 63));
                }
                // A white bird on the same branch, and another beside it
                c.place = Some(Place::Perch(PERCH_NEST));
                c.life.roost = true;
                c.life.flock_wanted = 1;
                c.life.spawn.push(Spawn::new(Kind::Flock, nest - branch * 0.5 + Vec3::Y * 0.4));
            }
            if c.j.t > stage * 1.5 {
                c.j.title = 12.0;
                c.next();
            }
        }
        _ => {
            // The title, then the credits over the branch and the two birds on it
            if c.j.t > 12.0 && c.j.credits < 0.0 {
                c.j.credits = 0.0;
            }
            if c.j.credits > CREDITS.len() as f32 * CREDIT_SECS + 3.0 {
                c.j.credits = -1.0;
                c.finish();
            }
        }
    }
}

/// The sun of the southern winter at this latitude, for an hour of the day: direction towards
/// it (map axes: x east, z south) and how much of its light is left (0 at night).
fn sun_at(clock: f32) -> (Vec3, f32) {
    let day = (clock - 6.2) / (17.8 - 6.2);
    let altitude = (49.0_f32.to_radians().sin() * (day * std::f32::consts::PI).sin()).asin();
    // (it rises east-north-east, stands in the north at noon, sets west-north-west)
    let azimuth = 66.0_f32.to_radians() * (1.0 - 2.0 * day).clamp(-1.25, 1.25);
    let altitude = if (0.0..=1.0).contains(&day) { altitude } else { (-0.35 * (if day < 0.0 { -day } else { day - 1.0 }) * 6.0).max(-0.3) };
    let towards = Vec3::new(azimuth.sin() * altitude.cos(), altitude.sin(), -azimuth.cos() * altitude.cos());
    let light = ((altitude + 0.04) / 0.1).clamp(0.0, 1.0);
    (towards, light)
}

/// The canyon of chapter 6 (latitude, longitude): south off the summit, through a gap in its ridge and
/// away south-east over the valleys behind, nowhere lower than the land under it.
const CANYON: [(f64, f64); 8] = [
    (-17.61553, -149.49199),
    (-17.62728, -149.48873),
    (-17.63653, -149.47991),
    (-17.63990, -149.46744),
    (-17.64252, -149.45464),
    (-17.64761, -149.44262),
    (-17.65319, -149.43083),
    (-17.65883, -149.41908),
];

impl Cut {
    /// Chapter 6's: the canyon, and the cloud's end where it opens, facing the isthmus.
    fn down_to(dem: &tahiti::Dem, isthmus: Vec2) -> Self {
        let way = CANYON.map(|(lat, lon)| dem.world_at(lat, lon));
        let out = (isthmus - way[7]).normalize_or(Vec2::X);
        Self { way, width: 430.0, depth: Vec2::new(380.0, 640.0), edge: way[7] - out * 250.0, out }
    }

    /// The middle of the canyon `along` it (0 its head, 1 its mouth): where, the way it runs there, and
    /// how far its floor is under the cloud's crests. (As `sea_body` in `trade_wind_weather.wesl` has it)
    pub fn middle(&self, along: f32) -> (Vec2, Vec2, f32) {
        let at = along.clamp(0.0, 0.9999) * 7.0;
        let k = at as usize;
        let (a, b) = (self.way[k], self.way[k + 1]);
        (a.lerp(b, at - k as f32), (b - a).normalize_or(self.out), self.depth.x + (self.depth.y - self.depth.x) * along)
    }

    /// Whether the cloud is open, or may be, over `p`: in the canyon, or near its edge and beyond.
    pub fn open_at(&self, p: Vec2) -> bool {
        let near = self.way.windows(2).any(|w| {
            let ab = w[1] - w[0];
            p.distance(w[0] + ab * ((p - w[0]).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)) < self.width * 4.0
        });
        near || (p - self.edge).dot(self.out) > -2600.0
    }
}

/// The sea of cloud of chapters 5 and 6: its crests' altitude over the middle of the high island.
const FLOOR_TOP: f32 = 1720.0;
/// How far its heaps stand above its hollows, metres.
pub const FLOOR_RELIEF: f32 = 300.0;
/// How far under its crests the deepest of its valleys lie.
pub const FLOOR_HOLLOWS: f32 = 720.0;
/// How much lower its crests are far out to sea, and how far out half of that is reached.
const FLOOR_DROP: f32 = 700.0;
const FLOOR_RADIUS: f32 = 16_000.0;

/// The sea of cloud at `xz` (map coordinates), as `trade_wind_weather.wesl` draws it: the
/// altitude of its crests and of its mean surface. It piles against the high island (the trade
/// wind lifts the air up its slopes) and lies lower out to sea, so the far islands' teeth stand
/// out of it.
pub fn cloud_floor(top: f32, centre: Vec2, xz: Vec2) -> (f32, f32) {
    let d = xz.distance(centre) / FLOOR_RADIUS;
    let crests = top - FLOOR_DROP * (1.0 - (-d * d * 0.69).exp());
    (crests, crests - FLOOR_RELIEF * 0.55)
}

#[derive(Component)]
struct Rain;
#[derive(Component)]
struct Bolt;
/// The weather drawn by `trade_wind_weather.wesl`.
#[derive(Component, Clone, Copy)]
enum Weather {
    /// Haze, rain, murk and night: over the whole view.
    Veil,
    /// The tower of cloud over the high island.
    Tower,
    Squall,
    /// The cloud seen from above.
    CloudSea,
}

/// What `trade_wind_weather.wesl` draws on the inside of a box (see the shader for each field).
#[derive(Asset, TypePath, bevy::render::render_resource::AsBindGroup, Clone)]
pub struct WeatherMaterial {
    #[uniform(0)]
    kind: Vec4,
    #[uniform(1)]
    place: Vec4,
    #[uniform(2)]
    extent: Vec4,
    #[uniform(3)]
    origin: Vec4,
    #[uniform(4)]
    haze: Vec4,
    /// The land's shape, coarse ([`tahiti::Dem::coarse_heights`]), and the map rectangle it
    /// covers: what the caps of cloud sit on.
    #[uniform(5)]
    ground_rect: Vec4,
    #[texture(6)]
    #[sampler(7)]
    ground: Handle<Image>,
    /// The cumulus' cube of billows (`crate::cloud_detail`).
    #[texture(8, dimension = "3d")]
    #[sampler(9)]
    detail: Handle<Image>,
    /// The tower's shape (`crate::cumulus::tower_volume`).
    #[texture(10, dimension = "3d")]
    #[sampler(11)]
    tower: Handle<Image>,
    /// The sea of cloud's shape (`crate::cumulus::sea_volume`) and the noise its heads are cut with.
    #[texture(12, dimension = "3d")]
    #[sampler(13)]
    sea: Handle<Image>,
    #[texture(14, dimension = "3d")]
    #[sampler(15)]
    puffs: Handle<Image>,
    /// What the story cuts into it ([`Cut`]): a canyon's way, two points to a vector; its half width,
    /// depths, 1; where the cloud ends and the way out.
    #[uniform(16)]
    carve: [Vec4; 6],
    /// Later in the blended pass the higher this is: the veil over the world, then the things
    /// that haze themselves.
    order: f32,
}

impl Material for WeatherMaterial {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_weather.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn depth_bias(&self) -> f32 {
        self.order
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        // The inside of the box, whatever stands in front of it: the shader stops at the
        // prepass's depth itself
        descriptor.primitive.cull_mode = Some(bevy::render::render_resource::Face::Front);
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(bevy::render::render_resource::CompareFunction::Always);
        }
        Ok(())
    }
}

/// The forest, the plants and the grass lean in the chapter's own wind (design section 4: one
/// wind that everything reads): its gusts travel downwind across the canopy, so up a windward
/// slope they ripple uphill, over the ridge lift. Changed only when the wind turns or freshens
/// (a change rewrites every swaying plant); the bench's wind back when the journey is left.
fn canopy_wind(j: Res<Journey>, flight: Res<Flight>, mut wind: ResMut<bevy::pbr::experimental::meshlet::MeshletWind>, mut base: Local<Option<bevy::pbr::experimental::meshlet::MeshletWind>>) {
    let bench = *base.get_or_insert(*wind);
    let want = if flight.active == Some(Mode::Journey) && j.env.wind_to.length_squared() > 0.5 {
        let strength = bench.strength * (j.env.wind_speed / 9.0).clamp(0.35, 1.8);
        bevy::pbr::experimental::meshlet::MeshletWind { direction: j.env.wind_to.normalize(), strength }
    } else {
        bench
    };
    if wind.direction.normalize_or_zero().dot(want.direction.normalize_or_zero()) < 0.995 || (wind.strength - want.strength).abs() > 0.08 * bench.strength.max(0.1) {
        *wind = want;
    }
}

/// The journey's perches on the ground (ledge, summit, branches, roost: not the canoe's) kept
/// clear of ferns and stones (`props::KEEP_CLEAR`): the summit's perch was inside a fern.
fn keep_perches_clear(spots: Res<PerchSpots>, mut last: Local<Vec<Vec3>>) {
    if !spots.is_changed() {
        return;
    }
    let mut now: Vec<Vec3> = spots.0.iter().filter(|s| s.id >= PERCH_ROOST && s.id != life::PERCH_LOG).map(|s| Vec3::new(s.at.x, s.at.z, 3.5)).collect();
    now.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    if *last != now {
        if let Ok(mut clear) = crate::props::KEEP_CLEAR.lock() {
            *clear = now.clone();
        }
        crate::props::KEEP_CLEAR_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
        *last = now;
    }
}

/// The hour's sun, the weather's air and the story's clouds, brought to the world.
fn weather(
    mut commands: Commands,
    time: Res<Time>,
    mut j: ResMut<Journey>,
    origin: Res<MapOrigin>,
    mut config: ResMut<crate::Config>,
    mut lights: Query<(&mut Transform, &mut DirectionalLight), Without<Camera3d>>,
    mut cameras: Query<(Entity, &Transform, Option<&DistanceFog>, Option<&mut bevy::camera::Exposure>, Option<&mut bevy::pbr::AtmosphereSettings>), With<Camera3d>>,
    mut bake: ResMut<tahiti::SunBake>,
    mut refresh: ResMut<crate::sky_light::SkyLightRefresh>,
    mut clouds: ResMut<Assets<crate::CloudMaterial>>,
    (mut meshes, mut materials, mut weathers): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>, ResMut<Assets<WeatherMaterial>>),
    mut skies: Query<(&Weather, &mut Transform, &mut Visibility, &MeshMaterial3d<WeatherMaterial>), (Without<Camera3d>, Without<DirectionalLight>)>,
    mut bolts: Query<(&mut Transform, &mut Visibility), (With<Bolt>, Without<Camera3d>, Without<DirectionalLight>, Without<Weather>)>,
    (mut lit_for, mut made, mut shown, mut struck, mut base_ev, mut ground, mut day_light): (Local<Option<(Vec3, f32)>>, Local<bool>, Local<[f32; 3]>, Local<(Vec3, u32)>, Local<Option<f32>>, Local<Option<(Handle<Image>, Vec4)>>, Local<Option<Color>>),
    (island, mut images, mut hidden_under, mut fill, mut seeing): (
        Option<Res<tahiti::Island>>,
        ResMut<Assets<Image>>,
        ResMut<tahiti::CloudFloor>,
        ResMut<GlobalAmbientLight>,
        ResMut<crate::cumulus::Seeing>,
    ),
) {
    let dt = time.delta_secs().min(0.05);
    let Ok((camera, eye, fog_now, exposure, air)) = cameras.single_mut() else {
        return;
    };
    let eye = *eye;
    // The sky eases to what the story asks
    let k = 1.0 - (-0.7 * dt * j.speed).exp();
    let want = j.sky;
    let now = &mut j.sky_now;
    // (visibility by its logarithm: from 140 km to 300 m is three decades)
    now.visibility = (now.visibility.ln() + (want.visibility.ln() - now.visibility.ln()) * k).exp();
    now.fog = now.fog.lerp(want.fog, k);
    now.cover += (want.cover - now.cover) * k;
    now.cloud_base += (want.cloud_base - now.cloud_base) * k;
    now.dark += (want.dark - now.dark) * k;
    now.rain += (want.rain - now.rain) * k;
    now.sun += (want.sun - now.sun) * k;
    now.tower = want.tower;
    now.floor = want.floor;
    now.cut = want.cut;
    now.wall = want.wall;
    now.row = want.row;
    now.foam = want.foam;
    let sky = *now;
    seeing.0 = sky.visibility;
    j.lightning = (j.lightning - dt * 2.2).max(0.0);
    let flash = j.lightning * j.lightning;

    // (how the world was, for when the journey is left)
    if !*made {
        if let Some((t, sun)) = lights.iter().next() {
            let cover = clouds.iter().next().map_or(1.0, |(_, m)| m.params.x);
            commands.insert_resource(Before { sun: *t, illuminance: sun.illuminance, cover, cloud_base: config.cloud_base });
        }
    }
    // The sun
    let (towards, light) = sun_at(j.clock);
    for (mut t, mut sun) in &mut lights {
        if flash > 0.01 {
            // (lightning: a hard cold light from the side where the bolt stands. From overhead and at
            // half the sun's strength, as it was, a flash was a moment of day)
            let from = j.strike.map_or((struck.0 + Vec3::Y * 900.0 - eye.translation).normalize_or(Vec3::Y), |s| s.1);
            *t = Transform::default().looking_to(-from, Vec3::Y);
            sun.illuminance = light_consts::lux::RAW_SUNLIGHT * 0.28 * flash;
            // (colder than the sun, whose own colour comes back with the dark)
            day_light.get_or_insert(sun.color);
            sun.color = Color::srgb(0.66, 0.80, 1.0);
        } else {
            // (by night the light is the sky's own, from overhead: a sun under the horizon
            // laid a red road on the sea)
            // (in the storm too, by day: what light there is comes down through the cloud, and gives a
            // white bird a back and a belly against murk of her own grey)
            let overhead = Vec3::new(0.25, 0.9, -0.3).normalize();
            let storm = sky.rain > 0.35 && sky.sun < 0.25;
            let from = if light > 0.0 && !storm { towards.with_y(towards.y.max(0.012)).normalize() } else { overhead };
            *t = Transform::default().looking_to(-from, Vec3::Y);
            // (what comes down through a storm's cloud is cold)
            if storm {
                day_light.get_or_insert(sun.color);
                sun.color = Color::srgb(0.80, 0.90, 1.0);
            } else if let Some(colour) = day_light.take() {
                sun.color = colour;
            }
            // (never quite none: a night at sea has the sky's own glow, enough to tell the
            // bird from the water)
            // (nor by day in the murk, which has a light of its own: a spot of gold lay on the storm's sea)
            let least = if storm { 0.006 + 0.034 * light * (1.0 - 0.8 * sky.dark) } else if light > 0.3 && sky.sun < 0.1 { 0.0008 } else { 0.006 };
            sun.illuminance = light_consts::lux::RAW_SUNLIGHT * (light * (1.0 - 0.88 * sky.dark) * sky.sun).max(least);
        }
    }
    // The bakes and the sky's light follow it, a few degrees at a time
    // (in every chapter and in free flight: where they kept the bench's sunset, the low sun's
    // long mountain shadows lay dark over ground the high sun lit, and the grass, lit by the
    // sun itself, stood out bright green against it)
    if light > 0.0 {
        bake.wanted = Some(towards.with_y(towards.y.max(0.03)).normalize());
    }
    // (and when the weather takes the sun's light or gives it back: the sky's own went on as it was, and
    // the storm's sea and bird were blue under a black cloud)
    let strength = (light * (1.0 - 0.88 * sky.dark) * sky.sun).max(0.006);
    let moved = lit_for.is_none_or(|(l, s)| l.dot(towards) < 0.994 || (strength / s).ln().abs() > 0.16);
    if moved {
        *lit_for = Some((towards, strength));
        refresh.0 = true;
    }
    // The cumulus layer
    let towards_cloud = towards.with_y(towards.y.max(0.03)).normalize();
    if (config.cloud_base - sky.cloud_base).abs() > 1.0 {
        config.cloud_base = sky.cloud_base;
    }
    let ids: Vec<_> = clouds.ids().collect();
    for id in ids {
        let Some(material) = clouds.get(id) else { continue };
        let row = sky.row.map_or(Vec4::ZERO, |(a, b)| Vec4::new(a.x, a.y, b.x, b.y));
        if material.row != row {
            if let Some(mut material) = clouds.get_mut(id) {
                material.row = row;
            }
        }
        let Some(material) = clouds.get(id) else { continue };
        if (material.params.x - sky.cover).abs() > 0.004 || material.sun.truncate().dot(towards_cloud) < 0.9995 || (material.slab.x - sky.cloud_base).abs() > 1.0 {
            if let Some(mut material) = clouds.get_mut(id) {
                material.params.x = sky.cover;
                material.sun = towards_cloud.extend(material.sun.w);
                material.slab.x = sky.cloud_base;
                // (trade-wind cumulus: a few hundred metres deep. Deeper, the largest of them
                // stood in the sky like pale mountains)
                material.slab.y = config.cloud_thickness.min(env_or("CLOUD_DEPTH", 880.0));
            }
        }
    }
    // Haze, rain, cloud and night: the atmosphere's own air is far too clear over a hundred
    // kilometres of tropical sea (Tahiti stood sharp on the horizon from west of Maiao). A veil
    // drawn over the whole view hides what is far by how far it is, the sea and the sky with
    // the land. Its colour is the horizon's: pale blue by day, warm and dim about a low sun
    let low = 1.0 - ((towards.y - 0.05) / 0.3).clamp(0.0, 1.0);
    let dim = ((0.2 + 0.8 * light) * (1.0 - 0.8 * sky.dark) * (1.0 - 0.45 * low)).max(0.09);
    // (the haze of a clear evening takes the low sun's colour; a valley's mist, in its shade, the sky's)
    let clear_air = super::smoothstep(9.6, 11.0, sky.visibility.max(1.0).ln());
    let colour = sky.fog.lerp(Vec3::new(0.62, 0.52, 0.45), 0.4 * low * (1.0 - sky.dark) * (0.25 + 0.75 * clear_air)) * dim;
    if fog_now.is_some() {
        commands.entity(camera).remove::<DistanceFog>();
    }
    j.veil = colour;
    // (`JOURNEY_FLASH=seconds`: lightning that often, to look at it)
    let often = env_or("JOURNEY_FLASH", 0.0_f32);
    if often > 0.0 && (time.elapsed_secs() / often).floor() != ((time.elapsed_secs() - dt) / often).floor() {
        j.lightning = 1.0;
        j.strikes += 1;
    }
    if !*made {
        *made = true;
        // The veil, the tower over the high island, the squall and the sea of cloud: each
        // marched in `trade_wind_weather.wesl` on the inside of a box
        let cube = meshes.add(Cuboid::from_length(2.0));
        // (no land yet: flat; the island's shape comes once it is loaded)
        let flat = images.add(Image::new_fill(
            bevy::render::render_resource::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            bevy::render::render_resource::TextureDimension::D2,
            &[0],
            bevy::render::render_resource::TextureFormat::R8Unorm,
            bevy::asset::RenderAssetUsages::RENDER_WORLD,
        ));
        let detail = clouds.iter().next().map(|(_, m)| m.detail.clone()).unwrap_or_else(|| images.add(crate::cloud_detail()));
        let tower = images.add(crate::cumulus::tower_volume());
        let (sea, puffs) = (images.add(crate::cumulus::sea_volume()), images.add(crate::cumulus::puffs()));
        for (k, what) in [Weather::Veil, Weather::Tower, Weather::Squall, Weather::CloudSea].into_iter().enumerate() {
            let material = weathers.add(WeatherMaterial {
                kind: Vec4::new([3.0, 0.0, 1.0, 2.0][k], 0.0, 0.0, 0.0),
                place: Vec4::new(2000.0, 1.0, 1.0, 0.0),
                extent: Vec4::ONE,
                origin: Vec4::ZERO,
                haze: Vec4::new(0.6, 0.7, 0.8, 100_000.0),
                ground_rect: Vec4::new(0.0, 0.0, 1.0, 1.0),
                ground: flat.clone(),
                detail: detail.clone(),
                tower: tower.clone(),
                sea: sea.clone(),
                puffs: puffs.clone(),
                carve: [Vec4::ZERO; 6],
                order: (k + 1) as f32 * 1.0e6,
            });
            commands.spawn((what, Mesh3d(cube.clone()), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Hidden, bevy::light::NotShadowCaster, bevy::camera::visibility::NoFrustumCulling));
        }
        // A bolt of lightning, shown for a blink where it strikes: the stroke, and the branches that
        // did not reach the sea; each a thread of light with a soft glow about it
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut colours: Vec<[f32; 4]> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut seed = 77u32;
        let mut chance = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        // (the way it takes: halved over and over, each half's middle pushed aside by a share of its
        // length, so that it is as crooked in the small as in the large)
        let mut path = |from: Vec3, to: Vec3, levels: u32| {
            let mut way = vec![from, to];
            for level in 0..levels {
                let push = if level < 2 { 0.11 } else { 0.17 };
                way = way
                    .windows(2)
                    .flat_map(|w| {
                        let span = w[0].distance(w[1]) * push * 2.0;
                        [w[0], (w[0] + w[1]) * 0.5 + Vec3::new(chance() - 0.5, (chance() - 0.5) * 0.4, chance() - 0.5) * span]
                    })
                    .chain([to])
                    .collect();
            }
            way
        };
        let mut draw = |way: &[Vec3], width: f32, light: f32, dies: bool| {
            let n = way.len() - 1;
            for (i, w) in way.windows(2).enumerate() {
                let fade = |k: usize| if dies { light * (1.0 - k as f32 / n as f32).powf(0.8) } else { light };
                let (f0, f1) = (fade(i), fade(i + 1));
                // (two ribbons crossed, so that there is one to see from any side; the thread and its glow)
                for (across, (wide, strength)) in [Vec3::X, Vec3::Z].into_iter().flat_map(|a| [(width, 1.0), (width * 16.0, 0.045)].map(|g| (a, g))) {
                    let base = positions.len() as u32;
                    // (the thread is full to its edges; the glow dies away from it)
                    const ACROSS: [(f32, f32); 7] = [(-1.0, 0.0), (-0.55, 0.10), (-0.22, 0.42), (0.0, 1.0), (0.22, 0.42), (0.55, 0.10), (1.0, 0.0)];
                    for (p, f) in [(w[0], f0), (w[1], f1)] {
                        for (side, a) in ACROSS {
                            positions.push((p + across * (side * wide)).to_array());
                            let a = if strength == 1.0 { 1.0 } else { a };
                            colours.push([1.0, 1.0, 1.0, a * strength * f]);
                        }
                    }
                    for s in 0..6 {
                        indices.extend([base + s, base + s + 1, base + s + 7, base + s + 1, base + s + 8, base + s + 7]);
                    }
                }
            }
        };
        // (in a unit box: a kilometre or three tall when shown)
        let stroke = path(Vec3::new(0.07, 1.0, 0.03), Vec3::ZERO, 7);
        draw(&stroke, 0.00055, 1.0, false);
        for k in 0..11usize {
            let from = stroke[14 + k * 9];
            let turn = k as f32 * 2.4 + 0.7;
            let long = [0.30, 0.16, 0.24, 0.11, 0.27, 0.13, 0.20, 0.10, 0.15, 0.08, 0.10][k] * from.y.max(0.3);
            let to = from + Vec3::new(turn.cos() * 0.62, -0.78, turn.sin() * 0.62) * long;
            let branch = path(from, to.with_y(to.y.max(0.02)), 5);
            draw(&branch, 0.00042, 0.6, true);
            if k % 2 == 0 {
                let from = branch[14];
                let twig = path(from, from + Vec3::new((turn + 1.1).cos() * 0.7, -0.6, (turn + 1.1).sin() * 0.7) * long * 0.45, 4);
                draw(&twig, 0.0003, 0.35, true);
            }
        }
        let count = positions.len();
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; count]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        mesh.insert_indices(bevy::mesh::Indices::U32(indices));
        commands.spawn((
            Bolt,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(StandardMaterial {
                // (far brighter than white: an unlit material shows its colour alone, and the bolt was
                // a grey line)
                base_color: Color::linear_rgb(14.0, 17.0, 26.0),
                unlit: true,
                cull_mode: None,
                double_sided: true,
                fog_enabled: false,
                alpha_mode: AlphaMode::Blend,
                depth_bias: 6.0e6,
                ..default()
            })),
            Transform::IDENTITY,
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            bevy::camera::visibility::NoFrustumCulling,
        ));
    }
    let now_s = time.elapsed_secs();
    let eye_map = origin.map(eye.translation);
    // What is there eases in and out
    let ease = |now: &mut f32, on: bool| {
        *now = (*now + if on { dt / 3.0 } else { -dt / 2.0 }).clamp(0.0, 1.0);
        *now
    };
    let tower_on = ease(&mut shown[0], sky.tower);
    let squall_on = ease(&mut shown[1], sky.wall.is_some());
    let sea_on = ease(&mut shown[2], sky.floor.is_some());
    // Once above the sea of cloud and it is whole, the forest under its hollows is not drawn
    let centre = j.places.as_ref().map_or(Vec2::ZERO, |p| p.tahiti_top.xz());
    // (but where it is open: in the canyon, and from its edge on)
    let under = sky.floor.filter(|top| sea_on >= 1.0 && (sky.cut.is_some() || eye_map.y > cloud_floor(*top, centre, eye_map.xz()).0)).map(|top| (top, centre, sky.cut));
    hidden_under.set_if_neq(tahiti::CloudFloor(under));
    // A sunlit sea of cloud lights what stands above it from below, as snow does: the summits'
    // shaded sides, which see nothing else, were black
    let bright = if under.is_some() { 11_000.0 * towards.y.max(0.0).sqrt() * (1.0 - 0.8 * sky.dark) } else { 0.0 };
    // And murk that takes the sun's light gives its own, the same from every side: the grey of it is
    // what a grey day's sea mirrors and what lights a white bird (with the sun's light gone the sky's,
    // which is made from it, went too, and she was black over black water under a bright sky)
    // (only where there is murk: under a cloud in clear air it is the sky's light that is left)
    let thick = 1.0 - super::smoothstep(9.2, 10.8, sky.visibility.max(1.0).ln());
    let murk = (1.0 - sky.sun * (1.0 - 0.88 * sky.dark)).clamp(0.0, 1.0) * thick;
    let seen = exposure.as_ref().map_or(1e-4, |e| e.exposure()).max(1e-9);
    let glow = colour.max_element().max(1e-4);
    let grey = murk * 0.85 * glow / seen;
    let (bright, tint) = if grey > bright { (grey, colour / glow) } else { (bright, Vec3::new(1.0, 0.93, 0.89)) };
    if (fill.brightness - bright).abs() > 5.0 {
        fill.color = Color::linear_rgb(tint.x, tint.y, tint.z);
        fill.brightness += (bright - fill.brightness) * (1.0 - (-1.5 * dt).exp());
    }
    // The physical air's haze over the land stops growing past a distance: on the clear days
    // of the design (chapters 2 and 3: "you can see 40 km", Tahiti green across the channel)
    // nearer than on the hazy ones, where 14 km of it turned Tahiti into a blue ghost from
    // Moorea. (Further off, the veil fades the world into the horizon by the sky's visibility)
    if let Some(mut air) = air {
        let clear = ((sky.visibility / 110_000.0).ln() / (240_000.0_f32 / 110_000.0).ln()).clamp(0.0, 1.0);
        let reach = env_or("AERIAL_MAX", 14_000.0) * (1.0 - 0.6 * clear);
        if (air.aerial_view_lut_max_distance - reach).abs() > 50.0 {
            air.aerial_view_lut_max_distance = reach;
        }
    }
    // The eye stops down over the bright floor of cloud (and the sky above it deepens), as a
    // camera does: the design's "exposure carries each chapter"
    if let Some(mut exposure) = exposure {
        let base = *base_ev.get_or_insert(exposure.ev100);
        let over = sky.floor.map_or(0.0, |top| {
            let (_, mean) = cloud_floor(top, j.places.as_ref().map_or(Vec2::ZERO, |p| p.tahiti_top.xz()), eye_map.xz());
            ((eye_map.y - mean + 50.0) / 150.0).clamp(0.0, 1.0)
        });
        // (and opens up as the sun gets low, as an eye does: the grey dawn of chapter 5 on its
        // ledge, in the mountains' shadow, was black; the night less, for its lightning)
        let low_sun = 1.0 - ((towards.y - 0.02) / 0.23).clamp(0.0, 1.0);
        let night = if towards.y < -0.06 { 0.45 } else { 1.0 };
        let want = base + 0.35 * over * sea_on - 1.6 * low_sun * night;
        exposure.ev100 += (want - exposure.ev100) * (1.0 - (-1.5 * dt).exp());
    }
    // (close weather is the same all the way up; fair-weather haze lies low over the sea)
    let closed = 1.0 - ((sky.visibility - 600.0) / 4400.0).clamp(0.0, 1.0);
    let scale_height = 1800.0 + 100_000.0 * closed * closed;
    let haze = colour.extend(sky.visibility);
    let map_origin = Vec4::new(origin.offset.x, origin.offset.y, 0.0, 0.0);
    let tower_at = j.places.as_ref().map_or(Vec3::ZERO, |p| p.tahiti_top);
    // The land's shape for the caps, once the island is there (made once: eight cells a texel)
    if ground.is_none() {
        if let Some(island) = island.as_ref() {
            let (image, rect) = island.dem.coarse_heights(8);
            *ground = Some((images.add(image), rect));
        }
    }
    for (what, mut t, mut visible, material) in &mut skies {
        // (`WEATHER_OFF=bits`, to tell one from another: 1 the veil, 2 the tower, 4 the squall,
        // 8 the sea of cloud)
        if env_or("WEATHER_OFF", 0u32) & (1 << (*what as u32)) != 0 {
            *visible = Visibility::Hidden;
            continue;
        }
        let Some(mut m) = weathers.get_mut(&material.0) else { continue };
        m.origin = map_origin;
        m.haze = haze;
        if let Some((image, rect)) = ground.as_ref() {
            if m.ground != *image {
                m.ground = image.clone();
                m.ground_rect = *rect;
            }
        }
        m.kind.z = flash;
        match what {
            Weather::Veil => {
                *visible = Visibility::Inherited;
                m.kind.y = 1.0;
                let wind = j.env.wind_to * j.env.wind_speed;
                m.place = Vec4::new(scale_height, sky.rain, wind.x, wind.y);
                let bolt = origin.map(struck.0);
                m.extent = Vec4::new(sky.dark, bolt.x, bolt.z, 1500.0);
                t.translation = eye.translation;
                t.scale = Vec3::splat(20_000.0);
            }
            Weather::Tower => {
                *visible = if tower_on > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
                // (seen from a hundred kilometres out it is the sign to steer by: a bank of cloud
                // over the mountains and two great heads above it, its foot in the haze
                // (`grow_tower.py`). From Moorea and nearer it is what the island wears on a fair
                // day: a cap of cumulus on its summits, a few kilometres high)
                let cap = 1.0 - ((eye_map.xz().distance(tower_at.xz()) - 45_000.0) / 25_000.0).clamp(0.0, 1.0);
                let base = sky.cloud_base.clamp(900.0, 1400.0) + 150.0 * (1.0 - cap);
                let top = base + 14_100.0;
                let (radius, lean) = (8500.0, Vec2::new(-780.0, 390.0));
                m.kind.y = tower_on;
                m.place = Vec4::new(tower_at.x, tower_at.z, base, if cap >= 1.0 { 3800.0 } else { top });
                m.extent = Vec4::new(radius, lean.x, lean.y, cap);
                let reach = radius * 2.0;
                // (the box the shader is drawn on holds the cap too, whose base is the height the
                // air condenses at, whatever the layer's)
                let (low, high) = (base.min(1400.0) - 60.0, if cap >= 1.0 { 6100.0 } else { top });
                t.translation = origin.render(Vec3::new(tower_at.x + lean.x * 0.5, (low + high) * 0.5, tower_at.z + lean.y * 0.5));
                t.scale = Vec3::new(reach, (high - low) * 0.5, reach);
            }
            Weather::Squall => {
                *visible = if squall_on > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
                if let Some((at, dir)) = sky.wall {
                    let (top, depth, half) = (3400.0, 14_000.0, 60_000.0);
                    // (its length kept abreast of the eye)
                    let side = Vec2::new(-dir.y, dir.x);
                    let foot = at + side * (eye_map.xz() - at).dot(side);
                    m.kind.y = squall_on;
                    m.place = Vec4::new(foot.x, foot.y, dir.x, dir.y);
                    m.extent = Vec4::new(top, depth, half, 0.0);
                    let centre = foot + dir * (1900.0 - depth) * 0.5;
                    t.translation = origin.render(Vec3::new(centre.x, top * 0.5, centre.y));
                    t.rotation = Quat::from_mat3(&Mat3::from_cols(Vec3::new(dir.y, 0.0, -dir.x), Vec3::Y, Vec3::new(dir.x, 0.0, dir.y)));
                    t.scale = Vec3::new(half, top * 0.5, (1900.0 + depth) * 0.5);
                }
            }
            Weather::CloudSea => {
                let top = sky.floor.unwrap_or(FLOOR_TOP);
                let (_, mean) = cloud_floor(top, tower_at.xz(), eye_map.xz());
                let above = eye_map.y > mean - FLOOR_RELIEF || sky.cut.is_some();
                m.carve = sky.cut.map_or([Vec4::ZERO; 6], |c| {
                    let two = |k: usize| Vec4::new(c.way[k].x, c.way[k].y, c.way[k + 1].x, c.way[k + 1].y);
                    [two(0), two(2), two(4), two(6), Vec4::new(c.width, c.depth.x, c.depth.y, 1.0), Vec4::new(c.edge.x, c.edge.y, c.out.x, c.out.y)]
                });
                *visible = if sea_on > 0.0 && above { Visibility::Inherited } else { Visibility::Hidden };
                m.kind.y = sea_on;
                m.place = Vec4::new(top, FLOOR_RELIEF, tower_at.x, tower_at.z);
                m.extent = Vec4::new(FLOOR_DROP, FLOOR_RADIUS, 0.0, 0.0);
                t.translation = eye.translation;
                t.scale = Vec3::splat(15_000.0);
            }
        }
    }
    // The bolt: where the flash struck, for as long as the flash
    if j.strikes != struck.1 {
        struck.1 = j.strikes;
        // (ahead and to one side, a different place each time)
        let turn = (now_s * 7.31).sin() * 0.5;
        let ahead = (Quat::from_rotation_y(turn) * *eye.forward()).with_y(0.0).normalize_or(Vec3::X);
        struck.0 = (eye.translation + ahead * (sky.visibility * 0.8).clamp(300.0, 6000.0)).with_y(origin.render(Vec3::ZERO).y);
    }
    if let Some((at, _)) = j.strike {
        struck.0 = origin.render(at);
    }
    for (mut t, mut visible) in &mut bolts {
        // (it flickers: two return strokes in the quarter second it lasts)
        let lit = j.lightning > 0.45 && (j.lightning * 9.0).fract() > 0.25;
        *visible = if lit { Visibility::Inherited } else { Visibility::Hidden };
        t.translation = struck.0;
        let tall = (sky.visibility * 2.2).clamp(900.0, 3200.0);
        t.scale = Vec3::splat(tall);
    }
}

/// The rain's sound and the thunder's (`sounds::Storm`), set by [`rain`].
#[derive(Resource)]
struct StormSound {
    rain: crate::sounds::Shared,
    thunder: crate::sounds::Shared,
    claps: f32,
}

fn storm_sound(mut commands: Commands, mut storms: ResMut<Assets<crate::sounds::Storm>>) {
    let rain = crate::sounds::Shared::new(0.0);
    let thunder = crate::sounds::Shared::new(0.0);
    // (endless: played once, not looped, see `sounds`)
    commands.spawn((AudioPlayer(storms.add(crate::sounds::Storm { rain: rain.clone(), thunder: thunder.clone() })), PlaybackSettings::ONCE));
    commands.insert_resource(StormSound { rain, thunder, claps: 0.0 });
}

/// The sea goes with the wind: the journey's storm and squall raise it, its calm morning
/// lays it flat, and every other mode has the trade wind's sea. The wind moves slowly to
/// where the chapter has it (a sea does not change in a second), and the spectra are remade
/// as it goes.
fn sea_state(
    time: Res<Time>,
    j: Res<Journey>,
    flight: Res<Flight>,
    mut cascades: Query<(&bevy_fft::prelude::OceanCascade, &mut bevy_fft::prelude::OceanSimSettings)>,
    mut now: Local<Option<f32>>,
) {
    let fair = env_or("OCEAN_WIND", tahiti::SEA_WIND);
    let wanted = if flight.active == Some(Mode::Journey) {
        // (the air's wind, with the squall's rain worth a few metres a second more of it)
        (fair + (j.env.wind_speed - 9.0) * 0.9 + 3.0 * j.env.rain).clamp(4.0, 19.0)
    } else {
        fair
    };
    let wind = now.get_or_insert(fair);
    let step = 0.5 * time.delta_secs().min(0.05) * if j.fade > 0.9 { 40.0 } else { 1.0 };
    *wind += (wanted - *wind).clamp(-step, step);
    let swell = env_or("OCEAN_SWELL_WIND", tahiti::SWELL_WIND) + (*wind - fair) * 0.6;
    for (cascade, mut settings) in &mut cascades {
        let speed = if cascade.index == 0 { swell } else { *wind };
        if (settings.wind_speed - speed).abs() > 0.08 {
            settings.wind_speed = speed;
        }
    }
}

/// Sets of waves at the reef passes (design section 12: "a bad line makes it wait outside for
/// the next set of waves"; section 16: "the reef passes have a calm setting with longer gaps
/// between waves"). From Te Pari to the lagoon the reef's surf comes in sets: a dozen seconds
/// of heavy breaking, then a lull. The rhythm is kept here, read by the pass's beat (the
/// canoe goes in only in a lull) and given to the sea's shader (`map_origin.z`, the set; `w`
/// 1 while there are sets).
fn pass_sets(
    time: Res<Time>,
    flight: Res<Flight>,
    settings: Res<super::GameSettings>,
    mut j: ResMut<Journey>,
    mut oceans: ResMut<Assets<tahiti::OceanMaterial>>,
    hero: Option<Res<super::wave::HeroWave>>,
    mut shown: Local<f32>,
) {
    let on = flight.active == Some(Mode::Journey) && j.chapter == 6 && (3..=5).contains(&j.beat);
    let wanted = if on {
        j.set_clock += time.delta_secs().min(0.05) * j.speed.max(1.0);
        // (calm: the same sets, twice as far apart)
        let period = if settings.calm_passes { 100.0 } else { 50.0 };
        let into = j.set_clock % period;
        // (three waves building, breaking, dying: about 14 s of a set)
        let set = super::smoothstep(0.0, 3.0, into) * (1.0 - super::smoothstep(11.0, 16.0, into));
        // (the wave that is there to see, where it is)
        let set = hero.as_ref().and_then(|h| h.breaking()).unwrap_or(set);
        j.sets = set;
        set
    } else {
        j.set_clock = 0.0;
        j.sets = -1.0;
        -1.0
    };
    if (wanted - *shown).abs() < 0.01 {
        return;
    }
    *shown = wanted;
    let ids: Vec<_> = oceans.ids().collect();
    for id in ids {
        if let Some(mut m) = oceans.get_mut(id) {
            (m.origin.z, m.origin.w) = if wanted < 0.0 { (0.0, 0.0) } else { (wanted, 1.0) };
        }
    }
}

/// The swell kept current and given to the water's shader: its phase run on, its height
/// eased to what the chapter has (higher in the storm, low where the story is not at sea),
/// its heading the wind's (changed only behind a fade: a train that swung round on screen
/// would jump under the bird).
fn swell_state(
    time: Res<Time>,
    j: Res<Journey>,
    flight: Res<Flight>,
    origin: Res<MapOrigin>,
    mut swell: ResMut<airs::Swell>,
    surfaces: Query<&MeshMaterial3d<bevy_fft::prelude::WaterSurfaceMaterial>, With<bevy_fft::prelude::WaterSurfaceTag>>,
    mut materials: ResMut<Assets<bevy_fft::prelude::WaterSurfaceMaterial>>,
    cameras: Query<&Transform, With<Camera3d>>,
    (mut eye_was, mut going): (Local<Option<Vec2>>, Local<Vec2>),
) {
    use std::f32::consts::TAU;
    let dt = time.delta_secs().min(0.05);
    let journey = flight.active == Some(Mode::Journey);
    if journey {
        swell.amplitude_to = env_or("SWELL", if j.env.waves { 1.1 + 0.4 * j.env.rain } else { 0.4 });
        if j.fade > 0.9 && j.env.wind_to.length_squared() > 0.5 {
            swell.to = j.env.wind_to.normalize();
        }
    } else {
        // (low: from the air one train of it drew the whole sea as corduroy)
        swell.amplitude_to = env_or("SWELL", 0.15);
    }
    let rate = if j.fade > 0.9 { 10.0 } else { 0.15 };
    swell.amplitude += (swell.amplitude_to - swell.amplitude).clamp(-rate * dt, rate * dt);
    if let Ok(eye) = cameras.single() {
        swell.eye = origin.map(eye.translation).xz();
    }
    // How fast the eye goes over the sea, evened out: what is finer than the way it goes in a frame is no shape
    // any more but a flicker (`WaterSurfaceUniform::passing`). (Put somewhere else, it has not gone there)
    let gone = eye_was.replace(swell.eye).map_or(Vec2::ZERO, |was| swell.eye - was);
    if time.delta_secs() > 1e-4 {
        let speed = gone / time.delta_secs();
        if speed.length() < 300.0 {
            *going = going.lerp(speed, 1.0 - (-6.0 * dt).exp());
        }
    }
    // (`SEA_FRAME`: how long a frame is taken to last, seconds; `SEA_SPARKS`, `SEA_SUN`: how much the sun's road
    // sparkles and how bright it gets)
    static ROAD: std::sync::LazyLock<[f32; 3]> = std::sync::LazyLock::new(|| [env_or("SEA_FRAME", 0.036), env_or("SEA_SPARKS", 1.0), env_or("SEA_SUN", 1.0)]);
    let passing = (*going * ROAD[0]).extend(ROAD[1]).extend(ROAD[2]);
    swell.phase = (swell.phase - swell.k() * swell.speed * dt).rem_euclid(TAU);
    swell.group = (swell.group - 0.011 * swell.speed * 0.5 * dt).rem_euclid(TAU);
    // The waves breaking on the reefs: small, with the swell (`REEF_WAVES=amplitude`)
    swell.reef_amplitude = env_or("REEF_WAVES", 0.35 + 0.55 * if journey { swell.amplitude } else { 0.8 });
    swell.reef_phase = (swell.reef_phase + swell.reef_k() * airs::REEF_WAVE_SPEED * dt).rem_euclid(TAU);
    swell.reef_sets = (swell.reef_sets - 0.09 * dt).rem_euclid(TAU);
    for surface in &surfaces {
        if let Some(mut material) = materials.get_mut(&surface.0) {
            let settings = &mut material.extension.settings;
            settings.swell = Vec4::new(swell.to.x, swell.to.y, swell.amplitude, swell.k());
            settings.swell_phase = Vec4::new(swell.phase, origin.offset.x, origin.offset.y, swell.group);
            settings.reef_wave = Vec4::new(swell.reef_phase, swell.reef_amplitude, swell.reef_k(), swell.reef_sets);
            let foam = if journey { j.sky_now.foam.map_or(Vec4::ZERO, |(a, b)| Vec4::new(a.x, a.y, b.x, b.y)) } else { Vec4::ZERO };
            if settings.foam_line != foam {
                settings.foam_line = foam;
            }
            // (the squall: its crests break, and their foam is blown out along the wind)
            let gale = if journey { j.sky_now.rain * ((j.env.wind_speed - 8.0) / 5.0).clamp(0.0, 1.0) } else { 0.0 };
            let way = j.env.wind_to.normalize_or(Vec2::X);
            settings.gale = Vec4::new(way.x, way.y, gale, 0.0);
            settings.passing = passing;
        }
    }
}

/// The journey's music (`sounds::Score`): its controls, kept current by [`score_state`].
#[derive(Resource)]
struct ScoreSound(crate::sounds::Score);

fn score_setup(mut commands: Commands, mut scores: ResMut<Assets<crate::sounds::Score>>) {
    let score = crate::sounds::Score::default();
    commands.spawn((AudioPlayer(scores.add(score.clone())), PlaybackSettings::ONCE));
    commands.insert_resource(ScoreSound(score));
}

/// What the music follows (design section 17): the chain of crests, the air's rise, the
/// canoe's nearness, the flock's size, each call, and what the story asks (the theme, the
/// strings, silence).
fn score_state(
    screen: Res<State<Screen>>,
    flight: Res<Flight>,
    settings: Res<super::GameSettings>,
    controls: Res<Controls>,
    j: Res<Journey>,
    life: Res<Life>,
    air: Res<Air>,
    origin: Res<MapOrigin>,
    score: Res<ScoreSound>,
    birds: Query<(&Bird, &Transform)>,
    mut calls: Local<f32>,
) {
    let s = &score.0;
    let on = *screen.get() == Screen::Playing && flight.active == Some(Mode::Journey);
    s.volume.set(if on && settings.music > 0 { settings.music_level as f32 / 10.0 } else { 0.0 });
    let Ok((bird, t)) = birds.single() else {
        return;
    };
    if !on {
        return;
    }
    // (a chapter's colour is set behind its fade, never under a tune)
    if j.fade > 0.9 {
        s.chapter.set(j.chapter as f32);
    }
    let flying = matches!(bird.perch, Perch::Flying);
    s.surf.set(if flying { air.chain as f32 } else { 0.0 });
    s.lift.set(if flying && bird.flapping < 0.3 { air.lift.clamp(0.0, 6.0) } else { 0.0 });
    // (inside cloud: nothing to see by, in no rain)
    s.cloud.set(((1.0 - j.sky_now.visibility / 500.0) * (1.0 - j.sky_now.rain)).clamp(0.0, 1.0));
    let here = origin.map(t.translation);
    let canoe = life.canoe.position().distance(here);
    s.pulse.set(if life.canoe.shown { (1.0 / (1.0 + (canoe / 180.0).powi(2))).clamp(0.0, 1.0) } else { 0.0 });
    s.flock.set(life.flock as f32);
    if controls.call {
        *calls += 1.0;
        s.call.set(*calls);
    }
    s.theme.set(j.theme);
    s.swell.set(j.swells as f32);
    s.dive.set(j.dive);
    s.silence.set(if j.silence || j.fade > 0.5 { 1.0 } else { 0.0 });
}

/// The wind made visible (`trade_wind_wind.wesl`): spray off the swell's crests and streaks
/// in the air, every one a particle placed on the GPU.
#[derive(Asset, TypePath, bevy::render::render_resource::AsBindGroup, Clone)]
pub struct WindMaterial {
    /// Where the streaks run (x, z), the wind's speed, how much it has been asked.
    #[uniform(0)]
    wind: Vec4,
    #[uniform(1)]
    swell: Vec4,
    #[uniform(2)]
    swell_phase: Vec4,
    /// The spray's light, and how much spray there is.
    #[uniform(3)]
    light: Vec4,
    /// The sea's height as drawn, the swell's speed, how much the streaks show unasked; w: 1
    /// when the lift streaks are asked for (`GameSettings::aid_lift`), 0.5 for the mist drawn
    /// up the slopes where the air rises (what shows the lift unaided), 0 neither.
    #[uniform(4)]
    more: Vec4,
    /// The air's rise about the bird, m/s, on an 8 by 8 grid (row by row, four to a vector):
    /// at the bird's height for the lift streaks, a little above the ground for the mist.
    #[uniform(5)]
    lift: [Vec4; 16],
    /// The grid's middle (render x, the bird's height, render z) and the size of a cell.
    #[uniform(6)]
    lift_grid: Vec4,
    /// The ground's height (render y) in each of the grid's cells, the sea's where there is no
    /// land.
    #[uniform(7)]
    ground: [Vec4; 16],
    /// The mist's colour.
    #[uniform(8)]
    mist: Vec4,
}

/// The lift streaks' grid: cells a side, metres a cell (and a cell of the mist's, which is
/// read from further off).
const LIFT_CELLS: usize = 8;
const LIFT_CELL: f32 = 22.0;
const MIST_CELL: f32 = 55.0;

impl Material for WindMaterial {
    fn vertex_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_wind.wesl".into()
    }
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_wind.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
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

#[derive(Component)]
struct WindShown;

/// How many particles the wind is shown with (`WIND_PARTICLES`; the design asks whether the
/// machine holds 100 000: measured, it does, but a fifth of that reads as well).
fn wind_particles() -> usize {
    env_or("WIND_PARTICLES", 20_000usize)
}

/// The wind kept visible: its particles' mesh made once, then what they follow kept current.
/// Asking the wind (the look button held) thickens it for a few seconds and its streaks run
/// to where the story is going; after a minute flown the wrong way a gust does the same
/// unasked. In the squall and inside cloud it shows nothing.
fn wind_shown(
    mut commands: Commands,
    time: Res<Time>,
    mut j: ResMut<Journey>,
    flight: Res<Flight>,
    controls: Res<Controls>,
    origin: Res<MapOrigin>,
    swell: Res<airs::Swell>,
    mut air: ResMut<Air>,
    cameras: Query<&Transform, With<Camera3d>>,
    birds: Query<(&Bird, &Transform), Without<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut winds: ResMut<Assets<WindMaterial>>,
    mut shown: Query<(&mut Visibility, &mut Transform, &MeshMaterial3d<WindMaterial>), (With<WindShown>, Without<Camera3d>, Without<Bird>)>,
    mut made: Local<bool>,
    (settings, island): (Res<super::GameSettings>, Option<Res<tahiti::Island>>),
) {
    let (Ok(eye), Ok((bird, b))) = (cameras.single(), birds.single()) else {
        return;
    };
    if !*made {
        *made = true;
        // Each particle a quad: its four corners carry its seed (the position), which kind it
        // is and where it is in its life (the first texture coordinates), and which corner
        // (the second)
        let mut rng = 0x2F6E_2B1u32;
        let mut rand = move || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 8) as f32 / (1u32 << 24) as f32
        };
        let (mut positions, mut kinds, mut corners, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for n in 0..wind_particles() as u32 {
            let seed = [rand(), rand(), rand()];
            let kind = [rand(), rand()];
            for corner in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
                positions.push(seed);
                kinds.push(kind);
                corners.push(corner);
            }
            let k = n * 4;
            indices.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
        }
        let count = positions.len();
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, kinds);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, corners);
        mesh.insert_indices(bevy::mesh::Indices::U32(indices));
        let material = winds.add(WindMaterial { wind: Vec4::ZERO, swell: Vec4::ZERO, swell_phase: Vec4::ZERO, light: Vec4::ONE, more: Vec4::ZERO, lift: [Vec4::ZERO; 16], lift_grid: Vec4::ZERO, ground: [Vec4::ZERO; 16], mist: Vec4::ONE });
        commands.spawn((WindShown, Mesh3d(meshes.add(mesh)), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Hidden, bevy::light::NotShadowCaster, bevy::camera::visibility::NoFrustumCulling));
    }
    let dt = time.delta_secs().min(0.05);
    let journey = flight.active == Some(Mode::Journey) && j.fade < 0.9;
    // Where the story is going, from the bird
    let here = origin.map(b.translation);
    let to_goal = (j.objective.at - here).xz();
    // (in chapter 4 there is no way to show: asked, the wind shows only where it blows)
    let aimless = j.chapter == 4;
    let way = if aimless { j.env.wind_to.normalize_or(swell.to) } else if journey && to_goal.length() > 30.0 { to_goal.normalize() } else { swell.to };
    // Asked, or a gust unasked after a minute flown away from the goal
    let flying = matches!(bird.perch, Perch::Flying);
    let heading = b.forward().xz().normalize_or(way);
    if journey && flying && !aimless && to_goal.length() > 400.0 && heading.dot(way) < 0.25 {
        j.astray += dt;
    } else {
        j.astray = (j.astray - 4.0 * dt).max(0.0);
    }
    let gust = j.astray > 60.0;
    if j.astray > 65.0 {
        j.astray = 0.0;
    }
    // (taken away in the squall and inside cloud)
    let blind = j.sky_now.rain > 0.5 || j.sky_now.visibility < 500.0;
    let want = if journey && (controls.goal || gust) && !blind { 1.0 } else { 0.0 };
    j.asked += (want - j.asked).clamp(-dt / 3.5, dt / 0.5);
    air.asked = j.asked;
    let sea = origin.render(Vec3::ZERO).y;
    for (mut visible, mut t, material) in &mut shown {
        *visible = if flight.active.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        t.translation = eye.translation;
        if let Some(mut m) = winds.get_mut(&material.0) {
            let speed = if journey { j.env.wind_speed.max(4.0) } else { 9.0 };
            m.wind = Vec4::new(way.x, way.y, speed, j.asked);
            m.swell = Vec4::new(swell.to.x, swell.to.y, swell.amplitude, swell.k());
            m.swell_phase = Vec4::new(swell.phase, origin.offset.x, origin.offset.y, swell.group);
            // (spray off the breaking peaks: the library's now, `afloat::weather`; this drew it as
            // clusters of dots in rows. `WIND_SPRAY=1`: that, to compare)
            let spray = ((speed - 3.0) / 6.0).clamp(0.0, 1.3) * ((swell.amplitude - 0.3) / 0.6).clamp(0.0, 1.0) * env_or("WIND_SPRAY", 0.0_f32);
            let light = if journey { j.veil * 1.6 + Vec3::splat(0.4 * (1.0 - 0.85 * j.sky_now.dark)) } else { Vec3::splat(1.6) };
            m.light = light.extend(spray);
            // (the colour of the air it is, a little lighter)
            m.mist = (j.veil * 1.3 + Vec3::splat(0.05 * (1.0 - j.sky_now.dark))).extend(0.0);
            // The lift streaks (an aid, design section 16: "soft streaks where the air rises"):
            // the air's rise sampled about the bird, on a grid fixed to the map so it does not
            // swim as she flies
            let lift_on = journey && settings.aid_lift && !blind;
            // Unaided, the lift is read from real things (design sections 4 and 15): mist drawn
            // up the slopes where the air rises over them, spray blown up the falls; seen when
            // the bird is within a couple of hundred metres of the ground
            let dem = island.as_ref().map(|i| &*i.dem);
            let ground_below = dem.map_or(-1.0, |d| d.ground(here.x, here.z));
            // (`MIST=0`: none, to compare)
            let mist_on = journey && !lift_on && !blind && ground_below > 2.0 && here.y - ground_below < 450.0 && env_or("MIST", 1u8) != 0;
            if lift_on || mist_on {
                let dem = dem.unwrap();
                let half = LIFT_CELLS as f32 * 0.5;
                let cell = if lift_on { LIFT_CELL } else { MIST_CELL };
                let snap = (here.xz() / cell).round() * cell;
                for row in 0..LIFT_CELLS {
                    for col in 0..LIFT_CELLS {
                        let at = snap + (Vec2::new(col as f32, row as f32) + 0.5 - half) * cell;
                        let g = dem.ground(at.x, at.y);
                        let n = row * LIFT_CELLS + col;
                        m.ground[n / 4][n % 4] = origin.render(Vec3::new(at.x, g.max(0.0), at.y)).y;
                        let height = if lift_on { here.y } else { g.max(0.0) + 25.0 };
                        let rise = if !lift_on && g < 2.0 { 0.0 } else { airs::lift_at(Some(dem), &j.env, Vec3::new(at.x, height, at.y)).max(0.0) };
                        m.lift[n / 4][n % 4] = rise;
                    }
                }
                let middle = origin.render(Vec3::new(snap.x, here.y, snap.y));
                m.lift_grid = Vec4::new(middle.x, b.translation.y, middle.z, cell);
            }
            // (the streaks, faint unasked, are the story's, which they point the way of: in free flight
            // they were scratches on the picture)
            m.more = Vec4::new(sea, swell.speed, if blind || !journey { 0.0 } else { 0.022 }, if lift_on { 1.0 } else if mist_on { 0.5 } else { 0.0 });
        }
    }
}

/// The call seen (design section 16): a soft ring of disturbed air about the bird, opening
/// for half a second and gone.
#[derive(Component)]
struct CallRing {
    age: f32,
    material: Handle<StandardMaterial>,
}

fn call_ring(
    mut commands: Commands,
    time: Res<Time>,
    controls: Res<Controls>,
    flight: Res<Flight>,
    birds: Query<&Transform, (With<Bird>, Without<CallRing>)>,
    cameras: Query<&Transform, (With<Camera3d>, Without<CallRing>, Without<Bird>)>,
    mut rings: Query<(Entity, &mut CallRing, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut shape: Local<Option<Handle<Mesh>>>,
) {
    let (Ok(bird), Ok(eye)) = (birds.single(), cameras.single()) else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    if controls.call && flight.active == Some(Mode::Journey) {
        let mesh = shape.get_or_insert_with(|| meshes.add(Torus { minor_radius: 0.012, major_radius: 1.0 }.mesh().minor_resolution(6).major_resolution(48))).clone();
        let material = materials.add(StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, 0.0), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
        commands.spawn((CallRing { age: 0.0, material: material.clone() }, Mesh3d(mesh), MeshMaterial3d(material), Transform::from_translation(bird.translation), bevy::light::NotShadowCaster));
    }
    for (entity, mut ring, mut t) in &mut rings {
        ring.age += dt;
        let k = ring.age / 0.55;
        if k >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        // (about the bird, facing the eye, as a ripple spreading in the air between them)
        t.translation = bird.translation;
        t.look_to(eye.translation - bird.translation, Vec3::Y);
        t.rotate_local_x(std::f32::consts::FRAC_PI_2);
        t.scale = Vec3::splat(0.6 + 3.4 * (1.0 - (1.0 - k) * (1.0 - k)));
        if let Some(mut m) = materials.get_mut(&ring.material) {
            m.base_color = Color::srgba(1.0, 1.0, 1.0, 0.5 * (k * 6.0).min(1.0) * (1.0 - k));
        }
    }
}

/// The world's sounds (`sounds::Scene`, `sounds::Shot`): the levels the game keeps current,
/// and the sounds that happen once, ready to play.
#[derive(Resource)]
struct WorldSound {
    scene: crate::sounds::Scene,
    /// Splashes from a fish's to a whale's.
    splash: [Handle<crate::sounds::Shot>; 4],
    blow: Handle<crate::sounds::Shot>,
    conch: Handle<crate::sounds::Shot>,
    reply: [Handle<crate::sounds::Shot>; 3],
    chime: Handle<crate::sounds::Shot>,
    /// When a small splash, a reply and the conch were last heard, and when the conch is due
    /// (it answers a call a moment after it).
    last: [f32; 3],
    conch_due: Option<(f32, f32)>,
}

fn world_sound_setup(mut commands: Commands, mut scenes: ResMut<Assets<crate::sounds::Scene>>, mut shots: ResMut<Assets<crate::sounds::Shot>>) {
    use crate::sounds::{Scene, Shot, ShotKind};
    use bevy::audio::Decodable as _;
    let scene = Scene::default();
    commands.spawn((AudioPlayer(scenes.add(scene.clone())), PlaybackSettings::ONCE));
    commands.insert_resource(crate::sounds::SceneLevels(scene.clone()));
    let mut shot = |kind, size| shots.add(Shot { kind, size });
    let sound = WorldSound {
        scene,
        splash: [0.03, 0.2, 0.6, 1.0].map(|size| shot(ShotKind::Splash, size)),
        blow: shot(ShotKind::Blow, 1.0),
        conch: shot(ShotKind::Conch, 1.0),
        reply: [0.9, 1.04, 1.17].map(|size| shot(ShotKind::Reply, size)),
        chime: shot(ShotKind::Chime, 1.0),
        last: [-10.0; 3],
        conch_due: None,
    };
    // `MUSIC_DUMP=dir`: each of the world's sounds alone, written as a WAV (to check levels
    // and look at their spectra, since nothing here can listen)
    if let Ok(dir) = std::env::var("MUSIC_DUMP") {
        let solo = |set: &dyn Fn(&Scene)| {
            let s = Scene::default();
            s.volume.set(1.0);
            set(&s);
            s
        };
        let all: [(&str, Scene); 11] = [
            ("sea", solo(&|s| s.sea.set(1.0))),
            ("surf", solo(&|s| s.surf.set(1.0))),
            ("skim", solo(&|s| s.skim.set(1.0))),
            ("forest", solo(&|s| s.forest.set(1.0))),
            ("falls", solo(&|s| s.falls.set(1.0))),
            ("colony", solo(&|s| s.colony.set(1.0))),
            ("whale", solo(&|s| s.whale.set(1.0))),
            ("dolphin", solo(&|s| s.dolphin.set(1.0))),
            ("canoe", solo(&|s| s.canoe.set(1.0))),
            ("village", solo(&|s| s.village.set(1.0))),
            ("flap", solo(&|s| s.flap.set(1.0))),
        ];
        for (name, s) in all {
            // (the wings: a beat of 3.3 a second, stepped as the game steps it, 60 times a second)
            let beat = s.beat.clone();
            let mut n = 0u32;
            let flapping = name == "flap";
            let samples = s.decoder().inspect(move |_| {
                n += 1;
                if flapping && n % 735 == 0 {
                    beat.set(n as f32 / 44100.0 * 3.3 * std::f32::consts::TAU);
                }
            });
            crate::sounds::dump(&format!("{dir}/world_{name}.wav"), samples, 24.0);
        }
        for (name, kind, size, seconds) in [
            ("splash_fish", ShotKind::Splash, 0.03, 1.0),
            ("splash_dolphin", ShotKind::Splash, 0.2, 1.5),
            ("splash_whale", ShotKind::Splash, 1.0, 3.5),
            ("blow", ShotKind::Blow, 1.0, 1.5),
            ("conch", ShotKind::Conch, 1.0, 3.3),
            ("reply", ShotKind::Reply, 1.04, 0.8),
        ] {
            crate::sounds::dump(&format!("{dir}/shot_{name}.wav"), Shot { kind, size }.decoder().chain(std::iter::repeat(0.0)), seconds);
        }
        let storm = crate::sounds::Storm { rain: crate::sounds::Shared::new(1.0), thunder: crate::sounds::Shared::new(0.0) };
        let thunder = storm.thunder.clone();
        let mut n = 0u32;
        let samples = storm.decoder().inspect(move |_| {
            n += 1;
            if n == 44100 * 3 {
                thunder.set(1.9);
            }
        });
        crate::sounds::dump(&format!("{dir}/storm.wav"), samples, 14.0);
    }
    commands.insert_resource(sound);
}

/// What the bird hears of the world: how near the sea, the surf, the forest, falling water
/// and each kind of creature are, kept current for [`sounds::Scene`]; and the splashes, blows,
/// answering calls and the canoe's conch, played as they happen.
fn world_sound(
    mut commands: Commands,
    time: Res<Time>,
    screen: Res<State<Screen>>,
    flight: Res<Flight>,
    settings: Res<super::GameSettings>,
    j: Res<Journey>,
    mut life: ResMut<Life>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    birds: Query<(&Bird, &Transform)>,
    creatures: Query<&life::Creature>,
    mut sound: ResMut<WorldSound>,
    mut captions: ResMut<super::Captions>,
) {
    use crate::sounds::ShotKind;
    let heard = std::mem::take(&mut life.heard);
    let playing = *screen.get() == Screen::Playing && flight.active.is_some();
    let volume = if playing { settings.sfx_level as f32 / 10.0 } else { 0.0 };
    let s = &sound.scene;
    s.volume.set(volume);
    let (Some(island), Ok((bird, t)), true) = (island, birds.single(), playing) else {
        sound.conch_due = None;
        return;
    };
    let journey = flight.active == Some(Mode::Journey) && j.fade < 0.9;
    let dem = &island.dem;
    let here = origin.map(t.translation);
    let (x, z) = (here.x, here.z);
    let ground = dem.ground(x, z).max(0.0);
    let at_sea = dem.model(x, z) <= 0.5;
    let near = |d: f32, reach: f32| 1.0 / (1.0 + (d / reach) * (d / reach));
    // The sea: loud close over it, gone a few hundred metres up or inland
    let shore = if at_sea { dem.coast_distance(x, z) } else { dem.inland_distance(x, z) };
    let low = (-(here.y - 1.0).max(0.0) / 70.0).exp();
    s.sea.set(if at_sea { 0.1 + 0.9 * low } else { near(shore, 120.0) * (-(here.y - ground).max(0.0) / 120.0).exp() * 0.6 });
    // Surf: on the shore and on the reef's crest, by how hard the sea breaks there
    let reef = if at_sea { dem.reef_offset(x, z).abs() } else { 1.0e6 };
    let breaking = near(shore, 110.0).max(near(reef, 140.0));
    s.surf.set(breaking * (0.35 + 0.65 * dem.surf(x, z)) * (-(here.y - ground).max(0.0) / 260.0).exp());
    // Calm water at the shore (a lagoon's, where the sea does not break): its lapping, close
    let calm = 1.0 - dem.surf(x, z).clamp(0.0, 1.0);
    s.lapping.set(near(shore, 35.0) * calm * (-(here.y - ground).max(0.0) / 30.0).exp());
    // (the bird's own: her feet on the water, her wings; not the seaplane's)
    let flying = matches!(bird.perch, Perch::Flying) && !super::seaplane::aboard(&flight);
    s.skim.set(if flying && at_sea && here.y < 0.75 { (bird.speed / 22.0).clamp(0.3, 1.0) } else { 0.0 });
    // The forest: under and just over the trees
    let over = (here.y - ground).max(0.0);
    let mut forest = if at_sea { 0.0 } else { dem.forest_cover(x, z) * (-(over - 25.0).max(0.0) / 70.0).exp() };
    // Falling water: the nearest fall, louder the more water goes over it
    let mut falls = 0.0f32;
    for f in &dem.rivers.falls {
        let d = (f.bottom - here).length().min((f.top - here).length());
        if d < 1500.0 {
            falls = falls.max(near(d, 60.0 + f.drop.min(200.0) * 0.8));
        }
    }
    // The creatures (the journey's): seabirds, whales, dolphins, the forest's birds
    let (mut colony, mut whale, mut dolphin) = (0.0f32, 0.0f32, 0.0f32);
    let mut canoe = 0.0;
    let mut village = 0.0;
    if journey {
        for c in &creatures {
            let d = c.at.distance(here);
            match c.kind {
                Kind::Pile(_) | Kind::Passing | Kind::Frigate | Kind::Leaving => colony += near(d, 55.0) * 0.3,
                Kind::Wild | Kind::Rising => colony += near(d, 70.0) * 0.5,
                Kind::Flock => colony += near(d, 25.0) * 0.04,
                Kind::Whale | Kind::Calf => whale = whale.max(near(d, 420.0)),
                Kind::Dolphin(_) => dolphin = dolphin.max(near(d, 60.0)),
                Kind::ForestBird => forest = forest.max(near(d, 120.0)),
                _ => {}
            }
        }
        if life.canoe.shown {
            canoe = near(life.canoe.position().distance(here), 28.0);
        }
        if let Some(p) = j.places.as_ref() {
            falls = falls.max(near(p.falls.distance(here), 320.0));
            // (the epilogue's years: the hamlet under the tree is heard while it stands)
            if j.chapter == 7 && (1..=5).contains(&j.beat) {
                village = near(p.village.distance(here), 160.0).max(0.4);
            }
        }
    }
    s.forest.set(forest);
    s.falls.set(falls);
    s.colony.set(colony.min(1.0));
    // (whales are heard best low over the water they sing in)
    s.whale.set(whale * (0.35 + 0.65 * low));
    s.dolphin.set(dolphin);
    s.canoe.set(canoe);
    s.village.set(village);
    s.flap.set(if flying { bird.flapping.clamp(0.0, 1.0) } else { 0.0 });
    s.beat.set(bird.flap_phase);
    // What happened: each heard by how big it is and how far
    let now = time.elapsed_secs();
    let play = |commands: &mut Commands, handle: &Handle<crate::sounds::Shot>, level: f32| {
        if level * volume > 0.02 {
            commands.spawn((AudioPlayer(handle.clone()), PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear((level * volume).min(1.0)))));
        }
    };
    let mut played = 0;
    // (free flight hears only the calls of the birds that come out to meet her: `visitors.rs`)
    let free = flight.active == Some(Mode::Free);
    for (kind, size, at) in heard {
        if played >= 3 {
            break;
        }
        if !journey && !(free && kind == ShotKind::Reply) {
            continue;
        }
        let d = at.distance(here);
        match kind {
            ShotKind::Splash => {
                if size < 0.1 && now - sound.last[0] < 0.25 {
                    continue;
                }
                if size < 0.1 {
                    sound.last[0] = now;
                }
                let which = if size < 0.1 { 0 } else if size < 0.4 { 1 } else if size < 0.8 { 2 } else { 3 };
                play(&mut commands, &sound.splash[which], near(d, 18.0 + 420.0 * size) * (0.45 + 0.55 * size));
                played += 1;
            }
            ShotKind::Blow => {
                play(&mut commands, &sound.blow, near(d, 220.0) * (0.5 + 0.5 * size));
                played += 1;
            }
            ShotKind::Reply => {
                if now - sound.last[1] > 0.35 {
                    sound.last[1] = now;
                    play(&mut commands, &sound.reply[((size - 0.9) / 0.3 * 2.99).clamp(0.0, 2.0) as usize], near(d, 140.0).max(0.3));
                    played += 1;
                    // (its visual twin: a caption, and a tick at the screen's edge toward it)
                    captions.push(if journey { "ANSWER" } else { "CALL" }, Some(origin.render(at)));
                }
            }
            ShotKind::Chime => {
                play(&mut commands, &sound.chime, 0.8);
                played += 1;
            }
            ShotKind::Conch => {
                // (the crew answer a call with the conch, a breath after it, and not every time)
                if now - sound.last[2] > 16.0 && sound.conch_due.is_none() {
                    sound.conch_due = Some((now + 1.3, near(d, 170.0).max(0.25)));
                    captions.push("CONCH", Some(origin.render(at)));
                }
            }
        }
    }
    if let Some((due, level)) = sound.conch_due
        && now >= due
    {
        sound.conch_due = None;
        sound.last[2] = now;
        play(&mut commands, &sound.conch, level);
    }
}

/// The rain, every drop a particle moved on the GPU (`trade_wind_rain.wesl`).
#[derive(Asset, TypePath, bevy::render::render_resource::AsBindGroup, Clone)]
pub struct RainMaterial {
    /// How hard it rains (0 to 1), the sea's height as drawn, seconds a drop is seen for.
    #[uniform(0)]
    params: Vec4,
    /// The wind (x, z) and how hard its gusts sweep the rain about (w).
    #[uniform(1)]
    wind: Vec4,
    #[uniform(2)]
    eye_velocity: Vec4,
    /// The light a drop gives back, and how much it hides.
    #[uniform(3)]
    glow: Vec4,
}

impl Material for RainMaterial {
    fn vertex_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_rain.wesl".into()
    }
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_rain.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    // (drawn after the veil, which would hide it with what is behind it)
    fn depth_bias(&self) -> f32 {
        5.0e6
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

/// How many drops fall at the rain's heaviest.
const RAIN_DROPS: usize = 18000;

/// The rain: its drops' mesh made once, then its weather kept current; splashes where it
/// meets the sea near the eye; and its sound and the thunder's.
fn rain(
    mut commands: Commands,
    time: Res<Time>,
    j: Res<Journey>,
    origin: Res<MapOrigin>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut rains: ResMut<Assets<RainMaterial>>,
    mut entities: Query<(&mut Visibility, &mut Transform, &MeshMaterial3d<RainMaterial>), (With<Rain>, Without<Camera3d>)>,
    (mut spray, level, swell): (super::afloat::Spray, Res<super::afloat::SeaLevel>, Res<airs::Swell>),
    mut state: Local<(bool, Vec3, f32)>,
    mut sound: ResMut<StormSound>,
    settings: Res<super::GameSettings>,
    flight: Res<Flight>,
) {
    let Ok(eye) = cameras.single() else {
        return;
    };
    // Heard: the rain by how hard it falls, a clap for each flash (nearer in thicker weather)
    let on = if flight.active == Some(Mode::Journey) { settings.sfx_level as f32 / 10.0 } else { 0.0 };
    sound.rain.set(j.sky_now.rain.clamp(0.0, 1.0) * on);
    if j.strikes as f32 != sound.claps && on > 0.0 {
        sound.claps = j.strikes as f32;
        let near = (1.0 - (j.sky_now.visibility / 4000.0).min(0.7)) * on.min(0.99);
        sound.thunder.set(sound.claps + near.clamp(0.05, 0.99));
    }
    let dt = time.delta_secs().min(0.05);
    let (made, last_eye, carry) = &mut *state;
    if !*made {
        *made = true;
        // Each drop a spindle of six points: its head, a ring of four a third of the way
        // back, its tail. All six carry the drop's place in its box (the position), its size
        // and fall (the first texture coordinates) and which point of it they are (the second)
        let mut rng = 0x51ED_270Bu32;
        let mut rand = move || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 8) as f32 / (1u32 << 24) as f32
        };
        let (mut positions, mut sizes, mut parts, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for n in 0..RAIN_DROPS as u32 {
            let place = [rand(), rand(), rand()];
            // (2 to 6 mm across, the drops of a tropical downpour and a little over; the big ones fall faster)
            let large = rand().powi(2);
            let size = 0.0012 + 0.0016 * large;
            let fall = 6.5 + 3.5 * large + rand();
            for part in [[0.0, 0.0], [0.3, 0.0], [0.3, 0.25], [0.3, 0.5], [0.3, 0.75], [1.0, 0.0]] {
                positions.push(place);
                sizes.push([size * 100.0, fall / 12.0]);
                parts.push(part);
            }
            let b = n * 6;
            for k in 0..4 {
                let (r0, r1) = (b + 1 + k, b + 1 + (k + 1) % 4);
                indices.extend([b, r1, r0, b + 5, r0, r1]);
            }
        }
        let count = positions.len();
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, sizes);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, parts);
        mesh.insert_indices(bevy::mesh::Indices::U32(indices));
        let material = rains.add(RainMaterial { params: Vec4::new(0.0, 0.0, 0.02, 0.0), wind: Vec4::ZERO, eye_velocity: Vec4::ZERO, glow: Vec4::ONE });
        commands.spawn((Rain, Mesh3d(meshes.add(mesh)), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Hidden, bevy::light::NotShadowCaster, bevy::camera::visibility::NoFrustumCulling));
        *last_eye = eye.translation;
    }
    let heavy = j.sky_now.rain.clamp(0.0, 1.0);
    let falling = heavy > 0.03;
    // (how the eye moved: a drop is drawn out along its path as the eye sees it)
    let eye_velocity = if dt > 0.0 { ((eye.translation - *last_eye) / dt).clamp_length_max(70.0) } else { Vec3::ZERO };
    *last_eye = eye.translation;
    let sea = origin.render(Vec3::ZERO).y;
    let flash = j.lightning * j.lightning;
    for (mut visible, mut t, material) in &mut entities {
        *visible = if falling { Visibility::Inherited } else { Visibility::Hidden };
        // (kept by the eye, so it is sorted with what is near)
        t.translation = eye.translation;
        if falling && let Some(mut m) = rains.get_mut(&material.0) {
            let wind = j.env.wind_to * j.env.wind_speed * 0.55;
            m.params = Vec4::new(heavy, sea + 0.05, 0.016, 0.0);
            m.wind = Vec4::new(wind.x, 0.0, wind.y, 1.2 + 0.35 * j.env.gusts);
            m.eye_velocity = eye_velocity.extend(0.0);
            // A little lighter than the murk they fall through, or they are not seen at
            // all; lightning shows every drop for an instant
            // (not much lighter: a thin bright line gets a dark rim from the sharpening that
            // follows)
            let glow = (j.veil + Vec3::new(0.6, 0.7, 1.0) * flash * 0.45) * 2.2 + Vec3::splat(0.03);
            m.glow = glow.extend(0.8);
        }
    }
    // Where it meets the sea near the eye: small crowns of spray, the nearer the eye the more
    if falling && eye.translation.y - sea < 30.0 {
        *carry += dt * 900.0 * heavy;
        while *carry > 1.0 {
            *carry -= 1.0;
            let (a, r) = (spray.random() * std::f32::consts::TAU, 1.0 + 22.0 * spray.random().powf(1.3));
            let at = Vec3::new(eye.translation.x + a.cos() * r, 0.0, eye.translation.z + a.sin() * r);
            let top = level.height(&swell, None, origin.map(at).xz());
            let up = 0.7 + 0.9 * spray.random();
            spray.burst(at.with_y(sea + top + 0.01), 0.02, 3, Vec3::Y * up, 0.5, 0.009, 0.28);
        }
    }
}

#[derive(Component)]
struct Fade;
#[derive(Component)]
struct Card;
#[derive(Component)]
struct Prompt;
#[derive(Component)]
struct Title;
#[derive(Component)]
struct CreditLine;
/// A faint shade in the bottom left corner behind the chapter's card, shown with it: the card
/// stood in the sun's path on the sea and could hardly be read.
#[derive(Component)]
struct CardShade;
/// A faint band of shade across the middle behind the title and the credits, shown with them
/// (the credits stood on the epilogue's bright grass).
#[derive(Component)]
struct BandShade;

fn band_shade(alpha: f32) -> BackgroundGradient {
    let dark = |a: f32| Color::srgba(0.0, 0.012, 0.035, a * alpha);
    BackgroundGradient(vec![bevy::ui::LinearGradient::new(bevy::ui::LinearGradient::TO_BOTTOM, vec![
        bevy::ui::ColorStop::new(dark(0.0), Val::Percent(0.0)),
        bevy::ui::ColorStop::new(dark(0.4), Val::Percent(50.0)),
        bevy::ui::ColorStop::new(dark(0.0), Val::Percent(100.0)),
    ])
    .into()])
}

fn card_shade(alpha: f32) -> BackgroundGradient {
    let dark = |a: f32| Color::srgba(0.0, 0.012, 0.035, a * alpha);
    BackgroundGradient(vec![bevy::ui::LinearGradient::new(bevy::ui::LinearGradient::TO_TOP_RIGHT, vec![
        bevy::ui::ColorStop::new(dark(0.55), Val::Percent(0.0)),
        bevy::ui::ColorStop::new(dark(0.3), Val::Percent(35.0)),
        bevy::ui::ColorStop::new(dark(0.0), Val::Percent(75.0)),
    ])
    .into()])
}

/// The fade between chapters, the chapter's card (bottom left, four seconds), first-use prompts
/// (bottom centre, three seconds) and the title. Nothing else is ever on the screen, unless an
/// aid is asked for (`interface.rs`).
fn interface(
    mut commands: Commands,
    time: Res<Time>,
    mut j: ResMut<Journey>,
    font: Res<super::interface::UiFont>,
    settings: Res<super::GameSettings>,
    bindings: Res<super::interface::Bindings>,
    controls: Res<Controls>,
    mut idle: Local<f32>,
    roots: Query<(), With<Fade>>,
    mut fades: Query<&mut BackgroundColor, With<Fade>>,
    mut cards: Query<(&mut Text, &mut TextColor, &mut TextShadow), (With<Card>, Without<Prompt>, Without<Title>)>,
    mut prompts: Query<(&mut Text, &mut TextColor, &mut TextShadow), (With<Prompt>, Without<Card>, Without<Title>)>,
    mut titles: Query<(&mut Text, &mut TextColor, &mut TextShadow), (With<Title>, Without<Card>, Without<Prompt>)>,
    mut credit_lines: Query<(&mut Text, &mut TextColor, &mut TextShadow), (With<CreditLine>, Without<Title>, Without<Card>, Without<Prompt>)>,
    mut shades: Query<&mut BackgroundGradient, (With<CardShade>, Without<BandShade>)>,
    mut bands: Query<&mut BackgroundGradient, (With<BandShade>, Without<CardShade>)>,
) {
    use super::interface::{fade, spaced, thin};
    const CARD_SECS: f32 = 4.0;
    const PROMPT_SECS: f32 = 3.0;
    let dt = time.delta_secs().min(0.05);
    if roots.is_empty() {
        commands
            .spawn((Hud, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }))
            .with_children(|h| {
                h.spawn((Fade, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::BLACK)));
                h.spawn((BandShade, Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Percent(31.0), width: Val::Percent(100.0), height: Val::Percent(26.0), ..default() }, band_shade(0.0)));
                h.spawn((CardShade, Node { position_type: PositionType::Absolute, left: Val::Px(0.0), bottom: Val::Px(0.0), width: Val::Percent(50.0), height: Val::Percent(34.0), ..default() }, card_shade(0.0)));
                h.spawn((Card, Node { position_type: PositionType::Absolute, left: Val::Percent(5.0), bottom: Val::Percent(8.0), ..default() }, Text::new(""), thin(&font, 38.0), TextColor(Color::WHITE)));
                h.spawn(Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), bottom: Val::Percent(8.0), justify_content: JustifyContent::Center, ..default() }).with_children(|p| {
                    p.spawn((Prompt, Node { margin: UiRect::left(Val::Px(28.0 * 0.2)), ..default() }, Text::new(""), thin(&font, 28.0), TextColor(Color::WHITE)));
                });
                h.spawn(Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(40.0), justify_content: JustifyContent::Center, ..default() }).with_children(|t| {
                    t.spawn((Title, Node { margin: UiRect::left(Val::Px(56.0 * 0.55)), ..default() }, Text::new(""), spaced(&font, 56.0, 0.55), TextColor(Color::WHITE)));
                });
                h.spawn(Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(42.0), justify_content: JustifyContent::Center, ..default() }).with_children(|t| {
                    t.spawn((CreditLine, Node { margin: UiRect::left(Val::Px(30.0 * 0.3)), ..default() }, Text::new(""), TextLayout::justify(Justify::Center), spaced(&font, 30.0, 0.3), TextColor(Color::WHITE)));
                });
            });
        return;
    }
    for mut colour in &mut fades {
        colour.0 = Color::srgba(0.0, 0.0, 0.0, j.fade.max(j.black).clamp(0.0, 1.0));
    }
    // (in and out over `fade` seconds)
    let ease = |left: f32, whole: f32, fade: f32| (left.min(whole - left) / fade).clamp(0.0, 1.0);
    for (mut text, mut colour, mut shadow) in &mut cards {
        match j.card.as_mut() {
            Some((words, left)) => {
                if text.0 != *words {
                    text.0 = words.clone();
                }
                *left = left.min(CARD_SECS);
                let a = ease(*left, CARD_SECS, 0.8);
                fade(&mut colour, &mut shadow, a * 0.95);
                for mut shade in &mut shades {
                    *shade = card_shade(a);
                }
                *left -= dt;
            }
            None => {
                fade(&mut colour, &mut shadow, 0.0);
                for mut shade in &mut shades {
                    if !shade.0.is_empty() {
                        *shade = BackgroundGradient(Vec::new());
                    }
                }
            }
        }
    }
    if j.card.as_ref().is_some_and(|c| c.1 <= 0.0) {
        j.card = None;
    }
    for (mut text, mut colour, mut shadow) in &mut prompts {
        match j.prompt.as_mut() {
            Some((words, left)) => {
                // (the button or key the action is on now, not the one the story names)
                let words = super::interface::prompt_words(words, &bindings, &controls);
                if text.0 != words {
                    text.0 = words;
                }
                *left = left.min(PROMPT_SECS);
                fade(&mut colour, &mut shadow, ease(*left, PROMPT_SECS, 0.4) * 0.92);
                *left -= dt;
            }
            None => fade(&mut colour, &mut shadow, 0.0),
        }
    }
    if j.prompt.as_ref().is_some_and(|p| p.1 <= 0.0) {
        j.prompt = None;
    }
    // "Prompts always on": a prompt is not kept to its first use. Eight seconds after the
    // last has gone they may all be shown again, whenever what they are for comes up
    if settings.prompts_always && j.prompt.is_none() && j.seen != 0 {
        *idle += dt;
        if *idle > 8.0 {
            j.seen = 0;
            *idle = 0.0;
        }
    } else {
        *idle = 0.0;
    }
    // (the band behind the title and the credits goes when neither is shown)
    if j.credits < 0.0 && j.title <= 0.0 {
        for mut band in &mut bands {
            if !band.0.is_empty() {
                *band = BackgroundGradient(Vec::new());
            }
        }
    }
    for (mut text, mut colour, mut shadow) in &mut credit_lines {
        if j.credits >= 0.0 {
            // One line at a time, each faded in and out
            let k = (j.credits / CREDIT_SECS) as usize;
            let line = CREDITS.get(k).map(|l| l.replace('|', "\n")).unwrap_or_default();
            if text.0 != line {
                text.0 = line;
            }
            let a = ease(j.credits % CREDIT_SECS, CREDIT_SECS, 1.2);
            fade(&mut colour, &mut shadow, a * 0.9);
            for mut band in &mut bands {
                *band = band_shade(a);
            }
        } else {
            fade(&mut colour, &mut shadow, 0.0);
        }
    }
    if j.credits >= 0.0 {
        j.credits += dt;
    }
    for (mut text, mut colour, mut shadow) in &mut titles {
        if j.title > 0.0 {
            if text.0.is_empty() {
                text.0 = "TRADE WIND".into();
            }
            let a = (j.title.min(1.5) / 1.5).min(1.0);
            fade(&mut colour, &mut shadow, a * 0.95);
            for mut band in &mut bands {
                *band = band_shade(a);
            }
            j.title -= dt;
        } else {
            fade(&mut colour, &mut shadow, 0.0);
        }
    }
}
