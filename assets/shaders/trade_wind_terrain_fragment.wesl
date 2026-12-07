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
    mesh_view_bindings::{view, globals},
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

/// x, y: distances where the canopy rises to full height; z, w: where the lower canopy among
/// the trees rises from the ground.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fade: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var sand_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var sand_albedo_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var sand_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var sand_arm: texture_2d<f32>;

/// x, z of the lighting bake's north-west corner, metres per texel east and south.
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var<uniform> bake_grid: vec4<f32>;
/// Baked from the full-resolution ground: normal x, z; sun visibility; sky visibility.
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var bake: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var bake_sampler: sampler;
/// Baked bounce light (`bounce_bake` in `tahiti.rs`): sunlit terrain this point sees.
@group(constants::MATERIAL_BIND_GROUP) @binding(123) var bounce_map: texture_2d<f32>;
/// xy: map coordinates (x, z) of the render origin (`origin.rs`). World positions here are
/// near a moving origin: what is fixed to the map and seen from afar (the far canopy's crowns,
/// the rock scars) adds this; textures and other fine detail do not, and stay sharp.
@group(constants::MATERIAL_BIND_GROUP) @binding(124) var<uniform> map_origin: vec4<f32>;
/// The bake's bounce (coloured by the surfaces it came off), relative to the open sky's light
const BOUNCE_LIGHT: f32 = 1.0;

/// Sky light relative to sunlight on the terrain, to split the baked sun shadow from the sky's
/// occlusion when both are applied through the albedo.
const SKY_SHARE: f32 = 0.35;

@group(constants::MATERIAL_BIND_GROUP) @binding(111) var mud_albedo: texture_2d<f32>;
/// (one sampler for every sediment texture, one for the sand's: a stage has 16 at most)
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var mud_albedo_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var mud_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var gravel_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(117) var gravel_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(119) var gravel_arm: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(121) var floor_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(122) var floor_normal: texture_2d<f32>;

/// Parallax occlusion mapping: walks the view ray into the height field stored in `tex`'s
/// alpha (1 = top), `depth` deep in uv units, and returns the uv where it meets the surface.
/// Mip-correct (gradients of the original uv), and `depth` fades to 0 with distance so the
/// effect blends out gradually instead of switching off.
fn parallax(tex: texture_2d<f32>, samp: sampler, uv: vec2<f32>, view_ts: vec3<f32>, depth: f32) -> vec2<f32> {
    if depth <= 0.0 {
        return uv;
    }
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    let layers = mix(16.0, 8.0, abs(view_ts.z));
    let step_depth = 1.0 / layers;
    let delta = view_ts.xy / max(view_ts.z, 0.25) * depth / layers;
    var cur = uv;
    var cur_depth = 0.0;
    var h = 1.0 - textureSampleGrad(tex, samp, cur, dx, dy).a;
    var prev_h = h;
    for (var i = 0; i < 16; i++) {
        if cur_depth >= h || f32(i) >= layers {
            break;
        }
        prev_h = h;
        cur -= delta;
        cur_depth += step_depth;
        h = 1.0 - textureSampleGrad(tex, samp, cur, dx, dy).a;
    }
    // Between the last two steps, where the ray crossed the surface
    let after = h - cur_depth;
    let before = prev_h - (cur_depth - step_depth);
    let w = after / min(after - before, -1e-5);
    return mix(cur, cur + delta, saturate(w));
}

/// Brightens the texture (a darker, browner sand) to the pale coral sand of the island's beaches.
const SAND_TINT: vec3<f32> = vec3<f32>(1.9, 2.0, 2.15);
/// Wind direction over the beach (the trade wind), for the ripples.
const WIND: vec2<f32> = vec2<f32>(0.958, 0.287);

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i).x;
    let b = hash2(i + vec2<f32>(1.0, 0.0)).x;
    let c = hash2(i + vec2<f32>(0.0, 1.0)).x;
    let d = hash2(i + vec2<f32>(1.0, 1.0)).x;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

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

    // The lighting bake: past the distance where the terrain's mesh gets coarser than the
    // elevation model, its normal comes from the bake, so ridges and ravines keep their
    // shading; everywhere, the mountains' shadows and the sky the ground sees
    let bake_uv = (in.world_position.xz - bake_grid.xy) / (bake_grid.zw * vec2<f32>(textureDimensions(bake)));
    let baked = textureSample(bake, bake_sampler, bake_uv);
    let nxz = baked.xy * 2.0 - 1.0;
    let baked_normal = normalize(vec3<f32>(nxz.x, sqrt(max(1.0 - dot(nxz, nxz), 0.0)), nxz.y));
    let far = smoothstep(900.0, 2200.0, distance);
    pbr_input.world_normal = normalize(mix(pbr_input.world_normal, baked_normal, far));
    pbr_input.N = pbr_input.world_normal;
    // Past the shadow maps (450 m), where the forest is drawn, the bake that counts the
    // neighbouring crowns too (the bounce bake's alpha), as the shadow maps do nearer
    // (and from 30 to 140 m, as the trees do: see `trade_wind_tree.wesl`)
    let crowns_sun = textureSample(bounce_map, bake_sampler, bake_uv).a;
    let crown_shade = saturate(crowns_sun / max(baked.z, 0.02));
    // (the bake knows where the forest is: on bare ground its share is 1)
    let sun_seen = baked.z * mix(1.0, crown_shade, smoothstep(30.0, 140.0, distance));
    let sky_seen = mix(1.0, baked.w, 0.85);
    // How much forest there is here, from the canopy's height above the ground (cover times
    // `CANOPY_HEIGHT`, 24 m, times its bumps, about 0.78): the stand-in for crowns only as
    // dense as the trees planted (sparse at the forest's edge, where light gets in), not full
    // wherever the canopy rose half a metre (a dark band of fake forest along every edge)
    let cover = saturate(canopy / (24.0 * 0.78));
    let density = smoothstep(0.12, 0.6, cover);
    let present = select(0.0, smoothstep(fade.z, fade.w, distance), canopy > 0.5) * density;
    if present > 0.0 {
        // Metres one pixel covers here
        let footprint = length(fwidth(in.world_position.xyz));
        // (domain-warped: a cell pattern read as fish scales, the warp breaks its regularity)
        let p_raw = in.world_position.xz + map_origin.xy;
        let p2 = p_raw + vec2<f32>(value_noise(p_raw / 23.0), value_noise(p_raw / 23.0 + 17.0)) * 9.0;
        // Rainforest canopy as the air sees it: cauliflower crowns at three sizes (single
        // crowns of 5 and 10 m, groups of 28 m), each scale fading to its average where it
        // shrinks below a pixel
        let tiny = crowns(p2 + vec2<f32>(3.1, 7.9), 4.6);
        let small = crowns(p2, 10.0);
        let large = crowns(p2 + vec2<f32>(37.0, 11.0), 28.0);
        let w_tiny = 1.0 - smoothstep(0.4, 1.6, footprint);
        let w_small = 1.0 - smoothstep(0.8, 3.2, footprint);
        // (groups of crowns stay in view much further: past the last real trees they are what
        // gives the forest its speckle, as the trees' own geometry does before)
        let w_large = 1.0 - smoothstep(6.0, 16.0, footprint);
        // Far away, where single crowns and their groups are below a pixel, the canopy still has
        // structure: stands of emergent trees (80 m) and patches of different forest (230 m),
        // each with a sunlit and a shaded side, so the mountains keep their texture
        let stands = crowns(p2 * 0.97 + vec2<f32>(91.0, -23.0), 80.0);
        let patches = crowns(p2 + vec2<f32>(-310.0, 140.0), 230.0);
        let w_stands = 1.0 - smoothstep(30.0, 90.0, footprint);
        let slope = tiny.xy * w_tiny * 0.6 + small.xy * w_small * 0.9 + large.xy * w_large * 0.6
            + stands.xy * w_stands * 0.15;
        let height = mix(0.75, tiny.z, w_tiny * 0.5) * mix(0.75, small.z, w_small)
            * mix(0.8, 0.6 + 0.4 * large.z, w_large)
            * mix(0.85, 0.7 + 0.3 * stands.z, w_stands) * (0.8 + 0.2 * patches.z);
        let n = normalize(pbr_input.world_normal + vec3<f32>(slope.x, 0.0, slope.y) * present);
        pbr_input.N = n;
        // Gaps between crowns are deep and dark, crown tops catch the light. Matched to the
        // real trees where they end (measured on a render across the hand-over): as dark on
        // average, a little less blue, and as speckled, so the eye finds no edge
        let shade = mix(1.0, 0.12 + 1.0 * height, present);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(1.0), vec3<f32>(0.74, 0.8, 0.66), present), 1.0);
        // Species: each crown its own green, from dark glossy to pale lime, in larger patches
        // too, and here and there a pale, silvery crown (as the photographs show: flowering
        // or Cecropia-like trees)
        let cell = floor(p2 / 10.0);
        let crown_hue = hash2(cell).x * w_small;
        let patch_hue = value_noise(p2 / 140.0) * 0.6 + value_noise(p2 / 37.0) * 0.4;
        let hue = mix(0.5, crown_hue, 0.7) * 0.55 + patch_hue * 0.45;
        var tint = mix(vec3<f32>(0.62, 0.8, 0.62), vec3<f32>(1.45, 1.35, 0.7), hue);
        let silver = step(0.94, hash2(cell + 71.0).y) * w_small;
        tint = mix(tint, vec3<f32>(1.9, 2.0, 1.5), silver * 0.6);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(1.0), tint, present), 1.0);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, 1.0);
        // A canopy is a volume: the sky lights its top, little gets into it. Even where its
        // crowns are below a pixel, most of what the eye sees is leaves in their own shade
        // (without this, far forest read as a bright, lit carpet)
        let far = smoothstep(2.0, 12.0, footprint);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, (0.45 + 0.55 * height) * mix(1.0, 0.55, far), present));
        // Leaves seen in bulk are matte: a sheen here turned whole mountainsides sky-grey
        pbr_input.specular_occlusion *= mix(1.0, 0.2, present);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.95, present);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.25), present);
    }

    // Beach sand: a photographed sand texture at two scales (so it does not visibly tile), its
    // edge with the grass broken up by noise; wind ripples; a wet band at the waterline, dark
    // and glossy, whose edge moves with the swash
    // (the fine patch adds 4 to it, to tell itself apart; shares run from -1 to 1)
    let share = select(in.uv_b.y, in.uv_b.y - 4.0, in.uv_b.y > 2.5);
    let sand_share = max(share, 0.0);
    // (a lake delta's mud is carried as a negative share)
    let mud_share = max(-share, 0.0);
    if sand_share > 0.02 {
        let p = in.world_position.xz;
        // (the beach is sand; only its inland edge breaks up, in small tufts, not wide smears
        // of the untextured grass colour)
        let broken = saturate((sand_share - 0.3 + (value_noise(p / 2.0) - 0.5) * 0.18
            + (value_noise(p / 0.6) - 0.5) * 0.1) * 5.0 + 0.5);
        let N_s = pbr_input.world_normal;
        let T_s = normalize(vec3<f32>(1.0, 0.0, 0.0) - N_s * N_s.x);
        let B_s = cross(T_s, N_s);
        let view_ts = vec3<f32>(dot(pbr_input.V, T_s), dot(pbr_input.V, B_s), dot(pbr_input.V, N_s));
        // 3 cm of relief on a 2.4 m tile, fading out by 30 m
        let pom_depth = 0.03 / 2.4 * (1.0 - smoothstep(10.0, 30.0, distance));
        let uv_a = parallax(sand_albedo, sand_albedo_sampler, p / 2.4, view_ts, pom_depth);
        let rot = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
        let uv_b = rot * p / 7.3 + vec2<f32>(0.37, 0.71);
        let albedo = mix(
            textureSample(sand_albedo, sand_albedo_sampler, uv_a).rgb,
            textureSample(sand_albedo, sand_albedo_sampler, uv_b).rgb,
            0.4,
        ) * SAND_TINT * (0.9 + 0.2 * value_noise(p / 9.0));
        // Up close (the bird resting on it, a low pass along the shore): the same photograph
        // again at a hand's scale, where its grains are grains, sharpening the first; the
        // contrast the brightening to coral sand had flattened; and what real sand is flecked
        // with here, pale chips of coral and shell and dark grains of the island's basalt
        let near = 1.0 - smoothstep(4.0, 14.0, distance);
        let uv_c = mat2x2<f32>(0.6, -0.8, 0.8, 0.6) * p / 0.5;
        let grain = textureSample(sand_albedo, sand_albedo_sampler, uv_c).rgb;
        // (its tone against the photograph's own mean: light and dark grains, no overall shift)
        let grain_mean = dot(textureSampleLevel(sand_albedo, sand_albedo_sampler, uv_c, 9.0).rgb, vec3<f32>(0.33));
        let grain_tone = dot(grain, vec3<f32>(0.33)) / max(grain_mean, 0.02);
        var albedo_near = albedo * mix(1.0, clamp(grain_tone, 0.6, 1.5), 0.8 * near);
        let cell = floor(p * 260.0);
        let fleck = hash2(cell).x;
        let fleck_near = 1.0 - smoothstep(1.5, 7.0, distance);
        albedo_near = mix(albedo_near, vec3<f32>(0.95, 0.93, 0.88), step(0.988, fleck) * fleck_near * 0.8);
        albedo_near = mix(albedo_near, vec3<f32>(0.08, 0.08, 0.09), step(fleck, 0.022) * fleck_near * 0.85);
        let arm = textureSample(sand_arm, sand_albedo_sampler, uv_a).rgb;
        let tangent_coarse = textureSample(sand_normal, sand_albedo_sampler, uv_a).rgb * 2.0 - 1.0;
        let tangent_fine = textureSample(sand_normal, sand_albedo_sampler, uv_c).rgb * 2.0 - 1.0;
        let tangent_normal = vec3<f32>(tangent_coarse.xy * 1.3 + tangent_fine.xy * 1.4 * near, tangent_coarse.z);
        // Wind ripples, a few centimetres apart, wavering
        let along = dot(p, WIND) + value_noise(p / 1.7) * 0.5;
        // Faded out where they shrink under a few pixels, or they turn to moire
        let visible = 1.0 - smoothstep(0.015, 0.035, fwidth(along));
        let ripple = cos(along * 6.2831853 / 0.11) * 0.25 * value_noise(p / 2.5) * visible;
        // The swash: wet below a line that laps up and down the beach
        let height = in.world_position.y;
        // (a few cm only: a wider swash read as the water level changing)
        let lap = 0.03 * sin(globals.time * 0.7 + value_noise(p / 12.0) * 6.0);
        // (soaked below the last wave's line, a sharp edge; damp well above it, fading out)
        let soaked = 1.0 - smoothstep(0.32 + lap, 0.5 + lap, height + (value_noise(p / 1.3) - 0.5) * 0.12);
        let wet = max(soaked, 0.45 * (1.0 - smoothstep(0.5, 1.7, height)));
        let N0 = pbr_input.world_normal;
        let T = normalize(vec3<f32>(1.0, 0.0, 0.0) - N0 * N0.x);
        let B = cross(T, N0);
        let detail = vec3<f32>(tangent_normal.xy * mix(1.0, 0.3, wet), 1.0)
            + vec3<f32>(WIND.x * ripple, WIND.y * ripple, 0.0) * (1.0 - wet);
        let sand_n = normalize(T * detail.x + B * detail.y + N0 * detail.z);
        let w = broken;
        pbr_input.N = normalize(mix(pbr_input.N, sand_n, w));
        let sand_colour = albedo_near * mix(1.0, 0.5, wet);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, sand_colour, w), 1.0);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, mix(arm.g, 0.2, soaked * 0.9 + wet * 0.1), w);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, arm.r, w));
    }

    // River sediment (fans at mouths and lake inlets, gravel bars): photographed mud and river
    // pebbles, each at two scales and rotations so neither visibly tiles; pebbles on the
    // higher bars, mud in the hollows, braided channels of wet, glossy silt between them
    if mud_share > 0.02 {
        let p = in.world_position.xz;
        let rot = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
        let warp = vec2<f32>(value_noise(p / 17.0), value_noise(p / 17.0 + 9.0)) * 6.0;
        let q = p + warp;
        // Where the pebbles lie: bars, shaped by the flow
        let bars = smoothstep(0.42, 0.62, value_noise(q / 6.0 + 7.0) * 0.7 + value_noise(q / 1.7) * 0.3);
        // Channels: meandering, braided, fading out in places
        let ch = abs(value_noise(q / 7.0) - 0.5) * 2.0;
        let ch2 = abs(value_noise(q / 2.6 + 4.0) - 0.5) * 2.0;
        let braid = smoothstep(0.35, 0.6, value_noise(p / 23.0 + 5.0));
        let channel = (1.0 - smoothstep(0.05, 0.16, ch * (0.7 + 0.6 * ch2))) * braid * (1.0 - bars);
        // Wet near the water line and along the channels
        // (the vertex colour's alpha carries the height above the water the sediment was
        // laid in, a metre and a half to 1: wet below)
        var low = 0.0;
@if(VERTEX_COLORS) {
        low = 1.0 - smoothstep(0.1, 0.6, in.color.a);
}
        let wet = saturate(max(channel, low * 0.8) + smoothstep(0.6, 0.8, value_noise(p / 11.0 + 2.0)) * 0.4);
        let N_m = pbr_input.world_normal;
        let T_m = normalize(vec3<f32>(1.0, 0.0, 0.0) - N_m * N_m.x);
        let B_m = cross(T_m, N_m);
        let view_m = vec3<f32>(dot(pbr_input.V, T_m), dot(pbr_input.V, B_m), dot(pbr_input.V, N_m));
        let near_m = 1.0 - smoothstep(10.0, 30.0, distance);
        let uv_a = parallax(mud_albedo, mud_albedo_sampler, p / 2.2, view_m, 0.04 / 2.2 * near_m);
        let uv_b = rot * p / 6.1 + vec2<f32>(0.31, 0.77);
        let mud = mix(textureSample(mud_albedo, mud_albedo_sampler, uv_a).rgb,
            textureSample(mud_albedo, mud_albedo_sampler, uv_b).rgb, 0.45);
        let mud_t = textureSample(mud_normal, mud_albedo_sampler, uv_a).rgb * 2.0 - 1.0;
        // (river stones: 6 cm of relief on a 1.4 m tile)
        let guv_a = parallax(gravel_albedo, mud_albedo_sampler, p / 1.4, view_m, 0.06 / 1.4 * near_m);
        let guv_b = rot * p / 4.3 + vec2<f32>(0.53, 0.19);
        let gravel = mix(textureSample(gravel_albedo, mud_albedo_sampler, guv_a).rgb,
            textureSample(gravel_albedo, mud_albedo_sampler, guv_b).rgb, 0.35)
            // (Tahiti's river stones are dark basalt: greyer and darker than the Ganges')
            * vec3<f32>(0.62, 0.64, 0.7);
        let gravel_t = textureSample(gravel_normal, mud_albedo_sampler, guv_a).rgb * 2.0 - 1.0;
        let gravel_r = textureSample(gravel_arm, mud_albedo_sampler, guv_a).g;
        var colour = mix(mud, gravel, bars);
        colour = mix(colour, colour * 0.45, wet);
        let t_normal = mix(mud_t, gravel_t, bars);
        let N0 = pbr_input.world_normal;
        let T = normalize(vec3<f32>(1.0, 0.0, 0.0) - N0 * N0.x);
        let B = cross(T, N0);
        let detail = normalize(vec3<f32>(t_normal.xy * mix(1.0, 0.35, wet), 1.0));
        let sed_n = normalize(T * detail.x + B * detail.y + N0 * detail.z);
        pbr_input.N = normalize(mix(pbr_input.N, sed_n, mud_share));
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, colour, mud_share), 1.0);
        let rough = mix(mix(0.9, gravel_r, bars), 0.12, wet);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, rough, mud_share);
    }

    // The rainforest floor near the camera: leaf litter over dark soil with parallax, where the
    // canopy (sunk around the camera) has forest and no sand or mud; blended in over 40 to
    // 120 m so it never switches on
    let floor_w = density * (1.0 - smoothstep(40.0, 120.0, distance))
        * (1.0 - saturate(sand_share * 3.0)) * (1.0 - saturate(mud_share * 3.0));
    if floor_w > 0.01 {
        let pf = in.world_position.xz;
        let N_f = pbr_input.world_normal;
        let T_f = normalize(vec3<f32>(1.0, 0.0, 0.0) - N_f * N_f.x);
        let B_f = cross(T_f, N_f);
        let view_f = vec3<f32>(dot(pbr_input.V, T_f), dot(pbr_input.V, B_f), dot(pbr_input.V, N_f));
        let uv_f = parallax(floor_albedo, mud_albedo_sampler, pf / 2.0, view_f,
            0.05 / 2.0 * (1.0 - smoothstep(8.0, 25.0, distance)));
        let rot_f = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
        let col_f = mix(textureSample(floor_albedo, mud_albedo_sampler, uv_f).rgb,
            textureSample(floor_albedo, mud_albedo_sampler, rot_f * pf / 5.3 + 0.37).rgb, 0.35);
        let nt_f = textureSample(floor_normal, mud_albedo_sampler, uv_f).rgb * 2.0 - 1.0;
        let n_f = normalize(T_f * nt_f.x + B_f * nt_f.y + N_f * max(nt_f.z, 0.2));
        // (the forest floor is in the canopy's shade: darker than the photographed texture)
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, col_f * 0.55, floor_w), 1.0);
        pbr_input.N = normalize(mix(pbr_input.N, n_f, floor_w));
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.85, floor_w);
    }

    // Bare rock on the sheerest faces: grey scars where the cliff sheds its forest, streaked
    // down the fall line, in patches (as on the walls around Lake Vaihiria)
    let face = 1.0 - pbr_input.world_normal.y;
    let scar_patch = value_noise((in.world_position.xz + map_origin.xy) / 45.0 + vec2<f32>(4.0, 9.0));
    // (rare: the photographs show forest on all but a few of the sheerest faces)
    let scar = smoothstep(0.62, 0.75, face) * smoothstep(0.7, 0.8, scar_patch) * 0.8;
    if scar > 0.0 {
        let streak = value_noise(vec2<f32>(dot(in.world_position.xz + map_origin.xy, vec2<f32>(0.7, 0.7)) / 3.0, in.world_position.y / 25.0));
        let rock = vec3<f32>(0.21, 0.21, 0.19) * (0.7 + 0.5 * streak);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, rock, scar), 1.0);
        pbr_input.N = normalize(mix(pbr_input.N, pbr_input.world_normal, scar));
    }

    // Cliffs: these islands are stacks of lava flows, and a sheer face shows them: layers a
    // few metres thick, each its own shade of dark basalt, a shadowed seam between them,
    // cracked into columns; ferns and moss on every ledge and seep, so most of a face is
    // green and only its steepest runs are bare. (Without this a wall was one flat tone.)
    let cliff = smoothstep(0.42, 0.68, face) * (1.0 - present) * (1.0 - sand_share) * smoothstep(0.3, 2.0, in.world_position.y);
    if cliff > 0.0 {
        let pm = in.world_position.xz + map_origin.xy;
        let h = in.world_position.y;
        let size = length(fwidth(in.world_position.xyz));
        // (detail smaller than a few pixels fades to its mean, or it shimmers)
        let near_w = 1.0 - smoothstep(1.2, 4.5, size);
        let mid_w = 1.0 - smoothstep(6.0, 20.0, size);
        let along = dot(pm, vec2<f32>(0.71, 0.71));
        let across = dot(pm, vec2<f32>(-0.71, 0.71));
        let waver = value_noise(pm / 55.0) * 7.0 + value_noise(pm / 8.0) * 1.1;
        // (flows of uneven thickness: no two layers alike)
        let layer = (h + waver) / 6.5 + value_noise(vec2<f32>(h / 21.0, 1.7)) * 1.8;
        let tone = hash2(vec2<f32>(floor(layer), 3.0)).x;
        let f = fract(layer);
        let seam = smoothstep(0.0, 0.14, f) * (1.0 - smoothstep(0.86, 1.0, f));
        let joints = value_noise(vec2<f32>(along / 1.3, h / 30.0)) * 0.5 + value_noise(vec2<f32>(across / 1.3, h / 30.0)) * 0.5;
        let grain = value_noise(pm / 0.9 + h) * 0.5 + 0.5 * value_noise(vec2<f32>(along, h) / 3.5);
        var rock = vec3<f32>(0.062, 0.055, 0.05)
            * mix(0.9, 0.7 + 0.5 * tone, near_w)
            * mix(0.9, 0.62 + 0.38 * seam, near_w)
            * mix(1.0, 0.75 + 0.5 * joints, near_w)
            * mix(1.0, 0.8 + 0.4 * grain, near_w);
        // Wet streaks down the fall line, dark, where water seeps
        let seep = smoothstep(0.62, 0.8, value_noise(vec2<f32>(along / 7.0, across / 7.0)) * 0.7 + value_noise(vec2<f32>(along / 2.2, h / 60.0)) * 0.3);
        rock *= mix(1.0, 0.6, seep * mid_w);
        // Green: on the ledges (the top of each layer), in patches, and wherever the face eases
        let ledge = smoothstep(0.7, 0.95, f) * near_w;
        // (along the layers more than down them: growth follows the ledges)
        let patches = value_noise(pm / 16.0 + vec2<f32>(5.0, 1.0)) * 0.5 + value_noise(vec2<f32>(along / 11.0, h / 4.0)) * 0.5;
        let green = saturate(smoothstep(0.38, 0.6, patches + (0.8 - face) * 1.4) + ledge * 0.7 + seep * 0.3);
        let fern = vec3<f32>(0.03, 0.062, 0.018) * (0.7 + 0.6 * value_noise(pm / 2.3)) * mix(1.0, 0.75 + 0.5 * grain, near_w);
        let face_colour = mix(rock, fern, green);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, face_colour, cliff), 1.0);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, mix(0.86, 0.95, green), cliff);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.2), cliff);
        // Each layer's face leans out a little under its ledge: a tilt in the normal
        pbr_input.N = normalize(pbr_input.N + vec3<f32>(0.0, (0.5 - f) * 0.25 * near_w * cliff, 0.0));
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, 0.6 + 0.4 * seam, near_w * cliff));
    }

    // Under the sea, no glint: the water lies against the bed, so wet sand and silt are matte
    // there (the sea's own surface reflects). Glossy, they mirrored the low sun, and the water
    // showed that glint as a glowing green patch off the beach
    let submerged = 1.0 - smoothstep(-0.4, 0.05, in.world_position.y);
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.95, submerged);
    pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.0), submerged);

    // Through the albedo, as Bevy's lighting has no hook for a baked sun shadow: the light a
    // point gets, sun (if it sees it) plus the sky it sees, relative to full sun plus sky
    let bounce = textureSample(bounce_map, bake_sampler, bake_uv).rgb * BOUNCE_LIGHT;
    let lit = (sun_seen + SKY_SHARE * (sky_seen + bounce)) / (1.0 + SKY_SHARE);
    // (on the sun too, as the trees: see `trade_wind_tree.wesl`)
    pbr_input.directional_shadow_factor *= sun_seen;
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * lit, 1.0);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    // No infinity or NaN past this point: one spreads through the frame's full-screen passes
    // and blacks it out
    out.color = vec4<f32>(select(min(out.color.rgb, vec3<f32>(4000.0)), vec3<f32>(0.0), out.color.rgb != out.color.rgb), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
