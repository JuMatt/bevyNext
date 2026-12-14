//! The trade wind's cumulus over the island: clouds grown as solid shapes
//! (`docs/trade_wind/grow_clouds.py`), placed over the map in rows downwind and in clusters, and a
//! few that stand over Tahiti's summits. Drawn by `trade_wind_cumulus.wesl`.
//!
//! The older clouds' material (`CloudMaterial`) still draws the high thin layers, and is what the
//! rest of the game sets the sky by (how much cloud, how high its base): this follows it.

use super::{env_or, origin::MapOrigin, CloudLayer, CloudMaterial};
use bevy::{
    asset::{uuid_handle, RenderAssetUsages},
    camera::visibility::NoFrustumCulling,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::{
        render_asset::RenderAssets,
        render_resource::{
            AsBindGroup, Extent3d, Origin3d, RenderPipelineDescriptor, SpecializedMeshPipelineError, TexelCopyBufferLayout, TexelCopyTextureInfo,
            TextureAspect, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor, TextureViewDimension,
        },
        renderer::RenderQueue,
        texture::GpuImage,
        MainWorld, Render, RenderApp, RenderSystems,
    },
    shader::ShaderRef,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::sync::Arc;

/// The square of sky the plan covers before it repeats, its cells along a side, and its volumes
/// (as the shader has them).
const TILE: f32 = 98_304.0;
const CELLS: usize = 64;
/// Clouds a cell can hold.
const PER_CELL: usize = 4;
/// Side in texels of the map of distances to the nearest cloud.
const CLEAR: usize = 256;
/// Clouds standing over summits.
const CAPS: usize = 8;
/// The wind they drift on, metres a second east and south.
pub const WIND: Vec2 = Vec2::new(6.0, 2.0);

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct CumulusMaterial {
    /// How many of the clouds stand (0 to 1), their base's height, the sun's brightness on them,
    /// samples along a ray at most.
    #[uniform(0)]
    sky: Vec4,
    /// Map coordinates of the render origin; the wind.
    #[uniform(1)]
    place: Vec4,
    #[uniform(2)]
    caps: [Vec4; CAPS * 2],
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    volumes: Handle<Image>,
    #[texture(5, dimension = "3d")]
    #[sampler(6)]
    noise: Handle<Image>,
    #[texture(7, sample_type = "float", filterable = false)]
    plan: Handle<Image>,
    #[texture(8)]
    #[sampler(9)]
    clear: Handle<Image>,
    /// x: how far the clouds are looked for, metres (no further than the air lets one see).
    #[uniform(10)]
    far: Vec4,
}

/// How far one sees, metres, as the journey's weather has it: what is beyond is not drawn.
#[derive(Resource)]
pub struct Seeing(pub f32);

impl Material for CumulusMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_cumulus.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Seen from within the sphere it is drawn on, whatever stands before it: the shader ends
        // each ray at the scene
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(bevy::render::render_resource::CompareFunction::Always);
        }
        Ok(())
    }
}

/// The sphere round the camera the clouds are drawn on.
#[derive(Component)]
struct CumulusSky;

pub struct CumulusPlugin;

impl Plugin for CumulusPlugin {
    fn build(&self, app: &mut App) {
        // (made before any material that reads it; written in place, see `write_shade`)
        let mut image = Image::new_fill(
            Extent3d { width: SHADE as u32, height: SHADE as u32, depth_or_array_layers: 2 },
            TextureDimension::D2,
            // (the sun let through, and the clouds' base at 0: no clouds yet)
            &[0x00, 0x3c, 0, 0],
            TextureFormat::Rg16Float,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.texture_descriptor.usage |= TextureUsages::COPY_DST;
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        app.world_mut().resource_mut::<Assets<Image>>().insert(SHADE_MAP.id(), image).expect("a handle of its own");
        app.add_plugins(MaterialPlugin::<CumulusMaterial>::default())
            .init_resource::<CloudShade>()
            .insert_resource(Seeing(f32::MAX))
            .add_systems(PostStartup, spawn)
            // (once the origin has moved, and before the materials that have changed are handed on: the
            // clouds stood where they were for the one frame, another sky that flashed by)
            .add_systems(
                PostUpdate,
                (
                    follow
                        .after(super::origin::rebase)
                        .before(bevy::transform::TransformSystems::Propagate)
                        .before(bevy::asset::AssetEventSystems),
                    shade,
                ),
            );
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<ShadeUpload>()
            .add_systems(bevy::render::ExtractSchedule, |mut main: ResMut<MainWorld>, mut upload: ResMut<ShadeUpload>| {
                if let Some(mut shade) = main.get_resource_mut::<CloudShade>()
                    && let Some(clear) = shade.clear
                    && let Some((texels, distances)) = shade.ready.take()
                {
                    upload.0 = Some((texels, distances, clear));
                }
            })
            .add_systems(Render, write_shade.in_set(RenderSystems::PrepareResources));
    }
}

/// The clouds' shade on the land: how much of the sun comes through them to each point of the
/// level of their base, for the drifting clouds (the plan's square, repeating, drifting with them)
/// and for those over the summits (a square of [`CAP_SIDE`] about [`CAP_CENTRE`]). The shaders
/// follow the sun's way up from a point to that level (`cloud_shade` in `trade_wind_land.wesl`).
/// Worked out on a worker thread whenever the sun or the sky has changed.
#[derive(Resource, Default)]
pub struct CloudShade {
    sky: Option<Arc<Grown>>,
    /// The shade, and the clouds' [`clearance`] for the same sky.
    task: Option<Task<(Vec<u16>, Vec<u16>)>>,
    ready: Option<(Vec<u16>, Vec<u16>)>,
    clear: Option<AssetId<Image>>,
    /// The last one worked out, for the sea ([`CloudShade::over_sea`]): the sun let through.
    kept: Option<Arc<Vec<f32>>>,
    /// The sky the map is of: cover, base, and the way to the sun.
    of: Option<(f32, f32, Vec3)>,
}

impl CloudShade {
    /// The clouds' shade on the sea at `time` (as the shaders count it), to ask for points of the
    /// map; none before there are clouds.
    pub fn over_sea(&self, time: f32) -> Option<SeaShade> {
        let (map, (_, base, sun)) = (self.kept.clone()?, self.of?);
        Some(SeaShade { map, lift: sun.xz() / sun.y.max(0.08) * base, drift: WIND * time })
    }
}

/// See [`CloudShade::over_sea`].
pub struct SeaShade {
    map: Arc<Vec<f32>>,
    lift: Vec2,
    drift: Vec2,
}

impl SeaShade {
    /// How much of the sun gets to the sea at `p` on the map: `cloud_shade` in
    /// `trade_wind_land.wesl`, at the sea's level.
    pub fn at(&self, p: Vec2) -> f32 {
        let q = p + self.lift;
        let n = SHADE as i32;
        let read = |layer: usize, at: Vec2| {
            let at = at * SHADE as f32 - 0.5;
            let (i, f) = (at.floor().as_ivec2(), at - at.floor());
            let texel = |x: i32, y: i32| self.map[layer * SHADE * SHADE + y.rem_euclid(n) as usize * SHADE + x.rem_euclid(n) as usize];
            let row = |y: i32| texel(i.x, y) * (1.0 - f.x) + texel(i.x + 1, y) * f.x;
            row(i.y) * (1.0 - f.y) + row(i.y + 1) * f.y
        };
        let drifting = read(0, (q - self.drift) / TILE);
        let on_caps = (q - CAP_CENTRE) / CAP_SIDE + 0.5;
        let standing = if on_caps.cmpgt(Vec2::splat(0.002)).all() && on_caps.cmplt(Vec2::splat(0.998)).all() { read(1, on_caps) } else { 1.0 };
        drifting.min(standing)
    }
}

#[derive(Resource, Default)]
struct ShadeUpload(Option<(Vec<u16>, Vec<u16>, AssetId<Image>)>);

/// Side in texels of a layer of the shade, and the summits' square (as the shaders have them).
const SHADE: usize = 768;
const CAP_CENTRE: Vec2 = Vec2::new(-8000.0, -4000.0);
const CAP_SIDE: f32 = 65_536.0;
/// The clouds' shade (two layers: see [`CloudShade`]).
pub const SHADE_MAP: Handle<Image> = uuid_handle!("7d1c1f0e-5a0b-4a57-9d0e-3a5cf1f5b8a2");

/// The clouds as the worker thread needs them.
struct Grown {
    /// The volumes' distances, in widths, x fastest, then y, then z, then the volume.
    volumes: Vec<f32>,
    size: (usize, usize, usize),
    clouds: Vec<Planned>,
    caps: [Vec4; CAPS * 2],
}

/// Where in a volume the flat base is (`grow_clouds.py`).
const FLOOR: f32 = 0.045;

impl Grown {
    /// Metres outside a cloud at `r` from the middle of its base.
    fn distance(&self, volume: f32, width: f32, turn: Vec2, squash: f32, r: Vec3) -> f32 {
        let (nx, ny, nz) = self.size;
        let l = Vec3::new(r.x * turn.x + r.z * turn.y, r.y / squash, r.z * turn.x - r.x * turn.y) / width + Vec3::new(0.5, FLOOR, 0.5);
        let g = l * nx as f32 - 0.5;
        let q = g.clamp(Vec3::ZERO, Vec3::new(nx as f32, ny as f32, nz as f32) - 1.001);
        let (i, j, k) = (q.x as usize, q.y as usize, q.z as usize);
        let f = q - q.floor();
        let at = |x: usize, y: usize, z: usize| self.volumes[((volume as usize * nz + z) * ny + y) * nx + x];
        let row = |y: usize, z: usize| at(i, y, z) * (1.0 - f.x) + at(i + 1, y, z) * f.x;
        let plane = |z: usize| row(j, z) * (1.0 - f.y) + row(j + 1, z) * f.y;
        let d = plane(k) * (1.0 - f.z) + plane(k + 1) * f.z;
        (d + (g - q).length() / nx as f32) * width
    }

    fn shade(&self, cover: f32, base: f32, sun: Vec3) -> Vec<u16> {
        let tall = self.size.1 as f32 / self.size.0 as f32;
        let lift = sun.xz() / sun.y.max(0.08);
        let mut layers = vec![1.0f32; SHADE * SHADE * 2];
        let mut cast = |layer: usize, corner: Vec2, side: f32, wraps: bool, at: Vec3, width: f32, turn: f32, volume: f32, squash: f32, grown: f32| {
            let texel = side / SHADE as f32;
            let height = (tall - FLOOR) * width * squash;
            let turn = Vec2::from_angle(turn);
            // (from the common base up to this cloud's top, along the sun's way)
            let top = at.y + height;
            let ends = [at.xz() - lift * at.y, at.xz() - lift * top];
            let lo = ((ends[0].min(ends[1]) - width * 0.56 - corner) / texel).floor().as_ivec2();
            let hi = ((ends[0].max(ends[1]) + width * 0.56 - corner) / texel).ceil().as_ivec2();
            let steps = 12;
            let span = height / steps as f32 / sun.y.max(0.08);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let slot = if wraps {
                        IVec2::new(x.rem_euclid(SHADE as i32), y.rem_euclid(SHADE as i32))
                    } else if x < 0 || y < 0 || x >= SHADE as i32 || y >= SHADE as i32 {
                        continue;
                    } else {
                        IVec2::new(x, y)
                    };
                    let q = corner + (Vec2::new(x as f32, y as f32) + 0.5) * texel;
                    let mut depth = 0.0;
                    for k in 0..steps {
                        let h = at.y + height * (k as f32 + 0.5) / steps as f32;
                        let p = q + lift * h;
                        let d = self.distance(volume, width, turn, squash, Vec3::new(p.x - at.x, h - at.y, p.y - at.z)) + (1.0 - grown) * 0.09 * width;
                        depth += ((20.0 - d) / 70.0).clamp(0.0, 1.0) * span;
                    }
                    layers[layer * SHADE * SHADE + slot.y as usize * SHADE + slot.x as usize] *= (-depth * 0.012).exp();
                }
            }
        };
        for c in &self.clouds {
            let grown = ((cover - c.from) / 0.12).clamp(0.0, 1.0);
            if grown > 0.0 {
                cast(0, Vec2::ZERO, TILE, true, Vec3::new(c.at.x, c.base, c.at.y), c.width, c.turn, c.volume, c.squash, grown);
            }
        }
        for cap in self.caps.chunks_exact(2) {
            let grown = cap[1].w * standing(cover);
            if grown > 0.0 {
                cast(1, CAP_CENTRE - CAP_SIDE * 0.5, CAP_SIDE, false, Vec3::new(cap[0].x, cap[0].y - base, cap[0].z), cap[0].w, cap[1].x, cap[1].y, cap[1].z, grown);
            }
        }
        // (a little comes through the thickest)
        layers.iter().flat_map(|t| [half(0.1 + 0.9 * t), half(base)]).collect()
    }
}

fn shade(
    mut shade: ResMut<CloudShade>,
    skies: Query<&MeshMaterial3d<CumulusMaterial>, With<CumulusSky>>,
    materials: Res<Assets<CumulusMaterial>>,
    lights: Query<&GlobalTransform, With<DirectionalLight>>,
) {
    if let Some(task) = &mut shade.task {
        let Some(texels) = block_on(future::poll_once(task)) else { return };
        shade.task = None;
        shade.kept = Some(Arc::new(texels.0.iter().step_by(2).map(|&h| unhalf(h)).collect()));
        shade.ready = Some(texels);
    }
    let (Some(sky), Some(sun), Ok(handle)) = (shade.sky.clone(), lights.iter().next(), skies.single()) else {
        return;
    };
    let Some(material) = materials.get(&handle.0) else { return };
    let (cover, base, sun) = (material.sky.x, material.sky.y, Vec3::from(sun.back()));
    let changed = shade.of.is_none_or(|(c, b, s)| (c - cover).abs() > 0.02 || (b - base).abs() > 25.0 || s.dot(sun) < 0.9997);
    if changed && sun.y > 0.02 {
        shade.of = Some((cover, base, sun));
        shade.clear = Some(material.clear.id());
        shade.task = Some(AsyncComputeTaskPool::get().spawn(async move { (sky.shade(cover, base, sun), clearance(&sky.clouds, cover)) }));
    }
}

/// Into the texture itself: the materials that read it are not touched (a changed material leaves
/// the meshlets' pass without it for a frame).
fn write_shade(mut upload: ResMut<ShadeUpload>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some((texels, distances, clear)) = &upload.0 else { return };
    let (Some(image), Some(clear)) = (images.get(&SHADE_MAP), images.get(*clear)) else { return };
    queue.write_texture(
        TexelCopyTextureInfo { texture: &clear.texture, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All },
        bytemuck::cast_slice(distances),
        TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(CLEAR as u32 * 8), rows_per_image: Some(CLEAR as u32) },
        Extent3d { width: CLEAR as u32, height: CLEAR as u32, depth_or_array_layers: 1 },
    );
    queue.write_texture(
        TexelCopyTextureInfo { texture: &image.texture, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All },
        bytemuck::cast_slice(texels),
        TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SHADE as u32 * 4), rows_per_image: Some(SHADE as u32) },
        Extent3d { width: SHADE as u32, height: SHADE as u32, depth_or_array_layers: 2 },
    );
    upload.0 = None;
}

/// `CUMULUS=0`: the older clouds.
pub fn enabled() -> bool {
    env_or("CUMULUS", 1u8) != 0
}

fn hash(mut v: u32) -> f32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    (v ^ (v >> 16)) as f32 / u32::MAX as f32
}

/// A cloud of the plan: centre, width, turn, volume, when it stands, base over the common one,
/// height over the volume's own.
#[derive(Clone, Copy)]
struct Planned {
    at: Vec2,
    width: f32,
    turn: f32,
    volume: f32,
    from: f32,
    base: f32,
    squash: f32,
}

/// Where the clouds are. Small ones are many and large ones few; they gather in rows some five
/// kilometres apart along the wind and in clusters a few tens across, with open sky between, and
/// keep apart from each other.
fn plan() -> Vec<Planned> {
    let along = WIND.normalize();
    let across = Vec2::new(-along.y, along.x);
    let mut out: Vec<Planned> = Vec::new();
    let mut k = 0u32;
    let mut next = || {
        k += 1;
        hash(k.wrapping_mul(0x9e37_79b9) ^ 0x51ed_270b)
    };
    // (the largest first: each then finds room among those before it)
    for (count, low, high, volumes) in
        [(46, 2300.0, 3900.0, &[0.0, 1.0, 2.0][..]), (190, 1150.0, 2200.0, &[0.0, 1.0, 3.0, 4.0]), (1150, 480.0, 1100.0, &[4.0, 5.0, 7.0, 3.0])]
    {
        for _ in 0..count {
            for _ in 0..12 {
                let at = Vec2::new(next(), next()) * TILE;
                let width = low + (high - low) * next() * next().sqrt();
                // Rows, wandering; clusters
                let wander = (at.dot(along) / TILE * core::f32::consts::TAU * 3.0).sin() * 1400.0;
                let row = ((at.dot(across) + wander) / 5200.0 * core::f32::consts::TAU).cos() * 0.5 + 0.5;
                let t = at / TILE * core::f32::consts::TAU;
                let cluster = ((t.x * 3.0 + (t.y * 2.0).sin() * 1.3).sin() + (t.y * 4.0 + (t.x * 3.0).cos() * 1.1).sin()) * 0.25 + 0.5;
                let share = 0.12 + 0.55 * row * row + 0.5 * cluster * cluster;
                let apart = |p: &Planned| {
                    let d = (p.at - at + TILE * 1.5).rem_euclid(Vec2::splat(TILE)) - TILE * 0.5;
                    d.length() > (p.width + width) * 0.46
                };
                if next() > share || !out.iter().all(apart) {
                    continue;
                }
                // (the small ones stand from the fairest sky on, the large ones only in a busier)
                let from = next() * 0.94 * (1.0 - 0.22 * cluster) + if width > 2200.0 { 0.04 } else { 0.0 };
                let turn = WIND.y.atan2(WIND.x) + (next() - 0.5) * 1.1 + if next() < 0.5 { core::f32::consts::PI } else { 0.0 };
                out.push(Planned {
                    at,
                    width,
                    turn,
                    volume: volumes[((next() * volumes.len() as f32) as usize).min(volumes.len() - 1)],
                    from,
                    base: (next() - 0.5) * 90.0,
                    squash: 0.8 + 0.5 * next(),
                });
                break;
            }
        }
    }
    out
}

fn image(size: Extent3d, dimension: TextureDimension, data: Vec<u8>, format: TextureFormat, linear: bool) -> Image {
    let mut image = Image::new(size, dimension, data, format, RenderAssetUsages::RENDER_WORLD);
    let filter = if linear { ImageFilterMode::Linear } else { ImageFilterMode::Nearest };
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: filter,
        ..default()
    });
    image
}

/// The plan as the shader reads it: the cells' lists, then the clouds; and the distances to them.
fn plan_images(clouds: &[Planned]) -> (Image, Image) {
    let cell = TILE / CELLS as f32;
    let mut lists = vec![Vec::<usize>::new(); CELLS * CELLS];
    for (i, c) in clouds.iter().enumerate() {
        let reach = c.width * 0.56 + 160.0;
        let (from, to) = (((c.at - reach) / cell).floor().as_ivec2(), ((c.at + reach) / cell).floor().as_ivec2());
        for y in from.y..=to.y {
            for x in from.x..=to.x {
                let near = c.at.clamp(Vec2::new(x as f32, y as f32) * cell, Vec2::new(x as f32 + 1.0, y as f32 + 1.0) * cell);
                if near.distance(c.at) < reach {
                    let slot = y.rem_euclid(CELLS as i32) as usize * CELLS + x.rem_euclid(CELLS as i32) as usize;
                    if lists[slot].len() < PER_CELL {
                        lists[slot].push(i);
                    }
                }
            }
        }
    }
    let rows = CELLS + clouds.len().div_ceil(32);
    let mut texels = vec![[0.0f32; 4]; CELLS * rows];
    for (slot, list) in lists.iter().enumerate() {
        for (n, &i) in list.iter().enumerate() {
            texels[slot][n] = i as f32 + 1.0;
        }
    }
    for (i, c) in clouds.iter().enumerate() {
        let at = (CELLS + i / 32) * CELLS + (i % 32) * 2;
        texels[at] = [c.at.x, c.at.y, c.width, c.turn];
        texels[at + 1] = [c.volume, c.from, c.base, c.squash];
    }
    let plan = image(
        Extent3d { width: CELLS as u32, height: rows as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        bytemuck::cast_slice(&texels).to_vec(),
        TextureFormat::Rgba32Float,
        false,
    );
    let bytes = bytemuck::cast_slice(&clearance(clouds, 1.0)).to_vec();
    let mut clear = image(Extent3d { width: CLEAR as u32, height: CLEAR as u32, depth_or_array_layers: 1 }, TextureDimension::D2, bytes, TextureFormat::Rgba16Float, true);
    clear.texture_descriptor.usage |= TextureUsages::COPY_DST;
    (plan, clear)
}

/// The heights over the clouds' common base from which the four distances of [`clearance`] count,
/// as the shader has them.
const STOREYS: [f32; 4] = [-1.0e6, 700.0, 1400.0, 2300.0];
/// And how far each of them looks: the longest stride a ray can take there.
const SIGHT: [f32; 4] = [3000.0, 5000.0, 8000.0, 12_000.0];

/// Metres on the map to the nearest cloud that reaches each of [`STOREYS`], of those that stand or
/// are about to at `cover`: a ray that has climbed over the small clouds, most of them, passes them
/// in one stride. (With one distance to them all, every ray of an empty sky crept over each, and the
/// sky between the clouds cost more than the clouds)
fn clearance(clouds: &[Planned], cover: f32) -> Vec<u16> {
    let texel = TILE / CLEAR as f32;
    let mut clear = vec![SIGHT; CLEAR * CLEAR];
    for c in clouds.iter().filter(|c| c.from < cover + 0.03) {
        // (its body in the volume, and how far its heads stand out of that)
        let top = c.base + (80.0 / 112.0 - FLOOR) * c.width * c.squash + 190.0;
        let sight = STOREYS.iter().zip(SIGHT).filter(|(storey, _)| top > **storey).map(|(_, sight)| sight).fold(0.0, f32::max);
        let reach = (((c.width * 0.56 + sight) / texel).ceil() as i32).min(CLEAR as i32 / 2 - 1);
        let middle = (c.at / texel).floor().as_ivec2();
        for y in -reach..=reach {
            for x in -reach..=reach {
                let p = (Vec2::new((middle.x + x) as f32, (middle.y + y) as f32) + 0.5) * texel;
                // (less half a texel's diagonal: never more than the true distance)
                let d = p.distance(c.at) - c.width * 0.53 - texel * 0.75;
                if d > sight {
                    continue;
                }
                let slot = (middle.y + y).rem_euclid(CLEAR as i32) as usize * CLEAR + (middle.x + x).rem_euclid(CLEAR as i32) as usize;
                for (k, storey) in STOREYS.iter().enumerate() {
                    if top > *storey {
                        clear[slot][k] = clear[slot][k].min(d);
                    }
                }
            }
        }
    }
    clear.iter().flatten().map(|d| half(*d)).collect()
}

/// A number as a 16-bit float (none here is too large or too small for one).
/// And back.
fn whole(v: u16) -> f32 {
    let exponent = (v >> 10 & 0x1f) as u32;
    if exponent == 0 {
        return 0.0;
    }
    f32::from_bits((v as u32 & 0x8000) << 16 | (exponent + 127 - 15) << 23 | (v as u32 & 0x3ff) << 13)
}

fn unhalf(h: u16) -> f32 {
    let exponent = (h >> 10 & 0x1f) as i32;
    if exponent == 0 { 0.0 } else { (1.0 + (h & 0x3ff) as f32 / 1024.0) * 2f32.powi(exponent - 15) }
}

fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let exponent = (bits >> 23 & 0xff) as i32 - 127 + 15;
    if exponent <= 0 { sign } else { sign | (exponent as u16) << 10 | (bits >> 13 & 0x3ff) as u16 }
}

fn read(name: &str) -> Option<Vec<u8>> {
    let root = std::env::var("BEVY_ASSET_ROOT").or_else(|_| std::env::var("CARGO_MANIFEST_DIR")).unwrap_or_else(|_| ".".into());
    std::fs::read(format!("{root}/assets/trade_wind/grown/{name}")).ok()
}

/// The tower of cloud the canoe steers by (`docs/trade_wind/grow_tower.py`), for the journey's
/// weather: the distance to its surface over its width. Without its file, air.
pub fn tower_volume() -> Image {
    let (size, texels) = match read("tower.bin").filter(|b| b.starts_with(b"TWTO")) {
        Some(bytes) => {
            let word = |i: usize| u32::from_le_bytes(bytes[4 + i * 4..8 + i * 4].try_into().unwrap());
            (Extent3d { width: word(0), height: word(1), depth_or_array_layers: word(2) }, bytes[16..].to_vec())
        }
        None => {
            warn!("No grown tower of cloud (run docs/trade_wind/grow_tower.py): the journey has none to steer by.");
            (Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, half(1.0).to_le_bytes().to_vec())
        }
    };
    let mut out = image(size, TextureDimension::D3, texels, TextureFormat::R16Float, true);
    if let ImageSampler::Descriptor(sampler) = &mut out.sampler {
        (sampler.address_mode_u, sampler.address_mode_v, sampler.address_mode_w) = (ImageAddressMode::ClampToEdge, ImageAddressMode::ClampToEdge, ImageAddressMode::ClampToEdge);
    }
    out
}

/// The sea of cloud the journey climbs out above (`docs/trade_wind/grow_cloudsea.py`): how far the
/// surface is of a square of it that repeats, 1 for half a kilometre. Without its file, air.
pub fn sea_volume() -> Image {
    let (size, texels) = match read("cloudsea.bin").filter(|b| b.starts_with(b"TWCS")) {
        Some(bytes) => {
            let word = |i: usize| u32::from_le_bytes(bytes[4 + i * 4..8 + i * 4].try_into().unwrap());
            (Extent3d { width: word(0), height: word(1), depth_or_array_layers: word(2) }, bytes[20..].to_vec())
        }
        None => {
            warn!("No grown sea of cloud (run docs/trade_wind/grow_cloudsea.py): the journey's is not drawn.");
            (Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, vec![127])
        }
    };
    let mut out = image(size, TextureDimension::D3, texels, TextureFormat::R8Snorm, true);
    if let ImageSampler::Descriptor(sampler) = &mut out.sampler {
        sampler.address_mode_v = ImageAddressMode::ClampToEdge;
    }
    out
}

/// The cumulus' noise (`grow_clouds.py`), for the other clouds.
pub fn puffs() -> Image {
    match read("cloud_noise.bin") {
        Some(bytes) => noise_image(bytes),
        None => image(Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, TextureDimension::D3, vec![128; 4], TextureFormat::Rgba8Unorm, true),
    }
}

/// The noise with its mipmaps.
fn noise_image(bytes: Vec<u8>) -> Image {
    let side = 128usize;
    let mut level = bytes;
    let mut all = level.clone();
    let mut n = side;
    let mut mips = 1;
    while n > 4 {
        let m = n / 2;
        let mut next = vec![0u8; m * m * m * 4];
        for z in 0..m {
            for y in 0..m {
                for x in 0..m {
                    for c in 0..4 {
                        let mut sum = 4u32;
                        for k in 0..8 {
                            let (a, b, d) = (x * 2 + (k & 1), y * 2 + (k >> 1 & 1), z * 2 + (k >> 2));
                            sum += level[((d * n + b) * n + a) * 4 + c] as u32;
                        }
                        next[((z * m + y) * m + x) * 4 + c] = (sum / 8) as u8;
                    }
                }
            }
        }
        all.extend_from_slice(&next);
        level = next;
        n = m;
        mips += 1;
    }
    let mut out = Image::new_uninit(
        Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: side as u32 },
        TextureDimension::D3,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    out.texture_descriptor.mip_level_count = mips;
    out.data = Some(all);
    out.sampler = image(Extent3d::default(), TextureDimension::D2, vec![0; 4], TextureFormat::Rgba8Unorm, true).sampler;
    out
}

fn spawn(
    mut commands: Commands,
    mut materials: ResMut<Assets<CumulusMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    older: Query<(), With<CloudLayer>>,
    island: Option<Res<super::tahiti::Island>>,
    mut shade: ResMut<CloudShade>,
) {
    let Some(island) = island.filter(|_| enabled() && !older.is_empty()) else {
        return;
    };
    let (Some(bytes), Some(noise)) = (read("clouds.bin"), read("cloud_noise.bin")) else {
        warn!("No grown clouds (run docs/trade_wind/grow_clouds.py): the older ones are drawn.");
        return;
    };
    assert!(bytes.starts_with(b"TWCL"), "clouds.bin: not the grown clouds");
    let word = |i: usize| u32::from_le_bytes(bytes[4 + i * 4..8 + i * 4].try_into().unwrap());
    let (count, x, y, z) = (word(0), word(1), word(2), word(3));
    let volumes = image(
        Extent3d { width: x, height: y, depth_or_array_layers: z * count },
        TextureDimension::D3,
        bytes[20 + count as usize * 4..].to_vec(),
        TextureFormat::R16Float,
        true,
    );
    let clouds = plan();
    let (plan, clear) = plan_images(&clouds);
    info!("Cumulus: {} clouds over {:.0} km of sky.", clouds.len(), TILE / 1000.0);

    // Over Tahiti's summits, where the trade wind is lifted: a bank along the high ridge, its
    // heads uneven, the peaks in its base; a smaller one over the peninsula
    let dem = &island.dem;
    let mut caps = [Vec4::ZERO; CAPS * 2];
    let over: [(f64, f64, f32, f32, f32, f32, f32); 6] = [
        // latitude, longitude, base, width, turn, volume, height over the volume's own
        (-17.612, -149.488, 1330.0, 9800.0, 0.35, 6.0, 0.95),
        (-17.640, -149.440, 1400.0, 7200.0, 0.1, 0.0, 0.95),
        (-17.590, -149.545, 1290.0, 6000.0, 0.9, 1.0, 0.95),
        (-17.668, -149.385, 1360.0, 5600.0, -0.4, 3.0, 1.1),
        (-17.810, -149.205, 1180.0, 5200.0, 0.5, 1.0, 0.9),
        (-17.575, -149.40, 1500.0, 3600.0, 0.3, 4.0, 0.9),
    ];
    for (k, (lat, lon, base, width, turn, volume, tall)) in over.into_iter().enumerate() {
        let at = dem.world_at(lat, lon);
        caps[k * 2] = Vec4::new(at.x, base, at.y, width);
        caps[k * 2 + 1] = Vec4::new(turn, volume, tall, 1.0);
    }
    shade.sky = Some(Arc::new(Grown {
        volumes: bytes[20 + count as usize * 4..].chunks_exact(2).map(|b| whole(u16::from_le_bytes([b[0], b[1]]))).collect(),
        size: (x as usize, y as usize, z as usize),
        clouds,
        caps,
    }));
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(1.0).mesh().ico(3).unwrap())),
        MeshMaterial3d(materials.add(CumulusMaterial {
            sky: Vec4::new(0.4, 1200.0, 1.35, env_or("CUMULUS_STEPS", 110.0)),
            place: Vec4::new(0.0, 0.0, WIND.x, WIND.y),
            caps,
            volumes: images.add(volumes),
            noise: images.add(noise_image(noise)),
            plan: images.add(plan),
            clear: images.add(clear),
            far: Vec4::splat(72_000.0),
        })),
        // (drawn after the sea and before what flies; the shader reads the scene's depth)
        Transform::from_scale(Vec3::splat(40_000.0)),
        NotShadowCaster,
        NoFrustumCulling,
        CumulusSky,
    ));
}

/// How far the summits' clouds have grown in a sky of that `cover`: as the others, they are not
/// there when it is clear. (They always were: the journey's bird over its sea of cloud, at their
/// height, flew inside them, and every mountain was a flat grey.)
fn standing(cover: f32) -> f32 {
    ((cover - 0.08) / 0.16).clamp(0.0, 1.0)
}

/// Keeps the sphere round the camera, and the clouds as the older ones are told to be.
fn follow(
    cameras: Query<&Transform, (With<Camera3d>, Without<CumulusSky>)>,
    mut skies: Query<(&mut Transform, &MeshMaterial3d<CumulusMaterial>), With<CumulusSky>>,
    mut materials: ResMut<Assets<CumulusMaterial>>,
    older: Res<Assets<CloudMaterial>>,
    origin: Res<MapOrigin>,
    seeing: Res<Seeing>,
) {
    let (Ok(camera), Ok((mut sphere, handle))) = (cameras.single(), skies.single_mut()) else {
        return;
    };
    sphere.translation = camera.translation;
    let Some((_, set)) = older.iter().next() else { return };
    // (the older clouds' threshold: 0 overcast, 1 clear and no more than that over 1)
    let cover = env_or("CLOUD_COVER", (1.0 - set.params.x).clamp(0.0, 1.0));
    let sky = Vec4::new(cover, set.slab.x, set.sun.w, 0.0);
    let place = Vec4::new(origin.offset.x, origin.offset.y, WIND.x, WIND.y);
    let Some(now) = materials.get(&handle.0) else { return };
    let grown = standing(cover);
    let stale = now.caps.chunks_exact(2).any(|cap| cap[0].w > 0.0 && (cap[1].w - grown).abs() > 1e-3);
    // (the veil leaves a fiftieth of what is at 1.8 times the visibility)
    let far = (seeing.0 * 1.8).clamp(3000.0, 72_000.0);
    if stale || now.sky.truncate().distance(sky.truncate()) > 1e-3 || now.place != place || (now.far.x - far).abs() > 200.0 {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.far.x = far;
            material.sky = sky.with_w(material.sky.w);
            material.place = place;
            for cap in material.caps.chunks_exact_mut(2).filter(|cap| cap[0].w > 0.0) {
                cap[1].w = grown;
            }
        }
    }
}
