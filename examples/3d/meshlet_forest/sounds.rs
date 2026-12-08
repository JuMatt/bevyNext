//! The flight game's sounds, synthesised as they play (no audio files): wind that rises with
//! the bird's speed, a gentle island tune, and the tropicbird's call at take-off.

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
