// What the terrain's and the plants' shaders share: the land's relief and light traced around the
// camera, and the light of leaves.

import bevy_pbr::render::mesh_view_bindings::{view, globals, lights};

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    pbr_lighting as lighting,
    pbr_lighting::LAYER_BASE,
    clustered_forward as clustering,
    shadows::{fetch_directional_shadow, virtual_shadows_in_use},
};
@if(!PREPASS_PIPELINE && ENVIRONMENT_MAP)
import bevy_pbr::light_probe::environment_map::environment_map_light;

// ---- The land's relief and light around the camera (`relief.rs`) ----
const RELIEF_SPACING: vec2<f32> = vec2<f32>(4.0, 12.0);
const RELIEF_SIDE: f32 = 2048.0;
/// How far from the camera a level goes, in texels: its tiles less the one the camera is in.
const RELIEF_REACH: f32 = 768.0;

struct Relief {
    /// The ground's normal, finer than the mesh's.
    normal: vec3<f32>,
    /// The sun seen, 0 to 1, with the sharp edge of a shadow cast by land.
    sun: f32,
    /// The share of the sky seen.
    sky: f32,
    /// How much of this there is here: 0 past its reach and where it is not traced yet.
    weight: f32,
}

fn relief_at(map: vec2<f32>, relief_near: texture_2d<f32>, relief_far: texture_2d<f32>, relief_sampler: sampler) -> Relief {
    let off = abs(map - view.world_position.xz - globals.origin);
    let far = max(off.x, off.y);
    let a = textureSampleLevel(relief_near, relief_sampler, map / (RELIEF_SIDE * RELIEF_SPACING.x), 0.0);
    let b = textureSampleLevel(relief_far, relief_sampler, map / (RELIEF_SIDE * RELIEF_SPACING.y), 0.0);
    let reach = RELIEF_SPACING * RELIEF_REACH;
    let wa = (1.0 - smoothstep(reach.x * 0.8, reach.x, far)) * smoothstep(0.0, 0.05, a.a);
    let wb = (1.0 - smoothstep(reach.y * 0.8, reach.y, far)) * smoothstep(0.0, 0.05, b.a) * (1.0 - wa);
    let total = wa + wb;
    var out: Relief;
    out.weight = total;
    if total <= 0.0 {
        out.normal = vec3<f32>(0.0, 1.0, 0.0);
        out.sun = 1.0;
        out.sky = 1.0;
        return out;
    }
    let xz = (a.xy * wa + b.xy * wb) / total;
    out.normal = normalize(vec3<f32>(xz.x, sqrt(max(1.0 - dot(xz, xz), 0.01)), xz.y));
    // (each level's depth in the shadow first: mixed as depths, two edges gave a third. On walls
    // the ground climbs by tens of metres from one texel to the next, and the depth with it: a
    // sharp edge drew each of them as a contour line. The steeper the softer)
    let soft = 0.5 + 9.0 * smoothstep(0.62, 0.3, out.normal.y);
    out.sun = (smoothstep(soft, -soft, a.b) * wa + smoothstep(soft, -soft, b.b) * wb) / total;
    out.sky = (a.a * wa + b.a * wb) / total;
    return out;
}

// ---- The clouds' shade (`cumulus.rs`) ----
const CLOUD_TILE: f32 = 98304.0;
const CLOUD_WIND: vec2<f32> = vec2<f32>(6.0, 2.0);
const CAP_CENTRE: vec2<f32> = vec2<f32>(-8000.0, -4000.0);
const CAP_SIDE: f32 = 65536.0;

/// How much of the sun the clouds let through to `p` (on the map): where the sun's way up from it
/// meets the level of their base, the share that gets there; over that level, less and less of it.
fn cloud_shade(p: vec3<f32>, shade: texture_2d_array<f32>, shade_sampler: sampler) -> f32 {
    let base = textureSampleLevel(shade, shade_sampler, vec2<f32>(0.5), 0, 0.0).g;
    if base <= 1.0 {
        return 1.0;
    }
    let sun = lights.directional_lights[0].direction_to_light;
    let q = p.xz + sun.xz / max(sun.y, 0.08) * max(base - p.y, 0.0);
    let drifting = textureSampleLevel(shade, shade_sampler, (q - CLOUD_WIND * globals.time) / CLOUD_TILE, 0, 0.0).r;
    let uv = (q - CAP_CENTRE) / CAP_SIDE + 0.5;
    let inside = all(uv > vec2<f32>(0.002)) && all(uv < vec2<f32>(0.998));
    let standing = select(1.0, textureSampleLevel(shade, shade_sampler, uv, 1, 0.0).r, inside);
    return mix(min(drifting, standing), 1.0, smoothstep(base + 150.0, base + 1100.0, p.y));
}

// ---- The forest's shade on itself (`canopy_shade.rs`) ----
/// Between these distances it takes over from virtual shadow maps, where they are in use.
const VIRTUAL_REACH: vec2<f32> = vec2<f32>(1800.0, 2600.0);
const CANOPY_SPACING: vec4<f32> = vec4<f32>(0.5, 1.25, 3.2, 8.0);
const CANOPY_SIDE: f32 = 1024.0;
/// How far from the camera a level goes, in texels.
const CANOPY_REACH: f32 = 370.0;

/// The share of the sun that the plants around let through to `p` (on the map), by how far under
/// the height their shade reaches there it lies, and how far that stands in for the shadow maps
/// `range` metres from the camera.
fn canopy_shade(p: vec3<f32>, range: f32, shade: texture_2d_array<f32>, shade_sampler: sampler) -> vec2<f32> {
    var stands_in = smoothstep(62.0, 125.0, range);
@if(!PREPASS_PIPELINE) {
    // (virtual shadow maps are as sharp as the picture as far as a crown can be told from the next)
    if virtual_shadows_in_use() { stands_in = smoothstep(VIRTUAL_REACH.x, VIRTUAL_REACH.y, range); }
}
    if stands_in <= 0.0 {
        return vec2<f32>(1.0, 0.0);
    }
    // (past the last level as light as it is on average: crowns there are a few pixels)
    var lit = 0.86;
    for (var i = 3; i >= 0; i--) {
        let reach = CANOPY_SPACING[i] * CANOPY_REACH;
        let w = 1.0 - smoothstep(reach * 0.55, reach, range);
        // (a level further in has taken over altogether)
        if w <= 0.0 || (i > 0 && range < CANOPY_SPACING[i - 1] * CANOPY_REACH * 0.55) {
            continue;
        }
        let height = textureSampleLevel(shade, shade_sampler, p.xz / (CANOPY_SPACING[i] * CANOPY_SIDE), i, 0.0).r * 2500.0 - 100.0;
        let soft = 0.5 + 0.32 * CANOPY_SPACING[i];
        lit = mix(lit, mix(0.04, 1.0, smoothstep(-soft, soft, p.y - height + 0.25)), w);
    }
    return vec2<f32>(lit, stands_in);
}

// ---- Light from voxels (`voxel_light.rs`) ----
const VOXEL_SPACING: array<f32, 5> = array<f32, 5>(2.0, 4.0, 8.0, 16.0, 32.0);
/// Columns from the camera at which a level is gone over into the next.
const VOXEL_REACH: f32 = 46.0;

struct VoxelLight {
    /// The share of the light of an open sky that gets to a surface.
    sky: f32,
    /// The sun's light that gets there by way of what it falls on around, beside what a surface that faces the
    /// sun gets of it.
    sunlit: vec3<f32>,
    /// How far this stands in for what is baked: 0 where it is not in use or not there yet.
    weight: f32,
}

/// At `p` (on the map), for a surface that faces `n`.
fn voxel_light(p: vec3<f32>, n: vec3<f32>, ground: texture_2d_array<f32>, sunlit: texture_3d<f32>, sky: texture_3d<f32>, wrap: sampler) -> VoxelLight {
    var out = VoxelLight(1.0, vec3<f32>(0.0), 0.0);
    if textureLoad(ground, vec2<u32>(0u), 5, 0).r < 0.5 { return out; }
    let off = abs(p.xz - view.world_position.xz - globals.origin);
    let far = max(off.x, off.y);
    var light = vec4<f32>(0.0);
    var seen = vec4<f32>(0.0);
    var left = 1.0;
    for (var i = 0; i < 5; i++) {
        let reach = VOXEL_SPACING[i] * VOXEL_REACH;
        var w = left * (1.0 - smoothstep(reach * 0.7, reach, far));
        if w <= 0.0 { continue; }
        // (how far its tile is shown: one that has no light yet leaves the place to the next level)
        let tile = vec2<i32>(floor(p.xz / (VOXEL_SPACING[i] * 16.0))) & vec2<i32>(7);
        w *= textureLoad(ground, tile + vec2<i32>(8, i * 8), 5, 0).r;
        if w <= 0.0 { continue; }
        let uv = p.xz / (VOXEL_SPACING[i] * 128.0);
        let foot = textureSampleLevel(ground, wrap, uv, i, 0.0).r;
        let layer = clamp((p.y - foot * 2500.0 + 100.0) / 2.5, 0.5, 15.5);
        let at = vec3<f32>(uv, (f32(i) * 16.0 + layer) / 80.0);
        light += w * textureSampleLevel(sunlit, wrap, at, 0.0);
        seen += w * textureSampleLevel(sky, wrap, at, 0.0);
        left -= w;
        if left < 0.01 { break; }
    }
    out.weight = 1.0 - left;
    if out.weight <= 0.0 { return out; }
    light /= out.weight;
    seen /= out.weight;
    // (what faces `n` gets of a sky seen as these two say, beside what it gets of one open to the horizon)
    let gets = max(light.a + 2.0 * dot(seen.xyz, n), 0.0);
    out.sky = min(gets / (0.5 + 0.5 * max(n.y, -0.6)), 1.15) + seen.w;
    out.sunlit = max(light.rgb, vec3<f32>(0.0));
    // Under a closed wood what is left has come down through the crowns, from leaf to leaf: two or three hundredths of the
    // day over them, greener, from above. The rays know nothing of it, a crown lets none of them through, and the
    // floor of the forest had a tenth of that: black to who stands on it. (For who is there: from the air those are the
    // dark gaps between the crowns, as dark as on a photograph)
    let under = (1.0 - smoothstep(0.02, 0.3, light.a)) * (1.0 - smoothstep(70.0, 260.0, far)) * (0.62 + 0.38 * n.y);
    out.sky += 0.016 * under;
    out.sunlit += vec3<f32>(0.021, 0.034, 0.010) * under;
    return out;
}

/// The light of leaves, in place of the standard material's. A leaf throws back part of the sun's
/// light and lets about as much through, yellower; what is in a crown sees the sky only upwards,
/// and round it other leaves, lit or not. (The standard material has translucency, but lights its
/// far side with the whole sky, unoccluded: half of all the light in a forest's shade)
///
/// `open`: the share of the sky's light that gets there; `sun`: of the sun's, before the shadow
/// maps; `sky_tint`: the share of the sky the land around leaves open and what that land sends back;
/// `bent`: the way out of the crown; `canopy`: `canopy_shade`'s.
// ---- Foam ----
/// How far `p` is from the threads of a sheet of foam that thins: 0 on them to 1 in the middle of
/// its widest holes, evenly spread, so that cut at a share it covers that share. The pattern grown in
/// `docs/trade_wind/grow_sea.py`, `tile` metres a repeat, swaying a little; `size`: metres a pixel.
fn foam_walls(p: vec2<f32>, tile: f32, size: f32, pattern: texture_2d<f32>, pattern_sampler: sampler) -> f32 {
    let q = p / tile;
    let sway = vec2<f32>(sin(globals.time * 0.7 + q.y * 9.0), cos(globals.time * 0.6 + q.x * 8.0)) * 0.012;
    return 1.0 - textureSampleLevel(pattern, pattern_sampler, q + sway, max(log2(size / tile * 256.0) - 0.5, 0.0)).r;
}

// ---- Stands of trees ----
fn stand_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn stand_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(stand_hash(i), stand_hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(stand_hash(i + vec2<f32>(0.0, 1.0)), stand_hash(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

/// The tone of the wood about `m` (on the map), over its trees' own: stands a hundred to three
/// hundred metres across, darker or paler, bluer or yellower: the soil, the age, the kinds that
/// hold the ground there. From the air it is what a forest is told from a carpet by. The same for
/// the trees near by and the forest painted past them.
fn stand_tone(m: vec2<f32>) -> vec3<f32> {
    let light = stand_noise(m / 310.0 + 21.0) * 0.5 + stand_noise(m / 92.0 + 5.0) * 0.5;
    let kind = stand_noise(m / 190.0 - 40.0) * 0.6 + stand_noise(m / 57.0 + 9.0) * 0.4;
    return exp((light - 0.52) * 1.35) * mix(vec3<f32>(0.84, 1.0, 1.08), vec3<f32>(1.2, 1.04, 0.82), smoothstep(0.25, 0.75, kind));
}

/// What a leaf's wax mirrors of all the sky over it, whatever its pigment takes in: next to a
/// green leaf's few percent nearly as much again, and bluer. (Without it the shade of a forest was
/// a dark yellow; on photographs it is a dark, cold green)
const LEAF_WAX: f32 = 0.034;

/// A white, matte surface that faces the sun.
@if(!PREPASS_PIPELINE)
fn facing_the_sun(position: vec3<f32>) -> lighting::LightingInput {
    let L = lights.directional_lights[0].direction_to_light;
    var input: lighting::LightingInput;
    input.layers[LAYER_BASE].NdotV = 1.0;
    input.layers[LAYER_BASE].N = L;
    input.layers[LAYER_BASE].R = L;
    input.layers[LAYER_BASE].perceptual_roughness = 1.0;
    input.layers[LAYER_BASE].roughness = 1.0;
    input.P = position;
    input.V = L;
    input.diffuse_color = vec3<f32>(1.0);
    input.F_ab = vec2<f32>(0.1);
    return input;
}

/// What it sends back of the sun's light there (through the air above), where nothing is in the way.
@if(!PREPASS_PIPELINE)
fn sunlight_at(position: vec3<f32>) -> vec3<f32> {
    var input = facing_the_sun(position);
    let full = lighting::directional_light(0u, &input, true);
    // (an eye takes back part of the evening light's colour. A camera does not: by a sun four degrees
    // up green leaves are the yellow of an autumn wood)
    return mix(full, vec3<f32>(dot(full, vec3<f32>(0.2126, 0.7152, 0.0722))), 0.34 * (1.0 - smoothstep(0.08, 0.4, lights.directional_lights[0].direction_to_light.y)));
}

/// The light the sunlit land and trees around a surface send it, as it throws it back (`voxel_light`).
@if(!PREPASS_PIPELINE)
fn sent_by_the_sunlit(position: vec3<f32>, albedo: vec3<f32>, open: vec3<f32>, voxels: VoxelLight) -> vec3<f32> {
    if voxels.weight <= 0.0 { return vec3<f32>(0.0); }
    return albedo * open * sunlight_at(position) * voxels.sunlit * voxels.weight * view.exposure;
}

@if(!PREPASS_PIPELINE)
fn leaf_light(
    frag_coord: vec4<f32>,
    position: vec4<f32>,
    surface: vec3<f32>,
    N: vec3<f32>,
    bent: vec3<f32>,
    albedo: vec3<f32>,
    open: f32,
    sun: f32,
    sky_tint: vec3<f32>,
    canopy: vec2<f32>,
    voxels: VoxelLight,
) -> vec3<f32> {
    let light = &lights.directional_lights[0];
    let L = (*light).direction_to_light;
    let V = normalize(view.world_position - position.xyz);
    let view_z = dot(vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z), position);
    var seen = sun;
    if seen > 0.0 && (*light).num_cascades > 0u {
        // (by the shadow maps near by, then by the canopy's own shade)
        var shadow = canopy.x;
        if canopy.y < 1.0 {
            // (a leaf is in the shade of what stands well before it, not of those beside it: in the
            // shadow maps a crown has fewer leaves and larger ones the further off it is, and each lay
            // over its neighbours. Their shade came in with the maps' leaves, some sixty metres from
            // the camera, and took half the light from crowns that face the sun)
            let range = distance(position.xyz, view.world_position);
            let before = vec4<f32>(position.xyz + L * clamp(range * 0.009, 0.02, 0.4), 1.0);
            shadow = mix(fetch_directional_shadow(0u, before, surface, view_z, frag_coord.xy), shadow, canopy.y);
        }
        seen *= shadow;
    }
    let sunlight = sunlight_at(position.xyz);

    let facing = dot(N, L);
    // (a patch of leaves is not one surface: some always face the sun)
    let front = mix(max(facing, 0.0), saturate((facing + 0.5) / 1.5), 0.35);
    let through = max(-facing, 0.0) * 0.45 + 0.12 * pow(saturate(-dot(V, L)), 4.0);
    let leaf_through = albedo * vec3<f32>(1.15, 1.25, 0.5);
    var light_out = sunlight * seen * (albedo * front + leaf_through * through);
    // The wax on it: a broad, weak shine
    let H = normalize(L + V);
    let shine = pow(saturate(dot(N, H)), 24.0) * (0.04 + 0.5 * pow(1.0 - saturate(dot(V, H)), 5.0)) * 1.6;
    light_out += sunlight * seen * shine * max(facing, 0.0) * open;

@if(ENVIRONMENT_MAP) {
    var input = facing_the_sun(position.xyz);
    input.layers[LAYER_BASE].N = bent;
    input.layers[LAYER_BASE].R = bent;
    let cluster = clustering::view_fragment_cluster_index(frag_coord.xy, view_z, false);
    var ranges = clustering::unpack_clusterable_object_index_ranges(cluster);
    let skylight = environment_map_light(&input, &ranges, false).diffuse;
    // (light that has gone from leaf to leaf on its way in: greener, and more of it the paler they
    // are)
    let in_depth = open / (1.0 - albedo * 2.0 * (1.0 - open));
    // (the wax sees all of the sky, its white horizon with its blue)
    let mirrored = mix(vec3<f32>(dot(skylight, vec3<f32>(0.2126, 0.7152, 0.0722))), skylight, 0.6);
    light_out += (albedo * in_depth * skylight + LEAF_WAX * open * mirrored) * mix(sky_tint, vec3<f32>(voxels.sky), voxels.weight);
    // (what the sunlit land and trees around send: `voxel_light`)
    light_out += albedo * in_depth * sunlight * voxels.sunlit * voxels.weight;
}
    // And what the sunlit leaves around send into the shade
    light_out += albedo * sunlight * vec3<f32>(0.035, 0.05, 0.012) * (1.0 - open) * max(L.y, 0.0) * sky_tint.g * (1.0 - voxels.weight);
    return light_out * view.exposure;
}
