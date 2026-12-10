// A camp fire's flames and sparks (`meshlet_forest/journey_life.rs`, `FireMaterial`): quads
// turned to the eye about the upright, a flame drawn in each from noise (tongues that lick up
// and break), sparks carried up and out on the heat. Added to what is behind, as fire is.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{view, globals},
};

/// x: its own phase, y: height, z: width (metres), w: 0 a flame, 1 sparks.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> flame: vec4<f32>;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let base = (world_from_local * vec4<f32>(0.0, 0.0, 0.0, 1.0)).xyz;
    // (the quad's corner in x, y; for sparks, z is the spark's own number)
    let corner = vertex.position.xy;
    let to_eye = view.world_position - base;
    let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_eye));
    var centre = base;
    var size = vec2<f32>(flame.z, flame.y);
    var lift = 0.5;
    var age = 0.0;
    if flame.w > 0.5 {
        // A spark: up on the heat, drifting and swirling, three seconds or so and out
        let seed = vertex.position.z;
        let period = 1.6 + 1.6 * fract(seed * 7.31);
        age = fract(globals.time / period + fract(seed * 3.17));
        let drift = vec3<f32>(sin(seed * 41.0 + globals.time * 1.3), 0.0, cos(seed * 23.0 + globals.time * 1.1)) * (0.25 + 0.9 * age);
        centre = base + vec3<f32>(0.0, 0.3 + 3.2 * age * (1.0 - 0.3 * age), 0.0) + drift;
        size = vec2<f32>(0.05, 0.09) * (1.0 - 0.6 * age);
        lift = 0.0;
    }
    let world = centre + right * corner.x * size.x + vec3<f32>(0.0, 1.0, 0.0) * (corner.y + lift) * size.y;
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    // (no light falls on fire: the normal carries the spark's age instead)
    out.world_normal = vec3<f32>(age, 0.0, 0.0);
    out.uv = vec2<f32>(corner.x + 0.5, corner.y + 0.5);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // (a fire's brightness in the scene's exposure: much brighter than the dusk around it)
    let bright = 26000.0 * view.exposure;
    if flame.w > 0.5 {
        let r = length(in.uv - 0.5) * 2.0;
        let glow = (1.0 - smoothstep(0.2, 1.0, r)) * (1.0 - in.world_normal.x);
        return vec4<f32>(vec3<f32>(1.0, 0.45, 0.1) * glow * bright * 0.6, 0.0);
    }
    let t = globals.time * 1.6 + flame.x;
    let x = (in.uv.x - 0.5) * 2.0;
    let y = in.uv.y;
    // Tongues licking up: the flame swayed by slow noise and torn at its top by fast noise
    let sway = (noise(vec2<f32>(y * 2.2 - t * 1.7, flame.x)) - 0.5) * 0.9 * y;
    let xs = x - sway;
    let width = pow(1.0 - y, 0.7) * smoothstep(0.0, 0.22, y) * 0.95 + 0.02;
    let d = abs(xs) / width;
    let tear = noise(vec2<f32>(xs * 2.6 + flame.x * 3.0, y * 3.4 - t * 3.2));
    let top = 0.62 + 0.3 * noise(vec2<f32>(t * 1.3, flame.x * 5.0));
    let shape = (1.0 - smoothstep(0.55, 1.0, d + 0.35 * tear * y)) * (1.0 - smoothstep(top - 0.3, top, y + 0.2 * tear));
    // Hottest low in its middle: yellow-white there, orange, red at its tips and edges
    let heat = saturate((1.0 - d) * (1.0 - 0.9 * y) * 1.3);
    let colour = mix(vec3<f32>(0.9, 0.18, 0.03), mix(vec3<f32>(1.0, 0.5, 0.08), vec3<f32>(1.0, 0.88, 0.55), smoothstep(0.5, 1.0, heat)), smoothstep(0.0, 0.6, heat));
    let flicker = 0.85 + 0.15 * noise(vec2<f32>(t * 4.0, flame.x));
    return vec4<f32>(colour * shape * flicker * bright, 0.0);
}
