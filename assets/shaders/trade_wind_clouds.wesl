// A layer of cumulus seen from below, for the Trade Wind bench (`meshlet_forest`).
//
// Drawn on a downward-facing plane high above the scene. Cloud shapes come from world-space
// value noise, so they stay put as the plane follows the camera and drift with the wind.
// Shading is a cheap stand-in for scattering: a second density sample towards the sun darkens
// the parts lying behind thicker cloud, and the base is greyer than the top.

import bevy_pbr::render::{
    mesh_view_bindings::{globals, view},
    forward_io::VertexOutput,
};

/// x: coverage threshold (0 overcast, 1 clear), y: edge softness, zw: wind in m/s.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: vec4<f32>;
/// xyz: direction towards the sun, w: brightness of the sunlit tops.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> sun: vec4<f32>;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(127.1, 311.7));
    return fract(sin(dot(q, vec2<f32>(12.9898, 78.233)) + q.x * q.y) * 43758.5453);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amplitude = 0.5;
    let rotation = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    for (var octave = 0; octave < 5; octave++) {
        sum += amplitude * value_noise(p);
        p = rotation * p * 2.03 + vec2<f32>(17.3, 9.1);
        amplitude *= 0.5;
    }
    return sum;
}

/// Cloud density at a point of the layer, 0 to 1.
fn density(xz: vec2<f32>) -> f32 {
    let time = globals.time;
    let drift = params.zw * time;
    // Large shapes, then finer detail eating at their edges
    let shape = fbm((xz - drift) / 3200.0);
    let detail = fbm((xz - drift * 1.4) / 420.0);
    let n = shape - (1.0 - shape) * detail * 0.35;
    return smoothstep(params.x, params.x + params.y, n);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let xz = in.world_position.xz;
    let d = density(xz);
    if d <= 0.001 {
        discard;
    }

    // Thicker cloud towards the sun shades this point
    let towards_sun = normalize(sun.xz + vec2<f32>(1e-4, 0.0));
    let shadowing = density(xz + towards_sun * 350.0);
    let lit = clamp(1.0 - (shadowing - d) * 1.6, 0.25, 1.0) * mix(1.0, 0.55, d);
    let base = vec3<f32>(0.42, 0.46, 0.53);
    let top = vec3<f32>(1.0, 0.97, 0.92) * sun.w;
    var colour = mix(base, top, lit);

    // Fade out towards the horizon, where the atmosphere would hide them
    let distance = length(in.world_position.xyz - view.world_position);
    let fade = 1.0 - smoothstep(6000.0, 16000.0, distance);
    // Thin edges are lighter and more transparent
    let alpha = clamp(d * 1.4, 0.0, 0.96) * fade;
    colour = mix(colour, vec3<f32>(0.75, 0.80, 0.86) * sun.w, (1.0 - fade) * 0.6);
    return vec4<f32>(colour, alpha);
}
