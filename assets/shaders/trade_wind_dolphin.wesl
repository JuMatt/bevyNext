// A dolphin's skin, in the water and out of it (`meshlet_forest/dolphins.rs`, `Skin`): Bevy's standard
// material, told where the sea's surface is. Out of it she is wet and shines; under it water lies on
// skin nearly as dense as itself, and nothing of the sky is mirrored there (at a grazing angle it
// was, and she had a white line about her as if she were of glass), and the light that comes down
// through the waves draws its net on her back.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    mesh_view_bindings::{globals, lights},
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

/// The sea about her: its height at `at.xz`, how it slopes along x and z; how far the world's origin
/// is from the map's is in `at.yw` (for the net, which stays where it is as the origin moves).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> at: vec4<f32>;

/// The net of light under waves: two sheets of warped sines that cross, bright where both are near
/// nought. About 1 on average.
fn net(p: vec2<f32>, time: f32) -> f32 {
    var q = p * 3.1;
    var bright = 1.0;
    for (var k = 0; k < 2; k++) {
        let t = time * (1.1 + 0.35 * f32(k)) + f32(k) * 4.0;
        q += 0.62 * vec2<f32>(sin(q.y * 1.3 + t), cos(q.x * 1.1 - t * 0.9));
        let line = abs(sin(q.x) * 0.62 + sin(q.y * 0.83 + 1.7) * 0.62);
        bright *= 0.16 / (0.11 + line);
        q = q.yx * 1.37 + 2.3;
    }
    return clamp(bright * 1.9, 0.0, 3.2);
}

@fragment
fn fragment(vertex_output: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(vertex_output, is_front);
    let p = vertex_output.world_position.xyz;
    let depth = water.x + dot(water.yz, p.xz - at.xz) - p.y;
    let under = smoothstep(-0.015, 0.05, depth);
    pbr_input.material.reflectance *= 1.0 - 0.95 * under;
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.75, under);
    // (and the sheen along her outline held back: it is one pixel of sky there, and flickered)
    let facing = saturate(dot(pbr_input.N, pbr_input.V));
    pbr_input.specular_occlusion *= (1.0 - 0.9 * under) * mix(0.15, 1.0, smoothstep(0.05, 0.5, facing));
    // (sharpest a metre down, gone by five)
    let sharp = smoothstep(0.0, 0.5, depth) * (1.0 - smoothstep(1.5, 5.0, depth));
    let faces = smoothstep(-0.1, 0.6, pbr_input.N.y);
    // (a low sun hardly gets in: it glances off the water, and what does go in is spread over all the
    // length its light strikes the surface at. At dawn they shone yellow under it)
    let high = max(lights.directional_lights[0].direction_to_light.y, 0.0);
    let gets_in = min(high * 1.3, 1.0) * (1.0 - pow(1.0 - high, 4.0));
    pbr_input.directional_shadow_factor *= mix(1.0, net(p.xz + at.yw, globals.time), 0.75 * sharp * faces) * mix(1.0, gets_in, under);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(vertex_output, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    // (what is under the water says so: the water then draws her once, where she is, and does not
    // take her for the bed: `swimmer_through` in bevy_fft's optics)
    if depth > 0.0 { out.color.a = 0.5; }
}
    return out;
}
