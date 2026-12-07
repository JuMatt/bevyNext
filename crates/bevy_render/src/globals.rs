use crate::{
    extract_resource::ExtractResource,
    render_resource::{ShaderType, UniformBuffer},
    renderer::{RenderDevice, RenderQueue},
    Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderSystems,
};
use bevy_app::{App, Plugin};
use bevy_diagnostic::FrameCount;
use bevy_ecs::prelude::*;
use bevy_reflect::prelude::*;
use bevy_shader::load_shader_library;
use bevy_time::Time;

pub struct GlobalsPlugin;

impl Plugin for GlobalsPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "globals.wesl");
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .init_gpu_resource::<GlobalsBuffer>()
                .init_resource::<Time>()
                .init_resource::<WorldOrigin>()
                .add_systems(ExtractSchedule, (extract_frame_count, extract_time, extract_world_origin))
                .add_systems(
                    Render,
                    prepare_globals_buffer.in_set(RenderSystems::PrepareResources),
                );
        }
    }
}

fn extract_frame_count(mut commands: Commands, frame_count: Extract<Res<FrameCount>>) {
    commands.insert_resource(**frame_count);
}

fn extract_time(mut commands: Commands, time: Extract<Res<Time>>) {
    commands.insert_resource(**time);
}

/// Where the world's origin is on a map larger than single-precision positions can hold: the
/// map coordinates (x, z) of the point drawn at the origin (Trade Wind: see the
/// `meshlet_forest` example's `origin.rs`). An app that moves its origin sets this in the main
/// world; shaders read it as `globals.origin` and add it to a world position to find the map
/// position. Zero unless set.
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct WorldOrigin(pub bevy_math::Vec2);

fn extract_world_origin(mut commands: Commands, origin: Extract<Option<Res<WorldOrigin>>>) {
    if let Some(origin) = origin.as_deref() {
        commands.insert_resource(*origin);
    }
}

/// Contains global values useful when writing shaders.
/// Currently only contains values related to time.
#[derive(Default, Clone, Resource, ExtractResource, Reflect, ShaderType)]
#[reflect(Resource, Default, Clone)]
#[extract_app(RenderApp)]
pub struct GlobalsUniform {
    /// The time since startup in seconds.
    /// Wraps to 0 after 1 hour.
    time: f32,
    /// The delta time since the previous frame in seconds
    delta_time: f32,
    /// Frame count since the start of the app.
    /// It wraps to zero when it reaches `u32::MAX`.
    frame_count: u32,
    /// WebGL2 structs must be 16 byte aligned.
    #[cfg(all(feature = "webgl", target_arch = "wasm32", not(feature = "webgpu")))]
    _webgl2_padding: f32,
    /// [`WorldOrigin`]: map coordinates (x, z) of the point drawn at the origin.
    origin: bevy_math::Vec2,
}

impl GlobalsUniform {
    /// The time since startup in seconds, as shaders see it (wraps to 0 after 1 hour).
    pub fn time(&self) -> f32 {
        self.time
    }

    /// The delta time since the previous frame in seconds, as shaders see it.
    pub fn delta_time(&self) -> f32 {
        self.delta_time
    }
}

/// The buffer containing the [`GlobalsUniform`]
#[derive(Resource, Default)]
pub struct GlobalsBuffer {
    pub buffer: UniformBuffer<GlobalsUniform>,
}

fn prepare_globals_buffer(
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
    mut globals_buffer: ResMut<GlobalsBuffer>,
    time: Res<Time>,
    frame_count: Res<FrameCount>,
    origin: Res<WorldOrigin>,
) {
    let buffer = globals_buffer.buffer.get_mut();
    buffer.time = time.elapsed_secs_wrapped();
    buffer.delta_time = time.delta_secs();
    buffer.frame_count = frame_count.0;
    buffer.origin = origin.0;

    globals_buffer
        .buffer
        .write_buffer(&render_device, &render_queue);
}
