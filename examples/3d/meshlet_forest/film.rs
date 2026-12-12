//! A film of a flight, every frame of it, for what only shows in motion: a tree that changes its
//! level of detail, a shadow map drawn again, plants that appear.
//!
//! `FILM=frames[,fps[,shrink[,every]]]` (240, 30, 2, 1: one frame kept out of so many), with `SCREENSHOT=path.png`, `STILL_IMAGE=1` and, for
//! the flight, `GAME_POSE` and `GAME_AUTO`: after the warm-up the game's clock goes forward by one
//! frame's time a frame, however long a frame takes to draw and to save, and every frame is kept:
//! in `path.rgb` (8 bits a channel, one frame after the other, `shrink` times smaller each way),
//! with its size and where the camera was in `path.txt`. `docs/trade_wind/pops.py` finds in it
//! what changes from one frame to the next.

use crate::{env_or, metalfx, origin::MapOrigin, Config, Phase};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    time::TimeUpdateStrategy,
};
use std::{
    io::{Seek, SeekFrom, Write},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};

/// Whether a film is asked for.
pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("FILM").is_some())
}

/// Whether the film is being taken: until then the bird waits where it was put, so that one film
/// has the same flight as the next (`game::autopilot`).
static ROLLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn waiting() -> bool {
    on() && !ROLLING.load(Ordering::Relaxed)
}

struct Film {
    frames: usize,
    taken: usize,
    every: usize,
    /// Frames since the start.
    gone: usize,
    written: Arc<AtomicUsize>,
    writer: SyncSender<(usize, Image)>,
    /// Frames since the last one was taken.
    waited: usize,
    places: String,
    path: String,
}

impl Film {
    fn new(path: &str) -> (Self, Duration) {
        let text = env_or("FILM", String::new());
        let mut parts = text.split(',').filter_map(|p| p.trim().parse::<f32>().ok());
        let frames = parts.next().unwrap_or(240.0) as usize;
        let fps = parts.next().unwrap_or(30.0);
        let shrink = parts.next().unwrap_or(2.0).max(1.0) as usize;
        let every = parts.next().unwrap_or(1.0).max(1.0) as usize;
        let written = Arc::new(AtomicUsize::new(0));
        // (a few frames at most wait to be written: past that the game waits for the disk)
        let (writer, frames_in) = sync_channel::<(usize, Image)>(3);
        let path = path.replace(".png", "");
        let (file, done) = (format!("{path}.rgb"), written.clone());
        std::thread::spawn(move || {
            let mut file = std::fs::File::create(file).expect("the film's file can be made");
            for (k, image) in frames_in {
                let Ok(picture) = image.try_into_dynamic() else { continue };
                let picture = picture.to_rgb8();
                let (w, h) = (picture.width() as usize / shrink, picture.height() as usize / shrink);
                let (stride, source) = (picture.width() as usize * 3, picture.as_raw());
                let mut small = vec![0u8; w * h * 3];
                for y in 0..h {
                    for x in 0..w {
                        for c in 0..3 {
                            let mut sum = 0u32;
                            for j in 0..shrink {
                                for i in 0..shrink {
                                    sum += source[(y * shrink + j) * stride + (x * shrink + i) * 3 + c] as u32;
                                }
                            }
                            small[(y * w + x) * 3 + c] = (sum / (shrink * shrink) as u32) as u8;
                        }
                    }
                }
                let _ = file.seek(SeekFrom::Start((k * small.len()) as u64)).and_then(|_| file.write_all(&small));
                if done.fetch_add(1, Ordering::Relaxed) == 0 {
                    println!("Film: {w} x {h}, {fps} frames a second.");
                }
            }
        });
        let film = Self { frames, taken: 0, every, gone: 0, written, writer, waited: 0, places: String::new(), path };
        (film, Duration::from_secs_f32(1.0 / fps))
    }
}

pub struct FilmPlugin;

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        if on() {
            app.add_systems(Last, record);
        }
    }
}

fn record(
    mut commands: Commands,
    config: Res<Config>,
    phase: Option<Res<Phase>>,
    images: Option<Res<metalfx::MetalFxImages>>,
    mut started: Local<Option<Instant>>,
    mut film: Local<Option<Film>>,
    cameras: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    origin: Res<MapOrigin>,
    mut exit: MessageWriter<AppExit>,
) {
    let (Some(Phase::Ready), Some(path)) = (phase.as_deref(), &config.screenshot) else {
        return;
    };
    let started = started.get_or_insert_with(Instant::now);
    if started.elapsed().as_secs_f32() < config.warmup_secs {
        return;
    }
    if film.is_none() {
        let (new, step) = Film::new(path);
        commands.insert_resource(TimeUpdateStrategy::ManualDuration(step));
        ROLLING.store(true, Ordering::Relaxed);
        *film = Some(new);
        return;
    }
    let film = film.as_mut().unwrap();
    if film.taken == film.frames {
        film.waited += 1;
        if film.written.load(Ordering::Relaxed) >= film.frames || film.waited > 300 {
            let _ = std::fs::write(format!("{}.txt", film.path), &film.places);
            println!("Film: {} frames of {} written.", film.written.load(Ordering::Relaxed), film.frames);
            exit.write(AppExit::Success);
        }
        return;
    }
    film.gone += 1;
    if (film.gone - 1) % film.every != 0 {
        return;
    }
    let still = match &images {
        Some(images) => Screenshot::image(images.shown.as_ref().unwrap_or(&images.input).clone()),
        None => Screenshot::primary_window(),
    };
    let (k, writer) = (film.taken, film.writer.clone());
    if std::env::var_os("STREAM_LOG").is_some() {
        info!("STREAM_LOG: film {k}");
    }
    commands.spawn(still).observe(move |taken: On<ScreenshotCaptured>| {
        let _ = writer.send((k, taken.image.clone()));
    });
    // Where the camera is: its place on the map, its axes, its field of view
    if let Some((at, projection)) = cameras.iter().next() {
        let place = origin.map(at.translation());
        let (right, up, back) = (at.right(), at.up(), at.back());
        let fov = if let Projection::Perspective(p) = projection { p.fov } else { 0.0 };
        film.places.push_str(&format!(
            "{k} {:.4} {:.4} {:.4} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {fov:.5}\n",
            place.x, place.y, place.z, right.x, right.y, right.z, up.x, up.y, up.z, back.x, back.y, back.z
        ));
    }
    film.taken += 1;
}
