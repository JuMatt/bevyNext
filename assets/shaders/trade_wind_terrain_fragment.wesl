// Fragment shader of the `tahiti` terrain: Bevy's standard material, plus forest crowns drawn
// per pixel on the canopy.
//
// The canopy's geometry (bumps on the terrain mesh) is far coarser than single crowns, so the
// crowns come from a cellular pattern in world space: each cell holds one crown, a dome whose
// normal shades it (lit towards the sun, dark on the far side and in the gaps between crowns).
// Two scales are blended by the pixel's footprint, single crowns near by and groups of crowns
// far away, and the pattern fades to its average where even those are below a pixel, so it
// never shimmers.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    mesh_view_bindings::view,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

/// x, y: distances where the canopy rises around the camera.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fade: vec4<f32>;

fn hash2(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)));
    return fract(sin(q) * 43758.5453);
}

/// Crowns of size `size` metres around `p`: (outward normal xz, height 0..1).
fn crowns(p: vec2<f32>, size: f32) -> vec3<f32> {
    let g = p / size;
    let cell = floor(g);
    var best = vec3<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let c = cell + vec2<f32>(f32(i), f32(j));
            let r = hash2(c);
            let centre = c + 0.15 + r * 0.7;
            let radius = 0.55 + r.x * 0.4;
            let d = (g - centre) / radius;
            let h = 1.0 - dot(d, d);
            if h > best.z {
                // Dome: height sqrt(1 - d^2), slope d / sqrt(...)
                let height = sqrt(max(h, 0.0));
                best = vec3<f32>(d / max(height, 0.25), height);
            }
        }
    }
    return best;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let canopy = in.uv_b.x;
    let distance = length(in.world_position.xz - view.world_position.xz);
    let present = select(0.0, smoothstep(fade.x, fade.y, distance), canopy > 0.5);
    if present > 0.0 {
        // Metres one pixel covers here
        let footprint = length(fwidth(in.world_position.xyz));
        let small = crowns(in.world_position.xz, 9.0);
        let large = crowns(in.world_position.xz + vec2<f32>(37.0, 11.0), 27.0);
        let w_small = 1.0 - smoothstep(0.8, 3.0, footprint);
        let w_large = 1.0 - smoothstep(3.0, 9.0, footprint);
        let slope = small.xy * w_small * 0.9 + large.xy * w_large * 0.6;
        let height = mix(0.75, small.z, w_small) * mix(0.8, 0.6 + 0.4 * large.z, w_large);
        let n = normalize(pbr_input.world_normal + vec3<f32>(slope.x, 0.0, slope.y) * present);
        pbr_input.N = n;
        // Gaps between crowns are deep and dark
        let shade = mix(1.0, 0.35 + 0.75 * height, present);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, 1.0);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, 0.5 + 0.5 * height, present));
    }

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
