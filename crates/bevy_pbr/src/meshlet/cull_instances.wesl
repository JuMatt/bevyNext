//! Coarse-to-fine culling down to the root of each instance's BVH.
//!
//! `cull_cells` tests whole cells of instances against the frustum and the depth pyramid, and
//! splits each surviving cell into chunks of `MESHLET_CELL_CHUNK_SIZE` instances.
//! `cull_instance_chunks` then tests each instance of those chunks, one workgroup per chunk.
//!
//! In the first pass, cells and instances that look hidden behind last frame's depth pyramid
//! are kept as candidates for the second pass, which tests them again against this frame's.
//! The second pass runs `cull_cells` on cell candidates, `cull_instance_chunks` on the chunks
//! that produces, and `cull_instance_candidates` on instance candidates.

import package::meshlet::bindings::{
    InstancedOffset,
    MeshletAabb,
    MESHLET_CELL_CHUNK_SIZE,
    constants,
    view,
    meshlet_instance_uniforms,
    meshlet_cells,
    meshlet_view_cell_visibility,
    meshlet_instance_aabbs,
    meshlet_instance_bvh_root_nodes,
    meshlet_bvh_cull_count_write,
    meshlet_bvh_cull_dispatch,
    meshlet_bvh_cull_queue,
    meshlet_chunk_count,
    meshlet_chunk_dispatch,
    meshlet_chunk_queue,
    meshlet_second_pass_instance_count,
    meshlet_second_pass_instance_candidates,
    meshlet_second_pass_cell_count,
    meshlet_second_pass_cell_candidates,
};
@if(MESHLET_FIRST_CULLING_PASS)
import package::meshlet::bindings::{
    meshlet_second_pass_instance_dispatch,
    meshlet_second_pass_cell_dispatch,
};
import package::meshlet::cull_shared::{
    aabb_in_frustum,
    world_aabb_in_frustum,
    should_occlusion_cull_aabb,
    should_occlusion_cull_world_aabb,
    instance_share,
};
import bevy_render::maths::affine3_to_square;

fn cell_count() -> u32 {
    @if(MESHLET_FIRST_CULLING_PASS)
    return constants.scene_cell_count;
    @else
    return meshlet_second_pass_cell_count;
}

fn map_cell_id(id: u32) -> u32 {
    @if(MESHLET_FIRST_CULLING_PASS)
    return id;
    @else
    return meshlet_second_pass_cell_candidates[id];
}

fn cell_hidden_in_view(cell_id: u32) -> bool {
    let packed_visibility = meshlet_view_cell_visibility[cell_id >> 5u];
    return bool(extractBits(packed_visibility, cell_id & 31u, 1u));
}

@compute
@workgroup_size(128, 1, 1) // 1 cell per thread
fn cull_cells(@builtin(global_invocation_id) global_invocation_id: vec3<u32>) {
    let dispatch_id = global_invocation_id.x;
    if dispatch_id >= cell_count() { return; }

    let cell_id = map_cell_id(dispatch_id);
    let cell = meshlet_cells[cell_id];
    let aabb = MeshletAabb(cell.center, cell.half_extent);

    // Visibility and frustum cull, but only in the first pass
    @if(MESHLET_FIRST_CULLING_PASS)
    if cell_hidden_in_view(cell_id) || !world_aabb_in_frustum(aabb) { return; }

    // If this cell was occluded, push it to the second pass to check against this frame's HZB
    if should_occlusion_cull_world_aabb(aabb) {
@if(MESHLET_FIRST_CULLING_PASS) {
        let id = atomicAdd(&meshlet_second_pass_cell_count, 1u);
        // (never past the list, whatever the count says: see `push_bvh_root`)
        if id >= arrayLength(&meshlet_second_pass_cell_candidates) {
            atomicSub(&meshlet_second_pass_cell_count, 1u);
            return;
        }
        meshlet_second_pass_cell_candidates[id] = cell_id;
        if ((id & 127u) == 0u) {
            atomicAdd(&meshlet_second_pass_cell_dispatch.x, 1u);
        }
}
        return;
    }

    // Hand the cell's instances to the instance cull, a chunk per workgroup
    let chunks = (cell.instance_count + MESHLET_CELL_CHUNK_SIZE - 1u) / MESHLET_CELL_CHUNK_SIZE;
    let first = atomicAdd(&meshlet_chunk_count, chunks);
    let end = min(first + chunks, constants.chunk_capacity);
    if first >= end { return; }
    for (var i = first; i < end; i++) {
        meshlet_chunk_queue[i] = vec2<u32>(cell_id, (i - first) * MESHLET_CELL_CHUNK_SIZE);
    }
    atomicAdd(&meshlet_chunk_dispatch.x, end - first);
}

@compute
@workgroup_size(128, 1, 1) // 1 chunk per workgroup, 1 instance per thread
fn cull_instance_chunks(
    @builtin(workgroup_id) workgroup_id: vec3<u32>,
    @builtin(local_invocation_index) local_index: u32,
) {
    let chunk = meshlet_chunk_queue[workgroup_id.x];
    let cell = meshlet_cells[chunk.x];
    let offset = chunk.y + local_index;
    if offset >= cell.instance_count { return; }
    let instance_id = cell.first_instance + offset;

    let aabb = meshlet_instance_aabbs[instance_id];
    if !aabb_in_frustum(aabb, instance_id) { return; }

    // Not there yet at this distance (`MeshletFade`; a shadow view's camera is not known here: its
    // clusters are judged one by one)
    let world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local);
    if view.clip_from_view[3][3] != 1.0 {
        if instance_share(instance_id, distance(world_from_local[3].xyz, view.world_position)) <= 0.0 { return; }
    } else if meshlet_instance_uniforms[instance_id].first_vertex_index != 0u {
        // Plants that come in with distance are left out of a shadow map that has them some two
        // texels wide or less: there only where the camera has been near, and not to be seen
        let half_side = max(aabb.half_extent.x * length(world_from_local[0]), aabb.half_extent.z * length(world_from_local[2]));
        if half_side * view.clip_from_view[0][0] * view.viewport.z * 0.5 < 1.1 { return; }
    }

    // If this instance was occluded, push it to the second pass to check against this frame's HZB
    if should_occlusion_cull_aabb(aabb, instance_id) {
@if(MESHLET_FIRST_CULLING_PASS) {
        let id = atomicAdd(&meshlet_second_pass_instance_count, 1u);
        if id >= arrayLength(&meshlet_second_pass_instance_candidates) {
            atomicSub(&meshlet_second_pass_instance_count, 1u);
            return;
        }
        meshlet_second_pass_instance_candidates[id] = instance_id;
        if ((id & 127u) == 0u) {
            atomicAdd(&meshlet_second_pass_instance_dispatch.x, 1u);
        }
}
        return;
    }

    push_bvh_root(instance_id);
}

@if(!MESHLET_FIRST_CULLING_PASS)
@compute
@workgroup_size(128, 1, 1) // 1 instance per thread
fn cull_instance_candidates(@builtin(global_invocation_id) global_invocation_id: vec3<u32>) {
    let dispatch_id = global_invocation_id.x;
    if dispatch_id >= meshlet_second_pass_instance_count { return; }

    let instance_id = meshlet_second_pass_instance_candidates[dispatch_id];
    let aabb = meshlet_instance_aabbs[instance_id];
    if should_occlusion_cull_aabb(aabb, instance_id) { return; }

    push_bvh_root(instance_id);
}

fn push_bvh_root(instance_id: u32) {
    let root_node = meshlet_instance_bvh_root_nodes[instance_id];
    let id = atomicAdd(&meshlet_bvh_cull_count_write, 1u);
    // Out of slots: drop the instance rather than write past the queue (see `cull_bvh`)
    if id > constants.rightmost_slot {
        atomicSub(&meshlet_bvh_cull_count_write, 1u);
        return;
    }
    meshlet_bvh_cull_queue[id] = InstancedOffset(instance_id, root_node);
    if ((id & 15u) == 0u) {
        atomicAdd(&meshlet_bvh_cull_dispatch.x, 1u);
    }
}
