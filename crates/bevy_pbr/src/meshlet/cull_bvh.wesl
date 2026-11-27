import package::meshlet::bindings::{
    InstancedOffset,
    get_aabb,
    get_aabb_error,
    get_aabb_child_offset,
    constants,
    meshlet_bvh_nodes,
    meshlet_bvh_cull_count_read,
    meshlet_bvh_cull_count_write,
    meshlet_bvh_cull_dispatch,
    meshlet_bvh_cull_queue,
    meshlet_meshlet_cull_count_early,
    meshlet_meshlet_cull_count_late,
    meshlet_meshlet_cull_dispatch_early,
    meshlet_meshlet_cull_dispatch_late,
    meshlet_meshlet_cull_queue,
    meshlet_second_pass_bvh_count,
    meshlet_second_pass_bvh_dispatch,
    meshlet_second_pass_bvh_queue,
};
import package::meshlet::cull_shared::{
    lod_error_is_imperceptible,
    aabb_in_frustum,
    should_occlusion_cull_aabb,
};

// Every queue here holds `rightmost_slot + 1` entries and nothing used to check it: with more
// nodes or clusters in view than that, writes landed outside the buffers and corrupted other
// GPU memory (garbage triangles, black frames, stalls up to GPU timeouts). Each write now
// checks its index; past the end the counter is taken back and the item is dropped, so an
// overflowing frame only loses geometry.

/// Reserves `count` entries of the cluster cull queue from its left end (first pass, visible
/// clusters); returns the first, or `0xFFFFFFFF` when they do not fit.
fn reserve_early(count: u32) -> u32 {
    let base = atomicAdd(&meshlet_meshlet_cull_count_early, count);
    if base + count > constants.rightmost_slot + 1u {
        atomicSub(&meshlet_meshlet_cull_count_early, count);
        return 0xFFFFFFFFu;
    }
    return base;
}

/// Reserves `count` entries of the cluster cull queue from its right end (second pass).
fn reserve_late(count: u32) -> u32 {
    let base = atomicAdd(&meshlet_meshlet_cull_count_late, count);
    if base + count > constants.rightmost_slot + 1u {
        atomicSub(&meshlet_meshlet_cull_count_late, count);
        return 0xFFFFFFFFu;
    }
    return base;
}

/// Queues `count` clusters from `first` for cluster culling: in the first pass with the visible
/// ones (they may still be occluded, which cluster culling checks), in the second with the late.
fn push_clusters(first: InstancedOffset, count: u32) {
    var value = first;
@if(MESHLET_FIRST_CULLING_PASS) {
    let base = reserve_early(count);
    if base == 0xFFFFFFFFu { return; }
    let end = base + count;
    for (var i = base; i < end; i++) {
        meshlet_meshlet_cull_queue[i] = value;
        value.offset += 1u;
    }
    atomicMax(&meshlet_meshlet_cull_dispatch_early.x, (end + 127u) >> 7u);
} @else {
    let base = reserve_late(count);
    if base == 0xFFFFFFFFu { return; }
    let start = constants.rightmost_slot - base;
    for (var i = start; i > start - count; i--) {
        meshlet_meshlet_cull_queue[i] = value;
        value.offset += 1u;
    }
    atomicMax(&meshlet_meshlet_cull_dispatch_late.x, (base + count + 127u) >> 7u);
}
}

@compute
@workgroup_size(128, 1, 1) // 8 threads per node, 16 nodes per workgroup
fn cull_bvh(@builtin(global_invocation_id) global_invocation_id: vec3<u32>) {
    // Calculate the queue ID for this thread
    let dispatch_id = global_invocation_id.x;
    var node = dispatch_id >> 3u;
    let subnode = dispatch_id & 7u;
    if node >= meshlet_bvh_cull_count_read { return; }

    node = select(node, constants.rightmost_slot - node, constants.read_from_front == 0u);
    let instanced_offset = meshlet_bvh_cull_queue[node];
    let instance_id = instanced_offset.instance_id;
    let bvh_node = &meshlet_bvh_nodes[instanced_offset.offset];

    // Coarsest-level shortcut, on root nodes (see `bvh_with_coarsest_shortcut`): when every
    // coarsest group is detailed enough, push their clusters and skip the walk
    let shortcut = (*bvh_node)._padding.x;
    if shortcut != 0u {
        let coarse = &meshlet_bvh_nodes[instanced_offset.offset + shortcut];
        var enough = true;
        for (var i = 0u; i < 8u; i++) {
            let count = extractBits((*coarse).child_counts[i >> 2u], (i & 3u) * 8u, 8u);
            if count == 0u { continue; }
            var entry = (*coarse).aabbs[i];
            if !lod_error_is_imperceptible((*coarse).lod_bounds[i], get_aabb_error(&entry), instance_id, constants.lod_pixel_error, vec4(constants.lod_camera_x, constants.lod_camera_y, constants.lod_camera_z, constants.lod_camera_scale)) {
                enough = false;
            }
        }
        if enough {
            // Each of the node's 8 threads hands over one group
            let count = extractBits((*coarse).child_counts[subnode >> 2u], (subnode & 3u) * 8u, 8u);
            if count == 0u { return; }
            var entry = (*coarse).aabbs[subnode];
            push_clusters(InstancedOffset(instance_id, get_aabb_child_offset(&entry)), count);
            return;
        }
    }

    var aabb_error_offset = (*bvh_node).aabbs[subnode];
    let aabb = get_aabb(&aabb_error_offset);
    let parent_error = get_aabb_error(&aabb_error_offset);
    let lod_sphere = (*bvh_node).lod_bounds[subnode];

    let parent_is_imperceptible = lod_error_is_imperceptible(lod_sphere, parent_error, instance_id, constants.lod_pixel_error, vec4(constants.lod_camera_x, constants.lod_camera_y, constants.lod_camera_z, constants.lod_camera_scale));
    // Error and frustum cull, in both passes
    if parent_is_imperceptible || !aabb_in_frustum(aabb, instance_id) { return; }

    let child_offset = get_aabb_child_offset(&aabb_error_offset);
    let index = subnode >> 2u;
    let bit_offset = subnode & 3u;
    let packed_child_count = (*bvh_node).child_counts[index];
    let child_count = extractBits(packed_child_count, bit_offset * 8u, 8u);
    var value = InstancedOffset(instance_id, child_offset);

    // If we pass, try occlusion culling
    // If this node was occluded, push it's children to the second pass to check against this frame's HZB
    if should_occlusion_cull_aabb(aabb, instance_id) {
        @if(MESHLET_FIRST_CULLING_PASS)
        if child_count == 255u {
            let id = atomicAdd(&meshlet_second_pass_bvh_count, 1u);
            if id > constants.rightmost_slot {
                atomicSub(&meshlet_second_pass_bvh_count, 1u);
                return;
            }
            meshlet_second_pass_bvh_queue[id] = value;
            if ((id & 15u) == 0u) {
                atomicAdd(&meshlet_second_pass_bvh_dispatch.x, 1u);
            }
        } else {
            let base = reserve_late(child_count);
            if base == 0xFFFFFFFFu { return; }
            let start = constants.rightmost_slot - base;
            for (var i = start; i > start - child_count; i--) {
                meshlet_meshlet_cull_queue[i] = value;
                value.offset += 1u;
            }
            let req = (base + child_count + 127u) >> 7u;
            atomicMax(&meshlet_meshlet_cull_dispatch_late.x, req);
        }
        return;
    }

    // If we pass, push the children to the next BVH cull
    if child_count == 255u {
        let id = atomicAdd(&meshlet_bvh_cull_count_write, 1u);
        // The queue is read from one end while written from the other: both must fit
        if id + meshlet_bvh_cull_count_read > constants.rightmost_slot {
            atomicSub(&meshlet_bvh_cull_count_write, 1u);
            return;
        }
        let index = select(constants.rightmost_slot - id, id, constants.read_from_front == 0u);
        meshlet_bvh_cull_queue[index] = value;
        if ((id & 15u) == 0u) {
            atomicAdd(&meshlet_bvh_cull_dispatch.x, 1u);
        }
    } else {
@if(MESHLET_FIRST_CULLING_PASS) {
        let base = reserve_early(child_count);
        if base == 0xFFFFFFFFu { return; }
        let end = base + child_count;
        for (var i = base; i < end; i++) {
            meshlet_meshlet_cull_queue[i] = value;
            value.offset += 1u;
        }
        let req = (end + 127u) >> 7u;
        atomicMax(&meshlet_meshlet_cull_dispatch_early.x, req);
} @else {
        let base = reserve_late(child_count);
        if base == 0xFFFFFFFFu { return; }
        let start = constants.rightmost_slot - base;
        for (var i = start; i > start - child_count; i--) {
            meshlet_meshlet_cull_queue[i] = value;
            value.offset += 1u;
        }
        let req = (base + child_count + 127u) >> 7u;
        atomicMax(&meshlet_meshlet_cull_dispatch_late.x, req);
}
    }
}
