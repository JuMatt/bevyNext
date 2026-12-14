//! The land's relief and light around the camera, far finer than the elevation model's 30 m
//! cells: a streamed map in two levels, 4 m a texel over 8 km and 12 m over 24.
//!
//! What a photograph of these mountains shows from any distance is their carving: gullies and
//! spurs a few metres across, each with its lit and its shaded side, and black shadows with sharp
//! edges. The terrain's mesh cannot hold that past a few hundred metres (its triangles are 15, 30
//! and 60 m wide), and the island's lighting bake (`tahiti::lighting_bake`) has one sample in
//! 30 m, so far mountains were smooth shapes under soft blobs of shade.
//!
//! Worker threads trace it instead, tile by tile, nearest first, from the same ground the mesh is
//! made of (`Dem::ground_at`, its erosion and crests included). Each texel holds:
//!
//! - the ground's normal (x, z);
//! - how deep it lies in the sun's shadow: the ray towards the sun is walked over the land, and
//!   the most the land stands above it is kept, in metres, over the width of the penumbra that
//!   far from what casts it. Zero is the shadow's edge, below zero is sunlit. A distance and not a
//!   yes or no, so that the edge stays sharp however much the texture is magnified, and a tree's
//!   crown can ask for its own height above the ground;
//! - the share of the sky it sees, from the horizon in eight directions.
//!
//! The graphics card reads one texel a pixel: nothing is traced per frame, so it costs next to
//! nothing there. The textures wrap: a tile's place is its map position modulo the map's side, so
//! a camera that moves only has new tiles traced at the edge. A tile that is not ready holds
//! zeros, and the shaders fall back to the 30 m bake where the sky's share is zero.

use crate::{origin::MapOrigin, tahiti};
use bevy::{
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    platform::collections::HashMap,
    prelude::*,
    render::{
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension, TextureFormat,
            TextureUsages,
        },
        renderer::RenderQueue,
        texture::GpuImage,
        MainWorld, Render, RenderApp, RenderSystems,
    },
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::sync::{Arc, RwLock};

/// Metres a texel of each level. (The shaders have the same: `RELIEF_SPACING`.)
pub const SPACING: [f32; 2] = [4.0, 12.0];
/// Texels along a level's side, and along a tile's. (`RELIEF_SIDE`, `RELIEF_TILE`)
pub const SIDE: usize = 2048;
pub const TILE: usize = 128;
/// Tiles along a level's side.
const TILES: i32 = (SIDE / TILE) as i32;
/// Tiles kept ready each way from the camera's own: one short of the half, so that a tile is never
/// wanted at both ends of the wrap.
const REACH: i32 = TILES / 2 - 1;
/// Tiles worked on at once.
const AT_ONCE: usize = 9;
/// Heights read round a tile for its light, in texels, from the tiles next to it: what stands
/// further off is read from the elevation model.
const MARGIN: usize = TILE;

/// The two levels' textures.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct ReliefMaps([Handle<Image>; 2]);

/// The same, for the terrain's and the trees' materials, which are made in several places.
static MAPS: std::sync::OnceLock<[Handle<Image>; 2]> = std::sync::OnceLock::new();

/// The texture of a level: 0 the finer.
pub fn map(level: usize) -> Handle<Image> {
    MAPS.get().expect("ReliefPlugin is added before the materials are made")[level].clone()
}

/// The highest ground in blocks of 4, 8, 16... cells of the elevation model, for rays that go far.
struct Pyramid {
    levels: Vec<(usize, usize, Vec<f32>)>,
    corner: Vec2,
    cell: Vec2,
}

/// The smallest block, in cells, as a power of two.
const FIRST_BLOCK: u32 = 2;

impl Pyramid {
    fn new(dem: &tahiti::Dem) -> Self {
        let cell = Vec2::new(dem.east, dem.south);
        let corner = -dem.half_extent();
        let side = 1usize << FIRST_BLOCK;
        let (w, h) = (dem.width.div_ceil(side), dem.height.div_ceil(side));
        let mut first = vec![0.0f32; w * h];
        let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        let rows = h.div_ceil(threads);
        std::thread::scope(|scope| {
            for (t, part) in first.chunks_mut(w * rows).enumerate() {
                scope.spawn(move || {
                    for (k, v) in part.iter_mut().enumerate() {
                        let (bi, bj) = (k % w, t * rows + k / w);
                        for j in 0..side {
                            for i in 0..side {
                                let p = corner + Vec2::new((bi * side + i) as f32 + 0.5, (bj * side + j) as f32 + 0.5) * cell;
                                *v = v.max(dem.model(p.x, p.y));
                            }
                        }
                    }
                });
            }
        });
        let mut levels = vec![(w, h, first)];
        while levels.len() < 6 {
            let (pw, ph, prev) = levels.last().unwrap();
            let (cw, ch) = (pw.div_ceil(2), ph.div_ceil(2));
            let mut level = vec![0.0f32; cw * ch];
            for (k, v) in level.iter_mut().enumerate() {
                let (i, j) = (k % cw * 2, k / cw * 2);
                let (i1, j1) = ((i + 1).min(pw - 1), (j + 1).min(ph - 1));
                *v = prev[j * pw + i].max(prev[j * pw + i1]).max(prev[j1 * pw + i]).max(prev[j1 * pw + i1]);
            }
            levels.push((cw, ch, level));
        }
        Self { levels, corner, cell }
    }

    /// About the highest ground within `reach` metres of a map point: blocks of about that size,
    /// interpolated, so that a shadow's edge is no staircase of blocks.
    fn highest_near(&self, p: Vec2, reach: f32) -> f32 {
        let blocks = (reach / (self.cell.x * (1u32 << FIRST_BLOCK) as f32)).max(1.0);
        let l = (blocks.log2() as usize).min(self.levels.len() - 1);
        let (w, h, level) = &self.levels[l];
        let size = self.cell * (1u32 << (FIRST_BLOCK + l as u32)) as f32;
        let at = (p - self.corner) / size - 0.5;
        let (x0, z0) = (at.x.floor(), at.y.floor());
        let (fx, fz) = (at.x - x0, at.y - z0);
        let read = |x: f32, z: f32| {
            if x < 0.0 || z < 0.0 || x >= *w as f32 || z >= *h as f32 { 0.0 } else { level[z as usize * w + x as usize] }
        };
        let top = read(x0, z0) + (read(x0 + 1.0, z0) - read(x0, z0)) * fx;
        let bottom = read(x0, z0 + 1.0) + (read(x0 + 1.0, z0 + 1.0) - read(x0, z0 + 1.0)) * fx;
        top + (bottom - top) * fz
    }
}

/// A tile's place on the map, in tiles from its origin, and its level.
type Key = (usize, i32, i32);

/// Where a tile stands in its wrapping level.
fn slot((_, x, z): Key) -> (usize, usize) {
    (x.rem_euclid(TILES) as usize, z.rem_euclid(TILES) as usize)
}

/// The map point of a tile's first texel's centre.
fn corner((level, x, z): Key) -> Vec2 {
    (Vec2::new(x as f32, z as f32) * TILE as f32 + 0.5) * SPACING[level]
}

/// A tile's ground, `TILE` x `TILE` heights.
type Ground = Arc<Vec<f32>>;

/// What a worker comes back with.
enum Done {
    Ground(Key, Vec<f32>),
    Lit { key: Key, sun: Vec3, texels: Vec<u8> },
}

#[derive(Resource)]
struct Relief {
    pyramid: Arc<RwLock<Option<Arc<Pyramid>>>>,
    pyramid_task: Option<Task<Pyramid>>,
    /// What each slot of each level shows, and the sun it was lit for (`None`: zeros).
    shown: HashMap<(usize, usize, usize), (Key, Vec3)>,
    /// The ground of every tile wanted and of the ring round them, which casts shade on them.
    ground: HashMap<Key, Ground>,
    /// Work under way: for which tile, and whether it is its light (or its ground).
    tasks: Vec<(Key, bool, Task<Done>)>,
    uploads: Vec<(usize, usize, usize, Vec<u8>)>,
    started: Option<std::time::Instant>,
    announced: bool,
}

/// Tiles to write into the textures, in the render world.
#[derive(Resource, Default)]
struct Uploads(Vec<(usize, usize, usize, Vec<u8>)>);

pub struct ReliefPlugin;

impl Plugin for ReliefPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let maps = ReliefMaps([0, 1].map(|_| {
            let mut image = Image::new_fill(
                Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 },
                TextureDimension::D2,
                &[0; 8],
                TextureFormat::Rgba16Float,
                bevy::asset::RenderAssetUsages::RENDER_WORLD,
            );
            image.texture_descriptor.usage |= TextureUsages::COPY_DST;
            image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                ..default()
            });
            images.add(image)
        }));
        let _ = MAPS.set(maps.0.clone());
        app.insert_resource(maps)
            .insert_resource(Relief {
                pyramid: default(),
                pyramid_task: None,
                shown: default(),
                ground: default(),
                tasks: Vec::new(),
                uploads: Vec::new(),
                started: None,
                announced: false,
            })
            .add_plugins(ExtractResourcePlugin::<ReliefMaps>::default())
            .add_systems(Update, stream);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<Uploads>()
            .add_systems(bevy::render::ExtractSchedule, |mut main: ResMut<MainWorld>, mut uploads: ResMut<Uploads>| {
                if let Some(mut relief) = main.get_resource_mut::<Relief>() {
                    uploads.0.append(&mut relief.uploads);
                }
            })
            .add_systems(Render, write_tiles.in_set(RenderSystems::PrepareResources));
    }
}

fn write_tiles(mut uploads: ResMut<Uploads>, maps: Option<Res<ReliefMaps>>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some(maps) = maps else { return };
    if uploads.0.is_empty() || maps.0.iter().any(|m| images.get(m).is_none()) {
        return;
    }
    // (a few a frame: each is 128 KB)
    let count = uploads.0.len().min(24);
    for (level, x, z, texels) in uploads.0.drain(..count) {
        let image = images.get(&maps.0[level]).unwrap();
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d { x: (x * TILE) as u32, y: (z * TILE) as u32, z: 0 },
                aspect: TextureAspect::All,
            },
            &texels,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(TILE as u32 * 8), rows_per_image: None },
            Extent3d { width: TILE as u32, height: TILE as u32, depth_or_array_layers: 1 },
        );
    }
}

/// How far the sun may move before a tile is lit again, as the cosine of 1.5 degrees.
const SUN_MOVED: f32 = 0.99966;

fn stream(
    mut relief: ResMut<Relief>,
    island: Option<Res<tahiti::Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    lights: Query<(&GlobalTransform, &DirectionalLight)>,
    origin: Res<MapOrigin>,
    mut steady: Local<Option<(Vec3, f32)>>,
    time: Res<Time<Real>>,
    mut changed: ResMut<crate::voxel_light::Changed>,
) {
    let (Some(island), Some(camera), Some((sun, light))) = (island, cameras.iter().next(), lights.iter().next()) else {
        return;
    };
    if crate::env_or("RELIEF", 1u8) == 0 {
        return;
    }
    let relief = &mut *relief;
    let pool = AsyncComputeTaskPool::get();
    let started = *relief.started.get_or_insert_with(std::time::Instant::now);
    // The blocks of highest ground, once
    let pyramid = relief.pyramid.read().unwrap().clone();
    let Some(pyramid) = pyramid else {
        let dem = island.dem.clone();
        let task = relief.pyramid_task.get_or_insert_with(|| pool.spawn(async move { Pyramid::new(&dem) }));
        if let Some(done) = block_on(future::poll_once(task)) {
            *relief.pyramid.write().unwrap() = Some(Arc::new(done));
            relief.pyramid_task = None;
        }
        return;
    };
    // The sun, once it has stayed where it is for a moment (lightning turns the light for a few
    // frames; a chapter's start swings it), and not a night's glow from overhead
    let towards = Vec3::from(sun.back());
    let faint = light.illuminance < light_consts::lux::RAW_SUNLIGHT * 0.03;
    let (held, since) = steady.get_or_insert((towards, 0.0));
    if held.dot(towards) < 0.99999 {
        // (a sun that creeps is followed; one that has jumped is waited for)
        if held.dot(towards) < 0.999 {
            *since = 0.0;
        }
        *held = towards;
    }
    *since += time.delta_secs();
    if *since < 0.3 || faint || towards.y < 0.01 {
        return;
    }
    let eye = origin.map(camera.translation()).xz();

    // What the workers have finished
    let mut k = 0;
    while k < relief.tasks.len() {
        let Some(done) = block_on(future::poll_once(&mut relief.tasks[k].2)) else {
            k += 1;
            continue;
        };
        relief.tasks.swap_remove(k);
        match done {
            Done::Ground(key, ground) => {
                relief.ground.insert(key, Arc::new(ground));
            }
            // (unless the camera has gone and the place is another tile's by now)
            Done::Lit { key, sun, texels } if wanted(key, eye, REACH) => {
                let (x, z) = slot(key);
                relief.shown.insert((key.0, x, z), (key, sun));
                let low = Vec2::new(key.1 as f32, key.2 as f32) * TILE as f32 * SPACING[key.0];
                changed.0.push(Rect::from_corners(low, low + TILE as f32 * SPACING[key.0]));
                relief.uploads.push((key.0, x, z, texels));
            }
            Done::Lit { .. } => {}
        }
    }

    // The tiles wanted, nearest first, with those that show another place cleared at once
    let mut missing: Vec<(f32, Key)> = Vec::new();
    for level in 0..SPACING.len() {
        let size = TILE as f32 * SPACING[level];
        let centre = (eye / size).floor();
        for dz in -REACH..=REACH {
            for dx in -REACH..=REACH {
                let key = (level, centre.x as i32 + dx, centre.y as i32 + dz);
                let (x, z) = slot(key);
                let ready = match relief.shown.get(&(level, x, z)) {
                    Some((shown, _)) if *shown != key => {
                        relief.shown.remove(&(level, x, z));
                        relief.uploads.push((level, x, z, vec![0; TILE * TILE * 8]));
                        false
                    }
                    Some((_, sun)) => sun.dot(towards) > SUN_MOVED,
                    None => false,
                };
                if !ready && !relief.tasks.iter().any(|(k, light, _)| *light && *k == key) {
                    let d = ((corner(key) + size * 0.5) - eye).length();
                    // (the finer level first, as far as it goes)
                    missing.push((d + level as f32 * 1500.0, key));
                }
            }
        }
    }
    relief.ground.retain(|key, _| wanted(*key, eye, REACH + 2));
    if missing.is_empty() && relief.tasks.is_empty() && !relief.announced {
        relief.announced = true;
        info!("Relief: {} tiles traced in {:.1} s.", relief.shown.len(), started.elapsed().as_secs_f32());
    }
    missing.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (_, key) in missing {
        if relief.tasks.len() >= AT_ONCE {
            break;
        }
        // Its ground and its neighbours' first
        let round = (0..9).map(|k| (key.0, key.1 + k % 3 - 1, key.2 + k / 3 - 1));
        let mut grounds = Vec::with_capacity(9);
        for near in round {
            if let Some(ground) = relief.ground.get(&near) {
                grounds.push(ground.clone());
            } else if relief.tasks.len() < AT_ONCE && !relief.tasks.iter().any(|(k, light, _)| !*light && *k == near) {
                let dem = island.dem.clone();
                relief.tasks.push((near, false, pool.spawn(async move { Done::Ground(near, tile_ground(&dem, near)) })));
            }
        }
        if grounds.len() == 9 && relief.tasks.len() < AT_ONCE {
            let pyramid = pyramid.clone();
            relief.tasks.push((
                key,
                true,
                pool.spawn(async move { Done::Lit { key, sun: towards, texels: light_tile(&grounds, &pyramid, key, towards) } }),
            ));
        }
    }
}

/// Whether a tile is within `reach` tiles of the camera's.
fn wanted((level, x, z): Key, eye: Vec2, reach: i32) -> bool {
    let centre = (eye / (TILE as f32 * SPACING[level])).floor();
    (x - centre.x as i32).abs() <= reach && (z - centre.y as i32).abs() <= reach
}

const WIDE: usize = TILE + 2 * MARGIN;

/// The ground of a tile.
fn tile_ground(dem: &tahiti::Dem, key: Key) -> Vec<f32> {
    let (first, spacing) = (corner(key), SPACING[key.0]);
    (0..TILE * TILE)
        .map(|k| {
            let p = first + Vec2::new((k % TILE) as f32, (k / TILE) as f32) * spacing;
            // (the sea is flat, whatever its bed)
            dem.ground_at(p.x, p.y, spacing).max(0.0)
        })
        .collect()
}

/// The light on a tile: normals, the sun's shadow, the sky (see the module's notes), as half
/// floats.
fn light_tile(grounds: &[Ground], pyramid: &Pyramid, key: Key, towards: Vec3) -> Vec<u8> {
    let spacing = SPACING[key.0];
    // The nine tiles as one
    let mut heights = vec![0.0f32; WIDE * WIDE];
    for (n, ground) in grounds.iter().enumerate() {
        for (j, row) in ground.chunks_exact(TILE).enumerate() {
            let at = ((n / 3) * TILE + j) * WIDE + (n % 3) * TILE;
            heights[at..at + TILE].copy_from_slice(row);
        }
    }
    let heights = &heights;
    let first = corner(key);
    let read = |x: f32, z: f32| -> f32 {
        let (x0, z0) = (x.floor().clamp(0.0, WIDE as f32 - 2.0), z.floor().clamp(0.0, WIDE as f32 - 2.0));
        let (fx, fz) = ((x - x0).clamp(0.0, 1.0), (z - z0).clamp(0.0, 1.0));
        let k = z0 as usize * WIDE + x0 as usize;
        let top = heights[k] + (heights[k + 1] - heights[k]) * fx;
        let bottom = heights[k + WIDE] + (heights[k + WIDE + 1] - heights[k + WIDE]) * fx;
        top + (bottom - top) * fz
    };
    let flat = Vec2::new(towards.x, towards.z);
    let rise = towards.y / flat.length().max(1e-4);
    let along = flat.normalize_or(Vec2::X);
    const HIGHEST: f32 = 2300.0;
    const AROUND: usize = 8;
    let compass: [Vec2; AROUND] = std::array::from_fn(|k| Vec2::from_angle((k as f32 + 0.5) * std::f32::consts::TAU / AROUND as f32));
    // How far each step of a horizon looks, in texels, while the tile's margin has the ground
    const NEAR: [f32; 10] = [1.0, 2.0, 3.5, 6.0, 10.0, 16.0, 26.0, 42.0, 64.0, 92.0];
    let mut out = Vec::with_capacity(TILE * TILE * 8);
    for j in 0..TILE {
        for i in 0..TILE {
            let (u, v) = ((MARGIN + i) as f32, (MARGIN + j) as f32);
            let k = (MARGIN + j) * WIDE + MARGIN + i;
            let here = heights[k];
            let (dx, dz) = (heights[k + 1] - heights[k - 1], heights[k + WIDE] - heights[k - WIDE]);
            let normal = Vec3::new(-dx, 2.0 * spacing, -dz).normalize();
            let place = first + Vec2::new(i as f32, j as f32) * spacing;

            // The sun: how far the land stands above the ray, at its worst, over the penumbra's
            // width there. (the disc is half a degree across: a hundredth of the way to what
            // casts the shadow; drawn a little sharper, and never narrower than a texel's share)
            let soft = |t: f32| 0.35 * spacing + 0.006 * t;
            let mut deepest = f32::MIN;
            let reach = MARGIN as f32 - 2.0;
            let mut t = 1.0;
            while t < reach {
                let d = t * spacing;
                let over = read(u + along.x * t, v + along.y * t) - here - d * rise;
                deepest = deepest.max(over / soft(d));
                if d * rise > HIGHEST - here {
                    break;
                }
                t += (t * 0.06).max(1.0);
            }
            let mut d = reach * spacing;
            while d * rise < HIGHEST - here && d < 45_000.0 {
                let step = (d * 0.07).max(45.0);
                let over = pyramid.highest_near(place + along * d, step) - here - d * rise;
                deepest = deepest.max(over / soft(d));
                d += step;
            }

            // The sky: what is left of it above the horizon each way
            let mut open = 0.0;
            for way in compass {
                let mut steepest = 0.0f32;
                for step in NEAR {
                    let up = read(u + way.x * step, v + way.y * step) - here;
                    steepest = steepest.max(up / (step * spacing));
                }
                let mut d = MARGIN as f32 * spacing * 1.5;
                for _ in 0..5 {
                    let up = pyramid.highest_near(place + way * d, d * 0.3) - here;
                    steepest = steepest.max(up / d);
                    d *= 1.7;
                }
                // (cosine-weighted: the square of the horizon's cosine)
                open += 1.0 / (1.0 + steepest * steepest);
            }
            let sky = (open / AROUND as f32).clamp(0.06, 1.0);
            for value in [normal.x, normal.z, deepest.clamp(-200.0, 200.0), sky] {
                let mut half = crate::half_float(value.abs());
                half[1] |= if value < 0.0 { 0x80 } else { 0 };
                out.extend_from_slice(&half);
            }
        }
    }
    out
}
