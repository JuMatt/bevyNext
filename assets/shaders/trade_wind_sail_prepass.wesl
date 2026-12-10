// Prepass (depth, shadows) of the canoe's sails as cloth: moved as `trade_wind_sail.wesl`
// moves them, so the depth and the shadows are those of what is drawn.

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

/// The shape of the sail and how its cloth moves: x its width (metres, half the claw's span at
/// its widest), y its height, z where its foot is (local y), w 0 a crab claw, 1 a triangle.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> shape: vec4<f32>;
/// x how full it is (0 slack, 1 drawing), y the gust (-1 to 1), z the time, w the wind's
/// strength (1 a fresh trade wind).
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> wind: vec4<f32>;

/// How far the cloth at local `p` moves out along its belly (local -z, metres) from where the
/// model has it: the belly breathing with the gusts, and waves running back through it from
/// the luff to the leech, more where it is slack, at its head and its free edge. Pinned where
/// it is laced to its spars and at its foot.
fn cloth(p: vec3<f32>) -> f32 {
    let s = clamp((p.y - shape.z) / shape.y, 0.0, 1.0);
    var half: f32;
    var lift: f32;
    if shape.w < 0.5 {
        // (the model's claw: its spars are this far out from the mast at each height)
        half = shape.x * sin(0.62 * 3.14159 * s) / 0.93;
        lift = pow(sin(3.14159 * min(s * 1.15, 1.0)), 0.6);
    } else {
        half = shape.x * s;
        lift = sin(3.14159 * min(s * 1.2, 1.0)) * s;
    }
    let t = clamp(0.5 + 0.5 * p.x / max(half, 0.05), 0.0, 1.0);
    let free = sin(3.14159 * t) * lift;
    // The belly the model has, filled more and less by the gusts
    let belly = 0.16 * 2.0 * half * free;
    let full = wind.x;
    let breathe = belly * (0.18 * wind.y * full - 0.55 * (1.0 - full));
    // Waves running across it, from the mast's side out, faster and shorter in more wind; a
    // drawing sail barely ripples, a slack one flogs
    let across = t * 2.0 * half;
    let k = 2.2 + 1.3 * wind.w;
    let speed = 5.0 + 4.0 * wind.w;
    let amplitude = free * (0.024 + 0.05 * (1.0 - full)) * (0.6 + 0.6 * s) * (0.7 + 0.5 * wind.w);
    let ripple = amplitude * (sin(k * across - speed * wind.z + 2.4 * s) + 0.45 * sin(2.3 * k * across - 2.1 * speed * wind.z + 5.0 * s));
    return breathe + ripple;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let d = cloth(vertex.position);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position - vec3<f32>(0.0, 0.0, d), 1.0));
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
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    // (the cloth moves a few centimetres a frame: last frame's place is taken as this one's)
    @if(MOTION_VECTOR_PREPASS)
    out.previous_world_position = world;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

/// The default prepass fragment's work: normals and motion vectors (as the terrain's).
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
