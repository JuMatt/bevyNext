//! Virtual shadow maps: the passes. What they are and what can be set: [`VirtualShadowMaps`].
//!
//! Each frame, once the picture's depth is known and before anything is shaded:
//!
//! 1. every other pixel says which page of which level its shade will be read from (`mark`);
//! 2. pages no longer needed let go of their place in the pool, new ones are given one; what is new and
//!    what has come of age is to be drawn (`release`, `place_pages`, `clear_pages`);
//! 3. everything that casts shade is culled against those pages, for all levels at once, down to single
//!    clusters (`virtual_shadow_cull.wesl`);
//! 4. and those are drawn, each texel into the page it falls in (`virtual_shadow_raster.wesl`).
//!
//! The materials look a page up in the table and read it (`fetch_virtual_shadow` in `shadows.wesl`). Pages
//! are numbered from a point fixed to the map ([`WorldOrigin`]), so they hold while the camera moves and
//! while the world's origin follows it.

use super::{
    instance_manager::InstanceManager, meshlet_mesh_manager::MeshletMeshManager,
    resource_manager::MeshletViewResources, visibility_buffer_raster_node::open_pass,
};
use crate::{
    ExtractedDirectionalLight, VirtualShadowBuffers, VirtualShadowMaps, VirtualShadowParams,
    VIRTUAL_SHADOW_FINEST, VIRTUAL_SHADOW_LEVELS, VIRTUAL_SHADOW_PAGE, VIRTUAL_SHADOW_PAGES,
};
use bevy_asset::{load_embedded_asset, AssetServer};
use bevy_camera::{visibility::RenderLayers, Camera3d};
use bevy_color::LinearRgba;
use bevy_core_pipeline::prepass::ViewPrepassTextures;
use bevy_ecs::prelude::*;
use bevy_image::ToExtents;
use bevy_log::info;
use bevy_math::{DMat3, DVec3, IVec4, Mat3, Mat4, UVec2, UVec4, Vec4};
use bevy_render::{
    diagnostic::RecordDiagnostics,
    globals::{GlobalsBuffer, WorldOrigin},
    render_resource::{binding_types::*, *},
    renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
    view::{ExtractedView, ViewUniform, ViewUniformOffset, ViewUniforms},
};
use bevy_shader::ShaderDefVal;
use bevy_time::Time;
use bevy_utils::default;
use core::sync::atomic::{AtomicBool, Ordering};

const ROWS: u32 = VIRTUAL_SHADOW_LEVELS as u32 * VIRTUAL_SHADOW_PAGES;
const PAGE_TEXELS: u64 = (VIRTUAL_SHADOW_PAGE * VIRTUAL_SHADOW_PAGE) as u64;
/// Texels along a level's side.
const SIDE: u32 = VIRTUAL_SHADOW_PAGES * VIRTUAL_SHADOW_PAGE;

/// Room in the queues: chunks of instances, nodes (twice), clusters, clusters to be rasterized.
const CHUNK_SLOTS: u32 = 1 << 15;
const NODE_SLOTS: u32 = 1 << 19;
const CLUSTER_SLOTS: u32 = 1 << 20;
const RASTER_SLOTS: u32 = 1 << 19;

/// How far the light's space reaches towards it and away from it, in metres: depths are kept as floats,
/// four millimetres apart at worst.
const DEPTH_RANGE: f64 = 65_536.0;
/// The middle of that range moves with the camera by steps of this: everything is then drawn anew.
const DEPTH_STEP: f64 = 16_384.0;

/// How far the sun may turn before the maps follow, as a cosine (a thirtieth of a degree).
const HELD: f32 = 0.999_999_8;

/// Where in the buffer of arguments each stage's are, in bytes (`virtual_shadow_arguments.wesl`).
const CLEAR_ARGUMENTS: u64 = 0;
const CHUNK_ARGUMENTS: u64 = 16;
const NODE_ARGUMENTS: u64 = 32;
const CLUSTER_ARGUMENTS: u64 = 48;
const SOFTWARE_ARGUMENTS: u64 = 64;
const HARDWARE_ARGUMENTS: u64 = 80;
const SUM_ARGUMENTS: u64 = 96;
/// Numbers a page in the summary of what hides what (`HIDDEN` in `virtual_shadow_types.wesl`).
const HIDDEN: u64 = 344;

#[derive(Resource)]
pub struct VirtualShadowPipelines {
    pages_layout: BindGroupLayoutDescriptor,
    arguments_layout: BindGroupLayoutDescriptor,
    cull_layout: BindGroupLayoutDescriptor,
    mesh_layout: BindGroupLayoutDescriptor,
    raster_layout: BindGroupLayoutDescriptor,
    begin: CachedComputePipelineId,
    mark: CachedComputePipelineId,
    release: CachedComputePipelineId,
    place: CachedComputePipelineId,
    clear: CachedComputePipelineId,
    sum: CachedComputePipelineId,
    arguments: CachedComputePipelineId,
    cells: CachedComputePipelineId,
    instances: CachedComputePipelineId,
    nodes: CachedComputePipelineId,
    clusters: CachedComputePipelineId,
    software: CachedComputePipelineId,
    hardware: CachedRenderPipelineId,
}

impl VirtualShadowPipelines {
    fn ready(&self, cache: &PipelineCache) -> bool {
        [
            self.begin, self.mark, self.release, self.place, self.clear, self.sum, self.arguments, self.cells, self.instances,
            self.nodes, self.clusters, self.software,
        ]
        .iter()
        .all(|&id| cache.get_compute_pipeline(id).is_some())
            && cache.get_render_pipeline(self.hardware).is_some()
    }
}

pub fn init_virtual_shadow_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    asset_server: Res<AssetServer>,
) {
    let write = || storage_buffer_sized(false, None);
    let read = || storage_buffer_read_only_sized(false, None);
    let pages_layout = BindGroupLayoutDescriptor::new(
        "virtual_shadow_pages_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                write(),
                write(),
                write(),
                write(),
                write(),
                write(),
                texture_depth_2d(),
                uniform_buffer::<ViewUniform>(true),
                write(),
            ),
        ),
    );
    let arguments_layout = BindGroupLayoutDescriptor::new(
        "virtual_shadow_arguments_layout",
        &BindGroupLayoutEntries::sequential(ShaderStages::COMPUTE, (write(), write())),
    );
    let cull_layout = BindGroupLayoutDescriptor::new(
        "virtual_shadow_cull_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                read(),
                read(),
                write(),
                read(),
                read(),
                read(),
                read(),
                read(),
                write(),
                read(),
                write(),
                read(),
                write(),
                write(),
                read(),
            ),
        ),
    );
    let stages = ShaderStages::COMPUTE | ShaderStages::VERTEX_FRAGMENT;
    // (the numbers `bindings.wesl` gives them for a raster pass)
    let mesh_layout = BindGroupLayoutDescriptor::new(
        "virtual_shadow_mesh_layout",
        &BindGroupLayoutEntries::with_indices(
            stages,
            ((1, read()), (2, read()), (3, read()), (4, read())),
        ),
    );
    let raster_layout = BindGroupLayoutDescriptor::new(
        "virtual_shadow_raster_layout",
        &BindGroupLayoutEntries::sequential(stages, (read(), read(), read(), read(), write())),
    );

    let pages = load_embedded_asset!(asset_server.as_ref(), "virtual_shadow_pages.wesl");
    let arguments = load_embedded_asset!(asset_server.as_ref(), "virtual_shadow_arguments.wesl");
    let cull = load_embedded_asset!(asset_server.as_ref(), "virtual_shadow_cull.wesl");
    let raster = load_embedded_asset!(asset_server.as_ref(), "virtual_shadow_raster.wesl");

    let page_pipeline = |entry: &'static str| {
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(format!("virtual_shadow_{entry}_pipeline").into()),
            layout: vec![pages_layout.clone()],
            shader: pages.clone(),
            entry_point: Some(entry.into()),
            ..default()
        })
    };
    // (the queues' sizes, which the shaders check every write against)
    let slots = || -> Vec<ShaderDefVal> {
        vec![
            ShaderDefVal::UInt("CHUNK_SLOTS".into(), CHUNK_SLOTS),
            ShaderDefVal::UInt("NODE_SLOTS".into(), NODE_SLOTS),
            ShaderDefVal::UInt("CLUSTER_SLOTS".into(), CLUSTER_SLOTS),
            ShaderDefVal::UInt("RASTER_SLOTS".into(), RASTER_SLOTS),
        ]
    };
    let cull_pipeline = |entry: &'static str| {
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(format!("virtual_shadow_{entry}_pipeline").into()),
            layout: vec![cull_layout.clone()],
            immediate_size: 8,
            shader: cull.clone(),
            shader_defs: slots(),
            entry_point: Some(entry.into()),
            ..default()
        })
    };
    let raster_defs = |software: bool| -> Vec<ShaderDefVal> {
        let mut defs = vec!["MESHLET_VISIBILITY_BUFFER_RASTER_PASS".into()];
        if software {
            defs.push("SHADOW_SOFTWARE".into());
        }
        defs
    };

    commands.insert_resource(VirtualShadowPipelines {
        begin: page_pipeline("begin"),
        mark: page_pipeline("mark"),
        release: page_pipeline("release"),
        place: page_pipeline("place_pages"),
        clear: page_pipeline("clear_pages"),
        sum: page_pipeline("sum_up"),
        arguments: pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("virtual_shadow_arguments_pipeline".into()),
            layout: vec![arguments_layout.clone()],
            immediate_size: 8,
            shader: arguments,
            shader_defs: slots(),
            entry_point: Some("fill_arguments".into()),
            ..default()
        }),
        cells: cull_pipeline("cull_cells"),
        instances: cull_pipeline("cull_instances"),
        nodes: cull_pipeline("cull_nodes"),
        clusters: cull_pipeline("cull_clusters"),
        software: pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("virtual_shadow_software_pipeline".into()),
            layout: vec![mesh_layout.clone(), raster_layout.clone()],
            immediate_size: 8,
            shader: raster.clone(),
            shader_defs: raster_defs(true),
            entry_point: Some("rasterize".into()),
            ..default()
        }),
        hardware: pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("virtual_shadow_hardware_pipeline".into()),
            layout: vec![mesh_layout.clone(), raster_layout.clone()],
            immediate_size: 8,
            vertex: VertexState {
                shader: raster.clone(),
                shader_defs: raster_defs(false),
                ..default()
            },
            fragment: Some(FragmentState {
                shader: raster,
                shader_defs: raster_defs(false),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::R8Uint,
                    blend: None,
                    write_mask: ColorWrites::empty(),
                })],
                ..default()
            }),
            ..default()
        }),
        pages_layout,
        arguments_layout,
        cull_layout,
        mesh_layout,
        raster_layout,
    });
}

/// What the passes keep from frame to frame, made when they are first used.
struct Kept {
    pool_pages: u32,
    masks: Buffer,
    places: Buffer,
    lists: Buffer,
    counts: Buffer,
    arguments: Buffer,
    chunks: Buffer,
    nodes: Buffer,
    clusters: Buffer,
    raster: Buffer,
    hidden: Buffer,
    /// A target for the hardware's rasterizer, which writes into the pool and not to it.
    target: TextureView,
}

impl Kept {
    fn new(device: &RenderDevice, pool_pages: u32) -> Self {
        let buffer = |label, size: u64, more: BufferUsages| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage: BufferUsages::STORAGE | more,
                mapped_at_creation: false,
            })
        };
        let none = BufferUsages::empty();
        let target = device.create_texture(&TextureDescriptor {
            label: Some("virtual_shadow_target"),
            size: UVec2::splat(SIDE).to_extents(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::R8Uint,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Self {
            pool_pages,
            masks: buffer("virtual_shadow_masks", 2 * 4 * ROWS as u64, none),
            places: buffer("virtual_shadow_places", 16 * pool_pages as u64, none),
            lists: buffer("virtual_shadow_lists", 3 * 4 * pool_pages as u64, none),
            counts: buffer("virtual_shadow_counts", 4 * 16, BufferUsages::COPY_SRC),
            arguments: buffer("virtual_shadow_arguments", 112, BufferUsages::INDIRECT),
            chunks: buffer("virtual_shadow_chunks", 8 * CHUNK_SLOTS as u64, none),
            nodes: buffer("virtual_shadow_nodes", 2 * 8 * NODE_SLOTS as u64, none),
            clusters: buffer("virtual_shadow_clusters", 8 * CLUSTER_SLOTS as u64, none),
            raster: buffer("virtual_shadow_raster", 12 * RASTER_SLOTS as u64, none),
            hidden: buffer("virtual_shadow_hidden", 4 * HIDDEN * pool_pages as u64, none),
            target: target.create_view(&default()),
        }
    }
}

/// Virtual shadow maps as they stand.
#[derive(Resource, Default)]
pub struct VirtualShadows {
    kept: Option<Kept>,
    /// A bit a cell of instances, set where it casts no shade.
    hidden: StorageBuffer<Vec<u32>>,
    frame: u32,
    /// Which light the pages of each level were drawn for.
    lights: [Option<Held>; VIRTUAL_SHADOW_LEVELS],
    /// Levels whose pages are to be let go, until a frame was drawn that did so: one that is not drawn (the
    /// window is hidden) does not.
    owed: [bool; VIRTUAL_SHADOW_LEVELS],
    done: AtomicBool,
    /// Where the camera was, on the map, and how fast it goes, in metres a second.
    eye: DVec3,
    speed: DVec3,
    settings: VirtualShadowMaps,
    cell_count: u32,
    depth: u32,
    /// Whether the passes run in this frame, and for which view.
    view: Option<Entity>,
    bind_groups: Option<BindGroups>,
}

impl VirtualShadows {
    /// Whether they stand in for the cascades in this frame.
    pub fn in_use(&self) -> bool {
        self.view.is_some()
    }
}

/// The light a level is drawn for.
#[derive(Clone, Copy)]
struct Held {
    world_from_light: Mat3,
    /// The middle of its depths.
    middle: f64,
    /// The frame it was taken in.
    since: u32,
}

struct BindGroups {
    pages: BindGroup,
    arguments: BindGroup,
    cull: BindGroup,
    mesh: BindGroup,
    raster: BindGroup,
}

/// Where the window of each level stands in this frame, for which light.
pub fn prepare_virtual_shadows(
    settings: Res<VirtualShadowMaps>,
    mut shadows: ResMut<VirtualShadows>,
    mut buffers: ResMut<VirtualShadowBuffers>,
    instance_manager: Res<InstanceManager>,
    views: Query<(Entity, &ExtractedView, Option<&RenderLayers>), With<Camera3d>>,
    lights: Query<&ExtractedDirectionalLight>,
    origin: Option<Res<WorldOrigin>>,
    time: Option<Res<Time>>,
    pipelines: Option<Res<VirtualShadowPipelines>>,
    cache: Res<PipelineCache>,
    (device, queue): (Res<RenderDevice>, Res<RenderQueue>),
) {
    let shadows = &mut *shadows;
    let was_on = shadows.view.is_some();
    shadows.view = None;
    let light = lights.iter().find(|light| light.shadow_maps_enabled);
    let view = views.iter().next();
    // (until the shaders are there the cascades go on)
    let ready = settings.enabled && pipelines.is_some_and(|pipelines| pipelines.ready(&cache));
    let (true, Some(light), Some((entity, view, layers))) = (ready && instance_manager.scene_cell_count > 0, light, view) else {
        if was_on {
            // (the materials go back to the cascades)
            queue.write_buffer(&buffers.state, 0, &VirtualShadowParams::default().bytes());
        }
        return;
    };

    // The memory, the first time
    let pool_pages = settings.pool_pages.clamp(64, 8192);
    let fresh = shadows.kept.as_ref().is_none_or(|kept| kept.pool_pages != pool_pages);
    let params_size = VirtualShadowParams::min_size().get();
    if fresh {
        let usage = BufferUsages::STORAGE | BufferUsages::COPY_DST;
        shadows.kept = Some(Kept::new(&device, pool_pages));
        *buffers = VirtualShadowBuffers {
            state: device.create_buffer(&BufferDescriptor {
                label: Some("virtual_shadows"),
                size: params_size + 8 * (ROWS * VIRTUAL_SHADOW_PAGES) as u64,
                usage,
                mapped_at_creation: false,
            }),
            pool: device.create_buffer(&BufferDescriptor {
                label: Some("virtual_shadow_pool"),
                size: 4 * PAGE_TEXELS * pool_pages as u64,
                usage,
                mapped_at_creation: false,
            }),
            real: true,
        };
        info!("Virtual shadow maps: {pool_pages} pages, {} MB.", (4 * PAGE_TEXELS * pool_pages as u64) >> 20);
    }

    if fresh || !was_on || shadows.settings != *settings {
        shadows.lights = [None; VIRTUAL_SHADOW_LEVELS];
    }
    shadows.settings = *settings;
    if shadows.done.swap(false, Ordering::Relaxed) {
        shadows.owed = [false; VIRTUAL_SHADOW_LEVELS];
    }
    shadows.frame = shadows.frame.wrapping_add(1);
    let frame = shadows.frame;

    // How fast the camera goes: evened out over some frames, nothing while the clock stands still
    let origin = origin.map_or(DVec3::ZERO, |origin| DVec3::new(origin.0.x as f64, 0.0, origin.0.y as f64));
    let eye = view.world_from_view.translation().as_dvec3();
    let dt = time.map_or(0.0, |time| time.delta_secs_f64());
    let gone = eye + origin - shadows.eye;
    shadows.eye = eye + origin;
    if dt < 1e-4 || gone.length() > 400.0 * dt {
        shadows.speed *= 0.8;
    } else {
        shadows.speed = shadows.speed.lerp(gone / dt, 1.0 - (-dt / 0.15).exp());
    }

    let mut params = VirtualShadowParams {
        depth: Vec4::new((1.0 / DEPTH_RANGE) as f32, 0.0, settings.softest, settings.behind),
        eye: view.world_from_view.translation().extend(1.0),
        detail: Vec4::new(
            settings.pixels_per_texel * 2.0 / (view.clip_from_view.y_axis.y * view.viewport.w as f32),
            settings.error_texels,
            settings.sun_radius,
            1.0,
        ),
        moving: (shadows.speed.as_vec3() * (settings.smear / 30.0)).extend(0.0),
        frame,
        air: light.volumetric as u32,
        pool_pages,
        budget: settings.budget,
        ..default()
    };
    let turn = Mat3::from(light.transform.affine().matrix3);
    let mut far_one_turned = false;
    for level in 0..VIRTUAL_SHADOW_LEVELS {
        let refresh = settings.refresh[level].max(1);
        // The light's space: the map turned towards the sun, about a point fixed to it. As the sun moves a
        // near level follows it whenever it is drawn again; the far ones one after the other, a second and a
        // half apart
        let there = |world_from_light: &Mat3| {
            let light_from_world = DMat3::from_cols_array(&world_from_light.transpose().to_cols_array().map(f64::from));
            let moved = light_from_world * origin;
            (moved, light_from_world * eye + moved)
        };
        let held = shadows.lights[level].filter(|held: &Held| {
            let turned = held.world_from_light.z_axis.dot(turn.z_axis) < HELD;
            let follows = turned
                && if refresh <= 16 {
                    (frame + level as u32).is_multiple_of(refresh)
                } else {
                    !far_one_turned && frame.wrapping_sub(held.since) > 45
                };
            far_one_turned |= follows && refresh > 16;
            !follows && (there(&held.world_from_light).1.z - held.middle).abs() < DEPTH_STEP
        });
        shadows.owed[level] |= held.is_none();
        let held = held.unwrap_or_else(|| Held {
            world_from_light: turn,
            middle: (there(&turn).1.z / DEPTH_STEP).round() * DEPTH_STEP,
            since: frame,
        });
        shadows.lights[level] = Some(held);

        let (moved, eye_there) = there(&held.world_from_light);
        let page = VIRTUAL_SHADOW_FINEST as f64 * (1u64 << level) as f64 * VIRTUAL_SHADOW_PAGE as f64;
        let half = VIRTUAL_SHADOW_PAGES as f64 / 2.0;
        let corner = [eye_there.x, eye_there.y].map(|at| (at / page).round() - half);
        params.light_from_world[level] = Mat4::from_mat3(held.world_from_light.transpose());
        // (from the world's origin, where the GPU counts from, not the map's)
        params.windows[level] = Vec4::new(
            (corner[0] * page - moved.x) as f32,
            (corner[1] * page - moved.y) as f32,
            ((moved.z - held.middle) / DEPTH_RANGE + 0.5) as f32,
            shadows.owed[level] as u32 as f32,
        );
        params.corners[level] = IVec4::new(corner[0] as i32, corner[1] as i32, 0, 0);
        params.refresh[level] = UVec4::splat(refresh);
    }
    queue.write_buffer(&buffers.state, 0, &params.bytes());

    // Which cells cast shade
    let layers = layers.cloned().unwrap_or_default();
    let bits = shadows.hidden.get_mut();
    bits.clear();
    bits.resize(instance_manager.scene_cell_count.div_ceil(32) as usize, 0);
    for (index, (_, cell_layers, not_shadow_caster)) in instance_manager.cell_entities.iter().enumerate() {
        if *not_shadow_caster || !layers.intersects(cell_layers) {
            bits[index / 32] |= 1 << (index % 32);
        }
    }
    shadows.hidden.write_buffer(&device, &queue);
    shadows.cell_count = instance_manager.scene_cell_count;
    shadows.depth = instance_manager.max_bvh_depth;
    shadows.view = Some(entity);
}

pub fn prepare_virtual_shadow_bind_groups(
    mut shadows: ResMut<VirtualShadows>,
    buffers: Res<VirtualShadowBuffers>,
    pipelines: Option<Res<VirtualShadowPipelines>>,
    meshes: Res<MeshletMeshManager>,
    instances: Res<InstanceManager>,
    views: Query<&ViewPrepassTextures>,
    view_uniforms: Res<ViewUniforms>,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
) {
    shadows.bind_groups = None;
    let (Some(view), Some(pipelines), Some(view_uniforms)) = (shadows.view, pipelines, view_uniforms.uniforms.binding()) else {
        return;
    };
    let (Some(kept), Some(hidden)) = (&shadows.kept, shadows.hidden.binding()) else {
        return;
    };
    let Some(depth) = views.get(view).ok().and_then(ViewPrepassTextures::depth_only_view) else {
        return;
    };
    let (Some(instance_uniforms), Some(cells), Some(aabbs), Some(roots)) = (
        instances.instance_uniforms.binding(),
        instances.cells.binding(),
        instances.instance_aabbs.binding(),
        instances.instance_bvh_root_nodes.binding(),
    ) else {
        return;
    };
    let group = |label, layout: &BindGroupLayoutDescriptor, entries: &[BindGroupEntry]| {
        device.create_bind_group(label, &cache.get_bind_group_layout(layout), entries)
    };
    let bind_groups = BindGroups {
        pages: group(
            "virtual_shadow_pages",
            &pipelines.pages_layout,
            &BindGroupEntries::sequential((
                buffers.state.as_entire_binding(),
                kept.masks.as_entire_binding(),
                kept.places.as_entire_binding(),
                kept.lists.as_entire_binding(),
                kept.counts.as_entire_binding(),
                buffers.pool.as_entire_binding(),
                depth,
                view_uniforms,
                kept.hidden.as_entire_binding(),
            )),
        ),
        arguments: group(
            "virtual_shadow_arguments",
            &pipelines.arguments_layout,
            &BindGroupEntries::sequential((kept.counts.as_entire_binding(), kept.arguments.as_entire_binding())),
        ),
        cull: group(
            "virtual_shadow_cull",
            &pipelines.cull_layout,
            &BindGroupEntries::sequential((
                buffers.state.as_entire_binding(),
                kept.masks.as_entire_binding(),
                kept.counts.as_entire_binding(),
                instance_uniforms.clone(),
                cells,
                aabbs,
                roots,
                hidden,
                kept.chunks.as_entire_binding(),
                meshes.bvh_nodes.binding(),
                kept.nodes.as_entire_binding(),
                meshes.meshlet_cull_data.binding(),
                kept.clusters.as_entire_binding(),
                kept.raster.as_entire_binding(),
                kept.hidden.as_entire_binding(),
            )),
        ),
        mesh: group(
            "virtual_shadow_mesh",
            &pipelines.mesh_layout,
            &BindGroupEntries::with_indices((
                (1, meshes.meshlets.binding()),
                (2, meshes.indices.binding()),
                (3, meshes.vertex_positions.binding()),
                (4, instance_uniforms),
            )),
        ),
        raster: group(
            "virtual_shadow_raster",
            &pipelines.raster_layout,
            &BindGroupEntries::sequential((
                buffers.state.as_entire_binding(),
                kept.masks.as_entire_binding(),
                kept.raster.as_entire_binding(),
                kept.counts.as_entire_binding(),
                buffers.pool.as_entire_binding(),
            )),
        ),
    };
    shadows.bind_groups = Some(bind_groups);
}

/// `VIRTUAL_SHADOW_COUNTS=n`: logs every n frames how many pages and clusters there are (every 47 if n is 1).
#[derive(Default)]
pub struct Counted {
    frame: u32,
    copied: Option<(u32, Buffer)>,
}

pub fn virtual_shadow_passes(
    world: &World,
    view: ViewQuery<(Entity, &ViewUniformOffset, &MeshletViewResources)>,
    shadows: Res<VirtualShadows>,
    pipelines: Option<Res<VirtualShadowPipelines>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    mut counted: Local<Counted>,
    mut ctx: RenderContext,
) {
    let (entity, view_offset, resources) = view.into_inner();
    let (Some(kept), Some(groups), Some(pipelines), true) =
        (&shadows.kept, &shadows.bind_groups, pipelines, shadows.view == Some(entity))
    else {
        return;
    };
    let compute = |id| cache.get_compute_pipeline(id);
    let (
        Some(begin),
        Some(mark),
        Some(release),
        Some(place),
        Some(clear),
        Some(sum),
        Some(arguments),
        Some(cells),
        Some(instances),
        Some(nodes),
        Some(clusters),
        Some(software),
        Some(hardware),
    ) = (
        compute(pipelines.begin),
        compute(pipelines.mark),
        compute(pipelines.release),
        compute(pipelines.place),
        compute(pipelines.clear),
        compute(pipelines.sum),
        compute(pipelines.arguments),
        compute(pipelines.cells),
        compute(pipelines.instances),
        compute(pipelines.nodes),
        compute(pipelines.clusters),
        compute(pipelines.software),
        cache.get_render_pipeline(pipelines.hardware),
    )
    else {
        return;
    };
    let wind_time = world
        .get_resource::<GlobalsBuffer>()
        .map_or(0.0, |globals| globals.buffer.get().time());
    let raster_constants = [RASTER_SLOTS, wind_time.to_bits()];

    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.time_span(ctx.command_encoder(), "virtual_shadows");

    // (`MESHLET_SPLIT=1`: each stage a pass of its own, with its name, for a GPU trace to tell apart)
    static SPLIT: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var_os("MESHLET_SPLIT").is_some());
    let mut pass = open_pass(&mut ctx, if *SPLIT { "vsm_mark" } else { "virtual_shadows" });
    macro_rules! stage {
        ($name:literal) => {
            if *SPLIT {
                drop(pass);
                pass = open_pass(&mut ctx, $name);
            }
        };
    }
    shadows.done.store(true, Ordering::Relaxed);
    let size = resources.view_size;
    pass.set_bind_group(0, &groups.pages, &[view_offset.offset]);
    pass.set_pipeline(begin);
    pass.dispatch_workgroups((2 * ROWS).div_ceil(64), 1, 1);
    pass.set_pipeline(mark);
    pass.dispatch_workgroups(size.x.div_ceil(2).div_ceil(8), size.y.div_ceil(8), 1);
    stage!("vsm_pages");
    pass.set_bind_group(0, &groups.pages, &[view_offset.offset]);
    pass.set_pipeline(release);
    pass.dispatch_workgroups(kept.pool_pages.div_ceil(64), 1, 1);
    pass.set_pipeline(place);
    pass.dispatch_workgroups(ROWS.div_ceil(32), 1, 1);

    let fill = |pass: &mut ComputePass, stage: u32, half: u32| {
        pass.set_pipeline(arguments);
        pass.set_bind_group(0, &groups.arguments, &[]);
        pass.set_immediates(0, bytemuck::cast_slice(&[stage, half]));
        pass.dispatch_workgroups(1, 1, 1);
    };
    fill(&mut pass, 0, 0);
    pass.set_pipeline(clear);
    pass.set_bind_group(0, &groups.pages, &[view_offset.offset]);
    pass.dispatch_workgroups_indirect(&kept.arguments, CLEAR_ARGUMENTS);

    stage!("vsm_cull_instances");
    let cull = |pass: &mut ComputePass, pipeline: &ComputePipeline, half: u32| {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &groups.cull, &[]);
        pass.set_immediates(0, bytemuck::cast_slice(&[shadows.cell_count, half]));
    };
    cull(&mut pass, cells, 0);
    pass.dispatch_workgroups((shadows.cell_count * VIRTUAL_SHADOW_LEVELS as u32).div_ceil(128), 1, 1);
    fill(&mut pass, 1, 0);
    cull(&mut pass, instances, 0);
    pass.dispatch_workgroups_indirect(&kept.arguments, CHUNK_ARGUMENTS);
    stage!("vsm_cull_nodes");
    for step in 0..shadows.depth {
        let half = step & 1;
        fill(&mut pass, 2, half);
        cull(&mut pass, nodes, half);
        pass.dispatch_workgroups_indirect(&kept.arguments, NODE_ARGUMENTS);
    }
    stage!("vsm_cull_clusters");
    fill(&mut pass, 3, 0);
    cull(&mut pass, clusters, 0);
    pass.dispatch_workgroups_indirect(&kept.arguments, CLUSTER_ARGUMENTS);
    fill(&mut pass, 4, 0);

    stage!("vsm_software");
    pass.set_pipeline(software);
    pass.set_bind_group(0, &groups.mesh, &[]);
    pass.set_bind_group(1, &groups.raster, &[]);
    pass.set_immediates(0, bytemuck::cast_slice(&raster_constants));
    pass.dispatch_workgroups_indirect(&kept.arguments, SOFTWARE_ARGUMENTS);
    drop(pass);

    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("virtual_shadows_hardware"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &kept.target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(LinearRgba::BLACK.into()),
                store: StoreOp::Discard,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(hardware);
    pass.set_immediates(0, bytemuck::cast_slice(&raster_constants));
    pass.set_bind_group(0, &groups.mesh, &[]);
    pass.set_bind_group(1, &groups.raster, &[]);
    pass.draw_indirect(&kept.arguments, HARDWARE_ARGUMENTS);
    drop(pass);

    let mut pass = open_pass(&mut ctx, "vsm_sum_up");
    pass.set_pipeline(sum);
    pass.set_bind_group(0, &groups.pages, &[view_offset.offset]);
    pass.dispatch_workgroups_indirect(&kept.arguments, SUM_ARGUMENTS);
    drop(pass);

    count(&mut counted, &device, &mut ctx, kept);
    span.end(ctx.command_encoder());
}

fn count(counted: &mut Counted, device: &RenderDevice, ctx: &mut RenderContext, kept: &Kept) {
    static EVERY: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| {
        let asked = std::env::var("VIRTUAL_SHADOW_COUNTS").unwrap_or_default();
        match asked.trim().parse() {
            Ok(1) => 47,
            Ok(n) => n,
            Err(_) => 0,
        }
    });
    if *EVERY == 0 {
        return;
    }
    counted.frame += 1;
    if let Some((frame, buffer)) = counted.copied.take() {
        if counted.frame < frame + 4 {
            counted.copied = Some((frame, buffer));
        } else {
            let mapped = buffer.clone();
            device.map_buffer(&buffer.slice(..), MapMode::Read, move |result| {
                if result.is_err() {
                    return;
                }
                if let Ok(data) = mapped.slice(..).get_mapped_range() {
                    let n: &[u32] = bytemuck::cast_slice(&data);
                    info!(
                        "Virtual shadow maps: {} pages needed, {} new, {} without room, {} drawn; {} chunks, {} clusters looked at, {} drawn in software, {} in hardware; covered: {:.0} % of 8 texels, {:.0} % of 32.",
                        n[12], n[2], n[11], n[3], n[4], n[7], n[8], n[9],
                        100.0 * n[13] as f32 / n[15].max(1) as f32,
                        1600.0 * n[14] as f32 / n[15].max(1) as f32
                    );
                }
            });
        }
    }
    if counted.frame % *EVERY == 0 && counted.copied.is_none() {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("virtual_shadow_counts_read"),
            size: 64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        ctx.command_encoder().copy_buffer_to_buffer(&kept.counts, 0, &buffer, 0, 64);
        counted.copied = Some((counted.frame, buffer));
    }
}
