// Volumetric cumulus for the Trade Wind bench (`meshlet_forest`).
//
// Drawn on a downward-facing plane at the cloud base, which follows the camera. Each fragment
// marches its view ray through the slab of cloud above the plane. Where the clouds are comes
// from a texture of the sky seen from above (separate round cumulus of many sizes, optionally
// gathered into rows downwind); a height profile gives each a flat base and a top as high as the
// cloud is wide; and a cube of billow noise pushes that surface in and out in round bulges of
// several sizes, the cauliflower. A short march towards the sun gives each sample its light, so
// the bulges and the cloud bodies shadow themselves, bases go grey and the edges facing the sun
// glow. The clouds are fixed in the world and drift with the wind; only the plane moves.

import bevy_pbr::render::{
    mesh_view_bindings as view_bindings,
    mesh_view_bindings::{globals, view, lights},
    forward_io::VertexOutput,
};
import bevy_pbr::atmosphere::bruneton_functions::transmittance_lut_r_mu_to_uv;
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

/// x: coverage threshold (0 overcast, 1 clear), y: edge softness, zw: wind in m/s.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: vec4<f32>;
/// w: brightness scale on the sunlight (xyz unused: the sun comes from the scene's light).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> sun: vec4<f32>;
/// x: base altitude, y: thickness in metres, z: view-ray steps (under 1: no cumulus here, the
/// high layers alone: `trade_wind_cumulus.wesl` draws them), w: longest march in metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> slab: vec4<f32>;
/// xy: map coordinates (x, z) of the render origin. The clouds are fixed to the map, and what
/// is drawn sits near a moving origin (`origin.rs`): positions here are map coordinates.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> origin: vec4<f32>;

/// xy: the direction the cloud streets run along (zero: along the wind), z: how strongly the
/// clouds gather into rows (0 to 1), w: metres from one row to the next.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> streets: vec4<f32>;
/// The cumulus field seen from above, repeating every `FIELD_TILE` metres. r: how much cloud
/// wants to be here (cut by the coverage threshold), g: turrets, b: slow noise.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var field_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var field_sampler: sampler;
/// Billow noise, repeating every `DETAIL_TILE` metres. r: round bulges of three sizes,
/// g: smooth noise, b: finer bulges, a: the finest.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var detail_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var detail_sampler: sampler;
/// One row of cumulus laid along a line by the journey: x, z where it begins, z, w where it
/// ends, map coordinates (all zero: none).
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var<uniform> row: vec4<f32>;
/// The high clouds' patterns (`docs/trade_wind/grow_sky.py`): altocumulus, `DECK_TILE` metres a
/// repeat, and cirrus, `CIRRUS_TILE`; each a field with its values evenly spread over 0 to 1.
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var high_clouds: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var high_sampler: sampler;

/// How much the journey's row raises the field at `q` (map coordinates less the drift): a band
/// two hundred metres wide along the line, fixed to the map (it marks lift there).
fn row_boost(q: vec2<f32>) -> f32 {
    let v = row.zw - row.xy;
    let length2 = dot(v, v);
    if length2 < 1.0 {
        return 0.0;
    }
    let p = q + vec2<f32>(params.z, params.w) * globals.time - row.xy;
    let t = dot(p, v) / length2;
    let off = length(p - v * clamp(t, 0.0, 1.0));
    return exp(-off * off / (170.0 * 170.0)) * smoothstep(-0.03, 0.02, t) * (1.0 - smoothstep(0.98, 1.03, t));
}

const FIELD_TILE: f32 = 65536.0;
const DETAIL_TILE: f32 = 520.0;
/// Extinction per metre of the densest cloud along the view ray: high, real cumulus is opaque
/// within a few tens of metres, which is what gives it a surface.
const SIGMA: f32 = 0.035;
/// And towards the sun: lower, so that shade deepens over the size of a billow or a cloud
/// rather than at once (light scattered many times travels much further than a direct ray).
const SIGMA_LIGHT: f32 = 0.028;
/// How far the billows push the surface in and out, in slab heights, at the base and aloft.
const BILLOW_BASE: f32 = 0.06;
const BILLOW_ALOFT: f32 = 0.55;
/// The most of that which is outwards.
const BILLOW_OUT: f32 = 0.3;
/// How far the smooth noise moves a cloud's outline, in edge softnesses.
const RAGGED: f32 = 0.9;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(127.1, 311.7));
    return fract(sin(dot(q, vec2<f32>(12.9898, 78.233)) + q.x * q.y) * 43758.5453);
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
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

fn value_noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let x00 = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let x10 = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let x01 = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let x11 = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

/// Cloud masses seen from above, 0 to 1. Low frequency, so cheap enough for every sample.
fn shape(xz: vec2<f32>) -> f32 {
    var p = xz / 3200.0;
    var sum = 0.0;
    var amplitude = 0.5;
    let rotation = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    for (var octave = 0; octave < 4; octave++) {
        sum += amplitude * value_noise(p);
        p = rotation * p * 2.03 + vec2<f32>(17.3, 9.1);
        amplitude *= 0.5;
    }
    return sum / 0.9375;
}

/// The cloud standing over a point of the map (`q`: map coordinates less the drift): x: how
/// far the field beats the coverage threshold, in edge softnesses (0 and below: no cloud),
/// y: turrets, 0 to 1. `rows`: across the cloud streets, times 2 pi over their spacing, and
/// their strength.
fn cumulus_column(q: vec2<f32>, rows: vec3<f32>) -> vec2<f32> {
    let f = textureSampleLevel(field_texture, field_sampler, q / FIELD_TILE, 0.0);
    // Streets: the field raised along lines downwind and lowered between them, so the clouds
    // of a row survive the threshold and those between rows do not. The lines wander
    let wave = sin(dot(q, rows.xy) + (f.b - 0.5) * 20.0);
    // (the journey's row: the field raised along it, and the clouds kept small, so it is a line
    // of separate small cumulus and not a wall)
    let boost = row_boost(q);
    let field = mix(f.r, params.x + params.y * (1.35 * smoothstep(0.22, 0.68, f.r) - 0.2), boost);
    return vec2<f32>((field + wave * rows.z * (1.0 - boost) - params.x) / params.y, mix(f.g, f.g * 0.6, boost));
}

/// How far inside the smooth body of that cloud the height `h` (0 base to 1 top of the slab)
/// is, in slab heights; negative outside.
fn cumulus_body(c: vec2<f32>, h: f32) -> f32 {
    // A flat base, at one level for every cloud
    return min(cumulus_top(c) - h, h * 2.5);
}

/// The height of the smooth top of that cloud, in slab heights.
fn cumulus_top(c: vec2<f32>) -> f32 {
    // The sides rise straight from the cloud's edge and round over into the top, like a heap
    // of balls rather than a cone; and a wide cloud is a tall one, a small one stays low (all
    // at one height, the small ones stood in the sky like fins). Turrets, each a dome with
    // creases between it and the next, vary the height across it
    let turret = 1.0 - (1.0 - c.y) * (1.0 - c.y);
    return sqrt(saturate(c.x / 2.5)) * (0.35 + 0.65 * turret);
}

fn billow_reach(h: f32) -> f32 {
    return mix(BILLOW_BASE, BILLOW_ALOFT, smoothstep(0.0, 0.45, h));
}

/// The most the body can be inside a cloud at `h` once the noise has had its say: at or below
/// zero, there is no cloud here and the noise need not be looked up.
fn cumulus_reach(c: vec2<f32>, h: f32) -> f32 {
    return cumulus_body(vec2<f32>(c.x + RAGGED * 0.35, c.y), h) + billow_reach(h) * BILLOW_OUT;
}

/// x: density 0 to 1 of the cloud of column `c` at `q` (a point less the drift), y: how far
/// out the billows push here, 0 (a crease between bulges) to 1 (the crown of one). `lod`: the
/// mip of the billow noise, by how coarsely this ray samples.
fn cumulus_density(c: vec2<f32>, q: vec3<f32>, h: f32, lod: f32) -> vec2<f32> {
    let n = textureSampleLevel(detail_texture, detail_sampler, q / DETAIL_TILE, lod);
    // Round bulges, large ones carrying small ones
    let billow = n.r * 0.6 + n.b * 0.28 + n.a * 0.12;
    // The outline seen from above or below wanders in and out: a ragged edge, not the smooth
    // curve of the field
    let ragged = vec2<f32>(c.x + (n.g - 0.5) * RAGGED, c.y);
    let top = cumulus_top(ragged);
    var sd = min(top - h, h * 2.5) + min(billow - 0.5, BILLOW_OUT) * billow_reach(h);
    // Near the surface of a cloud near the eye, a finer grain of the same bulges: the curls
    // and shreds a few metres across that make its edge soft to look at
    if lod < 1.0 && sd > 0.0 && sd < 0.16 {
        let fine = textureSampleLevel(detail_texture, detail_sampler, q / (DETAIL_TILE * 0.283) + vec3<f32>(0.37, 0.11, 0.71), lod + 1.0);
        sd -= (1.0 - fine.r * 0.6 - fine.g * 0.4) * 0.1 * (1.0 - lod) * smoothstep(0.0, 0.12, h);
    }
    // (sharper where the smooth noise is high, wispier where it is low: a cumulus has crisp
    // growing turrets and ragged evaporating sides. And where the cloud is shallow it is thin,
    // a shred of mist: with full density its thin margins were hard-edged shards)
    // (the density rises slowly at first from the surface inwards: a veil of thin cloud about
    // the body, which is what softens a silhouette)
    let x = saturate(sd * mix(6.0, 22.0, n.g));
    return vec2<f32>(x * x * mix(0.55, 1.0, n.g) * smoothstep(0.0, 0.22, top), billow);
}

/// Sunlight reaching a world point, after the atmosphere above it, in exposed units comparable
/// to the radiance of a white surface facing the sun.
fn sunlight_at(p: vec3<f32>, towards_sun: vec3<f32>) -> vec3<f32> {
    let light = lights.directional_lights[0].color.rgb * view.exposure / 3.14159;
    @if(ATMOSPHERE) {
        // Bevy's procedural atmosphere: the sun reddens and dims as it nears the horizon
        let p_as = (view_bindings::atmosphere.world_to_atmosphere * vec4(p - vec3<f32>(origin.x, 0.0, origin.y), 1.0)).xyz;
        let r = max(length(p_as), view_bindings::atmosphere.inner_radius + 1.0);
        let mu = dot(towards_sun, normalize(p_as));
        let uv = transmittance_lut_r_mu_to_uv(view_bindings::atmosphere, r, mu);
        let transmittance = textureSampleLevel(
            view_bindings::atmosphere_transmittance_texture,
            view_bindings::atmosphere_transmittance_sampler,
            uv,
            0.0,
        ).rgb;
        return light * transmittance;
    }
    @else {
        return light;
    }
}

/// Height of the cheap flat cloud layer (`CLOUD_STEPS=0`).
const FLAT_LAYER_ALTITUDE: f32 = 5000.0;

/// Cirrus `CIRRUS_ALTITUDE` up: trails of ice drawn out along the high wind, in patches with clear
/// sky between them. Returns how thick it is at `xz`, 0 to 1; `dx`, `dy`: how far `xz` goes from one
/// pixel to the next.
const CIRRUS_ALTITUDE: f32 = 8000.0;
const CIRRUS_TILE: f32 = 25000.0;
fn cirrus(xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> f32 {
    let q = xz - vec2<f32>(params.z, params.w) * globals.time * 3.0;
    let patches = value_noise(xz / 14000.0 + vec2<f32>(3.0, 7.0)) * 0.65 + value_noise(xz / 37000.0 + vec2<f32>(8.0, 2.0)) * 0.35;
    let share = smoothstep(0.34, 0.85, patches) * 0.6;
    if share <= 0.0 {
        return 0.0;
    }
    // (the trails run a little off the low wind)
    let turn = mat2x2<f32>(0.894, -0.447, 0.447, 0.894) * (1.0 / CIRRUS_TILE);
    let v = textureSampleGrad(high_clouds, high_sampler, turn * q, turn * dx, turn * dy).g;
    // (a veil with its threads in it, not threads cut out: thick only where many trails lie together)
    let over = saturate((v - 1.0 + share) / 0.62);
    return over * over * smoothstep(0.0, 0.3, share);
}

/// Height-field cumulus (`CLOUD_STEPS` negative): a cloud is the space between a base that
/// rises a little towards its edges and a billowed top. The view ray finds where it enters and
/// leaves that body by a coarse march refined by bisection, so the surface is exact: no grain
/// from jitter and no banding from coarse steps, the two faults of a short volume march.
/// Returns (base height, top height) above the slab's base in metres, top <= base: no cloud,
/// and how far the cloud mass beats the coverage threshold (thin edges near 0).
fn cloud_column(xz: vec2<f32>) -> vec3<f32> {
    let drift = vec2<f32>(params.z, params.w) * globals.time;
    let q = xz - drift;
    let excess = (shape(q) - params.x) / params.y;
    if excess <= 0.0 {
        return vec3<f32>(1.0, 0.0, 0.0);
    }
    // Towers of different heights, and cauliflower billows on top
    let towers = 0.5 + 0.5 * value_noise(q / 520.0 + vec2<f32>(3.1, 7.7));
    let billow = value_noise(q / 190.0) * 0.6 + value_noise(q / 75.0 + 3.0) * 0.4;
    // (the body is full height a little way in from the edge: where the cloud field only
    // just beats the coverage a slow rise made each cloud a cone about its one high point)
    let body = saturate(sqrt(excess * 3.2));
    // Turrets a kilometre or so across: without them a large cloud mass rises to one smooth
    // peak, a pale mountain in the sky
    let turrets = value_noise(q / 1350.0 + vec2<f32>(9.2, 4.4)) * 0.6 + value_noise(q / 640.0 + vec2<f32>(1.7, 8.3)) * 0.4;
    let top = body * towers * slab.y * (0.75 + 0.45 * billow) * (0.42 + 0.95 * turrets * turrets);
    // Flat base, curling up at the thin edges
    let base = slab.y * 0.12 * (1.0 - saturate(excess * 4.0)) + billow * 25.0;
    return vec3<f32>(base, top, excess);
}

/// Signed distance-like measure of being inside the cloud body at `p` (positive inside).
fn inside(p: vec3<f32>) -> f32 {
    let c = cloud_column(p.xz);
    let y = p.y - slab.x;
    return min(y - c.x, c.y - y);
}


// ---- The high cloud deck (altocumulus / cirrocumulus), shared by the sky and the sea's
// reflection of it (`trade_wind_clouds.wesl` and `trade_wind_ocean.wesl` hold the same code) ----
const DECK_ALTITUDE: f32 = 6500.0;
const DECK_WIND: vec2<f32> = vec2<f32>(9.0, 3.0);

/// Metres the deck's pattern repeats over.
const DECK_TILE: f32 = 16400.0;

/// The share of the sky the deck covers about `q`: broad masses with clear lanes between them.
fn deck_share(q: vec2<f32>) -> f32 {
    var p = q / 5200.0;
    var sum = 0.0;
    var amplitude = 0.5;
    for (var octave = 0; octave < 3; octave++) {
        sum += amplitude * value_noise(p);
        p = mat2x2<f32>(0.8, -0.6, 0.6, 0.8) * p * 2.07 + vec2<f32>(3.1, 7.7);
        amplitude *= 0.5;
    }
    return smoothstep(0.38, 0.74, sum / 0.875) * 0.85;
}

/// How thick the deck is at `q` (its own place, the wind's way taken off), 0 to 1, where it covers
/// `share` of the sky: cloudlets that stand apart where it is thin and close up where it is not.
fn deck_at(q: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, share: f32) -> f32 {
    // (turned from the map's axes; and the same pattern again, smaller, for what a cloudlet's edge
    // is frayed into)
    let turn = mat2x2<f32>(0.94, 0.342, -0.342, 0.94) * (1.0 / DECK_TILE);
    let small = mat2x2<f32>(-0.5, 0.866, -0.866, -0.5) * (4.3 / DECK_TILE);
    let v = textureSampleGrad(high_clouds, high_sampler, turn * q, turn * dx, turn * dy).r
        + (textureSampleGrad(high_clouds, high_sampler, small * q, small * dx, small * dy).r - 0.5) * 0.16;
    return smoothstep(1.0 - share, 1.0 - share + 0.6, v) * smoothstep(0.0, 0.22, share);
}

/// Colour of the deck's underside seen along `ray`, lit by the low sun `sun` (the light's
/// colour after the atmosphere) from `towards_sun`: orange-gold near the sun, pink and
/// magenta away from it, lavender in its shade; white once the sun is high. `thick`: how thick it is;
/// `lit`: how far its underside is turned to the sun there, 0 to 1, a half where it is level.
fn deck_colour(ray: vec3<f32>, towards_sun: vec3<f32>, sun: vec3<f32>, thick: f32, lit: f32) -> vec3<f32> {
    let low = 1.0 - smoothstep(0.03, 0.35, towards_sun.y);
    let h_sun = normalize(vec2<f32>(towards_sun.x, towards_sun.z) + vec2<f32>(1e-5, 0.0));
    // (by how far over towards the sun it is seen, not by which way: overhead every way meets in
    // one point, and the glow ended there in a bright wedge)
    let facing = dot(ray.xz, h_sun) * 0.5 + 0.5;
    let glow = pow(facing, 6.0);
    // Real sunset altocumulus: mostly soft grey-lavender, peach and gold only towards the sun,
    // a muted rose between (not a saturated pink everywhere); thick parts darker underneath,
    // thin edges and the sides turned to the sun catching the light
    let brightness = dot(sun, vec3<f32>(0.2126, 0.7152, 0.0722));
    let away = vec3<f32>(0.66, 0.56, 0.62);
    let rose = vec3<f32>(0.98, 0.66, 0.58);
    let gold = vec3<f32>(1.0, 0.74, 0.46);
    var palette = mix(away, rose, smoothstep(0.3, 0.8, facing));
    palette = mix(palette, gold, glow);
    let shade = vec3<f32>(0.40, 0.42, 0.55);
    let heavy = smoothstep(0.3, 0.95, thick);
    let side = smoothstep(0.1, 0.95, lit);
    let sunset = mix(shade * 0.75, palette * 1.35, side * mix(1.0, 0.6, heavy)) * brightness * (0.34 + 0.9 * glow) * 0.42;
    let day = sun * vec3<f32>(0.95, 0.96, 1.0) * 0.33 * mix(1.0, 0.75, heavy) * mix(0.85, 1.12, side);
    return mix(day, sunset, low) + sun * vec3<f32>(0.42, 0.40, 0.5) * 0.04;
}

fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (12.566 * pow(1.0 + g2 - 2.0 * g * cos_theta, 1.5));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let shift = vec3<f32>(origin.x, 0.0, origin.y);
    let eye = view.world_position + shift;
    let base = slab.x;
    let top = slab.x + slab.y;
    let high_only = slab.z > 0.0 && slab.z < 1.0;
    if eye.y >= base && !high_only {
        discard;
    }
    let cirrus_ray = normalize(in.world_position.xyz + shift - eye);
    // Where this pixel looks through the high layers, and how far that goes to the next pixel (worked
    // out here, before anything branches)
    let t_cirrus = (CIRRUS_ALTITUDE - eye.y) / max(cirrus_ray.y, 1e-3);
    let at_cirrus = eye.xz + cirrus_ray.xz * t_cirrus;
    let cirrus_dx = dpdx(at_cirrus);
    let cirrus_dy = dpdy(at_cirrus);
    let t_deck = (DECK_ALTITUDE - eye.y) / max(cirrus_ray.y, 1e-3);
    let at_deck = eye.xz + cirrus_ray.xz * t_deck - DECK_WIND * globals.time;
    let deck_dx = dpdx(at_deck);
    let deck_dy = dpdy(at_deck);
    let to_plane = in.world_position.xyz + shift - eye;
    let ray = normalize(to_plane);
    // The plane is at the base, so the march starts here and leaves through the top
    let t_enter = length(to_plane);
    let t_exit = t_enter * (top - eye.y) / (base - eye.y);
    // The scene behind this pixel (the depth prepass): peaks rise through the cloud base, and
    // the march stops at them, fading over its last 250 m, instead of running on inside the
    // mountain (orange streaks) and ending in a hard cut
    var t_scene = 1e9;
@if(DEPTH_PREPASS) {
    let depth = prepass_depth(in.position, 0u);
    if depth > 0.0 {
        let uv = in.position.xy / view.viewport.zw;
        let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
        let w = view.world_from_clip * clip;
        t_scene = length(w.xyz / w.w + shift - eye);
    }
}
    let steps = i32(slab.z);
    // (the volume march goes on to the top of the slab however far that is: its steps lengthen
    // with distance, and the rows of cloud towards the horizon are most of a trade-wind sky)
    let march = max(min(min(t_exit - t_enter, select(slab.w, 1e9, steps > 0)), t_scene - t_enter), 0.0);
    let soft = smoothstep(0.0, 250.0, t_scene - t_enter);
    let step_length = march / slab.z;

    // Per-pixel start offset hides the banding of a coarse march. White noise: the interleaved
    // gradient pattern used before showed as diagonal hatching with only a few steps
    // (a different one each frame, which the temporal anti-aliasing averages)
    let jitter = hash3(vec3<f32>(in.position.xy, 7.31 + f32(globals.frame_count % 64u) * 1.618));
    let jitter_light = hash3(vec3<f32>(in.position.yx, 3.17 + f32(globals.frame_count % 64u) * 2.618));

    let towards_sun = lights.directional_lights[0].direction_to_light;
    let cos_theta = dot(ray, towards_sun);
    // Strong forward lobe for silver linings, weak back lobe so the far side is not black
    let phase = max(
        mix(henyey_greenstein(cos_theta, 0.6), henyey_greenstein(cos_theta, -0.2), 0.3),
        0.6 / 12.566,
    );
    // The sun's colour at the middle of the slab; it barely changes across 1 km of height
    let sunlight = sunlight_at(eye + ray * t_enter + vec3<f32>(0.0, slab.y * 0.5, 0.0), towards_sun)
        * sun.w;
    // Skylight from above, light bounced off the forest from below, both following the sun
    let sky_above = sunlight * vec3<f32>(0.50, 0.62, 0.86) * 0.55;
    // What lights a cumulus is the sun and the whole blue sky together, whiter than the sun
    // alone: with the sun's own colour the clouds of a morning were cream
    let cloud_sun = mix(sunlight, vec3<f32>(dot(sunlight, vec3<f32>(0.2126, 0.7152, 0.0722))), 0.6);
    let ground_bounce = sunlight * vec3<f32>(0.20, 0.26, 0.17) * 0.3;

    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    // No march steps: the cheap flat layer. Cloud masses from the same coverage field, soft
    // edges eaten by finer noise, lit from a second sample towards the sun (denser there means
    // in shade) with grey-blue undersides; a few texture lookups instead of a volume march
    if steps == 0 && !high_only {
        let drift = vec3<f32>(params.z, 0.0, params.w) * globals.time;
        // Sampled on a virtual plane well above the slab: at a grazing angle a low layer
        // squashes into streaks, a high one keeps round masses across the sky
        let t_layer = (FLAT_LAYER_ALTITUDE - eye.y) / max(ray.y, 0.02);
        let q = (eye + ray * t_layer - drift).xz * 0.75;
        let coverage = (shape(q) - params.x) / params.y;
        if coverage > -0.3 {
            let fine = value_noise(q / 260.0) * 0.6 + value_noise(q / 90.0) * 0.3 + value_noise(q / 35.0) * 0.1;
            let d = saturate(coverage * 1.2 - (1.0 - saturate(coverage * 1.5)) * fine * 1.1);
            let towards = (shape(q + towards_sun.xz * 300.0) - params.x) / params.y;
            let lit = saturate(0.75 - (towards - coverage) * 2.5);
            let thick = saturate(d * 1.4);
            let shaded = mix(sky_above * 1.35, sunlight * vec3<f32>(0.80, 0.82, 0.86), 0.35);
            let bright = sunlight * (0.85 + 0.25 * phase * 12.566 * 0.1);
            light = mix(bright, shaded, saturate((1.0 - lit) * 0.8 + thick * 0.45) * 0.85);
            transmittance = 1.0 - smoothstep(0.0, 0.9, d) * 0.97;
            light *= 1.0 - transmittance;
        }
    }
    if steps < 0 {
        // Grazing rays cross far more of the slab: more steps for them, or thin cloud bases
        // fall between steps and show as teeth
        let n = clamp(i32(march / 70.0), -steps, 4 * -steps);
        let dt = march / f32(n);
        // Entry: first step inside, then bisect between it and the step before
        var t0 = t_enter;
        var t1 = -1.0;
        for (var i = 1; i <= n; i++) {
            let t = t_enter + dt * f32(i);
            if inside(eye + ray * t) > 0.0 {
                t1 = t;
                break;
            }
            t0 = t;
        }
        if t1 > 0.0 {
            for (var k = 0; k < 5; k++) {
                let m = 0.5 * (t0 + t1);
                if inside(eye + ray * m) > 0.0 { t1 = m; } else { t0 = m; }
            }
            let t_in = t1;
            // Exit: march on until outside, then bisect
            var e0 = t_in;
            var e1 = t_in + dt * 3.0;
            for (var i = 1; i <= 3; i++) {
                let t = t_in + dt * f32(i);
                if inside(eye + ray * t) <= 0.0 {
                    e1 = t;
                    break;
                }
                e0 = t;
            }
            for (var k = 0; k < 4; k++) {
                let m = 0.5 * (e0 + e1);
                if inside(eye + ray * m) > 0.0 { e0 = m; } else { e1 = m; }
            }
            let length_inside = max(e0 - t_in, 0.0);
            let p = eye + ray * t_in;
            let c = cloud_column(p.xz);
            let y = p.y - slab.x;
            // Entered through the base or through the billowed top and sides
            let from_base = (y - c.x) < (c.y - y);
            let e = 12.0;
            let cx = cloud_column(p.xz + vec2<f32>(e, 0.0));
            let cz = cloud_column(p.xz + vec2<f32>(0.0, e));
            var normal: vec3<f32>;
            if from_base {
                normal = normalize(vec3<f32>((cx.x - c.x) / e, -1.0, (cz.x - c.x) / e));
            } else {
                normal = normalize(vec3<f32>(-(cx.y - c.y) / e, 1.0, -(cz.y - c.y) / e));
            }
            // Self-shadow: is the cloud's top higher towards the sun?
            let toward = p + towards_sun * 250.0;
            let shadow_column = cloud_column(toward.xz);
            let shadowed = select(1.0, 0.45, shadow_column.y > shadow_column.x
                && toward.y - slab.x < shadow_column.y);
            let lambert = saturate(dot(normal, towards_sun) * 0.6 + 0.4) * shadowed;
            // How deep below the cloud top this point is: bases of tall clouds are darker
            let depth = saturate((c.y - y) / max(slab.y * 0.8, 1.0));
            let lit = sunlight * vec3<f32>(1.0, 0.99, 0.97) * (0.35 + 0.75 * lambert);
            let base_colour = mix(sky_above * 1.5 + ground_bounce, sky_above * 0.9 + ground_bounce * 0.6, depth);
            // Uneven undersides: thicker and thinner patches
            let mottle = 0.85 + 0.3 * value_noise((p.xz - vec2<f32>(params.z, params.w) * globals.time) / 140.0);
            var colour = select(lit, base_colour * mottle, from_base);
            // Thin edges let the sun through: silver lining towards the sun
            // Wisps at the thin edges of a cloud mass instead of a hard silhouette
            let edge = smoothstep(0.0, 0.3, c.z);
            let opacity = (1.0 - exp(-length_inside * 0.012)) * edge;
            colour += sunlight * phase * 12.566 * 0.35 * (1.0 - opacity);
            light = colour * opacity;
            transmittance = 1.0 - opacity;
        }
    }
    // Where along the ray the cloud was met, for the haze over it
    var t_cloud = t_enter;
    if steps > 0 {
        let drift = vec3<f32>(params.z, 0.0, params.w) * globals.time;
        var along = streets.xy;
        if dot(along, along) < 1e-6 {
            along = params.zw;
        }
        along = normalize(along + vec2<f32>(1e-6, 0.0));
        let rows = vec3<f32>(vec2<f32>(-along.y, along.x) * (6.2832 / streets.w), streets.z * 0.085);
        // Three orders of scattering: each dimmer, reaching further into the cloud and less
        // forward than the last. The first is the silver lining, the last what keeps the
        // shaded side of a cumulus pale grey rather than black
        let phase_0 = mix(henyey_greenstein(cos_theta, 0.75), henyey_greenstein(cos_theta, -0.25), 0.25) * 12.566;
        let phase_1 = mix(henyey_greenstein(cos_theta, 0.4), henyey_greenstein(cos_theta, -0.15), 0.3) * 12.566;
        let phase_2 = 1.0;
        // The blue of the sky on the shaded sides (from the whitened sun: from the sun's own
        // colour the shade of a morning cloud was beige)
        let cloud_sky = cloud_sun * vec3<f32>(0.42, 0.58, 0.9) * 0.55;
        let t_last = t_enter + march;
        // Steps lengthen with distance, as what a pixel covers does; long strides through clear
        // air, short ones from where a cloud is met
        var t = t_enter;
        var fine = false;
        var misses = 0;
        var first = true;
        var weight = 0.0;
        t_cloud = 0.0;
        for (var i = 0; i < steps; i++) {
            let short_step = max(26.0, t * 0.0065);
            let stride = short_step * 3.5;
            if first {
                t += stride * jitter;
                first = false;
            }
            if t >= t_last {
                break;
            }
            let p = eye + ray * t;
            let q = p - drift;
            let h = (p.y - base) / slab.y;
            let c = cumulus_column(q.xz, rows);
            if cumulus_reach(c, h) <= 0.0 {
                misses += 1;
                if misses > 2 {
                    fine = false;
                }
                t += select(stride, short_step, fine);
                continue;
            }
            if !fine {
                // Met a cloud on a long stride: back to just after the last clear sample
                fine = true;
                misses = 0;
                t -= stride - short_step;
                continue;
            }
            misses = 0;
            t += short_step;
            // (the billows smoothed to what a pixel covers at this distance)
            let lod = log2(max(t * 0.00022, 1.0));
            let found = cumulus_density(c, q, h, lod);
            let d = found.x;
            if d <= 0.0 {
                continue;
            }
            // Light reaching this sample through the cloud between it and the sun: a near
            // sample with the billows, which is what shades one bulge by the next, and three
            // further and further off of the smooth body, for the shade of the cloud itself
            let l0 = p + towards_sun * 45.0;
            let h0 = (l0.y - base) / slab.y;
            var optical = 0.0;
            if h0 < 1.0 {
                let c0 = cumulus_column(l0.xz - drift.xz, rows);
                optical = cumulus_density(c0, l0 - drift, h0, lod + 0.5).x * 110.0;
            }
            for (var j = 0; j < 3; j++) {
                // (each at a different distance in every pixel: at fixed ones the shade came
                // in three contour bands, where each sample entered the cloud)
                let reach = array<f32, 3>(110.0, 240.0, 480.0)[j] * (0.88 + 0.24 * jitter_light);
                let l = p + towards_sun * reach;
                let hl = (l.y - base) / slab.y;
                if hl >= 1.0 {
                    break;
                }
                let cl = cumulus_column(l.xz - drift.xz, rows);
                optical += saturate(cumulus_body(cl, hl) * 4.0 + 0.1) * array<f32, 3>(110.0, 190.0, 330.0)[j];
            }
            let tau = (optical + d * 20.0) * SIGMA_LIGHT;
            // The creases between bulges see less of the sky and of the bright cloud around
            // them than the crowns do: it is this, more than the sun's shadow, that models
            // the shaded side of a cumulus
            let crease = mix(0.5, 1.1, smoothstep(0.32, 0.68, found.y));
            // (and little of that scattered light finds its way down to the base, which is
            // what makes it the grey floor of the cloud)
            let low = mix(0.1, 1.0, smoothstep(0.0, 0.4, h));
            let sun_light = phase_0 * exp(-tau) * mix(0.8, 1.05, smoothstep(0.32, 0.68, found.y)) * mix(0.6, 1.0, smoothstep(0.0, 0.2, h))
                + (0.4 * phase_1 * exp(-tau * 0.4)
                + 0.15 * phase_2 * exp(-tau * 0.18) * crease) * low;
            // The sky lights the tops and sides, the sea the bases, both less deep in the cloud
            let open = mix(0.55, 1.0, saturate(1.0 - d));
            let ambient = (cloud_sky * (0.05 + 0.55 * h) + ground_bounce * (1.0 - h) * 0.35) * open * crease;
            // An overcast seen from below is not one grey: darker under the deep middles of the
            // cloud masses, paler where they thin towards a gap
            let floor_shade = mix(1.0, mix(1.25, 0.7, saturate(c.x / 3.0)), 1.0 - smoothstep(0.0, 0.3, h));
            let scattered = (cloud_sun * sun_light * 1.8 + ambient) * floor_shade;

            let sample_transmittance = exp(-d * SIGMA * short_step);
            // Energy-conserving integration of the step
            let seen = transmittance * (1.0 - sample_transmittance);
            light += seen * scattered;
            t_cloud += seen * t;
            weight += seen;
            transmittance *= sample_transmittance;
            if transmittance < 0.03 {
                transmittance = 0.0;
                break;
            }
        }
        t_cloud = select(t_enter, t_cloud / max(weight, 1e-5), weight > 0.0);
    }

    var alpha = (1.0 - transmittance) * soft;
    // Fade towards the horizon, where the atmosphere would hide them
    let distance = t_cloud;
    let fade = 1.0 - smoothstep(22000.0, 60000.0, distance);
    let haze = 1.0 - exp(-distance / 15000.0);

    // Cirrus behind the cumulus
    // (behind any mountain in the way: the high layers were painted over peaks that rise above
    // the eye, pale streaks across them)
    let low_sun = 1.0 - smoothstep(0.1, 0.4, towards_sun.y);
    let cirrus_alpha = cirrus(at_cirrus, cirrus_dx, cirrus_dy) * mix(0.22, 0.28, low_sun)
        * (1.0 - smoothstep(20000.0, 60000.0, t_cirrus)) * select(1.0, 0.0, t_scene < t_cirrus);
    // (ice eight kilometres up has the sun over most of the air that reddens it, and the sky's own
    // light through it)
    let cirrus_light = mix(vec3<f32>(dot(sunlight, vec3<f32>(0.2126, 0.7152, 0.0722))), sunlight, mix(1.0, 0.5, low_sun));
    let cirrus_colour = cirrus_light * vec3<f32>(0.94, 0.94, 1.0) * mix(0.95, 1.25, low_sun);

    // The high deck, behind everything else: lit pink and gold from below at sunset
    // (thin by day, a white veil the blue shows through; at its full weight under a low sun,
    // when it is what the sunset is painted on)
    var deck_a = mix(0.03, 1.0, low_sun)
        * (1.0 - smoothstep(60000.0, 160000.0, t_deck)) * select(0.0, 1.0, cirrus_ray.y > 0.0)
        * select(1.0, 0.0, t_scene < t_deck);
    var deck_c = vec3<f32>(0.0);
    if deck_a > 0.0 {
        let share = deck_share(at_deck);
        let thick = deck_at(at_deck, deck_dx, deck_dy, share);
        // (which way its underside leans: by how much thinner it is a little way towards the sun)
        let sunward = normalize(towards_sun.xz + vec2<f32>(1e-5, 0.0)) * 130.0;
        let next = deck_at(at_deck + sunward, deck_dx, deck_dy, share);
        deck_a *= (1.0 - exp(-thick * (0.7 + 2.4 * thick))) * 0.92;
        deck_c = deck_colour(cirrus_ray, towards_sun, sunlight * 3.14159, thick, 0.5 + (thick - next) * 1.1);
    }
    if alpha <= 0.003 && cirrus_alpha <= 0.003 && deck_a <= 0.003 {
        discard;
    }
    var colour = light / max(alpha, 1e-4);
    // The air between: far clouds pale towards the colour of the horizon and lose their
    // contrast, and the furthest are half sunk in it
    colour = mix(colour, sunlight * vec3<f32>(0.66, 0.75, 0.88), haze * 0.9);
    alpha *= fade * (1.0 - 0.45 * haze * haze);
    // Cumulus over cirrus over the deck
    let back_a = cirrus_alpha + deck_a * (1.0 - cirrus_alpha);
    let back_c = (cirrus_colour * cirrus_alpha + deck_c * deck_a * (1.0 - cirrus_alpha)) / max(back_a, 1e-4);
    let total = alpha + back_a * (1.0 - alpha);
    colour = (colour * alpha + back_c * back_a * (1.0 - alpha)) / max(total, 1e-4);
    colour = select(min(colour, vec3<f32>(4000.0)), vec3<f32>(0.0), colour != colour);
    return vec4<f32>(colour, select(total, 0.0, total != total));
}
