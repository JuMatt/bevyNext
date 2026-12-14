//! What the sea's own shader (`bevy_fft`) is not told: the clouds' shade on it, the marks the wind
//! leaves, and what its foam looks like (`docs/trade_wind/grow_sea.py`).
//!
//! The shader reads how much of the sun reaches each point of the sea from a map of the whole
//! archipelago, 30 m a texel (`tahiti::FftCalm`, its second channel: the land's shadow). Round the
//! camera, some thirty kilometres across, that channel is written over every few seconds, on a
//! worker thread, with the clouds' shade and the wind's marks in it: rows of ruffled and smooth water
//! along the wind, gusts' dark paws, slicks. It goes into the texture itself; the map the land's
//! shadow was baked into stays as it is.

use super::{cumulus::CloudShade, env_or, origin::MapOrigin, tahiti::FftCalm};
use bevy::{
    asset::{uuid_handle, RenderAssetUsages},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::{
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension, TextureFormat,
        },
        renderer::RenderQueue,
        texture::GpuImage,
        MainWorld, Render, RenderApp, RenderSystems,
    },
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use bevy_fft::water::{foam_texture_image, WaterFoamTexture, WATER_FOAM_TEXTURE_SIZE};
use std::sync::Arc;

/// Side of the square written over, in texels of the map.
const SIDE: usize = 1024;
/// Side of the marks' map, as many texels as the same of the sea's map, repeating.
const MARKS: usize = 1024;
/// Seconds between two: clouds drift by half a texel in that time.
const EVERY: f32 = 2.5;

/// A square of the map's texels: its corner, and four bytes a texel.
type Patch = (UVec2, Vec<u8>);

#[derive(Resource, Default)]
struct SeaLight {
    marks: Option<Arc<Vec<u8>>>,
    task: Option<Task<Patch>>,
    next: f32,
    last: Option<UVec2>,
    ready: Vec<Patch>,
}

#[derive(Resource, Default)]
struct SeaUpload {
    map: Option<AssetId<Image>>,
    patches: Vec<Patch>,
}

/// The foam's pattern with its mipmaps, for the swash on the sand and the surf (`foam_walls` in
/// `trade_wind_land.wesl`).
pub const FOAM_MAP: Handle<Image> = uuid_handle!("0b7c2a46-6f0e-4c0d-8a55-2f7c1d9e4b61");

fn foam_map() -> Image {
    let side = WATER_FOAM_TEXTURE_SIZE as usize;
    let mut level = grown("sea_foam.bin", side).unwrap_or_else(|| {
        foam_texture_image(WATER_FOAM_TEXTURE_SIZE).data.unwrap_or_default().iter().step_by(4).take(side * side).copied().collect()
    });
    let (mut data, mut size, mut mips) = (Vec::new(), side, 0);
    loop {
        data.extend_from_slice(&level);
        mips += 1;
        if size == 1 {
            break;
        }
        let half = size / 2;
        let at = |x: usize, y: usize| level[y * size + x] as u32;
        level = (0..half * half)
            .map(|k| {
                let (x, y) = (k % half * 2, k / half * 2);
                ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8
            })
            .collect();
        size = half;
    }
    let extent = Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 };
    let mut image = Image::new(extent, TextureDimension::D2, data[..side * side].to_vec(), TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// `SEA_LOG=1`: how steep the waves of each of the sea's cascades are, once (mean square slope).
fn steepness(cascades: Query<(&bevy_fft::prelude::OceanCascade, &bevy_fft::ocean::OceanSlopeVariance)>, mut told: Local<bool>) {
    if !*told && cascades.iter().count() >= 4 {
        *told = true;
        for (cascade, slopes) in &cascades {
            info!("Sea: cascade {}: mean square slope {:.4}.", cascade.index, slopes.0);
        }
    }
}

/// `SEA_LIGHT=0`: the sea as its shader has it.
pub struct SeaPlugin;

impl Plugin for SeaPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut().resource_mut::<Assets<Image>>().insert(FOAM_MAP.id(), foam_map()).expect("a handle of its own");
        if env_or("SEA_LOG", 0u8) != 0 {
            app.add_systems(Update, steepness);
        }
        if env_or("SEA_LIGHT", 1u8) == 0 {
            return;
        }
        app.init_resource::<SeaLight>().add_systems(PostStartup, grown_foam).add_systems(PostUpdate, light);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<SeaUpload>()
            .add_systems(bevy::render::ExtractSchedule, |mut main: ResMut<MainWorld>, mut upload: ResMut<SeaUpload>| {
                upload.map = main.get_resource::<FftCalm>().map(|calm| calm.map.id());
                if let Some(mut light) = main.get_resource_mut::<SeaLight>()
                    && !light.ready.is_empty()
                {
                    let patches = core::mem::take(&mut light.ready);
                    upload.patches.extend(patches);
                }
            })
            .add_systems(Render, write.in_set(RenderSystems::PrepareResources));
    }
}

fn grown(name: &str, side: usize) -> Option<Vec<u8>> {
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    std::fs::read(format!("{root}/assets/trade_wind/grown/{name}")).ok().filter(|bytes| bytes.len() == side * side)
}

/// The foam's pattern in place of the library's, whose cells have straight walls: from the air a
/// lagoon behind the surf was a pane of cracked glass. (Its ripples stay: the other channels)
fn grown_foam(foam: Option<Res<WaterFoamTexture>>, mut images: ResMut<Assets<Image>>, mut light: ResMut<SeaLight>) {
    let side = WATER_FOAM_TEXTURE_SIZE as usize;
    if let (Some(foam), Some(pattern)) = (foam, grown("sea_foam.bin", side)) {
        let mut image = foam_texture_image(WATER_FOAM_TEXTURE_SIZE);
        if let Some(data) = image.data.as_mut() {
            for (texel, value) in data.chunks_exact_mut(4).zip(&pattern) {
                texel[0] = *value;
            }
        }
        let _ = images.insert(foam.0.id(), image);
    } else {
        warn!("No grown foam: run docs/trade_wind/grow_sea.py");
    }
    light.marks = grown("sea_marks.bin", MARKS).map(Arc::new);
}

fn light(
    time: Res<Time>,
    mut sea: ResMut<SeaLight>,
    calm: Option<Res<FftCalm>>,
    images: Res<Assets<Image>>,
    clouds: Option<Res<CloudShade>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    origin: Res<MapOrigin>,
) {
    if let Some(task) = &mut sea.task {
        let Some(patch) = block_on(future::poll_once(task)) else { return };
        sea.task = None;
        sea.ready.push(patch);
    }
    let now = time.elapsed_secs();
    let (Some(calm), Some(camera)) = (calm, cameras.iter().next()) else { return };
    if now < sea.next {
        return;
    }
    // (the seconds the shaders' clouds drift by)
    let Some(shade) = clouds.and_then(|c| c.over_sea(time.elapsed_secs_wrapped())) else { return };
    let Some(image) = images.get(&calm.map) else { return };
    let (Some(data), size) = (image.data.as_ref(), UVec2::new(image.width(), image.height())) else { return };
    if size.min_element() < SIDE as u32 {
        return;
    }
    sea.next = now + EVERY;
    let texel = calm.rect.zw() / size.as_vec2();
    let corner_of = |eye: Vec2| {
        let at = (eye - calm.rect.xy()) / texel - SIDE as f32 * 0.5;
        at.round().as_ivec2().clamp(IVec2::ZERO, size.as_ivec2() - SIDE as i32).as_uvec2()
    };
    let corner = corner_of(origin.map(camera.translation()).xz());
    let square = |corner: UVec2| -> Vec<u8> {
        let mut out = Vec::with_capacity(SIDE * SIDE * 4);
        for j in 0..SIDE {
            let from = ((corner.y as usize + j) * size.x as usize + corner.x as usize) * 4;
            out.extend_from_slice(&data[from..from + SIDE * 4]);
        }
        out
    };
    // (a jump across the map: what was written there goes back to the land's own)
    if let Some(last) = sea.last.replace(corner)
        && last.as_vec2().distance(corner.as_vec2()) > SIDE as f32 * 0.1
    {
        let back = square(last);
        sea.ready.push((last, back));
    }
    let mut texels = square(corner);
    let marks = sea.marks.clone();
    let from = calm.rect.xy();
    sea.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        for j in 0..SIDE {
            for i in 0..SIDE {
                let at = corner + UVec2::new(i as u32, j as u32);
                let p = from + (at.as_vec2() + 0.5) * texel;
                // (nothing of it at the square's edge, so that no line shows there)
                let edge = (i.min(j).min(SIDE - 1 - i).min(SIDE - 1 - j)) as f32 / (SIDE as f32 * 0.15);
                let weight = edge.min(1.0);
                let mark = marks.as_ref().map_or(1.0, |m| {
                    // (over their own mean, so that the sea keeps its light in sum)
                    0.45 + m[(at.y as usize % MARKS) * MARKS + at.x as usize % MARKS] as f32 / 255.0 * 1.04
                });
                let t = &mut texels[(j * SIDE + i) * 4 + 1];
                *t = (*t as f32 * (1.0 + (shade.at(p) * mark - 1.0) * weight)).clamp(0.0, 255.0) as u8;
            }
        }
        (corner, texels)
    }));
}

/// Into the texture itself (see `cumulus::write_shade`).
fn write(mut upload: ResMut<SeaUpload>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    if upload.patches.is_empty() {
        return;
    }
    let Some(image) = upload.map.and_then(|map| images.get(map)) else { return };
    for (corner, texels) in upload.patches.drain(..) {
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d { x: corner.x, y: corner.y, z: 0 },
                aspect: TextureAspect::All,
            },
            &texels,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIDE as u32 * 4), rows_per_image: Some(SIDE as u32) },
            Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 },
        );
    }
}
