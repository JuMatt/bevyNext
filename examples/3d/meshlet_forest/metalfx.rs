//! MetalFX spatial upscaling for the bench (`UPSCALE=metalfx`).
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
    prelude::*,
    render::{
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{TextureFormat, TextureUsages},
        renderer::{RenderContext, RenderDevice, ViewQuery},
        texture::GpuImage,
        RenderApp,
    },
    core_pipeline::{schedule::Core2d, Core2dSystems},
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
/// `MTLFXSpatialScalerColorProcessingModeLinear`.
const LINEAR: isize = 1;

/// The images the scaler reads and writes, with their sizes.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct MetalFxImages {
    pub input: Handle<Image>,
    pub output: Handle<Image>,
    pub input_size: UVec2,
    pub output_size: UVec2,
}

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
        ))
        .add_systems(Update, fit_window);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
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
    input_size: UVec2,
    output_size: UVec2,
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
    commands.insert_resource(MetalFxImages {
        input: input.clone(),
        output: output.clone(),
        input_size,
        output_size,
    });
    commands.spawn((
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
    commands.spawn(Sprite {
        image: output,
        custom_size: Some(output_size.as_vec2()),
        ..default()
    });
    info!(
        "MetalFX spatial upscaling: {}x{} to {}x{}.",
        input_size.x, input_size.y, output_size.x, output_size.y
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
    mut sprites: Query<&mut Sprite>,
    mut cameras: Query<&mut Projection, With<MetalFxDisplay>>,
) {
    let (Some(mut fx), Ok(window)) = (fx, windows.single()) else {
        return;
    };
    let (w, h) = (window.physical_width(), window.physical_height());
    if w < 16 || h < 16 {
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
    for mut sprite in &mut sprites {
        if sprite.image == fx.output {
            sprite.custom_size = Some(size.as_vec2());
        }
    }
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

/// A spatial scaler for one pair of sizes.
struct Scaler {
    scaler: Retained<AnyObject>,
    sizes: (UVec2, UVec2),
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

fn upscale(
    _view: ViewQuery<&MetalFxDisplay>,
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
    if scaler.as_ref().is_none_or(|s| s.sizes != sizes) {
        // SAFETY: the device is only read to create the scaler
        let Some(hal_device) = (unsafe { device.wgpu_device().as_hal::<Metal>() }) else {
            error!("MetalFX needs the Metal backend.");
            *failed = true;
            return;
        };
        match new_scaler(object(&**hal_device.raw_device()), sizes.0, sizes.1) {
            Ok(created) => *scaler = Some(Scaler { scaler: created, sizes }),
            Err(why) => {
                error!("MetalFX: {why}.");
                *failed = true;
                return;
            }
        }
    }
    let scaler = &scaler.as_ref().unwrap().scaler;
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
