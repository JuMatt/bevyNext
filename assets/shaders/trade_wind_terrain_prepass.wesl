// Prepass (depth, shadows) vertex shader of the `tahiti` terrain: the same canopy sinking as
// `trade_wind_terrain.wesl`, so shadows and depth match what is drawn.

import bevy_pbr::{
    render::{
        mesh_functions,
        view_transformations::position_world_to_clip,
        mesh_view_bindings::view,
    },
    prepass::io::{Vertex, VertexOutput, decompress_vertex},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fade: vec4<f32>;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    // Shadow views see the canopy as the main camera does: distance to the main camera is not
    // known here, so the canopy sinks around the shadow view's own centre (close enough for
    // the camera-centred cascades)
    let canopy = vertex.uv_b.x;
    let distance = length(world.xz - view.world_position.xz);
    world.y -= canopy * (1.0 - smoothstep(fade.x, fade.y, distance));
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A)
    out.uv = vertex.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}
