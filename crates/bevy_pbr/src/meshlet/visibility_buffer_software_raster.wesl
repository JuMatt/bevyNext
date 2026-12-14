//! Compute shader for rasterizing small clusters into a visibility buffer.

@if(MESHLET_VISIBILITY_BUFFER_STORAGE)
import package::meshlet::bindings::meshlet_visibility_buffer_atomic_max;
import package::{
    meshlet::bindings::{
        meshlet_cluster_meshlet_ids,
        meshlets,
        meshlet_cluster_instance_ids,
        meshlet_instance_uniforms,
        meshlet_raster_clusters,
        meshlet_previous_raster_counts,
        meshlet_software_raster_cluster_count,
        meshlet_visibility_buffer,
        view,
        get_meshlet_vertex_count,
        get_meshlet_triangle_count,
        get_meshlet_vertex_id,
        get_meshlet_vertex_position,
        meshlet_wind_offset,
        MESHLET_FADE_NONE,
        MESHLET_FADE_PIXELS,
        MESHLET_FADE_PIXELS_OUT,
        fades_in_pieces,
        raster_instance,
        raster_meshlet,
        raster_crown,
        raster_fade,
        raster_share,
        meshlet_piece_scale,
        share_has_pixel,
        share_anchor,
        SHARE_FIXED,
        MESHLET_CROWN_DEPTH,
    },
    render::{
        mesh_functions::mesh_position_local_to_world,
        mesh_types::MESH_FLAGS_MESHLET_TWO_SIDED_BIT,
        view_transformations::ndc_to_uv,
    },
};
import bevy_render::maths::affine3_to_square;

/// Seconds, for `meshlet_wind_offset`.
var<immediate> meshlet_wind_time: f32;

// TODO: Fixed-point math and top-left rule

var<workgroup> viewport_vertices: array<vec3f, 256>;

/// Whether the cluster is drawn on a share of its pixels (`MESHLET_FADE_PIXELS`), or on all but those
/// (`MESHLET_FADE_PIXELS_OUT`), and that share.
var<private> grained: bool = false;
var<private> grain_out: bool = false;
var<private> pixel_share: f32 = 1.0;
/// Where the grain of that share begins, and the frame it is of (`share_has_pixel`).
var<private> grain_anchor: vec2<f32>;
var<private> grain_frame: u32;

@compute
@workgroup_size(128, 1, 1) // 128 threads per workgroup, 1-2 vertices per thread, 1 triangle per thread, 1 cluster per workgroup
fn rasterize_cluster(
    @builtin(workgroup_id) workgroup_id: vec3<u32>,
    @builtin(local_invocation_index) local_invocation_index: u32,
    @if(MESHLET_2D_DISPATCH)
    @builtin(num_workgroups) num_workgroups: vec3<u32>,
) {
    var workgroup_id_1d = workgroup_id.x;

@if(MESHLET_2D_DISPATCH) {
    workgroup_id_1d += workgroup_id.y * num_workgroups.x;
    if workgroup_id_1d >= meshlet_software_raster_cluster_count { return; }
}

    let cluster_id = workgroup_id_1d + meshlet_previous_raster_counts[0];
    let cluster = meshlet_raster_clusters[cluster_id];
    var meshlet = meshlets[raster_meshlet(cluster)];
    let fade = raster_fade(cluster);
    let share = raster_share(cluster);
    let pieces = get_meshlet_triangle_count(&meshlet) / 2u;
    // (in a shadow map: how far from the light the cluster is put for its error, 2 m at most)
    var caster_offset = 0.0;
    if fade == MESHLET_FADE_NONE && view.clip_from_view[3][3] == 1.0 {
        caster_offset = share * 2.0 * view.clip_from_view[2][2];
    }
    // (a crown's surface on its way in)
    if fade == MESHLET_FADE_PIXELS && raster_crown(cluster) && view.clip_from_view[3][3] == 1.0 {
        caster_offset = MESHLET_CROWN_DEPTH * view.clip_from_view[2][2];
    }

    let instance_uniform = meshlet_instance_uniforms[raster_instance(cluster)];
    let world_from_local = affine3_to_square(instance_uniform.world_from_local);

    // Load and project 1 vertex per thread, and then again if there are more than 128 vertices in the meshlet
    for (var i = 0u; i <= 128u; i += 128u) {
        let vertex_id = local_invocation_index + i;
        if vertex_id < get_meshlet_vertex_count(&meshlet) {
            var vertex_position = get_meshlet_vertex_position(&meshlet, vertex_id);
            if fades_in_pieces(fade) {
                // A leaf on its way out shrinks into its stem, its first point
                let scale = meshlet_piece_scale(fade, share, vertex_id >> 2u, pieces);
                if scale <= 0.0 { continue; }
                let stem = get_meshlet_vertex_position(&meshlet, vertex_id & ~3u);
                vertex_position = stem + (vertex_position - stem) * scale;
            }

            // Project vertex to viewport space
            let local_world_position = mesh_position_local_to_world(world_from_local, vec4(vertex_position, 1.0)).xyz;
            let world_position = local_world_position
                + meshlet_wind_offset(instance_uniform, local_world_position, meshlet_wind_time);
            let clip_position = view.clip_from_world * vec4(world_position, 1.0);
            let ndc_position = clip_position.xyz / clip_position.w;
            let viewport_position_xy = ndc_to_uv(ndc_position.xy) * view.viewport.zw;

            // Write vertex to workgroup shared memory
            viewport_vertices[vertex_id] = vec3(viewport_position_xy, ndc_position.z - caster_offset);
        }
    }
    workgroupBarrier();

    // Load 1 triangle's worth of vertex data per thread
    let triangle_id = local_invocation_index;
    if triangle_id >= get_meshlet_triangle_count(&meshlet) { return; }
    if fades_in_pieces(fade) && meshlet_piece_scale(fade, share, triangle_id >> 1u, pieces) <= 0.0 { return; }
    if fade == MESHLET_FADE_PIXELS || fade == MESHLET_FADE_PIXELS_OUT {
        grained = true;
        grain_out = fade == MESHLET_FADE_PIXELS_OUT;
        pixel_share = share;
        grain_frame = view.frame_count;
        if view.clip_from_view[3][3] == 1.0 {
            grain_frame = SHARE_FIXED;
            grain_anchor = share_anchor(view.clip_from_world, view.viewport.zw);
        }
    }
    let index_ids = meshlet.start_index_id + (triangle_id * 3u) + vec3(0u, 1u, 2u);
    let vertex_ids = vec3(get_meshlet_vertex_id(index_ids[0]), get_meshlet_vertex_id(index_ids[1]), get_meshlet_vertex_id(index_ids[2]));
    let vertex_0 = viewport_vertices[vertex_ids[2]];
    var vertex_1 = viewport_vertices[vertex_ids[1]];
    var vertex_2 = viewport_vertices[vertex_ids[0]];
    let packed_ids = (cluster_id << 7u) | triangle_id;

    // Backface culling. Two-sided instances instead turn back-facing triangles around.
    var triangle_double_area = edge_function(vertex_0.xy, vertex_1.xy, vertex_2.xy);
    if triangle_double_area < 0.0 && (instance_uniform.flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) != 0u {
        let vertex_swap = vertex_1;
        vertex_1 = vertex_2;
        vertex_2 = vertex_swap;
        triangle_double_area = -triangle_double_area;
    }
    if triangle_double_area <= 0.0 { return; }

    // Setup triangle gradients
    let w_x = vec3(vertex_1.y - vertex_2.y, vertex_2.y - vertex_0.y, vertex_0.y - vertex_1.y);
    let w_y = vec3(vertex_2.x - vertex_1.x, vertex_0.x - vertex_2.x, vertex_1.x - vertex_0.x);
    let vertices_z = vec3(vertex_0.z, vertex_1.z, vertex_2.z) / triangle_double_area;
    let z_x = dot(vertices_z, w_x);
    let z_y = dot(vertices_z, w_y);

    // Compute triangle bounding box
    var min_x = floor(min3(vertex_0.x, vertex_1.x, vertex_2.x));
    var min_y = floor(min3(vertex_0.y, vertex_1.y, vertex_2.y));
    var max_x = ceil(max3(vertex_0.x, vertex_1.x, vertex_2.x));
    var max_y = ceil(max3(vertex_0.y, vertex_1.y, vertex_2.y));
    min_x = max(min_x, 0.0);
    min_y = max(min_y, 0.0);
    max_x = min(max_x, view.viewport.z - 1.0);
    max_y = min(max_y, view.viewport.w - 1.0);

    // Setup initial triangle equations
    let starting_pixel = vec2(min_x, min_y) + 0.5;
    var w_row = vec3(
        edge_function(vertex_1.xy, vertex_2.xy, starting_pixel),
        edge_function(vertex_2.xy, vertex_0.xy, starting_pixel),
        edge_function(vertex_0.xy, vertex_1.xy, starting_pixel),
    );
    var z_row = dot(vertices_z, w_row);

    // Rasterize triangle
    if subgroupAny(max_x - min_x > 4.0) {
        // Scanline setup
        let edge_012 = -w_x;
        let open_edge = edge_012 < vec3(0.0);
        let inverse_edge_012 = select(1.0 / edge_012, vec3(1e8), edge_012 == vec3(0.0));
        let max_x_diff = vec3(max_x - min_x);
        for (var y = min_y; y <= max_y; y += 1.0) {
            // Calculate start and end X interval for pixels in this row within the triangle
            let cross_x = w_row * inverse_edge_012;
            let min_x2 = select(vec3(0.0), cross_x, open_edge);
            let max_x2 = select(cross_x, max_x_diff, open_edge);
            var x0 = ceil(max3(min_x2[0], min_x2[1], min_x2[2]));
            var x1 = min3(max_x2[0], max_x2[1], max_x2[2]);

            var w = w_row + w_x * x0;
            var z = z_row + z_x * x0;
            x0 += min_x;
            x1 += min_x;

            // Iterate scanline X interval
            for (var x = x0; x <= x1; x += 1.0) {
                // Check if point at pixel is within triangle (TODO: this shouldn't be needed, but there's bugs without it)
                if min3(w[0], w[1], w[2]) >= 0.0 {
                    write_visibility_buffer_pixel(x, y, z, packed_ids);
                }

                // Increment triangle equations along the X-axis
                w += w_x;
                z += z_x;
            }

            // Increment triangle equations along the Y-axis
            w_row += w_y;
            z_row += z_y;
        }
    } else {
        // Iterate over every pixel in the triangle's bounding box
        for (var y = min_y; y <= max_y; y += 1.0) {
            var w = w_row;
            var z = z_row;

            for (var x = min_x; x <= max_x; x += 1.0) {
                // Check if point at pixel is within triangle
                if min3(w[0], w[1], w[2]) >= 0.0 {
                    write_visibility_buffer_pixel(x, y, z, packed_ids);
                }

                // Increment triangle equations along the X-axis
                w += w_x;
                z += z_x;
            }

            // Increment triangle equations along the Y-axis
            w_row += w_y;
            z_row += z_y;
        }
    }
}

fn write_visibility_buffer_pixel(x: f32, y: f32, z: f32, packed_ids: u32) {
    if grained && share_has_pixel(vec2<f32>(x, y), pixel_share, grain_anchor, grain_frame) == grain_out { return; }
    // (what lies past the far end of a shadow map is no caster in it. Its depth is below 0, and the
    // sign's bit made that the greatest of all to the atomic below: wherever a tree crossed the
    // far plane, everything between it and the sun lost its shadow, along a line that moved with the
    // camera)
    let depth = bitcast<u32>(max(z, 0.0));
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    let visibility = (u64(depth) << 32u) | u64(packed_ids);
    @else
    let visibility = depth;
    @if(MESHLET_VISIBILITY_BUFFER_STORAGE)
    meshlet_visibility_buffer_atomic_max(vec2(u32(x), u32(y)), visibility);
    @else
    textureAtomicMax(meshlet_visibility_buffer, vec2(u32(x), u32(y)), visibility);
}

fn edge_function(a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    return (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
}

fn min3(a: f32, b: f32, c: f32) -> f32 {
    return min(a, min(b, c));
}

fn max3(a: f32, b: f32, c: f32) -> f32 {
    return max(a, max(b, c));
}
