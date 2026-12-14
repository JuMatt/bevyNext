//! The shade the forest's plants cast on each other and on the ground between them, past the few
//! score metres the sun's shadow maps are sharp for: how high it reaches over every point of the
//! map, in four levels round the camera, half a metre a texel near by to eight metres out at three
//! kilometres.
//!
//! Shadow maps for the same were two that covered 520 m and 2.4 km, their texels 0.7 m and 3 m
//! wide. Each made of a crown's shade something else: the far one, kept clear of its own surfaces
//! by a few of its texels, had no shade of one crown on the next, and on the way in it fell all
//! over the slopes within a hundred metres of flight.
//!
//! Here the shade has the same edge at every distance, only softer, each level as soft on the
//! screen as the one before it. A point is in it if it lies under the height kept for its place:
//! that is the highest any plant towards the sun reaches there along the sun's way down. It is
//! traced on worker threads from the plants as they stand, seen from above (`tops.bin`,
//! `grow_trees.py`), tile by tile, nearest first; the textures wrap, as the relief's do
//! (`relief.rs`), and only new ground is traced as the camera moves.

use crate::{
    origin::MapOrigin,
    tahiti::{self, Forest, GROWN},
};
use bevy::{
    asset::uuid_handle,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    platform::collections::HashMap,
    prelude::*,
    render::{
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension, TextureFormat, TextureUsages,
        },
        renderer::RenderQueue,
        texture::GpuImage,
        MainWorld, Render, RenderApp, RenderSystems,
    },
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::sync::Arc;

/// The map: a layer a level. (`canopy_shade` in `trade_wind_land.wesl`)
pub const SHADE_MAP: Handle<Image> = uuid_handle!("5d1f3a0e-9a4b-4c0b-9f5e-7a2c64e1b3d8");

/// Metres a texel of each level. (The shader has the same: `CANOPY_SPACING`.)
pub const SPACING: [f32; 4] = [0.5, 1.25, 3.2, 8.0];
/// Points traced along a texel's side: the coarse levels' texels are wider than a crown.
const POINTS: [usize; 4] = [1, 1, 2, 2];
/// Texels along a level's side, and along a tile's. (`CANOPY_SIDE`)
const SIDE: usize = 1024;
const TILE: usize = 128;
const TILES: i32 = (SIDE / TILE) as i32;
/// Tiles kept each way from the camera's own.
const REACH: i32 = TILES / 2 - 1;
/// Tiles worked on at once.
const AT_ONCE: usize = 6;
/// What the texels hold: heights from `LOW` metres up, over `RANGE` metres.
const LOW: f32 = -100.0;
const RANGE: f32 = 2500.0;
/// Where a plant's shade begins, metres from it along the ground: nearer it is its own.
const OWN: f32 = 2.0;

/// The plants seen from above (`make_tops` in `grow_trees.py`).
const TOP: usize = 48;
struct Tops(Vec<(f32, Vec<f32>)>);

impl Tops {
    fn load() -> Option<Self> {
        let root = std::env::var("BEVY_ASSET_ROOT").or_else(|_| std::env::var("CARGO_MANIFEST_DIR")).unwrap_or_else(|_| ".".into());
        let bytes = std::fs::read(format!("{root}/assets/trade_wind/grown/tops.bin")).ok()?;
        let floats: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let tops: Vec<(f32, Vec<f32>)> = floats.chunks_exact(1 + TOP * TOP).map(|top| (top[0], top[1..].to_vec())).collect();
        (tops.len() == GROWN.len()).then_some(Self(tops))
    }
}

/// What a kind of tree looks like from above.
#[derive(Clone, Copy)]
enum Shape {
    /// The grown plant of that number.
    Grown(usize),
    /// A palm's head: its middle and its radius.
    Head(Vec4),
    Nothing,
}

type Key = (usize, i32, i32);

fn slot((_, x, z): Key) -> (usize, usize) {
    (x.rem_euclid(TILES) as usize, z.rem_euclid(TILES) as usize)
}

fn size(level: usize) -> f32 {
    TILE as f32 * SPACING[level]
}

struct Tile {
    key: Key,
    sun: Vec3,
    texels: Vec<u16>,
}

#[derive(Resource, Default)]
struct CanopyShade {
    tops: Option<Arc<Tops>>,
    shown: HashMap<(usize, usize, usize), (Key, Vec3)>,
    tasks: Vec<(Key, Task<Tile>)>,
    uploads: Vec<(usize, usize, usize, Vec<u16>)>,
    missing: bool,
}

#[derive(Resource, Default)]
struct Uploads(Vec<(usize, usize, usize, Vec<u16>)>);

pub struct CanopyShadePlugin;

impl Plugin for CanopyShadePlugin {
    fn build(&self, app: &mut App) {
        let mut image = Image::new_fill(
            Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: SPACING.len() as u32 },
            TextureDimension::D2,
            &[0; 2],
            TextureFormat::R16Unorm,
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
        app.world_mut().resource_mut::<Assets<Image>>().insert(SHADE_MAP.id(), image).expect("a handle of its own");
        app.init_resource::<CanopyShade>().add_systems(Update, stream.after(tahiti::stream_trees));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<Uploads>()
            .add_systems(bevy::render::ExtractSchedule, |mut main: ResMut<MainWorld>, mut uploads: ResMut<Uploads>| {
                if let Some(mut shade) = main.get_resource_mut::<CanopyShade>() {
                    uploads.0.append(&mut shade.uploads);
                }
            })
            .add_systems(Render, write_tiles.in_set(RenderSystems::PrepareResources));
    }
}

fn write_tiles(mut uploads: ResMut<Uploads>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some(image) = images.get(&SHADE_MAP) else { return };
    let count = uploads.0.len().min(24);
    for (level, x, z, texels) in uploads.0.drain(..count) {
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d { x: (x * TILE) as u32, y: (z * TILE) as u32, z: level as u32 },
                aspect: TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(TILE as u32 * 2), rows_per_image: None },
            Extent3d { width: TILE as u32, height: TILE as u32, depth_or_array_layers: 1 },
        );
    }
}

/// How far the sun may move before a tile is traced again, as the cosine of a degree and a half.
const SUN_MOVED: f32 = 0.99966;

fn stream(
    mut shade: ResMut<CanopyShade>,
    forest: Option<Res<Forest>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    lights: Query<(&GlobalTransform, &DirectionalLight)>,
    origin: Res<MapOrigin>,
    mut steady: Local<Option<(Vec3, f32)>>,
    time: Res<Time<Real>>,
    mut changed: ResMut<crate::voxel_light::Changed>,
) {
    let (Some(forest), Some(camera), Some((sun, light))) = (forest, cameras.iter().next(), lights.iter().next()) else {
        return;
    };
    let shade = &mut *shade;
    if shade.missing {
        return;
    }
    let Some(tops) = shade.tops.clone() else {
        shade.tops = Tops::load().map(Arc::new);
        shade.missing = shade.tops.is_none();
        if shade.missing {
            warn!("assets/trade_wind/grown/tops.bin is not there: no shade from crown to crown (run docs/trade_wind/grow_trees.py tops)");
        }
        return;
    };
    // The sun, once it has stayed where it is for a moment (as `relief.rs`)
    let towards = Vec3::from(sun.back());
    let faint = light.illuminance < light_consts::lux::RAW_SUNLIGHT * 0.03;
    let (held, since) = steady.get_or_insert((towards, 0.0));
    if held.dot(towards) < 0.99999 {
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
    let wanted = |(level, x, z): Key| {
        let centre = (eye / size(level)).floor();
        (x - centre.x as i32).abs() <= REACH && (z - centre.y as i32).abs() <= REACH
    };

    let mut k = 0;
    while k < shade.tasks.len() {
        let Some(tile) = block_on(future::poll_once(&mut shade.tasks[k].1)) else {
            k += 1;
            continue;
        };
        drop(shade.tasks.swap_remove(k));
        if wanted(tile.key) {
            let (x, z) = slot(tile.key);
            shade.shown.insert((tile.key.0, x, z), (tile.key, tile.sun));
            if tile.key.0 >= 2 {
                let low = Vec2::new(tile.key.1 as f32, tile.key.2 as f32) * size(tile.key.0);
                changed.0.push(Rect::from_corners(low, low + size(tile.key.0)));
            }
            shade.uploads.push((tile.key.0, x, z, tile.texels));
        }
    }

    let mut missing: Vec<(f32, Key)> = Vec::new();
    for level in 0..SPACING.len() {
        let centre = (eye / size(level)).floor();
        for dz in -REACH..=REACH {
            for dx in -REACH..=REACH {
                let key = (level, centre.x as i32 + dx, centre.y as i32 + dz);
                let (x, z) = slot(key);
                let ready = match shade.shown.get(&(level, x, z)) {
                    Some((shown, _)) if *shown != key => {
                        shade.shown.remove(&(level, x, z));
                        shade.uploads.push((level, x, z, vec![0; TILE * TILE]));
                        false
                    }
                    Some((_, sun)) => sun.dot(towards) > SUN_MOVED,
                    None => false,
                };
                if !ready && !shade.tasks.iter().any(|(k, _)| *k == key) {
                    // (by how soon it is seen: a level's outer tiles are for when it has come nearer)
                    let d = Vec2::new(dx as f32, dz as f32).length();
                    missing.push((d + level as f32 * 0.5, key));
                }
            }
        }
    }
    missing.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let shapes: Vec<Shape> = forest
        .kinds
        .iter()
        .map(|kind| match kind.grown {
            Some(grown) => Shape::Grown(grown.number),
            None if kind.palm => Shape::Head(kind.crown),
            None => Shape::Nothing,
        })
        .collect();
    for (_, key) in missing {
        if shade.tasks.len() >= AT_ONCE {
            break;
        }
        let ground = Trace::new(key, towards);
        // (a tile waits for what grows on it to be planted; the two finer levels for the small
        // plants too)
        let Some(plants) = forest.standing(ground.min() - 12.0, ground.max() + 12.0, key.0 < 2, eye) else { continue };
        let (tops, shapes) = (tops.clone(), shapes.clone());
        let task = AsyncComputeTaskPool::get().spawn(async move { Tile { key, sun: towards, texels: ground.trace(&tops, &shapes, &plants) } });
        shade.tasks.push((key, task));
    }
}

/// The ground a tile's shade is traced over: the tile, and what lies towards the sun from it.
struct Trace {
    /// Points along the tile's side, and metres between them.
    side: usize,
    step: f32,
    /// The way to the sun along the ground, and how much it rises over a metre of it.
    along: Vec2,
    rise: f32,
    /// How far shade can fall, metres.
    reach: f32,
    /// The whole grid's first point (on the map), and its points each way; the tile's first in it.
    first: Vec2,
    wide: usize,
    deep: usize,
    tile: (usize, usize),
    points: usize,
}

impl Trace {
    fn new((level, x, z): Key, towards: Vec3) -> Self {
        let points = POINTS[level];
        let step = SPACING[level] / points as f32;
        let side = TILE * points;
        let flat = Vec2::new(towards.x, towards.z);
        let rise = towards.y / flat.length().max(1e-4);
        let along = flat.normalize_or(Vec2::X);
        // (twice as far as a tall tree's on flat ground: what lies between shadows is as far over
        // them as it is, and the edge of one a plain crossing of two slopes)
        let reach = (50.0 / rise.max(1e-3)).min(520.0);
        let margin = along * reach / step;
        let before = (margin.min(Vec2::ZERO).abs().ceil() + 1.0).as_uvec2();
        let after = (margin.max(Vec2::ZERO).ceil() + 1.0).as_uvec2();
        let corner = Vec2::new(x as f32, z as f32) * size(level);
        Self {
            side,
            step,
            along,
            rise,
            reach,
            first: corner + (Vec2::splat(0.5) - before.as_vec2()) * step,
            wide: side + (before.x + after.x) as usize,
            deep: side + (before.y + after.y) as usize,
            tile: (before.x as usize, before.y as usize),
            points,
        }
    }

    fn min(&self) -> Vec2 {
        self.first
    }

    fn max(&self) -> Vec2 {
        self.first + Vec2::new(self.wide as f32, self.deep as f32) * self.step
    }

    fn trace(&self, tops: &Tops, shapes: &[Shape], plants: &[(usize, Arc<[Transform]>)]) -> Vec<u16> {
        // How high the plants reach over each point
        let mut heights = vec![f32::MIN; self.wide * self.deep];
        for (kind, stand) in plants {
            let shape = shapes[*kind];
            for plant in stand.iter() {
                let (x, z) = (plant.rotation * Vec3::X, plant.rotation * Vec3::Z);
                let up = plant.rotation * Vec3::Y;
                let scale = plant.scale.x;
                let (half, lean) = match shape {
                    Shape::Grown(number) => (tops.0[number].0, 0.0),
                    Shape::Head(head) => (head.w, head.y),
                    Shape::Nothing => continue,
                };
                // (a leaning trunk carries its crown aside)
                let middle = plant.translation.xz()
                    + match shape {
                        Shape::Head(head) => (plant.rotation * (head.truncate() * scale)).xz(),
                        _ => up.xz() * 8.0 * scale,
                    };
                let reach = half * scale * 1.42;
                let a = ((middle - reach - self.first) / self.step).ceil().max(Vec2::ZERO);
                let b = ((middle + reach - self.first) / self.step).floor().min(Vec2::new(self.wide as f32, self.deep as f32) - 1.0);
                if b.x < a.x || b.y < a.y {
                    continue;
                }
                for j in a.y as usize..=b.y as usize {
                    for i in a.x as usize..=b.x as usize {
                        let d = self.first + Vec2::new(i as f32, j as f32) * self.step - middle;
                        let at = Vec2::new(d.dot(x.xz()), d.dot(z.xz())) / scale;
                        let top = match shape {
                            Shape::Grown(number) => {
                                let g = (at / half * 0.5 + 0.5) * TOP as f32;
                                if g.x < 0.0 || g.y < 0.0 || g.x >= TOP as f32 || g.y >= TOP as f32 {
                                    continue;
                                }
                                let top = tops.0[number].1[g.y as usize * TOP + g.x as usize];
                                if top < 0.0 {
                                    continue;
                                }
                                top
                            }
                            _ => {
                                let r = at.length() / half;
                                if r > 0.85 {
                                    continue;
                                }
                                lean + 0.6 - 2.6 * r * r
                            }
                        };
                        let k = j * self.wide + i;
                        heights[k] = heights[k].max(plant.translation.y + top * scale);
                    }
                }
            }
        }
        // How high the shade reaches: the highest of what stands towards the sun, less what the sun's
        // way climbs to there
        let mut steps = Vec::new();
        let mut t = OWN.max(self.step * 1.2);
        while t < self.reach {
            let p = self.along * t / self.step;
            steps.push((p.x, p.y, t * self.rise));
            t += (self.step * 0.9).max(t * 0.05);
        }
        let mut shade = vec![f32::MIN; self.side * self.side];
        for (k, out) in shade.iter_mut().enumerate() {
            let (i, j) = (self.tile.0 + k % self.side, self.tile.1 + k / self.side);
            for &(dx, dz, climb) in &steps {
                let (x, z) = (i as f32 + dx + 0.5, j as f32 + dz + 0.5);
                if x < 0.0 || z < 0.0 || x >= self.wide as f32 || z >= self.deep as f32 {
                    break;
                }
                *out = out.max(heights[z as usize * self.wide + x as usize] - climb);
            }
        }
        (0..TILE * TILE)
            .map(|k| {
                let (i, j) = (k % TILE * self.points, k / TILE * self.points);
                let (mut sum, mut count) = (0.0, 0);
                for b in 0..self.points {
                    for a in 0..self.points {
                        let height = shade[(j + b) * self.side + i + a];
                        if height > LOW {
                            sum += height;
                            count += 1;
                        }
                    }
                }
                if count == 0 { 0 } else { (((sum / count as f32 - LOW) / RANGE).clamp(0.0, 1.0) * 65_535.0).round().max(1.0) as u16 }
            })
            .collect()
    }
}
