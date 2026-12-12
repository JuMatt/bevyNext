// Shows the upscaled picture in the window (`metalfx.rs`), sharpened at its own resolution.
//
// The temporal upscaler gives back detail a little soft, as any reconstruction does. This is
// robust contrast-adaptive sharpening (after AMD's RCAS): each pixel is pushed away from its four
// neighbours by as much as can be done without leaving the range they span, so edges and leaves
// gain crispness and no halo, and flat sky gains no grain.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture_sampler: sampler;
/// x: how much (0 none, 1 all that can be without a halo).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> settings: vec4<f32>;

fn root(c: vec3<f32>) -> vec3<f32> {
    return sqrt(max(c, vec3<f32>(0.0)));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(picture));
    let e = textureSampleLevel(picture, picture_sampler, in.uv, 0.0).rgb;
    if settings.x <= 0.0 {
        return vec4<f32>(e, 1.0);
    }
    let b = textureSampleLevel(picture, picture_sampler, in.uv + vec2<f32>(0.0, -texel.y), 0.0).rgb;
    let d = textureSampleLevel(picture, picture_sampler, in.uv + vec2<f32>(-texel.x, 0.0), 0.0).rgb;
    let f = textureSampleLevel(picture, picture_sampler, in.uv + vec2<f32>(texel.x, 0.0), 0.0).rgb;
    let h = textureSampleLevel(picture, picture_sampler, in.uv + vec2<f32>(0.0, texel.y), 0.0).rgb;
    // (worked out in a perceptual scale: in linear light dark foliage got nearly none)
    let re = root(e);
    let rb = root(b);
    let rd = root(d);
    let rf = root(f);
    let rh = root(h);
    let low = min(min(rb, rd), min(rf, rh));
    let high = max(max(rb, rd), max(rf, rh));
    let hit_low = low / (4.0 * high + 1e-4);
    let hit_high = (1.0 - high) / (4.0 * low - 4.0 - 1e-4);
    let lobes = max(-hit_low, hit_high);
    let lobe = max(-0.1875, min(max(lobes.r, max(lobes.g, lobes.b)), 0.0)) * settings.x;
    let sharp = (lobe * (rb + rd + rf + rh) + re) / (4.0 * lobe + 1.0);
    return vec4<f32>(sharp * sharp, 1.0);
}
