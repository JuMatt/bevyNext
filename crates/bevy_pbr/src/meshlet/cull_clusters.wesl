import package::meshlet::bindings::{
    InstancedOffset,
    MESHLET_FADE_NONE,
    MESHLET_FADE_PIXELS,
    MESHLET_FADE_PIECES,
    MESHLET_FADE_KEPT_PIECES,
    MESHLET_FADE_SHADE,
    MESHLET_FADE_PIXELS_OUT,
    MESHLET_LEAF_LEVELS_MEET,
    MESHLET_CROWN_DEPTH,
    pack_raster_cluster,
    get_aabb,
    get_aabb_error,
    get_aabb_child_offset,
    constants,
    view,
    meshlet_instance_uniforms,
    meshlet_cull_data,
    meshlet_software_raster_indirect_args,
    meshlet_hardware_raster_indirect_args,
    meshlet_previous_raster_counts,
    meshlet_raster_clusters,
    meshlet_meshlet_cull_count_read,
    meshlet_meshlet_cull_count_write,
    meshlet_meshlet_cull_dispatch,
    meshlet_meshlet_cull_queue,
};
import package::meshlet::cull_shared::{
    ScreenAabb,
    project_aabb,
    lod_error_is_imperceptible,
    tolerated_error,
    foliage_share,
    loose_foliage_share,
    instance_share,
    aabb_in_frustum,
    near_plane_w,
    should_occlusion_cull_aabb,
};
import package::render::mesh_types::MESH_FLAGS_MESHLET_TWO_SIDED_BIT;
import bevy_render::maths::affine3_to_square;

/// Clusters whose screen box is at most this many pixels on each side go to the software
/// rasterizer (`MESHLET_SOFTWARE_PX`).
override software_raster_px: f32 = 128.0;
/// The same for two-sided instances, foliage: their clusters are large boxes of small, loose
/// triangles, so the box says nothing of the triangles' size (`MESHLET_SOFTWARE_LEAF_PX`).
/// In hardware each ran 384 vertices, whatever its triangles: 8 ms of a low view of a forest.
override software_raster_leaf_px: f32 = 4096.0;

@compute
@workgroup_size(128, 1, 1) // 1 cluster per thread
fn cull_clusters(@builtin(global_invocation_id) global_invocation_id: vec3<u32>) {
    if global_invocation_id.x >= meshlet_meshlet_cull_count_read { return; }

    @if(MESHLET_FIRST_CULLING_PASS)
    let meshlet_id = global_invocation_id.x;
    @else
    let meshlet_id = constants.rightmost_slot - global_invocation_id.x;
    let instanced_offset = meshlet_meshlet_cull_queue[meshlet_id];
    let instance_id = instanced_offset.instance_id;
    let cull_data = &meshlet_cull_data[instanced_offset.offset];
    var aabb_error_offset = (*cull_data).aabb;
    let aabb = get_aabb(&aabb_error_offset);
    let error = get_aabb_error(&aabb_error_offset);
    let lod_sphere = (*cull_data).lod_group_sphere;

    let lod_camera = vec4(constants.lod_camera_x, constants.lod_camera_y, constants.lod_camera_z, constants.lod_camera_scale);
    let is_imperceptible = lod_error_is_imperceptible(lod_sphere, error, instance_id, constants.lod_pixel_error, lod_camera);
    // Error and frustum cull, in both passes
    if !is_imperceptible || !aabb_in_frustum(aabb, instance_id) { return; }

    // How much of it there is here: a plant's crown comes in pixel by pixel, its leaves go one by
    // one (`MeshletFoliage`), and an instance as a whole may come in with distance (`MeshletFade`)
    var fade = MESHLET_FADE_NONE;
    var share = 1.0;
    let code = get_aabb_child_offset(&aabb_error_offset);
    let orthographic_view = view.clip_from_view[3][3] == 1.0;
    let casts = code == (MESHLET_FADE_SHADE << 29u);
    if casts && !orthographic_view { return; }
    let crown_surface = casts || (code >> 29u) == MESHLET_FADE_PIXELS;
    if code != 0u && !casts {
        fade = code >> 29u;
        let kept = fade == MESHLET_FADE_KEPT_PIECES;
        let between = vec2<f32>(f32(extractBits(code, 15u, select(14u, 12u, kept))), f32(extractBits(code, 0u, 15u))) / 2048.0;
        let tolerated = tolerated_error(lod_sphere, instance_id, constants.lod_pixel_error, lod_camera);
        let halvings = select(fade - MESHLET_FADE_PIECES, extractBits(code, 27u, 2u), kept);
        if fade == MESHLET_FADE_PIXELS {
            share = smoothstep(between.x, between.y, tolerated);
        } else if fade == MESHLET_FADE_SHADE {
            // A level of single leaves: in over the one before it, out under the next
            let left = smoothstep(between.y * MESHLET_LEAF_LEVELS_MEET, between.y, tolerated);
            if left > 0.003 {
                if left > 0.997 { return; }
                fade = MESHLET_FADE_PIXELS_OUT;
                share = left;
            } else {
                fade = MESHLET_FADE_PIXELS;
                share = smoothstep(between.x * MESHLET_LEAF_LEVELS_MEET, between.x, tolerated);
            }
        } else if halvings == 0u && tolerated < between.x && !orthographic_view {
            // (the same for the last of them, whose leaves begin to go once it is whole)
            fade = MESHLET_FADE_PIXELS;
            share = smoothstep(between.x * MESHLET_LEAF_LEVELS_MEET, between.x, tolerated);
        } else {
            var left = 0.0;
            if kept { left = foliage_share(tolerated, between); } else { left = loose_foliage_share(tolerated, between); }
            // (in a shadow map they stay as large as they are, and go early: what casts a crown's shade
            // from there on is `MeshletFoliage::shade`, or its core. Grown, their shade came and went in
            // patches as one flew)
            if orthographic_view && !kept {
                left = 1.4286 * (1.0 - smoothstep(0.5, 2.0, tolerated / between.x));
                fade = MESHLET_FADE_KEPT_PIECES;
            }
            share = left * f32(1u << halvings);
        }
    }
    // (`MeshletLodSettings::open_crowns`: over a walker's head no crown has its closed surface, its leaves and
    // branches stand against the sky. It comes in with distance, and for crowns that are not over him)
    if crown_surface && lod_camera.w < 0.0 && !orthographic_view {
        let at = (affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local) * vec4<f32>(aabb.center, 1.0)).xyz;
        let near = 1.0 - smoothstep(-0.45 * lod_camera.w, -lod_camera.w, distance(at, view.world_position));
        share *= 1.0 - near * smoothstep(-1.0, 2.0, at.y - view.world_position.y + 1.0);
    }
    // (an orthographic view without a camera to judge by is a shadow map that is kept: what is in
    // it may not hang on where the camera is)
    let eye = select(view.world_position, lod_camera.xyz, lod_camera.w > 0.0);
    var here = 1.0;
    if !orthographic_view || lod_camera.w > 0.0 {
        here = instance_share(instance_id, distance(affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local)[3].xyz, eye));
    }
    if here < 1.0 {
        // (a level of leaves on its way out comes in again by what is left of it)
        if fade == MESHLET_FADE_PIXELS_OUT {
            fade = MESHLET_FADE_PIXELS;
            share = 1.0 - share;
        }
        share *= here;
        fade = max(fade, MESHLET_FADE_PIXELS);
    }
    if share < 0.003 { return; }
    // (in a shadow map as well, by a grain fixed to the world, which its filter averages: whole
    // clusters one after the other were patches of shade that blinked over the forest whenever the
    // map was drawn again)
    if fade == MESHLET_FADE_PIXELS && share > 0.997 {
        fade = MESHLET_FADE_NONE;
    }
    // A caster drawn with some error is that much further from the light in a shadow map: its
    // surface, as far over the true one as that, would lie in its own shade, another part of it
    // at each level of detail
    // (and a plant's crown as one surface is as far behind its outer leaves as those reach, however
    // finely it is drawn: closed where leaves let light through, it took the sun from the very leaves
    // it stands for, the more the nearer the camera came)
    // (always as far, whichever of a crown's surfaces it is and whichever of their levels: from one to
    // the next the shade on a crown would jump. The leaves themselves stay where they are)
    if orthographic_view && fade == MESHLET_FADE_NONE {
        let world_scale = length(affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local)[1].xyz);
        var offset = error * world_scale;
        if crown_surface {
            offset = max(offset - 0.3, MESHLET_CROWN_DEPTH);
        } else if (meshlet_instance_uniforms[instance_id].flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) != 0u {
            offset = min(offset, 0.05);
        }
        share = saturate(offset * 0.5);
    }

    // If we pass, try occlusion culling
    // If this node was occluded, push it's children to the second pass to check against this frame's HZB
    if should_occlusion_cull_aabb(aabb, instance_id) {
@if(MESHLET_FIRST_CULLING_PASS) {
        let id = atomicAdd(&meshlet_meshlet_cull_count_write, 1u);
        // Out of slots: drop the cluster rather than write below the start of the queue
        if id > constants.rightmost_slot {
            atomicSub(&meshlet_meshlet_cull_count_write, 1u);
            return;
        }
        let value = InstancedOffset(instance_id, instanced_offset.offset);
        meshlet_meshlet_cull_queue[constants.rightmost_slot - id] = value;
        if ((id & 127u) == 0) {
            atomicAdd(&meshlet_meshlet_cull_dispatch.x, 1u);
        }
}
        return;
    }

    // If we pass, rasterize the meshlet
    // Check how big the cluster is in screen space
    let world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local);
    let clip_from_local  = view.clip_from_world * world_from_local;
    let orthographic = view.clip_from_world[3][3] == 1.0;
    let near = near_plane_w(view.clip_from_world);
    var screen_aabb = ScreenAabb(vec3<f32>(0.0), vec3<f32>(0.0));
    // (the software rasterizer does not clip: half a metre of room past the near plane, as the
    // wind moves vertices out of the box)
    var sw_raster = project_aabb(clip_from_local, select(near + 0.5, near, orthographic), aabb, &screen_aabb);
    if sw_raster {
        let aabb_size = (screen_aabb.max.xy - screen_aabb.min.xy) * view.viewport.zw;
        let two_sided = (meshlet_instance_uniforms[instance_id].flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) != 0u;
        // (leaves in software however large their cluster, in the camera's view: it is a large box of
        // small triangles. In a shadow map the far ones are crowns drawn as a few large faces, which
        // the hardware fills far faster: 9 ms of a 44 ms frame at dawn in the forest)
        let leaves = two_sided && !orthographic;
        sw_raster = all(aabb_size <= vec2<f32>(select(software_raster_px, software_raster_leaf_px, leaves)));
    }

    // Software clusters fill the raster cluster buffer from the left, hardware ones from the
    // right; past the end a cluster is dropped and its count taken back
    var buffer_slot: u32;
    if sw_raster {
        // Append this cluster to the list for software rasterization
        buffer_slot = atomicAdd(&meshlet_software_raster_indirect_args.x, 1u);
        buffer_slot += meshlet_previous_raster_counts[0];
        if buffer_slot > constants.rightmost_slot {
            atomicSub(&meshlet_software_raster_indirect_args.x, 1u);
            return;
        }
    } else {
        // Append this cluster to the list for hardware rasterization
        buffer_slot = atomicAdd(&meshlet_hardware_raster_indirect_args.instance_count, 1u);
        buffer_slot += meshlet_previous_raster_counts[1];
        if buffer_slot > constants.rightmost_slot {
            atomicSub(&meshlet_hardware_raster_indirect_args.instance_count, 1u);
            return;
        }
        buffer_slot = constants.rightmost_slot - buffer_slot;
    }
    meshlet_raster_clusters[buffer_slot] = pack_raster_cluster(instance_id, instanced_offset.offset, fade, share, crown_surface);
}
