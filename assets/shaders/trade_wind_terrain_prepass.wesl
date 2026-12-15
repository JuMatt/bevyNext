// Prepass (depth, shadows) vertex shader of the `tahiti` terrain: the same canopy sinking as
// `trade_wind_terrain.wesl`, so shadows and depth match what is drawn.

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
import super::trade_wind_ground::{ground_level, ground_point, ground_normal};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fade: vec4<f32>;
/// The fine patch's inner rectangle (min x, min z, max x, max z).
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> fine_patch: vec4<f32>;

const UNDER: f32 = 0.0;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    // Shadow views see the canopy as the main camera does: distance to the main camera is not
    // known here, so the canopy sinks around the shadow view's own centre (close enough for
    // the camera-centred cascades)
    let level = ground_level(mesh_functions::get_tag(vertex_in.instance_index), world.xyz, view.world_position);
    let ground = ground_point(vertex.uv, vertex.uv_b, level);
    world = vec4<f32>(world.xyz + ground.shift, 1.0);
    let canopy = ground.canopy;
    let distance = length(world.xz - view.world_position.xz);
    // (statement for statement as in `trade_wind_terrain.wesl`: see the note there)
    let under_canopy = smoothstep(fade.z, fade.w, distance);
    let rise = mix(under_canopy * UNDER, 1.0, smoothstep(fade.x, fade.y, distance));
    world.y -= canopy * (1.0 - rise);
    // Chunk vertices under the fine patch go well below it, out of sight
    let in_patch = all(world.xz > fine_patch.xy) && all(world.xz < fine_patch.zw);
    if in_patch && !ground.of_patch {
        world.y -= 60.0;
    }
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A)
    out.uv = vertex.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = vec2<f32>(canopy, ground.share);
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(ground_normal(vertex.normal, level), vertex_in.instance_index);
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    // The terrain does not move: last frame's position is this frame's (the canopy's sinking
    // follows the camera slowly enough to ignore)
    @if(MOTION_VECTOR_PREPASS)
    out.previous_world_position = world;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

/// The terrain's own prepass fragment: normals and motion vectors, as Bevy's default prepass
/// shader writes them. (Bevy's StandardMaterial prepass fragment, which the extended material
/// would otherwise use, failed to build with this vertex shader.)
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
