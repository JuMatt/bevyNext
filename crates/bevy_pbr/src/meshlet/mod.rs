//! Render high-poly 3d meshes using an efficient GPU-driven method. See [`MeshletPlugin`] and [`MeshletMesh`] for details.

mod asset;
#[cfg(feature = "meshlet_processor")]
mod from_mesh;
mod instance_manager;
mod material_pipeline_prepare;
mod material_shade_nodes;
mod meshlet_mesh_manager;
mod persistent_buffer;
mod persistent_buffer_impls;
mod pipelines;
mod resource_manager;
mod virtual_shadows;
mod visibility_buffer_raster_node;

pub(crate) use self::{
    instance_manager::{queue_material_meshlet_meshes, InstanceManager},
    material_pipeline_prepare::{
        prepare_material_meshlet_meshes_main_opaque_pass, prepare_material_meshlet_meshes_prepass,
    },
};

pub use self::asset::{
    MeshletAabb, MeshletMesh, MeshletMeshLoader, MeshletMeshSaver, MESHLET_MESH_ASSET_VERSION,
};
#[cfg(feature = "meshlet_processor")]
pub use self::from_mesh::{
    MeshToMeshletMeshConversionError, MeshletBuildSettings, MeshletFoliage, MeshletLeafLevel,
    MeshletProxy,
    MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
};
use self::{
    instance_manager::extract_meshlet_mesh_entities,
    material_pipeline_prepare::{
        MeshletViewMaterialsDeferredGBufferPrepass, MeshletViewMaterialsMainOpaquePass,
        MeshletViewMaterialsPrepass,
    },
    material_shade_nodes::{
        meshlet_deferred_gbuffer_prepass, meshlet_main_opaque_pass, meshlet_prepass,
    },
    meshlet_mesh_manager::perform_pending_meshlet_mesh_writes,
    pipelines::*,
    resource_manager::{
        prepare_meshlet_per_frame_resources, prepare_meshlet_view_bind_groups, ResourceManager,
    },
    virtual_shadows::{
        init_virtual_shadow_pipelines, prepare_virtual_shadow_bind_groups, prepare_virtual_shadows,
        virtual_shadow_passes, VirtualShadows,
    },
    visibility_buffer_raster_node::meshlet_visibility_buffer_raster,
};
use crate::render::{per_view_shadow_pass, EARLY_SHADOW_PASS};
use crate::{meshlet::meshlet_mesh_manager::init_meshlet_mesh_manager, PreviousGlobalTransform};
use alloc::sync::Arc;
use bevy_app::{App, Plugin};
use bevy_asset::{embedded_asset, AssetApp, AssetId, Handle};
use bevy_camera::visibility::{self, Visibility, VisibilityClass};
use bevy_core_pipeline::{
    core_3d::main_opaque_pass_3d,
    prepass::{
        node::{early_prepass, late_prepass},
        DeferredPrepass, MotionVectorPrepass, NormalPrepass,
    },
    schedule::{Core3d, Core3dSystems},
};
use bevy_derive::{Deref, DerefMut};
use bevy_ecs::{
    component::Component,
    entity::Entity,
    query::Has,
    reflect::{ReflectComponent, ReflectResource},
    resource::Resource,
    schedule::IntoScheduleConfigs,
    system::{Commands, Query, Res},
    template::FromTemplate,
};
use bevy_math::Vec2;
use bevy_reflect::{std_traits::ReflectDefault, Reflect};
use bevy_render::{
    extract_resource::{ExtractResource, ExtractResourcePlugin},
    renderer::RenderDevice,
    settings::WgpuFeatures,
    view::{prepare_view_targets, Msaa},
    ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems,
};
use bevy_shader::load_shader_library;
use bevy_transform::components::Transform;
use derive_more::From;
use tracing::{error, info};

/// Provides a plugin for rendering large amounts of high-poly 3d meshes using an efficient GPU-driven method. See also [`MeshletMesh`].
///
/// Rendering dense scenes made of high-poly meshes with thousands or millions of triangles is extremely expensive in Bevy's standard renderer.
/// Once meshes are pre-processed into a [`MeshletMesh`], this plugin can render these kinds of scenes very efficiently.
///
/// In comparison to Bevy's standard renderer:
/// * Much more efficient culling. Meshlets can be culled individually, instead of all or nothing culling for entire meshes at a time.
///   Additionally, occlusion culling can eliminate meshlets that would cause overdraw.
/// * Much more efficient batching. All geometry can be rasterized in a single draw.
/// * Scales better with large amounts of dense geometry and overdraw. Bevy's standard renderer will bottleneck sooner.
/// * Near-seamless level of detail (LOD).
/// * Much greater base overhead. Rendering will be slower and use more memory than Bevy's standard renderer
///   with small amounts of geometry and overdraw.
/// * Requires preprocessing meshes. See [`MeshletMesh`] for details.
/// * Limitations on the kinds of materials you can use. See [`MeshletMesh`] for details.
///
/// This plugin requires a fairly recent GPU that supports [`WgpuFeatures::TEXTURE_INT64_ATOMIC`],
/// or failing that [`WgpuFeatures::SHADER_INT64_ATOMIC_MIN_MAX`], in which case the visibility
/// buffer is a storage buffer instead of a texture (for example on Apple M2-class GPUs).
///
/// This plugin currently works only on the Vulkan and Metal backends.
///
/// This plugin is not compatible with [`Msaa`]. Any camera rendering a [`MeshletMesh`] must have
/// [`Msaa`] set to [`Msaa::Off`].
///
/// Mixing forward+prepass and deferred rendering for opaque materials is not currently supported when using this plugin.
/// You must use one or the other by setting [`crate::DefaultOpaqueRendererMethod`].
/// Do not override [`crate::Material::opaque_render_method`] for any material when using this plugin.
///
/// ![A render of the Stanford dragon as a `MeshletMesh`](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_pbr/src/meshlet/meshlet_preview.png)
pub struct MeshletPlugin {
    /// The maximum amount of clusters that can be processed at once,
    /// used to control the size of a pre-allocated GPU buffer.
    ///
    /// If this number is too low, you'll see rendering artifacts like missing or blinking meshes.
    ///
    /// Each cluster slot costs 4 bytes of VRAM.
    ///
    /// Must not be greater than 2^25.
    pub cluster_buffer_slots: u32,
}

impl MeshletPlugin {
    /// [`WgpuFeatures`] required for this plugin to function, in addition to one of
    /// [`MeshletPlugin::visibility_buffer_wgpu_features`].
    pub fn required_wgpu_features() -> WgpuFeatures {
        WgpuFeatures::TEXTURE_ATOMIC
            | WgpuFeatures::SHADER_INT64
            | WgpuFeatures::SUBGROUP
            | WgpuFeatures::DEPTH_CLIP_CONTROL
            | WgpuFeatures::IMMEDIATES
    }

    /// [`WgpuFeatures`] that can each back the 64-bit visibility buffer. At least one is required.
    ///
    /// [`WgpuFeatures::TEXTURE_INT64_ATOMIC`] is preferred. Without it, the visibility buffer is a
    /// storage buffer written with 64-bit atomic max, which only needs
    /// [`WgpuFeatures::SHADER_INT64_ATOMIC_MIN_MAX`] (available on e.g. Apple M2-class GPUs).
    pub fn visibility_buffer_wgpu_features() -> [WgpuFeatures; 2] {
        [
            WgpuFeatures::TEXTURE_INT64_ATOMIC,
            WgpuFeatures::SHADER_INT64_ATOMIC_MIN_MAX,
        ]
    }
}

impl Plugin for MeshletPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(target_endian = "big")]
        compile_error!("MeshletPlugin is only supported on little-endian processors.");

        if self.cluster_buffer_slots > 2_u32.pow(25) {
            error!("MeshletPlugin::cluster_buffer_slots must not be greater than 2^25.");
            std::process::exit(1);
        }

        load_shader_library!(app, "bindings.wesl");
        load_shader_library!(app, "visibility_buffer_resolve.wesl");
        load_shader_library!(app, "cull_shared.wesl");
        embedded_asset!(app, "clear_visibility_buffer.wesl");
        embedded_asset!(app, "cull_instances.wesl");
        embedded_asset!(app, "cull_bvh.wesl");
        embedded_asset!(app, "cull_clusters.wesl");
        embedded_asset!(app, "visibility_buffer_software_raster.wesl");
        embedded_asset!(app, "visibility_buffer_hardware_raster.wesl");
        embedded_asset!(app, "meshlet_mesh_material.wesl");
        embedded_asset!(app, "resolve_render_targets.wesl");
        embedded_asset!(app, "remap_1d_to_2d_dispatch.wesl");
        embedded_asset!(app, "fill_counts.wesl");
        embedded_asset!(app, "empty_queue.wesl");
        embedded_asset!(app, "virtual_shadow_pages.wesl");
        embedded_asset!(app, "virtual_shadow_arguments.wesl");
        embedded_asset!(app, "virtual_shadow_cull.wesl");
        embedded_asset!(app, "virtual_shadow_raster.wesl");

        app.init_asset::<MeshletMesh>()
            .register_asset_loader(MeshletMeshLoader)
            .init_resource::<MeshletLodSettings>()
            .init_resource::<MeshletWind>()
            .add_plugins(ExtractResourcePlugin::<MeshletLodSettings>::default());

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        // Create a variable here so we can move-capture it.
        let cluster_buffer_slots = self.cluster_buffer_slots;
        let init_resource_manager_system =
            move |mut commands: Commands, render_device: Res<RenderDevice>| {
                commands
                    .insert_resource(ResourceManager::new(cluster_buffer_slots, &render_device));
            };

        render_app
            .insert_resource(InstanceManager::new())
            .init_resource::<MeshletLodSettings>()
            .init_resource::<VirtualShadows>()
            .add_systems(
                RenderStartup,
                (
                    check_meshlet_features,
                    (
                        (init_resource_manager_system, init_meshlet_pipelines).chain(),
                        init_meshlet_mesh_manager,
                        init_virtual_shadow_pipelines,
                    ),
                )
                    .chain(),
            )
            // (after the materials' instances are known: a cell extracted before its material
            // was given the dummy material slot for its first frame)
            .add_systems(
                ExtractSchedule,
                extract_meshlet_mesh_entities.after(crate::material::MaterialExtractionSystems),
            )
            .add_systems(
                Render,
                (
                    perform_pending_meshlet_mesh_writes.in_set(RenderSystems::PrepareAssets),
                    configure_meshlet_views
                        .after(prepare_view_targets)
                        .in_set(RenderSystems::PrepareViews),
                    (prepare_meshlet_per_frame_resources, prepare_virtual_shadows)
                        .chain()
                        .in_set(RenderSystems::PrepareResources),
                    (prepare_meshlet_view_bind_groups, prepare_virtual_shadow_bind_groups)
                        .in_set(RenderSystems::PrepareBindGroups),
                    queue_material_meshlet_meshes.in_set(RenderSystems::QueueMeshes),
                    prepare_material_meshlet_meshes_main_opaque_pass
                        .in_set(RenderSystems::QueueMeshes)
                        .before(queue_material_meshlet_meshes),
                ),
            )
            .add_systems(
                Core3d,
                (
                    // The core sets are chained only weakly (systems whose ECS accesses do
                    // not conflict stay unordered), and these passes depend on each other only
                    // through GPU textures the scheduler cannot see, so every edge here is
                    // strict. Without that, adding systems (screen-space ambient occlusion) let
                    // the executor reorder the meshlet passes against the prepass from frame to
                    // frame, and meshlets lost their shading on some frames.
                    meshlet_visibility_buffer_raster
                        .before(per_view_shadow_pass::<EARLY_SHADOW_PASS>)
                        .before(Core3dSystems::Prepass),
                    // Before the regular meshes' prepass: it writes the normals and motion
                    // vectors wherever meshlets are, tested only against the meshlets' own
                    // material depth, so run after, it overwrote those of any regular mesh in
                    // front of them (a moving one then took the velocity of the ground behind
                    // it and TAA and motion blur smeared it see-through). Run first, the
                    // regular meshes, depth-tested against the meshlets' depth, write over it
                    // wherever they are in front.
                    meshlet_prepass
                        .after(per_view_shadow_pass::<EARLY_SHADOW_PASS>)
                        .before(early_prepass)
                        .before(late_prepass)
                        .in_set(Core3dSystems::Prepass),
                    meshlet_deferred_gbuffer_prepass
                        .after(meshlet_prepass)
                        .before(early_prepass)
                        .in_set(Core3dSystems::Prepass),
                    // (the picture's depth says what is to be in them: after every prepass)
                    virtual_shadow_passes
                        .after(Core3dSystems::Prepass)
                        .before(main_opaque_pass_3d)
                        .in_set(Core3dSystems::MainPass),
                    meshlet_main_opaque_pass
                        .after(Core3dSystems::Prepass)
                        .after(virtual_shadow_passes)
                        .before(main_opaque_pass_3d)
                        .in_set(Core3dSystems::MainPass),
                ),
            );
    }
}

fn check_meshlet_features(render_device: Res<RenderDevice>) {
    let features = render_device.features();
    if !features.contains(MeshletPlugin::required_wgpu_features()) {
        error!(
            "MeshletPlugin can't be used. GPU lacks support for required features: {:?}.",
            MeshletPlugin::required_wgpu_features().difference(features)
        );
        std::process::exit(1);
    }
    if !MeshletPlugin::visibility_buffer_wgpu_features()
        .iter()
        .any(|feature| features.contains(*feature))
    {
        error!(
            "MeshletPlugin can't be used. GPU supports neither {:?} nor {:?}.",
            WgpuFeatures::TEXTURE_INT64_ATOMIC,
            WgpuFeatures::SHADER_INT64_ATOMIC_MIN_MAX,
        );
        std::process::exit(1);
    }
    if !features.contains(WgpuFeatures::TEXTURE_INT64_ATOMIC) {
        info!(
            "MeshletPlugin: no 64-bit texture atomics, using a storage-buffer visibility buffer."
        );
    }
}

/// How much simplification error meshlet meshes are allowed to show.
///
/// A cluster is drawn at the coarsest level of detail whose error is smaller than this many
/// pixels. Raising a value trades sharpness for fewer triangles: going from 1 to 2 pixels
/// cuts the triangles drawn at mid-distance to roughly a quarter.
#[derive(Resource, ExtractResource, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Resource, Default, Clone, PartialEq)]
#[extract_app(RenderApp)]
pub struct MeshletLodSettings {
    /// Largest error cameras may show, in screen pixels.
    pub camera_pixel_error: f32,
    /// Largest error shadow maps may show, in shadow map texels.
    pub shadow_pixel_error: f32,
    /// Shadow casters are also never drawn with detail finer than this many pixels as seen
    /// from the camera, since the camera could not resolve it on the caster itself.
    ///
    /// Shadow maps close to the camera are fine enough to ask for every triangle of every
    /// caster they cover, which is by far the largest cost of shadows on dense geometry.
    /// Zero disables this and leaves [`Self::shadow_pixel_error`] alone in charge.
    pub shadow_camera_pixel_error: f32,
    /// How many of a directional light's cascades [`Self::shadow_camera_pixel_error`] counts for,
    /// from the nearest. A cascade kept from frame to frame
    /// ([`HeldShadowCascades`](bevy_light::HeldShadowCascades)) has to come out the same whenever
    /// it is drawn again, wherever the camera has got to: judged by its own texels alone it does,
    /// and instances come in with distance ([`MeshletFade`]) all at once, where they are some two
    /// texels wide.
    pub shadow_camera_cascades: usize,
    /// How tall what casts shadows is at most over what they fall on, in world units; 0 for no limit.
    /// Shadow views of a directional light leave out the cells from which nothing that tall can
    /// shade anything in their box, by how high the light stands: under a low sun each cascade is a
    /// column kilometres long towards it, and every tree in it was drawn.
    pub shadow_caster_height: f32,
    /// Within how many world units of a camera the crowns over it are drawn without the closed surface behind their
    /// leaves ([`MeshletFoliage::core`]); 0 for nowhere. It keeps one from seeing through a crown from outside. From
    /// under a tree it is a dark lump among the branches.
    pub open_crowns: f32,
}

impl Default for MeshletLodSettings {
    fn default() -> Self {
        Self {
            camera_pixel_error: 1.0,
            shadow_pixel_error: 1.0,
            shadow_camera_pixel_error: 0.0,
            shadow_camera_cascades: usize::MAX,
            shadow_caster_height: 0.0,
            open_crowns: 0.0,
        }
    }
}

/// Draws both faces of every triangle of a [`MeshletMesh3d`], lighting each face from its own
/// side. For thin open geometry such as leaves. Without it back faces are culled.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Clone, PartialEq)]
pub struct MeshletTwoSided;

/// Keeps a [`MeshletMesh3d`]'s finer detail further from a camera: within some distance its
/// level of detail is chosen with a share of the pixel error (`near_error_share` in
/// `cull_shared.wesl`). For what is looked at from close by and seen to be coarse, such as the
/// trees along a shore; it costs what the finer levels cost, so give it to what needs it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Clone, PartialEq)]
pub struct MeshletNearDetail;

/// Wind blowing on meshlet instances that have a [`MeshletWindSway`].
///
/// Vertices move sideways along `direction` by `strength` times the instance's sway, times
/// the square of their height above the instance's origin. Gusts travel downwind, each plant
/// sways on its own phase and tips flutter, all on the GPU. Changing this resource rewrites
/// every swaying instance, so animate gusts through the shader rather than through it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Resource, Default, Clone, PartialEq)]
pub struct MeshletWind {
    /// Horizontal direction the wind blows towards, as (x, z).
    pub direction: Vec2,
    /// Overall strength; 1 is a fresh breeze for the sway values below.
    pub strength: f32,
}

impl Default for MeshletWind {
    fn default() -> Self {
        Self {
            direction: Vec2::new(1.0, 0.3),
            strength: 1.0,
        }
    }
}

/// Makes a [`MeshletMesh3d`] move in the [`MeshletWind`]: metres of sideways movement per
/// square metre of height above the entity's origin, at strength 1. About 0.3 suits grass a
/// metre tall, 0.002 a tree of 15 m.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Clone, PartialEq)]
pub struct MeshletWindSway(pub f32);

/// Lets each instance of a [`MeshletMesh3d`] come in with distance, instead of appearing.
///
/// Each has its own distance from the camera between the two, in world units, from which on it is
/// not drawn; over the last tenth of the way there it thins out pixel by pixel (in shadow maps
/// cluster by cluster). The place is taken from which way the instance is turned, so that it is the
/// same whichever entity draws it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, Clone, PartialEq)]
pub struct MeshletFade {
    pub from: f32,
    pub to: f32,
    /// All of them alike instead, pixel by pixel over the whole way: for what gets too thin to be
    /// seen, and not too small, as a tree's twigs.
    pub together: bool,
}

/// Draws many copies of a [`MeshletMesh3d`] from one entity: a cell of instances that the GPU
/// culls as a unit before it looks at any instance inside.
///
/// Each transform places one copy relative to the entity's own transform. Without this
/// component the entity draws a single copy.
///
/// A cell's instances stay on the GPU from frame to frame and are only uploaded again when
/// the cell changes (its transforms, its entity's transform, its mesh or its material), so
/// static scenes cost almost nothing on the CPU however many instances they hold. Keep cells
/// compact in space: the whole cell is skipped when its bounding box is outside the view or
/// hidden behind other meshlet geometry.
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Clone, PartialEq)]
pub struct MeshletCell {
    /// Transform of each instance, relative to the entity.
    pub instances: Arc<[Transform]>,
}

impl MeshletCell {
    pub fn new(instances: impl Into<Arc<[Transform]>>) -> Self {
        Self {
            instances: instances.into(),
        }
    }
}

/// The meshlet mesh equivalent of [`bevy_mesh::Mesh3d`].
#[derive(
    Component, FromTemplate, Clone, Debug, Default, Deref, DerefMut, Reflect, PartialEq, Eq, From,
)]
#[reflect(Component, Default, Clone, PartialEq)]
#[require(Transform, PreviousGlobalTransform, Visibility, VisibilityClass)]
#[component(on_add = visibility::add_visibility_class::<MeshletMesh3d>)]
pub struct MeshletMesh3d(pub Handle<MeshletMesh>);

impl From<MeshletMesh3d> for AssetId<MeshletMesh> {
    fn from(mesh: MeshletMesh3d) -> Self {
        mesh.id()
    }
}

impl From<&MeshletMesh3d> for AssetId<MeshletMesh> {
    fn from(mesh: &MeshletMesh3d) -> Self {
        mesh.id()
    }
}

fn configure_meshlet_views(
    mut views_3d: Query<(
        Entity,
        &Msaa,
        Has<NormalPrepass>,
        Has<MotionVectorPrepass>,
        Has<DeferredPrepass>,
    )>,
    mut commands: Commands,
) {
    for (entity, msaa, normal_prepass, motion_vector_prepass, deferred_prepass) in &mut views_3d {
        if *msaa != Msaa::Off {
            error!("MeshletPlugin can't be used with MSAA. Add Msaa::Off to your camera to use this plugin.");
            std::process::exit(1);
        }

        if !(normal_prepass || motion_vector_prepass || deferred_prepass) {
            commands
                .entity(entity)
                .insert(MeshletViewMaterialsMainOpaquePass::default());
        } else {
            // TODO: Should we add both Prepass and DeferredGBufferPrepass materials here, and in other systems/nodes?
            commands.entity(entity).insert((
                MeshletViewMaterialsMainOpaquePass::default(),
                MeshletViewMaterialsPrepass::default(),
                MeshletViewMaterialsDeferredGBufferPrepass::default(),
            ));
        }
    }
}
