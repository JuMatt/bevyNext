//! The recorded sounds: loops made by `docs/trade_wind/sound_loops.py` into
//! `assets/trade_wind/audio` from public-domain field recordings, and the seaplane's radio. The
//! sea, the surf, a lagoon's lapping, the forest and the falls (in the synthesised layers'
//! place, when they are there); the seaplane's engines from outside and from the pilot's seat,
//! their pitch with the rpm; the water along its hull, a splash where it touches; its radio,
//! jazz of the 1950s, as broadcast to the cockpit's speaker or clean outside.
//!
//! Each loop is decoded once (on a thread, at the start) and played by a source of our own,
//! sample by sample, its level and pitch smoothed there: the game only says what each should
//! be. Levels are loudness (LUFS): each loop's own is in `audio/levels.json`, and the constants
//! below say where each sits in the mix (at its level 1 and the effects' slider at 10).

use super::*;
use crate::sounds::{soft, Shared, Tap};
use bevy::audio::{AudioSinkPlayback, ChannelCount, Decodable, SampleRate, Source};
use core::time::Duration;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const RATE: u32 = 44_100;

// Where each sits (LUFS): the world's at its level 1, the seaplane's at a cruise's rpm.
const SEA: f32 = -29.0;
const SURF: f32 = -24.0;
const LAPPING: f32 = -31.0;
const FOREST: f32 = -28.0;
const FALLS: f32 = -23.0;
const HULL_SLAP: f32 = -27.0;
const HULL_RUSH: f32 = -24.0;
const ENGINES_OUT: f32 = -22.0;
const ENGINES_IN: f32 = -21.0;
/// The radio with the music's slider at 10 (3 dB less at its 7): clean outside, from the
/// cockpit's speaker inside (its files are levelled to -20 and -21 LUFS by `sound_loops.py`,
/// the second of one channel, so 3 dB more from both sides). About as loud as the engines: it
/// is the seaplane's music, not a sound in the distance.
const RADIO_OUT: f32 = -19.0;
const RADIO_IN: f32 = -20.0;

/// The world's loops and the level each follows (the order of [`BedsDecoder::wanted`]).
const BEDS: [(&str, f32); 7] = [
    ("beds/sea", SEA),
    ("beds/surf", SURF),
    ("beds/lapping", LAPPING),
    ("beds/forest", FOREST),
    ("beds/falls", FALLS),
    ("plane/hull_slap", HULL_SLAP),
    ("plane/hull_rush", HULL_RUSH),
];

/// The engines' loops: heard from the pilot's seat or not, the rpm each plays true at, and the
/// rpm it is heard over (in from the first to the second, out from the third to the fourth).
const ENGINES: [(&str, bool, f32, [f32; 4]); 5] = [
    ("plane/out_idle", false, 800.0, [0.0, 0.0, 950.0, 1500.0]),
    ("plane/out_power", false, 1900.0, [950.0, 1500.0, 1.0e5, 1.0e5]),
    ("plane/in_idle", true, 700.0, [0.0, 0.0, 850.0, 1300.0]),
    ("plane/in_cruise", true, 1700.0, [850.0, 1300.0, 1950.0, 2150.0]),
    ("plane/in_power", true, 2150.0, [1950.0, 2150.0, 1.0e5, 1.0e5]),
];
pub const ENGINE_LOOPS: [&str; 5] = ["plane/out_idle", "plane/out_power", "plane/in_idle", "plane/in_cruise", "plane/in_power"];

/// The radio's tracks: Kevin MacLeod (incompetech.com), licensed under Creative Commons: By
/// Attribution 4.0 (each credited on screen as it starts).
const TRACKS: [(&str, &str); 6] = [
    ("night_in_venice", "Night in Venice"),
    ("cool_vibes", "Cool Vibes"),
    ("george_street_shuffle", "George Street Shuffle"),
    ("sidewalk_shade", "Sidewalk Shade"),
    ("vivacity", "Vivacity"),
    ("long_stroll", "Long Stroll"),
];

pub struct RecordingsPlugin;

impl Plugin for RecordingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Clips>()
            .init_resource::<Radio>()
            .add_audio_source::<Beds>()
            .add_audio_source::<Engines>()
            .add_audio_source::<RadioTrack>()
            .add_systems(Startup, decode_all)
            .add_systems(Update, (beds, splashes, radio, credit));
    }
}

// ---- The loops ----

/// A loop, decoded: interleaved samples at 44.1 kHz, `channels` to a frame.
pub struct Clip {
    channels: usize,
    data: Vec<i16>,
    /// Its loudness (LUFS).
    level: f32,
}

impl Clip {
    fn frames(&self) -> usize {
        self.data.len() / self.channels
    }
    /// Frame `i`'s two sides (a one-channel loop's right side half the loop away: the two
    /// differ, as two ears or two engines would).
    #[inline]
    fn frame(&self, i: usize) -> (f32, f32) {
        const K: f32 = 1.0 / 32768.0;
        let n = self.frames();
        let i = i % n;
        if self.channels >= 2 {
            (self.data[i * self.channels] as f32 * K, self.data[i * self.channels + 1] as f32 * K)
        } else {
            (self.data[i] as f32 * K, self.data[(i + n / 2) % n] as f32 * K)
        }
    }
    /// Between two frames, for a pitch that moves.
    #[inline]
    fn at(&self, pos: f64) -> (f32, f32) {
        let i = pos.floor();
        let f = (pos - i) as f32;
        let (a, b) = (self.frame(i as usize), self.frame(i as usize + 1));
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    }
    /// The gain that sets it at `lufs`.
    fn gain(&self, lufs: f32) -> f32 {
        10f32.powf((lufs - self.level) / 20.0)
    }
}

/// The loops, by name; empty until the thread has decoded them, and without any not there.
#[derive(Resource, Clone, Default)]
pub struct Clips(Arc<OnceLock<HashMap<&'static str, Arc<Clip>>>>);

impl Clips {
    fn get(&self, name: &str) -> Option<Arc<Clip>> {
        self.0.get().and_then(|m| m.get(name).cloned())
    }
    /// The decoding is done (whatever it found).
    pub fn decoded(&self) -> bool {
        self.0.get().is_some()
    }
    /// All of these are there.
    pub fn have(&self, names: &[&str]) -> bool {
        names.iter().all(|n| self.get(n).is_some())
    }
}

pub fn audio_folder() -> std::path::PathBuf {
    let root = std::env::var("BEVY_ASSET_ROOT").or_else(|_| std::env::var("CARGO_MANIFEST_DIR")).unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(root).join("assets/trade_wind/audio")
}

fn decode(path: &std::path::Path, level: f32) -> Option<Clip> {
    let bytes = std::fs::read(path).ok()?;
    let decoder = AudioSource { bytes: bytes.into() }.decoder();
    let channels = decoder.channels().get() as usize;
    if decoder.sample_rate().get() != RATE {
        warn!("{}: not at 44.1 kHz, left out", path.display());
        return None;
    }
    let data = decoder.map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    // (a loop of one channel is levelled as such, and played from both sides: 3 dB more)
    let level = if channels == 1 { level + 3.0 } else { level };
    Some(Clip { channels, data, level })
}

/// Decodes every loop on a thread of its own (a second or two), into [`Clips`].
fn decode_all(clips: Res<Clips>) {
    let cell = clips.0.clone();
    let names: Vec<&'static str> = BEDS.iter().map(|b| b.0).chain(ENGINE_LOOPS).collect();
    let _ = std::thread::Builder::new().name("sound loops".into()).spawn(move || {
        let began = std::time::Instant::now();
        let folder = audio_folder();
        let levels: HashMap<String, f32> =
            std::fs::read_to_string(folder.join("levels.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut map = HashMap::new();
        for name in &names {
            if let Some(clip) = decode(&folder.join(format!("{name}.ogg")), levels.get(*name).copied().unwrap_or(-20.0)) {
                map.insert(*name, Arc::new(clip));
            }
        }
        info!("Recorded sounds: {} of {} loops, decoded in {:.1} s", map.len(), names.len(), began.elapsed().as_secs_f32());
        let _ = cell.set(map);
    });
}

macro_rules! stereo_source {
    ($t:ty) => {
        impl Source for $t {
            fn current_span_len(&self) -> Option<usize> {
                None
            }
            fn channels(&self) -> ChannelCount {
                ChannelCount::new(2).unwrap()
            }
            fn sample_rate(&self) -> SampleRate {
                SampleRate::new(RATE).unwrap()
            }
            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }
    };
}

/// A loop under way: where it is, its gain now and at its level 1, the level it follows.
struct Layer {
    clip: Arc<Clip>,
    which: usize,
    pos: f64,
    gain: f32,
    full: f32,
}

// ---- The world's ----

/// The world about the player, recorded: the scene's levels (sea, surf, lapping, forest, falls
/// and its volume, set by `journey::world_sound`) and the seaplane's hull (its slap at rest, the
/// rush of water as it runs, that rush's pitch).
#[derive(Asset, TypePath, Clone)]
pub struct Beds {
    clips: Clips,
    scene: sounds::Scene,
    hull_slap: Shared,
    hull_rush: Shared,
    rush_pitch: Shared,
}

pub struct BedsDecoder {
    beds: Beds,
    layers: Vec<Layer>,
    built: bool,
    wanted: [f32; 7],
    volume: f32,
    rush_pitch: f32,
    n: u32,
    right: Option<f32>,
    tap: Tap,
}

impl Iterator for BedsDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        if !self.built {
            if !self.beds.clips.decoded() {
                self.right = Some(0.0);
                return Some(0.0);
            }
            // (each begins somewhere of its own, so their seams never come together)
            for (which, (name, lufs)) in BEDS.iter().enumerate() {
                if let Some(clip) = self.beds.clips.get(name) {
                    let pos = (which as f64 * 0.37 + 0.11).fract() * clip.frames() as f64;
                    self.layers.push(Layer { full: clip.gain(*lufs), clip, which, pos, gain: 0.0 });
                }
            }
            self.built = true;
        }
        // (the levels read every 32 frames: under a millisecond)
        if self.n % 32 == 0 {
            let s = &self.beds.scene;
            self.wanted = [s.sea.get(), s.surf.get(), s.lapping.get(), s.forest.get(), s.falls.get(), self.beds.hull_slap.get(), self.beds.hull_rush.get()];
            self.volume = s.volume.get();
        }
        self.n = self.n.wrapping_add(1);
        self.rush_pitch += (self.beds.rush_pitch.get().clamp(0.5, 2.0) - self.rush_pitch) * 0.0002;
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for layer in &mut self.layers {
            let target = self.wanted[layer.which].clamp(0.0, 1.5) * self.volume * layer.full;
            // (followed over about a quarter of a second)
            layer.gain += (target - layer.gain) * 0.0001;
            let step = if layer.which == 6 { self.rush_pitch as f64 } else { 1.0 };
            if layer.gain > 1.0e-5 {
                let (a, b) = if step == 1.0 { layer.clip.frame(layer.pos as usize) } else { layer.clip.at(layer.pos) };
                l += a * layer.gain;
                r += b * layer.gain;
            }
            layer.pos = (layer.pos + step) % layer.clip.frames() as f64;
        }
        let (l, r) = (soft(l), soft(r));
        self.tap.push(l);
        self.tap.push(r);
        self.right = Some(r);
        Some(l)
    }
}
stereo_source!(BedsDecoder);

impl Decodable for Beds {
    type Decoder = BedsDecoder;
    fn decoder(&self) -> BedsDecoder {
        BedsDecoder {
            beds: self.clone(),
            layers: Vec::new(),
            built: false,
            wanted: [0.0; 7],
            volume: 0.0,
            rush_pitch: 1.0,
            n: 0,
            right: None,
            tap: Tap::new("beds"),
        }
    }
}

/// The hull's levels, kept by [`beds`].
#[derive(Resource)]
struct Hull {
    slap: Shared,
    rush: Shared,
    pitch: Shared,
}

/// Starts the world's loops once they are decoded (the synthesised sea, surf, forest and falls
/// then fall silent), and keeps the hull's levels: water slapping it afloat, rushing past as it
/// runs (higher the faster), louder from inside it.
fn beds(
    mut commands: Commands,
    clips: Res<Clips>,
    scene: Option<Res<sounds::SceneLevels>>,
    hull: Option<Res<Hull>>,
    flight: Res<Flight>,
    plane: Res<seaplane::Plane>,
    mut sources: ResMut<Assets<Beds>>,
) {
    let Some(hull) = hull else {
        let Some(scene) = scene else { return };
        if !clips.decoded() {
            return;
        }
        let world = ["beds/sea", "beds/surf", "beds/forest", "beds/falls"];
        if clips.have(&world) {
            scene.0.recorded.set(1.0);
        }
        let (slap, rush, pitch) = (Shared::new(0.0), Shared::new(0.0), Shared::new(1.0));
        // (endless: played once, not looped, see `sounds`)
        commands.spawn((
            AudioPlayer(sources.add(Beds { clips: clips.clone(), scene: scene.0.clone(), hull_slap: slap.clone(), hull_rush: rush.clone(), rush_pitch: pitch.clone() })),
            PlaybackSettings::ONCE,
        ));
        commands.insert_resource(Hull { slap, rush, pitch });
        return;
    };
    let speed = plane.velocity.length();
    let (slap, rush) = if seaplane::aboard(&flight) && plane.on_water {
        let smooth = |a: f32, b: f32, x: f32| ((x - a) / (b - a)).clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * ((x - a) / (b - a)).clamp(0.0, 1.0));
        (0.25 + 0.75 * (1.0 - smooth(3.0, 16.0, speed)), smooth(1.5, 20.0, speed))
    } else {
        (0.0, 0.0)
    };
    let inside = if plane.cockpit { 1.15 } else { 1.0 };
    hull.slap.set(slap * inside);
    hull.rush.set(rush * inside);
    hull.pitch.set(0.85 + 0.4 * (speed / 35.0).clamp(0.0, 1.0));
}

/// The seaplane meeting the water: a splash as big as it came down hard, a smaller one as it
/// leaves it.
fn splashes(mut commands: Commands, flight: Res<Flight>, settings: Res<GameSettings>, plane: Res<seaplane::Plane>, mut shots: ResMut<Assets<sounds::Shot>>) {
    if !seaplane::aboard(&flight) {
        return;
    }
    let (size, level) = match (plane.touched, plane.lifted) {
        (Some(down), _) => ((0.55 + down / 6.0).min(1.0), (0.35 + down / 3.0).min(1.0)),
        (None, true) => (0.4, 0.3),
        _ => return,
    };
    let level = level * settings.sfx_level as f32 / 10.0 * if plane.cockpit { 0.6 } else { 1.0 };
    commands.spawn((
        AudioPlayer(shots.add(sounds::Shot { kind: sounds::ShotKind::Splash, size })),
        PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(level)),
    ));
}

// ---- The seaplane's engines ----

/// The Goose's two radials, recorded: an idling and a running loop heard from outside, an
/// idling, a cruising and a full-power one from the pilot's seat; each crossfaded in over its
/// rpm (equal power: the sum keeps its loudness), its pitch the rpm's against its own, all
/// louder with the rpm. `rpm` as the game has it, `inside` 1 from the cockpit, `volume` 0 to 1.
#[derive(Asset, TypePath, Clone)]
pub struct Engines {
    clips: Clips,
    rpm: Shared,
    inside: Shared,
    volume: Shared,
}

impl Engines {
    pub fn new(clips: &Clips, rpm: Shared, inside: Shared, volume: Shared) -> Self {
        Self { clips: clips.clone(), rpm, inside, volume }
    }
}

pub struct EnginesDecoder {
    engines: Engines,
    layers: Vec<Layer>,
    rpm: f32,
    inside: f32,
    volume: f32,
    right: Option<f32>,
    tap: Tap,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Iterator for EnginesDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        let e = &self.engines;
        self.rpm += (e.rpm.get().max(300.0) - self.rpm) * 0.0005;
        self.inside += (e.inside.get().clamp(0.0, 1.0) - self.inside) * 0.0003;
        self.volume += (e.volume.get() - self.volume) * 0.0004;
        let r = self.rpm;
        // Louder with the rpm: 9 dB from idle to full power
        let t = ((r - 650.0) / 1550.0).clamp(0.0, 1.0);
        let loud = 10f32.powf(-9.0 * (1.0 - t).powf(1.3) / 20.0) * self.volume;
        let (mut l, mut rr) = (0.0f32, 0.0f32);
        for layer in &mut self.layers {
            let (_, inside, at, [a, b, c, d]) = ENGINES[layer.which];
            let over = smoothstep(a, b, r) * (1.0 - smoothstep(c, d, r));
            let side = if inside { self.inside } else { 1.0 - self.inside };
            layer.gain += ((over * side).sqrt() * loud * layer.full - layer.gain) * 0.002;
            let pitch = (r / at).powf(0.85).clamp(0.72, 1.35) as f64;
            if layer.gain > 1.0e-5 {
                let (x, y) = layer.clip.at(layer.pos);
                // (outside, one engine's sound from both ears; inside, the two sides differ a little)
                let (x, y) = if inside { (x * 0.85 + y * 0.15, y * 0.85 + x * 0.15) } else { (x, x) };
                l += x * layer.gain;
                rr += y * layer.gain;
            }
            layer.pos = (layer.pos + pitch) % layer.clip.frames() as f64;
        }
        let (l, rr) = (soft(l), soft(rr));
        self.tap.push(l);
        self.tap.push(rr);
        self.right = Some(rr);
        Some(l)
    }
}
stereo_source!(EnginesDecoder);

impl Decodable for Engines {
    type Decoder = EnginesDecoder;
    fn decoder(&self) -> EnginesDecoder {
        let mut layers = Vec::new();
        for (which, (name, inside, _, _)) in ENGINES.iter().enumerate() {
            if let Some(clip) = self.clips.get(name) {
                let pos = (which as f64 * 0.29 + 0.07).fract() * clip.frames() as f64;
                layers.push(Layer { full: clip.gain(if *inside { ENGINES_IN } else { ENGINES_OUT }), clip, which, pos, gain: 0.0 });
            }
        }
        EnginesDecoder { engines: self.clone(), layers, rpm: self.rpm.get().max(300.0), inside: self.inside.get(), volume: 0.0, right: None, tap: Tap::new("engines") }
    }
}

// ---- The radio ----

/// A track on the radio: its clean recording and its broadcast (one channel, the AM band's 300
/// Hz to 3 kHz, a little hiss), played together, the one heard outside, the other from the
/// cockpit's speaker. Ends with the track.
#[derive(Asset, TypePath, Clone)]
pub struct RadioTrack {
    clean: AudioSource,
    broadcast: AudioSource,
    volume: Shared,
    inside: Shared,
}

pub struct RadioDecoder {
    clean: <AudioSource as Decodable>::Decoder,
    broadcast: <AudioSource as Decodable>::Decoder,
    channels: (usize, usize),
    track: RadioTrack,
    volume: f32,
    inside: f32,
    gains: (f32, f32),
    right: Option<f32>,
    tap: Tap,
}

impl Iterator for RadioDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        let l = self.clean.next()?;
        let r = if self.channels.0 >= 2 { self.clean.next().unwrap_or(l) } else { l };
        for _ in 2..self.channels.0 {
            self.clean.next();
        }
        let mut m = 0.0;
        for _ in 0..self.channels.1 {
            m += self.broadcast.next().unwrap_or(0.0);
        }
        m /= self.channels.1.max(1) as f32;
        self.volume += (self.track.volume.get() - self.volume) * 0.0002;
        self.inside += (self.track.inside.get().clamp(0.0, 1.0) - self.inside) * 0.0004;
        // (the same music both: a straight crossfade keeps it as loud)
        let (gc, gb) = ((1.0 - self.inside) * self.gains.0, self.inside * self.gains.1);
        let (l, r) = (soft((l * gc + m * gb) * self.volume), soft((r * gc + m * gb) * self.volume));
        self.tap.push(l);
        self.tap.push(r);
        self.right = Some(r);
        Some(l)
    }
}
stereo_source!(RadioDecoder);

impl Decodable for RadioTrack {
    type Decoder = RadioDecoder;
    fn decoder(&self) -> RadioDecoder {
        let clean = self.clean.decoder();
        let broadcast = self.broadcast.decoder();
        let channels = (clean.channels().get() as usize, broadcast.channels().get() as usize);
        RadioDecoder {
            clean,
            broadcast,
            channels,
            track: self.clone(),
            volume: 0.0,
            inside: self.inside.get(),
            gains: (10f32.powf((RADIO_OUT + 20.0) / 20.0), 10f32.powf((RADIO_IN + 18.0) / 20.0)),
            right: None,
            tap: Tap::new("radio"),
        }
    }
}

/// The radio: the tracks in an order of the day, the one playing, its level and whether it is
/// heard from the cockpit; the credit on screen.
#[derive(Resource)]
struct Radio {
    order: Vec<usize>,
    next: usize,
    volume: Shared,
    inside: Shared,
    /// Seconds since the radio was last wanted (a track left playing is let go after a moment).
    unwanted: f32,
    /// The files are not there: it stays off.
    missing: bool,
}

impl Default for Radio {
    fn default() -> Self {
        // (a shuffle from the clock: a different first track each session)
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7) | 1;
        let mut order: Vec<usize> = (0..TRACKS.len()).collect();
        for k in (1..order.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            order.swap(k, seed as usize % (k + 1));
        }
        Self { order, next: 0, volume: Shared::new(0.0), inside: Shared::new(0.0), unwanted: 0.0, missing: false }
    }
}

#[derive(Component)]
struct RadioPlaying;

/// The credit for the track that has just begun, and its seconds on screen.
#[derive(Component)]
struct RadioCredit(f32);

/// Plays the radio while the seaplane flies (and the music is on): a track after another,
/// paused with the game, let go when the seaplane is left; each track credited on screen as it
/// begins.
fn radio(
    mut commands: Commands,
    time: Res<Time>,
    flight: Res<Flight>,
    settings: Res<GameSettings>,
    state: Res<State<Screen>>,
    plane: Res<seaplane::Plane>,
    font: Res<UiFont>,
    mut radio: ResMut<Radio>,
    mut tracks: ResMut<Assets<RadioTrack>>,
    playing: Query<(Entity, Option<&AudioSink>), With<RadioPlaying>>,
    credits: Query<Entity, With<RadioCredit>>,
) {
    let wanted = seaplane::aboard(&flight) && settings.music > 0 && !radio.missing;
    let in_play = *state.get() == Screen::Playing;
    radio.volume.set(if wanted { settings.music_level as f32 / 10.0 } else { 0.0 });
    radio.inside.set(if plane.cockpit { 1.0 } else { 0.0 });
    radio.unwanted = if wanted { 0.0 } else { radio.unwanted + time.delta_secs() };
    if let Some((e, sink)) = playing.iter().next() {
        // (paused with the game; once unwanted, faded out, then let go)
        if let Some(sink) = sink {
            if in_play && sink.is_paused() {
                sink.play();
            } else if !in_play && !sink.is_paused() {
                sink.pause();
            }
        }
        if radio.unwanted > 0.6 {
            commands.entity(e).despawn();
            for c in &credits {
                commands.entity(c).despawn();
            }
        }
        return;
    }
    if !wanted || !in_play {
        return;
    }
    // The next track
    let k = radio.order[radio.next % radio.order.len()];
    radio.next += 1;
    let (file, title) = TRACKS[k];
    let folder = audio_folder().join("radio");
    let (Ok(clean), Ok(broadcast)) = (std::fs::read(folder.join(format!("{file}_clean.ogg"))), std::fs::read(folder.join(format!("{file}_radio.ogg")))) else {
        warn!("The radio's tracks are not in {} (docs/trade_wind/sound_loops.py radio)", folder.display());
        radio.missing = true;
        return;
    };
    let track = RadioTrack {
        clean: AudioSource { bytes: clean.into() },
        broadcast: AudioSource { bytes: broadcast.into() },
        volume: radio.volume.clone(),
        inside: radio.inside.clone(),
    };
    commands.spawn((RadioPlaying, AudioPlayer(tracks.add(track)), PlaybackSettings::DESPAWN));
    for c in &credits {
        commands.entity(c).despawn();
    }
    // (not in a test's pictures)
    if std::env::var_os("SCREENSHOT").is_none() || env_or("RADIO_CREDIT", 0u8) == 1 {
        commands.spawn((
            RadioCredit(0.0),
            Node { position_type: PositionType::Absolute, left: Val::Px(26.0), bottom: Val::Px(24.0), ..default() },
            Text::new(format!("ON THE RADIO   \u{201C}{}\u{201D}   KEVIN MACLEOD  \u{B7}  INCOMPETECH.COM  \u{B7}  CC BY 4.0", title.to_uppercase())),
            interface::spaced(&font, 15.0, 0.14),
            TextColor(interface::white(0.0)),
        ));
    }
}

/// The credit fades in, stays eight seconds, and goes.
fn credit(mut commands: Commands, time: Res<Time>, mut credits: Query<(Entity, &mut RadioCredit, &mut TextColor)>) {
    for (e, mut c, mut color) in &mut credits {
        c.0 += time.delta_secs();
        let alpha = (c.0 / 0.8).min(1.0).min((9.0 - c.0) / 1.5).max(0.0) * 0.85;
        color.0 = interface::white(alpha);
        if c.0 > 9.0 {
            commands.entity(e).despawn();
        }
    }
}
