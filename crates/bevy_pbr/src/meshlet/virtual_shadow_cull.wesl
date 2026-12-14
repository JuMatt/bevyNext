//! Virtual shadow maps: what is to be drawn into the pages of this frame, in all levels at once
//! (`virtual_shadows.rs`): cells of instances, instances, the nodes of their hierarchies and clusters, each
//! with the level it is for, as long as it touches a page to be drawn there. How much detail is in it hangs
//! on the level's texels, so that a page comes out the same whenever it is drawn; and for what stands far up the
//! way to the sun on how soft its shade is by the time it falls on anything (`softened`). Under a low sun a
//! page looks through kilometres of forest: that was 230,000 clusters of leaves in a frame.
//!
//! The same walk as `cull_instances.wesl`, `cull_bvh.wesl` and `cull_clusters.wesl`, which do one view at a
//! time: for nine levels that was two hundred passes.

import package::render::virtual_shadow_types::{
    LEVELS, PAGES, PAGE, SIDE, HIDDEN, VirtualShadows, texel_size, table_slot, hidden_start,
};
import package::render::mesh_types::{Mesh, MESH_FLAGS_MESHLET_TWO_SIDED_BIT};
import package::meshlet::bindings::{
    BvhNode,
    MeshletAabb,
    MeshletCell,
    MeshletCullData,
    MESHLET_CELL_CHUNK_SIZE,
    MESHLET_CROWN_DEPTH,
    MESHLET_FADE_KEPT_PIECES,
    MESHLET_FADE_NONE,
    MESHLET_FADE_PIECES,
    MESHLET_FADE_PIXELS,
    MESHLET_FADE_PIXELS_OUT,
    MESHLET_FADE_SHADE,
    MESHLET_LEAF_LEVELS_MEET,
    get_aabb,
    get_aabb_child_offset,
    get_aabb_error,
    pack_raster_cluster,
};
import package::meshlet::cull_shared::{MESHLET_ERROR_FLOOR, foliage_share, loose_foliage_share};
import bevy_render::maths::affine3_to_square;

/// A cluster to be rasterized, and the level it is for (`pack_raster_cluster`).
struct ShadowCluster {
    instance: u32,
    meshlet: u32,
    level: u32,
}

@group(0) @binding(0) var<storage, read> shadows: VirtualShadows;
@group(0) @binding(1) var<storage, read> masks: array<u32>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read> instances: array<Mesh>;
@group(0) @binding(4) var<storage, read> cells: array<MeshletCell>;
@group(0) @binding(5) var<storage, read> instance_aabbs: array<MeshletAabb>;
@group(0) @binding(6) var<storage, read> instance_roots: array<u32>;
/// A bit a cell: it casts no shade.
@group(0) @binding(7) var<storage, read> cell_hidden: array<u32>;
@group(0) @binding(8) var<storage, read_write> chunks: array<vec2<u32>>;
@group(0) @binding(9) var<storage, read> bvh: array<BvhNode>;
/// Two queues, one read while the other is filled.
@group(0) @binding(10) var<storage, read_write> nodes: array<vec2<u32>>;
@group(0) @binding(11) var<storage, read> cull_data: array<MeshletCullData>;
@group(0) @binding(12) var<storage, read_write> clusters: array<vec2<u32>>;
@group(0) @binding(13) var<storage, read_write> raster: array<ShadowCluster>;
/// What lies furthest from the light in each part of each page, as it was drawn last (`sum_up`).
@group(0) @binding(14) var<storage, read> hidden: array<f32>;

struct Constants {
    cell_count: u32,
    /// The half of `nodes` that is read.
    half_read: u32,
}
var<immediate> constants: Constants;

const chunk_slots: u32 = u32(constants::CHUNK_SLOTS);
const node_slots: u32 = u32(constants::NODE_SLOTS);
const cluster_slots: u32 = u32(constants::CLUSTER_SLOTS);
const raster_slots: u32 = u32(constants::RASTER_SLOTS);
/// Clusters no larger than this many texels each way are rasterized in software.
override software_texels: f32 = 256.0;
override software_leaf_texels: f32 = 2048.0;
override software_crown_texels: f32 = 512.0;

const DRAW: u32 = LEVELS * PAGES;
const CHUNKS: u32 = 4u;
const NODES: u32 = 5u;
const CLUSTERS: u32 = 7u;
const SOFTWARE: u32 = 8u;
const HARDWARE: u32 = 9u;
const LEVEL_SHIFT: u32 = 28u;
const INSTANCE: u32 = 0x00ffffffu;

/// A box across the light: its middle and how far it reaches, in the light's space.
struct Box {
    middle: vec3<f32>,
    reach: vec3<f32>,
}

fn across_light(level: u32, middle: vec3<f32>, half: vec3<f32>) -> Box {
    let turn = shadows.params.light_from_world[level];
    return Box(
        (turn * vec4<f32>(middle, 1.0)).xyz,
        abs(turn[0].xyz) * half.x + abs(turn[1].xyz) * half.y + abs(turn[2].xyz) * half.z,
    );
}

/// Whether it touches a page to be drawn of a level.
fn touches(level: u32, box: Box) -> bool {
    let page = texel_size(level) * f32(PAGE);
    let low = (box.middle.xy - box.reach.xy - shadows.params.windows[level].xy) / page;
    let high = (box.middle.xy + box.reach.xy - shadows.params.windows[level].xy) / page;
    if any(high < vec2<f32>(0.0)) || any(low >= vec2<f32>(f32(PAGES))) { return false; }
    let a = vec2<u32>(max(low, vec2<f32>(0.0)));
    let b = vec2<u32>(min(high, vec2<f32>(f32(PAGES) - 1.0)));
    let span = (0xffffffffu << a.x) & (0xffffffffu >> (PAGES - 1u - b.x));
    for (var y = a.y; y <= b.y; y++) {
        if (masks[DRAW + level * PAGES + y] & span) != 0u { return true; }
    }
    return false;
}


/// Whether it is behind what was in the pages to be drawn all over, when they were drawn last.
fn behind(level: u32, box: Box) -> bool {
    let size = texel_size(level);
    let corner = shadows.params.windows[level].xy;
    let last = vec2<f32>(f32(SIDE) - 1.0);
    let a = vec2<u32>(clamp((box.middle.xy - box.reach.xy - corner) / size, vec2<f32>(0.0), last));
    let b = vec2<u32>(clamp((box.middle.xy + box.reach.xy - corner) / size, vec2<f32>(0.0), last));
    // Tiles as large as it takes for no more than four each way
    var step = 0u;
    while step < 5u && any((b >> vec2<u32>(3u + step)) - (a >> vec2<u32>(3u + step)) > vec2<u32>(3u)) { step++; }
    if step > 4u { return false; }
    let nearest = (box.middle.z + box.reach.z + shadows.params.depth.w) * shadows.params.depth.x + shadows.params.windows[level].z;
    let first = a >> vec2<u32>(3u + step);
    let end = b >> vec2<u32>(3u + step);
    let side = 16u >> step;
    for (var y = first.y; y <= end.y; y++) {
        for (var x = first.x; x <= end.x; x++) {
            let page = vec2<u32>(x, y) / side;
            if (masks[DRAW + level * PAGES + page.y] & (1u << page.x)) == 0u { continue; }
            let place = shadows.table[table_slot(level, shadows.params.corners[level].xy + vec2<i32>(page))].x;
            if place == 0u { return false; }
            let tile = (y % side) * side + x % side;
            if hidden[(place - 1u) * HIDDEN + hidden_start(step) + tile] <= nearest { return false; }
        }
    }
    return true;
}

/// How soft the shade of something is, at the least, where it falls on what a level is read for: the sun is a
/// disc, and that lies no further from the camera than `level_at` has it. Its radius in metres.
fn softened(level: u32, box: Box) -> f32 {
    if level + 1u >= LEVELS { return 0.0; }
    let params = &shadows.params;
    let turn = (*params).light_from_world[level];
    let eye = dot(vec4<f32>(turn[0].z, turn[1].z, turn[2].z, turn[3].z), vec4<f32>((*params).eye.xyz, 1.0));
    let reach = texel_size(level + 1u) / (*params).detail.x;
    return max(box.middle.z - box.reach.z - eye - reach, 0.0) * (*params).detail.z;
}

/// The error, in metres, an instance may be drawn with in a level. (The same for all of it, or its parts would
/// not fit together)
fn allowed(level: u32, box: Box) -> f32 {
    return max(shadows.params.detail.y * texel_size(level), 0.5 * softened(level, box));
}

fn unseen(error: f32, scale: f32, allowed: f32) -> bool {
    return error * scale - MESHLET_ERROR_FLOOR < allowed;
}

fn scale_of(world_from_local: mat4x4<f32>) -> f32 {
    return max(length(world_from_local[0]), max(length(world_from_local[1]), length(world_from_local[2])));
}

/// An instance's box of its own space, with room for the wind, across the light.
fn instance_box(level: u32, world_from_local: mat4x4<f32>, aabb: MeshletAabb, instance: u32) -> Box {
    let half = aabb.half_extent + vec3<f32>(bitcast<f32>(instances[instance].tag));
    return across_light(
        level,
        (world_from_local * vec4<f32>(aabb.center, 1.0)).xyz,
        abs(world_from_local[0].xyz) * half.x + abs(world_from_local[1].xyz) * half.y + abs(world_from_local[2].xyz) * half.z,
    );
}

/// `instance_share` in `cull_shared.wesl`.
fn instance_share(instance: u32, world_from_local: mat4x4<f32>) -> f32 {
    let packed = instances[instance].first_vertex_index;
    if packed == 0u { return 1.0; }
    let between = unpack2x16float(packed);
    let range = distance(world_from_local[3].xyz, shadows.params.eye.xyz);
    if between.x < 0.0 { return 1.0 - smoothstep(-between.x, between.y, range); }
    let turned = world_from_local[0].xyz;
    let end = mix(between.x, between.y, fract(atan2(turned.z, turned.x) * 7.0));
    return saturate((end - range) / (end * 0.1));
}

@compute
@workgroup_size(128)
fn cull_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell_id = id.x / LEVELS;
    let level = id.x % LEVELS;
    if cell_id >= constants.cell_count { return; }
    if (cell_hidden[cell_id >> 5u] & (1u << (cell_id & 31u))) != 0u { return; }
    let cell = cells[cell_id];
    if !touches(level, across_light(level, cell.center, cell.half_extent)) { return; }
    let count = (cell.instance_count + MESHLET_CELL_CHUNK_SIZE - 1u) / MESHLET_CELL_CHUNK_SIZE;
    let first = atomicAdd(&counts[CHUNKS], count);
    for (var i = first; i < min(first + count, chunk_slots); i++) {
        chunks[i] = vec2<u32>(cell_id | (level << LEVEL_SHIFT), (i - first) * MESHLET_CELL_CHUNK_SIZE);
    }
}

@compute
@workgroup_size(128) // a chunk a workgroup, an instance a thread
fn cull_instances(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) index: u32) {
    let chunk = chunks[group.x];
    let level = chunk.x >> LEVEL_SHIFT;
    let cell = cells[chunk.x & 0x0fffffffu];
    let offset = chunk.y + index;
    if offset >= cell.instance_count { return; }
    let instance = cell.first_instance + offset;
    let world_from_local = affine3_to_square(instances[instance].world_from_local);
    let aabb = instance_aabbs[instance];
    let box = instance_box(level, world_from_local, aabb, instance);
    // (what is hardly a texel wide shades nothing, nor what is lost in the softness of its shade)
    if max(box.reach.x, box.reach.y) < max(texel_size(level) * 0.75, 0.2 * softened(level, box)) { return; }
    if !touches(level, box) || instance_share(instance, world_from_local) <= 0.0 || behind(level, box) { return; }
    let n = atomicAdd(&counts[NODES], 1u);
    if n < node_slots {
        nodes[n] = vec2<u32>(instance | (level << LEVEL_SHIFT), instance_roots[instance]);
    }
}

fn push_clusters(who: u32, first: u32, count: u32) {
    let at = atomicAdd(&counts[CLUSTERS], count);
    for (var i = 0u; i < count; i++) {
        if at + i < cluster_slots { clusters[at + i] = vec2<u32>(who, first + i); }
    }
}

@compute
@workgroup_size(128) // 8 threads a node, 16 nodes a workgroup
fn cull_nodes(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = id.x >> 3u;
    let child = id.x & 7u;
    if n >= min(atomicLoad(&counts[NODES + constants.half_read]), node_slots) { return; }
    let entry = nodes[constants.half_read * node_slots + n];
    let level = entry.x >> LEVEL_SHIFT;
    let instance = entry.x & INSTANCE;
    let world_from_local = affine3_to_square(instances[instance].world_from_local);
    let scale = scale_of(world_from_local);
    let allowed = allowed(level, instance_box(level, world_from_local, instance_aabbs[instance], instance));
    let node = &bvh[entry.y];

    // (the coarsest level at once, where that is enough: `cull_bvh.wesl`)
    let shortcut = (*node)._padding.x;
    if shortcut != 0u {
        let coarse = &bvh[entry.y + shortcut];
        var enough = true;
        for (var i = 0u; i < 8u; i++) {
            if extractBits((*coarse).child_counts[i >> 2u], (i & 3u) * 8u, 8u) == 0u { continue; }
            var group = (*coarse).aabbs[i];
            if !unseen(get_aabb_error(&group), scale, allowed) { enough = false; }
        }
        if enough {
            let count = extractBits((*coarse).child_counts[child >> 2u], (child & 3u) * 8u, 8u);
            if count == 0u { return; }
            var group = (*coarse).aabbs[child];
            push_clusters(entry.x, get_aabb_child_offset(&group), count);
            return;
        }
    }

    let count = extractBits((*node).child_counts[child >> 2u], (child & 3u) * 8u, 8u);
    if count == 0u { return; }
    var group = (*node).aabbs[child];
    // (what comes of it is coarse enough already)
    if unseen(get_aabb_error(&group), scale, allowed) { return; }
    let box = instance_box(level, world_from_local, get_aabb(&group), instance);
    if !touches(level, box) || behind(level, box) { return; }
    let first = get_aabb_child_offset(&group);
    if count == 255u {
        let at = atomicAdd(&counts[NODES + 1u - constants.half_read], 1u);
        if at < node_slots { nodes[(1u - constants.half_read) * node_slots + at] = vec2<u32>(entry.x, first); }
    } else {
        push_clusters(entry.x, first, count);
    }
}

@compute
@workgroup_size(128)
fn cull_clusters(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= min(atomicLoad(&counts[CLUSTERS]), cluster_slots) { return; }
    let entry = clusters[id.x];
    let level = entry.x >> LEVEL_SHIFT;
    let instance = entry.x & INSTANCE;
    let world_from_local = affine3_to_square(instances[instance].world_from_local);
    let scale = scale_of(world_from_local);
    var data = cull_data[entry.y].aabb;
    let error = get_aabb_error(&data);
    let allowed = allowed(level, instance_box(level, world_from_local, instance_aabbs[instance], instance));
    if !unseen(error, scale, allowed) { return; }
    let box = instance_box(level, world_from_local, get_aabb(&data), instance);
    if !touches(level, box) || behind(level, box) { return; }

    // How much of it there is: as `cull_clusters.wesl` has it for a shadow map
    let two_sided = (instances[instance].flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) != 0u;
    let code = get_aabb_child_offset(&data);
    let kind = code >> 29u;
    let casts = code == (MESHLET_FADE_SHADE << 29u);
    let crown = casts || kind == MESHLET_FADE_PIXELS;
    var fade = MESHLET_FADE_NONE;
    var share = 1.0;
    if code != 0u && !casts {
        fade = kind;
        let kept = kind == MESHLET_FADE_KEPT_PIECES;
        let between = vec2<f32>(f32(extractBits(code, 15u, select(14u, 12u, kept))), f32(extractBits(code, 0u, 15u))) / 2048.0;
        let tolerated = (allowed + MESHLET_ERROR_FLOOR) / scale;
        if kind == MESHLET_FADE_PIXELS {
            share = smoothstep(between.x, between.y, tolerated);
        } else if kind == MESHLET_FADE_SHADE {
            let left = smoothstep(between.y * MESHLET_LEAF_LEVELS_MEET, between.y, tolerated);
            if left > 0.997 { return; }
            fade = select(MESHLET_FADE_NONE, MESHLET_FADE_PIXELS_OUT, left > 0.003);
            share = left;
        } else {
            let halvings = select(kind - MESHLET_FADE_PIECES, extractBits(code, 27u, 2u), kept);
            var left = 0.0;
            if kept {
                left = foliage_share(tolerated, between);
            } else {
                left = 1.4286 * (1.0 - smoothstep(0.5, 2.0, tolerated / between.x));
                fade = MESHLET_FADE_KEPT_PIECES;
            }
            share = left * f32(1u << halvings);
        }
    }
    let here = instance_share(instance, world_from_local);
    if here < 1.0 && fade != MESHLET_FADE_PIXELS_OUT {
        share *= here;
        fade = max(fade, MESHLET_FADE_PIXELS);
    }
    if fade != MESHLET_FADE_PIXELS_OUT && share < 0.003 { return; }
    if fade == MESHLET_FADE_PIXELS && share > 0.997 { fade = MESHLET_FADE_NONE; }
    if fade == MESHLET_FADE_NONE {
        // (further from the light by its error, or it would stand in its own shade)
        var offset = error * length(world_from_local[1].xyz);
        if crown {
            offset = max(offset - 0.3, MESHLET_CROWN_DEPTH);
        } else if two_sided {
            offset = min(offset, 0.05);
        }
        share = saturate(offset * 0.5);
    }

    let packed = pack_raster_cluster(instance, entry.y, fade, share, crown);
    let texels = 2.0 * max(box.reach.x, box.reach.y) / texel_size(level);
    // (leaves in software however large their cluster: it is a large box of small triangles. A crown's closed
    // surface is of larger ones, which the hardware fills faster when they are very large)
    if texels <= select(software_texels, select(software_leaf_texels, software_crown_texels, crown), two_sided) {
        let at = atomicAdd(&counts[SOFTWARE], 1u);
        if at < raster_slots { raster[at] = ShadowCluster(packed.instance_id, packed.offset, level); }
    } else {
        // (from the other end of the list)
        let at = atomicAdd(&counts[HARDWARE], 1u);
        if at < raster_slots { raster[raster_slots - 1u - at] = ShadowCluster(packed.instance_id, packed.offset, level); }
    }
}
