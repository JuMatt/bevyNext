//! MetalFX upscaling for the bench (`UPSCALE=metalfx`): temporal super-resolution (`AA=metalfx`,
//! the island's default), or spatial after Bevy's temporal anti-aliasing (`AA=taa`).
//!
//! The temporal scaler builds the picture at the window's resolution out of many frames rendered
//! below it, each shifted by another fraction of a pixel (`jitter`): detail finer than the
//! rendered pixels is seen over a few frames, where enlarging one frame can only blur or sharpen
//! what it has. It takes the frame's colour, its depth, and where each pixel was last frame, which
//! Bevy's prepass writes for the meshes it draws and `complete_motion` works out for the rest, the
//! sea's surface and the sky (`trade_wind_motion.wesl`). It is the anti-aliasing too.
//!
//! The 3D camera renders at the bench's resolution (`HEIGHT`, 720p by default) into an
//! offscreen image; MetalFX's spatial scaler upscales it into a second image at the window's
//! resolution (`OUT_HEIGHT`, 1080p by default), and a 2D camera shows that image in the window.
//! The scaler is Apple's, called through the Metal objects underneath wgpu: it runs in its own
//! command buffer, submitted after the 3D camera's and before the 2D camera's.
//!
//! Both images are `Rgba16Float`: Bevy writes tonemapped linear colour into the first, the scaler
//! works in its linear mode, and the 2D camera's sprite encodes the result for the window.
#![allow(unsafe_code, reason = "MetalFX is reached through raw Objective-C messages")]

use bevy::{
    camera::RenderTarget,
    core_pipeline::{
        prepass::{
            DepthPrepass, MotionVectorPrepass, PreviousViewData, PreviousViewUniformOffset, PreviousViewUniforms,
            ViewPrepassTextures,
        },
        schedule::{Core2d, Core3d, Core3dSystems},
        tonemapping::tonemapping,
        Core2dSystems, FullscreenShader,
    },
    diagnostic::FrameCount,
    pbr::RenderSkySystems,
    post_process::motion_blur::{motion_blur, MotionBlurVectors},
    prelude::*,
    shader::ShaderRef,
    sprite_render::{Material2d, Material2dPlugin, MeshMaterial2d},
    render::{
        camera::{ExtractedCamera, MipBias, TemporalJitter},
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{texture_2d, texture_depth_2d, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        texture::{CachedTexture, GpuImage, TextureCache},
        view::{ExtractedView, ViewDepthStencilTexture, ViewUniform, ViewUniformOffset, ViewUniforms},
        Render, RenderApp, RenderStartup, RenderSystems,
    },
};
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
};
use wgpu::hal::api::Metal;

#[link(name = "MetalFX", kind = "framework")]
unsafe extern "C" {}

/// `MTLPixelFormatRGBA16Float`.
const RGBA16_FLOAT: usize = 115;
/// `MTLPixelFormatRG16Float` and `MTLPixelFormatDepth32Float`.
const RG16_FLOAT: usize = 65;
const DEPTH32_FLOAT: usize = 252;
/// `MTLFXSpatialScalerColorProcessingModeLinear`.
const LINEAR: isize = 1;

/// On the 3D camera: temporal super-resolution. It takes the place of any other anti-aliasing.
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
#[require(TemporalJitter, MipBias, DepthPrepass, MotionVectorPrepass)]
pub struct MetalFxTemporal;

/// Frames before the jitter repeats: eight for each rendered pixel's worth of the output's, at
/// the usual two to one.
const JITTER_PHASES: u32 = 32;

/// The `i`-th point of the Halton sequence in `base`, 0 to 1.
fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1.0, 0.0);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

fn jitter(frame: Res<FrameCount>, mut cameras: Query<&mut TemporalJitter, With<MetalFxTemporal>>) {
    let i = frame.0 % JITTER_PHASES + 1;
    for mut jitter in &mut cameras {
        jitter.offset = Vec2::new(halton(i, 2), halton(i, 3)) - 0.5;
    }
}

/// Motion vectors of the whole picture (see `trade_wind_motion.wesl`).
#[derive(Component)]
struct CompleteMotion(CachedTexture);

#[derive(Resource)]
struct MotionPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline_id: CachedRenderPipelineId,
}

fn init_motion(mut commands: Commands, asset_server: Res<AssetServer>, fullscreen: Res<FullscreenShader>, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "trade_wind_motion_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_depth_2d(),
                texture_depth_2d(),
                texture_2d(TextureSampleType::Float { filterable: false }),
                uniform_buffer::<ViewUniform>(true),
                uniform_buffer::<PreviousViewData>(true),
            ),
        ),
    );
    let pipeline_id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("trade_wind_motion".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: asset_server.load("shaders/trade_wind_motion.wesl"),
            targets: vec![Some(ColorTargetState { format: TextureFormat::Rg16Float, blend: None, write_mask: ColorWrites::ALL })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(MotionPipeline { layout, pipeline_id });
}

fn prepare_motion(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    cameras: Query<(Entity, &ExtractedCamera), With<MetalFxTemporal>>,
) {
    for (entity, camera) in &cameras {
        let Some(size) = camera.physical_target_size else { continue };
        let texture = textures.get(
            &device,
            TextureDescriptor {
                label: Some("trade_wind_motion"),
                size: Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rg16Float,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
                view_formats: &[],
            },
        );
        // (the motion blur goes by it too: by the prepass's alone the sea, however fast it went by, was as sharp
        // as if it stood still)
        commands.entity(entity).insert((MotionBlurVectors(texture.default_view.clone()), CompleteMotion(texture)));
    }
}

fn complete_motion(
    view: ViewQuery<(
        &CompleteMotion,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &PreviousViewUniformOffset,
    ), With<MetalFxTemporal>>,
    pipeline: Option<Res<MotionPipeline>>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    previous: Res<PreviousViewUniforms>,
    device: Res<RenderDevice>,
    mut dump: Local<MotionDump>,
    mut ctx: RenderContext,
) {
    let (motion, depth, prepass, view_offset, previous_offset) = view.into_inner();
    let Some(pipeline) = pipeline else { return };
    let (Some(render_pipeline), Some(depth), Some(early), Some(vectors), Some(views), Some(previous)) = (
        cache.get_render_pipeline(pipeline.pipeline_id),
        depth.attachment.depth_stencil_views().depth_only_view(),
        prepass.depth_only_view(),
        prepass.motion_vectors_view(),
        views.uniforms.binding(),
        previous.uniforms.binding(),
    ) else {
        return;
    };
    let bind_group = device.create_bind_group(
        "trade_wind_motion",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((depth, early, vectors, views, previous)),
    );
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("trade_wind_motion"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &motion.0.default_view,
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
    pass.set_bind_group(0, &bind_group, &[view_offset.offset, previous_offset.offset]);
    pass.draw(0..3, 0..1);
    drop(pass);
    dump.take(&motion.0.texture, &device, ctx.command_encoder());
}

/// `MOTION_DUMP=path,frame`: the motion vectors of that frame and the three after it, written to
/// `path.0` to `path.3`: the width and height (u32), then two half floats a pixel, in UV. To see
/// what a moving thing really hands the scaler.
#[derive(Default)]
struct MotionDump {
    frame: u32,
    taken: Vec<(Buffer, UVec2, u32)>,
}

impl MotionDump {
    fn take(&mut self, texture: &Texture, device: &RenderDevice, encoder: &mut CommandEncoder) {
        static WANTED: std::sync::OnceLock<Option<(String, u32)>> = std::sync::OnceLock::new();
        let wanted = WANTED.get_or_init(|| {
            let text = std::env::var("MOTION_DUMP").ok()?;
            let (path, frame) = text.rsplit_once(',')?;
            Some((path.to_string(), frame.parse().ok()?))
        });
        let Some((path, first)) = wanted else { return };
        self.frame += 1;
        let size = UVec2::new(texture.width(), texture.height());
        let stride = (size.x * 4).next_multiple_of(256);
        if (*first..*first + 4).contains(&self.frame) {
            let buffer = device.create_buffer(&BufferDescriptor {
                label: Some("motion_dump"),
                size: (stride * size.y) as u64,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None },
                },
                Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            );
            self.taken.push((buffer, size, stride));
        } else if self.frame == *first + 12 {
            for (k, (buffer, size, stride)) in self.taken.drain(..).enumerate() {
                let slice = buffer.slice(..);
                slice.map_async(MapMode::Read, |_| {});
                let _ = device.poll(PollType::wait_indefinitely());
                let Ok(data) = slice.get_mapped_range() else { continue };
                let mut out = [size.x.to_le_bytes(), size.y.to_le_bytes()].concat();
                for row in data.chunks(stride as usize) {
                    out.extend_from_slice(&row[..(size.x * 4) as usize]);
                }
                if let Err(e) = std::fs::write(format!("{path}.{k}"), out) {
                    error!("MOTION_DUMP: {e}");
                }
            }
            info!("Motion vectors written to {path}.0 to .3.");
        }
    }
}

/// The images the scaler reads and writes, with their sizes.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct MetalFxImages {
    pub input: Handle<Image>,
    pub output: Handle<Image>,
    /// `STILL_IMAGE=1`: what the window would show, drawn into an image at the output's size.
    pub shown: Option<Handle<Image>>,
    pub input_size: UVec2,
    pub output_size: UVec2,
    /// The temporal scaler's, and never the spatial one's.
    pub temporal: bool,
}

/// Shows the upscaled picture, sharpened at its own resolution (`trade_wind_present.wesl`;
/// `PRESENT_SHARPEN`, 0 to 1).
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct PresentMaterial {
    #[texture(0)]
    #[sampler(1)]
    picture: Handle<Image>,
    #[uniform(2)]
    settings: Vec4,
}

impl Material2d for PresentMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_present.wesl".into()
    }
}

/// How much of the photograph's print the picture gets, 0 to 1 (`print` in
/// `trade_wind_present.wesl`): the day's, not the sunset's (`day_grade`).
#[derive(Resource, Default)]
pub struct Print(pub f32);

fn set_print(print: Res<Print>, mut presents: ResMut<Assets<PresentMaterial>>) {
    let stale = presents.iter().any(|(_, m)| (m.settings.y - print.0).abs() > 0.002);
    if stale {
        for (_, mut material) in presents.iter_mut() {
            material.settings.y = print.0;
        }
    }
}

/// The square it is shown on.
#[derive(Component)]
struct Presented;

/// Marks the 2D camera that shows the upscaled image; the scaler runs in its view.
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct MetalFxDisplay;

pub struct MetalFxPlugin;

impl Plugin for MetalFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractResourcePlugin::<MetalFxImages>::default(),
            ExtractComponentPlugin::<MetalFxDisplay>::default(),
            ExtractComponentPlugin::<MetalFxTemporal>::default(),
            Material2dPlugin::<PresentMaterial>::default(),
        ))
        .init_resource::<Print>()
        .add_systems(Update, (fit_window, set_print));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, init_motion)
            .add_systems(
                Render,
                (jitter.in_set(RenderSystems::PrepareViews), prepare_motion.in_set(RenderSystems::PrepareResources)),
            )
            .add_systems(
                Core3d,
                // (strictly after all that writes depth: the sea's surface last)
                complete_motion
                    .in_set(Core3dSystems::PostProcess)
                    .after(RenderSkySystems)
                    .after(Core3dSystems::MainPass)
                    .before(motion_blur)
                    .before(tonemapping),
            )
            .add_systems(
                Core2d,
                upscale
                    .in_set(Core2dSystems::Prepass)
                    .before(Core2dSystems::MainPass),
            );
    }
}

/// Creates the two images and the 2D camera that shows the upscaled one; returns the render
/// target for the 3D camera, which must render before (lower `order` than) the 2D camera.
pub fn setup(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    presents: &mut Assets<PresentMaterial>,
    input_size: UVec2,
    output_size: UVec2,
    temporal: bool,
) -> RenderTarget {
    let input = images.add(Image::new_target_texture(
        input_size.x,
        input_size.y,
        TextureFormat::Rgba16Float,
        None,
    ));
    let mut out = Image::new_target_texture(output_size.x, output_size.y, TextureFormat::Rgba16Float, None);
    // The scaler writes it from a compute kernel
    out.texture_descriptor.usage |= TextureUsages::STORAGE_BINDING;
    let output = images.add(out);
    // For stills: a window that is covered, or behind a locked screen, is not drawn, and with it
    // neither the scaler nor the sharpening ran; the whole chain goes to an image instead
    let shown = (crate::env_or("STILL_IMAGE", 0u8) == 1)
        .then(|| images.add(Image::new_target_texture(output_size.x, output_size.y, TextureFormat::Rgba8UnormSrgb, None)));
    commands.insert_resource(MetalFxImages {
        input: input.clone(),
        output: output.clone(),
        shown: shown.clone(),
        input_size,
        output_size,
        temporal,
    });
    let mut display = commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            // Black bars where the window's shape differs from the image's (fullscreen)
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        // The upscaled image fills the window whatever its size (fullscreen included), kept
        // whole at its aspect: only this last copy stretches, the 3D still renders at its
        // resolution and MetalFX still upscales to its output
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::AutoMin {
                min_width: output_size.x as f32,
                min_height: output_size.y as f32,
            },
            ..OrthographicProjection::default_2d()
        }),
        // The meshlet renderer refuses any camera with MSAA
        Msaa::Off,
        MetalFxDisplay,
    ));
    if let Some(shown) = shown {
        display.insert(RenderTarget::Image(shown.into()));
        // `STILL_UI=1`: with the interface on it, as the window would have it
        if crate::env_or("STILL_UI", 0u8) != 0 {
            display.insert(bevy::ui::IsDefaultUiCamera);
        }
    }
    // (a unit square, scaled to the picture's size in `fit_window`)
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial2d(presents.add(PresentMaterial {
            picture: output,
            settings: Vec4::new(crate::env_or("PRESENT_SHARPEN", if temporal { 0.8 } else { 0.0 }), 0.0, 0.0, 0.0),
        })),
        Transform::from_scale(output_size.as_vec2().extend(1.0)),
        Presented,
    ));
    info!(
        "MetalFX {} upscaling: {}x{} to {}x{}.",
        if temporal { "temporal" } else { "spatial" },
        input_size.x,
        input_size.y,
        output_size.x,
        output_size.y
    );
    RenderTarget::Image(input.into())
}

/// Keeps the upscaled image the window's shape, and the 3D render with it: a MacBook's screen is
/// 16:10, and the 16:9 image was shown on it between black bars (the captions at the bottom of
/// the interface fell in the lower one). The height stays; the width follows the window.
fn fit_window(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    fx: Option<ResMut<MetalFxImages>>,
    mut images: ResMut<Assets<Image>>,
    mut squares: Query<&mut Transform, With<Presented>>,
    mut presents: ResMut<Assets<PresentMaterial>>,
    mut cameras: Query<&mut Projection, With<MetalFxDisplay>>,
) {
    let (Some(mut fx), Ok(window)) = (fx, windows.single()) else {
        return;
    };
    let (w, h) = (window.physical_width(), window.physical_height());
    // (a still keeps the shape it was asked for, 16:9, as the photographs it is held against)
    if w < 16 || h < 16 || fx.shown.is_some() {
        return;
    }
    let aspect = w as f32 / h as f32;
    if (aspect - fx.output_size.x as f32 / fx.output_size.y as f32).abs() < 0.01 {
        return;
    }
    let size = UVec2::new(((fx.output_size.y as f32 * aspect) as u32 / 2 * 2).max(2), fx.output_size.y);
    if let Some(mut image) = images.get_mut(&fx.output) {
        image.resize(bevy::render::render_resource::Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 });
    }
    fx.output_size = size;
    for mut square in &mut squares {
        square.scale = size.as_vec2().extend(1.0);
    }
    // (a material holds on to the texture it was bound with: touched, it is bound again, to the
    // resized picture. Without this the game's screen was black)
    for _ in presents.iter_mut() {}
    for mut projection in &mut cameras {
        if let Projection::Orthographic(o) = projection.as_mut() {
            o.scaling_mode = bevy::camera::ScalingMode::AutoMin { min_width: size.x as f32, min_height: size.y as f32 };
        }
    }
    let height = fx.input_size.y;
    set_input_height(&mut images, &mut fx, height);
}

/// Changes the resolution the 3D camera renders at (the image the scaler reads), keeping
/// the output's: the game's setting. The scaler is remade for the new size when next it runs.
pub fn set_input_height(images: &mut Assets<Image>, fx: &mut MetalFxImages, height: u32) {
    let aspect = fx.output_size.x as f32 / fx.output_size.y as f32;
    let size = UVec2::new(((height as f32 * aspect) as u32 / 2 * 2).max(2), height.min(fx.output_size.y));
    if size == fx.input_size {
        return;
    }
    if let Some(mut image) = images.get_mut(&fx.input) {
        image.resize(bevy::render::render_resource::Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 });
        fx.input_size = size;
        info!("MetalFX: rendering at {}x{} now, upscaled to {}x{}.", size.x, size.y, fx.output_size.x, fx.output_size.y);
    }
}

/// A scaler for one pair of sizes.
struct Scaler {
    scaler: Retained<AnyObject>,
    sizes: (UVec2, UVec2),
    temporal: bool,
    /// Where the camera was last frame: a jump forgets what was built up.
    eye: Option<Vec3>,
}

// The scaler is only used from the render world's systems, one at a time
unsafe impl Send for Scaler {}
unsafe impl Sync for Scaler {}

/// Raw Objective-C object behind a Metal protocol reference from wgpu-hal.
fn object<T>(raw: &T) -> &AnyObject {
    // SAFETY: wgpu-hal's Metal handles are `ProtocolObject`s, which are Objective-C objects
    unsafe { &*(raw as *const T as *const AnyObject) }
}

/// Creates the scaler, or explains why it can't be.
fn new_scaler(device: &AnyObject, input: UVec2, output: UVec2) -> Result<Retained<AnyObject>, &'static str> {
    let class = AnyClass::get(c"MTLFXSpatialScalerDescriptor").ok_or("MetalFX is not available")?;
    // SAFETY: the messages are those of `MTLFXSpatialScalerDescriptor`, with their argument types
    unsafe {
        let supported: Bool = msg_send![class, supportsDevice: device];
        if !supported.as_bool() {
            return Err("this GPU does not support MetalFX spatial scaling");
        }
        let descriptor: Retained<AnyObject> = msg_send![class, new];
        let _: () = msg_send![&*descriptor, setColorTextureFormat: RGBA16_FLOAT];
        let _: () = msg_send![&*descriptor, setOutputTextureFormat: RGBA16_FLOAT];
        let _: () = msg_send![&*descriptor, setInputWidth: input.x as usize];
        let _: () = msg_send![&*descriptor, setInputHeight: input.y as usize];
        let _: () = msg_send![&*descriptor, setOutputWidth: output.x as usize];
        let _: () = msg_send![&*descriptor, setOutputHeight: output.y as usize];
        let _: () = msg_send![&*descriptor, setColorProcessingMode: LINEAR];
        let scaler: Option<Retained<AnyObject>> = msg_send![&*descriptor, newSpatialScalerWithDevice: device];
        let scaler = scaler.ok_or("MetalFX refused to create the scaler")?;
        let input_usage: usize = msg_send![&*scaler, colorTextureUsage];
        let output_usage: usize = msg_send![&*scaler, outputTextureUsage];
        info!("MetalFX scaler ready (input usage {input_usage:#x}, output usage {output_usage:#x}).");
        Ok(scaler)
    }
}

/// Creates the temporal scaler, or explains why it can't be.
fn new_temporal_scaler(device: &AnyObject, input: UVec2, output: UVec2) -> Result<Retained<AnyObject>, &'static str> {
    let class = AnyClass::get(c"MTLFXTemporalScalerDescriptor").ok_or("MetalFX's temporal scaler is not available")?;
    // SAFETY: the messages are those of `MTLFXTemporalScalerDescriptor`, with their argument types
    unsafe {
        let supported: Bool = msg_send![class, supportsDevice: device];
        if !supported.as_bool() {
            return Err("this GPU does not support MetalFX temporal scaling");
        }
        let descriptor: Retained<AnyObject> = msg_send![class, new];
        let _: () = msg_send![&*descriptor, setColorTextureFormat: RGBA16_FLOAT];
        let _: () = msg_send![&*descriptor, setDepthTextureFormat: DEPTH32_FLOAT];
        let _: () = msg_send![&*descriptor, setMotionTextureFormat: RG16_FLOAT];
        let _: () = msg_send![&*descriptor, setOutputTextureFormat: RGBA16_FLOAT];
        let _: () = msg_send![&*descriptor, setInputWidth: input.x as usize];
        let _: () = msg_send![&*descriptor, setInputHeight: input.y as usize];
        let _: () = msg_send![&*descriptor, setOutputWidth: output.x as usize];
        let _: () = msg_send![&*descriptor, setOutputHeight: output.y as usize];
        // (the colour comes tonemapped: no exposure to find)
        let _: () = msg_send![&*descriptor, setAutoExposureEnabled: Bool::NO];
        let _: () = msg_send![&*descriptor, setRequiresSynchronousInitialization: Bool::YES];
        let scaler: Option<Retained<AnyObject>> = msg_send![&*descriptor, newTemporalScalerWithDevice: device];
        let scaler = scaler.ok_or("MetalFX refused to create the temporal scaler")?;
        // Where the picture was last frame, in pixels, from this frame's place; Bevy's vectors run
        // the other way, in UV
        let _: () = msg_send![&*scaler, setMotionVectorScaleX: -(input.x as f32)];
        let _: () = msg_send![&*scaler, setMotionVectorScaleY: -(input.y as f32)];
        let _: () = msg_send![&*scaler, setDepthReversed: Bool::YES];
        info!("MetalFX temporal scaler ready: {}x{} to {}x{}.", input.x, input.y, output.x, output.y);
        Ok(scaler)
    }
}

fn upscale(
    _view: ViewQuery<&MetalFxDisplay>,
    cameras: Query<(&CompleteMotion, &ViewDepthStencilTexture, &TemporalJitter, &ExtractedView), With<MetalFxTemporal>>,
    images: Option<Res<MetalFxImages>>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    mut scaler: Local<Option<Scaler>>,
    mut failed: Local<bool>,
    mut ctx: RenderContext,
) {
    let Some(images) = images else {
        return;
    };
    if *failed {
        return;
    }
    let (Some(input), Some(output)) = (gpu_images.get(&images.input), gpu_images.get(&images.output)) else {
        return;
    };
    let sizes = (images.input_size, images.output_size);
    // What the temporal scaler needs besides the colour, all of this frame's size
    let camera = cameras.iter().next();
    let temporal = images.temporal;
    // (a frame whose motion or depth is not there yet is left as the last one was: it used to go
    // through the spatial scaler)
    if temporal && camera.is_none() {
        return;
    }
    if let Some((motion, depth, _, _)) = camera {
        let fits = |t: &Texture| UVec2::new(t.width(), t.height()) == sizes.0;
        if !fits(&motion.0.texture) || !fits(&depth.attachment.texture.texture) || !fits(&input.texture) {
            return;
        }
    }
    if scaler.as_ref().is_none_or(|s| s.sizes != sizes || s.temporal != temporal) {
        // SAFETY: the device is only read to create the scaler
        let Some(hal_device) = (unsafe { device.wgpu_device().as_hal::<Metal>() }) else {
            error!("MetalFX needs the Metal backend.");
            *failed = true;
            return;
        };
        let create = if temporal { new_temporal_scaler } else { new_scaler };
        if !temporal {
            info!("MetalFX: a spatial scaler, {} to {}.", sizes.0, sizes.1);
        }
        match create(object(&**hal_device.raw_device()), sizes.0, sizes.1) {
            Ok(created) => *scaler = Some(Scaler { scaler: created, sizes, temporal, eye: None }),
            Err(why) => {
                error!("MetalFX: {why}.");
                *failed = true;
                return;
            }
        }
    }
    let state = scaler.as_mut().unwrap();
    // A jump of the camera (a chapter's start) leaves nothing to build on
    // (the origin moving is not one: every frame's coordinates are its own, and the motion
    // vectors take it into account)
    let reset = camera.is_some_and(|(_, _, _, view)| {
        let eye = view.world_from_view.translation();
        let before = state.eye.replace(eye);
        before.is_none_or(|b| {
            let d = eye - b;
            let steps = (d / crate::origin::STEP).round() * crate::origin::STEP;
            (d - steps.with_y(0.0)).length() > 150.0
        })
    });
    let scaler = &state.scaler;
    // (the scaler wants the way back to the unjittered picture: the other pair smears. Found by
    // likeness to the same still rendered at the output's resolution. `FX_JITTER=x,y`: the signs)
    let (jx, jy) = jitter_signs();
    // SAFETY: both textures are alive for the frame; Metal tracks the hazards between this
    // command buffer and wgpu's, which are committed to the same queue in order
    let (Some(hal_input), Some(hal_output)) =
        (unsafe { input.texture.as_hal::<Metal>() }, unsafe { output.texture.as_hal::<Metal>() })
    else {
        return;
    };
    let mut encoder = device.wgpu_device().create_command_encoder(&Default::default());
    let encoded = unsafe {
        encoder.as_hal_mut::<Metal, _, _>(|hal_encoder| {
            let Some(command_buffer) = hal_encoder.and_then(|e| e.raw_command_buffer()) else {
                return false;
            };
            let _: () = msg_send![&**scaler, setColorTexture: object(hal_input.raw_handle())];
            let _: () = msg_send![&**scaler, setOutputTexture: object(hal_output.raw_handle())];
            let _: () = msg_send![&**scaler, setInputContentWidth: sizes.0.x as usize];
            let _: () = msg_send![&**scaler, setInputContentHeight: sizes.0.y as usize];
            if let Some((motion, depth, jitter, _)) = camera {
                let (Some(motion), Some(depth)) =
                    (motion.0.texture.as_hal::<Metal>(), depth.attachment.texture.texture.as_hal::<Metal>())
                else {
                    return false;
                };
                let _: () = msg_send![&**scaler, setMotionTexture: object(motion.raw_handle())];
                let _: () = msg_send![&**scaler, setDepthTexture: object(depth.raw_handle())];
                let _: () = msg_send![&**scaler, setJitterOffsetX: jitter.offset.x * jx];
                let _: () = msg_send![&**scaler, setJitterOffsetY: jitter.offset.y * jy];
                let _: () = msg_send![&**scaler, setReset: Bool::new(reset)];
            }
            let _: () = msg_send![&**scaler, encodeToCommandBuffer: object(command_buffer)];
            true
        })
    };
    if !encoded {
        error!("MetalFX: no Metal command buffer to encode into.");
        *failed = true;
    }
    ctx.add_command_buffer(encoder.finish());
}

fn jitter_signs() -> (f32, f32) {
    static SIGNS: std::sync::OnceLock<(f32, f32)> = std::sync::OnceLock::new();
    *SIGNS.get_or_init(|| {
        let text = std::env::var("FX_JITTER").unwrap_or_default();
        let mut parts = text.split(',').filter_map(|v| v.trim().parse().ok());
        (parts.next().unwrap_or(-1.0), parts.next().unwrap_or(-1.0))
    })
}
