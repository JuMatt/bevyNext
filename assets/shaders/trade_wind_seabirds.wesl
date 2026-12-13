// The seabirds (`meshlet_forest/seabirds.rs`): a colony in one mesh, each bird flown here.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
};
import super::trade_wind_seabird_flight::{flying, clock};

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let bird = flying(vertex.position, vertex.normal, vertex.uv.x, vertex.uv.y, i32(vertex.uv_b.x + 0.5), vertex.uv_b.y, clock.x);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(bird.position, 1.0));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = bird.normal;
    @if(VERTEX_UVS_A)
    out.uv = vec2<f32>(0.5);
    @if(VERTEX_UVS_B)
    out.uv_b = vec2<f32>(0.5);
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}
