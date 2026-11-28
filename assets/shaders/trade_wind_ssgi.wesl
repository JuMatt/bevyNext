// Screen-space one-bounce light near the camera (the `meshlet_forest` bench's `ssgi.rs`).
//
// Runs after the opaque pass, before the sky and the water: each pixel gathers the light that
// the lit surfaces within `radius` metres around it send back to it, from this frame's colour,
// depth and normals. A sample counts by the cosine at both ends (it must face this point and
// this point face it, the source's side being in its colour already), the rule the baked bounce uses at 30 m (`bounce_bake` in `tahiti.rs`),
// so the two agree where one fades into the other between `fade_start` and `fade_end`.
// Eight samples per pixel, rotated every frame for TAA to average.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;

struct Ssgi {
    radius: f32,
    intensity: f32,
    fade_start: f32,
    fade_end: f32,
    frame: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depth_texture: texture_depth_2d;
@group(0) @binding(2) var normals: texture_2d<f32>;
@group(0) @binding(3) var<uniform> view: View;
@group(0) @binding(4) var<uniform> settings: Ssgi;

fn view_position(pixel: vec2<i32>, depth: f32, size: vec2<f32>) -> vec3<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) / size;
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - 2.0 * uv.y, depth, 1.0);
    let t = view.view_from_clip * clip;
    return t.xyz / t.w;
}

fn view_normal(pixel: vec2<i32>) -> vec3<f32> {
    let n = textureLoad(normals, pixel, 0).xyz * 2.0 - 1.0;
    let m = mat3x3<f32>(view.view_from_world[0].xyz, view.view_from_world[1].xyz, view.view_from_world[2].xyz);
    return normalize(m * n);
}

/// Interleaved gradient noise (Jimenez 2014).
fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(screen));
    let pixel = vec2<i32>(in.position.xy);
    let colour = textureLoad(screen, pixel, 0);
    let depth = textureLoad(depth_texture, pixel, 0);
    // The sky (reversed depth: 0 at infinity) is drawn after this pass
    if depth <= 0.0 {
        return colour;
    }
    let p = view_position(pixel, depth, size);
    let distance = length(p);
    let fade = 1.0 - smoothstep(settings.fade_start, settings.fade_end, distance);
    // The gather's footprint on screen: below a couple of pixels there is nothing to resolve
    let radius_px = min(settings.radius * view.clip_from_view[1][1] * 0.5 * size.y / max(-p.z, 0.1), 80.0);
    if fade <= 0.0 || radius_px < 2.0 {
        return colour;
    }
    let n = view_normal(pixel);
    let noise = ign(vec2<f32>(pixel) + settings.frame * 5.588238);
    let reach = settings.radius * 1.5;
    var gathered = vec3<f32>(0.0);
    var accepted = 0.0;
    for (var i = 0; i < 8; i++) {
        let angle = (f32(i) + noise) * 0.7853982;
        let r = radius_px * (0.15 + 0.85 * fract(noise * 7.13 + f32(i) * 0.618034));
        let at = clamp(pixel + vec2<i32>(vec2<f32>(cos(angle), sin(angle)) * r), vec2<i32>(0), vec2<i32>(size) - 1);
        let d = textureLoad(depth_texture, at, 0);
        if d <= 0.0 {
            continue;
        }
        let v = view_position(at, d, size) - p;
        let len = length(v);
        if len < 0.05 || len > reach {
            continue;
        }
        let dir = v / len;
        // A surface seen from behind sends nothing this way (its lit colour is its front's)
        if dot(view_normal(at), -dir) < -0.1 {
            continue;
        }
        accepted += 1.0;
        // Its colour on screen is already the radiance it sends out: only this point's cosine
        gathered += textureLoad(screen, at, 0).rgb * max(dot(n, dir), 0.0) * (1.0 - smoothstep(0.6, 1.0, len / reach));
    }
    // The light arriving here, times this surface's albedo. Forward shading keeps no albedo
    // buffer: its hue from the lit colour, at a forest's typical reflectance
    let peak = max(max(colour.r, colour.g), max(colour.b, 1e-4));
    let albedo = colour.rgb / peak * 0.18;
    // Irradiance from the hemisphere's samples (2 pi / N times radiance times cosine), times
    // albedo over pi: 2 / N
    // Debug view (`SSGI_GAIN` of 9999 or more): accepted samples in red, distance in green
    if settings.intensity >= 9999.0 {
        return vec4<f32>(accepted / 8.0, distance / 100.0, radius_px / 80.0, 1.0);
    }
    var bounce = gathered * (2.0 / 8.0) * albedo * settings.intensity * fade;
    bounce = select(min(bounce, vec3<f32>(100.0)), vec3<f32>(0.0), bounce != bounce);
    // Debug (`SSGI_GAIN` 5000 to 9998): the bounce at strength 1 relative to the pixel, red 1 = 100 %
    if settings.intensity >= 5000.0 {
        let l = dot(colour.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let b = dot(bounce / settings.intensity, vec3<f32>(0.2126, 0.7152, 0.0722));
        return vec4<f32>(b / max(l, 1e-5), l * 10.0, 0.0, 1.0);
    }
    return vec4<f32>(colour.rgb + bounce, colour.a);
}
