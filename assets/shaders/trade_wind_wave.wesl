// The wave at the pass of Teahupo'o (`meshlet_forest/wave.rs`), chapter 6's one image: "the canoe coming
// through the pass beside the breaking wave".
//
// A height field cannot overhang, so the wave is a sheet of its own. Its mesh is a grid: how far along
// the crest (x, metres, 0 where it is breaking now, more towards the channel) and how far round its
// section (y, 0 its back's foot, 1 the flat before it). Each point is put here where it is at the wave's
// age. The crest meets the reef's edge at an angle: east of the place where it breaks now it has broken
// already and gone to white water over the coral, west of it, in the deep of the channel, it has not and
// will not. So the one sheet is at once all that the wave is in turn: a swell, a wall, a lip thrown
// out over a hollow, and foam.
//
// Drawn by the standard material and in its prepass: one file for both.

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::{
    bindings as prepass_bindings,
    io::{Vertex, VertexOutput, FragmentOutput},
};
import bevy_pbr::render::{
    view_transformations::position_world_to_clip,
    mesh_view_bindings::view,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::lights;

struct Wave {
    /// Its age (seconds since it first broke, less before), its height, how much of it there is (0 to 1),
    /// its age last frame.
    now: vec4<f32>,
    /// Where the reef's edge starts (render x, z), and the way it runs towards the channel.
    reef: vec4<f32>,
    /// The way the wave runs (x, z), its speed, the sine of its crest's angle with the reef.
    way: vec4<f32>,
    /// The reef's start last frame (render x, z), the length of reef it breaks along, the sea's level.
    last: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wave: Wave;

fn hash13(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash13(i), hash13(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash13(i + vec3<f32>(0.0, 1.0, 0.0)), hash13(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash13(i + vec3<f32>(0.0, 0.0, 1.0)), hash13(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash13(i + vec3<f32>(0.0, 1.0, 1.0)), hash13(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

/// A place on the section: metres ahead of the crest and over the sea; how thin the water is there
/// (1 the lip's edge); how white.
struct Place {
    ahead: f32,
    up: f32,
    thin: f32,
    white: f32,
}

fn bezier(a: vec2<f32>, b: vec2<f32>, c: vec2<f32>, t: f32) -> vec2<f32> {
    return mix(mix(a, b, t), mix(b, c, t), t);
}

/// The section `v` of the way round, where the crest is `past` metres past the reef's edge (less: not
/// there yet), the wave `tall` metres.
fn section(v: f32, past: f32, tall: f32, along: f32, time: f32) -> Place {
    // How steep its face is; how far the lip has been thrown, from the first of it to its landing; how
    // far all of it has gone to white water
    let steep = smoothstep(-30.0, -1.5, past);
    let thrown = saturate((past + 1.0) / 13.0);
    let white = smoothstep(11.5, 25.0, past);
    let h = tall * mix(0.50, 1.0, smoothstep(-48.0, -3.0, past)) * (1.0 - 0.16 * smoothstep(4.0, 14.0, past));
    var p: vec2<f32>;
    var thin = 0.0;
    var foam = 0.0;
    // (the lip falls as anything thrown does)
    let reach = h * 1.12;
    let lip = 0.17 * h * smoothstep(0.0, 0.3, thrown);
    if v < 0.30 {
        // The back: a long smooth slope
        let k = v / 0.30;
        p = vec2<f32>((k - 1.0) * (3.6 * h + 5.0), h * (0.5 - 0.5 * cos(3.14159 * pow(k, 1.25))));
        p.y = mix(-0.6, p.y, smoothstep(0.0, 0.12, k));
    } else if v < 0.52 {
        // Over the crest and out along the lip's top
        let k = (v - 0.30) / 0.22 * thrown;
        p = vec2<f32>(reach * k, h - h * 0.94 * k * k);
        thin = k;
        foam = smoothstep(0.62, 1.0, k);
    } else if v < 0.57 {
        // Round its edge
        let k = (v - 0.52) / 0.05;
        let d = mix(lip, 0.04 * h * smoothstep(0.0, 0.3, thrown), thrown);
        p = vec2<f32>(reach * thrown + 0.6 * d * sin(3.14159 * k) * thrown, h - h * 0.94 * thrown * thrown - d * k);
        thin = thrown;
        foam = smoothstep(0.5, 1.0, thrown);
    } else if v < 0.74 {
        // Back along its underside, the hollow's roof
        let k = (1.0 - (v - 0.57) / 0.17) * thrown;
        let d = mix(lip, 0.04 * h * smoothstep(0.0, 0.3, thrown), k);
        let slope = normalize(vec2<f32>(reach, -1.88 * h * k));
        p = vec2<f32>(reach * k, h - h * 0.94 * k * k) + vec2<f32>(slope.y, -slope.x) * d;
        thin = k;
        foam = smoothstep(0.75, 1.0, k) * 0.8;
    } else if v < 0.92 {
        // Down the face: a wall that hollows as the lip goes out over it
        let k = (v - 0.74) / 0.18;
        let top = vec2<f32>(0.0, h - lip);
        let foot = vec2<f32>(mix(3.2, 1.30, steep) * h, 0.0);
        let belly = mix(vec2<f32>(mix(1.25, 0.22, steep) * h, mix(0.42, 0.12, steep) * h), vec2<f32>(-0.62 * h, -0.10 * h), smoothstep(0.0, 0.8, thrown));
        p = bezier(top, belly, foot, k);
        thin = 0.45 * (1.0 - k) * (1.0 - k) * steep;
        // (where the lip comes down on it)
        foam = smoothstep(0.80, 1.0, thrown) * smoothstep(0.55, 0.9, k);
    } else {
        // The flat before it, drawn up into it
        let k = (v - 0.92) / 0.08;
        let foot = mix(3.2, 1.30, steep) * h;
        p = vec2<f32>(foot + k * 2.0 * h, -0.5 * k);
        foam = smoothstep(0.80, 1.0, thrown) * (1.0 - 0.6 * k);
    }
    if white > 0.0 {
        // White water: a heap that rolls on over the reef, lower and lower, boiling
        let low = tall * (0.16 + 0.34 * exp(-max(past - 22.0, 0.0) / 40.0));
        let x = mix(-3.4 * tall, 1.9 * tall, v);
        let boil = noise(vec3<f32>(along * 0.30, x * 0.34 - time * 1.3, time * 0.9)) * 0.62 + noise(vec3<f32>(along * 0.85, x * 0.9 - time * 2.1, time * 1.7)) * 0.38;
        let heap = smoothstep(-3.4 * tall, -0.2 * tall, x) * (1.0 - smoothstep(0.5 * tall, 1.35 * tall, x));
        let q = vec2<f32>(x, low * heap * (0.45 + 1.15 * boil) - 0.5 * (1.0 - smoothstep(0.0, 0.1, heap)));
        p = mix(p, q, white);
        thin *= 1.0 - white;
        // (whole where it has just come down, torn to lace as it runs out)
        foam = mix(foam, smoothstep(0.02, 0.30, heap) * (0.40 + 0.75 * boil) * mix(1.0, 0.45, smoothstep(34.0, 80.0, past)), white);
    }
    return Place(p.x, p.y, thin, saturate(foam));
}

struct Point {
    world: vec3<f32>,
    thin: f32,
    white: f32,
}

/// Where the mesh's `at` (metres along the crest, the way round its section) is at `age`.
fn place(at: vec2<f32>, age: f32, reef: vec2<f32>) -> Point {
    let time = age + 40.0;
    let cross_reef = wave.way.w;
    let crest = vec2<f32>(wave.way.y, -wave.way.x) * sign(dot(vec2<f32>(wave.way.y, -wave.way.x), wave.reef.zw));
    // Where it breaks now: the place the crest meets the reef's edge (it stops where the reef does)
    let run = wave.way.z / cross_reef;
    let broke = min(age * run, wave.last.z + 0.30 * max(age * run - wave.last.z, 0.0));
    let breaks = reef + wave.reef.zw * age * run;
    let along = at.x;
    // (once past the reef's end nothing more of it breaks)
    let spent = max(age * run - wave.last.z, 0.0) * cross_reef;
    var past = -along * cross_reef - spent;
    // (a crest is never quite straight, nor breaks at quite the same place)
    past += 1.8 * sin(along * 0.045 + wave.way.x * 9.0) + 0.9 * sin(along * 0.13 + 1.0);
    // Lower towards the channel and where there is no reef yet, dying out after
    let shoulder = exp(-max(along, 0.0) / 62.0);
    let begun = smoothstep(-(max(age, 0.0) * run * 0.9 + 70.0), -(max(age, 0.0) * run * 0.9 + 20.0), along);
    let ends = smoothstep(-178.0, -110.0, along) * (1.0 - smoothstep(60.0, 108.0, along));
    let tall = wave.now.y * wave.now.z * shoulder * mix(0.25, 1.0, begun) * (1.0 - 0.75 * smoothstep(0.0, 40.0, spent)) * ends;
    let p = section(at.y, past, max(tall, 0.05), along, time);
    let base = breaks + crest * along;
    // (a small chop over it, so that it is of this sea)
    let chop = 0.05 * sin(along * 1.1 + time * 2.0) + 0.04 * sin(along * 2.7 - time * 3.1 + at.y * 20.0);
    return Point(vec3<f32>(base.x + wave.way.x * p.ahead, wave.last.w + p.up + chop * (1.0 - p.white), base.y + wave.way.y * p.ahead), p.thin, p.white);
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let at = in.position.xy;
    let here = place(at, wave.now.x, wave.reef.xy);
    let side = place(at + vec2<f32>(0.5, 0.0), wave.now.x, wave.reef.xy);
    let on = place(vec2<f32>(at.x, min(at.y + 0.004, 1.0)), wave.now.x, wave.reef.xy);
    let before = place(vec2<f32>(at.x, max(at.y - 0.004, 0.0)), wave.now.x, wave.reef.xy);
    var normal = cross(on.world - before.world, side.world - here.world);
    let long = length(normal);
    normal = select(vec3<f32>(0.0, 1.0, 0.0), normal / max(long, 1e-9), long > 1e-7);
    // (out of the water, whichever way the crest runs)
    let turned = sign(wave.way.x * wave.reef.w - wave.way.y * wave.reef.z);
    normal *= turned;
    out.world_position = vec4<f32>(here.world, 1.0);
    out.position = position_world_to_clip(here.world);
    @if(!PREPASS_PIPELINE)
    out.world_normal = normal;
    @if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = normal;
    @if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A)
    out.uv = at;
    @if(VERTEX_UVS_B)
    out.uv_b = vec2<f32>(here.thin, here.white);
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = vec4<f32>(place(at, wave.now.w, wave.last.xy).world, 1.0);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = in.instance_index;
    return out;
}

/// What is left of the sheet at its edges, where it lies down into the sea: thinned out a pixel at a
/// time (and built up whole again from many frames).
fn gone(uv: vec2<f32>, pixel: vec2<f32>) -> bool {
    let round_it = smoothstep(0.0, 0.10, uv.y) * (1.0 - smoothstep(0.93, 1.0, uv.y));
    let ends = smoothstep(-176.0, -120.0, uv.x) * (1.0 - smoothstep(70.0, 108.0, uv.x));
    let left = round_it * ends * smoothstep(0.02, 0.25, wave.now.z);
    let dither = fract(52.9829189 * fract(dot(pixel + 5.588238 * f32(view.frame_count % 64u), vec2<f32>(0.06711056, 0.00583715))));
    return left < dither + 0.004;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    if gone(in.uv, in.position.xy) {
        discard;
    }
    var pbr = pbr_input_from_standard_material(in, is_front);
    let at = in.world_position.xyz;
    let time = wave.now.x;
    let distance = length(view.world_position - at);
    // The water drawn up the face: fine ridges running from its foot to its crest, and the chop on them
    let up_it = in.uv.y * 60.0;
    let fine = 1.0 - smoothstep(25.0, 160.0, distance);
    let ridge = noise(vec3<f32>(in.uv.x * 1.7, up_it * 0.35 + time * 1.2, 1.0)) * 0.65 + noise(vec3<f32>(in.uv.x * 4.6, up_it * 0.9 + time * 2.0, 4.0)) * 0.35;
    let beside = noise(vec3<f32>(in.uv.x * 1.7 + 0.25, up_it * 0.35 + time * 1.2, 1.0)) * 0.65 + noise(vec3<f32>(in.uv.x * 4.6 + 0.7, up_it * 0.9 + time * 2.0, 4.0)) * 0.35;
    let crest = normalize(vec3<f32>(wave.way.y, 0.0, -wave.way.x));
    let n = normalize(in.world_normal);
    // (on its back and its shoulder the chop of any sea instead)
    let drawn = smoothstep(0.24, 0.36, in.uv.y);
    let chop = vec3<f32>(noise(at * vec3<f32>(0.9, 0.0, 0.9) + vec3<f32>(time * 0.6, 0.0, 0.0)) - 0.5, 0.0, noise(at * vec3<f32>(0.9, 0.0, 0.9) + vec3<f32>(40.0, time * 0.6, 0.0)) - 0.5) * 0.5
        + vec3<f32>(noise(at * vec3<f32>(2.9, 0.0, 2.9) + vec3<f32>(time * 1.1, 3.0, 0.0)) - 0.5, 0.0, noise(at * vec3<f32>(2.9, 0.0, 2.9) + vec3<f32>(17.0, time * 1.1, 0.0)) - 0.5) * 0.34;
    var bent = n + mix(chop * (0.4 + 0.6 * fine), crest * (ridge - beside) * (0.50 * fine + 0.12) + chop * 0.25 * fine, drawn);
    bent = normalize(bent);
    // Foam: where the section has it, torn into lace as it thins; drawn out up the face in threads
    let lace = noise(at * vec3<f32>(1.4, 1.4, 1.4) + vec3<f32>(0.0, time * 0.4, 0.0)) * 0.5 + noise(at * 3.9 + 7.0) * 0.32 + noise(at * 10.0 + 3.0) * 0.18;
    // (what foam lay on the water before it is drawn up the face with it: threads, finer towards the crest)
    let strand = noise(vec3<f32>(in.uv.x * 2.3, up_it * 0.13 + time * 0.35, 9.0)) * 0.55 + noise(vec3<f32>(in.uv.x * 6.5, up_it * 0.30 + time * 0.6, 21.0)) * 0.45;
    let lying = smoothstep(0.50, 0.72, noise(vec3<f32>(in.uv.x * 0.16, time * 0.10, 33.0)));
    let threads = smoothstep(0.58, 0.74, strand) * lying * 0.55 * smoothstep(0.74, 0.80, in.uv.y) * (1.0 - smoothstep(0.90, 0.94, in.uv.y));
    let white = saturate(smoothstep(0.62 - in.uv_b.y * 0.85, 0.80 - in.uv_b.y * 0.70, lace) * smoothstep(0.02, 0.2, in.uv_b.y) + threads * smoothstep(0.35, 0.65, lace));
    // The water: dark blue where it is deep behind the face, clear blue-green where the light comes through
    // it, near the crest and in the lip
    let thin = saturate(in.uv_b.x);
    let height = saturate((at.y - wave.last.w) / max(wave.now.y, 1.0));
    let deep = vec3<f32>(0.0025, 0.019, 0.030);
    let clear = vec3<f32>(0.018, 0.230, 0.245);
    // (the sea's own colour until it stands up, and on its back)
    let past = -in.uv.x * wave.way.w;
    let standing = smoothstep(-44.0, -6.0, past) * smoothstep(0.20, 0.34, in.uv.y);
    let body = mix(deep, clear, standing * saturate(0.03 + 0.50 * height * height + 0.75 * thin));
    // (white water is heaps and hollows of bubbles: grey-green in the hollows, where the light has been
    // through it)
    let pile = noise(at * 1.1 + vec3<f32>(0.0, -time * 0.7, 0.0)) * 0.5 + noise(at * 2.6 + vec3<f32>(9.0, -time * 1.2, 0.0)) * 0.3 + noise(at * 6.5) * 0.2;
    let froth = mix(vec3<f32>(0.22, 0.36, 0.38), vec3<f32>(0.72, 0.74, 0.75), smoothstep(0.28, 0.62, pile));
    pbr.material.base_color = vec4<f32>(mix(body, froth, white), 1.0);
    pbr.material.perceptual_roughness = mix(0.12, 0.95, white);
    pbr.material.metallic = 0.0;
    pbr.material.diffuse_transmission = mix((0.28 + 0.60 * thin) * standing, 0.35, white);
    pbr.material.thickness = 0.0;
    let foam_bumps = (vec3<f32>(noise(at * 1.3 + vec3<f32>(0.0, -time * 0.7, 0.0)) - 0.5, 0.0, noise(at * 1.3 + vec3<f32>(40.0, -time * 0.7, 0.0)) - 0.5) * 1.6 + vec3<f32>(noise(at * 4.1) - 0.5, 0.0, noise(at * 4.1 + 40.0) - 0.5) * 1.0) * white;
    pbr.diffuse_occlusion *= mix(1.0, 0.45 + 0.75 * smoothstep(0.25, 0.65, pile), white);
    pbr.N = normalize(select(-bent, bent, is_front) + foam_bumps);
    pbr.world_normal = select(-n, n, is_front);
    // (in the hollow little of the sky is seen)
    let inside = smoothstep(0.58, 0.66, in.uv.y) * (1.0 - smoothstep(0.84, 0.92, in.uv.y)) * smoothstep(3.0, 11.0, -in.uv.x * wave.way.w) * (1.0 - smoothstep(14.0, 24.0, -in.uv.x * wave.way.w));
    pbr.diffuse_occlusion *= 1.0 - 0.55 * inside;
    pbr.specular_occlusion *= 1.0 - 0.6 * inside;
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    // Light through the thin of it, when the sun is behind: the green window near the crest
    let sun = lights.directional_lights[0];
    let through = pow(saturate(dot(normalize(at - view.world_position), sun.direction_to_light)), 3.0);
    let glow = sun.color.rgb * view.exposure * vec3<f32>(0.010, 0.085, 0.075) * (thin * 0.7 + 0.4 * height * height) * standing * (0.12 + 0.88 * through) * (1.0 - white);
    out.color = vec4<f32>(out.color.rgb + glow, 1.0);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    @if(VERTEX_UVS_A) {
        if gone(in.uv, in.position.xy) {
            discard;
        }
    }
    var out: FragmentOutput;
    @if(NORMAL_PREPASS)
    out.normal = vec4(in.world_normal * 0.5 + vec3(0.5), 1.0);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    @if(MOTION_VECTOR_PREPASS) {
        let clip_t = view.unjittered_clip_from_world * in.world_position;
        let previous_t = prepass_bindings::previous_view_uniforms.unjittered_clip_from_world * in.previous_world_position;
        out.motion_vector = (clip_t.xy / clip_t.w - previous_t.xy / previous_t.w) * vec2(0.5, -0.5);
    }
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    @if(VERTEX_UVS_A) {
        if gone(in.uv, in.position.xy) {
            discard;
        }
    }
}
