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
    let uv_a = on_plane(p, b.major) / tile;
    let uv_b = on_plane(p, b.median) / tile + vec2<f32>(0.37, 0.61);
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

// ---- The land's relief and light around the camera (`relief.rs`): the terrain's and the trees'
// shaders hold the same code ----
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

fn relief_at(map: vec2<f32>) -> Relief {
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
    // (each level's depth in the shadow first: mixed as depths, two edges gave a third)
    out.sun = (smoothstep(0.5, -0.5, a.b) * wa + smoothstep(0.5, -0.5, b.b) * wb) / total;
    out.sky = (a.a * wa + b.a * wb) / total;
    return out;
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
    // (and from the traced relief where it reaches, every gully of a few metres lit and shaded on
    // its own: from where the mesh's triangles get wider than that)
    let relief = relief_at(in.world_position.xz + globals.origin);
    let coarse = mix(pbr_input.world_normal, baked_normal, far);
    pbr_input.world_normal = normalize(mix(coarse, relief.normal, relief.weight * smoothstep(160.0, 450.0, distance)));
    pbr_input.N = pbr_input.world_normal;
    // Past the shadow maps (450 m), where the forest is drawn, the bake that counts the
    // neighbouring crowns too (the bounce bake's alpha), as the shadow maps do nearer
    // (and from 30 to 140 m, as the trees do: see `trade_wind_tree.wesl`)
    let crowns_sun = textureSample(bounce_map, bake_sampler, bake_uv).a;
    let crown_shade = saturate(crowns_sun / max(baked.z, 0.02));
    // (the bake knows where the forest is: on bare ground its share is 1)
    let sun_seen = mix(baked.z, relief.sun, relief.weight) * mix(1.0, crown_shade, smoothstep(30.0, 140.0, distance));
    let sky_seen = mix(1.0, mix(baked.w, relief.sky, relief.weight), 0.85);
    // How much forest there is here, from the canopy's height above the ground (cover times
    // `CANOPY_HEIGHT`, 24 m, times its bumps, about 0.78): the stand-in for crowns only as
    // dense as the trees planted (sparse at the forest's edge, where light gets in), not full
    // wherever the canopy rose half a metre (a dark band of fake forest along every edge)
    // (up the mountain the forest is lower, a full canopy there is lower: see `stature`)
    let tall = stature(in.world_position.y);
    let cover = saturate(canopy / (24.0 * 0.78 * max(tall, 0.15)));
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
        // (the cloud forest's dwarf trees have smaller crowns)
        let crown_size = mix(0.5, 1.0, smoothstep(0.2, 0.8, tall));
        let tiny = crowns(p2 + vec2<f32>(3.1, 7.9), 4.6 * crown_size);
        let small = crowns(p2, 10.0 * crown_size);
        let large = crowns(p2 + vec2<f32>(37.0, 11.0), 28.0 * crown_size);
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
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(1.0), FOREST_GRADE, present), 1.0);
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
        // The cloud forest: mossy, darker, an olive and grey-green cast (moss and lichen on
        // every branch, tree ferns between the dwarf trees)
        let cloud_forest = 1.0 - smoothstep(0.3, 0.75, tall);
        tint = mix(tint, tint * vec3<f32>(0.82, 0.86, 0.8), cloud_forest);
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

    // Beach sand. A photographed fine sand at its real size (2 m a tile, a millimetre a texel:
    // its grains are grains from where the bird rests) and again larger and turned, so it does
    // not visibly tile; brought to the colour of the beach it is on. Its relief is the soft
    // dimpling of dry sand, in the normal. Over it, grain by grain:
    // tone (shell, coral, a few of basalt), a tilt that roughens the light, and facets that
    // catch the sun, the glitter of a beach; grains sized to the pixel, so the glitter holds
    // with distance instead of turning to noise. Wet at the waterline, dark and glossy, the
    // edge moving with the swash. And what the bird leaves in it (`sand_marks`).
    // (the fine patch adds 4 to it, to tell itself apart; shares run from -1 to 1)
    let share = select(in.uv_b.y, in.uv_b.y - 4.0, in.uv_b.y > 2.5);
    let sand_share = max(share, 0.0);
    // (a lake delta's mud is carried as a negative share)
    let mud_share = max(-share, 0.0);
    // (the sea floor: from just under the water's edge down)
    let sea_floor = 1.0 - smoothstep(-0.9, -0.15, in.world_position.y);
    var sand_w = 0.0;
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
        let soaked = 1.0 - smoothstep(sw.w - 0.01, sw.w + 0.07, height + (value_noise(p / 1.3) - 0.5) * 0.06);
        let wet = max(soaked, 0.45 * (1.0 - smoothstep(0.5, 1.7, height)));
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
        let fine = (1.0 - smoothstep(0.004, 0.03, px)) * (1.0 - soaked);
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
            let walls = min(foam_cells(bent * 4.0, globals.time * 0.6, 256.0), foam_cells(bent * 12.0, globals.time, 768.0) * 1.7);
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
        let near_swash = 1.0 - smoothstep(250.0, 650.0, distance);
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
        let drained = mix(0.22, 0.42, smoothstep(0.3, 1.0, sw.z));
        var rough = mix(mix(max(arm.g, 0.85), drained, soaked * 0.9 + wet * 0.1), 0.22, facet);
        rough = mix(mix(rough, 0.07, sheet), 0.75, froth);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, rough, w);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(mix(0.35, 0.9, facet)), w);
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
        var sand_floor = pbr_input.material.base_color.rgb * (0.8 + 0.4 * drift);
        sand_floor = mix(sand_floor, sand_floor * vec3<f32>(0.5, 0.55, 0.34), weed * 0.65);
        // (coral rubble, grey-brown, each piece its own shade; not black)
        let rubble_colour = vec3<f32>(0.1, 0.09, 0.07) * (0.6 + 0.8 * h.y);
        sand_floor = mix(sand_floor, rubble_colour, rubble * 0.9);
        var coral = pbr_input.material.base_color.rgb;
@if(VERTEX_COLORS) {
        coral = in.color.rgb;
}
        let lumps = value_noise(r * q / 2.3 + 23.0) * 0.6 + mix(0.5, value_noise(q / 0.8 + 29.0), close) * 0.4;
        coral *= 0.55 + 0.9 * mix(0.5, lumps, mix(0.6, 1.0, close));
        let floor_colour = mix(coral, sand_floor, sand_w);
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

    // The high crests above the tree line (`Dem::summit`): open ground in the wind and the
    // cloud. Moss and low fern in patches of several greens, yellowing grass on the drier
    // spurs, and the island's dark basalt breaking through wherever the ground steepens or
    // the soil thins; up close the river stones' photograph, darkened, is the rock's face.
    // (the position's screen derivatives for the mountains' textures, taken here, where every
    // pixel of the quad still runs)
    let dp_x = dpdx(in.world_position.xyz);
    let dp_y = dpdy(in.world_position.xyz);
    let open = (1.0 - smoothstep(0.0, 1.5, canopy)) * (1.0 - saturate(sand_share * 3.0)) * (1.0 - saturate(mud_share * 3.0))
        * smoothstep(450.0, 700.0, in.world_position.y);
    if open > 0.01 {
        let pm = in.world_position.xz + map_origin.xy;
        let p = in.world_position.xz;
        let size = length(fwidth(in.world_position.xyz));
        let near_o = 1.0 - smoothstep(0.5, 3.0, size);
        let mid_o = 1.0 - smoothstep(3.0, 12.0, size);
        let n1 = value_noise(pm / 37.0);
        let n2 = value_noise(pm / 9.0 + 3.0);
        let n3 = value_noise(pm / 2.1 + 7.0);
        let n4 = value_noise(pm / 95.0 + 21.0);
        let tone = 0.72 + 0.56 * (n1 * 0.4 + mix(0.5, n2, mid_o) * 0.35 + mix(0.5, n3, near_o) * 0.25);
        // A closed mat of plants, as Tahiti's and Moorea's crests are on photographs: dark
        // shrubs (dwarf Metrosideros, Vaccinium), the uluhe fern's yellow-green in sweeps over
        // the gentler slopes, the rosettes of 'ie'ie and sedge; olive sedge and grass on the
        // highest tops (`plant_cover`, `scrub_species`)
        let sweeps = smoothstep(0.55, 0.75, n4 * 0.55 + n1 * 0.3 + mix(0.5, n2, mid_o) * 0.15);
        let bias = sweeps * 0.45 - 0.1;
        let pm3 = vec3<f32>(pm.x, in.world_position.y, pm.y);
        let cover = plant_cover(pm3, dp_x, dp_y, pbr_input.world_normal, scrub_mean(bias));
        var ground = cover.colour.rgb;
        ground = mix(ground, vec3<f32>(0.085, 0.085, 0.04) * (0.7 + 0.6 * n2), smoothstep(0.62, 0.8, n1 * 0.5 + n4 * 0.5) * smoothstep(1700.0, 2000.0, in.world_position.y) * 0.6);
        ground *= 0.85 + 0.3 * n1;
        let slope_o = 1.0 - pbr_input.world_normal.y;
        // Basalt through it: in outcrops tens of metres across where the ground steepens,
        // more of it the higher (the summits' teeth are rock), not in specks
        let outcrop = value_noise(pm / 16.0 + 11.0) * 0.65 + value_noise(pm / 5.0 + 4.0) * 0.25 + mix(0.5, value_noise(pm / 1.7), near_o) * 0.1;
        // (a slope of 40 degrees still carries the carpet; past 55 the rock shows through in
        // patches, past 65 most of it is rock; the summits' teeth have more)
        let rocky = smoothstep(0.62, 0.74, outcrop * 0.6 + smoothstep(0.25, 0.55, slope_o) * 0.62 + 0.22 * smoothstep(1750.0, 2150.0, in.world_position.y));
        // (dark basalt with a film of moss; high up, grey and crusted with lichen, as on the
        // crests' photographs)
        let rock_c = rock_cover(pm3, dp_x, dp_y, pbr_input.world_normal, vec3<f32>(0.045, 0.047, 0.042) * (0.8 + 0.4 * n2),
            smoothstep(900.0, 1500.0, in.world_position.y) * smoothstep(0.45, 0.7, value_noise(pm / 19.0 + 3.0)) * 0.6);
        let rock_share = height_blend(rocky, rock_c.colour.a, cover.colour.a);
        let rock = rock_c.colour.rgb;
        // (moss in the rock's hollows)
        ground = mix(ground, rock, rock_share);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, ground, open), 1.0);
        let N_o = pbr_input.world_normal;
        let T_o = normalize(vec3<f32>(1.0, 0.0, 0.0) - N_o * N_o.x);
        let B_o = cross(T_o, N_o);
        let tilt_o = mix(cover.tilt, rock_c.tilt, rock_share);
        pbr_input.N = normalize(pbr_input.N + tilt_o.xyz * open);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, tilt_o.w, open));
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.92, open);
        // (a mat of leaves is a volume: what the eye sees of it is mostly leaves in their own
        // shade, even where single plants are below a pixel)
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, 0.8, open * (1.0 - rock_share)));
        pbr_input.specular_occlusion *= mix(1.0, 0.4, open * (1.0 - rock_share));
    }

    // Bare rock on the sheerest faces: grey scars where the cliff sheds its forest, streaked
    // down the fall line, in patches (as on the walls around Lake Vaihiria)
    let face = 1.0 - pbr_input.world_normal.y;
    let scar_patch = value_noise((in.world_position.xz + map_origin.xy) / 45.0 + vec2<f32>(4.0, 9.0));
    // (rare: the photographs show forest on all but a few of the sheerest faces)
    let scar = smoothstep(0.62, 0.75, face) * smoothstep(0.78, 0.86, scar_patch) * 0.8;
    if scar > 0.0 {
        let streak = value_noise(vec2<f32>(dot(in.world_position.xz + map_origin.xy, vec2<f32>(0.7, 0.7)) / 3.0, in.world_position.y / 25.0));
        // (the photographed rock, a dark weathered basalt, streaked: flat and pale, the scars
        // read as patches of paint on the walls)
        let pm_s = vec3<f32>(in.world_position.x + map_origin.x, in.world_position.y, in.world_position.z + map_origin.y);
        let scar_rock = rock_cover(pm_s, dp_x, dp_y, pbr_input.world_normal, vec3<f32>(0.052, 0.052, 0.047) * (0.7 + 0.5 * streak), 0.0);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, scar_rock.colour.rgb, scar), 1.0);
        pbr_input.N = normalize(mix(pbr_input.N, normalize(pbr_input.world_normal + scar_rock.tilt.xyz), scar));
    }

    // Cliffs: these islands are stacks of lava flows, and a sheer face shows them: layers a
    // few metres thick, each its own shade of dark basalt, a shadowed seam between them,
    // cracked into columns; ferns and moss on every ledge and seep, so most of a face is
    // green and only its steepest runs are bare. (Without this a wall was one flat tone.)
    // (high up, where the soil is thin and the wind strips it, the layers show on gentler
    // faces: from 45 degrees on the summits, from 55 below)
    let cliff_from = mix(0.42, 0.3, smoothstep(1300.0, 1900.0, in.world_position.y));
    let cliff = smoothstep(cliff_from, cliff_from + 0.26, face) * (1.0 - present) * (1.0 - sand_share) * smoothstep(0.3, 2.0, in.world_position.y);
    if cliff > 0.0 {
        let pm = in.world_position.xz + map_origin.xy;
        let h = in.world_position.y;
        let size = length(fwidth(in.world_position.xyz));
        // (detail smaller than a few pixels fades to its mean, or it shimmers)
        // (the layers fade sooner than other detail: from a kilometre their even bands read
        // as a contour map's lines)
        let near_w = 1.0 - smoothstep(0.5, 2.2, size);
        let mid_w = 1.0 - smoothstep(6.0, 20.0, size);
        let bare_up_l = smoothstep(1500.0, 1900.0, h);
        let along = dot(pm, vec2<f32>(0.71, 0.71));
        let across = dot(pm, vec2<f32>(-0.71, 0.71));
        // (flows that thicken, thin and dip: no level line across a whole face)
        let waver = value_noise(pm / 55.0) * 7.0 + value_noise(pm / 140.0 + 3.0) * 16.0 + value_noise(pm / 8.0) * 1.1;
        // (flows of uneven thickness: no two layers alike)
        let layer = (h + waver) / 6.5 + value_noise(vec2<f32>(h / 21.0, 1.7)) * 1.8
            // (on the summits' cones, broken and slanting: level all round, they made rings)
            + bare_up_l * (value_noise(pm / 23.0 + 8.0) * 2.5 + dot(pm, vec2<f32>(0.03, 0.017)));
        let tone = hash2(vec2<f32>(floor(layer), 3.0)).x;
        let f = fract(layer);
        let seam = smoothstep(0.0, 0.14, f) * (1.0 - smoothstep(0.86, 1.0, f));
        let joints = value_noise(vec2<f32>(along / 1.3, h / 30.0)) * 0.5 + value_noise(vec2<f32>(across / 1.3, h / 30.0)) * 0.5;
        let grain = value_noise(pm / 0.9 + h) * 0.5 + 0.5 * value_noise(vec2<f32>(along, h) / 3.5);
        let layered = near_w * (1.0 - 0.8 * bare_up_l);
        // (dark basalt under a film of algae and lichen: a little green in its grey)
        var rock = vec3<f32>(0.05, 0.052, 0.046)
            * mix(0.9, 0.7 + 0.5 * tone, layered)
            * mix(0.9, 0.62 + 0.38 * seam, layered)
            * mix(1.0, 0.75 + 0.5 * joints, near_w)
            * mix(1.0, 0.8 + 0.4 * grain, near_w);
        // Wet streaks down the fall line, dark, where water seeps
        let seep = smoothstep(0.62, 0.8, value_noise(vec2<f32>(along / 7.0, across / 7.0)) * 0.7 + value_noise(vec2<f32>(along / 2.2, h / 60.0)) * 0.3);
        rock *= mix(1.0, 0.6, seep * mid_w);
        // Green: on the ledges (the top of each layer), in patches, and wherever the face eases
        let ledge = smoothstep(0.7, 0.95, f) * near_w;
        // (along the layers more than down them: growth follows the ledges)
        // (each fine term fading to its mean where a pixel grows past it: read from a
        // kilometre and more, they drew a woven hatch over every green wall)
        let patches = value_noise(pm / 16.0 + vec2<f32>(5.0, 1.0)) * 0.5 + mix(0.5, value_noise(vec2<f32>(along / 11.0, h / 4.0)), near_w) * 0.5;
        // (high up, on the summits, a little more of it bare: thin soil, wind, cloud-soaked
        // rock that sheds its moss in falls. Only a little: on photographs Tahiti's walls are
        // green to their crests, moss, fern and shrub on faces of 60 and 70 degrees, and the
        // rock shows in runs down the sheerest of them and on the teeth; bare from 45
        // degrees, the summits' cones were grey-mauve sugar loaves)
        let bare_up = smoothstep(1500.0, 2100.0, h);
        // (runs of bare rock down the fall line, a few metres wide, tens long, where the face
        // is sheerest: chutes the falls and slides keep clean)
        let chute = smoothstep(0.62, 0.84, value_noise(vec2<f32>(along / 9.0, h / 110.0)) * 0.75 + mix(0.5, value_noise(vec2<f32>(along / 3.1, h / 40.0)), near_w) * 0.25)
            * smoothstep(0.55, 0.78, face);
        let green = saturate(smoothstep(0.3, 0.55, patches + (0.86 - face) * 1.6 - 0.12 * bare_up - chute * 0.7) + ledge * mix(0.7, 0.5, bare_up) + seep * 0.3);
        // (the same mat of plants as on the open tops, a little darker and mossier on the walls)
        let sweep = smoothstep(0.5, 0.75, value_noise(pm / 70.0 + 13.0) * 0.6 + value_noise(pm / 23.0 + 5.0) * 0.4);
        let pm3_c = vec3<f32>(pm.x, h, pm.y);
        let cover_c = plant_cover(pm3_c, dp_x, dp_y, pbr_input.world_normal, scrub_mean(sweep * 0.4 - 0.2));
        // (its lava layers' shades, read through the photographed rock; high up, grey and
        // crusted with lichen, as on the crests' photographs)
        let rock_cc = rock_cover(pm3_c, dp_x, dp_y, pbr_input.world_normal, rock / 0.85,
            smoothstep(800.0, 1400.0, h) * smoothstep(0.45, 0.7, value_noise(pm / 17.0 + 9.0)) * 0.5);
        let bare_c = height_blend(1.0 - green, rock_cc.colour.a, cover_c.colour.a);
        // (the walls' plants as dark as the forest beside them: lit as an open slope, with no
        // canopy's shade, they stood out as pale lime panels on every mountain)
        var face_colour = mix(cover_c.colour.rgb * 0.6, rock_cc.colour.rgb, bare_c);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, 0.75, cliff * (1.0 - bare_c)));
        // Fluting: ribs and chutes down every wall, tens of metres apart, as rain carves the
        // walls of every steep volcanic island; their lit and shaded sides, and the dark of the
        // chutes, where the mesh is too coarse to hold them (without them, from a kilometre or
        // two, a wall was a flat plane of green). Wavy, never ruled; each size fading where it
        // shrinks under four pixels
        let n_w = pbr_input.world_normal;
        let across_w = normalize(vec2<f32>(-n_w.z, n_w.x) + vec2<f32>(1e-4, 0.0));
        let u_w = dot(pm, across_w);
        let wall_w = smoothstep(0.42, 0.68, face);
        let wobble = value_noise(vec2<f32>(u_w / 90.0, h / 300.0)) * 5.0 + value_noise(vec2<f32>(u_w / 31.0 + 4.0, h / 120.0)) * 1.6;
        let ribs_a = 6.2832 * u_w / 46.0 + wobble;
        let ribs_b = 6.2832 * u_w / 17.0 + wobble * 1.7 + 1.3;
        let w_a = (1.0 - smoothstep(6.0, 14.0, size)) * wall_w;
        let w_b = (1.0 - smoothstep(2.5, 5.0, size)) * wall_w;
        // (the sides' slope across the wall, and the chutes' darkness at the troughs)
        let tilt_f = cos(ribs_a) * 0.45 * w_a + cos(ribs_b) * 0.3 * w_b;
        let chutes = mix(1.0, 0.62 + 0.38 * smoothstep(-0.9, 0.3, sin(ribs_a)), w_a) * mix(1.0, 0.78 + 0.22 * smoothstep(-0.9, 0.3, sin(ribs_b)), w_b);
        face_colour *= chutes;
        pbr_input.N = normalize(pbr_input.N + vec3<f32>(across_w.x, 0.0, across_w.y) * tilt_f * cliff);
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, face_colour, cliff), 1.0);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, mix(0.86, 0.95, green), cliff);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.2), cliff);
        // Each layer's face leans out a little under its ledge: a tilt in the normal (on the
        // bare rock only: over the ferns the layers' seams drew a net over every green slope)
        // (and not on the summits' cones, where level layers ringed each one like a beehive)
        let tilt_c = mix(cover_c.tilt, rock_cc.tilt, bare_c);
        pbr_input.N = normalize(pbr_input.N + tilt_c.xyz * cliff);
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, tilt_c.w, cliff));
        let bare = near_w * cliff * (1.0 - green) * (1.0 - 0.85 * bare_up_l);
        pbr_input.N = normalize(pbr_input.N + vec3<f32>(0.0, (0.5 - f) * 0.25 * bare, 0.0));
        pbr_input.diffuse_occlusion *= vec3<f32>(mix(1.0, 0.6 + 0.4 * seam, bare));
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
