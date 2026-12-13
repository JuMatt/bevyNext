// Prepass (depth, normals, motion) of the seabirds, flown as `trade_wind_seabirds.wesl` flies them;
// where each was at the last frame is worked out too, so that the temporal scaler follows them.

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
import super::trade_wind_seabird_flight::{flying, clock};

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    var normal = vec3<f32>(0.0, 1.0, 0.0);
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
        normal = vertex.normal;
    }
    let kind = i32(vertex.uv_b.x + 0.5);
    let bird = flying(vertex.position, normal, vertex.uv.x, vertex.uv.y, kind, vertex.uv_b.y, clock.x);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(bird.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A)
    out.uv = vec2<f32>(0.5);
    @if(VERTEX_UVS_B)
    out.uv_b = vec2<f32>(0.5);
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = bird.normal;
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    @if(MOTION_VECTOR_PREPASS) {
    let before = flying(vertex.position, normal, vertex.uv.x, vertex.uv.y, kind, vertex.uv_b.y, clock.y);
    let previous = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(previous, vec4<f32>(before.position, 1.0));
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(in.world_normal * 0.5 + vec3(0.5), 1.0);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
@if(MOTION_VECTOR_PREPASS) {
    let clip_t = view.unjittered_clip_from_world * in.world_position;
    let previous_t = prepass_bindings::previous_view_uniforms.unjittered_clip_from_world * in.previous_world_position;
    out.motion_vector = (clip_t.xy / clip_t.w - previous_t.xy / previous_t.w) * vec2(0.5, -0.5);
}
    return out;
}
