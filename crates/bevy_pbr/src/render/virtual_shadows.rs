//! What every view binds of the virtual shadow maps, whether they are in use or not. Their passes are the
//! meshlets' ([`meshlet::virtual_shadows`](crate::meshlet)): it is meshlets they draw.

use bevy_app::{App, Plugin};
use bevy_ecs::prelude::*;
use bevy_math::{IVec4, Mat4, UVec4, Vec4};
use bevy_reflect::{std_traits::ReflectDefault, Reflect};
use bevy_render::{
    extract_resource::{ExtractResource, ExtractResourcePlugin},
    render_resource::{
        encase::StorageBuffer,
        Buffer, BufferInitDescriptor, BufferUsages, ShaderType,
    },
    renderer::RenderDevice,
    GpuResourceAppExt, RenderApp,
};

/// Levels, pages along a level's side, texels along a page's: as in `virtual_shadow_types.wesl`.
pub const VIRTUAL_SHADOW_LEVELS: usize = 9;
pub const VIRTUAL_SHADOW_PAGES: u32 = 32;
pub const VIRTUAL_SHADOW_PAGE: u32 = 128;
/// Metres a texel of the finest level.
pub const VIRTUAL_SHADOW_FINEST: f32 = 0.015625;

/// Virtual shadow maps for the sun, in place of the cascades for what is drawn as meshlets.
///
/// The shadow map is thought of as nine levels round the camera, 4096 texels across each, the texels of
/// the finest a centimetre and a half wide and of the others twice as wide as the one before: to eight
/// kilometres. Of all that only the pages (128 texels across) exist that a pixel of the picture falls on,
/// in the level whose texels are as large as that pixel. So shade is as sharp as the picture at every
/// distance, and what is far off and stands still keeps its pages from frame to frame.
///
/// They are for the first directional light alone, and for meshlets: other meshes cast their shade
/// through the cascades as ever.
#[derive(Resource, ExtractResource, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Resource, Default, Clone, PartialEq)]
#[extract_app(RenderApp)]
pub struct VirtualShadowMaps {
    /// Whether they are in use. Off, they cost nothing but the memory they have once had.
    pub enabled: bool,
    /// How many pixels wide a texel is wanted: 1 for shade as sharp as the picture, 2 for a quarter of the
    /// pages.
    pub pixels_per_texel: f32,
    /// How wide a texel may be beside how far the camera's flight takes what it falls on across the picture in
    /// a thirtieth of a second: 0 for shade as sharp in flight as at rest.
    pub smear: f32,
    /// The error casters may be drawn with, in texels.
    pub error_texels: f32,
    /// How many frames a page of each level is kept before it is drawn again: 1 where what casts shade sways
    /// in the wind near by, hundreds where it is not seen to.
    pub refresh: [u32; VIRTUAL_SHADOW_LEVELS],
    /// How many of those kept longest are drawn again in a frame, at most.
    pub budget: u32,
    /// Pages there is memory for, 64 KB each.
    pub pool_pages: u32,
    /// The sun's radius as it is seen, in radians: how soft the edge of its shade is.
    pub sun_radius: f32,
    /// How far off what casts shade is looked for, in metres: how wide the softest edge may get.
    pub softest: f32,
    /// How many metres behind something else a caster must stand to be left out.
    pub behind: f32,
}

impl Default for VirtualShadowMaps {
    fn default() -> Self {
        Self {
            enabled: false,
            pixels_per_texel: 1.0,
            smear: 0.08,
            error_texels: 3.0,
            // (three near levels and parts of the fourth: something in each frame of four)
            refresh: [4, 4, 4, 12, 120, 240, 480, 600, 600],
            budget: 24,
            pool_pages: 1536,
            sun_radius: 0.0047,
            softest: 60.0,
            behind: 0.35,
        }
    }
}

/// `VirtualShadowParams` in `virtual_shadow_types.wesl`.
#[derive(ShaderType, Clone, Copy, Default, Debug)]
pub struct VirtualShadowParams {
    pub light_from_world: [Mat4; VIRTUAL_SHADOW_LEVELS],
    pub windows: [Vec4; VIRTUAL_SHADOW_LEVELS],
    pub corners: [IVec4; VIRTUAL_SHADOW_LEVELS],
    pub depth: Vec4,
    pub eye: Vec4,
    pub detail: Vec4,
    pub moving: Vec4,
    pub refresh: [UVec4; VIRTUAL_SHADOW_LEVELS],
    pub frame: u32,
    pub air: u32,
    pub pool_pages: u32,
    pub budget: u32,
}

impl VirtualShadowParams {
    /// As the GPU reads it.
    pub fn bytes(&self) -> Vec<u8> {
        let mut buffer = StorageBuffer::new(Vec::new());
        buffer.write(self).expect("the parameters can be laid out");
        buffer.into_inner()
    }
}

/// What the materials read: until virtual shadow maps are first used, next to nothing.
#[derive(Resource)]
pub struct VirtualShadowBuffers {
    /// `VirtualShadows`: the parameters and the table of pages.
    pub state: Buffer,
    /// The pages' texels.
    pub pool: Buffer,
    /// Whether these are the ones the passes fill.
    pub real: bool,
}

impl FromWorld for VirtualShadowBuffers {
    fn from_world(world: &mut World) -> Self {
        let device = world.resource::<RenderDevice>();
        // (all zero: not in use)
        let mut state = VirtualShadowParams::default().bytes();
        state.extend_from_slice(&[0; 16]);
        let buffer = |label, contents: &[u8]| {
            device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            })
        };
        Self {
            state: buffer("virtual_shadows_unused", &state),
            pool: buffer("virtual_shadow_pool_unused", &[0; 16]),
            real: false,
        }
    }
}

/// Adds [`VirtualShadowMaps`], and the buffers every view binds for them.
pub struct VirtualShadowBuffersPlugin;

impl Plugin for VirtualShadowBuffersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VirtualShadowMaps>()
            .add_plugins(ExtractResourcePlugin::<VirtualShadowMaps>::default());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .init_resource::<VirtualShadowMaps>()
                .init_gpu_resource::<VirtualShadowBuffers>();
        }
    }
}
