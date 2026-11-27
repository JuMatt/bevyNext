// Vertex shader of the `tahiti` terrain (`examples/3d/meshlet_forest/tahiti.rs`).
//
// The terrain carries the forest canopy as bumps (its height above the ground is in the second
// UV set's x). Near the camera, where real trees stand, the canopy sinks back to the ground and
// darkens to the forest floor, so the far forest hands over to the trees without a seam.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::view,
};

/// x: distance where the canopy starts to rise, y: where it is full, in metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fade: vec4<f32>;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    let canopy = vertex.uv_b.x;
    let distance = length(world.xz - view.world_position.xz);
    let rise = smoothstep(fade.x, fade.y, distance);
    world.y -= canopy * (1.0 - rise);
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    // Under the trees: the forest floor, undergrowth a little darker and yellower than the
    // canopy it replaces
    let under = select(0.0, 1.0 - rise, canopy > 0.0);
    let floor = vertex.color.rgb * vec3<f32>(1.05, 1.0, 0.8);
    out.color = vec4<f32>(mix(vertex.color.rgb, floor, under), vertex.color.a);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}
