use super::{
    instance_manager::InstanceManager, meshlet_mesh_manager::MeshletMeshManager, MeshletLodSettings,
};
use crate::{LightEntity, ShadowView};
use bevy_camera::{visibility::RenderLayers, Camera3d};
use bevy_core_pipeline::{
    mip_generation::experimental::depth::{self, ViewDepthPyramid},
    prepass::{PreviousViewData, PreviousViewUniforms},
};
use bevy_ecs::{
    component::Component,
    entity::{Entity, EntityHashMap},
    query::AnyOf,
    resource::Resource,
    system::{Commands, Query, Res, ResMut},
};
use bevy_image::ToExtents;
use bevy_math::{UVec2, Vec3, Vec4Swizzles};
use bevy_render::{
    render_resource::*,
    renderer::{RenderDevice, RenderQueue},
    texture::{CachedTexture, TextureCache},
    view::{ExtractedView, ViewUniform, ViewUniforms},
};
use binding_types::*;

/// Manages per-view and per-cluster GPU resources for [`MeshletPlugin`](`super::MeshletPlugin`).
#[derive(Resource)]
pub struct ResourceManager {
    /// Intermediate buffer of cluster IDs for use with rasterizing the visibility buffer
    visibility_buffer_raster_clusters: Buffer,
    /// Intermediate buffer of previous counts of clusters in rasterizer buckets
    pub visibility_buffer_raster_cluster_prev_counts: Buffer,
    /// Intermediate buffer of count of clusters to software rasterize
    software_raster_cluster_count: Buffer,
    /// BVH traversal queues
    bvh_traversal_queues: [Buffer; 2],
    /// Cluster cull candidate queue
    cluster_cull_candidate_queue: Buffer,
    /// Rightmost slot index of [`Self::visibility_buffer_raster_clusters`], [`Self::bvh_traversal_queues`], and [`Self::cluster_cull_candidate_queue`]
    cull_queue_rightmost_slot: u32,

    /// Second pass instance candidates
    second_pass_candidates: Option<Buffer>,
    /// Second pass cell candidates
    second_pass_cell_candidates: Option<Buffer>,
    /// Chunks of instances from cells that passed cell culling
    chunk_queue: Option<Buffer>,
    /// Per-view bit per cell, set when the cell is hidden from the view
    view_cell_visibility: EntityHashMap<StorageBuffer<Vec<u32>>>,
    /// Largest indirect dispatch the GPU takes along one dimension
    max_workgroups_per_dimension: u32,
    /// Stands in for a dispatch buffer that a pass reads as indirect arguments, which it may
    /// not also bind as storage
    dummy_dispatch: Buffer,
    /// Sampler for a depth pyramid
    depth_pyramid_sampler: Sampler,
    /// Dummy texture view for binding depth pyramids with less than the maximum amount of mips
    depth_pyramid_dummy_texture: TextureView,

    /// Two depth pyramids per view, owned here and used in turn: one is written this frame
    /// while the other, last frame's, is read for occlusion culling. They used to come from the
    /// `TextureCache`, which counts a texture as free once its frame is over and could hand
    /// last frame's pyramid to another user (with screen-space ambient occlusion on, trees
    /// were culled against foreign data on about one frame in three).
    depth_pyramids: EntityHashMap<DepthPyramidPair>,
    /// Per-view visibility buffers (64-bit, a shadow view's 32-bit), used when [`Self::visibility_buffer_storage`] is set
    visibility_buffers: EntityHashMap<Buffer>,
    /// Whether non-shadow views keep their 64-bit visibility buffer in a storage buffer written
    /// with 64-bit atomic max, because the GPU lacks [`WgpuFeatures::TEXTURE_INT64_ATOMIC`]
    pub visibility_buffer_storage: bool,

    // Bind group layouts
    pub clear_visibility_buffer_bind_group_layout: BindGroupLayoutDescriptor,
    pub clear_visibility_buffer_shadow_view_bind_group_layout: BindGroupLayoutDescriptor,
    pub first_instance_cull_bind_group_layout: BindGroupLayoutDescriptor,
    pub second_instance_cull_bind_group_layout: BindGroupLayoutDescriptor,
    pub first_bvh_cull_bind_group_layout: BindGroupLayoutDescriptor,
    pub second_bvh_cull_bind_group_layout: BindGroupLayoutDescriptor,
    pub first_meshlet_cull_bind_group_layout: BindGroupLayoutDescriptor,
    pub second_meshlet_cull_bind_group_layout: BindGroupLayoutDescriptor,
    pub visibility_buffer_raster_bind_group_layout: BindGroupLayoutDescriptor,
    pub visibility_buffer_raster_shadow_view_bind_group_layout: BindGroupLayoutDescriptor,
    pub downsample_depth_bind_group_layout: BindGroupLayoutDescriptor,
    pub downsample_depth_shadow_view_bind_group_layout: BindGroupLayoutDescriptor,
    pub resolve_depth_bind_group_layout: BindGroupLayoutDescriptor,
    pub resolve_depth_shadow_view_bind_group_layout: BindGroupLayoutDescriptor,
    pub resolve_material_depth_bind_group_layout: BindGroupLayoutDescriptor,
    pub material_shade_bind_group_layout: BindGroupLayoutDescriptor,
    pub fill_counts_bind_group_layout: BindGroupLayoutDescriptor,
    pub empty_queue_bind_group_layout: BindGroupLayoutDescriptor,
    pub remap_1d_to_2d_dispatch_bind_group_layout: Option<BindGroupLayoutDescriptor>,
}

impl ResourceManager {
    pub fn new(cluster_buffer_slots: u32, render_device: &RenderDevice) -> Self {
        let visibility_buffer_storage = !render_device
            .features()
            .contains(WgpuFeatures::TEXTURE_INT64_ATOMIC);
        // Layout entry for a non-shadow view's 64-bit visibility buffer
        let visibility_buffer_entry =
            |access: StorageTextureAccess| match (visibility_buffer_storage, access) {
                (true, StorageTextureAccess::ReadOnly) => {
                    storage_buffer_read_only_sized(false, None)
                }
                (true, _) => storage_buffer_sized(false, None),
                (false, access) => texture_storage_2d(TextureFormat::R64Uint, access),
            };
        // And for a shadow view's, depth alone, 32 bits: in a buffer too where the other is (texture
        // atomics cost an M2 some ten times as much)
        let shadow_visibility_buffer_entry =
            |access: StorageTextureAccess| match (visibility_buffer_storage, access) {
                (true, StorageTextureAccess::ReadOnly) => {
                    storage_buffer_read_only_sized(false, None)
                }
                (true, _) => storage_buffer_sized(false, None),
                (false, access) => texture_storage_2d(TextureFormat::R32Uint, access),
            };
        let needs_dispatch_remap =
            cluster_buffer_slots > render_device.limits().max_compute_workgroups_per_dimension;
        // The IDs are a (u32, u32) of instance and index.
        let cull_queue_size = 2 * cluster_buffer_slots as u64 * size_of::<u32>() as u64;

        Self {
            visibility_buffer_raster_clusters: render_device.create_buffer(&BufferDescriptor {
                label: Some("meshlet_visibility_buffer_raster_clusters"),
                size: cull_queue_size,
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            visibility_buffer_raster_cluster_prev_counts: render_device.create_buffer(
                &BufferDescriptor {
                    label: Some("meshlet_visibility_buffer_raster_cluster_prev_counts"),
                    size: size_of::<u32>() as u64 * 2,
                    // (`COPY_SRC`: read back by `MESHLET_COUNTS`)
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                },
            ),
            software_raster_cluster_count: render_device.create_buffer(&BufferDescriptor {
                label: Some("meshlet_software_raster_cluster_count"),
                size: size_of::<u32>() as u64,
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            bvh_traversal_queues: [
                render_device.create_buffer(&BufferDescriptor {
                    label: Some("meshlet_bvh_traversal_queue_0"),
                    size: cull_queue_size,
                    usage: BufferUsages::STORAGE,
                    mapped_at_creation: false,
                }),
                render_device.create_buffer(&BufferDescriptor {
                    label: Some("meshlet_bvh_traversal_queue_1"),
                    size: cull_queue_size,
                    usage: BufferUsages::STORAGE,
                    mapped_at_creation: false,
                }),
            ],
            cluster_cull_candidate_queue: render_device.create_buffer(&BufferDescriptor {
                label: Some("meshlet_cluster_cull_candidate_queue"),
                size: cull_queue_size,
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            cull_queue_rightmost_slot: cluster_buffer_slots - 1,

            second_pass_candidates: None,
            second_pass_cell_candidates: None,
            chunk_queue: None,
            view_cell_visibility: EntityHashMap::default(),
            max_workgroups_per_dimension: render_device
                .limits()
                .max_compute_workgroups_per_dimension,
            dummy_dispatch: render_device.create_buffer(&BufferDescriptor {
                label: Some("meshlet_dummy_dispatch"),
                size: 16,
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            depth_pyramid_sampler: render_device.create_sampler(&SamplerDescriptor {
                label: Some("meshlet_depth_pyramid_sampler"),
                ..SamplerDescriptor::default()
            }),
            depth_pyramid_dummy_texture: depth::create_depth_pyramid_dummy_texture(
                render_device,
                "meshlet_depth_pyramid_dummy_texture",
                "meshlet_depth_pyramid_dummy_texture_view",
            ),

            depth_pyramids: EntityHashMap::default(),
            visibility_buffers: EntityHashMap::default(),
            visibility_buffer_storage,

            // TODO: Buffer min sizes
            clear_visibility_buffer_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_clear_visibility_buffer_bind_group_layout",
                &BindGroupLayoutEntries::single(
                    ShaderStages::COMPUTE,
                    visibility_buffer_entry(StorageTextureAccess::WriteOnly),
                ),
            ),
            clear_visibility_buffer_shadow_view_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_clear_visibility_buffer_shadow_view_bind_group_layout",
                &BindGroupLayoutEntries::single(
                    ShaderStages::COMPUTE,
                    shadow_visibility_buffer_entry(StorageTextureAccess::WriteOnly),
                ),
            ),
            first_instance_cull_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_first_instance_culling_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        uniform_buffer::<ViewUniform>(true),
                        uniform_buffer::<PreviousViewData>(true),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                    ),
                ),
            ),
            second_instance_cull_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_second_instance_culling_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        uniform_buffer::<ViewUniform>(true),
                        uniform_buffer::<PreviousViewData>(true),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                    ),
                ),
            ),
            first_bvh_cull_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_first_bvh_culling_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        uniform_buffer::<ViewUniform>(true),
                        uniform_buffer::<PreviousViewData>(true),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                    ),
                ),
            ),
            second_bvh_cull_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_second_bvh_culling_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        uniform_buffer::<ViewUniform>(true),
                        uniform_buffer::<PreviousViewData>(true),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                    ),
                ),
            ),
            first_meshlet_cull_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_first_meshlet_culling_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        uniform_buffer::<ViewUniform>(true),
                        uniform_buffer::<PreviousViewData>(true),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                    ),
                ),
            ),
            second_meshlet_cull_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_second_meshlet_culling_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        uniform_buffer::<ViewUniform>(true),
                        uniform_buffer::<PreviousViewData>(true),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                    ),
                ),
            ),
            downsample_depth_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_downsample_depth_bind_group_layout",
                &BindGroupLayoutEntries::sequential(ShaderStages::COMPUTE, {
                    let write_only_r32float = || {
                        texture_storage_2d(TextureFormat::R32Float, StorageTextureAccess::WriteOnly)
                    };
                    (
                        visibility_buffer_entry(StorageTextureAccess::ReadOnly),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        texture_storage_2d(
                            TextureFormat::R32Float,
                            StorageTextureAccess::ReadWrite,
                        ),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        sampler(SamplerBindingType::NonFiltering),
                    )
                }),
            ),
            downsample_depth_shadow_view_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_downsample_depth_shadow_view_bind_group_layout",
                &BindGroupLayoutEntries::sequential(ShaderStages::COMPUTE, {
                    let write_only_r32float = || {
                        texture_storage_2d(TextureFormat::R32Float, StorageTextureAccess::WriteOnly)
                    };
                    (
                        shadow_visibility_buffer_entry(StorageTextureAccess::ReadOnly),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        texture_storage_2d(
                            TextureFormat::R32Float,
                            StorageTextureAccess::ReadWrite,
                        ),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        write_only_r32float(),
                        sampler(SamplerBindingType::NonFiltering),
                    )
                }),
            ),
            visibility_buffer_raster_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_visibility_buffer_raster_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT | ShaderStages::VERTEX | ShaderStages::COMPUTE,
                    (
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        visibility_buffer_entry(StorageTextureAccess::Atomic),
                        uniform_buffer::<ViewUniform>(true),
                    ),
                ),
            ),
            visibility_buffer_raster_shadow_view_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_visibility_buffer_raster_shadow_view_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT | ShaderStages::VERTEX | ShaderStages::COMPUTE,
                    (
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        shadow_visibility_buffer_entry(StorageTextureAccess::Atomic),
                        uniform_buffer::<ViewUniform>(true),
                    ),
                ),
            ),
            resolve_depth_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_resolve_depth_bind_group_layout",
                &BindGroupLayoutEntries::single(
                    ShaderStages::FRAGMENT,
                    visibility_buffer_entry(StorageTextureAccess::ReadOnly),
                ),
            ),
            resolve_depth_shadow_view_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_resolve_depth_shadow_view_bind_group_layout",
                &BindGroupLayoutEntries::single(
                    ShaderStages::FRAGMENT,
                    shadow_visibility_buffer_entry(StorageTextureAccess::ReadOnly),
                ),
            ),
            resolve_material_depth_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_resolve_material_depth_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        visibility_buffer_entry(StorageTextureAccess::ReadOnly),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                    ),
                ),
            ),
            material_shade_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_mesh_material_shade_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        visibility_buffer_entry(StorageTextureAccess::ReadOnly),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                        storage_buffer_read_only_sized(false, None),
                    ),
                ),
            ),
            empty_queue_bind_group_layout: BindGroupLayoutDescriptor::new(
                "meshlet_empty_queue_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::COMPUTE,
                    (
                        storage_buffer_sized(false, None),
                        storage_buffer_sized(false, None),
                    ),
                ),
            ),
            fill_counts_bind_group_layout: if needs_dispatch_remap {
                BindGroupLayoutDescriptor::new(
                    "meshlet_fill_counts_bind_group_layout",
                    &BindGroupLayoutEntries::sequential(
                        ShaderStages::COMPUTE,
                        (
                            storage_buffer_sized(false, None),
                            storage_buffer_sized(false, None),
                            storage_buffer_sized(false, None),
                            storage_buffer_sized(false, None),
                        ),
                    ),
                )
            } else {
                BindGroupLayoutDescriptor::new(
                    "meshlet_fill_counts_bind_group_layout",
                    &BindGroupLayoutEntries::sequential(
                        ShaderStages::COMPUTE,
                        (
                            storage_buffer_sized(false, None),
                            storage_buffer_sized(false, None),
                            storage_buffer_sized(false, None),
                        ),
                    ),
                )
            },
            remap_1d_to_2d_dispatch_bind_group_layout: needs_dispatch_remap.then(|| {
                BindGroupLayoutDescriptor::new(
                    "meshlet_remap_1d_to_2d_dispatch_bind_group_layout",
                    &BindGroupLayoutEntries::sequential(
                        ShaderStages::COMPUTE,
                        (
                            storage_buffer_sized(false, None),
                            storage_buffer_sized(false, None),
                        ),
                    ),
                )
            }),
        }
    }
}

// ------------ TODO: Everything under here needs to be rewritten and cached ------------

#[derive(Component)]
pub struct MeshletViewResources {
    pub scene_cell_count: u32,
    /// Most instance chunks the instance cull takes per pass.
    pub chunk_capacity: u32,
    pub rightmost_slot: u32,
    pub max_bvh_depth: u32,
    cell_visibility: Buffer,
    chunk_queue: Buffer,
    pub first_chunk_count: Buffer,
    pub first_chunk_dispatch: Buffer,
    pub second_chunk_count: Buffer,
    pub second_chunk_dispatch: Buffer,
    pub second_pass_cell_count: Buffer,
    pub second_pass_cell_dispatch: Buffer,
    second_pass_cell_candidates: Buffer,
    pub dummy_render_target: CachedTexture,
    pub visibility_buffer: MeshletVisibilityBuffer,
    pub second_pass_count: Buffer,
    pub second_pass_dispatch: Buffer,
    pub second_pass_candidates: Buffer,
    pub first_bvh_cull_count_front: Buffer,
    pub first_bvh_cull_dispatch_front: Buffer,
    pub first_bvh_cull_count_back: Buffer,
    pub first_bvh_cull_dispatch_back: Buffer,
    pub first_bvh_cull_queue: Buffer,
    pub second_bvh_cull_count_front: Buffer,
    pub second_bvh_cull_dispatch_front: Buffer,
    pub second_bvh_cull_count_back: Buffer,
    pub second_bvh_cull_dispatch_back: Buffer,
    pub second_bvh_cull_queue: Buffer,
    pub front_meshlet_cull_count: Buffer,
    pub front_meshlet_cull_dispatch: Buffer,
    pub back_meshlet_cull_count: Buffer,
    pub back_meshlet_cull_dispatch: Buffer,
    pub meshlet_cull_queue: Buffer,
    pub visibility_buffer_software_raster_indirect_args: Buffer,
    pub visibility_buffer_hardware_raster_indirect_args: Buffer,
    pub depth_pyramid: ViewDepthPyramid,
    previous_depth_pyramid: TextureView,
    pub material_depth: Option<CachedTexture>,
    pub view_size: UVec2,
    /// Largest simplification error this view may show, in its own pixels.
    pub lod_pixel_error: f32,
    /// Shadow views only: the error, in pixels of the camera the shadow is drawn for, below
    /// which casters are not refined further. Zero when unused.
    pub lod_camera_pixel_error: f32,
    /// [`MeshletLodSettings::open_crowns`], for a camera.
    pub open_crowns: f32,
    not_shadow_view: bool,
}

/// A view's visibility buffer.
///
/// Views on GPUs with [`WgpuFeatures::TEXTURE_INT64_ATOMIC`] use a storage texture. Otherwise they use
/// a storage buffer of `u64`s (shadow views, which keep the depth alone, of `u32`s), row-major and
/// `MeshletViewResources::view_size.x` wide.
pub enum MeshletVisibilityBuffer {
    Texture(CachedTexture),
    Buffer(Buffer),
}

impl MeshletVisibilityBuffer {
    pub fn binding(&self) -> BindingResource<'_> {
        match self {
            Self::Texture(texture) => BindingResource::TextureView(&texture.default_view),
            Self::Buffer(buffer) => buffer.as_entire_binding(),
        }
    }
}

#[derive(Component)]
pub struct MeshletViewBindGroups {
    pub clear_visibility_buffer: BindGroup,
    pub first_instance_cull: BindGroup,
    pub second_instance_cull: BindGroup,
    /// [`Self::first_instance_cull`] without the chunk dispatch the pass reads.
    pub first_instance_chunk_cull: BindGroup,
    /// [`Self::second_instance_cull`] without the chunk dispatch the pass reads.
    pub second_instance_chunk_cull: BindGroup,
    pub first_bvh_cull_ping: BindGroup,
    pub first_bvh_cull_pong: BindGroup,
    pub second_bvh_cull_ping: BindGroup,
    pub second_bvh_cull_pong: BindGroup,
    pub first_meshlet_cull: BindGroup,
    pub second_meshlet_cull: BindGroup,
    pub downsample_depth: BindGroup,
    pub visibility_buffer_raster: BindGroup,
    pub resolve_depth: BindGroup,
    pub resolve_material_depth: Option<BindGroup>,
    pub material_shade: Option<BindGroup>,
    pub remap_1d_to_2d_dispatch: Option<BindGroup>,
    pub fill_counts: BindGroup,
    /// The first pass's two BVH queues, to be emptied (`empty_queue.wesl`).
    pub empty_queue_front: BindGroup,
    pub empty_queue_back: BindGroup,
}

// TODO: Cache things per-view and skip running this system / optimize this system
pub fn prepare_meshlet_per_frame_resources(
    mut resource_manager: ResMut<ResourceManager>,
    mut instance_manager: ResMut<InstanceManager>,
    views: Query<(
        Entity,
        &ExtractedView,
        Option<&RenderLayers>,
        AnyOf<(&Camera3d, &ShadowView)>,
        Option<&LightEntity>,
    )>,
    mut texture_cache: ResMut<TextureCache>,
    render_queue: Res<RenderQueue>,
    render_device: Res<RenderDevice>,
    lod_settings: Res<MeshletLodSettings>,
    mut commands: Commands,
) {
    if instance_manager.scene_cell_count == 0 {
        // Nothing to draw: take last frame's resources off the views, or the passes run again
        // on them. Their counters are zeroed by being made anew each frame, so a second run
        // counts on from the first, and after a few frames the culling shaders write past the
        // end of the candidate lists (a GPU address fault: Metal then drops every command
        // buffer of the process, and the screen goes black)
        for (view_entity, ..) in &views {
            commands
                .entity(view_entity)
                .remove::<(MeshletViewResources, MeshletViewBindGroups)>();
        }
        return;
    }

    let instance_manager = instance_manager.as_mut();
    instance_manager.upload(&render_device, &render_queue);

    fn reuse_or_create(
        slot: &mut Option<Buffer>,
        size: u64,
        label: &'static str,
        render_device: &RenderDevice,
    ) -> Buffer {
        match slot {
            Some(buffer) if buffer.size() >= size => buffer.clone(),
            slot => {
                let buffer = render_device.create_buffer(&BufferDescriptor {
                    label: Some(label),
                    size: size.max(16),
                    usage: BufferUsages::STORAGE,
                    mapped_at_creation: false,
                });
                *slot = Some(buffer.clone());
                buffer
            }
        }
    }

    let second_pass_candidates = reuse_or_create(
        &mut resource_manager.second_pass_candidates,
        4 * instance_manager.instance_capacity as u64,
        "meshlet_second_pass_candidates",
        &render_device,
    );
    let second_pass_cell_candidates = reuse_or_create(
        &mut resource_manager.second_pass_cell_candidates,
        4 * instance_manager.scene_cell_count as u64,
        "meshlet_second_pass_cell_candidates",
        &render_device,
    );
    let chunk_capacity = instance_manager
        .scene_chunk_count
        .min(resource_manager.max_workgroups_per_dimension);
    let chunk_queue = reuse_or_create(
        &mut resource_manager.chunk_queue,
        8 * chunk_capacity as u64,
        "meshlet_chunk_queue",
        &render_device,
    );

    resource_manager
        .depth_pyramids
        .retain(|view_entity, _| views.contains(*view_entity));
    resource_manager
        .view_cell_visibility
        .retain(|view_entity, _| views.contains(*view_entity));

    let caster_height = lod_settings.shadow_caster_height;

    for (view_entity, view, render_layers, (_, shadow_view), light) in &views {
        let not_shadow_view = shadow_view.is_none();

        let cell_visibility = resource_manager
            .view_cell_visibility
            .entry(view_entity)
            .or_insert_with(|| {
                let mut buffer = StorageBuffer::default();
                buffer.set_label(Some("meshlet_view_cell_visibility"));
                buffer
            });
        let bits = cell_visibility.get_mut();
        bits.clear();
        bits.resize(instance_manager.scene_cell_count.div_ceil(32) as usize, 0);
        let view_layers = render_layers.unwrap_or(&RenderLayers::default()).clone();
        // Shadow views leave out cells from which nothing can shade what is in their box
        // (`MeshletLodSettings::shadow_caster_height`): how far towards the light from its near
        // plane's middle, which is where the view stands
        let too_far = (shadow_view.is_some()
            && caster_height > 0.0
            && view.clip_from_view.w_axis.w == 1.0)
            .then(|| {
                let to_light = Vec3::from(view.world_from_view.affine().matrix3.z_axis).normalize();
                (
                    view.world_from_view.translation(),
                    to_light,
                    caster_height / to_light.y.max(0.03),
                )
            });
        let cells = instance_manager.cells.get();
        for (cell_index, (_, layers, not_shadow_caster)) in
            instance_manager.cell_entities.iter().enumerate()
        {
            // If either the layers don't match the view's layers or this is a shadow view
            // and the cell is not a shadow caster, hide the cell for this view
            let mut hidden =
                !view_layers.intersects(layers) || (shadow_view.is_some() && *not_shadow_caster);
            if !hidden && let Some((near, to_light, reach)) = too_far {
                let cell = &cells[cell_index];
                let nearest = (cell.center - near).dot(to_light) - cell.half_extent.dot(to_light.abs());
                hidden = nearest > reach;
            }
            if hidden {
                bits[cell_index / 32] |= 1 << (cell_index % 32);
            }
        }
        cell_visibility.write_buffer(&render_device, &render_queue);
        let cell_visibility = cell_visibility.buffer().unwrap().clone();

        let counter = |label: &'static str| {
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE,
            })
        };
        let dispatch = |label: &'static str| {
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some(label),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT,
            })
        };
        let first_chunk_count = counter("meshlet_first_chunk_count");
        let first_chunk_dispatch = dispatch("meshlet_first_chunk_dispatch");
        let second_chunk_count = counter("meshlet_second_chunk_count");
        let second_chunk_dispatch = dispatch("meshlet_second_chunk_dispatch");
        let second_pass_cell_count = counter("meshlet_second_pass_cell_count");
        let second_pass_cell_dispatch = dispatch("meshlet_second_pass_cell_dispatch");

        // TODO: Remove this once wgpu allows render passes with no attachments
        let dummy_render_target = texture_cache.get(
            &render_device,
            TextureDescriptor {
                label: Some("meshlet_dummy_render_target"),
                size: view.viewport.zw().to_extents(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::R8Uint,
                usage: TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            },
        );

        let visibility_buffer = if resource_manager.visibility_buffer_storage {
            let texel = if not_shadow_view { size_of::<u64>() } else { size_of::<u32>() };
            let size = texel as u64 * view.viewport.z as u64 * view.viewport.w as u64;
            let buffer = match resource_manager.visibility_buffers.get(&view_entity) {
                Some(buffer) if buffer.size() == size => buffer.clone(),
                _ => {
                    let buffer = render_device.create_buffer(&BufferDescriptor {
                        label: Some("meshlet_visibility_buffer"),
                        size,
                        usage: BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    });
                    resource_manager
                        .visibility_buffers
                        .insert(view_entity, buffer.clone());
                    buffer
                }
            };
            MeshletVisibilityBuffer::Buffer(buffer)
        } else {
            MeshletVisibilityBuffer::Texture(texture_cache.get(
                &render_device,
                TextureDescriptor {
                    label: Some("meshlet_visibility_buffer"),
                    size: view.viewport.zw().to_extents(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: if not_shadow_view {
                        TextureFormat::R64Uint
                    } else {
                        TextureFormat::R32Uint
                    },
                    usage: TextureUsages::STORAGE_ATOMIC | TextureUsages::STORAGE_BINDING,
                    view_formats: &[],
                },
            ))
        };

        let second_pass_count = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("meshlet_second_pass_count"),
            contents: bytemuck::bytes_of(&0u32),
            usage: BufferUsages::STORAGE,
        });
        let second_pass_dispatch = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("meshlet_second_pass_dispatch"),
            contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
            usage: BufferUsages::STORAGE | BufferUsages::INDIRECT,
        });

        let first_bvh_cull_count_front =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_first_bvh_cull_count_front"),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            });
        let first_bvh_cull_dispatch_front =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_first_bvh_cull_dispatch_front"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT | BufferUsages::COPY_DST,
            });
        let first_bvh_cull_count_back =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_first_bvh_cull_count_back"),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            });
        let first_bvh_cull_dispatch_back =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_first_bvh_cull_dispatch_back"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT | BufferUsages::COPY_DST,
            });

        let second_bvh_cull_count_front =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_second_bvh_cull_count_front"),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            });
        let second_bvh_cull_dispatch_front =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_second_bvh_cull_dispatch_front"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT | BufferUsages::COPY_DST,
            });
        let second_bvh_cull_count_back =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_second_bvh_cull_count_back"),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            });
        let second_bvh_cull_dispatch_back =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_second_bvh_cull_dispatch_back"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT | BufferUsages::COPY_DST,
            });

        let front_meshlet_cull_count =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_front_meshlet_cull_count"),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE,
            });
        let front_meshlet_cull_dispatch =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_front_meshlet_cull_dispatch"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT,
            });
        let back_meshlet_cull_count =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_back_meshlet_cull_count"),
                contents: bytemuck::bytes_of(&0u32),
                usage: BufferUsages::STORAGE,
            });
        let back_meshlet_cull_dispatch =
            render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_back_meshlet_cull_dispatch"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT,
            });

        let visibility_buffer_software_raster_indirect_args = render_device
            .create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_visibility_buffer_software_raster_indirect_args"),
                contents: DispatchIndirectArgs { x: 0, y: 1, z: 1 }.as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT,
            });

        let visibility_buffer_hardware_raster_indirect_args = render_device
            .create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_visibility_buffer_hardware_raster_indirect_args"),
                contents: DrawIndirectArgs {
                    vertex_count: 128 * 3,
                    instance_count: 0,
                    first_vertex: 0,
                    first_instance: 0,
                }
                .as_bytes(),
                usage: BufferUsages::STORAGE | BufferUsages::INDIRECT,
            });

        let size = view.viewport.zw();
        let dummy = resource_manager.depth_pyramid_dummy_texture.clone();
        let pair = resource_manager
            .depth_pyramids
            .entry(view_entity)
            .or_insert_with(|| DepthPyramidPair::new(&render_device, size));
        if pair.size != size {
            *pair = DepthPyramidPair::new(&render_device, size);
        }
        pair.current ^= 1;
        let depth_pyramid = pair.view_pyramid(pair.current, &dummy);
        let previous_depth_pyramid = pair.textures[pair.current ^ 1].create_view(&Default::default());

        let material_depth = TextureDescriptor {
            label: Some("meshlet_material_depth"),
            size: view.viewport.zw().to_extents(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Depth16Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };

        commands.entity(view_entity).insert(MeshletViewResources {
            scene_cell_count: instance_manager.scene_cell_count,
            chunk_capacity,
            rightmost_slot: resource_manager.cull_queue_rightmost_slot,
            max_bvh_depth: instance_manager.max_bvh_depth,
            cell_visibility,
            chunk_queue: chunk_queue.clone(),
            first_chunk_count,
            first_chunk_dispatch,
            second_chunk_count,
            second_chunk_dispatch,
            second_pass_cell_count,
            second_pass_cell_dispatch,
            second_pass_cell_candidates: second_pass_cell_candidates.clone(),
            dummy_render_target,
            visibility_buffer,
            second_pass_count,
            second_pass_dispatch,
            second_pass_candidates: second_pass_candidates.clone(),
            first_bvh_cull_count_front,
            first_bvh_cull_dispatch_front,
            first_bvh_cull_count_back,
            first_bvh_cull_dispatch_back,
            first_bvh_cull_queue: resource_manager.bvh_traversal_queues[0].clone(),
            second_bvh_cull_count_front,
            second_bvh_cull_dispatch_front,
            second_bvh_cull_count_back,
            second_bvh_cull_dispatch_back,
            second_bvh_cull_queue: resource_manager.bvh_traversal_queues[1].clone(),
            front_meshlet_cull_count,
            front_meshlet_cull_dispatch,
            back_meshlet_cull_count,
            back_meshlet_cull_dispatch,
            meshlet_cull_queue: resource_manager.cluster_cull_candidate_queue.clone(),
            visibility_buffer_software_raster_indirect_args,
            visibility_buffer_hardware_raster_indirect_args,
            depth_pyramid,
            previous_depth_pyramid,
            material_depth: not_shadow_view
                .then(|| texture_cache.get(&render_device, material_depth)),
            view_size: view.viewport.zw(),
            lod_pixel_error: if not_shadow_view {
                lod_settings.camera_pixel_error
            } else {
                lod_settings.shadow_pixel_error
            }
            .max(0.01),
            lod_camera_pixel_error: match light {
                _ if not_shadow_view => 0.0,
                Some(LightEntity::Directional { cascade_index, .. })
                    if *cascade_index >= lod_settings.shadow_camera_cascades =>
                {
                    0.0
                }
                _ => lod_settings.shadow_camera_pixel_error.max(0.0),
            },
            open_crowns: if not_shadow_view { lod_settings.open_crowns.max(0.0) } else { 0.0 },
            not_shadow_view,
        });
    }

    // Free storage-buffer visibility buffers of views that no longer exist
    resource_manager
        .visibility_buffers
        .retain(|view_entity, _| views.contains(*view_entity));
}

pub fn prepare_meshlet_view_bind_groups(
    meshlet_mesh_manager: Res<MeshletMeshManager>,
    resource_manager: Res<ResourceManager>,
    instance_manager: Res<InstanceManager>,
    views: Query<(Entity, &MeshletViewResources)>,
    view_uniforms: Res<ViewUniforms>,
    previous_view_uniforms: Res<PreviousViewUniforms>,
    render_device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    mut commands: Commands,
) {
    let (Some(view_uniforms), Some(previous_view_uniforms)) = (
        view_uniforms.uniforms.binding(),
        previous_view_uniforms.uniforms.binding(),
    ) else {
        return;
    };

    // TODO: Some of these bind groups can be reused across multiple views
    for (view_entity, view_resources) in &views {
        let clear_visibility_buffer = render_device.create_bind_group(
            "meshlet_clear_visibility_buffer_bind_group",
            &pipeline_cache.get_bind_group_layout(if view_resources.not_shadow_view {
                &resource_manager.clear_visibility_buffer_bind_group_layout
            } else {
                &resource_manager.clear_visibility_buffer_shadow_view_bind_group_layout
            }),
            &BindGroupEntries::single(view_resources.visibility_buffer.binding()),
        );

        let first_instance_cull = render_device.create_bind_group(
            "meshlet_first_instance_cull_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.first_instance_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                instance_manager.instance_uniforms.binding().unwrap(),
                instance_manager.cells.binding().unwrap(),
                instance_manager.instance_aabbs.binding().unwrap(),
                instance_manager.instance_bvh_root_nodes.binding().unwrap(),
                view_resources
                    .first_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .first_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.first_bvh_cull_queue.as_entire_binding(),
                view_resources.cell_visibility.as_entire_binding(),
                view_resources.first_chunk_count.as_entire_binding(),
                view_resources.first_chunk_dispatch.as_entire_binding(),
                view_resources.chunk_queue.as_entire_binding(),
                view_resources.second_pass_count.as_entire_binding(),
                view_resources.second_pass_dispatch.as_entire_binding(),
                view_resources.second_pass_candidates.as_entire_binding(),
                view_resources.second_pass_cell_count.as_entire_binding(),
                view_resources.second_pass_cell_dispatch.as_entire_binding(),
                view_resources
                    .second_pass_cell_candidates
                    .as_entire_binding(),
            )),
        );

        let first_instance_chunk_cull = render_device.create_bind_group(
            "meshlet_first_instance_chunk_cull_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.first_instance_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                instance_manager.instance_uniforms.binding().unwrap(),
                instance_manager.cells.binding().unwrap(),
                instance_manager.instance_aabbs.binding().unwrap(),
                instance_manager.instance_bvh_root_nodes.binding().unwrap(),
                view_resources
                    .first_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .first_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.first_bvh_cull_queue.as_entire_binding(),
                view_resources.cell_visibility.as_entire_binding(),
                view_resources.first_chunk_count.as_entire_binding(),
                resource_manager.dummy_dispatch.as_entire_binding(),
                view_resources.chunk_queue.as_entire_binding(),
                view_resources.second_pass_count.as_entire_binding(),
                view_resources.second_pass_dispatch.as_entire_binding(),
                view_resources.second_pass_candidates.as_entire_binding(),
                view_resources.second_pass_cell_count.as_entire_binding(),
                view_resources.second_pass_cell_dispatch.as_entire_binding(),
                view_resources
                    .second_pass_cell_candidates
                    .as_entire_binding(),
            )),
        );

        let second_instance_cull = render_device.create_bind_group(
            "meshlet_second_instance_cull_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.second_instance_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                instance_manager.instance_uniforms.binding().unwrap(),
                instance_manager.cells.binding().unwrap(),
                instance_manager.instance_aabbs.binding().unwrap(),
                instance_manager.instance_bvh_root_nodes.binding().unwrap(),
                view_resources
                    .second_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.second_bvh_cull_queue.as_entire_binding(),
                view_resources.cell_visibility.as_entire_binding(),
                view_resources.second_chunk_count.as_entire_binding(),
                view_resources.second_chunk_dispatch.as_entire_binding(),
                view_resources.chunk_queue.as_entire_binding(),
                view_resources.second_pass_count.as_entire_binding(),
                view_resources.second_pass_candidates.as_entire_binding(),
                view_resources.second_pass_cell_count.as_entire_binding(),
                view_resources
                    .second_pass_cell_candidates
                    .as_entire_binding(),
            )),
        );

        let second_instance_chunk_cull = render_device.create_bind_group(
            "meshlet_second_instance_chunk_cull_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.second_instance_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                instance_manager.instance_uniforms.binding().unwrap(),
                instance_manager.cells.binding().unwrap(),
                instance_manager.instance_aabbs.binding().unwrap(),
                instance_manager.instance_bvh_root_nodes.binding().unwrap(),
                view_resources
                    .second_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.second_bvh_cull_queue.as_entire_binding(),
                view_resources.cell_visibility.as_entire_binding(),
                view_resources.second_chunk_count.as_entire_binding(),
                resource_manager.dummy_dispatch.as_entire_binding(),
                view_resources.chunk_queue.as_entire_binding(),
                view_resources.second_pass_count.as_entire_binding(),
                view_resources.second_pass_candidates.as_entire_binding(),
                view_resources.second_pass_cell_count.as_entire_binding(),
                view_resources
                    .second_pass_cell_candidates
                    .as_entire_binding(),
            )),
        );

        let first_bvh_cull_ping = render_device.create_bind_group(
            "meshlet_first_bvh_cull_ping_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.first_bvh_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                meshlet_mesh_manager.bvh_nodes.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                view_resources
                    .first_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources.first_bvh_cull_count_back.as_entire_binding(),
                view_resources
                    .first_bvh_cull_dispatch_back
                    .as_entire_binding(),
                view_resources.first_bvh_cull_queue.as_entire_binding(),
                view_resources.front_meshlet_cull_count.as_entire_binding(),
                view_resources.back_meshlet_cull_count.as_entire_binding(),
                view_resources
                    .front_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources
                    .back_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources.meshlet_cull_queue.as_entire_binding(),
                view_resources
                    .second_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.second_bvh_cull_queue.as_entire_binding(),
            )),
        );

        let first_bvh_cull_pong = render_device.create_bind_group(
            "meshlet_first_bvh_cull_pong_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.first_bvh_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                meshlet_mesh_manager.bvh_nodes.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                view_resources.first_bvh_cull_count_back.as_entire_binding(),
                view_resources
                    .first_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .first_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.first_bvh_cull_queue.as_entire_binding(),
                view_resources.front_meshlet_cull_count.as_entire_binding(),
                view_resources.back_meshlet_cull_count.as_entire_binding(),
                view_resources
                    .front_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources
                    .back_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources.meshlet_cull_queue.as_entire_binding(),
                view_resources
                    .second_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.second_bvh_cull_queue.as_entire_binding(),
            )),
        );

        let second_bvh_cull_ping = render_device.create_bind_group(
            "meshlet_second_bvh_cull_ping_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.second_bvh_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                meshlet_mesh_manager.bvh_nodes.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                view_resources
                    .second_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_count_back
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_dispatch_back
                    .as_entire_binding(),
                view_resources.second_bvh_cull_queue.as_entire_binding(),
                view_resources.front_meshlet_cull_count.as_entire_binding(),
                view_resources.back_meshlet_cull_count.as_entire_binding(),
                view_resources
                    .front_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources
                    .back_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources.meshlet_cull_queue.as_entire_binding(),
            )),
        );

        let second_bvh_cull_pong = render_device.create_bind_group(
            "meshlet_second_bvh_cull_pong_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.second_bvh_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                meshlet_mesh_manager.bvh_nodes.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                view_resources
                    .second_bvh_cull_count_back
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_count_front
                    .as_entire_binding(),
                view_resources
                    .second_bvh_cull_dispatch_front
                    .as_entire_binding(),
                view_resources.second_bvh_cull_queue.as_entire_binding(),
                view_resources.front_meshlet_cull_count.as_entire_binding(),
                view_resources.back_meshlet_cull_count.as_entire_binding(),
                view_resources
                    .front_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources
                    .back_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources.meshlet_cull_queue.as_entire_binding(),
            )),
        );

        let first_meshlet_cull = render_device.create_bind_group(
            "meshlet_first_meshlet_cull_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.first_meshlet_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                meshlet_mesh_manager.meshlet_cull_data.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                view_resources
                    .visibility_buffer_software_raster_indirect_args
                    .as_entire_binding(),
                view_resources
                    .visibility_buffer_hardware_raster_indirect_args
                    .as_entire_binding(),
                resource_manager
                    .visibility_buffer_raster_cluster_prev_counts
                    .as_entire_binding(),
                resource_manager
                    .visibility_buffer_raster_clusters
                    .as_entire_binding(),
                view_resources.front_meshlet_cull_count.as_entire_binding(),
                view_resources.back_meshlet_cull_count.as_entire_binding(),
                view_resources
                    .back_meshlet_cull_dispatch
                    .as_entire_binding(),
                view_resources.meshlet_cull_queue.as_entire_binding(),
            )),
        );

        let second_meshlet_cull = render_device.create_bind_group(
            "meshlet_second_meshlet_cull_bind_group",
            &pipeline_cache
                .get_bind_group_layout(&resource_manager.second_meshlet_cull_bind_group_layout),
            &BindGroupEntries::sequential((
                &view_resources.previous_depth_pyramid,
                view_uniforms.clone(),
                previous_view_uniforms.clone(),
                meshlet_mesh_manager.meshlet_cull_data.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                view_resources
                    .visibility_buffer_software_raster_indirect_args
                    .as_entire_binding(),
                view_resources
                    .visibility_buffer_hardware_raster_indirect_args
                    .as_entire_binding(),
                resource_manager
                    .visibility_buffer_raster_cluster_prev_counts
                    .as_entire_binding(),
                resource_manager
                    .visibility_buffer_raster_clusters
                    .as_entire_binding(),
                view_resources.back_meshlet_cull_count.as_entire_binding(),
                view_resources.meshlet_cull_queue.as_entire_binding(),
            )),
        );

        let downsample_depth = view_resources.depth_pyramid.create_bind_group(
            &render_device,
            "meshlet_downsample_depth_bind_group",
            &pipeline_cache.get_bind_group_layout(if view_resources.not_shadow_view {
                &resource_manager.downsample_depth_bind_group_layout
            } else {
                &resource_manager.downsample_depth_shadow_view_bind_group_layout
            }),
            view_resources.visibility_buffer.binding(),
            &resource_manager.depth_pyramid_sampler,
        );

        let visibility_buffer_raster = render_device.create_bind_group(
            "meshlet_visibility_raster_buffer_bind_group",
            &pipeline_cache.get_bind_group_layout(if view_resources.not_shadow_view {
                &resource_manager.visibility_buffer_raster_bind_group_layout
            } else {
                &resource_manager.visibility_buffer_raster_shadow_view_bind_group_layout
            }),
            &BindGroupEntries::sequential((
                resource_manager
                    .visibility_buffer_raster_clusters
                    .as_entire_binding(),
                meshlet_mesh_manager.meshlets.binding(),
                meshlet_mesh_manager.indices.binding(),
                meshlet_mesh_manager.vertex_positions.binding(),
                instance_manager.instance_uniforms.binding().unwrap(),
                resource_manager
                    .visibility_buffer_raster_cluster_prev_counts
                    .as_entire_binding(),
                resource_manager
                    .software_raster_cluster_count
                    .as_entire_binding(),
                view_resources.visibility_buffer.binding(),
                view_uniforms.clone(),
            )),
        );

        let resolve_depth = render_device.create_bind_group(
            "meshlet_resolve_depth_bind_group",
            &pipeline_cache.get_bind_group_layout(if view_resources.not_shadow_view {
                &resource_manager.resolve_depth_bind_group_layout
            } else {
                &resource_manager.resolve_depth_shadow_view_bind_group_layout
            }),
            &BindGroupEntries::single(view_resources.visibility_buffer.binding()),
        );

        let resolve_material_depth = view_resources.material_depth.as_ref().map(|_| {
            render_device.create_bind_group(
                "meshlet_resolve_material_depth_bind_group",
                &pipeline_cache.get_bind_group_layout(
                    &resource_manager.resolve_material_depth_bind_group_layout,
                ),
                &BindGroupEntries::sequential((
                    view_resources.visibility_buffer.binding(),
                    resource_manager
                        .visibility_buffer_raster_clusters
                        .as_entire_binding(),
                    instance_manager.instance_material_ids.binding().unwrap(),
                )),
            )
        });

        let material_shade = view_resources.material_depth.as_ref().map(|_| {
            render_device.create_bind_group(
                "meshlet_mesh_material_shade_bind_group",
                &pipeline_cache
                    .get_bind_group_layout(&resource_manager.material_shade_bind_group_layout),
                &BindGroupEntries::sequential((
                    view_resources.visibility_buffer.binding(),
                    resource_manager
                        .visibility_buffer_raster_clusters
                        .as_entire_binding(),
                    meshlet_mesh_manager.meshlets.binding(),
                    meshlet_mesh_manager.indices.binding(),
                    meshlet_mesh_manager.vertex_positions.binding(),
                    meshlet_mesh_manager.vertex_normals.binding(),
                    meshlet_mesh_manager.vertex_uvs.binding(),
                    instance_manager.instance_uniforms.binding().unwrap(),
                )),
            )
        });

        let remap_1d_to_2d_dispatch = resource_manager
            .remap_1d_to_2d_dispatch_bind_group_layout
            .as_ref()
            .map(|layout| {
                render_device.create_bind_group(
                    "meshlet_remap_1d_to_2d_dispatch_bind_group",
                    &pipeline_cache.get_bind_group_layout(layout),
                    &BindGroupEntries::sequential((
                        view_resources
                            .visibility_buffer_software_raster_indirect_args
                            .as_entire_binding(),
                        resource_manager
                            .software_raster_cluster_count
                            .as_entire_binding(),
                    )),
                )
            });

        let fill_counts = if resource_manager
            .remap_1d_to_2d_dispatch_bind_group_layout
            .is_some()
        {
            render_device.create_bind_group(
                "meshlet_fill_counts_bind_group",
                &pipeline_cache
                    .get_bind_group_layout(&resource_manager.fill_counts_bind_group_layout),
                &BindGroupEntries::sequential((
                    view_resources
                        .visibility_buffer_software_raster_indirect_args
                        .as_entire_binding(),
                    view_resources
                        .visibility_buffer_hardware_raster_indirect_args
                        .as_entire_binding(),
                    resource_manager
                        .visibility_buffer_raster_cluster_prev_counts
                        .as_entire_binding(),
                    resource_manager
                        .software_raster_cluster_count
                        .as_entire_binding(),
                )),
            )
        } else {
            render_device.create_bind_group(
                "meshlet_fill_counts_bind_group",
                &pipeline_cache
                    .get_bind_group_layout(&resource_manager.fill_counts_bind_group_layout),
                &BindGroupEntries::sequential((
                    view_resources
                        .visibility_buffer_software_raster_indirect_args
                        .as_entire_binding(),
                    view_resources
                        .visibility_buffer_hardware_raster_indirect_args
                        .as_entire_binding(),
                    resource_manager
                        .visibility_buffer_raster_cluster_prev_counts
                        .as_entire_binding(),
                )),
            )
        };

        let empty_queue = |count: &Buffer, dispatch: &Buffer| {
            render_device.create_bind_group(
                "meshlet_empty_queue_bind_group",
                &pipeline_cache
                    .get_bind_group_layout(&resource_manager.empty_queue_bind_group_layout),
                &BindGroupEntries::sequential((
                    count.as_entire_binding(),
                    dispatch.as_entire_binding(),
                )),
            )
        };
        let empty_queue_front = empty_queue(
            &view_resources.first_bvh_cull_count_front,
            &view_resources.first_bvh_cull_dispatch_front,
        );
        let empty_queue_back = empty_queue(
            &view_resources.first_bvh_cull_count_back,
            &view_resources.first_bvh_cull_dispatch_back,
        );

        commands.entity(view_entity).insert(MeshletViewBindGroups {
            clear_visibility_buffer,
            first_instance_cull,
            second_instance_cull,
            first_instance_chunk_cull,
            second_instance_chunk_cull,
            first_bvh_cull_ping,
            first_bvh_cull_pong,
            second_bvh_cull_ping,
            second_bvh_cull_pong,
            first_meshlet_cull,
            second_meshlet_cull,
            downsample_depth,
            visibility_buffer_raster,
            resolve_depth,
            resolve_material_depth,
            material_shade,
            remap_1d_to_2d_dispatch,
            fill_counts,
            empty_queue_front,
            empty_queue_back,
        });
    }
}

/// The two depth pyramids of one view, see [`ResourceManager::depth_pyramids`].
struct DepthPyramidPair {
    size: UVec2,
    textures: [Texture; 2],
    mip_count: u32,
    /// The one written this frame.
    current: usize,
}

impl DepthPyramidPair {
    fn new(render_device: &RenderDevice, size: UVec2) -> Self {
        // The size of the depth buffer rounded down to powers of two, like `ViewDepthPyramid`
        let previous_power_of_two = |x: u32| 1u32 << (31 - x.max(1).leading_zeros());
        let extent = Extent3d {
            width: previous_power_of_two(size.x),
            height: previous_power_of_two(size.y),
            depth_or_array_layers: 1,
        };
        let mip_count = extent.max_mips(TextureDimension::D2);
        let texture = || {
            render_device.create_texture(&TextureDescriptor {
                label: Some("meshlet_depth_pyramid"),
                size: extent,
                mip_level_count: mip_count,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::R32Float,
                usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        Self {
            size,
            textures: [texture(), texture()],
            mip_count,
            current: 0,
        }
    }

    fn view_pyramid(&self, index: usize, dummy: &TextureView) -> ViewDepthPyramid {
        let texture = &self.textures[index];
        let mips = core::array::from_fn(|i| {
            if (i as u32) < self.mip_count {
                texture.create_view(&TextureViewDescriptor {
                    label: Some("meshlet_depth_pyramid_texture_view"),
                    format: Some(TextureFormat::R32Float),
                    dimension: Some(TextureViewDimension::D2),
                    usage: None,
                    aspect: TextureAspect::All,
                    base_mip_level: i as u32,
                    mip_level_count: Some(1),
                    base_array_layer: 0,
                    array_layer_count: Some(1),
                })
            } else {
                dummy.clone()
            }
        });
        ViewDepthPyramid {
            all_mips: texture.create_view(&Default::default()),
            mips,
            mip_count: self.mip_count,
        }
    }
}
