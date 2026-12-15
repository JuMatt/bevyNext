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
import super::trade_wind_land::{relief_at, cloud_shade, stand_tone, foam_walls, canopy_shade, voxel_light, VoxelLight};
import bevy_fft::water::shore::{shore_at, shore_lap, shore_ragged};
@if(!PREPASS_PIPELINE)
import super::trade_wind_land::{leaf_light, sent_by_the_sunlit};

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

@group(constants::MATERIAL_BIND_GROUP) @binding(111) var mud_albedo: texture_2d<f32>;
/// (one sampler for every sediment texture, one for the sand's: a stage has 16 at most)
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var mud_albedo_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var mud_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var gravel_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(117) var gravel_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(119) var gravel_arm: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(121) var floor_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(122) var floor_normal: texture_2d<f32>;
/// The mountains' photographed moss, rock and lichen rock (`TerrainExtension::mountain_colour`):
/// colour with height in alpha; OpenGL normal with occlusion in alpha; one layer each.
@group(constants::MATERIAL_BIND_GROUP) @binding(127) var mountain_colour: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(128) var mountain_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(129) var mountain_normal: texture_2d_array<f32>;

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

/// The colour of the island's coral sand (linear).
const SAND_COLOUR: vec3<f32> = vec3<f32>(0.50, 0.44, 0.35);
/// The island's colour for the lagoon's white sand (linear; `Dem::sea_floor`'s 0.56, 0.53, 0.44).
const FLOOR_SAND: vec3<f32> = vec3<f32>(0.274, 0.243, 0.162);
/// The black sand of Tahiti's own beaches: ground basalt, a warm dark grey.
const BLACK_SAND: vec3<f32> = vec3<f32>(0.04, 0.037, 0.034);

/// The smallest grain drawn, metres (a power of two: grains repeat over the 64 m the fine
/// coordinates are anchored to).
const GRAIN: f32 = 0.0009765625;

/// Three random numbers for the grain in cell `c` (an integer hash: cells are a millimetre,
/// far too many for one made of sines).
fn grain(c: vec2<i32>) -> vec3<f32> {
    var v = vec3<u32>(vec3<i32>(c.x, c.y, c.x * 31 + c.y));
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v = v ^ (v >> vec3<u32>(16u));
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3<f32>(v) * (1.0 / 4294967296.0);
}

/// A grain's shade from its random number: most near the middle, few at the ends.
fn grain_shade(h: f32) -> f32 {
    let t = fract(h * 13.0);
    return t * t * (3.0 - 2.0 * t);
}

/// What the bird leaves in the sand (`SandMarks` in `tahiti.rs`). `bounds`: x, z (render
/// coordinates) and radius of a circle round all of them, and their number. Each: x, z, the
/// angle of its heading, and its kind (1 the hollow where it lay, 2 a push along on its
/// belly, the feet's prints on either side, 3 the feet's prints of a landing or a takeoff).
struct SandMarks {
    bounds: vec4<f32>,
    items: array<vec4<f32>, 64>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(125) var<uniform> sand_mark_list: SandMarks;

/// Where the sand is white coral sand and where black basalt sand (`Dem::sand_zones` in
/// `tahiti.rs`), in map coordinates: Tahiti's rectangle (black but for the circles in `white`).
struct SandZones {
    tahiti: vec4<f32>,
    white: array<vec4<f32>, 8>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(126) var<uniform> sand_zones: SandZones;

/// 1 on white sand, 0 on black, at map position `pm` (the edge between them a few hundred
/// metres of mixed sand).
fn white_sand(pm: vec2<f32>) -> f32 {
    let t = sand_zones.tahiti;
    let inside = saturate(min(pm - t.xy, t.zw - pm) / 400.0);
    var black = inside.x * inside.y;
    for (var i = 0; i < 8; i++) {
        let w = sand_zones.white[i];
        if w.z > 0.0 {
            black *= 1.0 - smoothstep(0.0, 0.35, 1.0 - length(pm - w.xy) / w.z);
        }
    }
    return 1.0 - black;
}

/// A webbed foot's print at `u` (from the heel towards the toes), `v` (across), metres: depth
/// 0 to 1. Three toes, the web between them scalloped at the front, the toes pressed deeper.
fn web_print(u: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    let len = 0.075;
    let half = max(u, vec3<f32>(0.0)) * 0.75 + 0.012;
    let across = v / half;
    let front = len * (0.86 + 0.14 * cos(clamp(across, vec3<f32>(-1.0), vec3<f32>(1.0)) * 6.2831853));
    // (soft edges: sand does not hold a sharp one, and a sharp one shades as a drawn line)
    let inside = smoothstep(vec3<f32>(-0.012), vec3<f32>(0.01), u) * (1.0 - smoothstep(front - 0.014, front + 0.004, u))
        * (1.0 - smoothstep(vec3<f32>(0.55), vec3<f32>(1.15), abs(across)));
    let middle = 1.0 - smoothstep(vec3<f32>(0.0), vec3<f32>(0.3), abs(across));
    let outer = 1.0 - smoothstep(vec3<f32>(0.0), vec3<f32>(0.3), abs(abs(across) - 0.8));
    return inside * (0.65 + 0.35 * max(middle, outer));
}

const MARK_SCALE: f32 = 0.6;

/// The marks at `p`, a position relative to `anchor` (render coordinates): the slope they give the sand (xy, along world x and z) and their depth
/// (z, metres, negative in a hollow).
fn sand_marks(p: vec2<f32>, anchor: vec2<f32>) -> vec3<f32> {
    let count = i32(sand_mark_list.bounds.w);
    let from_all = p - (sand_mark_list.bounds.xy - anchor);
    if count == 0 || dot(from_all, from_all) > sand_mark_list.bounds.z * sand_mark_list.bounds.z {
        return vec3<f32>(0.0);
    }
    // Heights at p and a few millimetres east and south of it, for the slope
    let e = 0.004;
    var hollow = vec3<f32>(0.0);
    var raised = vec3<f32>(0.0);
    for (var i = 0; i < count; i++) {
        let m = sand_mark_list.items[i];
        let d = p - (m.xy - anchor);
        if dot(d, d) > 0.3 {
            continue;
        }
        let c = cos(m.z);
        let s = sin(m.z);
        // (x along the bird's heading, y to its side)
        // (the shapes below are written for a bird MARK_SCALE times this one's size)
        let qx = (vec3<f32>(d.x * c + d.y * s) + vec3<f32>(0.0, e * c, e * s)) / MARK_SCALE;
        let qy = (vec3<f32>(-d.x * s + d.y * c) + vec3<f32>(0.0, -e * s, e * c)) / MARK_SCALE;
        if m.w < 1.5 {
            // Where it lay: a shallow bowl the shape of its belly, a low rim pushed up round it
            let r = sqrt(qx * qx / (0.25 * 0.25) + qy * qy / (0.115 * 0.115));
            hollow = min(hollow, -0.022 * (1.0 - smoothstep(vec3<f32>(0.35), vec3<f32>(1.0), r)));
            raised = max(raised, 0.006 * smoothstep(vec3<f32>(0.85), vec3<f32>(1.1), r) * (1.0 - smoothstep(vec3<f32>(1.1), vec3<f32>(1.6), r)));
        } else if m.w < 2.5 {
            // A push: the belly's furrow, and the feet's prints either side of it, toes out
            // and back
            let along = max(abs(qx) - 0.16, vec3<f32>(0.0));
            let r = sqrt(along * along + qy * qy) / 0.085;
            hollow = min(hollow, -0.026 * (1.0 - smoothstep(vec3<f32>(0.2), vec3<f32>(1.0), r)));
            raised = max(raised, 0.008 * smoothstep(vec3<f32>(0.85), vec3<f32>(1.1), r) * (1.0 - smoothstep(vec3<f32>(1.1), vec3<f32>(1.7), r)));
            let side = abs(qy) - 0.125;
            let back = -(qx + 0.02);
            // (turned 35 degrees outwards)
            let u = back * 0.82 + side * 0.57;
            let v = -back * 0.57 + side * 0.82;
            hollow = min(hollow, -0.016 * web_print(u, v));
        } else {
            // Landing or leaving: both feet take the weight, and scuff the sand behind them
            let side = abs(qy) - 0.05;
            let print = web_print(qx + 0.03, side);
            hollow = min(hollow, -0.016 * print);
            let scuff_r = sqrt((qx + 0.1) * (qx + 0.1) / (0.09 * 0.09) + side * side / (0.03 * 0.03));
            hollow = min(hollow, -0.007 * (1.0 - smoothstep(vec3<f32>(0.3), vec3<f32>(1.0), scuff_r)));
        }
    }
    let h = (hollow + raised) * MARK_SCALE;
    return vec3<f32>((h.y - h.x) / e, (h.z - h.x) / e, h.x);
}

/// How tall the forest grows at height `h` metres, 0 to 1 of the lowland canopy: as
/// `tahiti::stature_at`, on the bare height (the crests' exposure is in the canopy's height).
fn stature(h: f32) -> f32 {
    return (1.0 - 0.78 * smoothstep(380.0, 1600.0, h)) * (1.0 - smoothstep(1650.0, 1880.0, h));
}

/// The sand photograph at `uv` over its mean around it (2 to the `cutoff` texels of the
/// `texels` a tile across): what is finer than that, and nothing coarser. Seen from further
/// than the cutoff resolves, one.
fn sand_tone(uv: vec2<f32>, texels: f32, cutoff: f32) -> vec3<f32> {
    // (the level the sampler takes, about: the pixel's narrower side, with anisotropy)
    let side = min(length(dpdx(uv)), length(dpdy(uv))) * texels;
    let level = max(cutoff, log2(max(side, 1e-6)));
    let mean = textureSampleLevel(sand_albedo, sand_albedo_sampler, uv, level).rgb;
    return textureSample(sand_albedo, sand_albedo_sampler, uv).rgb / max(mean, vec3<f32>(1e-4));
}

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

/// Coral heads as a lagoon has them, one at most in each cell `size` across, but how tall each
/// stands (most low, a few tall: cells of sand between), how big it is and which way it is drawn
/// out (up to 1.6 times as long as wide) are the cell's own: never a pattern, near or far (the
/// user: "they look like a repeated ugly asset from far away"). (slope x, slope y, height) as
/// `crowns`; no head reaches past the next cell, so the 3 x 3 search finds them all.
fn coral_heads(p: vec2<f32>, size: f32) -> vec3<f32> {
    let g = p / size;
    let cell = floor(g);
    var best = vec3<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let c = cell + vec2<f32>(f32(i), f32(j));
            // (wrapped every 4096 cells: map coordinates are too large for the hash's `sin`)
            let w = c - 4096.0 * floor(c / 4096.0);
            let r = hash2(w);
            let s = hash2(w + vec2<f32>(17.0, 31.0));
            let centre = c + 0.2 + r * 0.6;
            let a = s.x * 6.2832;
            let axis = vec2<f32>(cos(a), sin(a));
            let o = g - centre;
            let local = vec2<f32>(dot(o, axis), dot(o, vec2<f32>(-axis.y, axis.x)));
            let stretch = 1.0 + 0.6 * fract(s.y * 7.13 + r.y);
            let radius = 0.28 + 0.47 * r.x * r.x;
            let d = local / (radius * vec2<f32>(stretch, 1.0 / sqrt(stretch)));
            let h = 1.0 - dot(d, d);
            let dome = sqrt(max(h, 0.0));
            let tall = 0.2 + 1.1 * s.y * s.y;
            if dome * tall > best.z {
                let slope = d / max(dome, 0.25);
                best = vec3<f32>(slope.x * axis.x - slope.y * axis.y, slope.x * axis.y + slope.y * axis.x, dome * tall);
            }
        }
    }
    return best;
}

/// The nearest plant of a scatter `size` metres apart around `p`: (offset from its centre over
/// its radius, x and y; its height, 0 in the gaps to 1 at its top; its own number, 0 to 1).
fn plant_cell(p: vec2<f32>, size: f32) -> vec4<f32> {
    let g = p / size;
    let cell = floor(g);
    var best = vec4<f32>(0.0, 0.0, 0.0, 0.5);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let c = cell + vec2<f32>(f32(i), f32(j));
            // (wrapped every 4096 cells: map coordinates are too large for the hash's `sin`)
            let r = hash2(c - 4096.0 * floor(c / 4096.0));
            let centre = c + 0.15 + r * 0.7;
            let radius = 0.55 + r.x * 0.45;
            let d = (g - centre) / radius;
            let h = 1.0 - dot(d, d);
            if h > best.z {
                best = vec4<f32>(d, sqrt(max(h, 0.0)), fract(r.y * 13.7 + r.x * 3.1));
            }
        }
    }
    return best;
}

/// The colour of a plant of species `pick` (0 to 1), `bias` shifting the mix towards fern and
/// rosettes, or below zero towards the dark shrubs (from the photographs of Moorea's and
/// Tahiti's crests: dark shrubs, the mid-green of Metrosideros and its kin, the uluhe fern, the
/// yellow-green rosettes of 'ie'ie and sedge).
fn scrub_palette(pick: f32, bias: f32) -> vec3<f32> {
    let t = saturate(pick * (1.0 - abs(bias)) + max(bias, 0.0));
    var c = mix(vec3<f32>(0.02, 0.04, 0.015), vec3<f32>(0.04, 0.075, 0.022), smoothstep(0.22, 0.3, t));
    c = mix(c, vec3<f32>(0.07, 0.108, 0.026), smoothstep(0.56, 0.64, t));
    c = mix(c, vec3<f32>(0.1, 0.128, 0.03), smoothstep(0.8, 0.86, t));
    return c;
}

/// The plants' mean colour for `bias` (about what `scrub_palette` gives on average).
fn scrub_mean(bias: f32) -> vec3<f32> {
    return (scrub_palette(0.12, bias) * 0.26 + scrub_palette(0.43, bias) * 0.32
        + scrub_palette(0.7, bias) * 0.23 + scrub_palette(0.93, bias) * 0.19);
}

/// The plants' colour on the high ground at `p` (map x, z), for a pixel `size` metres across:
/// each patch of 19 m its species, each clump of 7.5 m mostly its patch's, each plant of 3 m
/// mostly its clump's (`scrub_palette`), so species come in patches as on the photographs;
/// each size fading to the mix of species where a pixel grows past it. Colour only: the form
/// of the plants is the photographed moss's (`plant_cover`).
fn scrub_species(p: vec2<f32>, size: f32, bias: f32) -> vec3<f32> {
    let w4 = 1.0 - smoothstep(4.0, 14.0, size);
    let w3 = 1.0 - smoothstep(1.6, 5.0, size);
    let w2 = 1.0 - smoothstep(0.6, 2.0, size);
    var colour = scrub_mean(bias);
    if w4 > 0.0 {
        let warp = (vec2<f32>(value_noise(p / 9.0 + 1.0), value_noise(p / 9.0 + 8.0)) - 0.5) * 6.0;
        let c4 = plant_cell(p + warp + vec2<f32>(31.0, -17.0), 19.0);
        colour = mix(colour, scrub_palette(c4.w, bias), w4);
        if w3 > 0.0 {
            let c3 = plant_cell(p + warp * 0.6 + vec2<f32>(-7.0, 3.0), 7.5);
            let sp3 = select(c3.w, c4.w, fract(c3.w * 7.31) < 0.5);
            colour = mix(colour, scrub_palette(sp3, bias), w3);
            if w2 > 0.0 {
                let c2 = plant_cell(p + warp * 0.3, 3.0);
                let sp2 = select(c2.w, sp3, fract(c2.w * 5.13) < 0.55);
                // (each plant's own colour softened at its edge, not cut)
                colour = mix(colour, scrub_palette(sp2, bias), w2 * smoothstep(0.0, 0.35, c2.z));
            }
        }
    }
    return colour;
}

// ---- The mountains' photographed textures (`mountain_colour`, `mountain_normal`) ----

/// The layers of the mountains' arrays.
const MOSS: i32 = 0;
const ROCK: i32 = 1;
const LICHEN: i32 = 2;
/// Their mean colours (linear, after `docs/trade_wind/mountain_textures.py`): what is read is
/// their detail about these, coloured by the island's own palette.
const MOSS_MEAN: vec3<f32> = vec3<f32>(0.0732, 0.1418, 0.0082);
const ROCK_MEAN: vec3<f32> = vec3<f32>(0.015, 0.0143, 0.0131);

/// Coordinates on the plane across `axis` (0: x, 1: y, 2: z) of `v`.
fn on_plane(v: vec3<f32>, axis: u32) -> vec2<f32> {
    if axis == 0u {
        return v.zy;
    }
    if axis == 1u {
        return v.xz;
    }
    return v.xy;
}

/// The world directions of a plane's u and v (see `on_plane`).
fn plane_u(axis: u32) -> vec3<f32> {
    return select(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), axis == 1u), vec3<f32>(0.0, 0.0, 1.0), axis == 0u);
}
fn plane_v(axis: u32) -> vec3<f32> {
    return select(select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), axis == 1u), vec3<f32>(0.0, 1.0, 0.0), axis == 0u);
}

/// How far a plane's read is shifted, in tiles, so that two planes do not repeat together: the plane's own, whichever
/// of the two it is. (Shifted as the second, a plane's picture jumped where it went from second to first: down a wall
/// that turns through 45 degrees, a straight line from top to foot)
fn plane_shift(axis: u32, seed: vec2<f32>) -> vec2<f32> {
    return select(select(fract(seed * 1.93 + 0.29), vec2<f32>(0.0), axis == 1u), seed, axis == 0u);
}

/// What one layer of the mountains' textures gives at a point: colour (height in alpha), and a
/// tilt for the normal in world space (occlusion in w).
struct MountainTexel {
    colour: vec4<f32>,
    tilt: vec4<f32>,
}

/// The two planes a surface faces most, and their weights (Quilez's biplanar mapping: two
/// reads where triplanar takes three, the third's weight being near nothing wherever it would
/// be read).
struct Biplanar {
    major: u32,
    median: u32,
    w: vec2<f32>,
}

fn biplanar(n: vec3<f32>) -> Biplanar {
    var out: Biplanar;
    let a = abs(n);
    out.major = select(select(2u, 1u, a.y > a.z), 0u, a.x > a.y && a.x > a.z);
    let minor = select(select(2u, 1u, a.y < a.z), 0u, a.x < a.y && a.x < a.z);
    out.median = 3u - out.major - minor;
    let am = select(select(a.z, a.y, out.major == 1u), a.x, out.major == 0u);
    let ae = select(select(a.z, a.y, out.median == 1u), a.x, out.median == 0u);
    var w = saturate((vec2<f32>(am, ae) - 0.5773) / (1.0 - 0.5773));
    w = pow(w, vec2<f32>(1.5));
    out.w = w / max(w.x + w.y, 1e-4);
    return out;
}

/// Layer `layer` of the mountains' textures at world `p` (map coordinates), `tile` metres a
/// repeat, on the planes `b`, with the position's screen derivatives `dx`, `dy` (taken by the
/// caller where every pixel of the quad still runs).
fn mountain_texel(layer: i32, p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, tile: f32, b: Biplanar, n: vec3<f32>) -> MountainTexel {
    var out: MountainTexel;
    // (each plane's read shifted, so the two planes do not repeat together)
    let uv_a = on_plane(p, b.major) / tile + plane_shift(b.major, vec2<f32>(0.37, 0.61));
    let uv_b = on_plane(p, b.median) / tile + plane_shift(b.median, vec2<f32>(0.37, 0.61));
    let ca = textureSampleGrad(mountain_colour, mountain_sampler, uv_a, layer, on_plane(dx, b.major) / tile, on_plane(dy, b.major) / tile);
    let cb = textureSampleGrad(mountain_colour, mountain_sampler, uv_b, layer, on_plane(dx, b.median) / tile, on_plane(dy, b.median) / tile);
    let na = textureSampleGrad(mountain_normal, mountain_sampler, uv_a, layer, on_plane(dx, b.major) / tile, on_plane(dy, b.major) / tile);
    let nb = textureSampleGrad(mountain_normal, mountain_sampler, uv_b, layer, on_plane(dx, b.median) / tile, on_plane(dy, b.median) / tile);
    out.colour = ca * b.w.x + cb * b.w.y;
    // (each plane's normal map tilts the normal along that plane's own directions)
    let ta = (na.xy * 2.0 - 1.0);
    let tb = (nb.xy * 2.0 - 1.0);
    let tilt = (plane_u(b.major) * ta.x + plane_v(b.major) * ta.y) * b.w.x
        + (plane_u(b.median) * tb.x + plane_v(b.median) * tb.y) * b.w.y;
    out.tilt = vec4<f32>(tilt - n * dot(tilt, n), na.w * b.w.x + nb.w * b.w.y);
    return out;
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

/// The plants' cover on the high ground and the walls, from the photographed moss: its height
/// map is a mass of cushions, a twenty-fifth of its tile across, and read at three sizes they
/// are the tufts (12 m a tile: half a metre each), the shrubs (40 m: 1.6 m) and their
/// thickets (130 m: 5 m) of the crests' photographs: lit on top, dark in the gaps between,
/// which is what draws them from afar (its colour is only a fine speckle). Coloured `base`,
/// shifted towards dark shrub or yellow-green rosette by the photograph's own broad blotches,
/// read larger, so species come in patches. Where a size is smaller than a pixel its mipmaps
/// give its mean, and it fades by itself. Colour (height in alpha) and the normal's tilt
/// (occlusion in w).
fn plant_cover(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, n: vec3<f32>, base: vec3<f32>) -> MountainTexel {
    var out: MountainTexel;
    let b = biplanar(n);
    let tufts = mountain_texel(MOSS, p * 1.03 + vec3<f32>(3.1, 0.0, 7.7), dx * 1.03, dy * 1.03, 12.0, b, n);
    let shrubs = mountain_texel(MOSS, p, dx, dy, 40.0, b, n);
    let thickets = mountain_texel(MOSS, p * 0.97 + vec3<f32>(-13.0, 5.0, 21.0), dx * 0.97, dy * 0.97, 130.0, b, n);
    // (each read's light and shade: its cushions' height, about its mean)
    // (the gaps between shrubs deep: the photographs' scrub is as much shadow as leaf)
    let shade = mix(1.0, (0.22 + pow(tufts.colour.a, 1.6)) / 0.79, 0.6)
        * ((0.08 + pow(shrubs.colour.a, 2.4)) / 0.5)
        * mix(1.0, (0.12 + pow(thickets.colour.a, 2.0)) / 0.6, 0.75);
    // (species: the photograph's broad blotches, read at the shrubs' and the thickets' sizes:
    // above its mean towards the yellow-green rosettes and fern, below towards dark shrub)
    let mean = luminance(MOSS_MEAN);
    let blotch = (luminance(shrubs.colour.rgb) / mean - 1.0) * 1.6 + (luminance(thickets.colour.rgb) / mean - 1.0) * 1.2;
    var colour = base * mix(vec3<f32>(1.0), select(vec3<f32>(0.6, 0.62, 0.7), vec3<f32>(1.45, 1.25, 1.05), blotch > 0.0), min(abs(blotch), 1.0));
    // (and the leaves' own speckle up close)
    colour *= mix(vec3<f32>(1.0), tufts.colour.rgb / MOSS_MEAN, 0.25);
    out.colour = vec4<f32>(colour * shade, (tufts.colour.a + shrubs.colour.a * 2.0 + thickets.colour.a) * 0.25);
    out.tilt = vec4<f32>(tufts.tilt.xyz * 0.4 + shrubs.tilt.xyz * 0.6 + thickets.tilt.xyz * 0.4,
        mix(1.0, shrubs.tilt.w, 0.6) * mix(1.0, tufts.tilt.w, 0.4));
    return out;
}

/// Bare rock on the high ground and the walls: the photographed dark rock at two sizes,
/// coloured `base`, and the grey rock crusted with lichen over it by `lichen` (0 to 1). Colour
/// (height in alpha) and the normal's tilt (occlusion in w).
fn rock_cover(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, n: vec3<f32>, base: vec3<f32>, lichen: f32) -> MountainTexel {
    var out: MountainTexel;
    let b = biplanar(n);
    let near = mountain_texel(ROCK, p, dx, dy, 3.0, b, n);
    let far = mountain_texel(ROCK, p * 0.97 + vec3<f32>(11.0, 3.0, -5.0), dx * 0.97, dy * 0.97, 13.0, b, n);
    let mean = luminance(ROCK_MEAN);
    let detail = pow(max(luminance(near.colour.rgb) / mean, 0.02), 0.8) * pow(max(luminance(far.colour.rgb) / mean, 0.02), 0.7);
    var colour = base * detail;
    var height = (near.colour.a + far.colour.a) * 0.5;
    var tilt = near.tilt.xyz * 0.8 + far.tilt.xyz * 0.6;
    var occlusion = near.tilt.w;
    if lichen > 0.01 {
        let crust = mountain_texel(LICHEN, p + vec3<f32>(5.0, 0.0, 2.0), dx, dy, 2.5, b, n);
        // (grey: the photograph's crust is warmer and paler than the islands' lichen on basalt)
        colour = mix(colour, vec3<f32>(luminance(crust.colour.rgb)) * vec3<f32>(0.4, 0.42, 0.37), lichen);
        height = mix(height, crust.colour.a, lichen);
        tilt = mix(tilt, crust.tilt.xyz, lichen);
        occlusion = mix(occlusion, crust.tilt.w, lichen);
    }
    out.colour = vec4<f32>(colour, height);
    out.tilt = vec4<f32>(tilt, occlusion);
    return out;
}

/// The share of rock where plants and rock meet with `share` of rock, by their heights: the
/// rock stands through the plants on its high points first, the plants fill its hollows.
fn height_blend(share: f32, rock_height: f32, plant_height: f32) -> f32 {
    return smoothstep(0.0, 0.2, share * 1.6 - 0.6 + (rock_height - plant_height) * 1.2);
}

/// One piece of what lies strewn at `p`, at most, in a cell `cell` metres wide, in a `share` of the
/// cells, `slim` times as wide as long, laid any way: the way out from its middle (x, y), how far out
/// (z: under 1 on it, large where there is none), its number, 0 to 1 (w). It repeats every 64 m, as
/// the positions it is asked with do.
fn strewn(p: vec2<f32>, cell: f32, share: f32, slim: f32) -> vec4<f32> {
    let g = p / cell;
    let i = floor(g);
    let around = 64.0 / cell;
    let n = i - around * floor(i / around);
    let h = hash2(n + cell * 977.0);
    let k = hash2(n.yx + 31.0 + cell * 331.0);
    if k.x > share {
        return vec4<f32>(0.0, 0.0, 9.0, 0.0);
    }
    let long = 0.2 + 0.2 * k.y;
    let at = g - i - 0.5 - (vec2<f32>(h.y, fract(h.x * 7.31)) - 0.5) * (1.0 - 2.0 * long);
    let turn = h.x * 6.2832;
    let u = vec2<f32>(at.x * cos(turn) + at.y * sin(turn), at.y * cos(turn) - at.x * sin(turn)) / vec2<f32>(long, long * slim);
    // (no outline is an oval: bitten here, bulging there)
    let r = length(u) * (0.78 + 0.5 * value_noise(u * 1.6 + h * 37.0));
    return vec4<f32>(at / long, r, fract(h.y * 5.7 + k.y));
}

/// Foam's lace: the distance to the nearest wall of a pattern of cells about 1 across (0 on
/// a wall), their centres drifting with `t`, repeating every `period` cells. Bubbles pack into cells and what is left of
/// thinning foam is their walls, so cut near 0 this gives strings, cut high a closed sheet.
fn foam_cells(p: vec2<f32>, t: f32, period: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    var d1 = 8.0;
    var d2 = 8.0;
    for (var j = -1; j <= 1; j++) {
        for (var k = -1; k <= 1; k++) {
            let g = vec2<f32>(f32(k), f32(j));
            // (the pattern repeats every `period` cells: small whole numbers to hash, where
            // positions tens of kilometres out made every cell the same, a square grid)
            let q0 = i + g;
            let q = q0 - period * floor(q0 / period);
            let o = fract(sin(vec2<f32>(dot(q, vec2<f32>(127.1, 311.7)), dot(q, vec2<f32>(269.5, 183.3)))) * 43758.5453);
            let c = g + 0.5 + 0.4 * sin(t + 6.2831853 * o) - f;
            let d = dot(c, c);
            if d < d1 {
                d2 = d1;
                d1 = d;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    return sqrt(d2) - sqrt(d1);
}

/// Foam of `density` (0 none, 1 a closed sheet) through the lace `walls` ([`foam_cells`]):
/// strings along the walls first, the cells filling as it thickens.
fn foam_lace(density: f32, walls: f32) -> f32 {
    let w = density * 1.05 - 0.14;
    return (1.0 - smoothstep(w, w + 0.1, walls)) * smoothstep(0.02, 0.12, density);
}

/// The shore break, the same in the sea's shader and the sand's (`trade_wind_ocean.wesl`,
/// `trade_wind_terrain_fragment.wesl`), so the foam that comes in on the water runs on up the
/// beach. A small wave every 6.5 s, arriving at different moments along the shore. At map
/// position `pm`: x, how high up the beach the water's edge is (metres above the still
/// waterline, negative once it has drained back); y, where the next bore's front is (metres,
/// negative: out at sea, coming in); z, the phase (0 as the bore reaches the sand, the
/// up-rush to 0.22, the backwash to 0.6, the next bore from 0.5); w, how high this place's
/// waves reach.
fn swash_hash(i: vec2<f32>) -> f32 {
    return fract(sin(dot(i, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn swash_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(swash_hash(i), swash_hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(swash_hash(i + vec2<f32>(0.0, 1.0)), swash_hash(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

fn swash(pm: vec2<f32>, time: f32) -> vec4<f32> {
    let phase = fract(time / 6.5 - swash_noise(pm / 34.0) * 1.7);
    let reach = 0.13 + 0.15 * swash_noise(pm / 11.0 + 5.0);
    var edge = -0.2;
    if phase < 0.22 {
        edge = reach * sin(1.5708 * phase / 0.22);
    } else if phase < 0.6 {
        let s = (phase - 0.22) / 0.38;
        edge = reach * (1.0 - s * s) - 0.2 * s;
    }
    let bore = -13.0 * (1.0 - saturate((phase - 0.5) / 0.5));
    return vec4<f32>(edge, bore, phase, reach);
}

/// From the vertices' forest green to the trees' own as they are drawn (measured side by side at
/// the same distance, `TREE_RADIUS=400` against 2200): it was an emerald no forest has, its
/// green four times its red where the trees', and a photograph's, is less than twice.
const FOREST_GRADE: vec3<f32> = vec3<f32>(1.15, 0.62, 0.95);

@group(constants::MATERIAL_BIND_GROUP) @binding(130) var relief_near: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(131) var relief_far: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(132) var relief_sampler: sampler;
/// The foliage tiles (`docs/trade_wind/grow_trees.py`), as the trees' shader has them: albedo and
/// how open each point is; normal (across in x and y, outwards in z) and height.
@group(constants::MATERIAL_BIND_GROUP) @binding(133) var tile_albedo: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(134) var tile_normal: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(135) var cloud_shades: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(136) var foam_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(137) var canopy_shades: texture_2d_array<f32>;
/// The light from voxels (`voxel_light`).
@group(constants::MATERIAL_BIND_GROUP) @binding(138) var voxel_ground: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(139) var voxel_sunlit: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(140) var voxel_sky: texture_3d<f32>;
/// The land as the sea meets it, round the eye (`shore_map` in `tahiti.rs`): the sea's shader has it too.
@group(constants::MATERIAL_BIND_GROUP) @binding(141) var shore_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(142) var<uniform> shore_rect: vec4<f32>;
/// The tiles' sides in metres.
const TILE_METRES: array<f32, 7> = array<f32, 7>(9.0, 7.5, 9.0, 5.0, 5.0, 192.0, 48.0);
const BROAD: i32 = 0;
const SCRUB: i32 = 3;
const FERN: i32 = 4;
/// Patches of wood, and of ferns and shrubs, planted with the plants themselves and seen from above.
const WOOD: i32 = 5;
const HEATH: i32 = 6;
/// The photoscanned walls among the mountains' layers (`docs/trade_wind/cliff_tile.py`).
const RIBS: i32 = 3;
const BROKEN: i32 = 4;
const MOSSY: i32 = 5;

/// Coordinates on the plane across `axis`, the way its textures hang: up in the world is up in
/// the picture.
fn on_wall(v: vec3<f32>, axis: u32) -> vec2<f32> {
    if axis == 0u {
        return vec2<f32>(v.z, -v.y);
    }
    if axis == 1u {
        return v.xz;
    }
    return vec2<f32>(v.x, -v.y);
}
/// The world direction of the picture's up on that plane.
fn wall_up(axis: u32) -> vec3<f32> {
    return select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, -1.0), axis == 1u);
}

/// A layer of photoscanned wall at `p`: colour (height in alpha), and a tilt for the normal (how
/// green it is in `green`, occlusion in w).
struct WallTexel {
    colour: vec4<f32>,
    tilt: vec4<f32>,
    green: f32,
}

fn wall_texel(layer: i32, p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, tile: f32, b: Biplanar, n: vec3<f32>) -> WallTexel {
    let sharp = exp2(view.mip_bias) / tile;
    let uv_a = on_wall(p, b.major) / tile + plane_shift(b.major, vec2<f32>(0.37, 0.61));
    let uv_b = on_wall(p, b.median) / tile + plane_shift(b.median, vec2<f32>(0.37, 0.61));
    let ca = textureSampleGrad(mountain_colour, mountain_sampler, uv_a, layer, on_wall(dx, b.major) * sharp, on_wall(dy, b.major) * sharp);
    let cb = textureSampleGrad(mountain_colour, mountain_sampler, uv_b, layer, on_wall(dx, b.median) * sharp, on_wall(dy, b.median) * sharp);
    let na = textureSampleGrad(mountain_normal, mountain_sampler, uv_a, layer, on_wall(dx, b.major) * sharp, on_wall(dy, b.major) * sharp);
    let nb = textureSampleGrad(mountain_normal, mountain_sampler, uv_b, layer, on_wall(dx, b.median) * sharp, on_wall(dy, b.median) * sharp);
    let ta = na.xy * 2.0 - 1.0;
    let tb = nb.xy * 2.0 - 1.0;
    let tilt = (plane_u(b.major) * ta.x + wall_up(b.major) * ta.y) * b.w.x + (plane_u(b.median) * tb.x + wall_up(b.median) * tb.y) * b.w.y;
    var out: WallTexel;
    out.colour = ca * b.w.x + cb * b.w.y;
    out.tilt = vec4<f32>(tilt - n * dot(tilt, n), na.w * b.w.x + nb.w * b.w.y);
    out.green = na.z * b.w.x + nb.z * b.w.y;
    return out;
}

/// A kind of foliage laid over the ground at `p`: albedo (how open in alpha) and a tilt for the
/// normal (height in w).
struct LeafTexel {
    colour: vec4<f32>,
    tilt: vec4<f32>,
}

fn leaf_texel(layer: i32, p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, b: Biplanar, n: vec3<f32>) -> LeafTexel {
    let tile = TILE_METRES[layer];
    // (at the resolution the picture is shown at; the patches of wood and heath sharper still:
    // a crown of a few pixels is light and shade, not their mean)
    let sharp = exp2(view.mip_bias) * select(1.0, 0.7, layer >= WOOD) / tile;
    let uv_a = on_wall(p, b.major) / tile + plane_shift(b.major, vec2<f32>(0.41, 0.17));
    let uv_b = on_wall(p, b.median) / tile + plane_shift(b.median, vec2<f32>(0.41, 0.17));
    let ca = textureSampleGrad(tile_albedo, mountain_sampler, uv_a, layer, on_wall(dx, b.major) * sharp, on_wall(dy, b.major) * sharp);
    let cb = textureSampleGrad(tile_albedo, mountain_sampler, uv_b, layer, on_wall(dx, b.median) * sharp, on_wall(dy, b.median) * sharp);
    let na = textureSampleGrad(tile_normal, mountain_sampler, uv_a, layer, on_wall(dx, b.major) * sharp, on_wall(dy, b.major) * sharp);
    let nb = textureSampleGrad(tile_normal, mountain_sampler, uv_b, layer, on_wall(dx, b.median) * sharp, on_wall(dy, b.median) * sharp);
    let ta = na.xy * 2.0 - 1.0;
    let tb = nb.xy * 2.0 - 1.0;
    // (these are laid out with the picture's down as the plane's second direction)
    let tilt = (plane_u(b.major) * ta.x - wall_up(b.major) * ta.y) * b.w.x + (plane_u(b.median) * tb.x - wall_up(b.median) * tb.y) * b.w.y;
    var out: LeafTexel;
    out.colour = ca * b.w.x + cb * b.w.y;
    out.tilt = vec4<f32>(tilt - n * dot(tilt, n), na.w * b.w.x + nb.w * b.w.y);
    return out;
}

/// The planes to lay a canopy on, for ground of normal `n` seen from `to_eye`: as much those that
/// face the eye as those the ground lies in. Crowns stand up from a slope: laid in its own plane
/// and seen from its side they were squashed into lines, contours on every far mountain.
fn seen_planes(n: vec3<f32>, to_eye: vec3<f32>) -> Biplanar {
    return biplanar(normalize(n * (abs(to_eye) + 0.15)));
}

/// The forest from the air, past the last real trees: a patch of it, planted with those same trees
/// and seen from above (`make_canopy` in `grow_trees.py`), in the tones of its stands. Twice over,
/// turned and stretched, in patches, so that it does not repeat.
fn far_forest(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>) -> LandCover {
    var out: LandCover;
    let b = seen_planes(n, to_eye);
    let m = p.xz;
    let which = smoothstep(0.42, 0.58, value_noise(m / 131.0 + 9.0) * 0.7 + value_noise(m / 39.0 - 4.0) * 0.3);
    var texel: LeafTexel;
    if which < 0.99 {
        texel = leaf_texel(WOOD, p, dx, dy, b, n);
    }
    if which > 0.01 {
        // (turned a quarter about the vertical, and a fifth larger)
        let turn = mat3x3<f32>(0.0, 0.0, 0.83, 0.0, 0.83, 0.0, -0.83, 0.0, 0.0);
        let swapped = Biplanar(2u - b.major, 2u - b.median, b.w);
        let other = leaf_texel(WOOD, turn * p + vec3<f32>(71.0, 13.0, 29.0), turn * dx, turn * dy, swapped, turn * n * (1.0 / 0.83));
        let back = transpose(turn) * (1.0 / 0.83);
        texel.colour = mix(texel.colour, other.colour, which);
        texel.tilt = vec4<f32>(mix(texel.tilt.xyz, back * other.tilt.xyz, which), mix(texel.tilt.w, other.tilt.w, which));
    }
    out.leaf = texel.colour.rgb * stand_tone(m);
    out.leaf_normal = normalize(n + texel.tilt.xyz * 1.1);
    out.open = FAR_OPEN * texel.colour.a / 0.52;
    return out;
}

/// How open the canopy is taken to be in sum, and how much of its sunlit side is seen: all of it
/// with the sun behind the eye, little against the sun, when every crown turns its shade to the
/// eye. Measured on the real trees, so that nothing changes where they end.
const FAR_OPEN: f32 = 0.54;
const FAR_SUN: vec2<f32> = vec2<f32>(0.18, 0.64);

fn sunlit_crowns(to_eye: vec3<f32>, to_sun: vec3<f32>) -> f32 {
    let t = saturate(0.5 + 0.5 * dot(to_eye, to_sun));
    return mix(FAR_SUN.x, FAR_SUN.y, t * t * (3.0 - 2.0 * t));
}

/// What water has cut into a wall at `q` (metres across it, and down): `out`, how far it stands
/// out, 0 in the bed of a chute to 1 on the edge of a rib; `slope`, how that turns the surface
/// aside; `pale`, the dry edges' lichen. Ribs of three widths, sharp between hollow chutes, that
/// wander and merge on their way down; each fades to its mean where a pixel (`size`) outgrows it.
struct Flutes {
    out: f32,
    slope: f32,
    pale: f32,
    tilt: vec3<f32>,
}

fn rib_heights(across: f32, down: f32) -> vec3<f32> {
    let n = vec3<f32>(
        value_noise(vec2<f32>(across / 13.0, down / 120.0)),
        value_noise(vec2<f32>(across / 5.2 + 13.0, down / 58.0 + 5.0)),
        value_noise(vec2<f32>(across / 2.1 + 31.0, down / 23.0 + 9.0)),
    );
    let r = 1.0 - abs(2.0 * n - 1.0);
    return r * r * (1.6 - 0.6 * r);
}

fn flutes(q: vec2<f32>, size: f32) -> Flutes {
    var f: Flutes;
    let wander = (value_noise(vec2<f32>(q.x / 37.0, q.y / 43.0)) - 0.5) * 16.0 + (value_noise(vec2<f32>(q.x / 11.0 + 3.0, q.y / 17.0)) - 0.5) * 4.0;
    let across = q.x + wander;
    let keep = 1.0 - smoothstep(vec3<f32>(5.0, 2.0, 0.8), vec3<f32>(13.0, 5.2, 2.1), vec3<f32>(size));
    let share = vec3<f32>(0.46, 0.34, 0.2);
    let step = max(size * 0.7, 0.25);
    let here = mix(vec3<f32>(0.42), rib_heights(across, q.y), keep);
    let next = mix(vec3<f32>(0.42), rib_heights(across + step, q.y), keep);
    f.out = saturate(dot(here, share) * 1.25 - 0.02);
    // (the widest three and a half metres deep, the rest as deep for their width)
    f.slope = -dot((next - here) / step, vec3<f32>(3.6, 1.5, 0.55));
    f.pale = smoothstep(0.62, 0.95, f.out) * smoothstep(0.35, 0.75, value_noise(q / vec2<f32>(9.0, 14.0) + 17.0));
    return f;
}

/// Rock as it is broken near by, at `q` on the face (across, down), in blocks of `cell` metres: each face of a block
/// turned its own way (`.xy`, across and up), its own tone (`.z`), and the joints between them (`.w`: 0 in a joint).
/// Taller than wide, as basalt cracks as it cools.
fn rock_blocks(q: vec2<f32>, cell: f32, size: f32) -> vec4<f32> {
    let g = q / vec2<f32>(cell, cell * 1.7);
    let i = floor(g);
    let f = g - i;
    var d1 = 8.0;
    var d2 = 8.0;
    var own = vec2<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var k = -1; k <= 1; k++) {
            let c = i + vec2<f32>(f32(k), f32(j));
            let wrapped = c - 4096.0 * floor(c / 4096.0);
            let h = hash2(wrapped + vec2<f32>(17.0, 5.0));
            let at = vec2<f32>(f32(k), f32(j)) + 0.15 + 0.7 * h - f;
            let d = dot(at * vec2<f32>(1.0, 1.7), at * vec2<f32>(1.0, 1.7));
            if d < d1 {
                d2 = d1;
                d1 = d;
                own = hash2(wrapped + vec2<f32>(3.0, 41.0));
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    // (open here, a dark gap a few centimetres wide, closed there, and seen only as one face meeting another: a joint
    // that was a line all round each block drew a net, crazy paving)
    let gap = (sqrt(d2) - sqrt(d1)) * cell;
    let open = smoothstep(0.42, 0.72, value_noise(q / (cell * 0.7) + 7.0)) * (0.5 + 0.5 * value_noise(q / (cell * 0.23) - 3.0));
    let joint = 1.0 - (1.0 - smoothstep(0.0, max(0.03 + 0.06 * open, size * 1.5), gap)) * open;
    // (a face bulges a little: its edges are rounded off into shade)
    let rounded = 0.84 + 0.16 * smoothstep(0.0, 0.35 * cell, gap);
    return vec4<f32>((own - 0.5) * vec2<f32>(0.9, 0.7), (0.72 + 0.56 * own.x * own.y) * rounded, joint);
}

/// Where the rock runs down a wall and where plants have it.
fn wall_runs(q: vec2<f32>) -> f32 {
    return value_noise(q / vec2<f32>(9.0, 52.0)) * 0.55 + value_noise(q / vec2<f32>(3.1, 19.0) + 5.0) * 0.2
        + value_noise(q / vec2<f32>(31.0, 8.5) + 11.0) * 0.1;
}

/// What covers the land at a point: plants, and rock where they cannot hold.
struct LandCover {
    leaf: vec3<f32>,
    leaf_normal: vec3<f32>,
    /// How open the leaves there are to the light, as they hide each other.
    open: f32,
    /// What is left of the sky's under what stands on them, for a light that does not know of it.
    under: f32,
    rock: vec3<f32>,
    rock_normal: vec3<f32>,
    rock_open: f32,
    /// The share of it that is rock.
    bare: f32,
}

/// `p`: on the map; `dx`, `dy`: its change from pixel to pixel; `n`: the ground's normal; `wood`:
/// how much of a wood stands over it; `alone`: 1 where the shrubs and ferns are too far to stand
/// on it themselves, and it has to look like them.
fn land_cover(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, wood: f32, alone: f32) -> LandCover {
    var out: LandCover;
    let b = biplanar(n);
    let size = max(length(dx), length(dy));
    let m = p.xz;
    let steep = 1.0 - n.y;

    // Plants: ferns and shrubs in drifts, as `planting.rs` plants them; under trees, the wood's
    // own undergrowth
    let drift = value_noise(m / 47.0 + 3.0) * 0.55 + value_noise(m / 17.0 - 1.0) * 0.3 + value_noise(m / 5.3 + 9.0) * 0.15;
    let ferny = smoothstep(0.42, 0.58, drift + 0.16 * smoothstep(0.2, 0.45, steep) - 0.3 * wood);
    var fern: LeafTexel;
    var shrub: LeafTexel;
    if ferny > 0.005 {
        fern = leaf_texel(FERN, p, dx, dy, b, n);
    }
    if ferny < 0.995 {
        shrub = leaf_texel(select(SCRUB, BROAD, wood > 0.5), p, dx, dy, b, n);
    }
    let fern_w = smoothstep(0.3, 0.7, ferny + (fern.tilt.w - shrub.tilt.w) * 0.35 * step(0.005, ferny) * step(ferny, 0.995));
    var colour = mix(shrub.colour, fern.colour, fern_w);
    var tilt = mix(shrub.tilt.xyz, fern.tilt.xyz, fern_w);
    // They grow in mounds, two sizes of them, on whatever plane the ground lies
    let q = on_wall(p, b.major);
    let warp = (vec2<f32>(value_noise(q / 4.1), value_noise(q / 4.1 + 17.0)) - 0.5) * 2.6;
    let small = crowns(q + warp, 1.9);
    let large = crowns(q * 1.02 + warp * 1.7 + vec2<f32>(31.0, 12.0), 5.4);
    let w_small = 1.0 - smoothstep(0.35, 1.2, size);
    let w_large = 1.0 - smoothstep(1.2, 4.0, size);
    let mound = mix(0.68, 0.3 + 0.7 * small.z, w_small) * mix(0.74, 0.5 + 0.5 * large.z, w_large);
    let lean = clamp(small.xy, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.5 * w_small + clamp(large.xy, vec2<f32>(-0.9), vec2<f32>(0.9)) * 0.34 * w_large;
    let mound_tilt = plane_u(b.major) * lean.x - wall_up(b.major) * lean.y;
    // (each mound a tone of its own, and each drift)
    let own = hash2(floor((q + warp) / 1.9) - 512.0 * floor((q + warp) / 1.9 / 512.0));
    let tone = mix(0.95, 0.72 + 0.5 * own.x, w_small) * (0.78 + 0.44 * value_noise(m / 29.0 + 5.0));
    let hue = mix(vec3<f32>(0.88, 0.98, 1.04), vec3<f32>(1.14, 1.03, 0.88), value_noise(m / 71.0 + 13.0));
    out.leaf = colour.rgb * tone * hue;
    out.leaf_normal = normalize(n + mound_tilt - n * dot(mound_tilt, n) + tilt * 0.55);
    out.open = colour.a * mound;
    // (between the shrubs and ferns that stand on it the ground is in their shade, and under trees in theirs. On
    // a wall none stand: `holds` in `planting.rs`)
    out.under = mix(1.05, 0.5, wood) * mix(0.6, 1.0, smoothstep(0.66, 0.78, steep));
    // Further off none stand on it: a patch of them seen from above in their place (`make_canopy`),
    // more fern here, more shrub there
    if alone > 0.01 {
        let seen = seen_planes(n, to_eye);
        // (under a wood, the small trees that fill it up between the large ones)
        let woody = smoothstep(0.2, 0.55, wood);
        var plants: LeafTexel;
        if woody < 0.99 {
            plants = leaf_texel(HEATH, p, dx, dy, seen, n);
            plants.colour = vec4<f32>(plants.colour.rgb * mix(vec3<f32>(0.66, 0.82, 0.94), vec3<f32>(1.0, 0.92, 0.76), ferny) * (0.75 + 0.45 * value_noise(m / 29.0 + 5.0)), plants.colour.a);
        }
        if woody > 0.01 {
            let trees = leaf_texel(WOOD, p * 1.4, dx * 1.4, dy * 1.4, seen, n);
            plants.colour = mix(plants.colour, trees.colour * vec4<f32>(1.0, 1.0, 1.0, 0.72), woody);
            plants.tilt = mix(plants.tilt, trees.tilt, woody);
        }
        out.leaf = mix(out.leaf, plants.colour.rgb * mix(vec3<f32>(1.0), stand_tone(m), 0.4 + 0.6 * woody), alone);
        out.leaf_normal = normalize(mix(out.leaf_normal, normalize(n + plants.tilt.xyz * 1.15), alone));
        out.open = mix(out.open, plants.colour.a, alone);
        out.under = mix(out.under, 1.0, alone);
    }

    // Rock: where the ground stands up, more of it the steeper, in runs down the slope
    // (measured across the wall on the plane it faces most. Along the slope's own level line, as
    // it was, a hair's difference between two pixels' normals, over the tens of kilometres to the
    // map's centre, was tens of metres of pattern: all of it came out as speckle)
    let faces = abs(n.x) / max(abs(n.x) + abs(n.z), 1e-4);
    let east = smoothstep(0.42, 0.58, faces);
    var cut: Flutes;
    var runs = 0.0;
    if east > 0.0 {
        cut = flutes(on_wall(p, 0u), size);
        runs = wall_runs(on_wall(p, 0u));
    }
    if east < 1.0 {
        let other = flutes(on_wall(p, 2u) + vec2<f32>(53.0, 0.0), size);
        cut.out = mix(other.out, cut.out, east);
        cut.tilt = plane_u(0u) * cut.slope * east + plane_u(2u) * other.slope * (1.0 - east);
        cut.pale = mix(other.pale, cut.pale, east);
        runs = mix(wall_runs(on_wall(p, 2u)), runs, east);
    } else {
        cut.tilt = plane_u(0u) * cut.slope;
    }
    runs += value_noise(m / 61.0 + 2.0) * 0.4;
    let share = saturate((steep - 0.585) * 3.5 + (runs - 0.64) * 1.3);
    if share > 0.01 {
        let ribs = wall_texel(RIBS, p, dx, dy, 27.0, b, n);
        // (the fractures larger than they were: at 7.6 m a tile, from a few tens of metres a wall was a net of
        // scratches)
        let broken = wall_texel(BROKEN, p + vec3<f32>(7.0, 3.0, 11.0), dx, dy, 17.0, b, n);
        let mossy = wall_texel(MOSSY, p + vec3<f32>(-5.0, 9.0, 2.0), dx, dy, 58.0, b, n);
        // The face's large forms, the fractures in them, its broadest light and shade
        // (measured on the photograph: a face runs from the near black of its cracks and chutes
        // to the pale of its dry ribs, five times as light)
        let mean = 0.0575;
        // (each only where its tile is not yet a few pixels across: past that they were a plaid,
        // and the broad streaks down a face take over)
        let w_ribs = 1.0 - smoothstep(1.2, 4.0, size);
        let w_blocks = 1.0 - smoothstep(2.5, 8.0, size);
        let form = mix(1.0, pow(max(luminance(ribs.colour.rgb) / mean, 0.02), 1.1) * smoothstep(0.02, 0.4, ribs.colour.a), w_ribs);
        // (and not near by, where the face's own blocks are drawn: there they were scribbles)
        let cracks = mix(1.0, pow(max(luminance(broken.colour.rgb) / mean, 0.03), 0.8), (1.0 - smoothstep(0.4, 1.4, size)) * smoothstep(0.03, 0.2, size));
        let blocks = mix(1.0, pow(max(luminance(mossy.colour.rgb) / mean, 0.05), 0.6), w_blocks);
        // (on both planes a wall may face, blended as `east` goes over: picked by it, the streaks changed at once along a
        // straight line down the face where it turned from the one to the other)
        let face_x = on_wall(p, 0u);
        let face_z = on_wall(p, 2u);
        let streaks = mix(
            value_noise(face_z / vec2<f32>(46.0, 260.0) + 3.0) * 0.6 + value_noise(face_z / vec2<f32>(17.0, 120.0) + 8.0) * 0.4,
            value_noise(face_x / vec2<f32>(46.0, 260.0) + 3.0) * 0.6 + value_noise(face_x / vec2<f32>(17.0, 120.0) + 8.0) * 0.4,
            east,
        );
        // (basalt: a dark, neutral grey; what stands out weathers pale, and down the chutes runs
        // the black of what grows where water does)
        var rock = vec3<f32>(0.047, 0.0455, 0.0415) * form * mix(1.0, cracks, 0.55) * blocks;
        rock *= mix(0.3, 1.55, cut.out) * (1.0 + 0.7 * cut.pale);
        rock *= (0.72 + 0.56 * value_noise(m / 33.0 + p.y / 41.0)) * mix(0.45 + 1.1 * streaks, 1.0, w_ribs * 0.6);
        // (rust in places, few)
        rock *= mix(vec3<f32>(1.0), vec3<f32>(1.3, 1.02, 0.76), 0.75 * smoothstep(0.66, 0.92, value_noise(m / 19.0 + p.y / 23.0 + 30.0)));
        let near = 1.0 - smoothstep(0.02, 0.12, size);
        var detail_tilt = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        // Near by, the face broken into blocks of a couple of metres and of less, each face catching the light its own
        // way, dark joints between them; and what grows in those
        let close = 1.0 - smoothstep(0.03, 0.25, size);
        var held = 0.0;
        if close > 0.0 {
            // (on both planes a wall may face, as the streaks)
            var large = vec4<f32>(0.0);
            var fine = vec4<f32>(0.0);
            var turned = vec3<f32>(0.0);
            var q = on_wall(p, 0u);
            let w_fine = 1.0 - smoothstep(0.012, 0.06, size);
            for (var k = 0u; k < 2u; k++) {
                let w = select(1.0 - east, east, k == 0u);
                if w <= 0.0 {
                    continue;
                }
                let axis = select(2u, 0u, k == 0u);
                let here = on_wall(p, axis);
                let l = rock_blocks(here + vec2<f32>(0.0, cut.out * 1.5), 2.6, size);
                let f = rock_blocks(here + vec2<f32>(31.0, 7.0), 0.85, size);
                large += l * w;
                fine += f * w;
                turned += ((plane_u(axis) * l.x + vec3<f32>(0.0, 1.0, 0.0) * l.y) + (plane_u(axis) * f.x + vec3<f32>(0.0, 1.0, 0.0) * f.y) * 0.6 * w_fine) * w;
                if w >= 0.5 {
                    q = here;
                }
            }
            detail_tilt = vec4<f32>(turned * close, mix(1.0, (0.35 + 0.65 * large.w) * mix(1.0, 0.55 + 0.45 * fine.w, w_fine), close));
            rock *= mix(1.0, large.z * mix(1.0, fine.z, 0.5 * w_fine) * (0.25 + 0.75 * large.w) * mix(1.0, 0.7 + 0.3 * fine.w, w_fine), close);
            // (plants hold in the open joints and on the faces that lean back, ledges)
            let ledge = smoothstep(0.12, 0.3, large.y) * smoothstep(0.35, 0.65, value_noise(q / 1.9 - 5.0));
            held = saturate((1.0 - large.w) * 1.5 + ledge) * smoothstep(0.4, 0.66, value_noise(q / 5.3 + 21.0) * 0.7 + value_noise(q / 1.4) * 0.3) * close;
        }
        if near > 0.0 {
            let grain = mountain_texel(ROCK, p, dx, dy, 2.6, b, n);
            rock *= mix(1.0, pow(max(luminance(grain.colour.rgb) / luminance(ROCK_MEAN), 0.05), 0.4), near);
            detail_tilt = vec4<f32>(detail_tilt.xyz + grain.tilt.xyz * 0.5 * near, detail_tilt.w * mix(1.0, grain.tilt.w, near));
        }
        // (moss on it, as the scans have it and in the chutes)
        let moss = saturate(mossy.green * 1.2 + smoothstep(0.42, 0.1, cut.out) * 0.4 + smoothstep(0.62, 0.35, steep) * 0.5);
        rock = mix(rock, vec3<f32>(0.034, 0.050, 0.016) * (0.5 + ribs.colour.a), moss * 0.7);
        // (ferns and grass in tufts where they hold, lit on their tops)
        let tufts = held * (0.6 + 0.4 * value_noise(m * 3.1 + p.y * 2.3));
        rock = mix(rock, vec3<f32>(0.045, 0.085, 0.018) * (0.55 + 0.9 * value_noise(m * 7.3 - p.y * 5.1)), tufts * 0.85);
        out.rock = rock;
        out.rock_normal = normalize(n + cut.tilt + ribs.tilt.xyz * 1.2 * w_ribs * (1.0 - 0.6 * close) + broken.tilt.xyz * 0.7 * w_ribs * (1.0 - close) + mossy.tilt.xyz * 0.8 * w_blocks + detail_tilt.xyz);
        out.rock_open = mix(0.3, 1.0, cut.out) * mix(0.72, ribs.tilt.w, w_ribs) * mix(0.8, mix(1.0, broken.tilt.w, 0.8), w_ribs) * mix(0.85, mix(1.0, mossy.tilt.w, 0.7), w_blocks) * detail_tilt.w;
        // What stands out is bare, what lies in holds plants, and so does a ledge
        let stands = cut.out * 0.6 + mossy.colour.a * 0.25 + broken.colour.a * 0.15;
        out.bare = smoothstep(0.3, 0.56, share * 1.2 + (stands - 0.5) * 1.1 - 0.12);
    }
    return out;
}

// ---- The land's relief and light around the camera (`relief.rs`): the terrain's and the trees'
// shaders hold the same code ----
const RELIEF_SPACING: vec2<f32> = vec2<f32>(4.0, 12.0);
const RELIEF_SIDE: f32 = 2048.0;
/// How far from the camera a level goes, in texels: its tiles less the one the camera is in.
const RELIEF_REACH: f32 = 768.0;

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
    // (and from the traced relief where it reaches, every gully of a few metres lit and shaded on
    // its own: from where the mesh's triangles get wider than that)
    let relief = relief_at(in.world_position.xz + globals.origin, relief_near, relief_far, relief_sampler);
    let coarse = mix(pbr_input.world_normal, baked_normal, far);
    // (from where the fine patch round the camera has become the chunks' surface on: what the land is
    // made of hangs on how steep it is, and has to be the same whichever mesh draws it)
    pbr_input.world_normal = normalize(mix(coarse, relief.normal, relief.weight * smoothstep(90.0, 230.0, length(in.world_position.xyz - view.world_position.xyz))));
    pbr_input.N = pbr_input.world_normal;
    // Past the shadow maps (450 m), where the forest is drawn, the bake that counts the
    // neighbouring crowns too (the bounce bake's alpha), as the shadow maps do nearer
    // (and from 30 to 140 m, as the trees do: see `trade_wind_tree.wesl`)
    // (the crowns' shade on each other comes from the far shadow maps and from how open each
    // point is, no longer from the bake)
    let sun_seen = mix(baked.z, relief.sun, relief.weight)
        * cloud_shade(in.world_position.xyz + vec3<f32>(globals.origin.x, 0.0, globals.origin.y), cloud_shades, relief_sampler);
    let sky_seen = mix(1.0, mix(baked.w, relief.sky, relief.weight), 0.85);
    // How much forest there is here, from the canopy's height above the ground (cover times
    // `CANOPY_HEIGHT`, 24 m, times its bumps, about 0.78): the stand-in for crowns only as
    // dense as the trees planted (sparse at the forest's edge, where light gets in), not full
    // wherever the canopy rose half a metre (a dark band of fake forest along every edge)
    // (up the mountain the forest is lower, a full canopy there is lower: see `stature`)
    let tall = stature(in.world_position.y);
    let cover = saturate(canopy / (24.0 * 0.78 * max(tall, 0.15)));
    let density = smoothstep(0.12, 0.6, cover);
    // (as soon as the ground drawn as canopy begins to rise among the last trees)
    let present = select(0.0, smoothstep(fade.x, mix(fade.x, fade.y, 0.3), distance), canopy > 0.5) * smoothstep(0.02, 0.16, cover);
    var forest: LandCover;
    if present > 0.0 {
        forest = far_forest(in.world_position.xyz + vec3<f32>(map_origin.x, 0.0, map_origin.y), dpdx(in.world_position.xyz), dpdy(in.world_position.xyz), pbr_input.world_normal, pbr_input.V);
    }

    // Beach sand. A photographed fine sand at its real size (2 m a tile, a millimetre a texel:
    // its grains are grains from where the bird rests) and again larger and turned, so it does
    // not visibly tile; brought to the colour of the beach it is on. Its relief is the soft
    // dimpling of dry sand, in the normal. Over it, grain by grain:
    // tone (shell, coral, a few of basalt), a tilt that roughens the light, and facets that
    // catch the sun, the glitter of a beach; grains sized to the pixel, so the glitter holds
    // with distance instead of turning to noise. Wet at the waterline, dark and glossy, the
    // edge moving with the swash. And what the bird leaves in it (`sand_marks`).
    // (shares run from -1 to 1)
    let share = in.uv_b.y;
    let sand_share = max(share, 0.0);
    // (a lake delta's mud is carried as a negative share)
    let mud_share = max(-share, 0.0);
    // (the sea floor: from just under the water's edge down)
    let sea_floor = 1.0 - smoothstep(-0.9, -0.15, in.world_position.y);
    var sand_w = 0.0;
    // Where the sea has its own edge on the sand (`shore.wesl`), and whether it is over this point now
    var by_the_sea = 0.0;
    var under_it = 0.0;
    if sand_share > 0.02 {
        let p = in.world_position.xz;
        // The same position from a point near the camera, exact to a fraction of a grain (see
        // the vertex shader); what repeats over 64 m can use it in place of `p`
        let anchor = round(view.world_position.xz / 64.0) * 64.0;
        let pf = in.uv * 32.0;
        // (the beach is sand; only its inland edge breaks up, in small tufts, not wide smears
        // of the untextured grass colour)
        let broken = saturate((sand_share - 0.3 + (value_noise(p / 2.0) - 0.5) * 0.18
            + (value_noise(p / 0.6) - 0.5) * 0.1) * 5.0 + 0.5);
        let N0 = pbr_input.world_normal;
        let T = normalize(vec3<f32>(1.0, 0.0, 0.0) - N0 * N0.x);
        let B = cross(T, N0);
        // (no parallax: the scan's height is grain-fine, and stepping through it smeared the
        // grains along the view)
        let uv_a = pf / 2.0;
        let rot = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
        let uv_b = rot * pf / 6.4 + vec2<f32>(0.37, 0.71);
        // (the photograph's tone about its own local mean, over 15 cm or so: its grains and
        // specks, not its colour, and not its tile. The photograph is lighter towards one
        // corner, by 15 % from corner to corner: from the air every 2 m tile stood out as a
        // square, a grid on every beach and over the whole lagoon floor)
        let tone = mix(sand_tone(uv_a, 2048.0, 7.3), sand_tone(uv_b, 2048.0, 5.6), 0.35);
        // Coral sand or the island's basalt sand, by the coast (streaked together where they meet)
        let white = smoothstep(0.3, 0.7, white_sand(p + map_origin.xy) + (value_noise(p / 5.0) - 0.5) * 0.5);
        var beach = mix(BLACK_SAND, SAND_COLOUR, white);
        // (under the sea, the island's colour for its floor: paler out in the lagoon where the
        // reef's sand takes over from a black beach's, in drifts; matched to the beach's at
        // the white sand, `Dem::sea_floor`)
@if(VERTEX_COLORS) {
        beach = mix(beach, in.color.rgb * SAND_COLOUR / FLOOR_SAND, sea_floor);
}
        var albedo = beach * mix(vec3<f32>(1.0), tone, 1.25) * (0.94 + 0.12 * value_noise(p / 9.0));
        let arm = textureSample(sand_arm, sand_albedo_sampler, uv_a).rgb;
        let relief_a = textureSample(sand_normal, sand_albedo_sampler, uv_a).rgb * 2.0 - 1.0;
        let relief_b = textureSample(sand_normal, sand_albedo_sampler, uv_b).rgb * 2.0 - 1.0;
        var slope = relief_a.xy * 0.4 + rot * relief_b.xy * 0.25;

        // The swash: wet below a line that laps up and down the beach
        let height = in.world_position.y;
        // (wet to where this place's waves reach, a soft, uneven line; damp well above it)
        let sw_raw = swash(p + map_origin.xy, globals.time);
        // (by how hard the sea breaks on this shore: the vertex colour's alpha, see `Dem::surf`)
        let surf = clamp(in.color.a, 0.22, 1.0);
        let sw = vec4<f32>(sw_raw.x * surf, sw_raw.y, sw_raw.z, sw_raw.w * mix(0.45, 1.0, surf));
        var soaked = 1.0 - smoothstep(sw.w - 0.01, sw.w + 0.07, height + (value_noise(p / 1.3) - 0.5) * 0.06);
        var damp = 0.45 * (1.0 - smoothstep(0.5, 1.7, height));
        // Close by the sea itself runs up the sand (`shore.wesl`): wet as far as its waves get, the farthest of them a
        // little further, in the tongues they run up in; and where one has just drawn back, a film that soon drains
        let shore = shore_at(shore_map, shore_rect, p, view.world_position);
        var film = 0.0;
        var under = 0.0;
        if shore.near > 0.0 && shore.inland < 12.0 {
            let m = p + map_origin.xy;
            let lap = shore_lap(m, shore, globals.time);
            let ragged = shore_ragged(m, lap.reach);
            let reached = lap.reach * 1.15 + 0.08 + ragged * 1.2;
            soaked = mix(soaked, 1.0 - smoothstep(reached - 0.05, reached + 0.3 + 0.25 * lap.reach, shore.inland), shore.near);
            damp = mix(damp, 0.55 * (1.0 - smoothstep(reached - 0.1, reached + 0.9 + 1.5 * shore.surf, shore.inland + (value_noise(p / 0.7) - 0.5) * 0.3)), shore.near);
            // (most right behind the edge as it draws back; the sand it comes up over again has drained a little)
            let drawn = smoothstep(0.2, 0.34, lap.phase) * (1.0 - smoothstep(0.82, 1.0, lap.phase));
            film = (1.0 - smoothstep(0.0, 0.1 + 1.1 * lap.reach, shore.inland - lap.edge - ragged)) * mix(0.55, 1.0, drawn) * shore.near;
            // (under the water itself it has no shine of its own: that is the water's)
            under = (1.0 - smoothstep(-0.05, 0.0, shore.inland - lap.edge - ragged)) * shore.near;
            by_the_sea = shore.near;
            under_it = under;
        }
        let wet = max(soaked, damp);
        // (water fills the dimples and packs the grains: wet sand is smooth)
        slope *= mix(1.0, 0.25, wet);

        // Grains: cells the size of a pixel (1 mm at the nearest), two sizes blended so
        // they grow with distance without a jump
        let px = sqrt(length(dpdx(pf)) * length(dpdy(pf)));
        let level = log2(max(px, GRAIN) / GRAIN);
        let size = GRAIN * exp2(floor(level));
        let blend = fract(level);
        let g0 = grain(vec2<i32>(floor(pf / size)));
        let g1 = grain(vec2<i32>(floor(pf / (size * 2.0))) + vec2<i32>(7919, 104729));
        // (single grains read to about 5 m; the glitter to about 90)
        let fine = (1.0 - smoothstep(0.004, 0.03, px)) * (1.0 - mix(1.0, mix(0.5, 0.9, under), shore.near) * soaked);
        let glitter = (1.0 - smoothstep(0.02, 0.08, px)) * (1.0 - wet);
        let tilt = mix(g0.yz, g1.yz, blend) - 0.5;
        let pick = mix(g0.x, g1.x, blend);
        // (one grain in thirty dark basalt, one in forty white shell, the rest a spread of tones)
        let grain_tone = mix(0.84, 1.16, mix(grain_shade(g0.x), grain_shade(g1.x), blend));
        let basalt = mix(step(g0.x, 0.033), step(g1.x, 0.033), blend);
        let shell = mix(step(0.975, g0.x), step(0.975, g1.x), blend);
        albedo *= mix(1.0, grain_tone, fine);
        albedo = mix(albedo, vec3<f32>(0.03, 0.03, 0.033), basalt * fine * 0.8);
        // (black sand has its pale grains too: shell, and the green of olivine)
        albedo = mix(albedo, mix(vec3<f32>(0.3, 0.33, 0.2), vec3<f32>(0.86, 0.84, 0.78), max(white, step(0.99, max(g0.x, g1.x)))), shell * fine * 0.8);
        // (a little: under a low sun in front of the camera a strong tilt per pixel turned the
        // beach into a carpet's pile, each grain a dark or bright dash)
        slope += tilt * 0.2 * fine;
        // Facets: grains whose flat side happens to mirror the sun
        let facet = mix(step(0.5, g0.x) * step(g0.x, 0.535), step(0.5, g1.x) * step(g1.x, 0.535), blend) * glitter;
        slope = mix(slope, tilt * 2.2, facet);

        // What the sea and the trees leave on it: twigs and dry weed in a line where the last
        // high water turned, and an older one above it; leaves under the trees; here and there the
        // reef's own rubble. Single pieces to some twenty metres off, their tone further
        let lie = value_noise(p / 7.3 + 5.0) * 0.6 + value_noise(p / 1.9) * 0.4 - 0.5;
        let line_1 = (height - 0.6 - 0.26 * lie) / 0.05;
        let line_2 = (height - 1.02 - 0.34 * lie) / 0.08;
        let gathered = 0.15 + smoothstep(0.35, 0.8, value_noise(p / 0.93 + 21.0) * 0.6 + value_noise(p / 0.31) * 0.4);
        let wrack = (exp(-line_1 * line_1) + 0.4 * exp(-line_2 * line_2)) * gathered * (1.0 - soaked);
        let litter = smoothstep(0.95, 0.5, sand_share) * (0.12 + 0.88 * smoothstep(0.42, 0.7, value_noise(p / 2.3 + 40.0)));
        let strewn_rubble = smoothstep(0.58, 0.78, value_noise(p / 6.1 + 70.0)) * smoothstep(1.5, 0.4, height) * white;
        let bits = 1.0 - smoothstep(0.005, 0.022, px);
        if bits > 0.0 && wrack + litter + strewn_rubble > 0.03 {
            // (cell, share of cells with a piece, how slim, how it is coloured)
            for (var k = 0; k < 6; k++) {
                let cell = array<f32, 6>(0.125, 0.0625, 0.0625, 0.125, 0.125, 0.25)[k];
                let part = array<f32, 6>(strewn_rubble * 0.14, strewn_rubble * 0.3, wrack * 0.85, wrack * 0.5, litter * 0.5 + wrack * 0.1, litter * 0.6)[k];
                if part < 0.01 {
                    continue;
                }
                let bit = strewn(pf + f32(k) * 8.0, cell, part, array<f32, 6>(0.36, 0.5, 0.12, 0.28, 0.5, 0.46)[k]);
                if bit.z > 1.6 {
                    continue;
                }
                // (dead coral, bleached, or grey with what grows on it, pitted)
                var c = mix(vec3<f32>(0.26, 0.25, 0.23), vec3<f32>(0.74, 0.72, 0.67), smoothstep(0.15, 0.7, bit.w))
                    * (0.62 + 0.6 * value_noise(pf * 190.0));
                if k == 2 || k == 3 {
                    c = mix(vec3<f32>(0.030, 0.022, 0.011), vec3<f32>(0.115, 0.080, 0.044), bit.w * bit.w);
                } else if k > 3 {
                    c = mix(vec3<f32>(0.060, 0.035, 0.017), vec3<f32>(0.19, 0.12, 0.042), bit.w);
                    c = mix(c, vec3<f32>(0.052, 0.072, 0.018), step(0.82, bit.w));
                }
                let on = (1.0 - smoothstep(0.82, 1.0, bit.z)) * bits;
                // (its foot in its own shade)
                albedo *= 1.0 - 0.45 * (1.0 - smoothstep(0.9, 1.6, bit.z)) * (1.0 - on) * bits;
                albedo = mix(albedo, c * (1.0 - 0.4 * bit.z * bit.z), on);
                slope = mix(slope, bit.xy * select(0.8, 0.45, k < 2) + (vec2<f32>(value_noise(pf * 110.0), value_noise(pf * 110.0 + 57.0)) - 0.5) * 0.9, on);
            }
        }
        albedo *= 1.0 - (1.0 - bits) * (0.5 * wrack * value_noise(p / 0.17) + 0.25 * litter);

        // What the bird left
        let marks = sand_marks(pf, anchor);
        slope -= clamp(marks.xy, vec2<f32>(-0.9), vec2<f32>(0.9)) * (1.0 - soaked);
        // (sand turned over is damper and a little darker; a hollow sees less sky)
        let dug = saturate(-marks.z / 0.008) * (1.0 - soaked);
        albedo *= 1.0 - 0.3 * dug;

        // The shore break running up the sand (`swash`, shared with the sea's shader): a
        // sheet of water under its edge, a foam front leading it up, lace thinning behind
        // and stretching as it drains, a line of bubbles left where it turned
        var sheet = 0.0;
        var froth = 0.0;
        if height < 0.6 {
            // (metres down the beach from the water's edge, by the slope here)
            let steep = length(N0.xz) / max(N0.y, 0.2);
            let behind = (sw.x - height) / clamp(steep, 0.04, 0.5);
            // (not under the sea itself: the water there is the sea's to draw)
            let running = step(sw.z, 0.6) * smoothstep(-0.06, 0.0, height);
            sheet = smoothstep(0.0, 0.2, behind) * running;
            let bent = pf + (vec2<f32>(value_noise(pf * 3.1 + 3.0), value_noise(pf * 3.1 + 31.0)) - 0.5) * 0.3;
            let walls = foam_walls(bent, 1.6, px, foam_map, mountain_sampler);
            // (thick at the front on the way up; behind it and on the way back it opens into
            // lace, the holes growing until only strings are left)
            let draining = smoothstep(0.22, 0.6, sw.z);
            let body = smoothstep(0.0, 0.05, behind) * exp(-max(behind, 0.0) / (mix(0.8, 2.4, draining) * surf)) * mix(1.0, 0.7, draining) * mix(0.6, 1.0, surf);
            froth = foam_lace(body, walls) * running;
            // The line of bubbles it leaves at the top of its run
            let left = exp(-behind * behind / 0.02) * smoothstep(0.2, 0.3, sw.z) * (1.0 - smoothstep(0.3, 0.6, sw.z));
            froth = saturate(froth + foam_lace(left * 0.45, walls) * running);
        }
        // (the swash is for close by: from afar it was a white rim round every beach)
        // (and not close to, where the sea draws its own: see above)
        // (nor, seen from further off, where the sea only laps)
        let near_swash = (1.0 - smoothstep(250.0, 650.0, distance)) * (1.0 - shore.near) * smoothstep(0.4, 0.85, surf);
        sheet *= near_swash;
        froth *= near_swash;
        slope *= 1.0 - 0.85 * max(sheet, froth);
        albedo = mix(albedo, albedo * 0.85, sheet);

        let sand_n = normalize(T * slope.x + B * slope.y + N0);
        let w = broken;
        sand_w = w;
        pbr_input.N = normalize(mix(pbr_input.N, sand_n, w));
        let sand_colour = mix(albedo * mix(1.0, 0.48, max(wet, sheet)), vec3<f32>(0.92, 0.94, 0.95), froth);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, sand_colour, w), 1.0);
        // (the sheen of just-wetted sand dulls as it drains, until the next wave)
        let drained = mix(mix(0.22, 0.42, smoothstep(0.3, 1.0, sw.z)), mix(0.6, 0.16, film), shore.near);
        // (sand shines once water stands in it, not by halves: in between it is dark and dull)
        let shines = mix(soaked * 0.9 + wet * 0.1, smoothstep(0.7, 1.0, soaked) * smoothstep(0.1, 0.6, film) * (1.0 - under), shore.near);
        var rough = mix(mix(max(arm.g, 0.85), drained, shines), 0.22, facet);
        rough = mix(mix(rough, 0.07, sheet), 0.75, froth);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, rough, w);
        // (and where it goes from dull to shining it mirrors little of either: a half-dull shine caught the sun in a
        // bright rim round the wet sand)
        let halfway = 4.0 * shines * (1.0 - shines) * shore.near;
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(mix(0.35 * (1.0 - max(0.6 * halfway, 0.9 * under)), 0.9, facet)), w);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, arm.r * (1.0 - 0.3 * dug), w));
    }

    // The lagoon's floor, seen from the air through a few metres of clear water: never one
    // even sand. On the sand, paler and darker drifts tens of metres across, olive patches
    // of weed and algae, rubble and small coral strewn a metre or two across; the coral
    // (heads, the reef flat, the fringing reef: the island's colour where it has no sand)
    // in lumps of light and shade. Not the canopy's texture, which the material lays over
    // all the ground and which repeats every 32 m.
    if sea_floor > 0.01 {
        let pm = in.world_position.xz + map_origin.xy;
        let size = length(fwidth(in.world_position.xz));
        let r = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
        let q = pm + (vec2<f32>(value_noise(pm / 13.0 + 2.3), value_noise(r * pm / 13.0 + 7.1)) - 0.5) * 10.0;
        let drift = value_noise(q / 43.0) * 0.5 + value_noise(r * q / 14.0 + 3.0) * 0.32 + value_noise(r * r * q / 4.6 + 5.0) * 0.18;
        let weed = smoothstep(0.62, 0.8, value_noise(r * q / 31.0 + 11.0) * 0.7 + value_noise(q / 7.0 + 1.0) * 0.3);
        // (strewn where the coarser pattern lets them; fading to their share of the colour
        // where a pixel grows past them)
        let close = 1.0 - smoothstep(0.2, 0.7, size);
        // (in clusters, bare sand between them)
        let strewn = smoothstep(0.55, 0.8, value_noise(q / 21.0 + 9.0) * 0.7 + value_noise(r * q / 6.0 + 2.0) * 0.3);
        // (one piece at most in each cell of 2.5 m, placed, sized and shaded by the cell's
        // hash, round but lumpy: never cut by its cell)
        let cp = (r * pm) / 2.5;
        let cell = floor(cp);
        // (hashed from the cell wrapped every 10 km: map coordinates are too large for `sin`)
        let wrapped = cell - 4096.0 * floor(cell / 4096.0);
        let h = hash2(wrapped + vec2<f32>(41.0, 7.0));
        let h2 = hash2(wrapped + vec2<f32>(3.0, 59.0));
        let centre = cell + 0.3 + 0.4 * h;
        // (most small, a few a metre across)
        let radius = 0.04 + 0.2 * h2.x * h2.x * h2.x;
        let lumpy = length(cp - centre) * (0.65 + 0.7 * value_noise(cp * 4.0 + h * 9.0));
        let aa = max(size / 2.5, 0.01);
        let piece = (1.0 - smoothstep(radius - aa, radius + aa, lumpy)) * step(h2.y, 0.6 * strewn);
        // (where the pieces shrink under a pixel, their share of the floor)
        let rubble = mix(0.02 * strewn, piece, close) * 0.75;
        // (clean coral sand: its drifts gentle, little weed and rubble on it; "make the lagoon
        // more blue, i dont like those kinda muddy sandy patch")
        var sand_floor = pbr_input.material.base_color.rgb * (0.9 + 0.2 * drift);
        sand_floor = mix(sand_floor, sand_floor * vec3<f32>(0.62, 0.72, 0.62), weed * 0.22);
        // (coral rubble, pale grey, each piece its own shade)
        let rubble_colour = vec3<f32>(0.2, 0.2, 0.18) * (0.7 + 0.6 * h.y);
        sand_floor = mix(sand_floor, rubble_colour, rubble * 0.35);
        // Coral: heads and patches of three sizes, each with its edge. The map says only how
        // thickly they stand, on cells of some twenty metres (drawn as it is, every one was a
        // blurred black smudge)
        let much = 1.0 - saturate(sand_share);
        let sway = (vec2<f32>(value_noise(pm / 3.7 + 51.0), value_noise(pm / 3.7 + 83.0)) - 0.5) * 3.2;
        let wide = coral_heads(q * 0.5 + sway, 13.0);
        let some = coral_heads(r * pm + sway * 0.8, 5.2);
        let few = crowns(pm + sway * 0.4 + 17.0, 1.9);
        let w_some = 1.0 - smoothstep(1.6, 4.6, size);
        let w_few = 1.0 - smoothstep(0.6, 1.7, size);
        // (and in fields and runs, sand between: they stand where the lagoon's currents and floor
        // let them, thick in one place, none for a hundred metres in the next)
        let fields = value_noise(pm / 230.0 + 4.0) * 0.6 + value_noise(r * pm / 75.0 + 8.0) * 0.4;
        let stands = 0.5 * wide.z + 0.3 * mix(0.45, some.z, w_some) + 0.2 * mix(0.6, few.z, w_few) + (fields - 0.42) * 0.85
            + (value_noise(pm / 27.0 + 7.0) - 0.5) * 0.4 + (mix(0.5, value_noise(pm / 1.1 + 3.0), w_few) - 0.5) * 0.16;
        let line = mix(0.98, 0.14, pow(much, 0.8));
        let soft = 0.025 + 0.05 * saturate(size / 2.0);
        let living = smoothstep(line - soft, line + soft, stands) * step(0.02, much);
        // (brown, ochre and olive, some in a dusky violet; their tops lit, their feet dark)
        let kind = value_noise(pm / 8.0 + 61.0) * 0.6 + value_noise(pm / 2.7 + 33.0) * 0.4;
        // (grey and soft ochre more than brown: from above, through the water, heads in a lagoon
        // read as darker blue, not as mud)
        var coral = mix(vec3<f32>(0.095, 0.092, 0.075), vec3<f32>(0.19, 0.17, 0.12), smoothstep(0.3, 0.62, kind));
        coral = mix(coral, vec3<f32>(0.11, 0.10, 0.11), smoothstep(0.66, 0.8, value_noise(pm / 5.3 + 91.0)) * 0.7);
        let top = saturate((stands - line) / 0.35);
        coral *= (0.5 + 0.75 * top) * (0.62 + 0.76 * mix(0.5, value_noise(pm / 0.55 + 29.0), close));
        // (the outer slope's rock, going down into the blue, as the map has it)
@if(VERTEX_COLORS) {
        coral = mix(in.color.rgb, coral, smoothstep(-26.0, -13.0, in.world_position.y));
}
        let floor_colour = mix(sand_floor, coral, living);
        let rounded = (clamp(wide.xy, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.3 + clamp(some.xy, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.45 * w_some + clamp(few.xy, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.4 * w_few) * living * sea_floor;
        pbr_input.N = normalize(pbr_input.N + vec3<f32>(rounded.x, 0.0, rounded.y));
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, floor_colour, sea_floor), 1.0);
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

    // ---- What covers the land (`land_cover`): all of it but sand, sediment and, past the last
    // real trees, the forest drawn above ----
    let dp_x = dpdx(in.world_position.xyz);
    let dp_y = dpdy(in.world_position.xyz);
    var plants = 0.0;
    var cover_here: LandCover;
    let land = (1.0 - saturate(sand_share * 3.0)) * (1.0 - saturate(mud_share * 3.0)) * (1.0 - present) * smoothstep(0.4, 1.4, in.world_position.y);
    if land > 0.005 {
        let on_map = in.world_position.xyz + vec3<f32>(map_origin.x, 0.0, map_origin.y);
        // (as the shrubs and ferns that stand on it go one by one, `SMALL_IN`, it is drawn as them. It waited
        // until 950 m, where the last had gone: in between lay the dark ground of a thicket with none on it, and
        // the trees of a steep slope stood over black)
        cover_here = land_cover(on_map, dp_x, dp_y, pbr_input.world_normal, pbr_input.V, density * (1.0 - floor_w), saturate((distance - 560.0) / 380.0));
        // (the litter drawn near by under the trees stays)
        let litter = floor_w * (1.0 - cover_here.bare);
        let rock = land * (1.0 - litter);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, cover_here.rock, rock), 1.0);
        pbr_input.N = normalize(mix(pbr_input.N, cover_here.rock_normal, rock * step(0.001, cover_here.bare)));
        pbr_input.diffuse_occlusion *= mix(1.0, cover_here.rock_open, rock * step(0.001, cover_here.bare));
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.82, rock);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.35), rock);
        plants = rock * (1.0 - cover_here.bare);
    }

    // Under the sea, no glint: the water lies against the bed, so wet sand and silt are matte
    // there (the sea's own surface reflects). Glossy, they mirrored the low sun, and the water
    // showed that glint as a glowing green patch off the beach
    // (by the height; by the water itself where it draws back below that and leaves the sand shining)
    let submerged = mix(1.0 - smoothstep(-0.4, 0.05, in.world_position.y), under_it / max(by_the_sea, 1e-3), by_the_sea);
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.95, submerged);
    pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.0), submerged);
    // And it is lit as a bed under water: the sun's beam bent down by the surface (41 degrees above
    // the horizon at the least, however low the sun), so that a slope gets little more or less of it
    // than the flat. Given here as what a flat bed would have in the air, times the slope's share of
    // the beam: the water's shader (`underwater_lighting` in `bevy_fft`) takes a flat bed's light down
    // to what is left of it at its depth. (It made up for the slope itself, by the normals it found in
    // the depth buffer, which are those of single triangles: under a low sun each coral head of a
    // lagoon seen from the air was a cluster of bright and dark facets)
    if submerged > 0.0 {
        let to_sun = lights.directional_lights[0].direction_to_light;
        let beam = -refract(-to_sun, vec3<f32>(0.0, 1.0, 0.0), 1.0 / 1.333);
        let share = clamp(dot(pbr_input.N, beam) / max(beam.y, 0.5), 0.0, 1.6);
        pbr_input.directional_shadow_factor *= mix(1.0, share, submerged);
        pbr_input.diffuse_occlusion *= mix(1.0, 0.5 + 0.5 * pbr_input.N.y, submerged);
        pbr_input.N = normalize(mix(pbr_input.N, vec3<f32>(0.0, 1.0, 0.0), submerged));
    }

    // The sun's shadow falls on the sun's light; the sky's light comes with the share of the sky
    // a point sees, and what the sunlit land round it sends back. (Both went through the albedo
    // once, for want of a hook for a baked shadow, and the shade lost three quarters of the sky's
    // light with the sun's: a twentieth as light as the sun beside it, where it is a fifth)
    let bounce = textureSample(bounce_map, bake_sampler, bake_uv).rgb * BOUNCE_LIGHT;
    pbr_input.directional_shadow_factor *= sun_seen;
    let canopy_seen = canopy_shade(in.world_position.xyz + vec3<f32>(globals.origin.x, 0.0, globals.origin.y), length(in.world_position.xyz - view.world_position.xyz), canopy_shades, relief_sampler);
    pbr_input.directional_shadow_far = canopy_seen;
    // (what the far forest is drawn as stands as high as its crowns, and is open to the sky as they are)
    let voxels = voxel_light(in.world_position.xyz + vec3<f32>(globals.origin.x, 0.8 + 14.0 * present, globals.origin.y), pbr_input.N, voxel_ground, voxel_sunlit, voxel_sky, relief_sampler);
    let own_open = pbr_input.diffuse_occlusion;
    pbr_input.diffuse_occlusion *= mix(vec3<f32>(sky_seen) + bounce, vec3<f32>(voxels.sky), voxels.weight);
    pbr_input.specular_occlusion *= sky_seen * mix(1.0, saturate(voxels.sky * 1.25), voxels.weight);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if plants + present < 0.995 {
        out.color = apply_pbr_lighting(pbr_input);
        out.color += vec4<f32>(sent_by_the_sunlit(in.world_position.xyz, pbr_input.material.base_color.rgb, own_open, voxels), 0.0);
    }
    // (leaves by the light of leaves, as the trees': `leaf_light`)
    if present > 0.005 {
        let up = normalize(pbr_input.world_normal + vec3<f32>(0.0, 0.8, 0.0));
        let gets_sun = sun_seen * sunlit_crowns(pbr_input.V, lights.directional_lights[0].direction_to_light) * smoothstep(0.02, 0.3, forest.open);
        let lit = leaf_light(in.position, in.world_position, pbr_input.world_normal, forest.leaf_normal, up, forest.leaf, forest.open, gets_sun, vec3<f32>(sky_seen) + bounce, vec2<f32>(1.0, 1.0), voxels);
        // (what is bare of forest here is drawn by what follows: `land`)
        out.color = vec4<f32>(mix(out.color.rgb, lit, present), 1.0);
    }
    if plants > 0.005 {
        let n = cover_here.leaf_normal;
        let up = normalize(pbr_input.world_normal + vec3<f32>(0.0, 0.8, 0.0));
        // (whether the sun gets there past what stands on it the shadow maps know. Taken from this as well, the
        // floor of every gap in the forest and every wall too steep for shrubs was black)
        let gets_sun = sun_seen * smoothstep(0.08, 0.55, cover_here.open);
        let open = cover_here.open * mix(cover_here.under, 1.0, voxels.weight);
        let lit = leaf_light(in.position, in.world_position, pbr_input.world_normal, n, up, cover_here.leaf, open, gets_sun, vec3<f32>(sky_seen) + bounce, canopy_seen, voxels);
        out.color = vec4<f32>(mix(out.color.rgb, lit, plants / max(1.0 - present, plants)), 1.0);
    }
    // No infinity or NaN past this point: one spreads through the frame's full-screen passes
    // and blacks it out
    out.color = vec4<f32>(select(min(out.color.rgb, vec3<f32>(4000.0)), vec3<f32>(0.0), out.color.rgb != out.color.rgb), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
