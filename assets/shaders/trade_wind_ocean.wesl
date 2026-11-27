// The ocean around the `tahiti` layout of the Trade Wind bench (`meshlet_forest`).
//
// One flat plane at sea level; everything else happens here. A texture with one texel per
// elevation-model cell gives the water depth (a made-up lagoon and reef, see `tahiti.rs`), the
// distance to the coast and to the reef crest. The water's body colour follows the depth, from
// sand-tinted turquoise over the lagoon to deep blue past the reef; waves are a few wave trains
// and noise in the normal, fading with distance; foam breaks along the reef crest (not at
// passes) and on the shore. Bevy's lighting adds the sun, its glint and shadows, then fog and
// aerial perspective; the sky's reflection is added by Fresnel.

import bevy_pbr::{
    render::{
        mesh_view_bindings::{globals, view, lights},
        forward_io::{VertexOutput, FragmentOutput},
        pbr_types,
        pbr_functions,
    },
};

/// x, z of the grid's north-west corner, metres per texel east and south.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> grid: vec4<f32>;
/// Wind direction x, z, wave strength, unused.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> waves: vec4<f32>;
/// Depth, coast distance, reef distance (negative inside), reef_open (0/1).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sea: texture_2d<f32>;

fn sea_at(xz: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(sea));
    let g = (xz - grid.xy) / grid.zw - 0.5;
    let i = vec2<i32>(floor(g));
    let f = g - floor(g);
    // Outside the grid: open ocean, far from land
    if any(i < vec2<i32>(-1)) || any(i >= size) {
        return vec4<f32>(2000.0, 1.0e5, 1.0e5, 0.0);
    }
    let a = textureLoad(sea, clamp(i, vec2(0), size - 1), 0);
    let b = textureLoad(sea, clamp(i + vec2(1, 0), vec2(0), size - 1), 0);
    let c = textureLoad(sea, clamp(i + vec2(0, 1), vec2(0), size - 1), 0);
    let d = textureLoad(sea, clamp(i + vec2(1, 1), vec2(0), size - 1), 0);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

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

/// Slope (d height / dx, d height / dz) of one sine wave train.
fn wave(xz: vec2<f32>, dir: vec2<f32>, length: f32, amplitude: f32, speed: f32) -> vec2<f32> {
    let k = 6.2831853 / length;
    let phase = dot(xz, dir) * k - globals.time * speed * k;
    return dir * (amplitude * k * cos(phase));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let xz = p.xz;
    let s = sea_at(xz);
    let depth = max(s.x, 0.0);
    let coast = s.y;
    let reef = s.z;
    let reef_open = s.w;
    let distance = length(view.world_position.xyz - p);

    // Waves: swell from the trade wind, chop, and noise; fading with distance to avoid shimmer
    let wind = normalize(waves.xy);
    let side = vec2<f32>(-wind.y, wind.x);
    // Calmer in the lagoon
    let calm = select(1.0, 0.35, reef < 0.0 && reef_open < 0.5);
    var slope = vec2<f32>(0.0);
    slope += wave(xz, wind, 60.0, 0.45, 9.0);
    slope += wave(xz, normalize(wind + side * 0.4), 23.0, 0.18, 6.0);
    slope += wave(xz, normalize(wind - side * 0.6), 9.0, 0.06, 3.7);
    slope += wave(xz, normalize(wind + side * 1.3), 3.7, 0.02, 2.4);
    let n1 = value_noise(xz * 0.6 + globals.time * vec2<f32>(0.4, 0.3));
    let n2 = value_noise(xz * 0.6 + vec2<f32>(0.37, 0.0) + globals.time * vec2<f32>(0.4, 0.3));
    let n3 = value_noise(xz * 0.6 + vec2<f32>(0.0, 0.37) + globals.time * vec2<f32>(0.4, 0.3));
    slope += vec2<f32>(n2 - n1, n3 - n1) * 0.35;
    let fade = 1.0 / (1.0 + distance / 300.0);
    slope *= waves.z * calm * fade;
    let normal = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));

    // Body colour: what the water scatters back, sand showing through in the shallows
    let shallow = vec3<f32>(0.30, 0.86, 0.78);
    let lagoon = vec3<f32>(0.06, 0.56, 0.62);
    let deep = vec3<f32>(0.006, 0.05, 0.17);
    var body = mix(lagoon, shallow, exp(-depth / 2.5));
    body = mix(deep, body, exp(-max(depth - 6.0, 0.0) / 9.0));
    // Darker coral patches across the lagoon floor
    let coral = value_noise(xz / 35.0) * value_noise(xz / 11.0 + 7.0);
    body *= mix(1.0, 0.7, smoothstep(0.25, 0.45, coral) * exp(-depth / 4.0));

    // Foam: breakers along the reef crest (not at passes), and the shore break
    let crest = exp(-pow(reef / 35.0, 2.0)) * (1.0 - reef_open);
    let surge = 0.5 + 0.5 * sin(globals.time * 0.9 - reef * 0.12 + value_noise(xz / 60.0) * 6.0);
    let streaks = value_noise(xz / 6.0 + vec2<f32>(globals.time * 0.6, 0.0));
    var foam = crest * smoothstep(0.35, 0.75, surge * 0.7 + streaks * 0.5);
    // Spray trail inside the reef
    foam += exp(-pow((reef + 60.0) / 50.0, 2.0)) * (1.0 - reef_open) * smoothstep(0.55, 0.8, streaks) * 0.5;
    let shore = exp(-coast / 6.0) * smoothstep(0.3, 0.7, 0.5 + 0.5 * sin(globals.time * 1.4 - coast * 0.6) * streaks);
    foam = saturate(foam + shore);

    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.flags = 0u;
    pbr_input.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr_input.V = pbr_functions::calculate_view(in.world_position, pbr_input.is_orthographic);
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    pbr_input.N = normalize(mix(normal, vec3<f32>(0.0, 1.0, 0.0), foam * 0.7));
    pbr_input.material.base_color = vec4<f32>(mix(body, vec3<f32>(0.95, 0.97, 0.98), foam), 1.0);
    pbr_input.material.perceptual_roughness = mix(0.06, 0.8, foam);
    pbr_input.material.reflectance = vec3<f32>(0.35);
    pbr_input.material.metallic = 0.0;

    var out: FragmentOutput;
    var colour = pbr_functions::apply_pbr_lighting(pbr_input);

    // The sky's reflection, by Fresnel: no environment map is bound, so the sky colour is
    // approximated from the reflected direction and scaled by the sun's exposed light
    let v = pbr_input.V;
    let r = reflect(-v, pbr_input.N);
    let cos_theta = saturate(dot(pbr_input.N, v));
    let fresnel = 0.02 + 0.98 * pow(1.0 - cos_theta, 5.0);
    let sun = lights.directional_lights[0].color.rgb * view.exposure;
    let horizon = vec3<f32>(0.55, 0.68, 0.86);
    let zenith = vec3<f32>(0.24, 0.42, 0.78);
    let sky = mix(horizon, zenith, pow(saturate(r.y), 0.5)) * sun * 0.05;
    colour = vec4<f32>(colour.rgb + sky * fresnel * (1.0 - foam), 1.0);

    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, colour);
    return out;
}
