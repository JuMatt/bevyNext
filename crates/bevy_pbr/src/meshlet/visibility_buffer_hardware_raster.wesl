//! Vertex/fragment shader for rasterizing large clusters into a visibility buffer.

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
        meshlet_visibility_buffer,
        view,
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
    },
};
import bevy_render::maths::affine3_to_square;
struct RasterImmediates { rightmost_slot: u32, wind_time: f32 }
var<immediate> raster_immediates: RasterImmediates;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    @location(0) @interpolate(flat) packed_ids: u32,
    /// 1 where both faces of the instance are drawn.
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    @location(1) @interpolate(flat) two_sided: u32,
    /// The share of its pixels the cluster is drawn with; below 0, that of those it is not drawn on
    /// (`MESHLET_FADE_PIXELS_OUT`); above 1, all of them.
    @location(2) @interpolate(flat) pixel_share: f32,
}

@vertex
fn vertex(@builtin(instance_index) instance_index: u32, @builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let cluster_in_draw = meshlet_previous_raster_counts[1] + instance_index;
    let cluster_id = raster_immediates.rightmost_slot - cluster_in_draw;
    let cluster = meshlet_raster_clusters[cluster_id];
    var meshlet = meshlets[raster_meshlet(cluster)];
    let fade = raster_fade(cluster);
    let share = raster_share(cluster);

    let triangle_id = vertex_index / 3u;
    let triangle_count = get_meshlet_triangle_count(&meshlet);
    if triangle_id >= triangle_count { return dummy_vertex(); }
    // (a leaf on its way out shrinks into its stem, as in the software rasterizer)
    var scale = 1.0;
    if fades_in_pieces(fade) {
        scale = meshlet_piece_scale(fade, share, triangle_id >> 1u, triangle_count / 2u);
        if scale <= 0.0 { return dummy_vertex(); }
    }
    let index_id = vertex_index;
    let vertex_id = get_meshlet_vertex_id(meshlet.start_index_id + index_id);

    let instance_uniform = meshlet_instance_uniforms[raster_instance(cluster)];

    var vertex_position = get_meshlet_vertex_position(&meshlet, vertex_id);
    if fades_in_pieces(fade) {
        let stem = get_meshlet_vertex_position(&meshlet, vertex_id & ~3u);
        vertex_position = stem + (vertex_position - stem) * scale;
    }
    let world_from_local = affine3_to_square(instance_uniform.world_from_local);
    let still_position = mesh_position_local_to_world(world_from_local, vec4(vertex_position, 1.0)).xyz;
    let world_position = still_position
        + meshlet_wind_offset(instance_uniform, still_position, raster_immediates.wind_time);
    var clip_position = view.clip_from_world * vec4(world_position, 1.0);
    // (in a shadow map: as far from the light as its error, as in the software rasterizer)
    if fade == MESHLET_FADE_NONE && view.clip_from_view[3][3] == 1.0 {
        clip_position.z -= share * 2.0 * view.clip_from_view[2][2];
    }
    if fade == MESHLET_FADE_PIXELS && raster_crown(cluster) && view.clip_from_view[3][3] == 1.0 {
        clip_position.z -= MESHLET_CROWN_DEPTH * view.clip_from_view[2][2];
    }

    var pixel_share = 2.0;
    if fade == MESHLET_FADE_PIXELS { pixel_share = share; }
    if fade == MESHLET_FADE_PIXELS_OUT { pixel_share = -share; }
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    return VertexOutput(
        clip_position,
        (cluster_id << 7u) | triangle_id,
        u32((instance_uniform.flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) != 0u),
        pixel_share,
    );
    @else
    return VertexOutput(
        clip_position,
        pixel_share,
    );
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    @builtin(front_facing) is_front: bool,
) {
    // Back faces of one-sided instances, as the software rasterizer leaves them out: twigs
    // showed theirs, lit the wrong way round, until their cluster was small enough for software
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    if !is_front && vertex_output.two_sided == 0u { return; }
    if vertex_output.pixel_share <= 1.0 {
        let fixed = view.clip_from_view[3][3] == 1.0;
        var anchor = vec2<f32>(0.0);
        if fixed { anchor = share_anchor(view.clip_from_world, view.viewport.zw); }
        if share_has_pixel(floor(vertex_output.position.xy), abs(vertex_output.pixel_share), anchor, select(view.frame_count, SHARE_FIXED, fixed)) == (vertex_output.pixel_share < 0.0) { return; }
    }

    // (not below 0, past the far end of a shadow map: see the software rasterizer)
    let depth = bitcast<u32>(max(vertex_output.position.z, 0.0));
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    let visibility = (u64(depth) << 32u) | u64(vertex_output.packed_ids);
    @else
    let visibility = depth;
    @if(MESHLET_VISIBILITY_BUFFER_STORAGE)
    meshlet_visibility_buffer_atomic_max(vec2<u32>(vertex_output.position.xy), visibility);
    @else
    textureAtomicMax(meshlet_visibility_buffer, vec2<u32>(vertex_output.position.xy), visibility);
}

fn dummy_vertex() -> VertexOutput {
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    return VertexOutput(
        vec4(divide(0.0, 0.0)), // NaN vertex position
        0u,
        0u,
        1.0,
    );
    @else
    return VertexOutput(
        vec4(divide(0.0, 0.0)),
        1.0,
    );
}

/// Naga doesn't allow divide by zero literals, but this lets us work around it
fn divide(a: f32, b: f32) -> f32 {
    return a / b;
}
