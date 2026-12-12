// Motion vectors for every pixel of the picture, for the temporal upscaler (`metalfx.rs`).
//
// The prepass writes them for what it draws. The sea's surface is drawn after it, over its bed,
// and the sky by no mesh at all: their pixels had the bed's motion, or none, and what is built up
// from many frames smeared there. Both are still in the world as far as the camera is concerned:
// where a pixel of theirs was last frame follows from its depth (for the sky, its direction) and
// the two frames' cameras.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;
import bevy_pbr::prepass::bindings::PreviousViewUniforms;

/// The depth of what is seen, the sea's surface included (reversed: 0 at infinity).
@group(0) @binding(0) var scene_depth: texture_depth_2d;
/// The prepass's, which the sea is not in, and the motion it wrote (in UV, from last frame's
/// place to this one's).
@group(0) @binding(1) var prepass_depth: texture_depth_2d;
@group(0) @binding(2) var prepass_motion: texture_2d<f32>;
@group(0) @binding(3) var<uniform> view: View;
@group(0) @binding(4) var<uniform> previous: PreviousViewUniforms;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec2<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let depth = textureLoad(scene_depth, pixel, 0);
    let early = textureLoad(prepass_depth, pixel, 0);
    // (the two pipelines round a depth differently by a hair)
    if depth > 0.0 && abs(depth - early) <= depth * 2e-4 {
        return textureLoad(prepass_motion, pixel, 0).xy;
    }
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    // (at depth 0 its w is 0: a direction)
    var world = view.world_from_clip * vec4<f32>(ndc, depth, 1.0);
    if depth > 0.0 {
        world /= world.w;
    } else {
        world.w = 0.0;
    }
    let now = view.unjittered_clip_from_world * world;
    let before = previous.unjittered_clip_from_world * world;
    if now.w <= 0.0 || before.w <= 0.0 {
        return vec2<f32>(0.0);
    }
    return (now.xy / now.w - before.xy / before.w) * vec2<f32>(0.5, -0.5);
}
