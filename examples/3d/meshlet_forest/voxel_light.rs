//! Light from voxels: how much of the sky each place round the camera sees past the trees and the land,
//! and how much light the sunlit ones send it, worked out by rays through a coarse map of what stands there.
//!
//! What it takes the place of is baked: a share of the sky and one bounce for each 30 m of land, that know
//! of no tree, beside screen-space light within six metres. Between the two lies what a forest's light is
//! made of: the shade of a gap between crowns, a clearing, the green that a sunlit tree throws on the next.
//!
//! The voxels lie over the ground, not in level layers: sixteen of two and a half metres, up to forty, over
//! every column of land, wherever that is. So the map is five levels round the camera (columns of 2, 4, 8, 16
//! and 32 m, 128 each way) and holds for each column how high its ground is and of what colour, and for each
//! voxel how dense the foliage in it and of what colour. Tiles of 16 x 16 columns are filled on worker threads
//! from the plants as they stand, the coarse ones and the nearest first; the textures wrap, as the relief's do
//! (`relief.rs`).
//!
//! On the graphics card each voxel is a probe as well (`trade_wind_voxels.wesl`): sixty-four rays go out from
//! it, eight at a time, and what they find is averaged. A few tiles have their turn each frame, until all have
//! had theirs; then nothing more is done until the camera gets to new ground, or the sun has moved, or a map
//! the rays look things up in has changed (`Changed`). A tile is shown once it and those round it have their
//! light, and comes in over half a second in place of the next coarser level, or of what is baked. What is kept
//! of it are the share of the sky, and where from (a first-order spherical harmonic), and the light of the sun
//! from what it falls on. The materials look it up (`voxel_light` in `trade_wind_land.wesl`).
//!
//! Off it costs nothing but its memory; `GameSettings::voxel_light` says whether it is on. `VOXEL_LOG=1` logs
//! how far each level is.

use super::{
    canopy_shade, env_or,
    origin::MapOrigin,
    relief,
    tahiti::{self, Forest, Sort, GROWN},
};
use bevy::{
    asset::{uuid_handle, RenderAssetUsages},
    core_pipeline::{core_3d::main_opaque_pass_3d, schedule::Core3d},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    platform::collections::HashMap,
    prelude::*,
    render::{
        render_asset::RenderAssets,
        render_resource::{binding_types::*, *},
        renderer::{RenderContext, RenderDevice, RenderQueue},
        texture::GpuImage,
        MainWorld, Render, RenderApp, RenderStartup, RenderSystems,
    },
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// How high each column's ground is (a layer a level; one more whose first texel says whether the light is in
/// use, and further ones how far each tile is shown: `SHOWN`).
pub const GROUND: Handle<Image> = uuid_handle!("8b0c3f5a-3e0f-4b8e-9d54-1f3f4c0a7e21");
/// Its colour.
const FLOOR: Handle<Image> = uuid_handle!("8b0c3f5a-3e0f-4b8e-9d54-1f3f4c0a7e22");
/// What stands over it: its colour, and how dense it is.
const MATTER: Handle<Image> = uuid_handle!("8b0c3f5a-3e0f-4b8e-9d54-1f3f4c0a7e23");
/// The light: what the sun sends by way of what it falls on (rgb), the share of the sky (a); and the way the
/// sky is seen (xyz), and how bright what hides it is in the sky's light (w).
pub const SUNLIT: Handle<Image> = uuid_handle!("8b0c3f5a-3e0f-4b8e-9d54-1f3f4c0a7e24");
pub const SKY: Handle<Image> = uuid_handle!("8b0c3f5a-3e0f-4b8e-9d54-1f3f4c0a7e25");

/// Metres a column of each level. (The shaders have the same: `VOXEL_SPACING`.)
pub const SPACING: [f32; 5] = [2.0, 4.0, 8.0, 16.0, 32.0];
const LEVELS: usize = SPACING.len();
/// Columns along a level's side, and along a tile's.
const SIDE: usize = 128;
const TILE: usize = 16;
const TILES: i32 = (SIDE / TILE) as i32;
/// Tiles kept each way from the camera's own.
const REACH: i32 = TILES / 2 - 1;
/// Voxels over a column, and metres each.
const LAYERS: usize = 16;
const LAYER: f32 = 2.5;
/// What the ground's texels hold: heights from `LOW` metres up, over `RANGE` metres.
const LOW: f32 = -100.0;
const RANGE: f32 = 2500.0;
/// The densest foliage a voxel can hold, as what it takes of a ray over a metre (the rest to the power e).
const DENSEST: f32 = 0.8;
/// Tiles filled at once.
const AT_ONCE: usize = 5;
/// The most whose probes send rays in a frame: so many behind a loading screen, where nobody sees how long a frame
/// takes; `MANY` while the camera gets to new ground, hundreds being new; else four (`VOXEL_JOBS`), at 0.3 ms each
/// on an M2 Pro. (The shader has the same: `Work::jobs`.)
const JOBS: usize = 32;
const MANY: usize = 8;
/// Rounds of eight rays until a probe has sent them all.
const ROUNDS: u32 = 8;

/// Where the last layer of `GROUND` has how far each tile is shown: eight by eight texels a level, one level
/// under the other. (`voxel_light` in `trade_wind_land.wesl`)
const SHOWN: u32 = 8;
/// Frames in which a tile comes in.
const COMES_IN: u16 = 16;
/// How far the sun goes at once when another hour is chosen, at the least: the cosine of five degrees.
const ANOTHER_HOUR: f32 = 0.9962;

type Key = (usize, i32, i32);

fn slot((level, x, z): Key) -> usize {
    level * (TILES * TILES) as usize + (z.rem_euclid(TILES) * TILES + x.rem_euclid(TILES)) as usize
}

fn size(level: usize) -> f32 {
    TILE as f32 * SPACING[level]
}

// ---- What a plant is made of ---------------------------------------------------------------

/// Cells of a plant's crown, each way.
const CELLS: usize = 12;

/// How much of a ray a metre of a plant's crown takes, in cells over its box.
struct Crown {
    low: Vec3,
    size: Vec3,
    cells: Vec<f32>,
    /// The area of its leaves by layers of cells, from the foot up, in square metres.
    layers: [f32; CELLS],
    colour: Vec3,
}

/// The mean colours of the leaves, linear (`grow_trees.py`'s tiles), by sort.
fn leaf_colour(sort: Sort) -> Vec3 {
    match sort {
        Sort::Mape => Vec3::new(0.038, 0.060, 0.022),
        Sort::Purau => Vec3::new(0.064, 0.094, 0.032),
        Sort::Albizia => Vec3::new(0.066, 0.094, 0.037),
        Sort::Small => Vec3::new(0.050, 0.077, 0.027),
        Sort::Scrub => Vec3::new(0.060, 0.078, 0.029),
        Sort::Fern => Vec3::new(0.106, 0.116, 0.037),
    }
}

impl Crown {
    /// From the leaves of a grown plant.
    fn grown(name: &str, sort: Sort) -> Option<Self> {
        let root = std::env::var("BEVY_ASSET_ROOT").or_else(|_| std::env::var("CARGO_MANIFEST_DIR")).unwrap_or_else(|_| ".".into());
        let bytes = std::fs::read(format!("{root}/assets/trade_wind/grown/{name}.leaves")).ok()?;
        let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let float = |at: usize| word(at).map(f32::from_bits);
        let (count, length, patches) = (word(4)? as usize, float(8)?, word(12)? as usize);
        let first = 16 + patches * 4 + 4;
        let (points, triangles) = (word(first)? as usize, word(first + 4)? as usize);
        let vertices = first + 12 + triangles * 12;
        // (a leaf's area beside its length's square: a frond is leaflets with gaps between them)
        let area = length * length * if points > 40 { 0.22 } else { 0.33 };
        let stems: Vec<Vec3> = (0..count)
            .filter_map(|leaf| {
                let at = vertices + leaf * points * 32;
                Some(Vec3::new(float(at)?, float(at + 4)?, float(at + 8)?))
            })
            .collect();
        let (low, high) = stems.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        Some(Self::new(low - 0.2, high - low + 0.4, stems.iter().map(|&stem| (stem, area)), leaf_colour(sort)))
    }

    /// A palm's head: a wide, thin umbrella.
    fn palm(head: Vec4) -> Self {
        let low = head.truncate() - Vec3::new(head.w, 2.2, head.w);
        let leaves = (0..2000).map(|k| {
            let a = k as f32 * 2.399_963;
            let r = ((k as f32 + 0.5) / 2000.0).sqrt() * head.w * 0.95;
            (head.truncate() + Vec3::new(a.cos() * r, 0.8 - 2.6 * (r / head.w).powi(2), a.sin() * r), 0.022)
        });
        Self::new(low, Vec3::new(head.w * 2.0, 4.0, head.w * 2.0), leaves, Vec3::new(0.055, 0.075, 0.025))
    }

    fn new(low: Vec3, size: Vec3, leaves: impl Iterator<Item = (Vec3, f32)>, colour: Vec3) -> Self {
        let cell = size / CELLS as f32;
        let volume = cell.x * cell.y * cell.z;
        let mut cells = vec![0.0; CELLS * CELLS * CELLS];
        let mut layers = [0.0; CELLS];
        for (at, area) in leaves {
            let c = ((at - low) / cell).clamp(Vec3::ZERO, Vec3::splat(CELLS as f32 - 1.0)).as_uvec3();
            // (leaves lie every way: half their area is across a ray)
            cells[(c.y as usize * CELLS + c.z as usize) * CELLS + c.x as usize] += 0.5 * area / volume;
            layers[c.y as usize] += area;
        }
        Self { low, size, cells, layers, colour }
    }

    /// At a point of its own space, between its cells' middles.
    fn at(&self, p: Vec3) -> f32 {
        let q = (p - self.low) / self.size * CELLS as f32 - 0.5;
        if q.cmplt(Vec3::splat(-0.5)).any() || q.cmpgt(Vec3::splat(CELLS as f32 - 0.5)).any() {
            return 0.0;
        }
        let a = q.floor();
        let f = q - a;
        let mut sum = 0.0;
        for k in 0..8 {
            let o = Vec3::new((k & 1) as f32, (k >> 1 & 1) as f32, (k >> 2) as f32);
            let c = (a + o).clamp(Vec3::ZERO, Vec3::splat(CELLS as f32 - 1.0)).as_uvec3();
            let w = (Vec3::ONE - o + (o * 2.0 - 1.0) * f).element_product();
            sum += w * self.cells[(c.y as usize * CELLS + c.z as usize) * CELLS + c.x as usize];
        }
        sum
    }
}

// ---- The map of voxels ----------------------------------------------------------------------

struct Tile {
    key: Key,
    ground: Vec<u16>,
    floor: Vec<u8>,
    matter: Vec<u8>,
}

fn fill(key: Key, dem: &tahiti::Dem, crowns: &[Option<Crown>], plants: &[(usize, Arc<[Transform]>)]) -> Tile {
    let (level, x, z) = key;
    let spacing = SPACING[level];
    let corner = Vec2::new(x as f32, z as f32) * size(level);
    let column = |i: usize, j: usize| corner + (Vec2::new(i as f32, j as f32) + 0.5) * spacing;
    let mut heights = [0.0f32; TILE * TILE];
    let mut floor = vec![255u8; TILE * TILE * 4];
    for (k, height) in heights.iter_mut().enumerate() {
        let p = column(k % TILE, k / TILE);
        // (the sea lies over its bed)
        *height = dem.ground_at(p.x, p.y, spacing.max(4.0)).max(0.0);
        let colour = if dem.model(p.x, p.y) <= 0.5 {
            Vec3::new(0.02, 0.03, 0.035)
        } else {
            // (under trees, their litter and the small plants in it; in the open, grass)
            let litter = Vec3::new(0.045, 0.048, 0.026);
            let grass = Vec3::new(0.060, 0.085, 0.030);
            let ground = grass.lerp(litter, dem.forest_cover(p.x, p.y).clamp(0.0, 1.0));
            ground.lerp(Vec3::new(0.12, 0.1, 0.08), dem.mud(p.x, p.y).clamp(0.0, 1.0)).lerp(Vec3::new(0.5, 0.42, 0.3), dem.sand(p.x, p.y).clamp(0.0, 1.0))
        };
        for c in 0..3 {
            floor[k * 4 + c] = (colour[c] * 255.0).round() as u8;
        }
    }

    // (density, and colour times density)
    let mut dense = vec![Vec4::ZERO; TILE * TILE * LAYERS];
    let voxel = |i: usize, j: usize, k: usize| (k * TILE + j) * TILE + i;
    for (kind, stand) in plants {
        let Some(crown) = crowns.get(*kind).and_then(Option::as_ref) else { continue };
        for plant in stand.iter() {
            let scale = plant.scale;
            let wide = scale.x;
            let foot = plant.translation;
            if spacing <= 4.0 {
                // Each voxel's middle looked up in the crown
                let reach = crown.low.xz().abs().max((crown.low + crown.size).xz().abs()).max_element() * wide * 1.1 + spacing;
                let a = ((foot.xz() - reach - corner) / spacing - 0.5).ceil().max(Vec2::ZERO);
                let b = ((foot.xz() + reach - corner) / spacing - 0.5).floor().min(Vec2::splat(TILE as f32 - 1.0));
                if b.x < a.x || b.y < a.y {
                    continue;
                }
                let back = plant.rotation.inverse();
                for j in a.y as usize..=b.y as usize {
                    for i in a.x as usize..=b.x as usize {
                        let p = column(i, j);
                        for k in 0..LAYERS {
                            let y = heights[j * TILE + i] + (k as f32 + 0.5) * LAYER;
                            let there = crown.at(back * (Vec3::new(p.x, y, p.y) - foot) / scale);
                            // (a larger plant's leaves are no larger: they are further apart by the scale)
                            let there = there / scale.y;
                            if there > 0.0 {
                                dense[voxel(i, j, k)] += (crown.colour * there).extend(there);
                            }
                        }
                    }
                }
            } else {
                // Its leaves, layer by layer, shared out among the columns round it
                let at = (foot.xz() - corner) / spacing - 0.5;
                let first = at.floor();
                let f = at - first;
                for (c, area) in crown.layers.iter().enumerate() {
                    let y = foot.y + (crown.low.y + crown.size.y * (c as f32 + 0.5) / CELLS as f32) * scale.y;
                    for (dx, dz, w) in [(0, 0, (1.0 - f.x) * (1.0 - f.y)), (1, 0, f.x * (1.0 - f.y)), (0, 1, (1.0 - f.x) * f.y), (1, 1, f.x * f.y)] {
                        let (i, j) = (first.x as i32 + dx, first.y as i32 + dz);
                        if i < 0 || j < 0 || i >= TILE as i32 || j >= TILE as i32 {
                            continue;
                        }
                        let (i, j) = (i as usize, j as usize);
                        // (over the ground where it stands, whatever the column's middle is at)
                        let k = ((y - foot.y) / LAYER).clamp(0.0, LAYERS as f32 - 1.0) as usize;
                        let there = 0.5 * area * wide * wide * w / (spacing * spacing * LAYER);
                        dense[voxel(i, j, k)] += (crown.colour * there).extend(there);
                    }
                }
            }
        }
    }
    let mut matter = vec![0u8; dense.len() * 4];
    for (out, d) in matter.chunks_exact_mut(4).zip(&dense) {
        if d.w > 0.0 {
            // (colours as their root, for the dark ones' sake)
            let colour = (d.truncate() / d.w).max(Vec3::ZERO).map(f32::sqrt);
            for c in 0..3 {
                out[c] = (colour[c] * 255.0).round().min(255.0) as u8;
            }
            out[3] = ((d.w / DENSEST).min(1.0) * 255.0).round() as u8;
        }
    }
    Tile {
        key,
        ground: heights.iter().map(|h| (((h - LOW) / RANGE).clamp(0.0, 1.0) * 65_535.0).round().max(1.0) as u16).collect(),
        floor,
        matter,
    }
}

/// Parts of the map where what the rays look up of the sun's way there is another (`relief.rs`,
/// `canopy_shade.rs`).
#[derive(Resource, Default)]
pub struct Changed(pub Vec<Rect>);

/// Where a tile's probes are with their rays.
#[derive(Clone, Copy, Default)]
struct Turn {
    /// Rounds sent of those they are at.
    round: u32,
    /// Whether they have sent them all before: there is light to show, and it is kept until they have again.
    again: bool,
    /// Whether they are to once they are through.
    more: bool,
    /// When they last had, counted in tiles that have.
    done: u32,
}

#[derive(Resource, Default)]
pub struct VoxelLight {
    /// Whether the materials use it (`light_switches.rs`).
    pub enabled: bool,
    /// Whether a loading screen hides the picture (`light_switches.rs`).
    pub unseen: bool,
    crowns: Option<Arc<Vec<Option<Crown>>>>,
    shown: HashMap<usize, Key>,
    tasks: Vec<(Key, Task<Tile>)>,
    filled: Vec<Tile>,
    /// Slots whose tile has gone out of reach.
    emptied: Vec<usize>,
    changed: Vec<Rect>,
    eye: Vec2,
    sun: Vec3,
    /// When it was turned on, and whether all its tiles have been there since (for the log).
    since: Option<std::time::Instant>,
    whole: bool,
}

/// The same in the render world, and what its passes keep.
#[derive(Resource, Default)]
struct Probes {
    enabled: bool,
    unseen: bool,
    /// Whether the textures say so.
    said: Option<bool>,
    filled: Vec<Tile>,
    emptied: Vec<usize>,
    changed: Vec<Rect>,
    eye: Vec2,
    sun: Vec3,
    sun_before: Vec3,
    tiles: HashMap<usize, (Key, Turn)>,
    /// How far each slot's tile is shown, in `COMES_IN` steps.
    shown: Vec<u16>,
    /// Whether all have had their light once (for the log).
    whole: bool,
    jobs: Vec<(Key, Turn)>,
    /// Tiles whose probes have sent all their rays, so far.
    done: u32,
    /// Whether the frame that `jobs` is of was drawn: one that is not (the window is hidden) sends no rays.
    sent: AtomicBool,
    found: Option<Buffer>,
    uniform: Option<Buffer>,
    bind_group: Option<BindGroup>,
}

pub struct VoxelLightPlugin;

impl Plugin for VoxelLightPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let flat = |layers: usize| Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: layers as u32 };
        let mut add = |handle: &Handle<Image>, layers: usize, dimension, format, texel: &[u8], usage: TextureUsages| {
            let mut image = Image::new_fill(flat(layers), dimension, texel, format, RenderAssetUsages::RENDER_WORLD);
            image.texture_descriptor.usage |= TextureUsages::COPY_DST | usage;
            image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                ..default()
            });
            images.insert(handle.id(), image).expect("a handle of its own");
        };
        let none = TextureUsages::empty();
        add(&GROUND, LEVELS + 1, TextureDimension::D2, TextureFormat::R16Unorm, &[0; 2], none);
        add(&FLOOR, LEVELS, TextureDimension::D2, TextureFormat::Rgba8Unorm, &[0; 4], none);
        add(&MATTER, LEVELS * LAYERS, TextureDimension::D3, TextureFormat::Rgba8Unorm, &[0; 4], none);
        add(&SUNLIT, LEVELS * LAYERS, TextureDimension::D3, TextureFormat::Rgba16Float, &[0; 8], TextureUsages::STORAGE_BINDING);
        add(&SKY, LEVELS * LAYERS, TextureDimension::D3, TextureFormat::Rgba16Float, &[0; 8], TextureUsages::STORAGE_BINDING);
        app.insert_resource(VoxelLight { enabled: env_or("VOXELS", 0u8) != 0, ..default() })
            .init_resource::<Changed>()
            .add_systems(Update, stream.after(tahiti::stream_trees));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<Probes>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(bevy::render::ExtractSchedule, |mut main: ResMut<MainWorld>, mut probes: ResMut<Probes>| {
                if let Some(mut light) = main.get_resource_mut::<VoxelLight>() {
                    probes.enabled = light.enabled;
                    probes.unseen = light.unseen;
                    probes.eye = light.eye;
                    probes.sun = light.sun;
                    probes.filled.append(&mut light.filled);
                    probes.emptied.append(&mut light.emptied);
                    probes.changed.append(&mut light.changed);
                }
            })
            .add_systems(
                Render,
                (write_tiles.in_set(RenderSystems::PrepareResources), prepare_jobs.in_set(RenderSystems::PrepareBindGroups)),
            )
            .add_systems(Core3d, trace.before(main_opaque_pass_3d).before(bevy::core_pipeline::schedule::Core3dSystems::Prepass));
    }
}

/// Fills the tiles round the camera, the coarse ones and the nearest first, on worker threads. (Only while it
/// is in use: the first time that is some two seconds' work)
fn stream(
    mut light: ResMut<VoxelLight>,
    mut changed: ResMut<Changed>,
    forest: Option<Res<Forest>>,
    island: Option<Res<tahiti::Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    suns: Query<&GlobalTransform, With<DirectionalLight>>,
    origin: Res<MapOrigin>,
) {
    let light = &mut *light;
    let (Some(forest), Some(island), Some(camera), Some(sun)) = (forest, island, cameras.iter().next(), suns.iter().next()) else {
        return;
    };
    let eye = origin.map(camera.translation()).xz();
    light.eye = eye;
    light.sun = Vec3::from(sun.back());
    light.changed.append(&mut changed.0);
    if !light.enabled {
        light.since = None;
        return;
    }
    let since = *light.since.get_or_insert_with(|| {
        light.whole = false;
        std::time::Instant::now()
    });
    let crowns = light
        .crowns
        .get_or_insert_with(|| {
            let started = std::time::Instant::now();
            let crowns: Vec<Option<Crown>> = forest
                .kinds
                .iter()
                .map(|kind| match kind.grown {
                    Some(grown) => Crown::grown(GROWN[grown.number], grown.sort),
                    None if kind.palm => Some(Crown::palm(kind.crown)),
                    None => None,
                })
                .collect();
            info!("Voxels: {} kinds of plants made out in {:.1} s.", crowns.iter().flatten().count(), started.elapsed().as_secs_f32());
            Arc::new(crowns)
        })
        .clone();
    let wanted = |(level, x, z): Key| {
        let centre = (eye / size(level)).floor();
        (x - centre.x as i32).abs() <= REACH && (z - centre.y as i32).abs() <= REACH
    };
    let mut k = 0;
    while k < light.tasks.len() {
        let Some(tile) = block_on(future::poll_once(&mut light.tasks[k].1)) else {
            k += 1;
            continue;
        };
        drop(light.tasks.swap_remove(k));
        if wanted(tile.key) {
            light.shown.insert(slot(tile.key), tile.key);
            light.filled.push(tile);
        }
    }
    let mut missing: Vec<(f32, Key)> = Vec::new();
    for level in 0..LEVELS {
        let centre = (eye / size(level)).floor();
        for dz in -REACH..=REACH {
            for dx in -REACH..=REACH {
                let key = (level, centre.x as i32 + dx, centre.y as i32 + dz);
                let slot = slot(key);
                match light.shown.get(&slot) {
                    Some(shown) if *shown == key => continue,
                    Some(_) => {
                        light.shown.remove(&slot);
                        light.emptied.push(slot);
                    }
                    None => {}
                }
                if !light.tasks.iter().any(|(k, _)| *k == key) {
                    // (a ray that gets to ground that is not there yet looks in the next coarser level)
                    missing.push((Vec2::new(dx as f32, dz as f32).length() - level as f32 * 1.5, key));
                }
            }
        }
    }
    if missing.is_empty() && light.tasks.is_empty() && !light.whole {
        light.whole = true;
        info!("Voxels: the map round the camera is there after {:.1} s.", since.elapsed().as_secs_f32());
    }
    missing.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (_, key) in missing {
        if light.tasks.len() >= AT_ONCE {
            break;
        }
        let corner = Vec2::new(key.1 as f32, key.2 as f32) * size(key.0);
        // (the two finer levels wait for the small plants too)
        let Some(plants) = forest.standing(corner - 14.0, corner + size(key.0) + 14.0, key.0 < 2, eye) else { continue };
        let (dem, crowns) = (island.dem.clone(), crowns.clone());
        light.tasks.push((key, AsyncComputeTaskPool::get().spawn(async move { fill(key, &dem, &crowns, &plants) })));
    }
}

// ---- The render world -----------------------------------------------------------------------

fn write_tiles(mut probes: ResMut<Probes>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let probes = &mut *probes;
    let (Some(ground), Some(floor), Some(matter)) = (images.get(&GROUND), images.get(&FLOOR), images.get(&MATTER)) else {
        return;
    };
    let write = |image: &GpuImage, at: Origin3d, size: [usize; 3], bytes: &[u8], row: usize| {
        queue.write_texture(
            TexelCopyTextureInfo { texture: &image.texture, mip_level: 0, origin: at, aspect: TextureAspect::All },
            bytes,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: Some(size[1] as u32) },
            Extent3d { width: size[0] as u32, height: size[1] as u32, depth_or_array_layers: size[2] as u32 },
        );
    };
    if probes.said != Some(probes.enabled) {
        probes.said = Some(probes.enabled);
        let on: [u16; 1] = [if probes.enabled { u16::MAX } else { 0 }];
        write(ground, Origin3d { x: 0, y: 0, z: LEVELS as u32 }, [1, 1, 1], bytemuck::cast_slice(&on), 2);
    }
    let place = |slot: usize| {
        let (level, at) = (slot / (TILES * TILES) as usize, slot % (TILES * TILES) as usize);
        (level, (at % TILES as usize * TILE) as u32, (at / TILES as usize * TILE) as u32)
    };
    probes.shown.resize(LEVELS * (TILES * TILES) as usize, 0);
    let before = probes.shown.clone();
    // The sun is elsewhere all at once, another hour having been chosen: what the tiles hold is the light of the one
    // before. They are as new, and what is baked stands in for them. (A sun that moves by little steps is followed,
    // the old light shown until the new one is there: `prepare_jobs`)
    if probes.sun.dot(probes.sun_before) < ANOTHER_HOUR {
        probes.sun_before = probes.sun;
        probes.jobs.clear();
        for (&slot, (_, turn)) in &mut probes.tiles {
            *turn = Turn::default();
            probes.shown[slot] = 0;
        }
    }
    for slot in probes.emptied.drain(..) {
        let (level, x, y) = place(slot);
        probes.tiles.remove(&slot);
        probes.shown[slot] = 0;
        write(ground, Origin3d { x, y, z: level as u32 }, [TILE, TILE, 1], bytemuck::cast_slice(&[0u16; TILE * TILE]), TILE * 2);
    }
    for tile in probes.filled.drain(..) {
        let slot = slot(tile.key);
        let (level, x, y) = place(slot);
        write(ground, Origin3d { x, y, z: level as u32 }, [TILE, TILE, 1], bytemuck::cast_slice(&tile.ground), TILE * 2);
        write(floor, Origin3d { x, y, z: level as u32 }, [TILE, TILE, 1], &tile.floor, TILE * 4);
        write(matter, Origin3d { x, y, z: (level * LAYERS) as u32 }, [TILE, TILE, LAYERS], &tile.matter, TILE * 4);
        probes.tiles.insert(slot, (tile.key, Turn::default()));
        probes.shown[slot] = 0;
    }
    // A tile comes in once it has its light, and those round it theirs: a surface by its edge gets some of both
    let within = |(level, x, z): Key| {
        let centre = (probes.eye / size(level)).floor();
        (x - centre.x as i32).abs() <= REACH && (z - centre.y as i32).abs() <= REACH
    };
    let has_light = |key: Key| !within(key) || probes.tiles.get(&slot(key)).is_some_and(|(k, turn)| *k == key && (turn.again || turn.round == ROUNDS));
    for (&slot, &((level, x, z), _)) in &probes.tiles {
        let shown = &mut probes.shown[slot];
        if *shown < COMES_IN && (-1..=1).all(|dz| (-1..=1).all(|dx| has_light((level, x + dx, z + dz)))) && has_light((level, x, z)) {
            *shown += 1;
        }
    }
    if probes.shown != before {
        let texels: Vec<u16> = probes.shown.iter().map(|&k| (k as u32 * 65_535 / COMES_IN as u32) as u16).collect();
        write(
            ground,
            Origin3d { x: SHOWN, y: 0, z: LEVELS as u32 },
            [TILES as usize, TILES as usize * LEVELS, 1],
            bytemuck::cast_slice(&texels),
            TILES as usize * 2,
        );
    }
}

/// `Work` in `trade_wind_voxels.wesl`.
#[derive(ShaderType, Clone, Copy, Default)]
struct Work {
    /// Each tile whose probes send rays: its level, its first column (x, z), and the round.
    jobs: [IVec4; JOBS],
    sun: Vec4,
    eye: Vec4,
}

#[derive(Resource)]
struct VoxelPipeline {
    layout: BindGroupLayoutDescriptor,
    trace: CachedComputePipelineId,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>, cache: Res<PipelineCache>) {
    let sampled = TextureSampleType::Float { filterable: true };
    let layout = BindGroupLayoutDescriptor::new(
        "trade_wind_voxels_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<Work>(false),
                texture_2d_array(sampled),
                texture_2d_array(sampled),
                texture_3d(sampled),
                sampler(SamplerBindingType::Filtering),
                texture_2d(sampled),
                texture_2d(sampled),
                texture_2d_array(sampled),
                storage_buffer_sized(false, None),
                texture_storage_3d(TextureFormat::Rgba16Float, StorageTextureAccess::WriteOnly),
                texture_storage_3d(TextureFormat::Rgba16Float, StorageTextureAccess::WriteOnly),
            ),
        ),
    );
    let trace = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("trade_wind_voxels".into()),
        layout: vec![layout.clone()],
        shader: asset_server.load("shaders/trade_wind_voxels.wesl"),
        entry_point: Some("trace".into()),
        ..default()
    });
    commands.insert_resource(VoxelPipeline { layout, trace });
}

/// Whose turn it is.
fn prepare_jobs(
    mut probes: ResMut<Probes>,
    pipeline: Option<Res<VoxelPipeline>>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    (device, queue): (Res<RenderDevice>, Res<RenderQueue>),
) {
    let probes = &mut *probes;
    let sent = probes.sent.swap(false, Ordering::Relaxed);
    for (key, turn) in probes.jobs.drain(..) {
        if let Some((_, now)) = probes.tiles.get_mut(&slot(key)).filter(|(k, now)| sent && *k == key && now.round == turn.round) {
            now.round += 1;
            if now.round == ROUNDS {
                probes.done += 1;
                now.done = probes.done;
            }
        }
    }
    probes.bind_group = None;
    let Some(pipeline) = pipeline.filter(|_| probes.enabled) else { return };
    if cache.get_compute_pipeline(pipeline.trace).is_none() {
        return;
    }
    // What has changed since: the sun has moved, or a map the rays look up is another
    let moved = probes.sun.dot(probes.sun_before) < 0.999_97;
    if moved {
        probes.sun_before = probes.sun;
    }
    if moved || !probes.changed.is_empty() {
        for (key, turn) in probes.tiles.values_mut() {
            let low = Vec2::new(key.1 as f32, key.2 as f32) * size(key.0);
            let tile = Rect::from_corners(low - 30.0, low + size(key.0) + 30.0);
            if turn.round > 0 && (moved || probes.changed.iter().any(|part| !part.intersect(tile).is_empty())) {
                turn.more = true;
            }
        }
        probes.changed.clear();
    }
    for (_, turn) in probes.tiles.values_mut() {
        if turn.round == ROUNDS && turn.more {
            *turn = Turn { round: 0, again: true, more: false, ..*turn };
        }
    }
    static MOST: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| env_or("VOXEL_JOBS", 4usize).clamp(1, JOBS));
    // Those that have nothing to show yet first, the coarse levels before the others, which they stand in for;
    // then those whose light is the oldest. (Under a sun that moves they all want new light all the time: the
    // coarse ones first there too, and the others never had their turn.) A tile waits until those round it are
    // there, for its rays to find what stands on them
    let within = |(level, x, z): Key| {
        let centre = (probes.eye / size(level)).floor();
        (x - centre.x as i32).abs() <= REACH && (z - centre.y as i32).abs() <= REACH
    };
    let there = |key: Key| !within(key) || probes.tiles.get(&slot(key)).is_some_and(|(k, _)| *k == key);
    let mut waiting: Vec<(bool, bool, u32, usize)> = probes
        .tiles
        .iter()
        .filter(|(_, (key, turn))| {
            let (level, x, z) = *key;
            turn.round < ROUNDS && within(*key) && (turn.round > 0 || (-1..=1).all(|dz| (-1..=1).all(|dx| there((level, x + dx, z + dz)))))
        })
        .map(|(&slot, (key, turn))| (turn.again, turn.round == 0, if turn.again { turn.done } else { (LEVELS - key.0) as u32 }, slot))
        .collect();
    waiting.sort_unstable();
    let whole = (TILES - 1).pow(2) as usize * LEVELS;
    if waiting.is_empty() && !probes.whole && probes.tiles.iter().filter(|(_, (key, turn))| within(*key) && turn.round == ROUNDS).count() == whole {
        probes.whole = true;
        info!("Voxels: every probe has its light.");
    }
    // `VOXEL_LOG=1`: how far each level is, every three seconds
    static LOG: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| env_or("VOXEL_LOG", 0u8) != 0);
    if *LOG {
        static NEXT: std::sync::Mutex<(f32, Option<std::time::Instant>, [u32; LEVELS])> = std::sync::Mutex::new((0.0, None, [0; LEVELS]));
        let mut next = NEXT.lock().unwrap();
        let now = next.1.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f32();
        if now > next.0 {
            next.0 = now + 3.0;
            let count = |level: usize, f: &dyn Fn(&Turn) -> bool| probes.tiles.values().filter(|(key, turn)| key.0 == level && within(*key) && f(turn)).count();
            let levels: Vec<String> = (0..LEVELS)
                .map(|l| format!("{}/{}/{}/{}", count(l, &|_| true), count(l, &|t| t.round == ROUNDS), count(l, &|t| t.again), count(l, &|t| t.more)))
                .collect();
            info!("Voxels at {now:.0} s: {} waiting; by level, tiles/whole/again/more: {}; sun {:.4}, eye {}", waiting.len(), levels.join("  "), probes.sun, probes.eye);
        }
    }
    let most = match waiting.iter().filter(|(again, ..)| !again).count() {
        _ if probes.unseen => JOBS,
        61.. => MANY,
        _ => *MOST,
    };
    for &(_, _, _, slot) in waiting.iter().take(most) {
        probes.jobs.push(probes.tiles[&slot]);
    }
    if probes.jobs.is_empty() {
        return;
    }
    let find = |handle: &Handle<Image>| images.get(handle);
    let (Some(ground), Some(floor), Some(matter), Some(sunlit), Some(sky), Some(near), Some(far), Some(shade)) = (
        find(&GROUND),
        find(&FLOOR),
        find(&MATTER),
        find(&SUNLIT),
        find(&SKY),
        find(&relief::map(0)),
        find(&relief::map(1)),
        find(&canopy_shade::SHADE_MAP),
    ) else {
        probes.jobs.clear();
        return;
    };
    let mut work = Work { sun: probes.sun.extend(0.0), eye: probes.eye.extend(0.0).extend(0.0), ..default() };
    for (job, ((level, x, z), turn)) in work.jobs.iter_mut().zip(&probes.jobs) {
        *job = IVec4::new(*level as i32, x * TILE as i32, z * TILE as i32, turn.round as i32);
    }
    let mut bytes = bevy::render::render_resource::encase::UniformBuffer::new(Vec::new());
    bytes.write(&work).expect("the work can be laid out");
    let bytes = bytes.into_inner();
    let uniform = probes.uniform.get_or_insert_with(|| {
        device.create_buffer(&BufferDescriptor {
            label: Some("trade_wind_voxels_work"),
            size: bytes.len() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    });
    queue.write_buffer(uniform, 0, &bytes);
    let found = probes.found.get_or_insert_with(|| {
        device.create_buffer(&BufferDescriptor {
            label: Some("trade_wind_voxels_found"),
            size: (SIDE * SIDE * LAYERS * LEVELS * 32) as u64,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    });
    probes.bind_group = Some(device.create_bind_group(
        "trade_wind_voxels",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((
            uniform.as_entire_binding(),
            &ground.texture_view,
            &floor.texture_view,
            &matter.texture_view,
            &ground.sampler,
            &near.texture_view,
            &far.texture_view,
            &shade.texture_view,
            found.as_entire_binding(),
            &sunlit.texture_view,
            &sky.texture_view,
        )),
    ));
}

fn trace(probes: Res<Probes>, pipeline: Option<Res<VoxelPipeline>>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (Some(bind_group), Some(pipeline)) = (&probes.bind_group, pipeline) else { return };
    let Some(trace) = cache.get_compute_pipeline(pipeline.trace) else { return };
    let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor { label: Some("trade_wind_voxels"), timestamp_writes: None });
    pass.set_pipeline(trace);
    pass.set_bind_group(0, bind_group, &[]);
    // (a workgroup is 4 x 4 x 4 probes, a tile 16 x 16 x 16)
    pass.dispatch_workgroups(4, 4, 4 * probes.jobs.len() as u32);
    probes.sent.store(true, Ordering::Relaxed);
}
