// The island's trees: Bevy's standard material plus the terrain's lighting bake, so the
// mountains' shadows (long at sunset, far past the shadow cascades) and the sky a valley
// floor loses darken the forest as they darken the ground under it.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    mesh_view_bindings::{view, globals, lights},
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
import super::trade_wind_land::{relief_at, cloud_shade, stand_tone, canopy_shade, voxel_light, VoxelLight};
@if(!PREPASS_PIPELINE)
import super::trade_wind_land::{leaf_light, sent_by_the_sunlit};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::shadows::virtual_shadows_in_use;

@if(MESHLET_MESH_MATERIAL_PASS)
import bevy_pbr::meshlet::visibility_buffer_resolve::{resolve_vertex_output, VertexOutput as MeshletOutput};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var bake: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var bake_sampler: sampler;
/// x, z of the bake's north-west corner, metres per texel east and south.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> bake_grid: vec4<f32>;
/// Baked bounce light (`bounce_bake` in `tahiti.rs`): sunlit terrain this point sees.
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var bounce_map: texture_2d<f32>;
/// The bake's bounce (coloured by the surfaces it came off), relative to the open sky's light
const BOUNCE_LIGHT: f32 = 1.0;

/// The crown in the model's space: centre x, y, z and horizontal radius.
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> crown: vec4<f32>;
/// x: 1 for leaves, 2 for a palm's; y: 1 for a rock; z: 1 for what stands on the ground; w: 1 for the foliage of
/// the grown trees (`docs/trade_wind/grow_trees.py`).
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> tree_flags: vec4<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(106) var relief_near: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var relief_far: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var relief_sampler: sampler;

/// The foliage tiles, a layer a kind of leaf: albedo and how open each point is; normal (across
/// in x and y, outwards in z) and height.
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var tile_albedo: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var tile_normal: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var tile_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var cloud_shades: texture_2d_array<f32>;
/// The crowns seen from their foot, a layer a plant, the hemisphere unfolded (`form` in
/// `grow_trees.py`): which way they face and how open; tone, how far out, heads (1) and creases.
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var form_a: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var form_b: texture_2d_array<f32>;
/// A crown's radius, its foot over the ground, its height over that.
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var<uniform> form_sizes: array<vec4<f32>, 16>;
@group(constants::MATERIAL_BIND_GROUP) @binding(116) var canopy_shades: texture_2d_array<f32>;
/// The light from voxels (`voxel_light`).
@group(constants::MATERIAL_BIND_GROUP) @binding(117) var voxel_ground: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(118) var voxel_sunlit: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(119) var voxel_sky: texture_3d<f32>;
/// A texel of them, in crown radii.
const FORM_TEXEL: f32 = 1.5708 / 128.0;
/// The tiles' sides in metres (`LEAVES` in `grow_trees.py`), and their texels.
const TILE_METRES: array<f32, 5> = array<f32, 5>(9.0, 7.5, 9.0, 5.0, 5.0);
const TILE_TEXELS: f32 = 1024.0;

/// Half the height of a crown beside its radius, and how far into it the sun gets, in radii.
const CROWN_TALL: f32 = 0.75;
const CROWN_OPEN: f32 = 0.3;
/// The leaves' light seen in bulk beside single leaves'.
const CROWN_LIGHT: f32 = 1.15;

/// A rock close to: the scans stand at several times their size, and were smooth lumps from a few
/// metres. Over them the mountain's own basalt, and its moss where they are green (the terrain's tiles,
/// which rocks have in `tile_albedo` and `tile_normal`), laid from three sides; gone by forty metres.
struct Grain {
    tint: vec3<f32>,
    normal: vec3<f32>,
    /// 1 on high points, 0 in hollows.
    height: f32,
}

const GRAIN_METRES: f32 = 1.5;
const BASALT: i32 = 0;
const MOSS: i32 = 1;

/// Where a side of the tiles is laid: its place on them (metres), and its two ways in the world.
fn grain_side(k: i32, p: vec3<f32>) -> mat3x3<f32> {
    // (each side's own place on the tile, or the three would meet in a mirror)
    if k == 0 {
        return mat3x3<f32>(vec3<f32>(p.zy, 0.0), vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 1.0, 0.0));
    }
    if k == 1 {
        return mat3x3<f32>(vec3<f32>(p.xz + 0.37, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0));
    }
    return mat3x3<f32>(vec3<f32>(p.xy + 0.71, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0));
}

/// Out in the wind and the sun the moss holds on in cushions, where the rock is hollow or turned from
/// the light: 1 in one, 0 on bare rock, its edge following the stone's own grain. (All over, a rock's
/// top passed for a lawn)
fn moss_held(p: vec3<f32>, up: f32, stone: f32) -> f32 {
    let cushion = solid_noise(p * 1.9) * 0.55 + solid_noise(p * 5.3 + 7.1) * 0.3 + solid_noise(p * 17.0 + 2.3) * 0.15;
    return smoothstep(0.49, 0.55, cushion + 0.10 * (1.0 - up) - 0.14 * (stone - 0.5));
}

fn grain(at: vec3<f32>, n: vec3<f32>, face: vec3<f32>, albedo: vec3<f32>, distance: f32, to_eye: vec3<f32>, weathered: bool) -> Grain {
    var out = Grain(vec3<f32>(1.0), n, 0.5);
    let near = 1.0 - smoothstep(14.0, 40.0, distance);
    if near <= 0.0 {
        return out;
    }
    let pixels = 0.5 * view.viewport.w * view.clip_from_view[1][1] / max(distance, 0.05);
    let lod = max(log2(2048.0 / GRAIN_METRES / pixels) + view.mip_bias, 0.0);
    var w = abs(face) * abs(face);
    w = w * w;
    w /= w.x + w.y + w.z;
    let mossy = smoothstep(0.02, 0.14, (albedo.g - max(albedo.r, albedo.b)) / max(albedo.g, 0.01));
    let main = select(select(2, 1, w.y > w.z), select(2, 0, w.x > w.z), w.x > w.y);
    // Close to, deep enough to see into: the eye's ray followed down into the stone's own relief, on
    // the side it is met
    var p = at;
    let deep = select(0.028, 0.04, weathered) * (1.0 - smoothstep(4.0, 11.0, distance));
    if deep > 0.001 {
        const STEPS: i32 = 12;
        let into = to_eye / max(dot(to_eye, face), 0.22) * deep;
        var last = 0.0;
        for (var s = 1; s <= STEPS; s++) {
            let down = f32(s) / f32(STEPS);
            let q = at - into * down;
            let uv = grain_side(main, q)[0].xy / GRAIN_METRES;
            let stone = textureSampleLevel(tile_albedo, tile_sampler, uv, BASALT, lod + 0.5).a;
            var held = mossy;
            if weathered {
                held *= moss_held(at, face.y, stone);
            }
            // (the cushions stand over the stone)
            let h = mix(stone * select(1.0, 0.7, weathered), 0.3 + 0.7 * textureSampleLevel(tile_albedo, tile_sampler, uv * 1.7, MOSS, lod + 1.26).a, held);
            let above = (1.0 - down) - h;
            if above <= 0.0 || s == STEPS {
                let share = saturate(last / max(last - above, 1e-4));
                p = at - into * (down - (1.0 - share) / f32(STEPS));
                break;
            }
            last = above;
        }
    }
    var green = mossy;
    var bare = 0.0;
    if weathered {
        let uv = grain_side(main, p)[0].xy / GRAIN_METRES;
        let held = moss_held(at, face.y, textureSampleLevel(tile_albedo, tile_sampler, uv, BASALT, lod + 0.5).a);
        bare = green * (1.0 - held);
        green *= held;
    }
    var colour = vec4<f32>(0.0);
    var tilt = vec3<f32>(0.0);
    for (var k = 0; k < 3; k++) {
        let share = w[k];
        if share < 0.02 {
            continue;
        }
        let side = grain_side(k, p);
        let uv = side[0].xy / GRAIN_METRES;
        let stone = textureSampleLevel(tile_albedo, tile_sampler, uv, BASALT, lod) / max(textureSampleLevel(tile_albedo, tile_sampler, uv, BASALT, 9.0), vec4<f32>(0.004));
        let moss = textureSampleLevel(tile_albedo, tile_sampler, uv * 1.7, MOSS, lod + 0.76) / max(textureSampleLevel(tile_albedo, tile_sampler, uv * 1.7, MOSS, 9.0), vec4<f32>(0.004));
        colour += share * mix(stone, moss, green);
        let a = textureSampleLevel(tile_normal, tile_sampler, uv, BASALT, lod).xy * 2.0 - 1.0;
        let b = textureSampleLevel(tile_normal, tile_sampler, uv * 1.7, MOSS, lod + 0.76).xy * 2.0 - 1.0;
        let t = mix(a, b, green);
        tilt += share * (side[1] * t.x - side[2] * t.y);
    }
    let grey = dot(colour.rgb, vec3<f32>(0.3, 0.5, 0.2));
    out.tint = mix(vec3<f32>(1.0), clamp(mix(vec3<f32>(grey), colour.rgb, 0.5), vec3<f32>(0.3), vec3<f32>(2.2)), near * 0.85);
    if bare > 0.0 {
        // Basalt where the moss has let go, and the lichens that live on it: pale grey crusts and a few
        // of the orange ones, ragged at their edges
        let rag = solid_noise(p * 61.0) * 0.5 + solid_noise(p * 140.0) * 0.5 - 0.5;
        let crust = solid_noise(p * 8.0 + 3.7) * 0.6 + solid_noise(p * 21.0) * 0.4 + rag * 0.16;
        let where_crust = solid_noise(p * 1.3 + 11.0);
        var stone = mix(vec3<f32>(0.085, 0.082, 0.078), vec3<f32>(0.135, 0.122, 0.102), solid_noise(p * 3.1 + 19.0));
        stone = mix(stone, vec3<f32>(0.27, 0.285, 0.25), smoothstep(0.545, 0.575, crust) * smoothstep(0.35, 0.6, where_crust) * 0.85);
        stone = mix(stone, vec3<f32>(0.30, 0.165, 0.05), smoothstep(0.70, 0.725, solid_noise(p * 9.0 + 31.0) + rag * 0.12) * 0.7);
        out.tint = mix(out.tint, out.tint * stone / max(albedo, vec3<f32>(0.01)), bare * mix(0.6, 1.0, near));
    }
    out.normal = normalize(n + (tilt - n * dot(tilt, n)) * near * 0.9);
    out.height = mix(0.5, saturate(colour.a * 0.5), near);
    return out;
}

/// Smooth noise in space, 0 to 1.
fn solid_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let o = vec2<f32>(0.0, 1.0);
    let a = mix(hash3(i), hash3(i + o.yxx), u.x);
    let b = mix(hash3(i + o.xyx), hash3(i + o.yyx), u.x);
    let c = mix(hash3(i + o.xxy), hash3(i + o.yxy), u.x);
    let d = mix(hash3(i + o.xyy), hash3(i + o.yyy), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

/// The clumps a crown's leaves hang in, at `q` (metres, in the plant's own space), `cell` metres apart: which way the
/// clump's own surface turns here (`.xyz`, in that space, from its middle out), and how far this point lies from the
/// crease where it meets the next (`.w`, 0 in the crease to 1 well inside it). Seen from a couple of hundred metres
/// it is they that make a tree a tree, each lit on its own side and dark where it meets the next: drawn without them
/// a crown was one smooth dome, broccoli.
fn crown_clumps(q: vec3<f32>, cell: f32) -> vec4<f32> {
    let g = q / cell;
    let i = floor(g);
    var d1 = 8.0;
    var d2 = 8.0;
    var middle = vec3<f32>(0.0);
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            for (var z = -1; z <= 1; z++) {
                let c = i + vec3<f32>(f32(x), f32(y), f32(z));
                let at = c + vec3<f32>(hash3(c), hash3(c + 17.3), hash3(c + 41.9)) * 0.8 + 0.1;
                let d = distance(at, g);
                if d < d1 {
                    d2 = d1;
                    d1 = d;
                    middle = at;
                } else if d < d2 {
                    d2 = d;
                }
            }
        }
    }
    return vec4<f32>(normalize(g - middle + vec3<f32>(0.0, 0.15, 0.0)), smoothstep(0.0, 0.45, d2 - d1));
}

@if(MESHLET_MESH_MATERIAL_PASS)
struct Foliage {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    /// The share of the sky's light, and of the sun's, that gets there past the plant itself.
    sky: f32,
    sun: f32,
    /// The way out of the crown, where its light comes from.
    bent: vec3<f32>,
}

/// How long a leaf of each kind is, in metres, and how much of the light it gets that is not kept
/// from it by the leaves over it (the mean of the tile's, whose leaves are the same).
@if(MESHLET_MESH_MATERIAL_PASS)
const LEAF_LENGTH: array<f32, 5> = array<f32, 5>(0.25, 0.2, 0.36, 0.12, 0.28);
@if(MESHLET_MESH_MATERIAL_PASS)
const LEAF_CLEAR: array<f32, 5> = array<f32, 5>(0.70, 0.71, 0.68, 0.76, 0.69);

/// How much of what the crown's form says of the sun's way in is left to the shadow maps near by.
@if(MESHLET_MESH_MATERIAL_PASS)
const NEAR_SUN: f32 = 1.0;

/// The foliage of a grown plant: its leaves (texture coordinates in the leaves' atlas, the band they
/// are in saying how open to the sky they are, and 2 down it for each plant before theirs), or its
/// crown's closed surface (8 and more across: 8 a plant, the foliage tile's layer, how high in the
/// crown; how open).
///
/// Both are lit as the crown was grown, whatever is drawn of it at this distance: by the side of it
/// they are on, read from its form. Leaves thin out over the surface as they get smaller on the
/// screen (`MeshletFoliage`), and nothing may tell where one ends and the other starts.
@if(MESHLET_MESH_MATERIAL_PASS)
fn foliage(in: MeshletOutput, leaf_albedo: vec3<f32>, leaf_normal: vec3<f32>) -> Foliage {
    var out: Foliage;
    let origin = in.instance_origin;
    let ax = in.instance_axis_x;
    let az = in.instance_axis_z;
    let up = normalize(cross(az, ax));
    let rel = in.world_position.xyz - origin.xyz;
    let sun = lights.directional_lights[0].direction_to_light;
    let wide = length(ax);
    let leaf = in.uv.x < 4.0;
    let plant = select(i32(floor(in.uv.x / 8.0)) - 1, i32(floor(in.uv.y * 0.5 + 0.25)), leaf);
    let layer = select(i32(floor(in.uv.x - 8.0 * f32(plant + 1))), i32(floor((in.uv.y - 2.0 * f32(plant)) * 5.0)), leaf);
    let distance = length(in.world_position.xyz - view.world_position.xyz);
    let pixel = distance * 2.0 / (view.clip_from_view[1][1] * view.viewport.w);

    // The crown as it was grown: the side of it this point is on, from its foot, in the plant's own
    // space
    let p = vec3<f32>(dot(rel, ax) / (wide * wide), dot(rel, up) / origin.w, dot(rel, az) / dot(az, az));
    let size = form_sizes[plant];
    let q = vec3<f32>(p.x / size.x, max((p.y - size.y) / size.z, 0.0), p.z / size.x);
    let side = q.xz / max(abs(q.x) + q.y + abs(q.z), 1e-4);
    let on_form = clamp(vec2<f32>(side.x + side.y, side.x - side.y) * 0.5 + 0.5, vec2<f32>(0.003), vec2<f32>(0.997));
    let form_lod = max(log2(pixel / (wide * size.x * FORM_TEXEL)) + view.mip_bias, 0.0);
    let fa = textureSampleLevel(form_a, tile_sampler, on_form, plant, form_lod);
    let fb = textureSampleLevel(form_b, tile_sampler, on_form, plant, form_lod);
    // (what lies well under the outermost foliage on this side is another tier, or the core
    // behind the leaves: shaded by what is left of its own shape, in the shade of the first)
    let under = smoothstep(0.08, 0.3, fb.g * 2.0 - length(q));
    let face = fa.rgb * 2.0 - 1.0;
    let grown_n = normalize(ax * (face.x / (wide * wide)) + up * (face.y / origin.w) + az * (face.z / dot(az, az)));
    let n_world = normalize(in.world_normal);
    let form_n = normalize(mix(grown_n, n_world, under));
    // (between two heads it is dark whatever the sky does over them)
    let crease = mix(0.3, 1.12, smoothstep(0.15, 0.75, mix(fb.b, 0.4, under)));
    let tone = mix(fb.r * 2.0, 1.0, under);
    var open = 0.0;
    var cavity = 0.0;
    var sun_cavity = 0.0;
    if leaf {
        // (the first band is open, the last sees nothing: see `grow`)
        let band = floor(fract(in.uv.x) * 8.0);
        open = 0.81 * (1.0 - (band + 0.5) / 8.0);
        cavity = crease * LEAF_CLEAR[layer];
        // (near by the shadow maps have the leaves over it: what stands for them here goes as they
        // come in there, or the crowns round the camera were a third darker than those beyond, and
        // the darkness went along with it)
        sun_cavity = crease * mix(LEAF_CLEAR[layer], 0.9, 1.0 - smoothstep(30.0, 75.0, distance));
        // (from afar the crown's closed surface takes over from leaves with the dark between them: they
        // have come to its light by then, a little at a time)
        out.albedo = leaf_albedo * 0.97 * tone * mix(1.0, 1.3, smoothstep(25.0, 130.0, distance));
        // A leaf alone faces its own way; a few pixels long, it is part of what it grows on
        let alone = smoothstep(4.0, 16.0, LEAF_LENGTH[layer] * wide / pixel);
        // (but never wholly its own way: leaves lie flat, and by a sun on the horizon the crowns near
        // by, all of flat leaves, had half the light of those beyond, which face it as a whole)
        out.normal = normalize(mix(form_n + leaf_normal * 0.85, leaf_normal + form_n * 0.4, alone));
    } else {
        // The tile from the side the surface faces most; where two are as good, in patches
        let n = normalize(mix(face, vec3<f32>(dot(n_world, ax) / wide, dot(n_world, up), dot(n_world, az) / length(az)), under));
        let patchy = (value_noise(p.xz * 2.3 + p.y) - 0.5) * 0.3;
        let a = abs(n) + vec3<f32>(patchy, 0.0, -patchy);
        var at = p.xz;
        var tu = ax / wide;
        var tv = az / length(az);
        if a.x > a.y && a.x >= a.z {
            at = vec2<f32>(p.z, -p.y) + 3.7;
            tu = tv;
            tv = -up;
        } else if a.z > a.y {
            at = vec2<f32>(p.x, -p.y) + 7.1;
            tv = -up;
        }
        let metres = TILE_METRES[layer];
        let lod = log2(pixel / (metres * wide) * TILE_TEXELS) + view.mip_bias;
        // (from further off than its leaves can be told the tile is laid larger, by doublings, the next
        // coming in over the last: its leaves stay as large on the screen, as those drawn one by one do
        // (`MeshletFoliage`). At one size they were averaged to one green from a hundred metres on, and
        // the crowns there were as if of clay)
        let over = clamp(lod - 2.2, 0.0, 3.5);
        let twice = floor(over);
        let next = smoothstep(0.0, 1.0, over - twice);
        let own = vec2<f32>(hash2(floor(origin.xz + globals.origin) + 0.5), hash2(floor(origin.zx + globals.origin.yx) + 0.5));
        let uv = at / metres * exp2(-twice) + own;
        let far_uv = uv * 0.5 + 0.37;
        let t = mix(textureSampleLevel(tile_albedo, tile_sampler, uv, layer, max(lod - twice, 0.0)), textureSampleLevel(tile_albedo, tile_sampler, far_uv, layer, max(lod - twice - 1.0, 0.0)), next);
        let m = mix(textureSampleLevel(tile_normal, tile_sampler, uv, layer, max(lod - twice, 0.0)), textureSampleLevel(tile_normal, tile_sampler, far_uv, layer, max(lod - twice - 1.0, 0.0)), next);
        open = mix(fa.a, in.uv.y * 0.75, under);
        cavity = t.a * crease;
        sun_cavity = cavity;
        out.albedo = t.rgb * tone;
        out.normal = normalize(form_n * (m.b + 0.25) + tu * (m.r * 2.0 - 1.0) + tv * (m.g * 2.0 - 1.0));
    }
    // The clumps the leaves hang in, from where single leaves are no longer told apart: each turned its own way, lit on its
    // own side, dark where it meets the next. (Near by the leaves themselves and the shadow maps draw them)
    let clumpy = smoothstep(55.0, 110.0, distance) * (1.0 - under);
    if clumpy > 0.0 {
        let own = vec3<f32>(dot(rel, ax) / wide, dot(rel, up), dot(rel, az) / length(az));
        let clump = crown_clumps(own + vec3<f32>(origin.w * 0.37), 1.6 + 0.9 * hash2(origin.xz + globals.origin));
        let turned = normalize(ax / wide * clump.x + up * clump.y + az / length(az) * clump.z);
        out.normal = normalize(mix(out.normal, normalize(out.normal + turned * 0.9), clumpy));
        // (as light in sum as without them: what the creases take the clumps' tops give back)
        cavity *= mix(1.0, (0.5 + 0.5 * clump.w) / 0.86, clumpy);
        sun_cavity *= mix(1.0, (0.55 + 0.45 * clump.w) * (0.55 + 0.45 * smoothstep(-0.4, 0.5, dot(turned, sun))) / 0.7, clumpy);
        out.albedo *= mix(1.0, 0.85 + 0.3 * hash3(floor((own + vec3<f32>(origin.w * 0.37)) / 1.6)), clumpy);
    }
    let bent = normalize(form_n + up * 0.6);
    out.sky = open * cavity;
    // The sun gets in where it stands in the part of the sky this point sees: a cone round the way
    // out, as wide as the point is open; and to the leaves that others do not cover
    let edge = sqrt(1.0 - min(open * 1.1, 1.0));
    // (near by the shadow maps know which leaves the sun gets to: guessed from the crown's form as
    // well, its light was taken twice, and trees grew darker as one came near. As they come in,
    // `canopy_shade`)
    var judged = select(0.0, 1.0 - smoothstep(62.0, 125.0, distance), leaf) * NEAR_SUN;
@if(!PREPASS_PIPELINE) {
    // (virtual shadow maps know as much from further off: until the heads of a crown are a texel or two)
    if virtual_shadows_in_use() { judged = 1.0 - smoothstep(250.0, 700.0, distance); }
}
    out.sun = mix(smoothstep(edge - 0.3, edge + 0.2, dot(bent, sun)), 1.0, judged) * mix(sun_cavity, 1.0, 0.1);
    // Each plant a tone of its own, between a yellow and a blue green, lighter or darker; and
    // some in flush, the new leaves paler and redder
    let at = origin.xz + globals.origin;
    let h = hash2(floor(at * 0.37) + 0.5);
    let g = hash2(floor(at.yx * 0.53) + 1.5);
    let hue = mix(vec3<f32>(0.84, 0.98, 1.08), vec3<f32>(1.18, 1.04, 0.86), h);
    let light = mix(0.74, 1.32, g * g * 0.6 + g * 0.4);
    // (a little lighter than their leaves' own green: crowns with hollows in them keep more of the light)
    out.albedo *= hue * light * stand_tone(at) * 1.04;
    out.bent = bent;
    return out;
}


@fragment
fn fragment(
@if(MESHLET_MESH_MATERIAL_PASS)
    @builtin(position) frag_coord: vec4<f32>,
@if(!MESHLET_MESH_MATERIAL_PASS)
    vertex_output: VertexOutput,
@if(!MESHLET_MESH_MATERIAL_PASS)
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(MESHLET_MESH_MATERIAL_PASS)
    let vertex_output = resolve_vertex_output(frag_coord);
@if(MESHLET_MESH_MATERIAL_PASS)
    let is_front = true;

    var pbr_input = pbr_input_from_standard_material(vertex_output, is_front);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);

    // How much of the sun a point inside its own crown sees, past the shadow maps
    var crown_sun = 1.0;
    // 1 at the top of a crown, which stands clear of its neighbours, 0 from below its middle
    var crown_top = 0.0;
@if(MESHLET_MESH_MATERIAL_PASS)
    var f: Foliage;
@if(MESHLET_MESH_MATERIAL_PASS) {
    if tree_flags.w > 0.5 {
        f = foliage(vertex_output, pbr_input.material.base_color.rgb, pbr_input.N);
        pbr_input.material.base_color = vec4<f32>(f.albedo, 1.0);
        pbr_input.N = f.normal;
        pbr_input.diffuse_occlusion = vec3<f32>(f.sky);
        // (a leaf mirrors what it faces: from inside a crown, other leaves)
        pbr_input.specular_occlusion = f.sky * 0.6;
        crown_sun = f.sun;
        crown_top = 1.0;
    } else
    // The crown as one shape, from the distance where single leaves stop resolving: leaves
    // shaded by the normal of a dome around the crown's centre (lit side, shaded side, darker
    // rim), the inside of the crown less open to the sky, and each tree a little different
    // in tone, as real canopy reads from a distance; near by, the leaves' own shading
    {
        let leaf = tree_flags.x > 0.5;
        let o = vertex_output.instance_origin;
        let up = vec3<f32>(0.0, o.w, 0.0);
        let centre = o.xyz + vertex_output.instance_axis_x * crown.x + up * crown.y + vertex_output.instance_axis_z * crown.z;
        let radius = crown.w * length(vertex_output.instance_axis_x);
        let rel = vertex_output.world_position.xyz - centre;
        let distance = length(vertex_output.world_position.xyz - view.world_position.xyz);
        let far = smoothstep(15.0, 60.0, distance);
        // Inside the crown: the outer shell's leaves shade it (and the branches in it, whose
        // pale bark poked through the distant canopy as light specks)
        let depth = saturate(length(rel / vec3<f32>(radius, radius * 0.6, radius)));
        let inner = smoothstep(0.35, 0.95, depth);
        // Past the shadow maps nothing shaded a crown but its neighbours (the bake): its inside
        // and its far side were lit as its top, and the forest from the air had half the
        // contrast of a photograph. The sun reaches a leaf through what is left of the crown
        // towards it: the way out of the crown's ellipsoid, thinning exponentially
        // (a rock or a fern, drawn by this shader too, has no crown: its radius is zero)
        if crown.w > 0.0 {
            crown_top = smoothstep(-0.1, 0.6, rel.y / (radius * CROWN_TALL));
            let to_sun = lights.directional_lights[0].direction_to_light;
            let size = vec3<f32>(radius, radius * CROWN_TALL, radius);
            let inside = rel / size;
            let along = to_sun / size;
            let a = dot(along, along);
            let b = dot(inside, along);
            let way = max((sqrt(max(b * b - a * (dot(inside, inside) - 1.0), 0.0)) - b) / a, 0.0);
            crown_sun = mix(1.0, 0.04 + 0.96 * exp(-way / (radius * CROWN_OPEN)), smoothstep(120.0, 280.0, distance));
        }
        if tree_flags.x > 1.5 {
            // A palm: each frond by its own light, the older ones hanging in the shade of the young
            crown_sun = 1.0;
            crown_top = 1.0;
            pbr_input.diffuse_occlusion *= mix(0.3, 1.1, smoothstep(-0.75, 0.45, rel.y / radius)) * mix(0.55, 1.0, smoothstep(0.1, 0.7, length(rel) / radius));
            let h = hash2(floor(o.xz * 0.37) + 0.5);
            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(0.8, 0.88, 0.92), vec3<f32>(1.04, 1.02, 0.9), h), pbr_input.material.base_color.a);
        } else if leaf {
            // (flattened: tropical crowns are broader than tall)
            let dome = normalize(vec3<f32>(rel.x, rel.y * 1.6 + radius * 0.35, rel.z));
            pbr_input.N = normalize(mix(pbr_input.N, dome, far * 0.75));
            pbr_input.diffuse_occlusion *= mix(0.45, 1.0, inner);
            // A leaf mirrors what it faces: in a crown, other leaves, and the sky only from its
            // outer shell. (Only the diffuse light was dimmed: shaded leaves kept the whole
            // sky's glint and the crowns' shade was blue-grey, where a photograph's is green)
            pbr_input.specular_occlusion *= mix(0.1, 0.5, inner);
            // Seen in bulk leaves are matte: the dome's normals, all alike, gathered their
            // glints into a grey film over the whole crown
            pbr_input.material.reflectance *= 1.0 - 0.8 * far;
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.9, far);
            // Per tree: brightness and a shift between yellow- and blue-green
            let h = hash2(floor(o.xz * 0.37) + 0.5);
            let tone = mix(vec3<f32>(0.86, 0.9, 0.95), vec3<f32>(1.12, 1.08, 0.9), h);
            // (the dome's normals face the sky more than single leaves do: about 20 % more
            // light, measured, mostly taken back so the canopy only gains structure)
            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(1.0), tone * CROWN_LIGHT, far), pbr_input.material.base_color.a);
        } else if tree_flags.y > 0.5 {
            let on_rock = vertex_output.world_position.xyz + vec3<f32>(globals.origin.x, 0.0, globals.origin.y);
            let g = grain(on_rock, pbr_input.N, normalize(vertex_output.world_normal), pbr_input.material.base_color.rgb, distance, normalize(view.world_position - vertex_output.world_position.xyz), tree_flags.y > 2.5);
            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * g.tint, pbr_input.material.base_color.a);
            pbr_input.N = g.normal;
            pbr_input.diffuse_occlusion *= mix(0.55, 1.0, smoothstep(0.15, 0.5, g.height));
            // (wet: a film of water lies in the hollows and on what faces up)
            if tree_flags.y > 1.5 && tree_flags.y < 2.5 {
                let pooled = saturate(smoothstep(0.6, 0.25, g.height) * 0.8 + smoothstep(0.75, 0.97, g.normal.y) * 0.5);
                pbr_input.material.perceptual_roughness = mix(0.62, 0.16, pooled);
            }
        } else {
            let in_crown = 1.0 - smoothstep(0.9, 1.2, depth);
            // (near by too: twigs among leaves are in their shade, and stood there as bright sticks)
            let shade = mix(1.0, mix(0.5, 0.35, far), in_crown);
            pbr_input.diffuse_occlusion *= shade;
            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, pbr_input.material.base_color.a);
        }
    }
}

    // (the bake is laid out on the map; world positions are near a moving origin, which
    // `globals.origin` gives. Not through this material: changing a material leaves the
    // meshlet pass without it for a frame, and the whole forest blinked when the origin moved)
    let uv = (vertex_output.world_position.xz + globals.origin - bake_grid.xy) / (bake_grid.zw * vec2<f32>(textureDimensions(bake)));
    let baked = textureSampleLevel(bake, bake_sampler, uv, 0.0);
    // (the bake's 30 m cells: a soft edge rather than a stepped one where the shadow ends)
    let bounce_sample = textureSampleLevel(bounce_map, bake_sampler, uv, 0.0);
    // The crowns' shade on each other (the bounce bake's alpha over the terrain's sun): the
    // nearest shadow maps resolve it crown by crown, the coarser ones beyond about 100 m cannot,
    // and the forest there looked sunlit, a shadow front following the camera. From 30 to 140 m
    // the bake's share takes over, so the forest has the same shade near and far, and the near
    // maps add only the detail
    let crown_shade = saturate(bounce_sample.a / max(baked.b, 0.02));
    // (the crowns' tops stand in the sun: their neighbours shade what is below)
    let self_shade = mix(1.0, mix(crown_shade, 1.0, crown_top), smoothstep(30.0, 140.0, length(vertex_output.world_position.xz - view.world_position.xz)));
    let relief = relief_at(vertex_output.world_position.xz + globals.origin, relief_near, relief_far, relief_sampler);
    let on_map = vertex_output.world_position.xyz + vec3<f32>(globals.origin.x, 0.0, globals.origin.y);
    let sun_seen = mix(smoothstep(0.15, 0.85, baked.b), relief.sun, relief.weight) * self_shade * cloud_shade(on_map, cloud_shades, relief_sampler);
    // Crowns stand 20 to 30 m above the ground the bake measured: they see more of the sky
    // (things on the ground see what the ground sees: `tree_flags.z`)
    let sky_seen = mix(mix(baked.a, relief.sky, relief.weight), 1.0, select(0.35, 0.0, tree_flags.z > 0.5));
    let bounce = bounce_sample.rgb * BOUNCE_LIGHT;
    let outside = any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0));
    let leaf_open = pbr_input.diffuse_occlusion.r;
    // (a leaf knows how open its own crown leaves it: what is around that is looked up a way out of it. What
    // stands on the ground, a little over it)
    var facing = pbr_input.N;
    var out_of_it = vec3<f32>(0.0, 0.8, 0.0);
@if(MESHLET_MESH_MATERIAL_PASS) {
    if tree_flags.w > 0.5 {
        facing = f.bent;
        out_of_it = f.bent * 2.2 + vec3<f32>(0.0, 1.2, 0.0);
    } else if tree_flags.x > 0.5 {
        facing = normalize(pbr_input.N + vec3<f32>(0.0, 1.2, 0.0));
        out_of_it = vec3<f32>(0.0, 1.5, 0.0);
    }
}
    let voxels = voxel_light(on_map + out_of_it, facing, voxel_ground, voxel_sunlit, voxel_sky, relief_sampler);
    // (as the terrain: the sun's shadow on the sun's light, the share of the sky on the sky's)
    let own_open = pbr_input.diffuse_occlusion;
    pbr_input.diffuse_occlusion *= mix(select(vec3<f32>(sky_seen) + bounce, vec3<f32>(1.0), outside), vec3<f32>(voxels.sky), voxels.weight);
    // (what sees no sky mirrors none: in a wood the trunks stood there pale with it)
    pbr_input.specular_occlusion *= select(sky_seen, 1.0, outside) * mix(1.0, saturate(voxels.sky * 1.25), voxels.weight);
    pbr_input.directional_shadow_factor *= select(sun_seen, 1.0, outside) * crown_sun;
    let canopy = canopy_shade(on_map, length(vertex_output.world_position.xyz - view.world_position.xyz), canopy_shades, relief_sampler);
    pbr_input.directional_shadow_far = canopy;

@if(MESHLET_MESH_MATERIAL_PASS) {
    // Where a plant or a rock meets the ground little light gets in: its foot is darker, and
    // a plant's lower leaves are under its upper ones. (No ray is traced for this: the
    // screen-space ambient occlusion that would give it costs 15 ms here.)
    if tree_flags.z > 0.5 {
        let above = vertex_output.world_position.y - vertex_output.instance_origin.y;
        let reach = mix(0.45, 0.28, step(0.001, tree_flags.y)) * vertex_output.instance_origin.w;
        let contact = mix(0.62, 1.0, smoothstep(-0.05, reach, above));
        pbr_input.diffuse_occlusion *= contact;
        pbr_input.specular_occlusion *= contact;
    }
}

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(vertex_output, pbr_input);
} @else {
@if(MESHLET_MESH_MATERIAL_PASS) {
    if tree_flags.w > 0.5 {
        let tint = select(vec3<f32>(sky_seen) + bounce, vec3<f32>(1.0), outside);
        let sun = select(sun_seen, 1.0, outside) * f.sun;
        out.color = vec4<f32>(leaf_light(frag_coord, vertex_output.world_position, normalize(vertex_output.world_normal), f.normal, f.bent, f.albedo, f.sky, sun, tint, canopy, voxels), 1.0);
    } else if tree_flags.x > 0.5 {
        // Palms and other leaves that are not the grown trees': the same light
        let tint = select(vec3<f32>(sky_seen) + bounce, vec3<f32>(1.0), outside);
        let sun = select(sun_seen, 1.0, outside) * crown_sun;
        let up = normalize(pbr_input.N + vec3<f32>(0.0, 1.2, 0.0));
        out.color = vec4<f32>(leaf_light(frag_coord, vertex_output.world_position, normalize(vertex_output.world_normal), pbr_input.N, up, pbr_input.material.base_color.rgb, leaf_open * 0.8, sun, tint, canopy, voxels), 1.0);
    } else {
        out.color = apply_pbr_lighting(pbr_input);
        out.color += vec4<f32>(sent_by_the_sunlit(vertex_output.world_position.xyz, pbr_input.material.base_color.rgb, own_open, voxels), 0.0);
    }
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color += vec4<f32>(sent_by_the_sunlit(vertex_output.world_position.xyz, pbr_input.material.base_color.rgb, own_open, voxels), 0.0);
}
    out.color = vec4<f32>(select(min(out.color.rgb, vec3<f32>(4000.0)), vec3<f32>(0.0), out.color.rgb != out.color.rgb), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
