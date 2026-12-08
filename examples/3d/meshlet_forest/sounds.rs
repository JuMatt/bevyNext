//! The flight game's sounds, synthesised as they play (no audio files): wind that rises with
//! the bird's speed, a gentle island tune, the tropicbird's call at take-off, the journey's
//! storm, and the world about the bird (sea, surf, forest, falls, birds, whales, the canoe).

use bevy::{
    audio::{ChannelCount, Decodable, SampleRate, Source},
    prelude::*,
    reflect::TypePath,
};
use core::time::Duration;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};

const RATE: u32 = 44_100;

/// A float shared between the game and the audio thread.
#[derive(Clone, Default)]
pub struct Shared(Arc<AtomicU32>);

impl Shared {
    pub fn new(v: f32) -> Self {
        Self(Arc::new(AtomicU32::new(v.to_bits())))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Cheap white noise, -1 to 1.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

macro_rules! mono_source {
    ($t:ty) => {
        impl Source for $t {
            fn current_span_len(&self) -> Option<usize> {
                None
            }
            fn channels(&self) -> ChannelCount {
                ChannelCount::new(1).unwrap()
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

// ---- Wind ----

/// Wind past the bird: `speed` in m/s, `volume` 0 to 1.
#[derive(Asset, TypePath, Clone)]
pub struct Wind {
    pub speed: Shared,
    pub volume: Shared,
}

pub struct WindDecoder {
    wind: Wind,
    noise: Noise,
    low: [f32; 3],
    speed: f32,
    gust: f32,
    gust_target: f32,
    t: u32,
}

impl Iterator for WindDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        // Follow the speed smoothly (a step in it would click)
        self.speed += (self.wind.speed.get() - self.speed) * 0.0005;
        // Gusts: a slow random walk towards a new target every second or so
        self.t += 1;
        if self.t % (RATE / 2) == 0 {
            self.gust_target = 0.6 + 0.4 * (self.noise.next() * 0.5 + 0.5);
        }
        self.gust += (self.gust_target - self.gust) * 0.00003;
        let s = (self.speed / 50.0).clamp(0.0, 1.5);
        // Faster air: louder, and brighter (a higher cut-off)
        let cutoff = 150.0 + 2200.0 * s * s * self.gust;
        let k = 1.0 - (-std::f32::consts::TAU * cutoff / RATE as f32).exp();
        let mut x = self.noise.next();
        for l in &mut self.low {
            *l += (x - *l) * k;
            x = *l;
        }
        let level = (0.08 + 0.9 * s * s) * self.gust * self.wind.volume.get();
        // (balanced against the music: at full speed about four times its level, not eight)
        Some((x * level * 1.5).clamp(-1.0, 1.0))
    }
}
mono_source!(WindDecoder);

impl Decodable for Wind {
    type Decoder = WindDecoder;
    fn decoder(&self) -> WindDecoder {
        WindDecoder { wind: self.clone(), noise: Noise(0x1234_5678), low: [0.0; 3], speed: 0.0, gust: 0.8, gust_target: 0.8, t: 0 }
    }
}

// ---- Storm ----

/// The journey's weather: rain on the sea (`rain` 0 to 1, its level) and thunder (a clap each
/// time `thunder` changes; the nearer its value to 1, the nearer the strike).
#[derive(Asset, TypePath, Clone)]
pub struct Storm {
    pub rain: Shared,
    pub thunder: Shared,
}

pub struct StormDecoder {
    storm: Storm,
    noise: Noise,
    level: f32,
    /// The rain's hiss (a band of noise) and the patter of the nearer drops.
    band: [f32; 2],
    patter: f32,
    /// The thunder under way: samples since the flash, how near, and its rumble's filter.
    heard: f32,
    clap: u32,
    near: f32,
    rumble: [f32; 3],
    swell: f32,
    swell_target: f32,
}

impl Iterator for StormDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.level += (self.storm.rain.get() - self.level) * 0.00005;
        let white = self.noise.next();
        // Rain: hiss between about 1 and 6 kHz, and single drops close by
        self.band[0] += (white - self.band[0]) * 0.55;
        self.band[1] += (self.band[0] - self.band[1]) * 0.12;
        let hiss = self.band[0] - self.band[1];
        if self.noise.next() > 1.0 - 0.0016 * self.level {
            self.patter = 0.5 + 0.5 * self.noise.next().abs();
        }
        self.patter *= 0.9975;
        let rain = (hiss * 0.5 + white * self.patter * 0.12) * self.level * 0.34;
        // Thunder: a moment after the flash, a crack if it was near, then a rumble that
        // rolls and dies over some seconds
        let now = self.storm.thunder.get();
        if now != self.heard {
            self.heard = now;
            self.near = now.fract().max(0.2);
            self.clap = 1;
        }
        let mut thunder = 0.0;
        if self.clap > 0 {
            self.clap += 1;
            let t = self.clap as f32 / RATE as f32 - (1.1 - self.near) * 1.6;
            if t > 0.0 {
                if self.clap % (RATE / 9) == 0 {
                    self.swell_target = 0.35 + 0.65 * self.noise.next().abs();
                }
                self.swell += (self.swell_target - self.swell) * 0.0004;
                let crack = (-t * 9.0).exp() * self.near * self.near;
                let roll = (1.0 - (-t * 6.0).exp()) * (-t * 0.75).exp() * self.swell;
                let cutoff = 60.0 + 900.0 * crack + 140.0 * self.swell;
                let k = 1.0 - (-std::f32::consts::TAU * cutoff / RATE as f32).exp();
                let mut x = self.noise.next();
                for l in &mut self.rumble {
                    *l += (x - *l) * k;
                    x = *l;
                }
                thunder = x * (crack * 2.5 + roll * 5.0) * (0.45 + 0.55 * self.near);
                if t > 9.0 {
                    self.clap = 0;
                }
            }
        }
        Some((rain + thunder).clamp(-1.0, 1.0))
    }
}
mono_source!(StormDecoder);

impl Decodable for Storm {
    type Decoder = StormDecoder;
    fn decoder(&self) -> StormDecoder {
        StormDecoder { storm: self.clone(), noise: Noise(0x9E37_79B9), level: 0.0, band: [0.0; 2], patter: 0.0, heard: self.thunder.get(), clap: 0, near: 0.0, rumble: [0.0; 3], swell: 0.5, swell_target: 0.5 }
    }
}

// ---- Music ----

/// The background tune: plucked ukulele chords, a soft bass and a sparse pentatonic melody,
/// generated as it plays. `volume` 0 to 1.
#[derive(Asset, TypePath, Clone)]
pub struct Music {
    pub volume: Shared,
    /// 0: island strum, 1: lagoon (pads and bells), 2: drift (drone, swell, marimba).
    pub track: Shared,
}

/// A plucked string (Karplus-Strong).
struct Pluck {
    buffer: Vec<f32>,
    at: usize,
    decay: f32,
    /// Samples of silence before it sounds (the strings of a strum follow each other).
    wait: usize,
}

impl Pluck {
    fn new(freq: f32, noise: &mut Noise, brightness: f32) -> Self {
        let len = (RATE as f32 / freq).round().max(2.0) as usize;
        let mut buffer: Vec<f32> = (0..len).map(|_| noise.next()).collect();
        // Soften the excitation (a thumb, not a pick)
        for _ in 0..(3.0 * (1.0 - brightness)) as usize {
            for i in 1..len {
                buffer[i] = (buffer[i] + buffer[i - 1]) * 0.5;
            }
        }
        Self { buffer, at: 0, decay: 0.994, wait: 0 }
    }
    fn next(&mut self) -> f32 {
        if self.wait > 0 {
            self.wait -= 1;
            return 0.0;
        }
        let n = self.buffer.len();
        let a = self.buffer[self.at];
        let b = self.buffer[(self.at + 1) % n];
        self.buffer[self.at] = (a + b) * 0.5 * self.decay;
        self.at = (self.at + 1) % n;
        a
    }
}

pub struct MusicDecoder {
    music: Music,
    track: u32,
    ambient: Ambient,
    noise: Noise,
    strings: Vec<Pluck>,
    lead: Vec<(f32, f32, f32)>,
    bass: (f32, f32, f32),
    sample: u64,
}

fn midi(note: i32) -> f32 {
    440.0 * 2f32.powf((note - 69) as f32 / 12.0)
}

/// C, G, A minor, F: a ukulele's voicings (G4 C4 E4 A4 tuning) and the bass roots.
const CHORDS: [([i32; 4], i32); 4] = [
    ([67, 60, 64, 72], 48),
    ([67, 62, 71, 74], 43),
    ([69, 60, 64, 72], 45),
    ([69, 65, 69, 72], 41),
];
/// C major pentatonic, the melody's notes.
const PENTATONIC: [i32; 8] = [72, 74, 76, 79, 81, 84, 86, 88];
/// Strum pattern over eight eighth notes: down, -, down, up, -, up, down, up.
const STRUMS: [u8; 8] = [2, 0, 2, 1, 0, 1, 2, 1];

impl Iterator for MusicDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let track = self.music.track.get().round().max(0.0) as u32;
        if track != self.track {
            self.track = track;
            self.ambient = Ambient::new(track);
            self.strings.clear();
            self.lead.clear();
        }
        if track > 0 {
            return Some((self.ambient.next() * self.music.volume.get()).clamp(-1.0, 1.0));
        }
        // 84 beats a minute, eighth notes; a chord per bar
        let eighth = (RATE as f32 * 60.0 / 84.0 / 2.0) as u64;
        if self.sample % eighth == 0 {
            let step = (self.sample / eighth) as usize;
            let bar = (step / 8) % CHORDS.len();
            let (notes, root) = CHORDS[bar];
            let strum = STRUMS[step % 8];
            if strum > 0 {
                // Down strums low to high, up strums high to low, softer
                let gain = if strum == 2 { 1.0 } else { 0.6 };
                let mut order = notes;
                if strum == 1 {
                    order.reverse();
                }
                for (i, n) in order.iter().enumerate() {
                    let mut p = Pluck::new(midi(*n), &mut self.noise, 0.4);
                    p.buffer.iter_mut().for_each(|v| *v *= gain * 0.5);
                    // (each string a few milliseconds after the last: a strum)
                    p.wait = i * (RATE as usize / 140);
                    self.strings.push(p);
                }
                if self.strings.len() > 24 {
                    let extra = self.strings.len() - 24;
                    self.strings.drain(0..extra);
                }
            }
            // Bass on the bar's first and fifth eighth
            if step % 8 == 0 || step % 8 == 4 {
                self.bass = (midi(root), 0.0, 1.0);
            }
            // A melody note now and then, on the beat
            if step % 2 == 0 && self.noise.next() > 0.35 {
                let i = ((self.noise.next() * 0.5 + 0.5) * PENTATONIC.len() as f32) as usize;
                self.lead.push((midi(PENTATONIC[i.min(PENTATONIC.len() - 1)]), 0.0, 0.5));
                if self.lead.len() > 6 {
                    self.lead.remove(0);
                }
            }
        }
        self.sample += 1;
        let mut out = 0.0;
        for s in &mut self.strings {
            out += s.next() * 0.22;
        }
        // Bass: a sine with a soft decay
        let (f, phase, env) = &mut self.bass;
        *phase = (*phase + *f / RATE as f32).fract();
        out += (*phase * std::f32::consts::TAU).sin() * *env * 0.18;
        *env *= 0.99993;
        // Lead: a marimba-like sine with its octave, quick decay
        for (f, phase, env) in &mut self.lead {
            *phase = (*phase + *f / RATE as f32).fract();
            let p = *phase * std::f32::consts::TAU;
            out += (p.sin() + 0.3 * (2.0 * p).sin()) * *env * 0.09;
            *env *= 0.99985;
        }
        Some((out * self.music.volume.get()).clamp(-1.0, 1.0))
    }
}
mono_source!(MusicDecoder);

impl Decodable for Music {
    type Decoder = MusicDecoder;
    fn decoder(&self) -> MusicDecoder {
        let track = self.track.get().round().max(0.0) as u32;
        MusicDecoder {
            music: self.clone(),
            track,
            ambient: Ambient::new(track),
            noise: Noise(0x9e37_79b9),
            strings: Vec::new(),
            lead: Vec::new(),
            bass: (0.0, 0.0, 0.0),
            sample: 0,
        }
    }
}

// ---- Ambient tracks ----

/// A small reverb (Freeverb's layout: four combs in parallel, two all-passes in series).
struct Reverb {
    combs: Vec<(Vec<f32>, usize, f32)>,
    passes: Vec<(Vec<f32>, usize)>,
}

impl Reverb {
    fn new() -> Self {
        let combs = [1557usize, 1617, 1491, 1422].map(|n| (vec![0.0; n * 2], 0, 0.0)).to_vec();
        let passes = [556usize, 441].map(|n| (vec![0.0; n], 0)).to_vec();
        Self { combs, passes }
    }
    fn process(&mut self, x: f32) -> f32 {
        let mut out = 0.0;
        for (buffer, at, low) in &mut self.combs {
            let y = buffer[*at];
            // (damped feedback: a dark, long tail)
            *low = y * 0.6 + *low * 0.4;
            buffer[*at] = x + *low * 0.86;
            *at = (*at + 1) % buffer.len();
            out += y;
        }
        out *= 0.25;
        for (buffer, at) in &mut self.passes {
            let b = buffer[*at];
            buffer[*at] = out + b * 0.5;
            out = b - out * 0.5;
            *at = (*at + 1) % buffer.len();
        }
        out
    }
}

/// A sounding note: frequency, phase, amplitude envelope and how it decays, and its colour
/// (a bell's inharmonic partial, a marimba's bright one).
struct Voice {
    freq: f32,
    phase: [f32; 3],
    env: f32,
    decay: f32,
    kind: u8,
}

impl Voice {
    fn next(&mut self) -> f32 {
        let ratios: [f32; 3] = match self.kind {
            0 => [1.0, 2.76, 5.4],
            _ => [1.0, 4.0, 10.0],
        };
        let gains: [f32; 3] = match self.kind {
            0 => [1.0, 0.4, 0.15],
            _ => [1.0, 0.25, 0.05],
        };
        let mut out = 0.0;
        for k in 0..3 {
            self.phase[k] = (self.phase[k] + self.freq * ratios[k] / RATE as f32).fract();
            // (the higher partials die away faster)
            out += (self.phase[k] * TAU_F).sin() * gains[k] * self.env.powf(1.0 + k as f32);
        }
        self.env *= self.decay;
        out
    }
}

const TAU_F: f32 = std::f32::consts::TAU;

/// The two ambient tracks. Lagoon: slow pad chords (Cmaj9, Am9, Fmaj7#11, G6sus, nine seconds
/// each, crossfading) with soft bells now and then. Drift: a low D drone, the wash of an ocean
/// swell, and short marimba phrases in D dorian with long rests. Both through the reverb.
pub struct Ambient {
    track: u32,
    noise: Noise,
    reverb: Reverb,
    t: u64,
    pad_phase: Vec<f32>,
    voices: Vec<Voice>,
    next_event: u64,
    swell_low: f32,
}

const LAGOON: [[i32; 5]; 4] = [[48, 55, 64, 71, 74], [45, 52, 60, 67, 71], [41, 53, 57, 64, 66], [43, 50, 60, 64, 69]];
const LAGOON_BELLS: [i32; 7] = [76, 79, 81, 83, 84, 86, 88];
const DRIFT: [i32; 7] = [62, 64, 65, 67, 69, 72, 74];

impl Ambient {
    fn new(track: u32) -> Self {
        Self {
            track,
            noise: Noise(0x2545_f491 ^ track),
            reverb: Reverb::new(),
            t: 0,
            pad_phase: vec![0.0; 20],
            voices: Vec::new(),
            next_event: RATE as u64 * 2,
            swell_low: 0.0,
        }
    }

    fn next(&mut self) -> f32 {
        let time = self.t as f32 / RATE as f32;
        self.t += 1;
        let mut dry = 0.0;
        if self.track == 1 {
            // Pads: each chord nine seconds, the next fading in over its last three
            let length = 9.0;
            let index = (time / length) as usize;
            let local = time % length;
            let fade = smooth01((local - 6.0) / 3.0);
            for (slot, (chord, gain)) in [(LAGOON[index % 4], 1.0 - fade), (LAGOON[(index + 1) % 4], fade)].into_iter().enumerate() {
                if gain <= 0.0 {
                    continue;
                }
                for (k, note) in chord.iter().enumerate() {
                    let f = midi(*note);
                    // Two slightly detuned sines per note: a slow beating, a choir-like pad
                    for (d, detune) in [0.997f32, 1.003].iter().enumerate() {
                        let p = &mut self.pad_phase[(slot * 10 + k * 2 + d) % 20];
                        *p = (*p + f * detune / RATE as f32).fract();
                        dry += (*p * TAU_F).sin() * gain * 0.035;
                    }
                }
            }
            // A bell every two to five seconds
            if self.t >= self.next_event {
                let i = ((self.noise.next() * 0.5 + 0.5) * LAGOON_BELLS.len() as f32) as usize;
                self.voices.push(Voice { freq: midi(LAGOON_BELLS[i.min(LAGOON_BELLS.len() - 1)]), phase: [0.0; 3], env: 1.0, decay: 0.99996, kind: 0 });
                self.next_event = self.t + (RATE as f32 * (2.0 + 3.0 * (self.noise.next() * 0.5 + 0.5))) as u64;
            }
        } else {
            // Drone: D2 and A2, breathing slowly
            let breath = 0.75 + 0.25 * (time * 0.13).sin();
            for (k, note) in [38, 45, 50].iter().enumerate() {
                let p = &mut self.pad_phase[k];
                *p = (*p + midi(*note) / RATE as f32).fract();
                let x = *p * TAU_F;
                dry += (x.sin() + 0.2 * (2.0 * x).sin()) * 0.05 * breath;
            }
            // The swell: filtered noise rising and falling every nine seconds
            self.swell_low += (self.noise.next() - self.swell_low) * 0.02;
            let swell = (time * TAU_F / 9.0).sin().max(0.0).powi(2);
            dry += self.swell_low * swell * 0.5;
            // A marimba phrase of three to five notes, then a rest of five to nine seconds
            if self.t >= self.next_event {
                let notes = 3 + ((self.noise.next() * 0.5 + 0.5) * 3.0) as usize;
                let mut at = (self.noise.next() * 0.5 + 0.5) * DRIFT.len() as f32;
                for n in 0..notes {
                    at = (at + self.noise.next() * 2.5).clamp(0.0, DRIFT.len() as f32 - 1.0);
                    let mut v = Voice { freq: midi(DRIFT[at as usize]), phase: [0.0; 3], env: 1.0, decay: 0.99985, kind: 1 };
                    // (each note 0.35 s after the last: start it silent and let it swell in)
                    v.env = 0.0;
                    v.phase[2] = -(n as f32) * 0.35;
                    self.voices.push(v);
                }
                self.next_event = self.t + (RATE as f32 * (5.0 + 4.0 * (self.noise.next() * 0.5 + 0.5))) as u64;
            }
        }
        // Voices (delayed starts for the marimba's phrase)
        for v in &mut self.voices {
            if v.kind == 1 && v.phase[2] < 0.0 {
                v.phase[2] += 1.0 / RATE as f32;
                if v.phase[2] >= 0.0 {
                    v.env = 1.0;
                    v.phase = [0.0; 3];
                }
                continue;
            }
            dry += v.next() * if v.kind == 0 { 0.05 } else { 0.08 };
        }
        self.voices.retain(|v| v.env > 0.001 || v.phase[2] < 0.0);
        let wet = self.reverb.process(dry);
        dry * 0.55 + wet * 0.6
    }
}

fn smooth01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- The bird's call ----

/// The white-tailed tropicbird's call: a run of shrill, falling chirps (a ratcheting
/// "kek-kek-kek") and a longer screech, about a second in all. Plays once.
#[derive(Asset, TypePath, Clone)]
pub struct BirdCall;

pub struct BirdCallDecoder {
    t: u32,
    phase: f32,
    noise: Noise,
}

impl Iterator for BirdCallDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let time = self.t as f32 / RATE as f32;
        self.t += 1;
        // Four chirps of 70 ms, 45 ms apart, then a 300 ms screech
        let (local, length, f0, f1) = if time < 0.46 {
            let k = (time / 0.115).floor();
            (time - k * 0.115, 0.07, 3600.0 - k * 120.0, 2700.0 - k * 100.0)
        } else if time < 0.82 {
            (time - 0.5, 0.3, 3300.0, 2400.0)
        } else {
            return None;
        };
        if local < 0.0 || local > length {
            return Some(0.0);
        }
        let x = local / length;
        let freq = f0 + (f1 - f0) * x + 90.0 * (local * 55.0 * std::f32::consts::TAU).sin();
        self.phase = (self.phase + freq / RATE as f32).fract();
        let p = self.phase * std::f32::consts::TAU;
        let env = (x * 12.0).min(1.0) * (1.0 - x).powf(1.5);
        let tone = p.sin() + 0.35 * (2.0 * p).sin() + 0.12 * (3.0 * p).sin();
        Some((tone * env * 0.3 + self.noise.next() * env * 0.03).clamp(-1.0, 1.0))
    }
}
mono_source!(BirdCallDecoder);

impl Decodable for BirdCall {
    type Decoder = BirdCallDecoder;
    fn decoder(&self) -> BirdCallDecoder {
        BirdCallDecoder { t: 0, phase: 0.0, noise: Noise(0xdead_beef) }
    }
}

// ---- The world's sounds ----

/// What is heard of the world around the bird, each a level from 0 to 1 the game keeps
/// current: the sea under her, surf on reef and shore, her feet on the water, the forest,
/// falling water, seabirds, whales, dolphins, the canoe, the hamlet's drum, and her own wings
/// (`flap` how hard they beat, `beat` where they are in the beat, radians).
#[derive(Asset, TypePath, Clone, Default)]
pub struct Scene {
    pub volume: Shared,
    pub sea: Shared,
    pub surf: Shared,
    pub skim: Shared,
    pub forest: Shared,
    pub falls: Shared,
    pub colony: Shared,
    pub whale: Shared,
    pub dolphin: Shared,
    pub canoe: Shared,
    pub village: Shared,
    pub flap: Shared,
    pub beat: Shared,
}

/// A one-pole low-pass's coefficient for a cut-off in hertz.
fn pole(cutoff: f32) -> f32 {
    1.0 - (-TAU_F * cutoff / RATE as f32).exp()
}

/// A voiced sound: a tone that slides from `f0` to `f1` over its length, with harmonics, a
/// rasp (amplitude beaten at `rasp` hertz: a tern's harsh cry) and a vibrato; one note of a
/// song, a cry, a whistle, a click, a whale's moan.
struct Note {
    /// Which of the scene's levels it is heard at: 0 forest, 1 seabirds, 2 dolphins, 3 whales.
    group: usize,
    wait: u32,
    t: u32,
    len: u32,
    f0: f32,
    f1: f32,
    phase: f32,
    amp: f32,
    rasp: f32,
    harm: f32,
    vibrato: f32,
    /// The shares of its length it takes to swell and to die.
    attack: f32,
    release: f32,
}

impl Note {
    fn new(group: usize, f0: f32, f1: f32, seconds: f32, amp: f32) -> Self {
        Self { group, wait: 0, t: 0, len: (seconds * RATE as f32) as u32, f0, f1, phase: 0.0, amp, rasp: 0.0, harm: 0.0, vibrato: 0.0, attack: 0.12, release: 0.5 }
    }
    fn after(mut self, seconds: f32) -> Self {
        self.wait = (seconds * RATE as f32) as u32;
        self
    }
    fn done(&self) -> bool {
        self.t >= self.len
    }
    fn next(&mut self) -> f32 {
        if self.wait > 0 {
            self.wait -= 1;
            return 0.0;
        }
        if self.done() {
            return 0.0;
        }
        let x = self.t as f32 / self.len as f32;
        let time = self.t as f32 / RATE as f32;
        self.t += 1;
        let mut f = self.f0 + (self.f1 - self.f0) * x;
        if self.vibrato > 0.0 {
            f *= 1.0 + self.vibrato * (time * 4.6 * TAU_F).sin();
        }
        self.phase = (self.phase + f / RATE as f32).fract();
        let p = self.phase * TAU_F;
        let mut tone = p.sin() + self.harm * (0.6 * (2.0 * p).sin() + 0.35 * (3.0 * p).sin());
        if self.rasp > 0.0 {
            tone *= 0.35 + 0.65 * (0.5 + 0.5 * (time * self.rasp * TAU_F).sin()).powi(2);
        }
        let env = (x / self.attack).min(1.0) * ((1.0 - x) / self.release).min(1.0);
        tone * env * env * self.amp
    }
}

/// A wave breaking: the seconds since it began to rise, and how big it is.
struct Breaker {
    t: f32,
    size: f32,
    wait: f32,
}

pub struct SceneDecoder {
    scene: Scene,
    noise: Noise,
    t: u64,
    /// The levels, followed smoothly: sea, surf, skim, forest, falls, colony, whale, dolphin,
    /// canoe, village, flap.
    level: [f32; 11],
    low: [f32; 48],
    notes: Vec<Note>,
    /// Samples until the next song, cry, whistle, phrase.
    next: [f32; 4],
    breakers: [Breaker; 2],
    /// The whales' echo (the sea carries their song a long way).
    echo: Vec<f32>,
    echo_at: usize,
    echo_low: f32,
    /// The canoe: water slapping the hulls, a lashing creaking (its seconds left, its
    /// length, its pitch), the resonance of its timber, a sail filling.
    slap: f32,
    slap_wait: f32,
    creak: (f32, f32, f32, f32),
    creak_wait: f32,
    timber: [f32; 2],
    ring: [f32; 2],
    sail: f32,
    sail_wait: f32,
    /// The drums: the big one's phase and loudness, the slit drum's.
    drum: (f32, f32, f32),
    slit: (f32, f32),
    wing: f32,
    gust: f32,
    gust_target: f32,
}

impl SceneDecoder {
    /// Low-pass `i` (two poles, so what is above the cut-off falls away twice as fast as one
    /// would let it: noise through one pole alone still hisses).
    fn lp(&mut self, i: usize, x: f32, cutoff: f32) -> f32 {
        let k = pole(cutoff);
        self.low[2 * i] += (x - self.low[2 * i]) * k;
        self.low[2 * i + 1] += (self.low[2 * i] - self.low[2 * i + 1]) * k;
        self.low[2 * i + 1]
    }
    fn rand(&mut self) -> f32 {
        self.noise.next() * 0.5 + 0.5
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand()
    }

    /// A forest bird sings: a dove's coo, a warbler's run of whistles, a trill.
    fn forest_song(&mut self) {
        let far = self.between(0.35, 1.0);
        match (self.rand() * 4.0) as u32 {
            0 => {
                // The fruit dove: low, hollow, a few slow notes falling away
                let f = self.between(430.0, 520.0);
                let n = 3 + (self.rand() * 3.0) as usize;
                for k in 0..n {
                    let mut note = Note::new(0, f * 1.05, f * 0.93, 0.26, 0.36 * far * (1.0 - 0.1 * k as f32)).after(k as f32 * 0.47);
                    note.harm = 0.15;
                    note.attack = 0.3;
                    self.notes.push(note);
                }
            }
            1 => {
                // A trill on one note
                let f = self.between(3200.0, 5200.0);
                let n = 7 + (self.rand() * 8.0) as usize;
                for k in 0..n {
                    self.notes.push(Note::new(0, f * 1.06, f * 0.96, 0.05, 0.36 * far).after(k as f32 * 0.07));
                }
            }
            _ => {
                // The warbler: a run of clear whistles, each sliding its own way
                let n = 3 + (self.rand() * 6.0) as usize;
                let mut at = 0.0;
                let mut f = self.between(2200.0, 3800.0);
                for _ in 0..n {
                    let len = self.between(0.07, 0.19);
                    f = (f * self.between(0.75, 1.35)).clamp(1800.0, 5200.0);
                    let slide = self.between(0.82, 1.22);
                    let mut note = Note::new(0, f, f * slide, len, 0.42 * far).after(at);
                    note.harm = 0.08;
                    note.attack = 0.2;
                    self.notes.push(note);
                    at += len + self.between(0.03, 0.14);
                }
            }
        }
    }

    /// A seabird cries: a tern's harsh double note, a booby's honk, a noddy's rattle.
    fn seabird_cry(&mut self) {
        let far = self.between(0.25, 1.0);
        match (self.rand() * 5.0) as u32 {
            0 => {
                let f = self.between(680.0, 880.0);
                let n = 1 + (self.rand() * 3.0) as usize;
                for k in 0..n {
                    let mut note = Note::new(1, f, f * 0.84, 0.22, 0.34 * far).after(k as f32 * 0.3);
                    note.rasp = 46.0;
                    note.harm = 0.9;
                    self.notes.push(note);
                }
            }
            1 => {
                let f = self.between(1300.0, 1700.0);
                let n = 5 + (self.rand() * 5.0) as usize;
                for k in 0..n {
                    let mut note = Note::new(1, f, f * 0.9, 0.04, 0.22 * far).after(k as f32 * 0.055);
                    note.harm = 0.7;
                    self.notes.push(note);
                }
            }
            _ => {
                // (the tern: "kee-yah", shrill, grating, the second note lower)
                let f = self.between(2700.0, 3600.0);
                let rasp = self.between(65.0, 110.0);
                let len = self.between(0.1, 0.2);
                let mut first = Note::new(1, f, f * 0.9, len, 0.3 * far);
                first.rasp = rasp;
                first.harm = 0.5;
                self.notes.push(first);
                if self.rand() > 0.35 {
                    let mut second = Note::new(1, f * 0.88, f * 0.66, len * 1.7, 0.27 * far).after(len + 0.03);
                    second.rasp = rasp * 0.8;
                    second.harm = 0.5;
                    self.notes.push(second);
                }
            }
        }
    }

    /// A dolphin: a whistle that climbs or falls, or a run of clicks closing up into a buzz.
    fn dolphin_voice(&mut self) {
        if self.rand() > 0.45 {
            let f = self.between(5000.0, 8500.0);
            let to = f * if self.rand() > 0.3 { self.between(1.3, 1.9) } else { self.between(0.6, 0.8) };
            let len = self.between(0.25, 0.7);
            let mut note = Note::new(2, f, to, len, 0.16);
            note.attack = 0.15;
            note.release = 0.3;
            self.notes.push(note);
        } else {
            let n = 14 + (self.rand() * 26.0) as usize;
            let f = self.between(3500.0, 6500.0);
            let mut at = 0.0;
            for k in 0..n {
                let mut click = Note::new(2, f, f * 0.7, 0.0022, 0.26).after(at);
                click.attack = 0.1;
                click.release = 0.9;
                self.notes.push(click);
                at += 0.045 * (1.0 - 0.85 * k as f32 / n as f32);
            }
        }
    }

    /// A phrase of a humpback's song: moans that slide, a rising whoop, a low grumble.
    fn whale_phrase(&mut self) -> f32 {
        let units = 2 + (self.rand() * 3.0) as usize;
        let mut at = 0.0;
        for _ in 0..units {
            let kind = (self.rand() * 4.0) as u32;
            let (f0, f1, len, rasp) = match kind {
                0 => (self.between(230.0, 300.0), self.between(520.0, 760.0), self.between(0.8, 1.5), 0.0),
                1 => (self.between(78.0, 112.0), self.between(70.0, 100.0), self.between(1.2, 2.0), 23.0),
                _ => {
                    let f = self.between(140.0, 320.0);
                    (f, f * self.between(0.7, 1.35), self.between(1.6, 3.4), 0.0)
                }
            };
            let mut note = Note::new(3, f0, f1, len, 0.42).after(at);
            note.harm = 0.55;
            note.vibrato = 0.012;
            note.rasp = rasp;
            note.attack = 0.25;
            note.release = 0.4;
            self.notes.push(note);
            at += len + self.between(0.25, 0.9);
        }
        at
    }
}

impl Iterator for SceneDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let s = &self.scene;
        let wanted = [s.sea.get(), s.surf.get(), s.skim.get(), s.forest.get(), s.falls.get(), s.colony.get(), s.whale.get(), s.dolphin.get(), s.canoe.get(), s.village.get(), s.flap.get()];
        let volume = s.volume.get();
        let beat = s.beat.get();
        let mut heard = 0.0f32;
        for (l, w) in self.level.iter_mut().zip(wanted) {
            *l += (w.clamp(0.0, 1.0) - *l) * 0.00012;
            heard = heard.max(*l);
        }
        if volume <= 0.0 || heard < 0.0005 {
            // (nothing to hear: the songs under way are dropped, the filters left as they are)
            if !self.notes.is_empty() {
                self.notes.clear();
            }
            return Some(0.0);
        }
        let [sea, surf, skim, forest, falls, colony, whale, dolphin, canoe, village, flap] = self.level;
        let dt = 1.0 / RATE as f32;
        let time = self.t as f32 * dt;
        self.t += 1;
        let (a, b, c) = (self.noise.next(), self.noise.next(), self.noise.next());
        // A slow random breath that everything made of noise shares a little of
        if self.t % (RATE as u64 / 3) == 0 {
            self.gust_target = self.rand();
        }
        self.gust += (self.gust_target - self.gust) * 0.00004;
        let mut out = 0.0;

        // The sea under the bird: the swell's slow wash, a hiss at each crest
        if sea > 0.001 {
            let swell = 0.5 + 0.5 * (time * TAU_F / 8.3 + 1.3 * (time * TAU_F / 23.0).sin()).sin();
            let l0 = self.lp(0, a, 330.0);
            let l1 = self.lp(1, b, 1100.0);
            let l2 = self.lp(2, b, 4200.0);
            let wash = l0 * 2.4 * (0.4 + 0.6 * swell);
            let crest = (l2 - l1) * swell.powi(3) * 0.5;
            out += (wash + crest) * sea * 0.45;
        }

        // Surf: one wave after another rising, breaking and running out
        if surf > 0.001 {
            let l3 = self.lp(3, a, 150.0);
            let l4 = self.lp(4, c, 650.0);
            let l5 = self.lp(5, c, 5200.0);
            let (rumble, hiss) = (l3 * 5.0, l5 - l4);
            let mut waves = 0.0;
            let mut fresh = [0.0f32; 2];
            for k in 0..2 {
                fresh[k] = self.rand();
            }
            for (k, w) in self.breakers.iter_mut().enumerate() {
                w.t += dt;
                if w.t > w.wait {
                    w.t = 0.0;
                    w.size = 0.55 + 0.45 * fresh[k];
                    w.wait = 5.5 + 5.0 * fresh[1 - k] + k as f32 * 1.7;
                }
                // (the rumble of the wall standing up, then the crash and its long run of foam)
                let rise = (w.t / 1.3).min(1.0).powi(2) * (-(w.t - 1.3).max(0.0) / 1.5).exp();
                let crash = ((w.t - 0.9) / 0.35).clamp(0.0, 1.0) * (-(w.t - 1.25).max(0.0) / 1.9).exp();
                waves += (rumble * rise * 0.8 + hiss * crash * 1.15) * w.size;
            }
            // (and between them the reef never quite silent)
            out += (waves + hiss * 0.1 + rumble * 0.1) * surf * 0.34;
        }

        // Her feet and bill on the water: a tearing hiss
        if skim > 0.001 {
            let l6 = self.lp(6, a, 1700.0);
            let l7 = self.lp(7, a, 6000.0);
            out += (l7 - l6) * skim * (0.75 + 0.25 * self.gust) * 0.3;
        }

        // The forest: leaves in the wind, insects, and its birds
        if forest > 0.001 {
            let l8 = self.lp(8, b, 900.0);
            let l9 = self.lp(9, b, 3800.0);
            let leaves = (l9 - l8) * (0.3 + 0.7 * self.gust) * 0.16;
            // (insects: a narrow band of noise about 5 kHz, pulsing)
            let l10 = self.lp(10, c, 60.0);
            let insects = (time * 5300.0 * TAU_F).sin() * l10 * 6.0 * (0.6 + 0.4 * (time * 31.0 * TAU_F).sin()) * 0.05;
            out += (leaves + insects) * forest;
            self.next[0] -= 1.0;
            if self.next[0] <= 0.0 {
                self.forest_song();
                self.next[0] = self.between(0.5, 2.6) * RATE as f32 / forest.max(0.25);
            }
        }

        // Falling water: a steady roar, with a rumble under it
        if falls > 0.001 {
            let l11 = self.lp(11, a, 140.0);
            let l12 = self.lp(12, c, 2600.0);
            let l13 = self.lp(13, c, 260.0);
            out += ((l12 - l13) * (0.85 + 0.15 * self.gust) + l11 * 2.2) * falls * 0.42;
        }

        // Seabirds, dolphins, whales: their voices, the more of them the nearer they are
        if colony > 0.001 {
            self.next[1] -= 1.0;
            if self.next[1] <= 0.0 {
                self.seabird_cry();
                self.next[1] = self.between(0.12, 0.8) * RATE as f32 / colony.max(0.15);
            }
        }
        if dolphin > 0.001 {
            self.next[2] -= 1.0;
            if self.next[2] <= 0.0 {
                self.dolphin_voice();
                self.next[2] = self.between(0.4, 1.8) * RATE as f32;
            }
        }
        if whale > 0.001 {
            self.next[3] -= 1.0;
            if self.next[3] <= 0.0 {
                let length = self.whale_phrase();
                self.next[3] = (length + self.between(2.0, 5.0)) * RATE as f32;
            }
        }
        let mut voices = [0.0f32; 4];
        for n in &mut self.notes {
            voices[n.group] += n.next();
        }
        if self.t % 4096 == 0 {
            self.notes.retain(|n| !n.done());
        }
        out += voices[0] * forest * 0.5 + voices[1] * colony * 0.75 + voices[2] * dolphin * 0.5;
        // (the whales through the sea's long echo)
        let n = self.echo.len();
        let back = self.echo[self.echo_at];
        self.echo_low += (back - self.echo_low) * 0.25;
        let sung = voices[3] + self.echo_low * 0.5;
        self.echo[self.echo_at] = sung;
        self.echo_at = (self.echo_at + 1) % n;
        out += sung * whale * 0.5;

        // The canoe: water along the hulls, a lashing that creaks, a sail that fills
        if canoe > 0.001 {
            let l14 = self.lp(14, b, 240.0);
            let l15 = self.lp(15, b, 1500.0);
            self.slap_wait -= dt;
            if self.slap_wait <= 0.0 {
                self.slap = self.between(0.5, 1.0);
                self.slap_wait = self.between(0.35, 1.3);
            }
            self.slap *= 1.0 - dt / 0.22;
            let hull = (l15 - l14) * (0.3 + self.slap) * 0.5;
            self.creak_wait -= dt;
            if self.creak_wait <= 0.0 {
                let length = self.between(0.3, 0.75);
                self.creak = (length, length, self.between(22.0, 48.0), 0.0);
                self.creak_wait = self.between(2.5, 7.0);
                let w = TAU_F * self.between(650.0, 1150.0) * dt;
                self.timber = [w.cos(), 0.0];
            }
            let mut creak = 0.0;
            if self.creak.0 > 0.0 {
                // (rope and wood sticking and slipping: pulses that quicken, ringing in the timber)
                let x = 1.0 - self.creak.0 / self.creak.1;
                self.creak.0 -= dt;
                self.creak.3 += self.creak.2 * (1.0 + 1.4 * x) * (1.0 + 0.3 * c) * dt;
                let saw = self.creak.3.fract();
                let pulse = (1.0 - saw).powi(8) * (x * 6.0).min(1.0) * ((1.0 - x) * 4.0).min(1.0);
                let r = 0.9935;
                let y = 2.0 * r * self.timber[0] * self.ring[0] - r * r * self.ring[1] + pulse * 0.05;
                self.ring = [y, self.ring[0]];
                creak = y * 0.16;
            }
            self.sail_wait -= dt;
            if self.sail_wait <= 0.0 {
                self.sail = 1.0;
                self.sail_wait = self.between(5.0, 13.0);
            }
            self.sail *= 1.0 - dt / 0.16;
            let l18 = self.lp(18, a, 170.0);
            out += (hull + creak + l18 * self.sail * 3.0) * canoe * 0.5;
        }

        // The hamlet: a big drum and a slit drum, far off under the trees
        if village > 0.001 {
            let eighth = (RATE as f32 * 60.0 / 104.0 / 2.0) as u64;
            if self.t % eighth == 0 {
                let step = ((self.t / eighth) % 16) as usize;
                if [1, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0][step] == 1 {
                    self.drum = (0.0, 1.0, 170.0);
                }
                if [1, 0, 1, 1, 0, 1, 1, 0, 1, 1, 0, 1, 1, 0, 1, 1][step] == 1 {
                    self.slit = (0.0, if step % 4 == 0 { 1.0 } else { 0.55 });
                }
            }
            self.drum.2 += (92.0 - self.drum.2) * 0.0009;
            self.drum.0 = (self.drum.0 + self.drum.2 * dt).fract();
            self.drum.1 *= 1.0 - dt / 0.2;
            self.slit.0 = (self.slit.0 + 740.0 * dt).fract();
            self.slit.1 *= 1.0 - dt / 0.035;
            let slit = ((self.slit.0 * TAU_F).sin() + 0.4 * (self.slit.0 * 2.7 * TAU_F).sin()) * self.slit.1;
            let skin = (self.drum.0 * TAU_F).sin() + 0.45 * (self.drum.0 * 2.0 * TAU_F).sin() + 0.2 * (self.drum.0 * 3.1 * TAU_F).sin();
            out += (skin * self.drum.1 * 0.6 + slit * 0.5) * village * 0.4;
        }

        // Her own wings: air pushed down at each beat
        if flap > 0.001 {
            let stroke = (-beat.cos()).max(0.0).powi(2);
            self.wing += (stroke - self.wing) * 0.004;
            let l19 = self.lp(19, a, 380.0);
            let l20 = self.lp(20, a, 1500.0);
            out += (l20 - l19) * self.wing * flap * 0.8;
        }
        let x = out * volume;
        // (loud moments are rounded off, not clipped)
        Some(x / (1.0 + x.abs() * 0.6))
    }
}
mono_source!(SceneDecoder);

impl Decodable for Scene {
    type Decoder = SceneDecoder;
    fn decoder(&self) -> SceneDecoder {
        SceneDecoder {
            scene: self.clone(),
            noise: Noise(0x7F4A_7C15),
            t: 0,
            level: [0.0; 11],
            low: [0.0; 48],
            notes: Vec::new(),
            next: [RATE as f32 * 0.4, RATE as f32 * 0.2, RATE as f32 * 0.5, RATE as f32 * 1.0],
            breakers: [Breaker { t: 0.0, size: 0.8, wait: 7.0 }, Breaker { t: 3.5, size: 0.6, wait: 9.0 }],
            echo: vec![0.0; (RATE as f32 * 0.37) as usize],
            echo_at: 0,
            echo_low: 0.0,
            slap: 0.0,
            slap_wait: 0.3,
            creak: (0.0, 1.0, 30.0, 0.0),
            creak_wait: 1.5,
            timber: [0.0; 2],
            ring: [0.0; 2],
            sail: 0.0,
            sail_wait: 4.0,
            drum: (0.0, 0.0, 60.0),
            slit: (0.0, 0.0),
            wing: 0.0,
            gust: 0.5,
            gust_target: 0.5,
        }
    }
}

// ---- Sounds that happen once ----

/// A sound played once: a splash (`size` 0 a fish, 1 a whale), a whale's blow, the canoe's
/// conch, another bird's answering call (`size` its pitch against the player's).
#[derive(Asset, TypePath, Clone)]
pub struct Shot {
    pub kind: ShotKind,
    pub size: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShotKind {
    Splash,
    Blow,
    Conch,
    Reply,
}

pub struct ShotDecoder {
    shot: Shot,
    t: u32,
    noise: Noise,
    low: [f32; 8],
    phase: f32,
    drip: (f32, f32, f32),
}

impl ShotDecoder {
    /// Low-pass `i` (two poles, so what is above the cut-off falls away twice as fast as one
    /// would let it: noise through one pole alone still hisses).
    fn lp(&mut self, i: usize, x: f32, cutoff: f32) -> f32 {
        let k = pole(cutoff);
        self.low[2 * i] += (x - self.low[2 * i]) * k;
        self.low[2 * i + 1] += (self.low[2 * i] - self.low[2 * i + 1]) * k;
        self.low[2 * i + 1]
    }
}

impl Iterator for ShotDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let time = self.t as f32 / RATE as f32;
        let dt = 1.0 / RATE as f32;
        self.t += 1;
        let white = self.noise.next();
        let size = self.shot.size;
        let out = match self.shot.kind {
            ShotKind::Splash => {
                let length = 0.4 + 2.8 * size;
                if time > length {
                    return None;
                }
                // The blow of the body on the water (deeper the bigger it is), the spray
                // thrown up, and for a big one the water falling back and running off
                let thump_f = 150.0 - 95.0 * size;
                self.phase = (self.phase + thump_f * (1.0 - 0.5 * (time / 0.12).min(1.0)) * dt).fract();
                let thump = (self.phase * TAU_F).sin() * (-time / (0.04 + 0.16 * size)).exp() * (0.25 + 0.75 * size);
                let l0 = self.lp(0, white, 900.0 - 500.0 * size);
                let l1 = self.lp(1, white, 7000.0 - 2500.0 * size);
                let spray = (l1 - l0) * (time / 0.004).min(1.0) * (-time / (0.07 + 0.5 * size)).exp();
                let l2 = self.lp(2, white, 2600.0);
                let l3 = self.lp(3, white, 300.0);
                let back = ((time - 0.25) / 0.45).clamp(0.0, 1.0) * (-(time - 0.7).max(0.0) / (0.9 * size + 0.05)).exp();
                let fall = (l2 - l3) * back * size * size * 1.3;
                // (drops coming down after it)
                if self.noise.next() > 1.0 - 0.0012 * (0.3 + size) && time > 0.08 {
                    self.drip = (0.0, 0.5 + 0.5 * self.noise.next().abs(), 1800.0 + 3200.0 * self.noise.next().abs());
                }
                self.drip.0 = (self.drip.0 + self.drip.2 * dt).fract();
                self.drip.1 *= 1.0 - dt / 0.012;
                let drops = (self.drip.0 * TAU_F).sin() * self.drip.1 * 0.12 * (-time / (0.3 + size)).exp();
                (thump * 0.7 + spray * 0.9 + fall + drops) * 0.75
            }
            ShotKind::Blow => {
                if time > 1.4 {
                    return None;
                }
                // A great breath let go: a rush of air and water, quick to come, slow to go
                let l0 = self.lp(0, white, 420.0);
                let l1 = self.lp(1, white, 3000.0 - 1500.0 * (time / 0.6).min(1.0));
                let env = (time / 0.05).min(1.0) * (-(time - 0.05).max(0.0) / 0.34).exp();
                (l1 - l0) * env * 1.1
            }
            ShotKind::Conch => {
                if time > 3.2 {
                    return None;
                }
                // The pu: one long note, scooped up to at the start, brassy, a little breath
                let scoop = 1.0 - 0.045 * (-time / 0.1).exp();
                let waver = 1.0 + 0.004 * (time * 5.2 * TAU_F).sin() * ((time - 0.8) / 0.8).clamp(0.0, 1.0);
                self.phase = (self.phase + 247.0 * scoop * waver * dt).fract();
                let p = self.phase * TAU_F;
                let swell = smooth01(time / 0.35) * (1.0 - smooth01((time - 2.3) / 0.9));
                // (the harder it is blown the brighter it is)
                let bright = swell * swell;
                let tone = p.sin() + (0.5 + 0.3 * bright) * (2.0 * p).sin() + (0.2 + 0.35 * bright) * (3.0 * p).sin() + 0.28 * bright * (4.0 * p).sin() + 0.15 * bright * (5.0 * p).sin();
                let l0 = self.lp(0, white, 1300.0);
                (tone * 0.3 + l0 * 0.25) * swell * 0.62
            }
            ShotKind::Reply => {
                // Another tern answering: the player's call, shorter, at its own pitch, from away off
                let (local, length, f0, f1) = if time < 0.345 {
                    let k = (time / 0.115).floor();
                    (time - k * 0.115, 0.075, 3500.0 - k * 150.0, 2650.0 - k * 120.0)
                } else if time < 0.62 {
                    (time - 0.37, 0.22, 3250.0, 2450.0)
                } else {
                    return None;
                };
                if local < 0.0 || local > length {
                    return Some(0.0);
                }
                let x = local / length;
                let freq = (f0 + (f1 - f0) * x + 80.0 * (local * 60.0 * TAU_F).sin()) * size;
                self.phase = (self.phase + freq * dt).fract();
                let p = self.phase * TAU_F;
                let env = (x * 10.0).min(1.0) * (1.0 - x).powf(1.4);
                (p.sin() + 0.3 * (2.0 * p).sin() + 0.1 * (3.0 * p).sin()) * env * 0.26
            }
        };
        Some(out.clamp(-1.0, 1.0))
    }
}
mono_source!(ShotDecoder);

impl Decodable for Shot {
    type Decoder = ShotDecoder;
    fn decoder(&self) -> ShotDecoder {
        ShotDecoder { shot: self.clone(), t: 0, noise: Noise(0x1B87_3593 ^ (self.size.to_bits() | 1)), low: [0.0; 8], phase: 0.0, drip: (0.0, 0.0, 2000.0) }
    }
}

/// Writes `seconds` of a decoder to a 16-bit mono WAV (`MUSIC_DUMP`, for checking levels).
pub fn dump(path: &str, samples: impl Iterator<Item = f32>, seconds: f32) {
    let n = (seconds * RATE as f32) as usize;
    let data: Vec<i16> = samples.take(n).map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    let mut out = Vec::with_capacity(44 + data.len() * 2);
    let bytes = (data.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for v in data {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let _ = std::fs::write(path, out);
}
