// Rivers, cascades and waterfalls of the `tahiti` layout (`examples/3d/meshlet_forest/rivers.rs`).
//
// Each river is a ribbon: the first UV set holds the position across it (-1 at the left bank,
// 1 at the right) and the distance downstream in metres, the second the water's slope (drop
// over run) and the river's half width. Everything moves downstream at a speed that grows with
// the slope: ripples on calm stretches, white streaks on rapids, and where the slope is that of
// a cliff, a falling curtain of white water. Clear stream water shows its stony bed, tinted by
// depth; the sky reflects by Fresnel; Bevy's lighting adds the sun.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{globals, view, lights},
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_types,
    pbr_functions,
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
};
import bevy_pbr::render::shadows::fetch_directional_shadow;
import super::trade_wind_land::{voxel_light, sunlight_at};

@if(DEPTH_PREPASS)
import bevy_pbr::render::{
    mesh_view_bindings::depth_prepass_texture,
    view_transformations::{depth_ndc_to_view_z, position_world_to_view},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;
/// The light from voxels (`voxel_light`).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var voxel_ground: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var voxel_sunlit: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var voxel_sky: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var voxel_wrap: sampler;

/// Depth of water under this pixel, in metres, measured against the scene behind it (the depth
/// prepass); negative when there is no prepass.
fn measured_depth(in: VertexOutput, v: vec3<f32>) -> f32 {
@if(DEPTH_PREPASS) {
    let raw = textureLoad(depth_prepass_texture, vec2<i32>(in.position.xy), 0);
    let scene_z = depth_ndc_to_view_z(raw);
    let water_z = position_world_to_view(in.world_position.xyz).z;
    // View space looks down -z: the scene lies further (more negative) than the water
    let behind = max(water_z - scene_z, 0.0);
    // Along the ray, then straight down
    let along = behind * length(in.world_position.xyz - view.world_position.xyz) / max(-water_z, 1e-3);
    return along * max(abs(v.y), 0.05);
}
    return -1.0;
}

/// Slopes at which water turns to rapids, and to a waterfall (`rivers.rs`).
const RAPIDS: f32 = 0.12;
const FALL: f32 = 0.45;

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

/// The water sits in a bed carved finer than the far terrain's meshes: past the fine patch
/// the terrain's triangles bridge over the bed and would bury the water. Drawn a little
/// towards the camera, in proportion to the distance (about the terrain's error there), it
/// shows; ridges still hide it, being far thicker than that.
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    // (a puff of spray unfolds towards the eye: its size is in the normal's place)
    if vertex.uv_b.y > 150.0 && vertex.uv_b.y < 250.0 {
        let right = normalize(vec3<f32>(view.world_from_view[0].x, 0.0, view.world_from_view[0].z));
        world += vec4<f32>(right * vertex.uv.x * vertex.normal.x * 1.15 + vec3<f32>(0.0, vertex.uv.y * vertex.normal.x, 0.0), 0.0);
    }
    let to_eye = view.world_position.xyz - world.xyz;
    let distance = length(to_eye);
    // Pulled along the view ray (which never moves it on screen, only wins the depth test):
    // a few cm near, more past 150 m, where the terrain's coarser meshes cut across the
    // carved channel and would otherwise hide the water
    let pulled = world.xyz + to_eye / max(distance, 1e-3)
        * min(0.15 + max(distance - 150.0, 0.0) * 0.008, distance * 0.2);
    out.world_position = world;
    out.position = position_world_to_clip(pulled);
    out.world_normal = select(vec3<f32>(0.0, 1.0, 0.0), vertex.normal, vertex.uv_b.y > 150.0);
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

// ---- Water in the air (`falling_water` in `tahiti.rs`) ----

/// Three even numbers in 0 to 1 for a whole-numbered place (pcg3d): exact however long the clock has run.
fn lot(p: vec2<i32>, k: u32) -> vec3<f32> {
    var v = vec3<u32>(bitcast<vec2<u32>>(p), k) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3<f32>(v) * (1.0 / 4294967296.0);
}

fn soft_noise(p: vec2<f32>, k: u32) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(lot(i, k).x, lot(i + vec2<i32>(1, 0), k).x, u.x),
        mix(lot(i + vec2<i32>(0, 1), k).x, lot(i + vec2<i32>(1, 1), k).x, u.x),
        u.y,
    );
}

/// Falling water comes down in gouts, each a head with a tail behind it, in lanes `wide` metres apart, one every `beat`
/// seconds or so in each. `q`: metres across at the lip; `left`: when what is here left the lip (seconds), so that a gout keeps
/// its water, falls faster and faster and is drawn out as it does. Its mean is about a fifth.
fn gouts(q: f32, left: f32, wide: f32, beat: f32, k: u32) -> f32 {
    let c = q / wide;
    var sum = 0.0;
    for (var i = -1; i <= 1; i++) {
        let lane = i32(floor(c)) + i;
        let own = lot(vec2<i32>(lane, 71), k);
        let every = beat * (0.7 + 0.6 * own.x);
        let turn = left / every + own.y * 9.0;
        let since = fract(turn);
        let one = lot(vec2<i32>(lane, i32(floor(turn))), k + 1u);
        // (narrow at its head, ragged and wider behind)
        let reach = 0.26 + 0.28 * one.y + 0.42 * since;
        let off = abs(c - f32(lane) - 0.5 - (one.x - 0.5) * 0.8) / reach;
        let across = saturate(1.0 - off * off);
        sum += across * across * (0.2 + 0.8 * one.z * one.z) * smoothstep(0.0, 0.07, since) * exp(-since * 2.4) * (1.0 - smoothstep(0.8, 1.0, since));
    }
    return sum;
}

/// How much water there is in the way at a place across (metres at the lip) that left the lip when it did: a smooth sheet
/// at first, all gouts and threads once it has come apart (`apart`). `pixel`: metres across a pixel.
fn water_in_the_way(q: f32, left: f32, apart: f32, pixel: f32) -> f32 {
    let sheet = soft_noise(vec2<f32>(q * 1.1, left * 1.4), 1u) * 0.6 + soft_noise(vec2<f32>(q * 2.9, left * 3.3), 2u) * 0.4;
    let big = mix(0.2, gouts(q, left, 1.15, 0.85, 3u), 1.0 - smoothstep(0.5, 1.4, pixel));
    let mid = mix(0.2, gouts(q + 3.3, left, 0.46, 0.55, 5u), 1.0 - smoothstep(0.2, 0.6, pixel));
    let small = mix(0.2, gouts(q + 7.7, left, 0.17, 0.34, 7u), 1.0 - smoothstep(0.07, 0.22, pixel));
    let threads = mix(0.2, gouts(q + 1.9, left, 0.06, 0.2, 9u), 1.0 - smoothstep(0.025, 0.08, pixel));
    return mix(0.45 + 0.75 * sheet, 0.02 + 0.26 * sheet + big * 1.15 + mid * 1.1 + small * 0.8 + threads * 0.5, apart);
}

/// White water by the light there is: the sun where it gets there, the share of the sky a gorge leaves it, what the sunlit
/// walls send. `white`: how much of it there is, thin water is grey with what is behind it.
fn white_water(in: VertexOutput, v: vec3<f32>, n: vec3<f32>, white: f32) -> vec3<f32> {
    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT;
    pbr_input.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr_input.V = v;
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = n;
    pbr_input.N = n;
    let albedo = mix(vec3<f32>(0.21, 0.25, 0.265), vec3<f32>(0.68, 0.715, 0.73), white);
    pbr_input.material.base_color = vec4<f32>(albedo, 1.0);
    pbr_input.material.perceptual_roughness = 0.7;
    pbr_input.material.reflectance = vec3<f32>(0.25);
    let on_map = in.world_position.xyz + vec3<f32>(globals.origin.x, 0.0, globals.origin.y);
    let voxels = voxel_light(on_map + n * 1.6 + vec3<f32>(0.0, 1.0, 0.0), normalize(n + vec3<f32>(0.0, 0.5, 0.0)), voxel_ground, voxel_sunlit, voxel_sky, voxel_wrap);
    let sky = mix(0.55, saturate(voxels.sky), voxels.weight);
    pbr_input.diffuse_occlusion = vec3<f32>(sky);
    pbr_input.specular_occlusion = sky * 0.5;
    var colour = pbr_functions::apply_pbr_lighting(pbr_input).rgb;
    colour += albedo * sunlight_at(in.world_position.xyz) * voxels.sunlit * voxels.weight * view.exposure;
    // (as bright as a cloud at the most: white, not a hole in the picture)
    let most = max(colour.r, max(colour.g, colour.b));
    return colour * (1.05 * (1.0 - exp(-most / 1.05)) / max(most, 1e-4));
}

fn falling(in: VertexOutput, v: vec3<f32>, distance: f32) -> FragmentOutput {
    var out: FragmentOutput;
    let u = in.uv.x;
    let fallen = max(in.uv.y, 0.0);
    let drop = in.uv_b.x;
    let sheet = i32(in.uv_b.y - 299.5);
    let half = in.world_normal.y;
    let outwards = normalize(vec3<f32>(in.world_normal.x, 0.0, in.world_normal.z));
    // When what is here left the lip, at a walk
    let seconds = (sqrt(1.44 + 19.62 * fallen) - 1.2) / 9.81;
    let left = globals.time - seconds + f32(sheet) * 13.7;
    // (it wanders a little on its way, the more the longer it falls; places across are the lip's: it fans out)
    let wander = (soft_noise(vec2<f32>(fallen * 0.07, left * 0.45), 11u) - 0.5) * 0.7 + (soft_noise(vec2<f32>(fallen * 0.22 + 5.0, left * 1.1), 12u) - 0.5) * 0.14;
    let q = u * half * 1.35 + wander * smoothstep(0.5, 9.0, fallen) + f32(sheet) * 5.1;
    let pixel = max(fwidth(u) * half * 1.35, 1e-4);
    let apart = smoothstep(0.4, 5.5, fallen);
    let here = water_in_the_way(q, left, apart, pixel);
    let beside = water_in_the_way(q + 0.07, left, apart, pixel * 2.0);
    // Most of it comes down the middle; its edges fray
    let frayed = (soft_noise(vec2<f32>(u * 2.3 + f32(sheet) * 3.0, left * 0.9), 13u) - 0.5) * 0.55 * apart;
    let middle = 1.0 - smoothstep(mix(0.72, 0.18, apart), 1.02, abs(u) + frayed);
    // (the sheet on the rock clings to it as a film, the one in front is what has been thrown clear: threads and drops)
    var deep = pow(here, 1.25) * middle * mix(1.9, 2.6, apart);
    if sheet == 0 { deep *= 0.55; }
    if sheet == 2 { deep = max(here - 0.38, 0.0) * middle * 2.2 * smoothstep(1.0, 5.0, fallen); }
    var alpha = 1.0 - exp(-deep * 1.05);
    // (its foot is in its own spray)
    alpha *= 1.0 - 0.45 * smoothstep(drop - 2.5, drop, fallen);
    // (a fall kilometres off keeps a thread)
    alpha *= mix(1.0, 0.75, smoothstep(600.0, 2500.0, distance)) * (1.0 - smoothstep(7000.0, 11000.0, distance));
    if alpha < 0.004 { discard; }

    // At the lip it is water still, smooth and clear, dark with the rock under it
    let glass = 1.0 - smoothstep(0.25, 2.2, fallen + here * 0.7);
    let side = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), outwards));
    let swell = clamp((beside - here) * 4.5, -1.4, 1.4);
    let n = normalize(outwards + side * swell * select(1.0, -1.0, dot(side, vec3<f32>(dpdx(u), 0.0, 0.0)) < 0.0) + vec3<f32>(0.0, 0.35, 0.0));
    let white = saturate(0.02 + deep * 0.40) * (1.0 - 0.75 * glass);
    let colour = white_water(in, v, n, white) * mix(1.0, 0.5, f32(sheet == 0) * 0.8);
    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.world_position = in.world_position;
    pbr_input.frag_coord = in.position;
    pbr_input.V = v;
    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(select(colour, vec3<f32>(0.0), colour != colour), alpha * mix(1.0, 0.72, glass)));
    return out;
}

/// What it beats up where it lands: white in the middle, in rings and scraps that drift outwards and go.
fn beaten(in: VertexOutput, v: vec3<f32>) -> FragmentOutput {
    var out: FragmentOutput;
    let p = in.uv;
    let t = globals.time;
    let r = length(p);
    let round = atan2(p.y, p.x);
    let size = in.world_normal.y * 1.9;
    let ripples = soft_noise(vec2<f32>(round * 2.2 + 20.0, r * 5.0 - t * 1.9), 21u);
    let churn = soft_noise(p * size * 1.3 - normalize(p + 1e-4) * t * 1.1, 22u) * 0.5
        + soft_noise(p * size * 3.4 - normalize(p + 1e-4) * t * 1.9, 23u) * 0.32
        + soft_noise(p * size * 8.5 + vec2<f32>(t * 1.3, -t), 24u) * 0.18;
    let much = 1.32 * (1.0 - smoothstep(0.1, 1.0, r)) + (churn - 0.5) * 1.25 + (ripples - 0.5) * 0.45 * smoothstep(0.15, 0.6, r);
    let alpha = smoothstep(0.3, 1.15, much) * (1.0 - smoothstep(0.7, 1.0, r)) * 0.88;
    if alpha < 0.004 { discard; }
    let n = normalize(vec3<f32>((churn - 0.5) * 0.7, 1.0, (ripples - 0.5) * 0.7));
    let colour = white_water(in, v, n, saturate(0.25 + much * 0.6));
    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.world_position = in.world_position;
    pbr_input.frag_coord = in.position;
    pbr_input.V = v;
    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(select(colour, vec3<f32>(0.0), colour != colour), alpha));
    return out;
}

/// A puff of the spray that hangs over the pool: it boils up, thins and drifts. Soft against what stands in it.
fn spray(in: VertexOutput, v: vec3<f32>, distance: f32) -> FragmentOutput {
    var out: FragmentOutput;
    let t = globals.time;
    let size = in.world_normal.x;
    let own = in.world_normal.y * 7.3;
    let p = in.uv * size;
    let billow = soft_noise(vec2<f32>(p.x * 0.33 + own, p.y * 0.33 - t * 0.42), 31u) * 0.5
        + soft_noise(vec2<f32>(p.x * 0.85 - own + t * 0.1, p.y * 0.85 - t * 0.8), 32u) * 0.32
        + soft_noise(vec2<f32>(p.x * 2.1 + own, p.y * 2.1 - t * 1.4), 33u) * 0.18;
    let r = length(in.uv * vec2<f32>(1.0, 0.95));
    let shape = 1.0 - smoothstep(0.1, 1.0, r + (billow - 0.5) * 0.5);
    var alpha = shape * shape * smoothstep(0.2, 0.8, billow + shape * 0.35) * 0.42;
    let behind = measured_depth(in, v);
    alpha *= select(1.0, smoothstep(0.0, 0.16, behind / max(size, 1.0)), behind >= 0.0);
    alpha *= smoothstep(1.5, 9.0, distance) * (1.0 - smoothstep(900.0, 2200.0, distance));
    alpha = select(alpha, 0.0, alpha != alpha);
    if alpha < 0.004 { discard; }
    let n = normalize(vec3<f32>(v.x, 1.1, v.z));
    let colour = white_water(in, v, n, 0.75);
    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.world_position = in.world_position;
    pbr_input.frag_coord = in.position;
    pbr_input.V = v;
    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(select(colour, vec3<f32>(0.0), colour != colour), alpha));
    return out;
}

/// Slope of the ripple pattern at `x` across, `y` downstream.
fn ripple(x: f32, y: f32) -> vec2<f32> {
    let q = vec2<f32>(x * 0.9, y * 0.6);
    let n0 = value_noise(q);
    let n1 = value_noise(q + vec2<f32>(0.37, 0.0));
    let n2 = value_noise(q + vec2<f32>(0.0, 0.37));
    return vec2<f32>(n1 - n0, n2 - n0);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let across = in.uv.x;
    let along = in.uv.y;
    // (a lake carries minus its depth there instead of a slope)
    let slope = max(in.uv_b.x, 0.0);
    let lake_depth = max(-in.uv_b.x, 0.0);
    let half_width = in.uv_b.y;
    let p = in.world_position.xyz;
    let to_eye = view.world_position.xyz - p;
    let distance = length(to_eye);
    let v = to_eye / distance;
    if half_width > 350.0 { return beaten(in, v); }
    if half_width > 250.0 { return falling(in, v, distance); }
    if half_width > 150.0 { return spray(in, v, distance); }
    let lake = half_width > 39.0;

    // Flow: metres per second downstream, faster in the middle than at the banks
    let speed = (1.0 + 9.0 * saturate(slope)) * (1.0 - 0.6 * across * across);
    let t = globals.time;
    let x = across * half_width;
    // Ripples carried downstream (two layers half a cycle apart, crossfaded, so the pattern
    // never stretches)
    let cycle = 2.0;
    let phase_a = fract(t / cycle);
    let phase_b = fract(t / cycle + 0.5);
    let wa = 1.0 - abs(phase_a * 2.0 - 1.0);
    var slope_n = ripple(x, along - speed * cycle * phase_a) * wa
        + ripple(x, along - speed * cycle * phase_b + 13.0) * (1.0 - wa);
    if lake {
        slope_n = vec2<f32>(value_noise(p.xz * 0.5 + t * 0.3) - 0.5, value_noise(p.xz * 0.5 - t * 0.27 + 5.0) - 0.5) * 0.3;
    }
    let fade = 1.0 / (1.0 + distance / 150.0);
    let rough = 0.25 + 1.2 * saturate(slope / RAPIDS);
    let normal = normalize(vec3<f32>(-slope_n.x * rough * fade, 1.0, -slope_n.y * rough * fade));

    // White water: streaks stretched downstream on rapids, the whole width on falls, and a
    // line of foam where the water meets the banks
    let rapids = smoothstep(RAPIDS * 0.6, FALL, slope);
    let falls = smoothstep(FALL * 0.8, FALL * 1.4, slope);
    let streak = value_noise(vec2<f32>(x * 1.6, (along - t * speed) * 0.25))
        * 0.6 + value_noise(vec2<f32>(x * 4.0, (along - t * speed * 1.3) * 0.7)) * 0.4;
    var foam = rapids * smoothstep(0.55 - 0.35 * rapids, 0.85, streak);
    foam = max(foam, falls * (0.75 + 0.25 * streak));
    // (along the banks only where it runs: on a pool it was a white hem)
    foam = max(foam, smoothstep(0.75, 0.95, abs(across)) * 0.22 * smoothstep(0.02, 0.1, slope) * (0.5 + streak));
    // Clear water over a stony bed: deeper in the middle, red absorbed first
    // (a lake is deep: dark blue-green, its bed lost)
    // The real depth where the prepass gives it (no stripes from per-vertex guesses), else
    // the shapes the mesh carries
    let guessed = select(max(0.15, (1.0 - across * across) * clamp(half_width * 0.08, 0.3, 2.0)), lake_depth, lake);
    let measured = measured_depth(in, v);
    let depth = select(guessed, min(measured, 30.0), measured >= 0.0);
    // Dark basalt boulders and pebbles, wet (linear colour)
    let stones = 0.035 + 0.03 * value_noise(p.xz * 1.3) + 0.02 * value_noise(p.xz * 4.1);
    let bed = vec3<f32>(stones, stones * 1.05, stones * 1.0);
    // A lake's water is darker than a stream's (tannins, silt): its bed fades within metres
    let absorption = select(vec3<f32>(0.9, 0.45, 0.5), vec3<f32>(1.1, 0.55, 0.42), lake);
    let transmittance = exp(-absorption * depth * 2.2);
    // The light that gets there: the sun past what stands in its way, the share of the sky its valley leaves it, what the
    // sunlit leaves and walls send. (It had all of the sun and the sky wherever it ran: under the trees, where one's eyes
    // open for the shade, every stream was milk)
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let full_sun = lights.directional_lights[0].color.rgb * view.exposure;
    let view_z = dot(vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z), in.world_position);
    let sun_here = fetch_directional_shadow(0u, in.world_position, vec3<f32>(0.0, 1.0, 0.0), view_z, in.position.xy);
    let voxels = voxel_light(p + vec3<f32>(globals.origin.x, 1.5, globals.origin.y), vec3<f32>(0.0, 1.0, 0.0), voxel_ground, voxel_sunlit, voxel_sky, voxel_wrap);
    let sky_here = mix(0.6, saturate(voxels.sky), voxels.weight);
    let sun = full_sun * sun_here;
    let skylight = full_sun * vec3<f32>(0.14, 0.18, 0.25) * (0.12 + 0.88 * smoothstep(0.0, 0.4, towards_sun.y)) * sky_here;
    let light_in = sun * max(towards_sun.y, 0.0) + skylight + full_sun * max(towards_sun.y, 0.0) * voxels.sunlit * voxels.weight;
    // (clear but dark mountain water, a faint green from the forest above)
    let column = select(vec3<f32>(0.0006, 0.0016, 0.0009), vec3<f32>(0.0012, 0.005, 0.0085), lake);
    let in_water = bed / 3.14159 * light_in * transmittance + column * light_in * (1.0 - transmittance.g);

    let n_water = normalize(mix(normal, vec3<f32>(0.0, 1.0, 0.0), foam * 0.6));
    let r = reflect(-v, n_water);
    let fresnel = 0.02 + 0.98 * pow(1.0 - saturate(dot(n_water, v)), 5.0);
    // What the mirror shows: the forest standing on the banks where the reflected ray meets
    // it, the sky above it. The banks' trees are a wall some 16 m tall a few metres back from
    // each edge; a ray leaving the water towards a bank at `across` clears it or not by its
    // elevation, so the forest lies dark along both banks and the sky down the middle, as on
    // any calm river, and wider water shows more sky. Down the valley the far forest and the
    // hills stand a few degrees over the horizon. (A constant share of forest, as before,
    // gave one flat tone from bank to bank.)
    let dpx = dpdx(p);
    let dpy = dpdy(p);
    let up = vec3<f32>(0.0, 1.0, 0.0);
    let gradient = dpdx(across) * cross(dpy, up) + dpdy(across) * cross(up, dpx);
    let to_right = normalize(gradient * sign(dot(dpx, cross(dpy, up))) + vec3<f32>(1e-6, 0.0, 0.0));
    let flat = max(length(r.xz), 1e-3);
    let sideways = dot(r, to_right) / flat;
    let to_bank = half_width * (1.0 - across * sign(sideways)) / max(abs(sideways), 0.02) + 3.0;
    // (crowns of uneven height along the bank, and gaps between them)
    let along_bank = along + to_bank * sqrt(max(1.0 - sideways * sideways, 0.0)) * sign(dot(r.xz, cross(up, to_right).xz));
    let crowns = 16.0 * (0.55 + 0.75 * value_noise(vec2<f32>(along_bank * 0.11, sign(sideways) * 7.0))
        + 0.2 * value_noise(vec2<f32>(along_bank * 0.6, 3.0)));
    let tree_line = max(crowns / to_bank, 0.1 + 0.06 * value_noise(vec2<f32>(atan2(r.z, r.x) * 6.0, 1.0)));
    let rise = max(r.y, 0.0) / flat;
    let forest = select(1.0 - smoothstep(tree_line * 0.85, tree_line * 1.1, rise), 0.3 * (1.0 - smoothstep(0.1, 0.3, rise)), lake);
    // (sunlit crowns and their shaded depths)
    let leaves = vec3<f32>(0.022, 0.045, 0.016) * (0.6 + 0.9 * value_noise(vec2<f32>(along_bank * 0.35, rise * 9.0)));
    // (at dusk the banks' forest is in the mountains' shade long before the sky dims)
    let mirrored_forest = leaves * full_sun * (0.2 + 0.8 * sky_here) * 0.05 * (0.7 + 1.3 * max(towards_sun.y, 0.0)) * (0.15 + 0.85 * smoothstep(0.0, 0.35, towards_sun.y)) * forest;

    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT;
    pbr_input.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr_input.V = v;
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = in.world_normal;
    pbr_input.diffuse_occlusion = vec3<f32>(sky_here);
    pbr_input.N = n_water;
    pbr_input.material.base_color = vec4<f32>(vec3<f32>(0.92, 0.95, 0.96) * foam, 1.0);
    pbr_input.material.perceptual_roughness = mix(0.08, 0.75, foam);
    pbr_input.material.reflectance = vec3<f32>(mix(0.35, 0.5, foam));
    // The sky mirrored where the banks' forest leaves it in view: the environment map, so a
    // sunset's colours lie on the water (a fixed blue stood there before, glowing at dusk)
    pbr_input.specular_occlusion = (1.0 - forest) * smoothstep(0.0, 0.35, sky_here);
    var colour = pbr_functions::apply_pbr_lighting(pbr_input).rgb;

    // (the sky's own reflection came with the lighting above, from the environment map, where
    // the forest leaves it in view)
    colour += (in_water * (1.0 - fresnel) + mirrored_forest * fresnel) * (1.0 - foam);

    // Clear water: mostly the bed seen through it, the reflection taking over at grazing
    // angles; white water is opaque. The edge thins out over the stones, and from afar the
    // water all but vanishes (falls keep a faint white thread)
    let edge = 1.0 - smoothstep(0.7, 1.0, abs(across));
    // (and a body: half a metre of this water already hides most of its bed, as dark forest
    // rivers do; the thin clear film it was before read as a wet stain on the ground)
    let body = mix(0.2, 0.93, saturate(depth / 0.9));
    let clear = max(mix(0.18, 0.6, fresnel), max(body, fresnel));
    var alpha = max(clear, foam * 0.9) * max(edge, falls);
    // (streams vanish under the canopy from the air; the big rivers' water glints in their
    // gravel beds for kilometres, as from a plane)
    let big = smoothstep(5.0, 9.0, half_width);
    alpha *= max(1.0 - smoothstep(mix(900.0, 2500.0, big), mix(3000.0, 7000.0, big), distance), falls * 0.12);
    // Streams under the canopy: from more than a stone's throw only the trees show
    alpha *= mix(1.0 - smoothstep(150.0, 400.0, distance), 1.0, smoothstep(2.5, 6.0, half_width));
    // A lake: the bed shows through where it shoals, deep water is dark and opaque
    // (with the depth measured, shallows fade to nothing: the real shore shows through)
    let shallow_alpha = select(0.55, 0.0, measured >= 0.0);
    alpha = select(alpha, max(mix(shallow_alpha, 0.97, saturate(depth / 3.0)), clear * saturate(depth * 2.0)), lake);
    // A river's edge too, where its depth is known
    alpha = select(alpha, alpha * saturate(depth * 4.0), !lake && measured >= 0.0);

    var out: FragmentOutput;
    colour = select(min(colour, vec3<f32>(4000.0)), vec3<f32>(0.0), colour != colour);
    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, alpha));
    return out;
}
