//! Screen-space one-bounce global illumination near the camera (`trade_wind_ssgi.wesl`).
//!
//! A full-screen pass between the opaque pass and the sky/water: each pixel gathers the light
//! the lit surfaces within a few metres send back to it, from this frame's colour, depth and
//! normals (the depth and normal prepasses SSAO already needs). It fades out with distance
//! into the baked bounce (`bounce_bake` in `tahiti.rs`), which follows the same rule at 30 m.

use bevy::{
    core_pipeline::{
        core_3d::main_opaque_pass_3d, prepass::ViewPrepassTextures, schedule::Core3d,
        FullscreenShader,
    },
    pbr::{main_transmissive_pass_3d, RenderSkySystems},
    prelude::*,
    render::{
        extract_component::{
            ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
            UniformComponentPlugin,
        },
        render_resource::{
            binding_types::{texture_2d, texture_depth_2d, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        view::{ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms},
        RenderApp, RenderStartup,
    },
};

/// On a camera: screen-space bounce light. `frame` is advanced each frame (noise rotation).
#[derive(Component, Clone, Copy, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
pub struct Ssgi {
    /// Gather radius in metres.
    pub radius: f32,
    pub intensity: f32,
    /// Distances where it fades out (into the baked bounce).
    pub fade_start: f32,
    pub fade_end: f32,
    pub frame: f32,
    pub _pad0: f32,
    pub _pad1: f32,
    pub _pad2: f32,
}

impl Default for Ssgi {
    fn default() -> Self {
        Self { radius: 6.0, intensity: 1.0, fade_start: 40.0, fade_end: 120.0, frame: 0.0, _pad0: 0.0, _pad1: 0.0, _pad2: 0.0 }
    }
}

pub struct SsgiPlugin;

impl Plugin for SsgiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((ExtractComponentPlugin::<Ssgi>::default(), UniformComponentPlugin::<Ssgi>::default()))
            .add_systems(Update, |mut q: Query<&mut Ssgi>| {
                for mut s in &mut q {
                    s.frame = (s.frame + 1.0) % 1024.0;
                }
            });
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(RenderStartup, init_pipeline).add_systems(
            Core3d,
            // Strictly ordered (the Core3d sets chain weakly): after the opaque surfaces are lit,
            // before the sky and before the water copies the opaque image for its refraction
            ssgi_pass
                .after(main_opaque_pass_3d)
                .before(RenderSkySystems)
                .before(main_transmissive_pass_3d),
        );
        // The sky pass also lays the air's haze over what is drawn, by its depth. Bevy leaves its
        // order with the transmissive pass open, and it ran first: the land faded with distance
        // and the sea, drawn after, did not (a pale island on a dark sea, the far shore lost in
        // it), and the sea bed was hazed as if no water lay over it. After the sea, the haze
        // falls on the water's surface too. `SEA_HAZE=0` for the old order
        if !std::env::var("SEA_HAZE").is_ok_and(|v| v == "0") {
            render_app.configure_sets(Core3d, RenderSkySystems.after(main_transmissive_pass_3d));
        }
    }
}

#[derive(Resource)]
struct SsgiPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline_id: CachedRenderPipelineId,
}

fn init_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    fullscreen_shader: Res<FullscreenShader>,
    pipeline_cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "trade_wind_ssgi_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_depth_2d(),
                texture_2d(TextureSampleType::Float { filterable: false }),
                uniform_buffer::<ViewUniform>(true),
                uniform_buffer::<Ssgi>(true),
            ),
        ),
    );
    let pipeline_id = pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("trade_wind_ssgi".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen_shader.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: asset_server.load("shaders/trade_wind_ssgi.wesl"),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba16Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(SsgiPipeline { layout, pipeline_id });
}

fn ssgi_pass(
    view: ViewQuery<(
        &ViewTarget,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Ssgi>,
    )>,
    pipeline: Option<Res<SsgiPipeline>>,
    pipeline_cache: Res<PipelineCache>,
    view_uniforms: Res<ViewUniforms>,
    settings: Res<ComponentUniforms<Ssgi>>,
    render_device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let (target, prepass, view_offset, settings_index) = view.into_inner();
    static LOGGED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let log = |why: &str| {
        if LOGGED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3 {
            info!("SSGI: {why}");
        }
    };
    if target.main_texture_format() != TextureFormat::Rgba16Float {
        log(&format!("main texture is {:?}, skipped", target.main_texture_format()));
        return;
    }
    let (Some(render_pipeline), Some(depth), Some(normal), Some(view_binding), Some(settings_binding)) = (
        pipeline_cache.get_render_pipeline(pipeline.pipeline_id),
        prepass.depth_only_view(),
        prepass.normal_view(),
        view_uniforms.uniforms.binding(),
        settings.uniforms().binding(),
    ) else {
        log(&format!(
            "not ready: pipeline {} depth {} normal {}",
            pipeline_cache.get_render_pipeline(pipeline.pipeline_id).is_some(),
            prepass.depth_only_view().is_some(),
            prepass.normal_view().is_some()
        ));
        return;
    };
    log("running");
    let post = target.post_process_write();
    let bind_group = render_device.create_bind_group(
        "trade_wind_ssgi",
        &pipeline_cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((post.source, depth, normal, view_binding, settings_binding)),
    );
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("trade_wind_ssgi"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(render_pipeline);
    pass.set_bind_group(0, &bind_group, &[view_offset.offset, settings_index.index()]);
    pass.draw(0..3, 0..1);
}
