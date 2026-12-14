use crate::meshlet::asset::{MeshletAabb, MeshletAabbErrorOffset, MeshletCullData};

use super::asset::{BvhNode, Meshlet, MeshletBoundingSphere, MeshletMesh};
use alloc::borrow::Cow;
use bevy_math::{ops::log2, IVec3, Isometry3d, Vec2, Vec3, Vec3A, Vec3Swizzles};
use bevy_mesh::{Indices, Mesh, MeshVertexAttribute};
use bevy_platform::collections::HashMap;
use bevy_render::render_resource::PrimitiveTopology;
use bevy_shape::{Aabb3d, BoundingSphere, BoundingVolume, Sphere};
use bevy_tasks::{AsyncComputeTaskPool, ParallelSlice};
use bitvec::{order::Lsb0, vec::BitVec, view::BitView};
use core::{f32, ops::Range};
use itertools::Itertools;
use meshopt::{
    build_meshlets, ffi::meshopt_Meshlet, generate_position_remap,
    simplify_with_attributes_and_locks, Meshlets, SimplifyOptions, VertexDataAdapter,
};
use metis::{option::Opt, Graph};
use smallvec::SmallVec;
use thiserror::Error;
use tracing::{debug, debug_span};

// Aim to have 8 meshlets per group
const TARGET_MESHLETS_PER_GROUP: usize = 8;
// Reject groups that keep over 60% of their original triangles. We'd much rather render a few
// extra triangles than create too many meshlets, increasing cull overhead.
const SIMPLIFICATION_FAILURE_PERCENTAGE: f32 = 0.60;

/// Default vertex position quantization factor for use with [`MeshletMesh::from_mesh`].
///
/// Snaps vertices to the nearest 1/16th of a centimeter (1/2^4).
pub const MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR: u8 = 4;

const CENTIMETERS_PER_METER: f32 = 100.0;

/// What a mesh is, where that changes how its coarser levels of detail are best made
/// ([`MeshletMesh::from_mesh_with`]).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MeshletBuildSettings {
    /// Both faces of its triangles are drawn ([`MeshletTwoSided`](super::MeshletTwoSided)), as
    /// leaves are: a voxel level then needs one proxy triangle for what lies in a voxel, not one
    /// for each way its triangles face, and reaches the same size with half the triangles.
    pub two_sided: bool,
    /// Its separate pieces may go once they are smaller than a level's error, as the twigs
    /// inside a crown, instead of being kept at every distance as voxel proxies of their area.
    /// For what is mostly hidden by something else.
    pub drop_small_pieces: bool,
    /// Its levels of detail are triangles of its own surface at every distance, never voxel proxies:
    /// for what is seen singly, as a tree's limbs through the gaps in its crown, where those were loose
    /// kites in the air.
    pub no_voxels: bool,
}

/// A mesh to stand in for another seen from afar ([`MeshletMesh::from_mesh_with_proxy`]): for what
/// no simplification can reduce well, such as the thousands of separate leaves of a tree's crown,
/// whose best form from afar is the closed surface of the crown.
#[derive(Clone, Copy, Debug)]
pub struct MeshletProxy<'a> {
    /// The stand-in, with the same vertex attributes as the mesh itself. Best closed and smooth: it
    /// is simplified further by collapsing its edges, down to a few dozen triangles.
    pub mesh: &'a Mesh,
    /// The coarsest the mesh's own levels of detail get, as an error in the mesh's units.
    pub mesh_error: f32,
    /// The error the stand-in counts as having: it takes over, all at once, from the distance at
    /// which that is tolerated. Its own further errors are added to it.
    pub error: f32,
    /// How many times over its own further errors count: above 1 it keeps its detail further off
    /// than other meshes, as suits a surface whose small bumps are most of what is seen of it.
    pub error_scale: f32,
    /// How far the stand-in itself is simplified before it is used at all.
    pub simplify: f32,
}

/// A plant's foliage: the leaves themselves near by, the closed surface of its crown from afar, and
/// no moment at which one takes the other's place ([`MeshletMesh::from_foliage`]).
///
/// All errors are in the mesh's units, as simplification errors are: a thing that happens at an
/// error happens at the distance from which that much is tolerated ([`MeshletLodSettings`]).
///
/// [`MeshletLodSettings`]: super::MeshletLodSettings
#[derive(Clone, Copy, Debug)]
pub struct MeshletFoliage<'a> {
    /// The crown's surface, closed, with leaves on both sides of it. It is simplified as any mesh.
    pub shell: &'a Mesh,
    /// The errors between which the shell comes in, pixel by pixel.
    pub shell_in: [f32; 2],
    /// What an error of the shell counts for, on top of the one it comes in at: so many times
    /// itself, and so many times its square. Little while leaves cover it, more once its outline is
    /// all there is of the crown's.
    pub shell_error: [f32; 2],
    /// How far the shell and the core are simplified to begin with.
    pub shell_simplify: f32,
    pub core_simplify: f32,
    /// What is seen between the leaves while the shell is not there.
    pub core: &'a Mesh,
    /// The error from which the core is gone: where the shell is whole, or later if some of the core
    /// shows outside it.
    pub core_until: f32,
    /// The core's coarser levels, nearest first: the error each comes in at, and how far it is
    /// simplified. (It is seen between the leaves: more may be wrong with it than with what is seen)
    pub core_coarser: &'a [[f32; 2]],
    /// What casts the crown's shade, where the core lies too deep in it to do so: a closed surface not
    /// far under the leaves. Shadow maps draw it, from the nearest until the shell is whole, so that
    /// the shade is the same whichever leaves are still there; no other view does.
    pub shade: Option<&'a Mesh>,
    /// The leaves' levels of detail, the finest first, each with all the leaves in the same order.
    /// The last is the one that is thinned: every piece of it (a leaf, or part of one) is four
    /// points and two triangles, the first point the one it shrinks into.
    pub levels: &'a [MeshletLeafLevel],
    /// Where each run of neighbouring leaves ends. A run loses its leaves from the end: first
    /// should go those the shell hides.
    pub patches: &'a [u32],
    /// The errors between which the leaves go, one after the other ([`foliage_share`],
    /// [`loose_foliage_share`]).
    pub thin: [f32; 2],
    /// Those left stay as large as they are. Otherwise they grow as the others go, up to four times
    /// their size, so that a crown of loose leaves keeps its grain and stays covered; but where leaves
    /// stand along an outline, as a palm's leaflets on their frond, they grow out of it.
    pub keep_size: bool,
}

/// A level of detail of a [`MeshletFoliage`]'s leaves.
#[derive(Clone, Debug)]
pub struct MeshletLeafLevel {
    /// The points of a leaf, and its triangles.
    pub points: usize,
    pub triangles: Vec<[u32; 3]>,
    /// Position, normal and texture coordinates of every leaf's points.
    pub vertices: Vec<[f32; 8]>,
    /// The error from which the next level is drawn (the last one's: see
    /// [`MeshletFoliage::thin`]).
    pub until: f32,
}

/// Pieces of foliage in a cluster that is thinned.
const PIECES_PER_MESHLET: usize = 64;
/// How many times the clusters of thinned foliage are halved: each time half its pieces are gone, a
/// run's clusters are merged two by two, so that a cluster never has many pieces it does not draw.
const THINNED_LEVELS: usize = 4;
/// The share of a run's pieces drawn in full while nothing is thinned: the last three in ten of
/// those drawn are on their way out (`meshlet_piece_scale` in `bindings.wesl`).
const FOLIAGE_WHOLE: f32 = 1.0 / 0.7;

/// The share left once those are gone that the shell hides, and how far between the two errors
/// that is.
const FOLIAGE_SEEN: f32 = 0.5;
const FOLIAGE_HIDDEN: f32 = 0.167;

/// The share of a run's leaves still drawn (over [`FOLIAGE_WHOLE`] all of them, in full) where
/// `error` is tolerated: without those the shell hides as soon as it is there, then as many to a
/// pixel as by then, then fewer, none from `thin[1]` on. (`foliage_share` in `cull_shared.wesl`)
pub(crate) fn foliage_share(error: f32, thin: [f32; 2]) -> f32 {
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let t = (error - thin[0]) / (thin[1] - thin[0]);
    if t < FOLIAGE_HIDDEN {
        return FOLIAGE_WHOLE + (FOLIAGE_SEEN - FOLIAGE_WHOLE) * smooth(t / FOLIAGE_HIDDEN);
    }
    let near = (thin[0] + FOLIAGE_HIDDEN * (thin[1] - thin[0])) / error;
    FOLIAGE_SEEN * near * near * (1.0 - smooth((t - 0.45) / 0.55))
}

/// The same for leaves that grow as the others go ([`MeshletFoliage::keep_size`] false): as many to
/// a pixel from `thin[0]` on, each as large on the screen as there, so that together they cover what
/// all of them did, until they are [`LOOSE_LEAF_GROWTH`] times as large as they were; then those, going from half way to
/// `thin[1]`, where none is left. The shell is to be whole by then: until it comes the crown is leaves
/// and what is seen between them, its outline theirs. (`loose_foliage_share` in `cull_shared.wesl`)
pub(crate) fn loose_foliage_share(error: f32, thin: [f32; 2]) -> f32 {
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let times = error / thin[0];
    if times < 1.2 {
        return FOLIAGE_WHOLE + (1.0 - FOLIAGE_WHOLE) * smooth((times - 1.0) / 0.2);
    }
    let t = (error - thin[0]) / (thin[1] - thin[0]);
    (1.44 / (times * times)).max(1.0 / LOOSE_LEAF_GROWTH.powi(2)) * (1.0 - smooth((t - 0.5) / 0.5))
}

/// How many times as large as it is a leaf is drawn at most, once the others have gone.
const LOOSE_LEAF_GROWTH: f32 = 4.0;

/// The error at which that share is left.
fn foliage_share_error(share: f32, thin: [f32; 2], of: fn(f32, [f32; 2]) -> f32) -> f32 {
    let (mut low, mut high) = (thin[0], thin[1]);
    for _ in 0..40 {
        let middle = (low + high) * 0.5;
        if of(middle, thin) > share {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

/// [`fade_code`]'s kind for what only shadow maps draw ([`MeshletFoliage::shade`]), with no errors
/// beside it. With errors it is a level of detail of single leaves ([`level_fade_code`]).
const MESHLET_FADE_SHADE: u32 = 7;

/// A level of a foliage's leaves begins to come in over the one before it at this share of the error it
/// takes over at, and is whole there, the other leaving the pixels it takes. Changed at once, a whole
/// clump of leaves was a little lighter or darker from one frame to the next.
/// (`MESHLET_LEAF_LEVELS_MEET` in `bindings.wesl`)
const LEAF_LEVELS_MEET: f32 = 0.8;

/// How a cluster comes and goes, for `MeshletAabbErrorOffset::child_offset`, which clusters have no
/// other use for: 0 not at all; else what it does in the top three bits (1: comes in pixel by
/// pixel; 2 and more: is thinned, and holds the first half, quarter... of its run's pieces), and
/// the two errors it does it between, in 2048ths.
fn fade_code(kind: u32, between: [f32; 2]) -> u32 {
    let fixed = |v: f32, bits: u32| ((v * 2048.0).round() as u32).clamp(1, (1 << bits) - 1);
    (kind << 29) | (fixed(between[0], 14) << 15) | fixed(between[1], 15)
}

/// The same for a level of detail of single leaves, drawn from the error `from` to the error `until`.
fn level_fade_code(from: f32, until: f32) -> u32 {
    fade_code(MESHLET_FADE_SHADE, [from, until])
}

/// The same for a cluster whose pieces keep their size ([`MeshletFoliage::keep_size`]), that holds
/// the first `1 / (1 << halvings)` of its run's: the kind is 6, the next two bits are for that.
fn kept_fade_code(halvings: u32, between: [f32; 2]) -> u32 {
    let fixed = |v: f32, bits: u32| ((v * 2048.0).round() as u32).clamp(1, (1 << bits) - 1);
    (6 << 29) | (halvings << 27) | (fixed(between[0], 12) << 15) | fixed(between[1], 15)
}

impl MeshletMesh {
    /// [`Self::from_mesh_with`], with the default settings.
    pub fn from_mesh(
        mesh: &Mesh,
        vertex_position_quantization_factor: u8,
    ) -> Result<Self, MeshToMeshletMeshConversionError> {
        Self::from_mesh_with(
            mesh,
            vertex_position_quantization_factor,
            MeshletBuildSettings::default(),
        )
    }

    /// Process a [`Mesh`] to generate a [`MeshletMesh`].
    ///
    /// This process is very slow, and should be done ahead of time, and not at runtime.
    ///
    /// # Requirements
    ///
    /// This function requires the `meshlet_processor` cargo feature.
    ///
    /// The input mesh must:
    /// 1. Use [`PrimitiveTopology::TriangleList`]
    /// 2. Use indices
    /// 3. Have the exact following set of vertex attributes: `{POSITION, NORMAL, UV_0}` (tangents can be used in material shaders, but are calculated at runtime and are not stored in the mesh)
    ///
    /// # Vertex precision
    ///
    /// `vertex_position_quantization_factor` is the amount of precision to use when quantizing vertex positions.
    ///
    /// Vertices are snapped to the nearest (1/2^x)th of a centimeter, where x = `vertex_position_quantization_factor`.
    /// E.g. if x = 4, then vertices are snapped to the nearest 1/2^4 = 1/16th of a centimeter.
    ///
    /// Use [`MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR`] as a default, adjusting lower to save memory and disk space, and higher to prevent artifacts if needed.
    ///
    /// To ensure that two different meshes do not have cracks between them when placed directly next to each other:
    ///   * Use the same quantization factor when converting each mesh to a meshlet mesh
    ///   * Ensure that their [`bevy_transform::components::Transform::translation`]s are a multiple of 1/2^x centimeters (note that translations are in meters)
    ///   * Ensure that their [`bevy_transform::components::Transform::scale`]s are the same
    ///   * Ensure that their [`bevy_transform::components::Transform::rotation`]s are a multiple of 90 degrees
    pub fn from_mesh_with(
        mesh: &Mesh,
        vertex_position_quantization_factor: u8,
        settings: MeshletBuildSettings,
    ) -> Result<Self, MeshToMeshletMeshConversionError> {
        Self::from_mesh_with_proxy(mesh, None, vertex_position_quantization_factor, settings)
    }

    /// [`Self::from_mesh_with`], the mesh giving way to a [`MeshletProxy`] from a distance on.
    ///
    /// The last levels of detail the mesh has before that become one group of the hierarchy, whose
    /// simplification is the stand-in: each instance changes over as a whole, with the rest of its
    /// levels of detail chosen as ever, in shadow maps as on the screen.
    pub fn from_mesh_with_proxy(
        mesh: &Mesh,
        proxy: Option<MeshletProxy>,
        vertex_position_quantization_factor: u8,
        settings: MeshletBuildSettings,
    ) -> Result<Self, MeshToMeshletMeshConversionError> {
        Self::build(mesh, proxy, None, vertex_position_quantization_factor, settings)
    }

    /// A plant's foliage, from a few leaves in front of the camera to a crown a few pixels across,
    /// changing by nothing the eye can tell at any distance in between.
    ///
    /// Near by its leaves are drawn, each in fewer triangles as it gets smaller on the screen. Once
    /// they are a few pixels long the crown's closed surface has come in behind them, and they go
    /// one after the other, each shrinking into its stem while those left grow to the same size on
    /// the screen: no cluster's leaves are ever exchanged for others. The surface is all there is
    /// left from where a leaf is about a pixel long.
    pub fn from_foliage(
        foliage: &MeshletFoliage,
        vertex_position_quantization_factor: u8,
    ) -> Result<Self, MeshToMeshletMeshConversionError> {
        Self::build(
            foliage.shell,
            None,
            Some(foliage),
            vertex_position_quantization_factor,
            MeshletBuildSettings::default(),
        )
    }

    fn build(
        mesh: &Mesh,
        mut proxy: Option<MeshletProxy>,
        foliage: Option<&MeshletFoliage>,
        vertex_position_quantization_factor: u8,
        mut settings: MeshletBuildSettings,
    ) -> Result<Self, MeshToMeshletMeshConversionError> {
        let s = debug_span!("build meshlet mesh");
        let _e = s.enter();

        // Validate mesh format
        let mut indices = validate_input_mesh(mesh)?;

        // Get meshlet vertices
        // The buffer grows while building, as voxel levels of detail add vertices of their own.
        let mut vertex_buffer = mesh.create_packed_vertex_buffer_data();
        let vertex_stride = mesh.get_vertex_size() as usize;
        assert_eq!(vertex_stride, VOXEL_VERTEX_STRIDE);

        let (mut position_only_vertex_remap, mut meshlets, mut cull_data) = {
            let vertices = VertexDataAdapter::new(&vertex_buffer, vertex_stride, 0).unwrap();

            // Generate a position-only vertex buffer for determining triangle/meshlet connectivity
            let position_only_vertex_remap = generate_position_remap(&vertices);

            if let Some(foliage) = foliage.filter(|foliage| foliage.shell_simplify > 0.0) {
                indices = Cow::Owned(simplify_with_attributes_and_locks(
                    &indices,
                    &vertices,
                    bytemuck::cast_slice(&vertex_buffer[12..16]),
                    &[PROXY_NORMAL_WEIGHT; 3],
                    vertex_stride,
                    &vec![false; vertex_buffer.len() / vertex_stride],
                    0,
                    foliage.shell_simplify,
                    SimplifyOptions::Sparse | SimplifyOptions::ErrorAbsolute,
                    None,
                ));
            }

            // Split the mesh into an initial list of meshlets (LOD 0)
            let (meshlets, mut cull_data) =
                compute_meshlets(&indices, &vertices, &position_only_vertex_remap, None);
            // (a crown's surface has the error it comes in at)
            if let Some(foliage) = foliage {
                for cull_data in &mut cull_data {
                    cull_data.error = foliage.shell_in[0];
                }
            }
            (position_only_vertex_remap, meshlets, cull_data)
        };

        let mut vertex_locks = vec![false; vertex_buffer.len() / vertex_stride];
        // Whether each meshlet is made of voxel proxy triangles instead of source triangles.
        let mut is_voxel_meshlet = vec![false; meshlets.len()];
        // Fraction of the original surface area each meshlet still has after simplification.
        let mut meshlet_area_kept = vec![1.0f32; meshlets.len()];

        // Build further LODs
        let mut bvh = BvhBuilder::default();
        let mut all_groups = Vec::new();
        let mut simplification_queue: Vec<_> = (0..meshlets.len() as u32).collect();
        // The largest error a group may take on at the level being built. Unlimited for the
        // first level, which has no earlier one to compare with.
        let mut error_budget = f32::INFINITY;
        let mut stuck: Vec<TempMeshletGroup> = Vec::new();
        // While the mesh's own levels are built: the error they stop at. Then the error its
        // stand-in started with.
        let mut error_limit = proxy.map_or(f32::INFINITY, |proxy| proxy.mesh_error);
        let mut base_error = foliage.map(|foliage| foliage.shell_in[0]);
        // (a stand-in's errors count for more or less than themselves: so many times, and so many
        // times their square)
        let counts = foliage.map_or([proxy.map_or(1.0, |proxy| proxy.error_scale), 0.0], |foliage| {
            foliage.shell_error
        });
        let counted = |error: f32| error * (counts[0] + counts[1] * error);
        let uncounted = |counted: f32| {
            if counts[1] == 0.0 {
                counted / counts[0]
            } else {
                let half = counts[0] * 0.5;
                ((half * half + counts[1] * counted.max(0.0)).sqrt() - half) / counts[1]
            }
        };
        while !simplification_queue.is_empty() || proxy.is_some() {
            // The mesh is as coarse as it may get: its stand-in takes over
            if simplification_queue.is_empty()
                && let Some(proxy) = proxy.take()
            {
                let proxy_indices = validate_input_mesh(proxy.mesh)?;
                let first_vertex = (vertex_buffer.len() / vertex_stride) as u32;
                let proxy_vertices = proxy.mesh.create_packed_vertex_buffer_data();
                assert_eq!(proxy.mesh.get_vertex_size() as usize, vertex_stride);
                {
                    let vertices = VertexDataAdapter::new(&proxy_vertices, vertex_stride, 0).unwrap();
                    position_only_vertex_remap.extend(
                        generate_position_remap(&vertices)
                            .into_iter()
                            .map(|vertex| vertex + first_vertex),
                    );
                }
                vertex_buffer.extend_from_slice(&proxy_vertices);
                vertex_locks.resize(vertex_buffer.len() / vertex_stride, false);
                let vertices = VertexDataAdapter::new(&vertex_buffer, vertex_stride, 0).unwrap();
                let mut indices: Vec<u32> =
                    proxy_indices.iter().map(|&vertex| vertex + first_vertex).collect();
                if proxy.simplify > 0.0 {
                    indices = simplify_with_attributes_and_locks(
                        &indices,
                        &vertices,
                        bytemuck::cast_slice(&vertex_buffer[12..16]),
                        &[PROXY_NORMAL_WEIGHT; 3],
                        vertex_stride,
                        &vertex_locks,
                        0,
                        proxy.simplify,
                        SimplifyOptions::Sparse | SimplifyOptions::ErrorAbsolute,
                        None,
                    );
                }

                // One sphere and one error for all that is left of the mesh, and for the stand-in
                let mut error = proxy.error;
                let mut bounds = empty_sphere();
                for group in &stuck {
                    for &id in &group.meshlets {
                        error = error.max(cull_data[id as usize].error);
                        bounds = merge_spheres(bounds, cull_data[id as usize].lod_group_sphere);
                    }
                }
                for group in &mut stuck {
                    group.lod_bounds = bounds;
                    group.parent_error = error;
                }
                let first_group = all_groups.len() as u32;
                all_groups.append(&mut stuck);
                bvh.add_lod(first_group, &all_groups);

                let (new_meshlets, new_cull_data) = compute_meshlets(
                    &indices,
                    &vertices,
                    &position_only_vertex_remap,
                    Some((bounds, error)),
                );
                let start = meshlets.len();
                merge_meshlets(&mut meshlets, new_meshlets);
                cull_data.extend(new_cull_data);
                is_voxel_meshlet.resize(meshlets.len(), false);
                meshlet_area_kept.resize(meshlets.len(), 1.0);
                simplification_queue.extend(start as u32..meshlets.len() as u32);
                error_limit = f32::INFINITY;
                error_budget = f32::INFINITY;
                base_error = Some(error);
                settings = MeshletBuildSettings::default();
            }

            let s = debug_span!("simplify lod", meshlets = simplification_queue.len());
            let _e = s.enter();

            let vertices = VertexDataAdapter::new(&vertex_buffer, vertex_stride, 0).unwrap();
            let vertex_normals = bytemuck::cast_slice(&vertex_buffer[12..16]);

            // For each meshlet build a list of connected meshlets (meshlets that share a vertex)
            let mut connected_meshlets_per_meshlet = find_connected_meshlets(
                &simplification_queue,
                &meshlets,
                &position_only_vertex_remap,
            );
            // Loose pieces (leaves, twigs, voxel proxies) share no vertices, so tie them to
            // their nearest neighbours to get groups that are compact in space.
            connect_isolated_meshlets(
                &mut connected_meshlets_per_meshlet,
                &simplification_queue,
                &cull_data,
            );

            // Group meshlets into roughly groups of size TARGET_MESHLETS_PER_GROUP,
            // grouping meshlets with a high number of shared vertices
            let groups = group_meshlets(
                &simplification_queue,
                &cull_data,
                &connected_meshlets_per_meshlet,
            );
            simplification_queue.clear();

            // Lock borders between groups to prevent cracks when simplifying
            lock_group_borders(
                &mut vertex_locks,
                &groups,
                &meshlets,
                &position_only_vertex_remap,
            );

            let simplified = groups.par_chunk_map(AsyncComputeTaskPool::get(), 1, |_, groups| {
                let mut group = groups[0].clone();

                // If the group only has a single meshlet we can't simplify it
                if group.meshlets.len() == 1 {
                    return GroupResult::Stuck(group, false);
                }

                // Replace the group with voxel proxies: used when it already holds proxies,
                // when triangle simplification below gives up, or when it does worse.
                let use_voxels = |mut group: TempMeshletGroup, voxels: VoxelizedGroup| {
                    let mut group_error = voxels.error;
                    for &id in group.meshlets.iter() {
                        group_error = group_error.max(cull_data[id as usize].error);
                    }
                    if group_error > error_limit {
                        return GroupResult::Stuck(group, false);
                    }
                    group.parent_error = group_error;
                    GroupResult::Voxelized(group, voxels.vertices)
                };
                if group
                    .meshlets
                    .iter()
                    .any(|&id| is_voxel_meshlet[id as usize])
                {
                    let voxels = voxelize_meshlet_group(&group, &meshlets, &vertex_buffer, settings);
                    return use_voxels(group, voxels);
                }

                let s = debug_span!("simplify group", meshlets = group.meshlets.len());
                let _e = s.enter();

                // Voxels suit geometry that is loose (leaves) or thin (twigs and branches
                // narrower than a voxel). A continuous surface wider than its voxels must stay
                // triangles, or it would open up into holes.
                let voxels = voxelize_meshlet_group(&group, &meshlets, &vertex_buffer, settings);
                let loose = group_is_loose(&group, &meshlets, &position_only_vertex_remap);
                // Loose geometry has no better form than voxels, whatever their error. Thin
                // geometry does, so its voxels must respect the level's error budget.
                // (a stand-in is a closed surface already, down to its last few triangles)
                let voxels_fit = base_error.is_none()
                    && !settings.no_voxels
                    && (loose
                        || (voxels.thin_fraction >= VOXEL_MIN_THIN_FRACTION
                            && voxels.error <= error_budget));

                // Simplify the group to ~50% triangle count
                let Some((simplified_group_indices, mut group_error)) = simplify_meshlet_group(
                    &group,
                    &meshlets,
                    &vertices,
                    vertex_normals,
                    vertex_stride,
                    &vertex_locks,
                    settings.drop_small_pieces,
                    if base_error.is_some() { PROXY_NORMAL_WEIGHT } else { 0.5 },
                ) else {
                    // Couldn't simplify the group enough
                    if voxels_fit {
                        return use_voxels(group, voxels);
                    }
                    return GroupResult::Stuck(group, false);
                };

                // Such geometry can simplify, but twigs only do with a large error, and
                // leaves by shrinking, level after level, until the canopy thins out and its
                // shadow fades. Take voxels when they stay closer to the original, or when too
                // much area has gone: voxels keep it.
                let area_kept = group
                    .meshlets
                    .iter()
                    .map(|&id| meshlet_area_kept[id as usize])
                    .sum::<f32>()
                    / group.meshlets.len() as f32
                    * triangles_area(&simplified_group_indices, &vertex_buffer)
                    / voxels.source_area.max(f32::MIN_POSITIVE);
                // (the area of small pieces may go)
                let thinned = !settings.drop_small_pieces && area_kept < LOOSE_GROUP_MIN_AREA_KEPT;
                if voxels_fit && (voxels.error < group_error || thinned) {
                    return use_voxels(group, voxels);
                }

                // The simplifier always reaches its target, and where a group is boxed in by
                // locked borders it gets there with a collapse far worse than its peers'. A
                // group's error is passed on to every coarser level built from it, so one such
                // group would hold a whole branch of the hierarchy at full detail until that
                // error is tolerable. Leave the group as it is instead and retry it at a coarser
                // level, where its neighbours differ and such an error is ordinary.
                if group_error > error_budget {
                    return GroupResult::Stuck(group, true);
                }
                // (a stand-in's errors come on top of what it is taken for)
                if let Some(base_error) = base_error {
                    group_error = base_error + counted(group_error);
                }

                // Force the group error to be atleast as large as all of its constituent meshlet's
                // individual errors.
                for &id in group.meshlets.iter() {
                    group_error = group_error.max(cull_data[id as usize].error);
                }
                if group_error > error_limit {
                    return GroupResult::Stuck(group, false);
                }
                group.parent_error = group_error;

                // Build new meshlets using the simplified group
                let new_meshlets = compute_meshlets(
                    &simplified_group_indices,
                    &vertices,
                    &position_only_vertex_remap,
                    Some((group.lod_bounds, group.parent_error)),
                );

                GroupResult::Simplified(group, new_meshlets, area_kept)
            });
            drop(vertices);

            // Voxel proxies bring their own vertices: add them to the vertex buffer, then
            // cut each group's proxies into meshlets.
            let mut voxel_groups = Vec::new();
            let simplified: Vec<_> = simplified
                .into_iter()
                .filter_map(|result| match result {
                    GroupResult::Voxelized(group, proxy_vertices) => {
                        let first_vertex = (vertex_buffer.len() / vertex_stride) as u32;
                        let vertex_count = proxy_vertices.len() as u32;
                        vertex_buffer.extend_from_slice(bytemuck::cast_slice(&proxy_vertices));
                        position_only_vertex_remap
                            .extend(first_vertex..first_vertex + vertex_count);
                        voxel_groups.push((group, first_vertex, vertex_count));
                        None
                    }
                    other => Some(other),
                })
                .collect();
            vertex_locks.resize(vertex_buffer.len() / vertex_stride, false);
            let vertices = VertexDataAdapter::new(&vertex_buffer, vertex_stride, 0).unwrap();
            let voxelized =
                voxel_groups.par_chunk_map(AsyncComputeTaskPool::get(), 1, |_, groups| {
                    let (group, first_vertex, vertex_count) = groups[0].clone();
                    let new_meshlets = compute_voxel_meshlets(
                        first_vertex,
                        vertex_count,
                        &vertices,
                        (group.lod_bounds, group.parent_error),
                    );
                    (group, new_meshlets)
                });
            drop(vertices);

            let first_group = all_groups.len() as u32;
            let mut passed_tris = 0;
            let mut stuck_tris = 0;
            let mut over_budget_groups = 0;
            let passed = simplified
                .into_iter()
                .filter_map(|result| match result {
                    GroupResult::Simplified(group, new_meshlets, area_kept) => {
                        Some((group, new_meshlets, Some(area_kept)))
                    }
                    GroupResult::Stuck(group, over_budget) => {
                        stuck_tris +=
                            triangles_in_meshlets(&meshlets, group.meshlets.iter().copied());
                        over_budget_groups += u32::from(over_budget);
                        stuck.push(group);
                        None
                    }
                    GroupResult::Voxelized(..) => unreachable!(),
                })
                .chain(
                    voxelized
                        .into_iter()
                        .map(|(group, new_meshlets)| (group, new_meshlets, None)),
                )
                .collect::<Vec<_>>();
            let mut level = LevelStats::default();
            for (group, (new_meshlets, new_cull_data), simplified_area_kept) in passed {
                level.add(
                    simplified_area_kept.is_none(),
                    triangles_in_meshlets(&meshlets, group.meshlets.iter().copied()),
                    new_meshlets.triangles.len() as u32 / 3,
                    group.parent_error,
                );
                let start = meshlets.len();
                merge_meshlets(&mut meshlets, new_meshlets);
                cull_data.extend(new_cull_data);
                let end = meshlets.len();
                is_voxel_meshlet.resize(end, simplified_area_kept.is_none());
                meshlet_area_kept.resize(end, simplified_area_kept.unwrap_or(1.0));
                let new_meshlet_ids = start as u32..end as u32;

                passed_tris += triangles_in_meshlets(&meshlets, new_meshlet_ids.clone());
                simplification_queue.extend(new_meshlet_ids);
                all_groups.push(group);
            }

            // If we have enough triangles that passed, we can retry simplifying the stuck
            // meshlets. Those held back by the error budget are always retried: the budget
            // has grown.
            if passed_tris > stuck_tris / 3 || over_budget_groups > 0 {
                simplification_queue.extend(stuck.drain(..).flat_map(|group| group.meshlets));
            }

            bvh.add_lod(first_group, &all_groups);
            debug!(
                "meshlet level of detail built: {level:?}, {stuck_tris} triangles stuck, \
                {over_budget_groups} groups over the error budget of {error_budget}"
            );

            // The next level may be a few times worse than this one typically was, and the
            // budget always grows, so that every group gets through in the end.
            let mut errors: Vec<f32> = all_groups[first_group as usize..]
                .iter()
                .map(|group| {
                    base_error.map_or(group.parent_error, |base| uncounted(group.parent_error - base))
                })
                .collect();
            errors.sort_unstable_by(f32::total_cmp);
            let typical = errors.get(errors.len() / 2).copied().unwrap_or(0.0);
            error_budget = if error_budget.is_finite() {
                (typical * ERROR_BUDGET_PER_LEVEL).max(error_budget * 2.0)
            } else {
                typical * ERROR_BUDGET_PER_LEVEL
            };
        }

        // If there's any stuck meshlets left, add another LOD level with only them
        if !stuck.is_empty() {
            let first_group = all_groups.len() as u32;
            all_groups.extend(stuck);
            bvh.add_lod(first_group, &all_groups);
        }

        if let Some(foliage) = foliage {
            // All of the above was the shell
            for cull_data in &mut cull_data {
                cull_data.fade = fade_code(1, foliage.shell_in);
            }
            add_core(
                foliage,
                &mut vertex_buffer,
                &mut position_only_vertex_remap,
                &mut meshlets,
                &mut cull_data,
                &mut all_groups,
                &mut bvh,
            )?;
            if let Some(shade) = foliage.shade {
                // (its own core, of one level)
                add_core(
                    &MeshletFoliage { core: shade, core_coarser: &[], ..*foliage },
                    &mut vertex_buffer,
                    &mut position_only_vertex_remap,
                    &mut meshlets,
                    &mut cull_data,
                    &mut all_groups,
                    &mut bvh,
                )?;
            }
            add_leaves(
                foliage,
                &mut vertex_buffer,
                &mut meshlets,
                &mut cull_data,
                &mut all_groups,
                &mut bvh,
            );
        }

        let (bvh, aabb, depth) = bvh.build(&mut meshlets, all_groups, &mut cull_data);

        // Copy vertex attributes per meshlet and compress
        let mut vertex_positions = BitVec::<u32, Lsb0>::new();
        let mut vertex_normals = Vec::new();
        let mut vertex_uvs = Vec::new();
        let mut bevy_meshlets = Vec::with_capacity(meshlets.len());
        for (i, meshlet) in meshlets.meshlets.iter().enumerate() {
            build_and_compress_per_meshlet_vertex_data(
                meshlet,
                meshlets.get(i).vertices,
                &vertex_buffer,
                vertex_stride,
                &mut vertex_positions,
                &mut vertex_normals,
                &mut vertex_uvs,
                &mut bevy_meshlets,
                vertex_position_quantization_factor,
            );
        }
        vertex_positions.set_uninitialized(false);

        Ok(Self {
            vertex_positions: vertex_positions.into_vec().into(),
            vertex_normals: vertex_normals.into(),
            vertex_uvs: vertex_uvs.into(),
            indices: meshlets.triangles.into(),
            bvh: bvh.into(),
            meshlets: bevy_meshlets.into(),
            meshlet_cull_data: cull_data
                .into_iter()
                .map(|cull_data| MeshletCullData {
                    aabb: aabb_to_meshlet(cull_data.aabb, cull_data.error, cull_data.fade),
                    lod_group_sphere: sphere_to_meshlet(cull_data.lod_group_sphere),
                })
                .collect(),
            aabb,
            bvh_depth: depth,
        })
    }
}

fn validate_input_mesh(mesh: &Mesh) -> Result<Cow<'_, [u32]>, MeshToMeshletMeshConversionError> {
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return Err(MeshToMeshletMeshConversionError::WrongMeshPrimitiveTopology);
    }

    let required_attributes = [
        Mesh::ATTRIBUTE_POSITION,
        Mesh::ATTRIBUTE_NORMAL,
        Mesh::ATTRIBUTE_UV_0,
    ];
    if mesh
        .attributes()
        .map(|(attribute, _)| (attribute.id, attribute.format))
        .ne(required_attributes
            .iter()
            .map(|attribute| (attribute.id, attribute.format)))
    {
        return Err(
            MeshToMeshletMeshConversionError::WrongMeshVertexAttributes {
                required: required_attributes,
                provided: mesh.attributes().map(|(attribute, _)| *attribute).collect(),
            },
        );
    }

    match mesh.indices() {
        Some(Indices::U32(indices)) => Ok(Cow::Borrowed(indices.as_slice())),
        Some(Indices::U16(indices)) => Ok(indices.iter().map(|i| *i as u32).collect()),
        _ => Err(MeshToMeshletMeshConversionError::MeshMissingIndices),
    }
}

/// Adds a foliage's core: one level of detail, gone once the shell is there for good.
fn add_core(
    foliage: &MeshletFoliage,
    vertex_buffer: &mut Vec<u8>,
    position_only_vertex_remap: &mut Vec<u32>,
    meshlets: &mut Meshlets,
    cull_data: &mut Vec<TempMeshletCullData>,
    all_groups: &mut Vec<TempMeshletGroup>,
    bvh: &mut BvhBuilder,
) -> Result<(), MeshToMeshletMeshConversionError> {
    let first_vertex = (vertex_buffer.len() / VOXEL_VERTEX_STRIDE) as u32;
    let core = foliage.core.create_packed_vertex_buffer_data();
    let whole = validate_input_mesh(foliage.core)?.into_owned();
    position_only_vertex_remap.extend(
        generate_position_remap(&VertexDataAdapter::new(&core, VOXEL_VERTEX_STRIDE, 0).unwrap())
            .into_iter()
            .map(|vertex| vertex + first_vertex),
    );
    vertex_buffer.extend_from_slice(&core);
    // (a group is judged by its own sphere, and the shell over it by others: some way past
    // where the shell is whole)
    let until = foliage.core_until.max(foliage.shell_in[1] * 1.25);
    // (with levels to it, all of it by one sphere, so that each takes over from the one before it
    // everywhere at once)
    let all = {
        let points = core
            .chunks_exact(VOXEL_VERTEX_STRIDE)
            .map(|vertex| Vec3A::from_array(*bytemuck::from_bytes::<[f32; 3]>(&vertex[..12])));
        let aabb = Aabb3d::from_point_cloud(Isometry3d::IDENTITY, points);
        BoundingSphere::new(aabb.center(), aabb.half_size().length())
    };
    let levels: Vec<[f32; 2]> = core::iter::once([0.0, foliage.core_simplify])
        .chain(foliage.core_coarser.iter().copied())
        .collect();
    for (k, &[from, simplify]) in levels.iter().enumerate() {
        let mut indices = whole.clone();
        if simplify > 0.0 {
            indices = simplify_with_attributes_and_locks(
                &indices,
                &VertexDataAdapter::new(&core, VOXEL_VERTEX_STRIDE, 0).unwrap(),
                bytemuck::cast_slice(&core[12..16]),
                &[PROXY_NORMAL_WEIGHT; 3],
                VOXEL_VERTEX_STRIDE,
                &vec![false; core.len() / VOXEL_VERTEX_STRIDE],
                0,
                simplify,
                SimplifyOptions::ErrorAbsolute,
                None,
            );
        }
        if indices.is_empty() {
            break;
        }
        for vertex in &mut indices {
            *vertex += first_vertex;
        }
        let vertices = VertexDataAdapter::new(vertex_buffer, VOXEL_VERTEX_STRIDE, 0).unwrap();
        let (new_meshlets, mut new_cull_data) = compute_meshlets(
            &indices,
            &vertices,
            position_only_vertex_remap,
            (levels.len() > 1).then_some((all, from)),
        );
        // (each comes in pixel by pixel over the one before it, which stays until it is whole: changed
        // at once, the shade of a whole crown jumped. The first is there from the start, and marked as
        // the others are, for a crown's surface: in a shadow map they are all as far from the light)
        for cull_data in &mut new_cull_data {
            cull_data.fade = match (levels.len(), k) {
                (1, _) if foliage.shade.is_some_and(|shade| core::ptr::eq(shade, foliage.core)) => {
                    MESHLET_FADE_SHADE << 29
                }
                (1, _) => 0,
                (_, 0) => fade_code(1, [0.0005, 0.001]),
                _ => fade_code(1, [from, from * CORE_LEVELS_MEET]),
            };
        }
        let first = meshlets.len() as u32;
        merge_meshlets(meshlets, new_meshlets);
        cull_data.extend(new_cull_data);
        let queue: Vec<u32> = (first..meshlets.len() as u32).collect();
        let connected = find_connected_meshlets(&queue, meshlets, position_only_vertex_remap);
        let first_group = all_groups.len() as u32;
        for mut group in group_meshlets(&queue, cull_data, &connected) {
            if group.meshlets.is_empty() {
                continue;
            }
            if levels.len() > 1 {
                group.lod_bounds = all;
            }
            group.parent_error =
                levels.get(k + 1).map_or(until, |next| (next[0] * CORE_LEVELS_MEET).min(until));
            all_groups.push(group);
        }
        bvh.add_lod(first_group, all_groups);
    }
    Ok(())
}

/// How many times the error a level of a core comes in at that is by which it is whole.
const CORE_LEVELS_MEET: f32 = 1.6;

/// Parts `leaves` into `parts` lots of neighbours, as many to each.
fn neighbours(leaves: &mut [usize], at: &dyn Fn(usize) -> Vec3A, parts: usize, out: &mut Vec<Vec<usize>>) {
    if parts <= 1 {
        out.push(leaves.to_vec());
        return;
    }
    let (mut low, mut high) = (Vec3A::INFINITY, Vec3A::NEG_INFINITY);
    for &leaf in leaves.iter() {
        low = low.min(at(leaf));
        high = high.max(at(leaf));
    }
    let wide = high - low;
    let axis = (0..3).max_by(|&a, &b| wide[a].total_cmp(&wide[b])).unwrap();
    leaves.sort_by(|&a, &b| at(a)[axis].total_cmp(&at(b)[axis]));
    let left = parts / 2;
    let cut = (leaves.len() * left).div_ceil(parts);
    let (a, b) = leaves.split_at_mut(cut);
    neighbours(a, at, left, out);
    neighbours(b, at, parts - left, out);
}

/// Adds a foliage's leaves. A run of leaves has one sphere for all its levels, so that each takes
/// over from the one before it for the whole run at once, at the same share of leaves drawn.
fn add_leaves(
    foliage: &MeshletFoliage,
    vertex_buffer: &mut Vec<u8>,
    meshlets: &mut Meshlets,
    cull_data: &mut Vec<TempMeshletCullData>,
    all_groups: &mut Vec<TempMeshletGroup>,
    bvh: &mut BvhBuilder,
) {
    let first_vertices: Vec<u32> = foliage
        .levels
        .iter()
        .map(|level| {
            let first = (vertex_buffer.len() / VOXEL_VERTEX_STRIDE) as u32;
            vertex_buffer.extend_from_slice(bytemuck::cast_slice(&level.vertices));
            first
        })
        .collect();
    let position = |vertex: &[f32; 8]| Vec3A::new(vertex[0], vertex[1], vertex[2]);
    let finest = &foliage.levels[0];
    let runs: Vec<Range<usize>> = (0..foliage.patches.len())
        .map(|i| {
            let start = if i == 0 { 0 } else { foliage.patches[i - 1] as usize };
            start..foliage.patches[i] as usize
        })
        .filter(|run| !run.is_empty())
        .collect();
    let spheres: Vec<BoundingSphere> = runs
        .iter()
        .map(|run| {
            let points = &finest.vertices[run.start * finest.points..run.end * finest.points];
            let aabb = Aabb3d::from_point_cloud(Isometry3d::IDENTITY, points.iter().map(position));
            let center = aabb.center();
            let radius = points
                .iter()
                .map(|point| position(point).distance(center))
                .fold(0.0, f32::max);
            BoundingSphere::new(center, radius)
        })
        .collect();

    let last = foliage.levels.len() - 1;
    let mut from = 0.0;
    for step in 0..last + THINNED_LEVELS {
        let index = step.min(last);
        let level = &foliage.levels[index];
        // A thinned level holds the first half, quarter... of each run's pieces
        let halvings = step - index;
        let thinned = index == last;
        let until = if !thinned {
            level.until
        } else if step + 1 == last + THINNED_LEVELS {
            foliage.thin[1]
        } else {
            let share = if foliage.keep_size { foliage_share } else { loose_foliage_share };
            foliage_share_error(0.5 / (1 << halvings) as f32, foliage.thin, share)
        };
        let first_group = all_groups.len() as u32;
        for (run, &sphere) in runs.iter().zip(&spheres) {
            // Each cluster's pieces: its first vertex and its triangles, and how many vertices
            let pieces_per_leaf = if thinned { level.points / 4 } else { 1 };
            let (points, triangles) = (
                level.points / pieces_per_leaf,
                level.triangles.len() / pieces_per_leaf,
            );
            let pieces = run.len() * pieces_per_leaf;
            let (count, per_meshlet) = if thinned {
                (pieces.div_ceil(1 << halvings), PIECES_PER_MESHLET)
            } else {
                (pieces, (128 / triangles).min(256 / points))
            };
            let clusters = count.div_ceil(per_meshlet);
            let mut group = TempMeshletGroup {
                lod_bounds: sphere,
                parent_error: until,
                ..Default::default()
            };
            // (while all of them are drawn a cluster is of neighbours, so that those out of sight
            // can be told; once they go, of every so many pieces, so that each cluster loses its
            // own from the end, as the run does)
            let mut lots: Vec<Vec<usize>> = Vec::new();
            if thinned {
                lots.extend((0..clusters).map(|cluster| (cluster..count).step_by(clusters).collect()));
            } else {
                let mut leaves: Vec<usize> = (0..count).collect();
                let at = |leaf: usize| position(&level.vertices[(run.start + leaf) * level.points]);
                // (as many lots as it takes of full clusters: parting them in proportion to the lots on
                // either side, none comes out larger than one)
                neighbours(&mut leaves, &at, clusters, &mut lots);
            }
            assert!(
                lots.len() < u8::MAX as usize,
                "a run of {count} leaves of {triangles} triangles takes more clusters than a group may have"
            );
            for lot in lots {
                let mut meshlet = Meshlets {
                    meshlets: Vec::new(),
                    vertices: Vec::new(),
                    triangles: Vec::new(),
                };
                let mut aabb = aabb_default();
                for piece in lot {
                    let leaf = run.start + piece / pieces_per_leaf;
                    let part = piece % pieces_per_leaf;
                    let first_point = leaf * level.points + part * points;
                    let base = meshlet.vertices.len() as u32;
                    let root = position(&level.vertices[first_point]);
                    for point in first_point..first_point + points {
                        meshlet.vertices.push(first_vertices[index] + point as u32);
                        // (pieces left by others grow: as far as the share goes that is left where
                        // the next level takes over)
                        let reach = if thinned && !foliage.keep_size {
                            (1.18 * (2 << halvings) as f32).sqrt().min(LOOSE_LEAF_GROWTH)
                        } else {
                            1.0
                        };
                        let at = root + (position(&level.vertices[point]) - root) * reach;
                        aabb.min = aabb.min.min(at);
                        aabb.max = aabb.max.max(at);
                    }
                    for triangle in &level.triangles[part * triangles..(part + 1) * triangles] {
                        for &point in triangle {
                            meshlet
                                .triangles
                                .push((base + point - (part * points) as u32) as u8);
                        }
                    }
                }
                meshlet.meshlets.push(meshopt_Meshlet {
                    vertex_offset: 0,
                    triangle_offset: 0,
                    vertex_count: meshlet.vertices.len() as u32,
                    triangle_count: meshlet.triangles.len() as u32 / 3,
                });
                // (meshlets' triangles start at multiples of four bytes)
                while !meshlet.triangles.len().is_multiple_of(4) {
                    meshlet.triangles.push(0);
                }
                group.meshlets.push(meshlets.len() as u32);
                group.aabb = group.aabb.merge(&aabb);
                cull_data.push(TempMeshletCullData {
                    aabb,
                    lod_group_sphere: sphere,
                    // (each level comes in over the one before it; a thinned level's clusters are
                    // exchanged for half as many that hold the very same pieces)
                    error: if halvings == 0 { from * LEAF_LEVELS_MEET } else { from },
                    fade: if thinned && foliage.keep_size {
                        kept_fade_code(halvings as u32, foliage.thin)
                    } else if thinned {
                        fade_code(2 + halvings as u32, foliage.thin)
                    } else {
                        level_fade_code(from, until)
                    },
                });
                merge_meshlets(meshlets, meshlet);
            }
            all_groups.push(group);
        }
        bvh.add_lod(first_group, all_groups);
        from = until;
    }
}

fn triangles_in_meshlets(meshlets: &Meshlets, ids: impl IntoIterator<Item = u32>) -> u32 {
    ids.into_iter()
        .map(|id| meshlets.get(id as _).triangles.len() as u32 / 3)
        .sum()
}

fn compute_meshlets(
    indices: &[u32],
    vertices: &VertexDataAdapter,
    position_only_vertex_remap: &[u32],
    prev_lod_data: Option<(BoundingSphere, f32)>,
) -> (Meshlets, Vec<TempMeshletCullData>) {
    // For each vertex, build a list of all triangles that use it
    let mut vertices_to_triangles = vec![Vec::new(); position_only_vertex_remap.len()];
    for (i, index) in indices.iter().enumerate() {
        let vertex_id = position_only_vertex_remap[*index as usize];
        let vertex_to_triangles = &mut vertices_to_triangles[vertex_id as usize];
        vertex_to_triangles.push(i / 3);
    }

    // For each triangle pair, count how many vertices they share
    let mut triangle_pair_to_shared_vertex_count = <HashMap<_, _>>::default();
    for vertex_triangle_ids in vertices_to_triangles {
        for (triangle_id1, triangle_id2) in vertex_triangle_ids.into_iter().tuple_combinations() {
            let count = triangle_pair_to_shared_vertex_count
                .entry((
                    triangle_id1.min(triangle_id2),
                    triangle_id1.max(triangle_id2),
                ))
                .or_insert(0);
            *count += 1;
        }
    }

    // For each triangle, gather all other triangles that share at least one vertex along with their shared vertex count
    let triangle_count = indices.len() / 3;
    let mut connected_triangles_per_triangle = vec![Vec::new(); triangle_count];
    for ((triangle_id1, triangle_id2), shared_vertex_count) in triangle_pair_to_shared_vertex_count
    {
        // We record both id1->id2 and id2->id1 as adjacency is symmetrical
        connected_triangles_per_triangle[triangle_id1].push((triangle_id2, shared_vertex_count));
        connected_triangles_per_triangle[triangle_id2].push((triangle_id1, shared_vertex_count));
    }

    // The order of triangles depends on hash traversal order; to produce deterministic results, sort them
    // TODO: Wouldn't it be faster to use a `BTreeMap` above instead of `HashMap` + sorting?
    for list in connected_triangles_per_triangle.iter_mut() {
        list.sort_unstable();
    }

    let mut xadj = Vec::with_capacity(triangle_count + 1);
    let mut adjncy = Vec::new();
    let mut adjwgt = Vec::new();
    for connected_triangles in connected_triangles_per_triangle {
        xadj.push(adjncy.len() as i32);
        for (connected_triangle_id, shared_vertex_count) in connected_triangles {
            adjncy.push(connected_triangle_id as i32);
            adjwgt.push(shared_vertex_count);
            // TODO: Additional weight based on triangle center spatial proximity?
        }
    }
    xadj.push(adjncy.len() as i32);

    let mut options = [-1; metis::NOPTIONS];
    options[metis::option::Seed::INDEX] = 17;
    options[metis::option::UFactor::INDEX] = 1; // Important that there's very little imbalance between partitions

    let mut meshlet_per_triangle = vec![0; triangle_count];
    let partition_count = triangle_count.div_ceil(126); // Need to undershoot to prevent METIS from going over 128 triangles per meshlet
    Graph::new(1, partition_count as i32, &xadj, &adjncy)
        .unwrap()
        .set_options(&options)
        .set_adjwgt(&adjwgt)
        .part_recursive(&mut meshlet_per_triangle)
        .unwrap();

    let mut indices_per_meshlet = vec![Vec::new(); partition_count];
    for (triangle_id, meshlet) in meshlet_per_triangle.into_iter().enumerate() {
        let meshlet_indices = &mut indices_per_meshlet[meshlet as usize];
        let base_index = triangle_id * 3;
        meshlet_indices.extend_from_slice(&indices[base_index..(base_index + 3)]);
    }

    // Use meshopt to build meshlets from the sets of triangles
    let mut meshlets = Meshlets {
        meshlets: Vec::new(),
        vertices: Vec::new(),
        triangles: Vec::new(),
    };
    let mut cull_data = Vec::new();
    let get_vertex = |&v: &u32| {
        *bytemuck::from_bytes::<Vec3>(
            &vertices.reader.get_ref()
                [vertices.position_offset + v as usize * vertices.vertex_stride..][..12],
        )
    };
    for meshlet_indices in &indices_per_meshlet {
        let meshlet = build_meshlets(meshlet_indices, vertices, 256, 128, 0.0);
        for meshlet in meshlet.iter() {
            let (lod_group_sphere, error) = prev_lod_data.unwrap_or_else(|| {
                let bounds = meshopt::compute_meshlet_bounds(meshlet, vertices);
                (BoundingSphere::new(bounds.center, bounds.radius), 0.0)
            });

            cull_data.push(TempMeshletCullData {
                aabb: Aabb3d::from_point_cloud(
                    Isometry3d::IDENTITY,
                    meshlet.vertices.iter().map(get_vertex),
                ),
                lod_group_sphere,
                error,
                fade: 0,
            });
        }
        merge_meshlets(&mut meshlets, meshlet);
    }
    (meshlets, cull_data)
}

fn find_connected_meshlets(
    simplification_queue: &[u32],
    meshlets: &Meshlets,
    position_only_vertex_remap: &[u32],
) -> Vec<Vec<(usize, usize)>> {
    // For each vertex, build a list of all meshlets that use it
    let mut vertices_to_meshlets = vec![Vec::new(); position_only_vertex_remap.len()];
    for (id_index, &meshlet_id) in simplification_queue.iter().enumerate() {
        let meshlet = meshlets.get(meshlet_id as _);
        for index in meshlet.triangles {
            let vertex_id = position_only_vertex_remap[meshlet.vertices[*index as usize] as usize];
            let vertex_to_meshlets = &mut vertices_to_meshlets[vertex_id as usize];
            // Meshlets are added in order, so we can just check the last element to deduplicate,
            // in the case of two triangles sharing the same vertex within a single meshlet
            if vertex_to_meshlets.last() != Some(&id_index) {
                vertex_to_meshlets.push(id_index);
            }
        }
    }

    // For each meshlet pair, count how many vertices they share
    let mut meshlet_pair_to_shared_vertex_count = <HashMap<_, _>>::default();
    for vertex_meshlet_ids in vertices_to_meshlets {
        for (meshlet_id1, meshlet_id2) in vertex_meshlet_ids.into_iter().tuple_combinations() {
            let count = meshlet_pair_to_shared_vertex_count
                .entry((meshlet_id1.min(meshlet_id2), meshlet_id1.max(meshlet_id2)))
                .or_insert(0);
            *count += 1;
        }
    }

    // For each meshlet, gather all other meshlets that share at least one vertex along with their shared vertex count
    let mut connected_meshlets_per_meshlet = vec![Vec::new(); simplification_queue.len()];
    for ((meshlet_id1, meshlet_id2), shared_vertex_count) in meshlet_pair_to_shared_vertex_count {
        // We record both id1->id2 and id2->id1 as adjacency is symmetrical
        connected_meshlets_per_meshlet[meshlet_id1].push((meshlet_id2, shared_vertex_count));
        connected_meshlets_per_meshlet[meshlet_id2].push((meshlet_id1, shared_vertex_count));
    }

    // The order of meshlets depends on hash traversal order; to produce deterministic results, sort them
    // TODO: Wouldn't it be faster to use a `BTreeMap` above instead of `HashMap` + sorting?
    for list in connected_meshlets_per_meshlet.iter_mut() {
        list.sort_unstable();
    }

    connected_meshlets_per_meshlet
}

// METIS manual: https://github.com/KarypisLab/METIS/blob/e0f1b88b8efcb24ffa0ec55eabb78fbe61e58ae7/manual/manual.pdf
fn group_meshlets(
    simplification_queue: &[u32],
    meshlet_cull_data: &[TempMeshletCullData],
    connected_meshlets_per_meshlet: &[Vec<(usize, usize)>],
) -> Vec<TempMeshletGroup> {
    let mut xadj = Vec::with_capacity(simplification_queue.len() + 1);
    let mut adjncy = Vec::new();
    let mut adjwgt = Vec::new();
    for connected_meshlets in connected_meshlets_per_meshlet {
        xadj.push(adjncy.len() as i32);
        for (connected_meshlet_id, shared_vertex_count) in connected_meshlets {
            adjncy.push(*connected_meshlet_id as i32);
            adjwgt.push(*shared_vertex_count as i32);
            // TODO: Additional weight based on meshlet spatial proximity
        }
    }
    xadj.push(adjncy.len() as i32);

    let mut options = [-1; metis::NOPTIONS];
    options[metis::option::Seed::INDEX] = 17;
    options[metis::option::UFactor::INDEX] = 200;

    let mut group_per_meshlet = vec![0; simplification_queue.len()];
    let partition_count = simplification_queue
        .len()
        .div_ceil(TARGET_MESHLETS_PER_GROUP); // TODO: Nanite uses groups of 8-32, probably based on some kind of heuristic
    Graph::new(1, partition_count as i32, &xadj, &adjncy)
        .unwrap()
        .set_options(&options)
        .set_adjwgt(&adjwgt)
        .part_recursive(&mut group_per_meshlet)
        .unwrap();

    let mut groups = vec![TempMeshletGroup::default(); partition_count];
    for (i, meshlet_group) in group_per_meshlet.into_iter().enumerate() {
        let group = &mut groups[meshlet_group as usize];
        let meshlet_id = simplification_queue[i];

        group.meshlets.push(meshlet_id);
        let data = &meshlet_cull_data[meshlet_id as usize];
        group.aabb = group.aabb.merge(&data.aabb);
        group.lod_bounds = merge_spheres(group.lod_bounds, data.lod_group_sphere);
    }
    groups
}

fn lock_group_borders(
    vertex_locks: &mut [bool],
    groups: &[TempMeshletGroup],
    meshlets: &Meshlets,
    position_only_vertex_remap: &[u32],
) {
    let mut position_only_locks = vec![-1; position_only_vertex_remap.len()];

    // Iterate over position-only based vertices of all meshlets in all groups
    for (group_id, group) in groups.iter().enumerate() {
        for &meshlet_id in group.meshlets.iter() {
            let meshlet = meshlets.get(meshlet_id as usize);
            for index in meshlet.triangles {
                let vertex_id =
                    position_only_vertex_remap[meshlet.vertices[*index as usize] as usize] as usize;

                // If the vertex is not yet claimed by any group, or was already claimed by this group
                if position_only_locks[vertex_id] == -1
                    || position_only_locks[vertex_id] == group_id as i32
                {
                    position_only_locks[vertex_id] = group_id as i32; // Then claim the vertex for this group
                } else {
                    position_only_locks[vertex_id] = -2; // Else vertex was already claimed by another group or was already locked, lock it
                }
            }
        }
    }

    // Lock vertices used by more than 1 group
    for i in 0..vertex_locks.len() {
        let vertex_id = position_only_vertex_remap[i] as usize;
        vertex_locks[i] = position_only_locks[vertex_id] == -2;
    }
}

fn simplify_meshlet_group(
    group: &TempMeshletGroup,
    meshlets: &Meshlets,
    vertices: &VertexDataAdapter<'_>,
    vertex_normals: &[f32],
    vertex_stride: usize,
    vertex_locks: &[bool],
    drop_small_pieces: bool,
    normal_weight: f32,
) -> Option<(Vec<u32>, f32)> {
    // Build a new index buffer into the mesh vertex data by combining all meshlet data in the group
    let group_indices = group
        .meshlets
        .iter()
        .flat_map(|&meshlet_id| {
            let meshlet = meshlets.get(meshlet_id as _);
            meshlet
                .triangles
                .iter()
                .map(|&meshlet_index| meshlet.vertices[meshlet_index as usize])
        })
        .collect::<Vec<_>>();

    // Simplify the group to ~50% triangle count
    let mut error = 0.0;
    let simplified_group_indices = simplify_with_attributes_and_locks(
        &group_indices,
        vertices,
        vertex_normals,
        &[normal_weight; 3],
        vertex_stride,
        vertex_locks,
        group_indices.len() / 2,
        f32::MAX,
        SimplifyOptions::Sparse
            | SimplifyOptions::ErrorAbsolute
            | if drop_small_pieces {
                SimplifyOptions::Prune
            } else {
                SimplifyOptions::None
            },
        Some(&mut error),
    );

    // Check if we were able to simplify
    if simplified_group_indices.is_empty()
        || simplified_group_indices.len() as f32 / group_indices.len() as f32
            > SIMPLIFICATION_FAILURE_PERCENTAGE
    {
        return None;
    }

    Some((simplified_group_indices, error))
}

/// How much the normals of a [`MeshletProxy`] weigh beside its shape when it is simplified: less
/// than other meshes', as its surface is all small bumps.
const PROXY_NORMAL_WEIGHT: f32 = 0.15;
/// Size in bytes of a packed position + normal + UV vertex.
const VOXEL_VERTEX_STRIDE: usize = 32;
/// Voxel proxy triangles do not share vertices, and a meshlet holds at most 256 vertices.
const VOXEL_TRIANGLES_PER_MESHLET: usize = 85;
/// The error of a voxel level of detail, in voxel sizes: how far a proxy sits, at most, from
/// the surface it replaces along one axis.
const VOXEL_ERROR_PER_SIZE: f32 = 0.5;
/// The most area a voxel proxy triangle may have, in voxel cross-sections. Above one because
/// a flat sheet crossing a voxel at an angle is larger than the voxel's face.
const VOXEL_MAX_PROXY_AREA: f32 = 1.5;
/// With [`MeshletBuildSettings::drop_small_pieces`], the least area a voxel's side must hold to
/// be kept, in voxel cross-sections: that of a twig a tenth as thick as the voxel is wide.
const VOXEL_MIN_PIECE_AREA: f32 = 0.15;
/// How many times the typical error of one level of detail a group of the next may reach.
const ERROR_BUDGET_PER_LEVEL: f32 = 4.0;
/// A group is thin enough for voxels when at least this fraction of its area lies in voxels
/// that hold both of its sides.
const VOXEL_MIN_THIN_FRACTION: f32 = 0.5;
/// A group in at least this many separate pieces is loose geometry such as leaves or twigs.
const LOOSE_GROUP_PIECES: usize = 8;
/// Loose or thin geometry is voxelized once simplifying it would leave less than this
/// fraction of its original surface area.
const LOOSE_GROUP_MIN_AREA_KEPT: f32 = 0.8;

/// What happened to a group of meshlets when building the next level of detail.
enum GroupResult {
    /// Triangle simplification worked: the group, its replacement meshlets, and the fraction
    /// of the original surface area they still have.
    Simplified(TempMeshletGroup, (Meshlets, Vec<TempMeshletCullData>), f32),
    /// The group was replaced by voxel proxy triangles: the group and their vertices.
    Voxelized(TempMeshletGroup, Vec<[f32; 8]>),
    /// Nothing could be done, the group is retried later or left as the coarsest level. The
    /// flag tells whether it could have been simplified, but only beyond the error budget.
    Stuck(TempMeshletGroup, bool),
}

/// Totals for one pass of the level-of-detail build, for logging.
#[derive(Debug, Default)]
struct LevelStats {
    simplified_groups: u32,
    simplified_triangles_in: u32,
    simplified_triangles_out: u32,
    simplified_max_error: f32,
    voxel_groups: u32,
    voxel_triangles_in: u32,
    voxel_triangles_out: u32,
    voxel_min_error: f32,
    voxel_max_error: f32,
}

impl LevelStats {
    fn add(&mut self, is_voxel: bool, triangles_in: u32, triangles_out: u32, error: f32) {
        if is_voxel {
            self.voxel_min_error = if self.voxel_groups == 0 {
                error
            } else {
                self.voxel_min_error.min(error)
            };
            self.voxel_groups += 1;
            self.voxel_triangles_in += triangles_in;
            self.voxel_triangles_out += triangles_out;
            self.voxel_max_error = self.voxel_max_error.max(error);
        } else {
            self.simplified_groups += 1;
            self.simplified_triangles_in += triangles_in;
            self.simplified_triangles_out += triangles_out;
            self.simplified_max_error = self.simplified_max_error.max(error);
        }
    }
}

/// What one voxel holds of the triangles facing one way.
#[derive(Clone, Copy)]
struct VoxelSide {
    /// Total area of the triangles.
    area: f32,
    /// Sum of triangle centroids, weighted by area.
    position: Vec3,
    /// Sum of triangle UVs, weighted by area.
    uv: Vec2,
    /// Normal of one of the triangles, drawn at random in proportion to area.
    sampled_normal: Vec3,
    /// Key of that draw: the triangle with the highest key is the one kept.
    sample_key: f32,
}

impl Default for VoxelSide {
    fn default() -> Self {
        Self {
            area: 0.0,
            position: Vec3::ZERO,
            uv: Vec2::ZERO,
            sampled_normal: Vec3::ZERO,
            sample_key: f32::NEG_INFINITY,
        }
    }
}

/// A group of meshlets turned into voxel proxy triangles.
struct VoxelizedGroup {
    /// Three vertices per proxy triangle: position, normal, UV.
    vertices: Vec<[f32; 8]>,
    /// The error of the approximation, a fraction of the voxel size.
    error: f32,
    /// Total area of the triangles that were replaced.
    source_area: f32,
    /// Fraction of that area lying in voxels that hold triangles facing both ways, as a twig
    /// narrower than its voxel does. Near zero for a surface wider than its voxels.
    thin_fraction: f32,
}

/// Replaces a group of meshlets that triangle simplification cannot reduce well (loose
/// leaves, thin twigs) with at most half as many proxy triangles.
///
/// The group is cut into a grid of voxels. In each voxel the triangles are split in two by
/// facing, so that the two sides of a twig or of a double-sided leaf stay apart, and each
/// side becomes one proxy triangle:
///   * at the average position of the triangles it replaces,
///   * with their summed area, capped near the voxel's cross-section since a voxel cannot
///     hide more than itself,
///   * facing the way one of them faces, drawn at random in proportion to area.
///
/// Of a mesh drawn `two_sided` a voxel keeps one proxy for both sides.
///
/// Drawing the facing instead of averaging it is what keeps a clump of leaves from thinning
/// out: an average would point every proxy of a canopy the same way, to vanish when seen
/// edge-on, while the draws follow the real spread of the leaves. From any direction the
/// proxies then show, on the whole, the same amount of surface and the same mix of lit and
/// shaded faces as the geometry they stand for, which triangle simplification cannot do for
/// loose pieces: it shrinks each of them away.
fn voxelize_meshlet_group(
    group: &TempMeshletGroup,
    meshlets: &Meshlets,
    vertex_buffer: &[u8],
    settings: MeshletBuildSettings,
) -> VoxelizedGroup {
    let vertex = |id: u32| -> [f32; 8] {
        bytemuck::pod_read_unaligned(
            &vertex_buffer[id as usize * VOXEL_VERTEX_STRIDE..][..VOXEL_VERTEX_STRIDE],
        )
    };

    // (area, centroid, normal, uv, random number) of every triangle in the group
    let mut triangles = Vec::new();
    let mut source_area = 0.0;
    for &meshlet_id in group.meshlets.iter() {
        let meshlet = meshlets.get(meshlet_id as _);
        for triangle in meshlet.triangles.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| vertex(meshlet.vertices[triangle[i] as usize]));
            let [pa, pb, pc] = [a, b, c].map(|v| Vec3::new(v[0], v[1], v[2]));
            let geometric_normal = (pb - pa).cross(pc - pa);
            let area = geometric_normal.length() * 0.5;
            if !(area > 0.0) || !area.is_finite() {
                continue;
            }
            let position = (pa + pb + pc) / 3.0;
            let uv = [a, b, c]
                .iter()
                .map(|v| Vec2::new(v[6], v[7]))
                .sum::<Vec2>()
                / 3.0;
            // Seeded by where the triangle is, so that a bake always gives the same result
            let random = hash_to_unit(
                position.x.to_bits()
                    ^ position.y.to_bits().rotate_left(11)
                    ^ position.z.to_bits().rotate_left(22),
            );
            triangles.push((area, position, geometric_normal.normalize(), uv, random));
            source_area += area;
        }
    }

    let target_triangles = (triangles.len() / 2).max(1);
    let origin = Vec3::from(group.aabb.min);
    let extent = Vec3::from(group.aabb.max - group.aabb.min).max_element();

    // Start from the voxel size that would give the target count if the surface were one flat
    // sheet, and grow it until there are few enough proxies.
    let mut voxel_size = (source_area / target_triangles as f32).sqrt().max(1e-5);
    let voxels = loop {
        // Per voxel: the normal of the first triangle seen, which decides the two sides, and
        // what each side holds
        let mut voxels = <HashMap<IVec3, (Vec3, [VoxelSide; 2])>>::default();
        for &(area, position, normal, uv, random) in &triangles {
            let cell = ((position - origin) / voxel_size).floor().as_ivec3();
            let (reference_normal, sides) = voxels
                .entry(cell)
                .or_insert((normal, [VoxelSide::default(); 2]));
            // (drawn from both sides, one proxy stands for both)
            let side = &mut sides[usize::from(!settings.two_sided && normal.dot(*reference_normal) < 0.0)];
            side.area += area;
            side.position += position * area;
            side.uv += uv * area;
            // Weighted reservoir sampling: the highest key wins with probability
            // proportional to area
            let key = random.max(f32::MIN_POSITIVE).ln() / area;
            if key > side.sample_key {
                side.sample_key = key;
                side.sampled_normal = normal;
            }
        }
        // What is far thinner than its voxel goes, if small pieces may: all but the largest
        if settings.drop_small_pieces {
            let least = VOXEL_MIN_PIECE_AREA * voxel_size * voxel_size;
            let largest = voxels
                .values()
                .flat_map(|(_, sides)| sides)
                .map(|side| side.area)
                .fold(0.0, f32::max);
            for side in voxels.values_mut().flat_map(|(_, sides)| sides) {
                if side.area < least && side.area < largest {
                    side.area = 0.0;
                }
            }
        }
        let proxy_count = voxels
            .values()
            .flat_map(|(_, sides)| sides)
            .filter(|side| side.area > 0.0)
            .count();
        if proxy_count <= target_triangles || voxel_size > extent * 2.0 {
            break voxels;
        }
        voxel_size *= 1.25;
    };

    let thin_area: f32 = voxels
        .values()
        .filter(|(_, sides)| sides.iter().all(|side| side.area > 0.0))
        .map(|(_, sides)| sides[0].area + sides[1].area)
        .sum();

    // Stable order, so that baking the same mesh twice gives the same result.
    let mut cells: Vec<_> = voxels.into_iter().collect();
    cells.sort_unstable_by_key(|(cell, _)| cell.to_array());

    let max_area = VOXEL_MAX_PROXY_AREA * voxel_size * voxel_size;
    let mut vertices = Vec::new();
    for (cell, (_, sides)) in cells {
        for (side_index, side) in sides.iter().enumerate() {
            if !(side.area > 0.0) {
                continue;
            }
            let center = side.position / side.area;
            let uv = side.uv / side.area;
            let normal = side.sampled_normal;

            // An equilateral triangle with the side's area, turned by a per-voxel angle so
            // that proxies do not line up into a visible pattern.
            let area = side.area.min(max_area);
            let radius = (area * 4.0 / (3.0 * 3.0f32.sqrt())).sqrt();
            let tangent = normal.any_orthonormal_vector();
            let bitangent = normal.cross(tangent);
            let turn = hash_to_unit(
                (cell.x.wrapping_mul(73_856_093)
                    ^ cell.y.wrapping_mul(19_349_663)
                    ^ cell.z.wrapping_mul(83_492_791)) as u32
                    ^ side_index as u32,
            ) * f32::consts::TAU;
            for corner in 0..3 {
                let angle = turn + corner as f32 * f32::consts::TAU / 3.0;
                let position = center + (tangent * angle.cos() + bitangent * angle.sin()) * radius;
                vertices.push([
                    position.x, position.y, position.z, normal.x, normal.y, normal.z, uv.x, uv.y,
                ]);
            }
        }
    }

    VoxelizedGroup {
        vertices,
        error: voxel_size * VOXEL_ERROR_PER_SIZE,
        source_area,
        thin_fraction: thin_area / source_area.max(f32::MIN_POSITIVE),
    }
}

/// A well-mixed number in `[0, 1)` from an integer.
fn hash_to_unit(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Total area of a list of triangles.
fn triangles_area(indices: &[u32], vertex_buffer: &[u8]) -> f32 {
    let position = |id: u32| -> Vec3 {
        bytemuck::pod_read_unaligned(&vertex_buffer[id as usize * VOXEL_VERTEX_STRIDE..][..12])
    };
    indices
        .chunks_exact(3)
        .map(|t| {
            let [a, b, c] = [position(t[0]), position(t[1]), position(t[2])];
            (b - a).cross(c - a).length() * 0.5
        })
        .sum()
}

/// Whether a group is made of many separate pieces (leaves, twig segments) instead of a few
/// continuous surfaces.
fn group_is_loose(
    group: &TempMeshletGroup,
    meshlets: &Meshlets,
    position_only_vertex_remap: &[u32],
) -> bool {
    group_piece_count(group, meshlets, position_only_vertex_remap) >= LOOSE_GROUP_PIECES
}

/// The number of separate pieces of surface in a group.
fn group_piece_count(
    group: &TempMeshletGroup,
    meshlets: &Meshlets,
    position_only_vertex_remap: &[u32],
) -> usize {
    // Union-find over the group's vertices, joined by its triangles
    let mut parents = <HashMap<u32, u32>>::default();
    fn find(parents: &mut HashMap<u32, u32>, mut v: u32) -> u32 {
        loop {
            let parent = *parents.entry(v).or_insert(v);
            if parent == v {
                return v;
            }
            let grandparent = *parents.entry(parent).or_insert(parent);
            parents.insert(v, grandparent);
            v = grandparent;
        }
    }
    for &meshlet_id in group.meshlets.iter() {
        let meshlet = meshlets.get(meshlet_id as _);
        for triangle in meshlet.triangles.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| {
                let vertex =
                    position_only_vertex_remap[meshlet.vertices[triangle[i] as usize] as usize];
                find(&mut parents, vertex)
            });
            parents.insert(b, a);
            let c = find(&mut parents, c);
            parents.insert(c, a);
        }
    }
    let vertices: Vec<u32> = parents.keys().copied().collect();
    vertices
        .into_iter()
        .filter(|&v| find(&mut parents, v) == v)
        .count()
}

/// Cuts a run of voxel proxy triangles (three unshared vertices each) into meshlets.
///
/// Proxies are not connected to each other, so they are ordered along a space-filling curve
/// and cut into runs, which keeps each meshlet compact for culling.
fn compute_voxel_meshlets(
    first_vertex: u32,
    vertex_count: u32,
    vertices: &VertexDataAdapter,
    (lod_group_sphere, error): (BoundingSphere, f32),
) -> (Meshlets, Vec<TempMeshletCullData>) {
    let get_vertex = |v: u32| {
        bytemuck::pod_read_unaligned::<Vec3>(
            &vertices.reader.get_ref()
                [vertices.position_offset + v as usize * vertices.vertex_stride..][..12],
        )
    };

    let triangle_count = vertex_count / 3;
    let centers: Vec<Vec3> = (0..triangle_count)
        .map(|t| {
            let v = first_vertex + t * 3;
            (get_vertex(v) + get_vertex(v + 1) + get_vertex(v + 2)) / 3.0
        })
        .collect();
    let min = centers.iter().copied().fold(Vec3::MAX, Vec3::min);
    let max = centers.iter().copied().fold(Vec3::MIN, Vec3::max);
    let scale = 1023.0 / (max - min).max_element().max(1e-6);
    let spread = |x: u32| {
        let mut x = x & 0x3ff;
        x = (x | (x << 16)) & 0x0300_00ff;
        x = (x | (x << 8)) & 0x0300_f00f;
        x = (x | (x << 4)) & 0x030c_30c3;
        (x | (x << 2)) & 0x0924_9249
    };
    let mut order: Vec<(u32, u32)> = centers
        .iter()
        .enumerate()
        .map(|(t, center)| {
            let cell = ((*center - min) * scale).as_uvec3();
            (
                spread(cell.x) | (spread(cell.y) << 1) | (spread(cell.z) << 2),
                t as u32,
            )
        })
        .collect();
    order.sort_unstable();

    let mut meshlets = Meshlets {
        meshlets: Vec::new(),
        vertices: Vec::new(),
        triangles: Vec::new(),
    };
    let mut cull_data = Vec::new();
    for run in order.chunks(VOXEL_TRIANGLES_PER_MESHLET) {
        let run_indices: Vec<u32> = run
            .iter()
            .flat_map(|&(_, t)| {
                let v = first_vertex + t * 3;
                [v, v + 1, v + 2]
            })
            .collect();
        let meshlet = build_meshlets(&run_indices, vertices, 256, 128, 0.0);
        for meshlet in meshlet.iter() {
            cull_data.push(TempMeshletCullData {
                aabb: Aabb3d::from_point_cloud(
                    Isometry3d::IDENTITY,
                    meshlet.vertices.iter().map(|&v| get_vertex(v)),
                ),
                lod_group_sphere,
                error,
                fade: 0,
            });
        }
        merge_meshlets(&mut meshlets, meshlet);
    }
    (meshlets, cull_data)
}

/// Gives meshlets that share vertices with fewer than three others an edge to each of their
/// four nearest neighbours, so that grouping keeps loose geometry together by position.
fn connect_isolated_meshlets(
    connected_meshlets_per_meshlet: &mut [Vec<(usize, usize)>],
    simplification_queue: &[u32],
    meshlet_cull_data: &[TempMeshletCullData],
) {
    const MIN_CONNECTIONS: usize = 3;
    const NEIGHBOURS: usize = 4;

    let centers: Vec<Vec3A> = simplification_queue
        .iter()
        .map(|&id| meshlet_cull_data[id as usize].aabb.center())
        .collect();
    let isolated: Vec<usize> = (0..centers.len())
        .filter(|&i| connected_meshlets_per_meshlet[i].len() < MIN_CONNECTIONS)
        .collect();

    let new_edges = isolated.par_chunk_map(AsyncComputeTaskPool::get(), 64, |_, chunk| {
        let mut edges = Vec::new();
        for &i in chunk {
            let mut nearest: SmallVec<[(f32, usize); NEIGHBOURS + 1]> = SmallVec::new();
            for (j, center) in centers.iter().enumerate() {
                if i == j {
                    continue;
                }
                let distance = center.distance_squared(centers[i]);
                if nearest.len() < NEIGHBOURS || distance < nearest[nearest.len() - 1].0 {
                    let at = nearest.partition_point(|&(d, _)| d <= distance);
                    nearest.insert(at, (distance, j));
                    nearest.truncate(NEIGHBOURS);
                }
            }
            edges.extend(nearest.into_iter().map(|(_, j)| (i.min(j), i.max(j))));
        }
        edges
    });

    let mut new_edges: Vec<_> = new_edges.into_iter().flatten().collect();
    new_edges.sort_unstable();
    new_edges.dedup();
    for (a, b) in new_edges {
        if connected_meshlets_per_meshlet[a]
            .iter()
            .all(|&(id, _)| id != b)
        {
            connected_meshlets_per_meshlet[a].push((b, 1));
            connected_meshlets_per_meshlet[b].push((a, 1));
        }
    }
    for list in connected_meshlets_per_meshlet.iter_mut() {
        list.sort_unstable();
    }
}

fn merge_meshlets(meshlets: &mut Meshlets, merge: Meshlets) {
    let vertex_offset = meshlets.vertices.len() as u32;
    let triangle_offset = meshlets.triangles.len() as u32;
    meshlets.vertices.extend_from_slice(&merge.vertices);
    meshlets.triangles.extend_from_slice(&merge.triangles);
    meshlets
        .meshlets
        .extend(merge.meshlets.into_iter().map(|mut meshlet| {
            meshlet.vertex_offset += vertex_offset;
            meshlet.triangle_offset += triangle_offset;
            meshlet
        }));
}

fn build_and_compress_per_meshlet_vertex_data(
    meshlet: &meshopt_Meshlet,
    meshlet_vertex_ids: &[u32],
    vertex_buffer: &[u8],
    vertex_stride: usize,
    vertex_positions: &mut BitVec<u32, Lsb0>,
    vertex_normals: &mut Vec<u32>,
    vertex_uvs: &mut Vec<Vec2>,
    meshlets: &mut Vec<Meshlet>,
    vertex_position_quantization_factor: u8,
) {
    let start_vertex_position_bit = vertex_positions.len() as u32;
    let start_vertex_attribute_id = vertex_normals.len() as u32;

    let quantization_factor =
        (1 << vertex_position_quantization_factor) as f32 * CENTIMETERS_PER_METER;

    let mut min_quantized_position_channels = IVec3::MAX;
    let mut max_quantized_position_channels = IVec3::MIN;

    // Lossy vertex compression
    let mut quantized_positions = [IVec3::ZERO; 256];
    for (i, vertex_id) in meshlet_vertex_ids.iter().enumerate() {
        // Load source vertex attributes
        let vertex_id_byte = *vertex_id as usize * vertex_stride;
        let vertex_data = &vertex_buffer[vertex_id_byte..(vertex_id_byte + vertex_stride)];
        let position = Vec3::from_slice(bytemuck::cast_slice(&vertex_data[0..12]));
        let normal = Vec3::from_slice(bytemuck::cast_slice(&vertex_data[12..24]));
        let uv = Vec2::from_slice(bytemuck::cast_slice(&vertex_data[24..32]));

        // Copy uncompressed UV
        vertex_uvs.push(uv);

        // Compress normal
        vertex_normals.push(pack2x16snorm(octahedral_encode(normal)));

        // Quantize position to a fixed-point IVec3
        let quantized_position = (position * quantization_factor + 0.5).as_ivec3();
        quantized_positions[i] = quantized_position;

        // Compute per X/Y/Z-channel quantized position min/max for this meshlet
        min_quantized_position_channels = min_quantized_position_channels.min(quantized_position);
        max_quantized_position_channels = max_quantized_position_channels.max(quantized_position);
    }

    // Calculate bits needed to encode each quantized vertex position channel based on the range of each channel
    let range = max_quantized_position_channels - min_quantized_position_channels + 1;
    let bits_per_vertex_position_channel_x = log2(range.x as f32).ceil() as u8;
    let bits_per_vertex_position_channel_y = log2(range.y as f32).ceil() as u8;
    let bits_per_vertex_position_channel_z = log2(range.z as f32).ceil() as u8;

    // Lossless encoding of vertex positions in the minimum number of bits per channel
    for quantized_position in quantized_positions.iter().take(meshlet_vertex_ids.len()) {
        // Remap [range_min, range_max] IVec3 to [0, range_max - range_min] UVec3
        let position = (quantized_position - min_quantized_position_channels).as_uvec3();

        // Store as a packed bitstream
        vertex_positions.extend_from_bitslice(
            &position.x.view_bits::<Lsb0>()[..bits_per_vertex_position_channel_x as usize],
        );
        vertex_positions.extend_from_bitslice(
            &position.y.view_bits::<Lsb0>()[..bits_per_vertex_position_channel_y as usize],
        );
        vertex_positions.extend_from_bitslice(
            &position.z.view_bits::<Lsb0>()[..bits_per_vertex_position_channel_z as usize],
        );
    }

    meshlets.push(Meshlet {
        start_vertex_position_bit,
        start_vertex_attribute_id,
        start_index_id: meshlet.triangle_offset,
        vertex_count_minus_one: (meshlet.vertex_count - 1) as u8,
        triangle_count: meshlet.triangle_count as u8,
        padding: 0,
        bits_per_vertex_position_channel_x,
        bits_per_vertex_position_channel_y,
        bits_per_vertex_position_channel_z,
        vertex_position_quantization_factor,
        min_vertex_position_channel_x: min_quantized_position_channels.x as f32,
        min_vertex_position_channel_y: min_quantized_position_channels.y as f32,
        min_vertex_position_channel_z: min_quantized_position_channels.z as f32,
    });
}

/// A sphere to merge others into: it contains nothing, so merging returns the other sphere.
fn empty_sphere() -> BoundingSphere {
    BoundingSphere {
        center: Vec3A::ZERO,
        sphere: Sphere { radius: -1.0 },
    }
}

/// The smallest sphere containing both. A sphere of radius zero is a point and is enclosed like
/// any other; only [`empty_sphere`] is ignored. (Treating every zero radius as empty used to
/// leave degenerate clusters outside their group's sphere, breaking the hierarchy.)
fn merge_spheres(a: BoundingSphere, b: BoundingSphere) -> BoundingSphere {
    if a.radius() < 0.0 {
        return b;
    }
    if b.radius() < 0.0 {
        return a;
    }
    let sr = a.radius().min(b.radius());
    let br = a.radius().max(b.radius());
    let len = a.center.distance(b.center);
    if len + sr <= br || len == 0.0 {
        if a.radius() > b.radius() {
            a
        } else {
            b
        }
    } else {
        let radius = (sr + br + len) / 2.0;
        let center =
            (a.center + b.center + (a.radius() - b.radius()) * (a.center - b.center) / len) / 2.0;
        BoundingSphere::new(center, radius)
    }
}

#[derive(Copy, Clone)]
struct TempMeshletCullData {
    aabb: Aabb3d,
    lod_group_sphere: BoundingSphere,
    error: f32,
    /// See [`fade_code`].
    fade: u32,
}

#[derive(Clone)]
struct TempMeshletGroup {
    aabb: Aabb3d,
    lod_bounds: BoundingSphere,
    parent_error: f32,
    meshlets: SmallVec<[u32; TARGET_MESHLETS_PER_GROUP]>,
}

impl Default for TempMeshletGroup {
    fn default() -> Self {
        Self {
            aabb: aabb_default(), // Default AABB to merge into
            lod_bounds: empty_sphere(),
            parent_error: f32::MAX,
            meshlets: SmallVec::new(),
        }
    }
}

// All the BVH build code was stolen from https://github.com/SparkyPotato/radiance/blob/4aa17a3a5be7a0466dc69713e249bbcee9f46057/crates/rad-renderer/src/assets/mesh/virtual_mesh.rs because it works and I'm lazy and don't want to reimplement it
struct TempBvhNode {
    group: u32,
    aabb: Aabb3d,
    children: SmallVec<[u32; 8]>,
}

#[derive(Default)]
struct BvhBuilder {
    nodes: Vec<TempBvhNode>,
    lods: Vec<Range<u32>>,
}

impl BvhBuilder {
    fn add_lod(&mut self, offset: u32, all_groups: &[TempMeshletGroup]) {
        let first = self.nodes.len() as u32;
        self.nodes.extend(
            all_groups
                .iter()
                .enumerate()
                .skip(offset as _)
                .map(|(i, group)| TempBvhNode {
                    group: i as u32,
                    aabb: group.aabb,
                    children: SmallVec::new(),
                }),
        );
        let end = self.nodes.len() as u32;
        if first != end {
            self.lods.push(first..end);
        }
    }

    fn surface_area(&self, nodes: &[u32]) -> f32 {
        nodes
            .iter()
            .map(|&x| self.nodes[x as usize].aabb)
            .reduce(|a, b| a.merge(&b))
            .expect("cannot find surface area of zero nodes")
            .visible_area()
    }

    fn sort_nodes_by_sah(&self, nodes: &mut [u32], splits: [usize; 8]) {
        // We use a BVH8, so just recursively binary split 3 times for near-optimal SAH
        for i in 0..3 {
            let parts = 1 << i; // 2^i
            let nodes_per_split = 8 >> i; // 8 / 2^i
            let half_count = nodes_per_split / 2;
            let mut offset = 0;
            for p in 0..parts {
                let first = p * nodes_per_split;
                let mut s0 = 0;
                let mut s1 = 0;
                for i in 0..half_count {
                    s0 += splits[first + i];
                    s1 += splits[first + half_count + i];
                }
                let c = s0 + s1;
                let nodes = &mut nodes[offset..(offset + c)];
                offset += c;

                let mut cost = f32::MAX;
                let mut axis = 0;
                let key = |x, ax| self.nodes[x as usize].aabb.center()[ax];
                for ax in 0..3 {
                    nodes.sort_unstable_by(|&x, &y| key(x, ax).partial_cmp(&key(y, ax)).unwrap());
                    let (left, right) = nodes.split_at(s0);
                    let c = self.surface_area(left) + self.surface_area(right);
                    if c < cost {
                        axis = ax;
                        cost = c;
                    }
                }
                if axis != 2 {
                    nodes.sort_unstable_by(|&x, &y| {
                        key(x, axis).partial_cmp(&key(y, axis)).unwrap()
                    });
                }
            }
        }
    }

    fn build_temp_inner(&mut self, nodes: &mut [u32], optimize: bool) -> u32 {
        let count = nodes.len();
        if count == 1 {
            nodes[0]
        } else if count <= 8 {
            let i = self.nodes.len();
            self.nodes.push(TempBvhNode {
                group: u32::MAX,
                aabb: aabb_default(),
                children: nodes.iter().copied().collect(),
            });
            i as _
        } else {
            // We need to split the nodes into 8 groups, with the smallest possible tree depth.
            // Additionally, no child should be more than one level deeper than the others.
            // At `l` levels, we can fit upto 8^l nodes.
            // The `max_child_size` is the largest power of 8 <= `count` (any larger and we'd have
            // unfilled nodes).
            // The `min_child_size` is thus 1 level (8 times) smaller.
            // After distributing `min_child_size` to all children, we have distributed
            // `min_child_size * 8` nodes (== `max_child_size`).
            // The remaining nodes are then distributed left to right.
            let max_child_size = 1 << ((count.ilog2() / 3) * 3);
            let min_child_size = max_child_size >> 3;
            let max_extra_per_node = max_child_size - min_child_size;
            let mut extra = count - max_child_size; // 8 * min_child_size
            let splits = core::array::from_fn(|_| {
                let size = extra.min(max_extra_per_node);
                extra -= size;
                min_child_size + size
            });

            if optimize {
                self.sort_nodes_by_sah(nodes, splits);
            }

            let mut offset = 0;
            let children = splits
                .into_iter()
                .map(|size| {
                    let i = self.build_temp_inner(&mut nodes[offset..(offset + size)], optimize);
                    offset += size;
                    i
                })
                .collect();

            let i = self.nodes.len();
            self.nodes.push(TempBvhNode {
                group: u32::MAX,
                aabb: aabb_default(),
                children,
            });
            i as _
        }
    }

    fn build_temp(&mut self) -> u32 {
        let mut lods = Vec::with_capacity(self.lods.len());
        for lod in core::mem::take(&mut self.lods) {
            let mut lod: Vec<_> = lod.collect();
            let root = self.build_temp_inner(&mut lod, true);
            let node = &self.nodes[root as usize];
            if node.group != u32::MAX || node.children.len() == 8 {
                lods.push(root);
            } else {
                lods.extend(node.children.iter().copied());
            }
        }
        self.build_temp_inner(&mut lods, false)
    }

    fn build_inner(
        &self,
        groups: &[TempMeshletGroup],
        out: &mut Vec<BvhNode>,
        max_depth: &mut u32,
        node: u32,
        depth: u32,
    ) -> u32 {
        *max_depth = depth.max(*max_depth);
        let node = &self.nodes[node as usize];
        let onode = out.len();
        out.push(BvhNode::default());

        for (i, &child_id) in node.children.iter().enumerate() {
            let child = &self.nodes[child_id as usize];
            if child.group != u32::MAX {
                let group = &groups[child.group as usize];
                let out = &mut out[onode];
                out.aabbs[i] = aabb_to_meshlet(group.aabb, group.parent_error, group.meshlets[0]);
                out.lod_bounds[i] = sphere_to_meshlet(group.lod_bounds);
                out.child_counts[i] = group.meshlets[1] as _;
            } else {
                let child_id = self.build_inner(groups, out, max_depth, child_id, depth + 1);
                let child = &out[child_id as usize];
                let mut aabb = aabb_default();
                let mut parent_error = 0.0f32;
                let mut lod_bounds = empty_sphere();
                for i in 0..8 {
                    if child.child_counts[i] == 0 {
                        break;
                    }

                    aabb = aabb.merge(&Aabb3d::new(
                        child.aabbs[i].center,
                        child.aabbs[i].half_extent,
                    ));
                    lod_bounds = merge_spheres(
                        lod_bounds,
                        BoundingSphere::new(child.lod_bounds[i].center, child.lod_bounds[i].radius),
                    );
                    parent_error = parent_error.max(child.aabbs[i].error);
                }

                let out = &mut out[onode];
                out.aabbs[i] = aabb_to_meshlet(aabb, parent_error, child_id);
                out.lod_bounds[i] = sphere_to_meshlet(lod_bounds);
                out.child_counts[i] = u8::MAX;
            }
        }

        onode as _
    }

    fn build(
        mut self,
        meshlets: &mut Meshlets,
        mut groups: Vec<TempMeshletGroup>,
        cull_data: &mut Vec<TempMeshletCullData>,
    ) -> (Vec<BvhNode>, MeshletAabb, u32) {
        // The BVH requires group meshlets to be contiguous, so remap them first.
        let mut remap = Vec::with_capacity(meshlets.meshlets.len());
        let mut remapped_cull_data = Vec::with_capacity(cull_data.len());
        for group in groups.iter_mut() {
            let first = remap.len() as u32;
            let count = group.meshlets.len() as u32;
            remap.extend(
                group
                    .meshlets
                    .iter()
                    .map(|&m| meshlets.meshlets[m as usize]),
            );
            remapped_cull_data.extend(group.meshlets.iter().map(|&m| cull_data[m as usize]));
            group.meshlets.resize(2, 0);
            group.meshlets[0] = first;
            group.meshlets[1] = count;
        }
        meshlets.meshlets = remap;
        *cull_data = remapped_cull_data;

        let mut out = vec![];
        let mut aabb = aabb_default();
        let mut max_depth = 0;

        if self.nodes.len() == 1 {
            let mut o = BvhNode::default();
            let group = &groups[0];
            o.aabbs[0] = aabb_to_meshlet(group.aabb, group.parent_error, group.meshlets[0]);
            o.lod_bounds[0] = sphere_to_meshlet(group.lod_bounds);
            o.child_counts[0] = group.meshlets[1] as _;
            out.push(o);
            aabb = group.aabb;
            max_depth = 1;
        } else {
            let root = self.build_temp();
            let root = self.build_inner(&groups, &mut out, &mut max_depth, root, 1);
            assert_eq!(root, 0, "root must be 0");

            let root = &out[0];
            for i in 0..8 {
                if root.child_counts[i] == 0 {
                    break;
                }

                aabb = aabb.merge(&Aabb3d::new(
                    root.aabbs[i].center,
                    root.aabbs[i].half_extent,
                ));
            }
        }

        let mut reachable = vec![false; meshlets.meshlets.len()];
        verify_bvh(&out, cull_data, &mut reachable, 0);
        assert!(
            reachable.iter().all(|&x| x),
            "all meshlets must be reachable"
        );

        (
            out,
            MeshletAabb {
                center: aabb.center().into(),
                half_extent: aabb.half_size().into(),
            },
            max_depth,
        )
    }
}

fn verify_bvh(
    out: &[BvhNode],
    cull_data: &[TempMeshletCullData],
    reachable: &mut [bool],
    node: u32,
) {
    let node = &out[node as usize];
    for i in 0..8 {
        let sphere = node.lod_bounds[i];
        let error = node.aabbs[i].error;
        if node.child_counts[i] == u8::MAX {
            let child = &out[node.aabbs[i].child_offset as usize];
            for i in 0..8 {
                if child.child_counts[i] == 0 {
                    break;
                }
                assert!(
                    child.aabbs[i].error <= error,
                    "BVH errors are not monotonic"
                );
                let sphere_error = (sphere.center - child.lod_bounds[i].center).length()
                    - (sphere.radius - child.lod_bounds[i].radius);
                assert!(
                    sphere_error <= lod_sphere_tolerance(sphere.center.into(), sphere.radius),
                    "BVH lod spheres are not monotonic ({sphere_error})"
                );
            }
            verify_bvh(out, cull_data, reachable, node.aabbs[i].child_offset);
        } else {
            for m in 0..node.child_counts[i] as u32 {
                let mid = (m + node.aabbs[i].child_offset) as usize;
                let meshlet = &cull_data[mid];
                assert!(meshlet.error <= error, "meshlet errors are not monotonic");
                let sphere_error = (Vec3A::from(sphere.center) - meshlet.lod_group_sphere.center)
                    .length()
                    - (sphere.radius - meshlet.lod_group_sphere.radius());
                assert!(
                    sphere_error <= lod_sphere_tolerance(sphere.center.into(), sphere.radius),
                    "meshlet lod spheres are not monotonic: ({sphere_error})"
                );
                reachable[mid] = true;
            }
        }
    }
}

/// How far a child's lod sphere may stick out of its parent's before the hierarchy counts as
/// broken: a tenth of a millimetre, or what `f32` rounding leaves on a sphere this large or
/// this far from the origin (kilometre-wide meshes such as terrain).
fn lod_sphere_tolerance(center: Vec3A, radius: f32) -> f32 {
    0.0001_f32.max((center.length() + radius.abs()) * 8.0 * f32::EPSILON)
}

fn aabb_default() -> Aabb3d {
    Aabb3d {
        min: Vec3A::INFINITY,
        max: Vec3A::NEG_INFINITY,
    }
}

fn aabb_to_meshlet(aabb: Aabb3d, error: f32, child_offset: u32) -> MeshletAabbErrorOffset {
    MeshletAabbErrorOffset {
        center: aabb.center().into(),
        error,
        half_extent: aabb.half_size().into(),
        child_offset,
    }
}

fn sphere_to_meshlet(sphere: BoundingSphere) -> MeshletBoundingSphere {
    MeshletBoundingSphere {
        center: sphere.center.into(),
        radius: sphere.radius(),
    }
}

// TODO: Precise encode variant
fn octahedral_encode(v: Vec3) -> Vec2 {
    let n = v / (v.x.abs() + v.y.abs() + v.z.abs());
    let octahedral_wrap = (1.0 - n.yx().abs())
        * Vec2::new(
            if n.x >= 0.0 { 1.0 } else { -1.0 },
            if n.y >= 0.0 { 1.0 } else { -1.0 },
        );
    if n.z >= 0.0 {
        n.xy()
    } else {
        octahedral_wrap
    }
}

// https://www.w3.org/TR/WGSL/#pack2x16snorm-builtin
fn pack2x16snorm(v: Vec2) -> u32 {
    let v = v.clamp(Vec2::NEG_ONE, Vec2::ONE);
    let v = (v * 32767.0 + 0.5).floor().as_i16vec2();
    bytemuck::cast(v)
}

/// An error produced by [`MeshletMesh::from_mesh`].
#[derive(Error, Debug)]
pub enum MeshToMeshletMeshConversionError {
    #[error("Mesh primitive topology is not TriangleList")]
    WrongMeshPrimitiveTopology,
    #[error("Mesh vertex attributes must be {required:?}, but got {provided:?}")]
    WrongMeshVertexAttributes {
        required: [MeshVertexAttribute; 3],
        provided: Vec<MeshVertexAttribute>,
    },
    #[error("Mesh has no indices")]
    MeshMissingIndices,
}
