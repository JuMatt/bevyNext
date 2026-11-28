// Prepass (depth, normals, motion vectors) of the `tahiti` ocean (`trade_wind_ocean.wesl`): the
// flat sea level, without the waves (they move it by well under a metre, which depth-based
// effects and temporal anti-aliasing do not notice).

import bevy_pbr::{
    render::{
        mesh_functions,
        view_transformations::position_world_to_clip,
        mesh_view_bindings::view,
    },
    prepass::{
        bindings as prepass_bindings,
        io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    },
};

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
    }
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    // The grid follows the camera but the sea does not move: a point keeps its world position
    @if(MOTION_VECTOR_PREPASS)
    out.previous_world_position = world;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(0.5, 1.0, 0.5, 1.0);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
@if(MOTION_VECTOR_PREPASS) {
    let clip_t = view.unjittered_clip_from_world * in.world_position;
    let previous_t = prepass_bindings::previous_view_uniforms.unjittered_clip_from_world * in.previous_world_position;
    out.motion_vector = (clip_t.xy / clip_t.w - previous_t.xy / previous_t.w) * vec2(0.5, -0.5);
}
    return out;
}
