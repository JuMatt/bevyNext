// Shows the upscaled picture in the window (`metalfx.rs`), sharpened at its own resolution.
//
// The temporal upscaler gives back detail a little soft, as any reconstruction does. This is
// robust contrast-adaptive sharpening (after AMD's RCAS): each pixel is pushed away from its four
// neighbours by as much as can be done without leaving the range they span, so edges and leaves
// gain crispness and no halo, and flat sky gains no grain.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture_sampler: sampler;
/// x: how much (0 none, 1 all that can be without a halo); y: how much of the photograph's print
/// (`print`), 0 to 1.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> settings: vec4<f32>;

fn root(c: vec3<f32>) -> vec3<f32> {
    return sqrt(max(c, vec3<f32>(0.0)));
}

/// The curve a photograph of a bright day is printed with, over the tone mapper's: what is darker
/// than a middle grey goes down by up to three tenths, and what is nearly white becomes white. The
/// tone mapper keeps a sky blue, and whites under nine tenths: a forest came out half as light
/// again as on the photograph the island is held against, sunlit foam and the sun's glitter a pale
/// paint. By the light of a pixel, its colour kept; whites a little cooler, as a camera set to
/// daylight has them.
fn print(c: vec3<f32>) -> vec3<f32> {
    let light = max(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-5);
    let x = pow(light, 1.0 / 2.2);
    let y = x * mix(0.71, 1.0, smoothstep(0.08, 0.55, x)) + 0.05 * smoothstep(0.885, 0.95, x);
    let cool = mix(vec3<f32>(1.0), vec3<f32>(0.972, 1.0, 1.04), smoothstep(0.75, 0.92, x));
    return min(c * (pow(y, 2.2) / light) * cool, vec3<f32>(1.0));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(picture));
    let e = textureSampleLevel(picture, picture_sampler, in.uv, 0.0).rgb;
    if settings.x <= 0.0 {
        return vec4<f32>(mix(e, print(e), settings.y), 1.0);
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
    let c = sharp * sharp;
    return vec4<f32>(mix(c, print(c), settings.y), 1.0);
}
