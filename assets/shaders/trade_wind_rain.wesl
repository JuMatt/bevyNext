// The journey's rain (`meshlet_forest/journey.rs`): every drop a particle, moved here.
//
// The mesh holds a few thousand drops, each a spindle of six points that all carry the drop's
// own place in a box (0 to 1), its size and how fast it falls. From those and the time this
// shader puts the drop where it is now: falling, carried by the wind, swept about by gusts, in a
// box that goes with the eye (what leaves one side comes in at the other). Each is drawn out
// along its way past the eye, as a drop is seen in a fiftieth of a second.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{view, globals},
};

/// x: how hard it rains (0 to 1); y: the sea's height as drawn; z: seconds a drop is seen for.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: vec4<f32>;
/// xz: the wind, metres a second; w: how hard the gusts sweep it about.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> wind: vec4<f32>;
/// The eye's own velocity.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> eye_velocity: vec4<f32>;
/// rgb: the light a drop gives back; a: how much of what is behind it it hides.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> glow: vec4<f32>;

/// The box the drops fall in (its sides).
const BOX: vec3<f32> = vec3<f32>(26.0, 20.0, 26.0);

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let seed = vertex.position;
    let width = vertex.uv.x * 0.01;
    let fall = vertex.uv.y * 12.0;
    let along_share = vertex.uv_b.x;
    let turn = vertex.uv_b.y * 6.2831853;
    let t = globals.time;
    // Where it is: its own fall and the wind, and the gusts' sway (kept as a place, so the
    // drop's whole path is known from the time alone)
    let phase = vec2<f32>(seed.z * 37.0 + seed.y * 5.0, seed.x * 41.0 + seed.y * 7.0);
    let rate = vec2<f32>(0.9, 0.7);
    let reach = wind.w * 1.3;
    let sway = vec3<f32>(sin(t * rate.x + phase.x), 0.0, sin(t * rate.y + phase.y)) * reach;
    let sway_velocity = vec3<f32>(cos(t * rate.x + phase.x) * rate.x, 0.0, cos(t * rate.y + phase.y) * rate.y) * reach;
    let steady = vec3<f32>(wind.x, -fall, wind.z);
    let place = seed * BOX + steady * t + sway;
    // In the box about the eye
    let eye = view.world_position;
    let rel = (fract((place - eye) / BOX + 0.5) - 0.5) * BOX;
    var head = eye + rel;
    let velocity = steady + sway_velocity;
    // Its body, drawn out along its way past the eye
    // (only a share of the eye's own speed: all of it, and a bird flying through rain sees
    // nothing but lines rushing out of one point ahead)
    let across = velocity - eye_velocity.xyz * 0.35;
    let along = normalize(across);
    // (short: a drop with a tail, not a line; the long streaks of the first rain read as
    // scratches on the picture, worst in a flash of lightning)
    let length = clamp(length(across) * params.z, 0.05, 0.22);
    // As thin as a drop is, and where that is less than a pixel a pixel wide and as much fainter
    // (drawn three times life size, to be seen at all, they were shards)
    let pixel = distance(head, eye) / (0.5 * view.viewport.w * view.clip_from_view[1][1]);
    let size = max(width, 0.55 * pixel);
    let side = normalize(cross(along, vec3<f32>(1.0, 0.0, 0.0)));
    let up = cross(along, side);
    let ring = f32(along_share > 0.1 && along_share < 0.9);
    let out_way = side * cos(turn) + up * sin(turn);
    var world = head - along * (length * along_share) + out_way * (size * ring);
    // Lighter rain: fewer drops (each has its own threshold); none under the sea
    let pick = fract(seed.x * 91.7 + seed.y * 53.3 + seed.z * 17.9);
    if pick > 0.15 + 0.85 * params.x || head.y < params.y {
        world = eye - vec3<f32>(0.0, 1000.0, 0.0);
    }
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = mix(along * (1.0 - 2.0 * along_share), out_way, ring);
    out.uv = vec2<f32>(along_share, width / size);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let to_eye = view.world_position - in.world_position.xyz;
    let distance = length(to_eye);
    // Round: brightest where it faces the eye, thinning to its edges and its tail
    let facing = abs(dot(normalize(in.world_normal), to_eye / max(distance, 1e-3)));
    let body = 0.45 + 0.55 * facing;
    let tail = 1.0 - 0.6 * smoothstep(0.3, 1.0, in.uv.x);
    // (none in the eye itself; far ones fainter: there the air's own grey has them)
    let near = smoothstep(0.5, 2.2, distance);
    let far = 1.0 - 0.5 * smoothstep(6.0, 14.0, distance);
    let alpha = glow.a * body * tail * near * far * in.uv.y;
    return vec4<f32>(glow.rgb * (0.7 + 0.5 * facing), alpha);
}
