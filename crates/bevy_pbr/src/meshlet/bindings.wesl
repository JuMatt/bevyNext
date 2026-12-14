import package::render::mesh_types::Mesh;
import bevy_render::view::View;
import package::prepass::bindings::PreviousViewUniforms;
import bevy_render::utils::octahedral_decode_signed;
import bevy_render::maths::affine3_to_square;

struct BvhNode {
    aabbs: array<MeshletAabbErrorOffset, 8>,
    lod_bounds: array<vec4<f32>, 8>,
    child_counts: array<u32, 2>,
    _padding: vec2<u32>,
}

struct Meshlet {
    start_vertex_position_bit: u32,
    start_vertex_attribute_id: u32,
    start_index_id: u32,
    packed_a: u32,
    packed_b: u32,
    min_vertex_position_channel_x: f32,
    min_vertex_position_channel_y: f32,
    min_vertex_position_channel_z: f32,
}

fn get_meshlet_vertex_count(meshlet: ptr<function, Meshlet>) -> u32 {
    return extractBits((*meshlet).packed_a, 0u, 8u) + 1u;
}

fn get_meshlet_triangle_count(meshlet: ptr<function, Meshlet>) -> u32 {
    return extractBits((*meshlet).packed_a, 8u, 8u);
}

struct MeshletCullData {
    aabb: MeshletAabbErrorOffset,
    lod_group_sphere: vec4<f32>,
}

struct MeshletAabb {
    center: vec3<f32>,
    half_extent: vec3<f32>,
}

struct MeshletAabbErrorOffset {
    center_and_error: vec4<f32>,
    half_extent_and_child_offset: vec4<f32>,
}

fn get_aabb(aabb: ptr<function, MeshletAabbErrorOffset>) -> MeshletAabb {
    return MeshletAabb(
        (*aabb).center_and_error.xyz,
        (*aabb).half_extent_and_child_offset.xyz,
    );
}

fn get_aabb_error(aabb: ptr<function, MeshletAabbErrorOffset>) -> f32 {
    return (*aabb).center_and_error.w;
}

fn get_aabb_child_offset(aabb: ptr<function, MeshletAabbErrorOffset>) -> u32 {
    return bitcast<u32>((*aabb).half_extent_and_child_offset.w);
}

struct DispatchIndirectArgs {
    x: atomic<u32>,
    y: u32,
    z: u32,
}

struct DrawIndirectArgs {
    vertex_count: u32,
    instance_count: atomic<u32>,
    first_vertex: u32,
    first_instance: u32,
}

/// Either a BVH node or a meshlet, along with the instance it is associated with.
/// Refers to BVH nodes in `meshlet_bvh_cull_queue` and `meshlet_second_pass_bvh_queue`, where `offset` is the index into `meshlet_bvh_nodes`.
/// Refers to meshlets in `meshlet_meshlet_cull_queue` and `meshlet_raster_clusters`.
/// In `meshlet_meshlet_cull_queue`, `offset` is the index into `meshlet_cull_data`.
/// In `meshlet_raster_clusters`, `offset` is the index into `meshlets`, and both carry how much of
/// the cluster is drawn besides (`pack_raster_cluster`).
struct InstancedOffset {
    instance_id: u32,
    offset: u32,
}

/// What a cluster does as it comes or goes (`fade_code` in `from_mesh.rs`): nothing; it is drawn
/// pixel by pixel; or, from here on, leaf by leaf (the last: those left stay as large as they are).
const MESHLET_FADE_NONE: u32 = 0u;
const MESHLET_FADE_PIXELS: u32 = 1u;
const MESHLET_FADE_PIECES: u32 = 2u;
const MESHLET_FADE_KEPT_PIECES: u32 = 6u;
/// What casts a crown's shade (`MeshletFoliage::shade`): in shadow maps only, and there whole. In a
/// cluster's code, with no errors beside it; with errors it is a level of detail of single leaves, that
/// comes in over the one before it and leaves under the next (`level_fade_code` in `from_mesh.rs`).
const MESHLET_FADE_SHADE: u32 = 7u;
/// In `meshlet_raster_clusters`: the cluster leaves, and is drawn on the pixels that another one coming in
/// with the same share does not take.
const MESHLET_FADE_PIXELS_OUT: u32 = 7u;
/// From which share of the error a level of leaves takes over at it comes in (`LEAF_LEVELS_MEET`).
const MESHLET_LEAF_LEVELS_MEET: f32 = 0.8;
/// The bit of a raster cluster's offset that marks a crown's closed surface (`MESHLET_CROWN_DEPTH`).
const MESHLET_CROWN_BIT: u32 = 1u << 28u;

/// Whether a raster cluster's kind is one of those drawn leaf by leaf.
fn fades_in_pieces(kind: u32) -> bool {
    return kind >= MESHLET_FADE_PIECES && kind <= MESHLET_FADE_KEPT_PIECES;
}
/// How far behind its outermost leaves a crown's closed surface lies in a shadow map, in metres.
const MESHLET_CROWN_DEPTH: f32 = 0.45;

/// An entry of `meshlet_raster_clusters`: a cluster of an instance, what it does (`MESHLET_FADE_`),
/// and how far it is: the share of its pixels, or of its pieces, 1.5 times over at most.
/// `crown`: it is a part of a crown's closed surface.
fn pack_raster_cluster(instance_id: u32, meshlet_id: u32, kind: u32, share: f32, crown: bool) -> InstancedOffset {
    let scale = select(255.0, 170.0, fades_in_pieces(kind));
    return InstancedOffset(
        instance_id | (u32(clamp(round(share * scale), 0.0, 255.0)) << 24u),
        meshlet_id | (kind << 29u) | select(0u, MESHLET_CROWN_BIT, crown),
    );
}

fn raster_instance(cluster: InstancedOffset) -> u32 {
    return cluster.instance_id & 0x00ffffffu;
}

fn raster_meshlet(cluster: InstancedOffset) -> u32 {
    return cluster.offset & 0x0fffffffu;
}

fn raster_crown(cluster: InstancedOffset) -> bool {
    return (cluster.offset & MESHLET_CROWN_BIT) != 0u;
}

fn raster_fade(cluster: InstancedOffset) -> u32 {
    return cluster.offset >> 29u;
}

fn raster_share(cluster: InstancedOffset) -> f32 {
    let scale = select(255.0, 170.0, fades_in_pieces(raster_fade(cluster)));
    return f32(cluster.instance_id >> 24u) / scale;
}

/// Whether pixel `at` of a view is drawn of a cluster drawn with `share` of its pixels
/// (`MESHLET_FADE_PIXELS`): another pattern every frame, which the temporal filter averages to the
/// share. In a shadow map, whose frames nothing averages, always the same, and fixed to the world:
/// `anchor` is the pixel the world's origin falls on (`share_anchor`).
fn share_has_pixel(at: vec2<f32>, share: f32, anchor: vec2<f32>, frame: u32) -> bool {
    let p = at - anchor;
    let turn = select(f32(frame & 255u) * 0.618034, 0.0, frame == SHARE_FIXED);
    return fract(52.9829189 * fract(0.06711056 * floor(p.x) + 0.00583715 * floor(p.y)) + turn) < share;
}

const SHARE_FIXED: u32 = 0xffffffffu;

/// The pixel of a view the world's origin falls on, on whole pixels and wrapped (shadow maps move by
/// whole pixels, so that what they show stays put on them), for a view `size` pixels large.
fn share_anchor(clip_from_world: mat4x4<f32>, size: vec2<f32>) -> vec2<f32> {
    let at = round((clip_from_world[3].xy * vec2<f32>(0.5, -0.5) + 0.5) * size);
    return at - 2048.0 * ceil(at / 2048.0);
}

/// How large piece `piece` of the `pieces` of a cluster of foliage is drawn: the pieces go one
/// after the other from the last, each shrinking into its first point while the next ones start
/// to, and those left grow for them, so that a leaf stays as large on the screen and the crown as
/// covered. 0: it is gone. (`loose_foliage_share` in `from_mesh.rs` gives the share)
fn meshlet_piece_scale(kind: u32, share: f32, piece: u32, pieces: u32) -> f32 {
    let rank = (f32(piece) + 0.5) / f32(pieces);
    let left = saturate((1.0 - rank / max(share, 1.0e-4)) / 0.3);
    let shrunk = left * left * (3.0 - 2.0 * left);
    if kind == MESHLET_FADE_KEPT_PIECES { return shrunk; }
    // (of all the pieces of its run: a cluster holds the first half of them, the first quarter...)
    let of_all = share / f32(1u << (kind - MESHLET_FADE_PIECES));
    return shrunk * clamp(sqrt(1.18 / max(of_all, 1.0e-4)), 1.0, 4.0);
}

const CENTIMETERS_PER_METER = 100.0;

/// A cell of instances: a world-space box over a range of instances, culled as a unit.
struct MeshletCell {
    center: vec3<f32>,
    first_instance: u32,
    half_extent: vec3<f32>,
    instance_count: u32,
}

/// Instances one culling workgroup takes from a cell. Must match `MESHLET_CELL_CHUNK_SIZE`.
const MESHLET_CELL_CHUNK_SIZE = 128u;

@if(MESHLET_INSTANCE_CULLING_PASS)
struct Constants { scene_cell_count: u32, chunk_capacity: u32, rightmost_slot: u32 }
@if(MESHLET_INSTANCE_CULLING_PASS) {
var<immediate> constants: Constants;

// Cull data
@group(0) @binding(0) var depth_pyramid: texture_2d<f32>;
@group(0) @binding(1) var<uniform> view: View;
@group(0) @binding(2) var<uniform> previous_view: PreviousViewUniforms;

// Per entity instance data
@group(0) @binding(3) var<storage, read> meshlet_instance_uniforms: array<Mesh>;
@group(0) @binding(4) var<storage, read> meshlet_cells: array<MeshletCell>;
@group(0) @binding(5) var<storage, read> meshlet_instance_aabbs: array<MeshletAabb>;
@group(0) @binding(6) var<storage, read> meshlet_instance_bvh_root_nodes: array<u32>;

// BVH cull queue data
@group(0) @binding(7) var<storage, read_write> meshlet_bvh_cull_count_write: atomic<u32>;
@group(0) @binding(8) var<storage, read_write> meshlet_bvh_cull_dispatch: DispatchIndirectArgs;
@group(0) @binding(9) var<storage, read_write> meshlet_bvh_cull_queue: array<InstancedOffset>;

// Cells to instances
@group(0) @binding(10) var<storage, read> meshlet_view_cell_visibility: array<u32>; // 1 bit per cell, packed as a bitmask
@group(0) @binding(11) var<storage, read_write> meshlet_chunk_count: atomic<u32>;
@group(0) @binding(12) var<storage, read_write> meshlet_chunk_dispatch: DispatchIndirectArgs;
@group(0) @binding(13) var<storage, read_write> meshlet_chunk_queue: array<vec2<u32>>; // (cell, first instance within the cell)
}

// Second pass queue data
@if(MESHLET_INSTANCE_CULLING_PASS && MESHLET_FIRST_CULLING_PASS) {
@group(0) @binding(14) var<storage, read_write> meshlet_second_pass_instance_count: atomic<u32>;
@group(0) @binding(15) var<storage, read_write> meshlet_second_pass_instance_dispatch: DispatchIndirectArgs;
@group(0) @binding(16) var<storage, read_write> meshlet_second_pass_instance_candidates: array<u32>;
@group(0) @binding(17) var<storage, read_write> meshlet_second_pass_cell_count: atomic<u32>;
@group(0) @binding(18) var<storage, read_write> meshlet_second_pass_cell_dispatch: DispatchIndirectArgs;
@group(0) @binding(19) var<storage, read_write> meshlet_second_pass_cell_candidates: array<u32>;
}
@if(MESHLET_INSTANCE_CULLING_PASS && !MESHLET_FIRST_CULLING_PASS) {
@group(0) @binding(14) var<storage, read> meshlet_second_pass_instance_count: u32;
@group(0) @binding(15) var<storage, read> meshlet_second_pass_instance_candidates: array<u32>;
@group(0) @binding(16) var<storage, read> meshlet_second_pass_cell_count: u32;
@group(0) @binding(17) var<storage, read> meshlet_second_pass_cell_candidates: array<u32>;
}

@if(MESHLET_BVH_CULLING_PASS)
struct Constants { read_from_front: u32, rightmost_slot: u32, lod_pixel_error: f32, lod_camera_x: f32, lod_camera_y: f32, lod_camera_z: f32, lod_camera_scale: f32 }
@if(MESHLET_BVH_CULLING_PASS) {
var<immediate> constants: Constants;

// Cull data
@group(0) @binding(0) var depth_pyramid: texture_2d<f32>; // From the end of the last frame for the first culling pass, and from the first raster pass for the second culling pass
@group(0) @binding(1) var<uniform> view: View;
@group(0) @binding(2) var<uniform> previous_view: PreviousViewUniforms;

// Global mesh data
@group(0) @binding(3) var<storage, read> meshlet_bvh_nodes: array<BvhNode>;

// Per entity instance data
@group(0) @binding(4) var<storage, read> meshlet_instance_uniforms: array<Mesh>;

// BVH cull queue data
@group(0) @binding(5) var<storage, read> meshlet_bvh_cull_count_read: u32;
@group(0) @binding(6) var<storage, read_write> meshlet_bvh_cull_count_write: atomic<u32>;
@group(0) @binding(7) var<storage, read_write> meshlet_bvh_cull_dispatch: DispatchIndirectArgs;
@group(0) @binding(8) var<storage, read_write> meshlet_bvh_cull_queue: array<InstancedOffset>;

// Meshlet cull queue data
@group(0) @binding(9) var<storage, read_write> meshlet_meshlet_cull_count_early: atomic<u32>;
@group(0) @binding(10) var<storage, read_write> meshlet_meshlet_cull_count_late: atomic<u32>;
@group(0) @binding(11) var<storage, read_write> meshlet_meshlet_cull_dispatch_early: DispatchIndirectArgs;
@group(0) @binding(12) var<storage, read_write> meshlet_meshlet_cull_dispatch_late: DispatchIndirectArgs;
@group(0) @binding(13) var<storage, read_write> meshlet_meshlet_cull_queue: array<InstancedOffset>;
}

// Second pass queue data
@if(MESHLET_BVH_CULLING_PASS && MESHLET_FIRST_CULLING_PASS) {
@group(0) @binding(14) var<storage, read_write> meshlet_second_pass_bvh_count: atomic<u32>;
@group(0) @binding(15) var<storage, read_write> meshlet_second_pass_bvh_dispatch: DispatchIndirectArgs;
@group(0) @binding(16) var<storage, read_write> meshlet_second_pass_bvh_queue: array<InstancedOffset>;
}

@if(MESHLET_CLUSTER_CULLING_PASS)
struct Constants { rightmost_slot: u32, lod_pixel_error: f32, lod_camera_x: f32, lod_camera_y: f32, lod_camera_z: f32, lod_camera_scale: f32 }
@if(MESHLET_CLUSTER_CULLING_PASS) {
var<immediate> constants: Constants;

// Cull data
@group(0) @binding(0) var depth_pyramid: texture_2d<f32>; // From the end of the last frame for the first culling pass, and from the first raster pass for the second culling pass
@group(0) @binding(1) var<uniform> view: View;
@group(0) @binding(2) var<uniform> previous_view: PreviousViewUniforms;

// Global mesh data
@group(0) @binding(3) var<storage, read> meshlet_cull_data: array<MeshletCullData>;

// Per entity instance data
@group(0) @binding(4) var<storage, read> meshlet_instance_uniforms: array<Mesh>;

// Raster queue data
@group(0) @binding(5) var<storage, read_write> meshlet_software_raster_indirect_args: DispatchIndirectArgs;
@group(0) @binding(6) var<storage, read_write> meshlet_hardware_raster_indirect_args: DrawIndirectArgs;
@group(0) @binding(7) var<storage, read> meshlet_previous_raster_counts: array<u32>;
@group(0) @binding(8) var<storage, read_write> meshlet_raster_clusters: array<InstancedOffset>;

// Meshlet cull queue data
@group(0) @binding(9) var<storage, read> meshlet_meshlet_cull_count_read: u32;
}

// Second pass queue data
@if(MESHLET_CLUSTER_CULLING_PASS && MESHLET_FIRST_CULLING_PASS) {
@group(0) @binding(10) var<storage, read_write> meshlet_meshlet_cull_count_write: atomic<u32>;
@group(0) @binding(11) var<storage, read_write> meshlet_meshlet_cull_dispatch: DispatchIndirectArgs;
@group(0) @binding(12) var<storage, read_write> meshlet_meshlet_cull_queue: array<InstancedOffset>;
}
@if(MESHLET_CLUSTER_CULLING_PASS && !MESHLET_FIRST_CULLING_PASS)
@group(0) @binding(10) var<storage, read> meshlet_meshlet_cull_queue: array<InstancedOffset>;

@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS) {
@group(0) @binding(0) var<storage, read> meshlet_raster_clusters: array<InstancedOffset>; // Per cluster
@group(0) @binding(1) var<storage, read> meshlets: array<Meshlet>; // Per meshlet
@group(0) @binding(2) var<storage, read> meshlet_indices: array<u32>; // Many per meshlet
@group(0) @binding(3) var<storage, read> meshlet_vertex_positions: array<u32>; // Many per meshlet
@group(0) @binding(4) var<storage, read> meshlet_instance_uniforms: array<Mesh>; // Per entity instance
@group(0) @binding(5) var<storage, read> meshlet_previous_raster_counts: array<u32>;
@group(0) @binding(6) var<storage, read> meshlet_software_raster_cluster_count: u32;
}
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS && MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && !MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(7) var meshlet_visibility_buffer: texture_storage_2d<r64uint, atomic>;
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS && MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(7) var<storage, read_write> meshlet_visibility_buffer: array<atomic<u64>>;
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS && !MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && !MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(7) var meshlet_visibility_buffer: texture_storage_2d<r32uint, atomic>;
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS && !MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(7) var<storage, read_write> meshlet_visibility_buffer: array<atomic<u32>>;
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS)
@group(0) @binding(8) var<uniform> view: View;

/// Storage-buffer equivalent of `textureAtomicMax` on the 64-bit visibility buffer.
/// The buffer is row-major and as wide as the view; writes outside the view are dropped.
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS && MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE)
fn meshlet_visibility_buffer_atomic_max(coord: vec2<u32>, visibility: u64) {
    let size = vec2<u32>(view.viewport.zw);
    if all(coord < size) {
        atomicMax(&meshlet_visibility_buffer[coord.y * size.x + coord.x], visibility);
    }
}

/// The same for a shadow map, which keeps the depth alone. It is looked at before it is written: under
/// a low sun dozens of trees stand one behind the other in the light's way, each as large as the whole
/// of the nearest map, and most of what they would write is already behind another.
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS && !MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE)
fn meshlet_visibility_buffer_atomic_max(coord: vec2<u32>, visibility: u32) {
    let size = vec2<u32>(view.viewport.zw);
    if all(coord < size) {
        let at = coord.y * size.x + coord.x;
        if atomicLoad(&meshlet_visibility_buffer[at]) < visibility {
            atomicMax(&meshlet_visibility_buffer[at], visibility);
        }
    }
}

// TODO: Load only twice, instead of 3x in cases where you load 3 indices per thread?
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS)
fn get_meshlet_vertex_id(index_id: u32) -> u32 {
    let packed_index = meshlet_indices[index_id / 4u];
    let bit_offset = (index_id % 4u) * 8u;
    return extractBits(packed_index, bit_offset, 8u);
}

@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS)
fn get_meshlet_vertex_position(meshlet: ptr<function, Meshlet>, vertex_id: u32) -> vec3<f32> {
    // Get bitstream start for the vertex
    let unpacked = unpack4xU8((*meshlet).packed_b);
    let bits_per_channel = unpacked.xyz;
    let bits_per_vertex = bits_per_channel.x + bits_per_channel.y + bits_per_channel.z;
    var start_bit = (*meshlet).start_vertex_position_bit + (vertex_id * bits_per_vertex);

    // Read each vertex channel from the bitstream
    var vertex_position_packed = vec3(0u);
    for (var i = 0u; i < 3u; i++) {
        let lower_word_index = start_bit / 32u;
        let lower_word_bit_offset = start_bit & 31u;
        var next_32_bits = meshlet_vertex_positions[lower_word_index] >> lower_word_bit_offset;
        if lower_word_bit_offset + bits_per_channel[i] > 32u {
            next_32_bits |= meshlet_vertex_positions[lower_word_index + 1u] << (32u - lower_word_bit_offset);
        }
        vertex_position_packed[i] = extractBits(next_32_bits, 0u, bits_per_channel[i]);
        start_bit += bits_per_channel[i];
    }

    // Remap [0, range_max - range_min] vec3<u32> to [range_min, range_max] vec3<f32>
    var vertex_position = vec3<f32>(vertex_position_packed) + vec3(
        (*meshlet).min_vertex_position_channel_x,
        (*meshlet).min_vertex_position_channel_y,
        (*meshlet).min_vertex_position_channel_z,
    );

    // Reverse vertex quantization
    let vertex_position_quantization_factor = unpacked.w;
    vertex_position /= f32(1u << vertex_position_quantization_factor) * CENTIMETERS_PER_METER;

    return vertex_position;
}

@if(MESHLET_MESH_MATERIAL_PASS && !MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(2) @binding(0) var meshlet_visibility_buffer: texture_storage_2d<r64uint, read>;
@if(MESHLET_MESH_MATERIAL_PASS && MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(2) @binding(0) var<storage, read> meshlet_visibility_buffer: array<u64>;
@if(MESHLET_MESH_MATERIAL_PASS) {
@group(2) @binding(1) var<storage, read> meshlet_raster_clusters: array<InstancedOffset>; // Per cluster
@group(2) @binding(2) var<storage, read> meshlets: array<Meshlet>; // Per meshlet
@group(2) @binding(3) var<storage, read> meshlet_indices: array<u32>; // Many per meshlet
@group(2) @binding(4) var<storage, read> meshlet_vertex_positions: array<u32>; // Many per meshlet
@group(2) @binding(5) var<storage, read> meshlet_vertex_normals: array<u32>; // Many per meshlet
@group(2) @binding(6) var<storage, read> meshlet_vertex_uvs: array<vec2<f32>>; // Many per meshlet
@group(2) @binding(7) var<storage, read> meshlet_instance_uniforms: array<Mesh>; // Per entity instance
}

// TODO: Load only twice, instead of 3x in cases where you load 3 indices per thread?
@if(MESHLET_MESH_MATERIAL_PASS)
fn get_meshlet_vertex_id(index_id: u32) -> u32 {
    let packed_index = meshlet_indices[index_id / 4u];
    let bit_offset = (index_id % 4u) * 8u;
    return extractBits(packed_index, bit_offset, 8u);
}

@if(MESHLET_MESH_MATERIAL_PASS)
fn get_meshlet_vertex_position(meshlet: ptr<function, Meshlet>, vertex_id: u32) -> vec3<f32> {
    // Get bitstream start for the vertex
    let unpacked = unpack4xU8((*meshlet).packed_b);
    let bits_per_channel = unpacked.xyz;
    let bits_per_vertex = bits_per_channel.x + bits_per_channel.y + bits_per_channel.z;
    var start_bit = (*meshlet).start_vertex_position_bit + (vertex_id * bits_per_vertex);

    // Read each vertex channel from the bitstream
    var vertex_position_packed = vec3(0u);
    for (var i = 0u; i < 3u; i++) {
        let lower_word_index = start_bit / 32u;
        let lower_word_bit_offset = start_bit & 31u;
        var next_32_bits = meshlet_vertex_positions[lower_word_index] >> lower_word_bit_offset;
        if lower_word_bit_offset + bits_per_channel[i] > 32u {
            next_32_bits |= meshlet_vertex_positions[lower_word_index + 1u] << (32u - lower_word_bit_offset);
        }
        vertex_position_packed[i] = extractBits(next_32_bits, 0u, bits_per_channel[i]);
        start_bit += bits_per_channel[i];
    }

    // Remap [0, range_max - range_min] vec3<u32> to [range_min, range_max] vec3<f32>
    var vertex_position = vec3<f32>(vertex_position_packed) + vec3(
        (*meshlet).min_vertex_position_channel_x,
        (*meshlet).min_vertex_position_channel_y,
        (*meshlet).min_vertex_position_channel_z,
    );

    // Reverse vertex quantization
    let vertex_position_quantization_factor = unpacked.w;
    vertex_position /= f32(1u << vertex_position_quantization_factor) * CENTIMETERS_PER_METER;

    return vertex_position;
}

@if(MESHLET_MESH_MATERIAL_PASS)
fn get_meshlet_vertex_normal(meshlet: ptr<function, Meshlet>, vertex_id: u32) -> vec3<f32> {
    let packed_normal = meshlet_vertex_normals[(*meshlet).start_vertex_attribute_id + vertex_id];
    return octahedral_decode_signed(unpack2x16snorm(packed_normal));
}

@if(MESHLET_MESH_MATERIAL_PASS)
fn get_meshlet_vertex_uv(meshlet: ptr<function, Meshlet>, vertex_id: u32) -> vec2<f32> {
    return meshlet_vertex_uvs[(*meshlet).start_vertex_attribute_id + vertex_id];
}

/// How far wind moves a vertex of an instance at `world_position`, at `time` in seconds.
///
/// The instance's wind vector (`MeshletWind`, metres of tip displacement per square metre of
/// height above the instance's origin) is kept in its otherwise unused `lightmap_uv_rect`.
/// Gusts travel downwind across the landscape, each plant sways on its own phase, and tips
/// flutter. Culling grows each box by the margin kept in `tag`, see `cull_shared.wesl`.
fn meshlet_wind_offset(instance: Mesh, world_position: vec3<f32>, time: f32) -> vec3<f32> {
    let wind = bitcast<vec2<f32>>(instance.lightmap_uv_rect);
    if all(wind == vec2<f32>(0.0)) { return vec3<f32>(0.0); }
    let origin = affine3_to_square(instance.world_from_local)[3].xyz;
    let height = max(world_position.y - origin.y, 0.0);
    let along = normalize(wind);
    let gust = 0.65 + 0.35 * sin(time * 0.6 - dot(origin.xz, along) * 0.025);
    let phase = fract(sin(dot(origin.xz, vec2<f32>(12.9898, 78.233))) * 43758.5453) * 6.2831853;
    // The whole plant leans with the gusts and rocks slowly about that, bending more towards its
    // top (a cantilever, height squared). No ripple travelling along the branches: it read as
    // branches writhing, not as wind
    let sway = 0.2 * sin(time * 1.1 + phase) + 0.08 * sin(time * 2.3 + phase * 1.7);
    return vec3<f32>(wind.x, 0.0, wind.y) * (height * height * (gust + sway));
}
