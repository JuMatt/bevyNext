// The ocean around the `tahiti` layout of the Trade Wind bench (`meshlet_forest`).
//
// A radial grid around the camera, fine near it and coarse to the horizon. The vertex shader
// lifts it into waves (Gerstner waves: a swell from the trade wind and shorter trains), damped
// in the lagoon and in the shallows; each wave fades where the grid gets too coarse for it, and
// lives on in the fragment's normal.
//
// The fragment shader draws what clear tropical water shows, without any extra pass: the view
// ray refracts through the surface down to a sea floor made up here (the island's beach sand,
// coral patches, sunlight focused into moving caustics); on the way down and back up the water
// absorbs red first, then green, so sand a metre down is pale turquoise and twenty metres down
// the floor is gone into blue; light scattered by the water itself fills in. The surface adds
// the sky's reflection and the sun's glint by Fresnel, foam on the reef crest and the shore,
// and a glow where the sun shines through wave crests. With a depth prepass, the island and
// its trees are mirrored too, by a short screen-space march.
//
// A texture with one texel per elevation-model cell gives the water depth (a made-up lagoon and
// reef, see `tahiti.rs`), the distance to the coast and to the reef crest.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{globals, view, lights},
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_types,
    pbr_functions,
};
import super::trade_wind_land::foam_walls;

@if(DEPTH_PREPASS && VIEW_TRANSMISSION_TEXTURE)
import bevy_pbr::render::{
    mesh_view_bindings::{depth_prepass_texture, view_transmission_texture, view_transmission_sampler},
    view_transformations::{position_world_to_ndc, depth_ndc_to_view_z, ndc_to_uv},
};

/// x, z of the grid's north-west corner, metres per texel east and south.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> grid: vec4<f32>;
/// Wind direction x, z, wave strength, unused.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> waves: vec4<f32>;
/// xy: map coordinates (x, z) of the render origin (`origin.rs`). The reef, its surf and the
/// swell are fixed to the map: `xz` below is in map coordinates. The finest ripples are not.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var<uniform> map_origin: vec4<f32>;
/// Depth, coast distance, reef distance (negative inside), reef_open (0/1).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sea: texture_2d<f32>;
/// The beach sand, for the sea floor.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sand_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sand_sampler: sampler;
/// The wind sea: a looping FFT spectrum (`ocean_fft.rs`), slopes x, z and crest compression,
/// one layer per frame.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var spectrum: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var spectrum_sampler: sampler;
/// The foam's pattern (`foam_walls`).
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var foam_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var foam_sampler: sampler;
const SPECTRUM_TILE: f32 = 160.0;
const SPECTRUM_FRAMES: f32 = 32.0;
const SPECTRUM_PERIOD: f32 = 24.0;
const SLOPE_SCALE: f32 = 0.6;

/// The spectrum at `uv` (tiles), frames blended: slope x, z and compression.
fn spectrum_at(uv: vec2<f32>) -> vec3<f32> {
    let f = fract(globals.time / SPECTRUM_PERIOD) * SPECTRUM_FRAMES;
    let a = i32(floor(f)) % 32;
    let b = (a + 1) % 32;
    let t = fract(f);
    let s = mix(textureSample(spectrum, spectrum_sampler, uv, a).rgb, textureSample(spectrum, spectrum_sampler, uv, b).rgb, t);
    return vec3<f32>((s.rg - 0.5) / SLOPE_SCALE, s.b);
}

/// The terrain's tint on the sand texture (`trade_wind_terrain_fragment.wesl`).
const SAND_TINT: vec3<f32> = vec3<f32>(1.9, 2.0, 2.15);
/// Absorption of clear tropical water per metre (red goes first).
const ABSORPTION: vec3<f32> = vec3<f32>(0.42, 0.065, 0.035);
/// Light scattered back by the water itself per metre, relative to the light reaching it.
/// (Deep clear ocean sends back only a few percent of the light, most of it blue.)
// (teal rather than pure blue: the tonemapper turns saturated blue violet)
const SCATTERING: vec3<f32> = vec3<f32>(0.00003, 0.0004, 0.0007);
/// Index of refraction of air over water.
const ETA: f32 = 1.0 / 1.333;

fn sea_at(xz: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(sea));
    let g = (xz - grid.xy) / grid.zw - 0.5;
    let i = vec2<i32>(floor(g));
    let f = g - floor(g);
    // Outside the grid: open ocean, far from land
    if any(i < vec2<i32>(-1)) || any(i >= size) {
        return vec4<f32>(2000.0, 1.0e5, 1.0e5, 0.0);
    }
    let a = textureLoad(sea, clamp(i, vec2(0), size - 1), 0);
    let b = textureLoad(sea, clamp(i + vec2(1, 0), vec2(0), size - 1), 0);
    let c = textureLoad(sea, clamp(i + vec2(0, 1), vec2(0), size - 1), 0);
    let d = textureLoad(sea, clamp(i + vec2(1, 1), vec2(0), size - 1), 0);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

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


// ---- The high cloud deck (altocumulus / cirrocumulus), shared by the sky and the sea's
// reflection of it (`trade_wind_clouds.wesl` and `trade_wind_ocean.wesl` hold the same code) ----
const DECK_ALTITUDE: f32 = 6500.0;
const DECK_WIND: vec2<f32> = vec2<f32>(9.0, 3.0);

/// Opacity of the deck at `xz`: broad masses with clear lanes between them, broken into small
/// cloudlets (the rippled texture of altocumulus), 0 to about 0.9.
fn deck_alpha(xz: vec2<f32>, time: f32) -> f32 {
    let q = xz - DECK_WIND * time;
    var p = q / 5200.0;
    var sum = 0.0;
    var amplitude = 0.5;
    for (var octave = 0; octave < 4; octave++) {
        sum += amplitude * value_noise(p);
        p = mat2x2<f32>(0.8, -0.6, 0.6, 0.8) * p * 2.07 + vec2<f32>(3.1, 7.7);
        amplitude *= 0.5;
    }
    let masses = smoothstep(0.42, 0.62, sum / 0.9375);
    // Cloudlets, stretched across the wind
    let along = normalize(DECK_WIND);
    let r = vec2<f32>(dot(q, along) / 520.0, dot(q, vec2<f32>(-along.y, along.x)) / 300.0);
    let lets = value_noise(r) * 0.6 + value_noise(r * 2.3 + 11.0) * 0.4;
    return masses * smoothstep(0.3, 0.7, lets * 0.55 + masses * 0.45) * 0.9;
}

/// The deck's broad masses only (no cloudlets), for its blurred reflection.
fn deck_masses(xz: vec2<f32>, time: f32) -> f32 {
    let q = xz - DECK_WIND * time;
    var p = q / 5200.0;
    var sum = 0.0;
    var amplitude = 0.5;
    for (var octave = 0; octave < 2; octave++) {
        sum += amplitude * value_noise(p);
        p = mat2x2<f32>(0.8, -0.6, 0.6, 0.8) * p * 2.07 + vec2<f32>(3.1, 7.7);
        amplitude *= 0.5;
    }
    return smoothstep(0.38, 0.66, sum / 0.75) * 0.7;
}

/// Colour of the deck's underside seen along `ray`, lit by the low sun `sun` (the light's
/// colour after the atmosphere) from `towards_sun`: orange-gold near the sun, pink and
/// magenta away from it, lavender in its shade; white once the sun is high.
fn deck_colour(ray: vec3<f32>, towards_sun: vec3<f32>, sun: vec3<f32>, density: f32) -> vec3<f32> {
    let low = 1.0 - smoothstep(0.03, 0.35, towards_sun.y);
    let h_ray = normalize(vec2<f32>(ray.x, ray.z) + vec2<f32>(1e-5, 0.0));
    let h_sun = normalize(vec2<f32>(towards_sun.x, towards_sun.z) + vec2<f32>(1e-5, 0.0));
    let facing = dot(h_ray, h_sun) * 0.5 + 0.5;
    let glow = pow(facing, 6.0);
    // Real sunset altocumulus: mostly soft grey-lavender, peach and gold only towards the sun,
    // a muted rose between (not a saturated pink everywhere); thick parts darker underneath,
    // thin edges catching the light
    let brightness = dot(sun, vec3<f32>(0.2126, 0.7152, 0.0722));
    let away = vec3<f32>(0.58, 0.56, 0.64);
    let rose = vec3<f32>(0.92, 0.66, 0.62);
    let gold = vec3<f32>(1.0, 0.74, 0.46);
    var palette = mix(away, rose, smoothstep(0.35, 0.8, facing));
    palette = mix(palette, gold, glow);
    let thick = smoothstep(0.25, 0.85, density);
    let sunset = palette * brightness * (0.32 + 1.0 * glow) * mix(1.0, 0.55, thick) * 0.4;
    let day = sun * vec3<f32>(0.95, 0.96, 1.0) * 0.33 * mix(1.0, 0.75, thick);
    return mix(day, sunset, low) + sun * vec3<f32>(0.42, 0.40, 0.5) * 0.04;
}

/// How much the waves are damped here: calm lagoon, dying out in the shallows.
fn wave_scale(s: vec4<f32>) -> f32 {
    let depth = max(s.x, 0.0);
    let lagoon = s.z < 0.0 && s.w < 0.5;
    return select(1.0, 0.3, lagoon) * smoothstep(0.0, 3.0, depth) * waves.z;
}

/// One Gerstner wave train: (displacement xyz, then slope d height / dx, d height / dz).
struct Wave {
    offset: vec3<f32>,
    slope: vec2<f32>,
}

fn gerstner(xz: vec2<f32>, dir: vec2<f32>, length: f32, amplitude: f32, steep: f32, fade: f32) -> Wave {
    let k = 6.2831853 / length;
    // Deep-water dispersion: speed grows with the square root of the length
    let speed = sqrt(9.81 / k);
    let phase = k * (dot(xz, dir) - speed * globals.time);
    let a = amplitude * fade;
    var w: Wave;
    w.offset = vec3<f32>(dir.x * steep * a * cos(phase), a * sin(phase), dir.y * steep * a * cos(phase));
    w.slope = dir * (a * k * cos(phase));
    return w;
}

/// The wave trains; `spacing` is the grid's vertex spacing (0 in the fragment shader, where
/// every train counts), so trains too short for the grid fade out of the geometry.
fn ocean_waves(xz: vec2<f32>, spacing: f32, scale: f32) -> Wave {
    let wind = normalize(waves.xy);
    let side = vec2<f32>(-wind.y, wind.x);
    var total: Wave;
    total.offset = vec3<f32>(0.0);
    total.slope = vec2<f32>(0.0);
    let dirs = array<vec2<f32>, 5>(
        wind,
        normalize(wind + side * 0.35),
        normalize(wind - side * 0.5),
        normalize(wind + side * 1.1),
        normalize(wind - side * 1.4),
    );
    let lengths = array<f32, 5>(72.0, 31.0, 13.0, 6.1, 3.3);
    let amplitudes = array<f32, 5>(0.8, 0.3, 0.09, 0.035, 0.016);
    for (var i = 0; i < 5; i++) {
        // Gone well before the grid's rings get too coarse for it, or rings show (moire)
        let fade = 1.0 - smoothstep(lengths[i] * 0.05, lengths[i] * 0.14, spacing);
        let w = gerstner(xz, dirs[i], lengths[i], amplitudes[i] * scale, 0.7, fade);
        total.offset += w.offset;
        total.slope += w.slope;
    }
    return total;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    // The grid's vertex spacing here: rings and segments both grow with the radius
    let radius = length(vertex.position.xz);
    let spacing = max(radius * 0.035, 0.05);
    let s = sea_at(world.xz + map_origin.xy);
    let w = ocean_waves(world.xz + map_origin.xy, spacing, wave_scale(s));
    world = vec4<f32>(world.xyz + w.offset, 1.0);
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    // (a hair nearer than its depth prepass, as the terrain: see `trade_wind_terrain.wesl`)
    out.position.z *= 1.00002;
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

/// Screen-space reflection: the reflected ray, marched in growing steps through the depth
/// prepass, refined by bisection where it passes behind the scene; returns the colour of the
/// opaque scene there and how much to trust it (0 off screen, past the scene or at no hit).
/// The water's own depth is in the prepass but never hides an upward ray: the segment from
/// the camera to any point above the water stays above it.
@if(DEPTH_PREPASS && VIEW_TRANSMISSION_TEXTURE)
fn screen_reflection(p: vec3<f32>, r: vec3<f32>) -> vec4<f32> {
    if r.y <= 0.002 {
        return vec4<f32>(0.0);
    }
    let size = vec2<f32>(textureDimensions(depth_prepass_texture));
    var t = 1.5;
    var previous = 0.0;
    for (var i = 0; i < 22; i++) {
        let ndc = position_world_to_ndc(p + r * t);
        if any(abs(ndc.xy) > vec2<f32>(1.0)) || ndc.z <= 0.0 {
            return vec4<f32>(0.0);
        }
        let scene = textureLoad(depth_prepass_texture, vec2<i32>(ndc_to_uv(ndc.xy) * size), 0);
        // Reversed depth: larger is nearer. The scene is in front of the ray point here
        if scene > ndc.z {
            let gap = depth_ndc_to_view_z(scene) - depth_ndc_to_view_z(ndc.z);
            if gap > (t - previous) * 2.0 + 2.0 {
                // The ray passed behind something thick: what it reflects is hidden
                return vec4<f32>(0.0);
            }
            var lo = previous;
            var hi = t;
            for (var k = 0; k < 5; k++) {
                let mid = 0.5 * (lo + hi);
                let m = position_world_to_ndc(p + r * mid);
                let d = textureLoad(depth_prepass_texture, vec2<i32>(ndc_to_uv(m.xy) * size), 0);
                if d > m.z { hi = mid; } else { lo = mid; }
            }
            let hit = position_world_to_ndc(p + r * hi);
            let uv = ndc_to_uv(hit.xy);
            let colour = textureSampleLevel(view_transmission_texture, view_transmission_sampler, uv, 0.0).rgb;
            // Fade where the reflected scene runs out: mostly through the top of the screen
            // (what water mirrors stands above it), only a sliver at the sides, so no band
            // shows along the screen's edges
            let edge = (1.0 - smoothstep(0.6, 1.0, hit.y)) * (1.0 - smoothstep(0.94, 1.0, abs(hit.x)));
            return vec4<f32>(colour, edge);
        }
        previous = t;
        t = t * 1.42 + 0.5;
    }
    return vec4<f32>(0.0);
}

/// Caustics: sunlight focused by the waves into bright, moving filaments on the floor. Two
/// layers of warped cellular ridges, multiplied, give the familiar net.
fn caustics(p: vec2<f32>) -> f32 {
    let t = globals.time;
    var c = 0.0;
    for (var layer = 0; layer < 2; layer++) {
        let scale = select(1.9, 1.3, layer == 1);
        let q = p / scale + vec2<f32>(f32(layer) * 3.7, t * 0.15 * (f32(layer) * 2.0 - 1.0));
        let warp = vec2<f32>(value_noise(q * 0.7 + t * 0.2), value_noise(q * 0.7 + 5.2 - t * 0.2));
        let r = q + warp * 1.2;
        // Distance to the nearest cell edge of a jittered grid
        let cell = floor(r);
        var d1 = 9.0;
        var d2 = 9.0;
        for (var j = -1; j <= 1; j++) {
            for (var i = -1; i <= 1; i++) {
                let n = cell + vec2<f32>(f32(i), f32(j));
                let centre = n + vec2<f32>(hash2(n), hash2(n + 17.0)) * 0.8 + 0.1
                    + 0.25 * vec2<f32>(sin(t * 0.8 + hash2(n) * 6.0), cos(t * 0.7 + hash2(n + 3.0) * 6.0));
                let d = length(r - centre);
                if d < d1 { d2 = d1; d1 = d; } else if d < d2 { d2 = d; }
            }
        }
        let ridge = 1.0 - smoothstep(0.0, 0.18, d2 - d1);
        c += ridge * ridge;
    }
    return c * 0.5;
}

/// The high deck's reflection in the sea: the sky's clouds as water at sunset shows them,
/// blurred by the waves and streaked along the view (broad masses averaged over kilometres),
/// weighted by Fresnel. Colour and opacity, drawn over the whole sea alike.
fn deck_reflection(p: vec3<f32>, xz: vec2<f32>) -> vec4<f32> {
    // Off: the FFT water reflects the real sky through its environment light already; this
    // hand-coloured glow was far brighter than that sky and laid a film over the lagoon, with
    // a hard edge where it faded out. Kept for reference
    if true {
        return vec4<f32>(0.0);
    }
    let v = normalize(view.world_position.xyz - p);
    // The mean surface (a diffuse glow has no business following each wave: tilting it by the
    // slopes flipped rays below the horizon in hard-edged patches)
    let n = vec3<f32>(0.0, 1.0, 0.0);
    let r = reflect(-v, n);
    // Not the clouds' shapes: the sky's glow, by direction only (azimuth and elevation, at
    // very low frequency), as rough water mirrors a sunset sky. Sampling the deck where the
    // ray meets it squeezed its pattern into hard-edged blocks at grazing angles
    let az = atan2(r.x, r.z);
    let a = (0.3 + 0.25 * value_noise(vec2<f32>(az * 2.5 + 4.0, r.y * 3.0)))
        * smoothstep(0.0, 0.05, r.y);
    let fres = 0.02 + 0.98 * pow(1.0 - saturate(dot(n, v)), 5.0);
    let sun = lights.directional_lights[0].color.rgb * view.exposure;
    let c = deck_colour(r, lights.directional_lights[0].direction_to_light, sun, a);
    return vec4<f32>(c, saturate(a * fres * 0.38));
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

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let xz = p.xz + map_origin.xy;
    let s = sea_at(xz);
    // Over land (the depth texture holds minus the land's height): no sea at all, or low
    // ground near the coast would show it through
    // (by the coast's distance too: it is 16 m at the waterline, the texture's cells being
    // 30 m, and the depth alone cut the shore break's foam off metres from the sand wherever a
    // hill stands behind the beach)
    if s.x < -0.3 && s.y < 11.0 {
        discard;
    }
    let depth = max(s.x - p.y, 0.05);
    let coast = s.y;
    let reef = s.z;
    let reef_open = s.w;
    // The foam overlay over the FFT ocean: nothing to draw away from the reef crest and the
    // shore, so leave before the costly part (most of the sea)
    let near_surf = !((reef > 60.0 || reef < -260.0) && coast > 46.0);
    // The foam overlay over the FFT ocean, away from the surf: only the high cloud deck's
    // reflection (Bevy's environment light, which the FFT water reflects, holds the sky but
    // not the clouds)
    // (the deck's reflection drawn here only over part of the sea showed as patches cut
    // along the 30 m sea grid: the FFT water's own sky reflection is used instead)
    if waves.w > 0.5 && !near_surf {
        let d = deck_reflection(p, xz);
        if d.a < 0.004 {
            discard;
        }
        var pbr_d = pbr_types::pbr_input_new();
        pbr_d.world_position = in.world_position;
        pbr_d.frag_coord = in.position;
        pbr_d.V = normalize(view.world_position.xyz - p);
        // (no post-lighting step: it adds the haze's in-scattered light whatever the alpha,
        // a pink veil over the lagoon; the water below has its haze already)
        var out_d: FragmentOutput;
        out_d.color = d;
        return out_d;
    }
    let to_eye = view.world_position.xyz - p;
    let distance = length(to_eye);
    let v = to_eye / distance;

    // Normal: every wave train, plus ripples from noise; detail fades with distance so the
    // far sea does not shimmer
    let scale = wave_scale(s);
    // Trains shorter than a few pixels fade out of the normal too: their interference read as
    // a crosshatch over the far sea, where a photograph shows long, smooth swell lines
    let w = ocean_waves(xz, distance * 0.012, scale);
    let ripple_t = globals.time * vec2<f32>(0.4, 0.3);
    let n1 = value_noise(p.xz * 0.8 + ripple_t);
    let n2 = value_noise(p.xz * 0.8 + vec2<f32>(0.37, 0.0) + ripple_t);
    let n3 = value_noise(p.xz * 0.8 + vec2<f32>(0.0, 0.37) + ripple_t);
    let fade = 1.0 / (1.0 + distance / 450.0);
    // The swell's long trains keep their full slope to the horizon: from the air they are the
    // lines that make the sea read as a sea (only the noise ripples fade with distance)
    // The wind sea from the spectrum, at two scales and rotations so its tiles never show,
    // over the long swell trains (the spectrum's mipmaps average it where it shrinks below
    // a pixel)
    let turn = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    let sp1 = spectrum_at(p.xz / SPECTRUM_TILE);
    let sp2 = spectrum_at(turn * p.xz / (SPECTRUM_TILE * 0.37) + vec2<f32>(0.31, 0.71));
    let wind_sea = (sp1.xy + vec2<f32>(sp2.x * 0.8 - sp2.y * 0.6, sp2.x * 0.6 + sp2.y * 0.8) * 0.55) * 1.9 * max(scale, 0.25);
    let compression = max(sp1.z, sp2.z * 0.7);
    let slope = w.slope * 0.8 + wind_sea + vec2<f32>(n2 - n1, n3 - n1) * 0.12 * fade * max(scale, 0.4);
    let normal = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));

    let towards_sun = lights.directional_lights[0].direction_to_light;
    let sun = lights.directional_lights[0].color.rgb * view.exposure;
    // Light reaching the water: the sun, and the sky's share
    // (the sky dims with the sun: at sunset the sea gets little light from above)
    let sky_light = sun * vec3<f32>(0.14, 0.18, 0.25) * (0.15 + 0.85 * smoothstep(0.0, 0.5, towards_sun.y));

    // Down through the surface to the floor, by Snell's law
    let refracted = refract(-v, normal, ETA);
    let down = max(-refracted.y, 0.15);
    let floor_xz = xz + refracted.xz / down * depth;
    // Sunlight on its way down to the floor, refracted too
    let sun_down = max(-refract(-towards_sun, vec3<f32>(0.0, 1.0, 0.0), ETA).y, 0.2);
    let path = depth / down + depth / sun_down;
    let transmittance = exp(-ABSORPTION * path);

    // The floor: sand at two scales, darker coral and weed patches, caustics in the sun
    let rot = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    var floor = mix(
        textureSample(sand_albedo, sand_sampler, floor_xz / 2.4).rgb,
        textureSample(sand_albedo, sand_sampler, rot * floor_xz / 7.3).rgb,
        0.4,
    ) * SAND_TINT;
    // Coral heads and weed: rotated octaves, so the patches are lumpy and not grid-aligned
    var q = floor_xz / 40.0;
    var coral = 0.0;
    var amplitude = 0.5;
    for (var octave = 0; octave < 4; octave++) {
        coral += amplitude * value_noise(q);
        q = mat2x2<f32>(0.8, -0.6, 0.6, 0.8) * q * 2.1 + vec2<f32>(3.3, 1.7);
        amplitude *= 0.5;
    }
    let patches = smoothstep(0.55, 0.68, coral / 0.9375) * smoothstep(0.6, 4.0, depth);
    floor = mix(floor, vec3<f32>(0.18, 0.16, 0.11) * (0.7 + 0.6 * value_noise(floor_xz / 2.0)), patches);
    // The reef flat behind the crest: living coral and rubble, dark brown-green, not sand
    let flat = smoothstep(-40.0, -5.0, reef) * (1.0 - smoothstep(-5.0, 10.0, reef)) + smoothstep(-260.0, -40.0, reef) * step(reef, -40.0);
    floor = mix(floor, vec3<f32>(0.07, 0.075, 0.05) * (0.7 + 0.6 * value_noise(floor_xz / 3.0)), saturate(flat) * (1.0 - reef_open));
    let focus = caustics(floor_xz) * (1.0 - smoothstep(4.0, 18.0, depth)) * fade;
    // A low sun mostly glances off the surface (Fresnel), and the lagoon floor under water is
    // darker than dry sand (wet, filmed with algae)
    let sun_in = 1.0 - pow(1.0 - max(towards_sun.y, 0.0), 5.0);
    let irradiance = (sun * max(towards_sun.y, 0.0) * sun_in * (0.75 + 1.6 * focus) + sky_light) * 0.55;
    let floor_light = floor / 3.14159 * irradiance * transmittance;

    // Light scattered back by the water column on the way (single scattering, saturating
    // with depth)
    let column = SCATTERING / (ABSORPTION + SCATTERING);
    let view_transmittance = exp(-(ABSORPTION + SCATTERING) * depth / down * 1.4);
    let in_water = floor_light + column * (sun * max(towards_sun.y, 0.0) * 0.35 + sky_light) * (1.0 - view_transmittance);

    // Sun shining through the backs of wave crests towards the viewer
    let through = pow(saturate(dot(-v, towards_sun) * 0.5 + 0.5), 4.0) * saturate(w.offset.y * 1.5 + 0.2)
        * vec3<f32>(0.1, 0.55, 0.45) * column * sun * 0.08 * scale;

    // Foam. On the reef (not at passes): sets of swell rear up on the outer edge and break
    // there in a thin bright line, then roll a short way across the reef flat as broken,
    // streaky whitewater. The reef's distance comes from a 30 m texture, so it is perturbed by
    // fractal noise first: contours of the raw field showed the texels as polygons
    let reef_fine = reef
        + (value_noise(xz / 140.0) - 0.5) * 40.0
        + (value_noise(xz / 47.0 + 3.0) - 0.5) * 18.0
        + (value_noise(xz / 13.0 + 7.0) - 0.5) * 6.0;
    let streaks = value_noise(xz / 6.0 + vec2<f32>(globals.time * 0.6, 0.0));
    let along = value_noise(xz / 220.0) * 6.0;
    // (in chapter 6 the swell comes in sets the story times: `map_origin.z`, 0 a lull, 1 a set;
    // the surf in a lull is a third of a set's, the lip barely there)
    let story_set = select(1.0, map_origin.z, map_origin.w > 0.5);
    let swell_set = (0.5 + 0.5 * sin(globals.time * 0.45 + along)) * story_set;
    let set_surf = select(1.0, mix(0.3, 1.25, story_set), map_origin.w > 0.5);
    let reef_closed = 1.0 - reef_open;
    // The break line: a few metres wide, broken where the wave has not yet closed out
    // (squared by multiplying: `pow` of a negative base is NaN on the GPU, and a NaN in the
    // foam's alpha blackened whole frames)
    // (seen from far off and high up, as from a ridge, the line keeps a couple of pixels'
    // width and its gaps, too small to see, are filled: the reef reads as white lines of surf)
    let far_line = smoothstep(400.0, 3000.0, distance);
    let lip_x = (reef_fine - 8.0) / (4.0 + distance * 0.0016);
    let lip = exp(-lip_x * lip_x) * (0.6 + 0.4 * swell_set)
        * mix(smoothstep(0.25, 0.6, value_noise(xz / 5.0 + vec2<f32>(globals.time * 0.8, 0.0))), 0.8, far_line);
    // Whitewater behind it: bands moving in, torn into streaks (fine noise, two octaves, cut
    // hard so it reads as foam and gaps, not grey cells)
    let front = fract(globals.time * 0.07 - reef_fine / 120.0 + along * 0.05);
    let band = smoothstep(0.0, 0.12, front) * (1.0 - smoothstep(0.12, 0.5, front));
    let rolling = (1.0 - smoothstep(-4.0, 10.0, reef_fine)) * exp(min(reef_fine, 0.0) / 30.0) * band;
    let tear = value_noise(xz / 3.1 + globals.time * 0.3) * 0.55 + value_noise(xz / 1.2 - globals.time * 0.2) * 0.45;
    // Near the camera the foam is lace, not cloud: bubbles and strings down to a hand's width
    // (two finer octaves and a ridged one, cut hard), fading out where they shrink under a
    // pixel. Without them the whitewater was the smooth blobs of its metre-wide noise.
    let lace_near = 1.0 - smoothstep(70.0, 260.0, distance);
    let fine = value_noise(xz / 0.47 + globals.time * 0.22) * 0.6 + value_noise(xz / 0.19 - globals.time * 0.31) * 0.4;
    // (strings along the walls of drifting cells: ridges of plain noise drew rounded loops)
    // (positions from a point near the camera, a multiple of 64 m, which is 96 and 288 cells)
    let local_flat = p.xz - round(view.world_position.xz / 64.0) * 64.0;
    // (bent by noise: straight cell walls drew a net of ruled lines where the foam is thin)
    let local = local_flat + (vec2<f32>(value_noise(local_flat * 1.1 + 3.0), value_noise(local_flat * 1.1 + 31.0)) - 0.5) * 0.9
        + (vec2<f32>(value_noise(local_flat * 3.7), value_noise(local_flat * 3.7 + 17.0)) - 0.5) * 0.25;
    let foam_pixel = length(fwidth(p.xz));
    let walls = foam_walls(local, 6.4, foam_pixel, foam_map, foam_sampler);
    let walls_fine = foam_walls(local, 1.6, foam_pixel, foam_map, foam_sampler);
    // (and thin foam is not a whole net but scraps of one)
    let scraps = smoothstep(0.38, 0.62, value_noise(local_flat * 0.8 + vec2<f32>(globals.time * 0.07, 0.0)) * 0.6 + value_noise(local_flat * 2.9) * 0.4);
    let strings = 1.0 - smoothstep(0.0, 0.3, walls);
    let lace = mix(1.0, smoothstep(0.3, 0.62, fine * 0.55 + strings * 0.45), 0.8 * lace_near);
    let foam_texture = smoothstep(0.45, 0.65, tear * 0.7 + streaks * 0.3) * lace;
    // (over the FFT ocean the reef's waves and their foam are the water's own, lit and in
    // relief, `water_reef_wave` in `bevy_fft`: this flat foam only far off, where it keeps the
    // reef a line of white)
    let flat_reef = select(1.0, smoothstep(2500.0, 4500.0, distance), waves.w > 0.5);
    var foam = reef_closed * flat_reef * saturate((lip * (0.8 + 0.2 * foam_texture) * mix(1.0, 0.45 + 0.55 * lace, lace_near) + rolling * foam_texture * 0.9) * set_surf);
    // The shore break (`swash`): the bore coming in, a foam front with torn whitewater
    // behind it, growing as it nears the sand; and the foam left afloat off the beach after
    // each run-up, thinning until the next
    let sw = swash(xz, globals.time);
    // (metres off the waterline: see the discard above)
    let off = coast - 16.0;
    let bore_at = -sw.y;
    // (its crest a solid line, a few metres of churned foam behind it thinning to lace)
    let rising = 0.3 + 0.7 * smoothstep(0.5, 0.85, sw.z);
    let behind_bore = off - bore_at;
    let crest = step(0.5, sw.z) * smoothstep(-0.35, 0.0, behind_bore) * (1.0 - smoothstep(0.0, 0.7, behind_bore)) * rising;
    let coming = step(0.5, sw.z) * smoothstep(-0.3, 0.0, behind_bore) * exp(-max(behind_bore, 0.0) / 3.2) * rising;
    let afloat = exp(-max(off, 0.0) / 3.5) * (1.0 - smoothstep(0.05, 0.6, sw.z)) * 0.8;
    // (a lap behind the reef, surf where a pass lets the swell in: `Dem::surf`)
    let surf = 0.22 + 0.78 * reef_open;
    // (the shore's little waves are for close by: from afar they drew a white line round every
    // beach, as if a surf broke on each)
    // (and over the FFT sea not close to either: this is a flat sheet over the water, and stood on the sand as white
    // slivers. There the water has its own edge and foam, `water_edge` in `bevy_fft`)
    // (and only where the sea does break on the shore: on a lagoon's quiet beaches it was a white rim, in pieces, that
    // was not there any more from near by)
    let near_shore = (1.0 - smoothstep(250.0, 650.0, distance)) * select(1.0, smoothstep(110.0, 190.0, distance) * smoothstep(0.3, 0.8, reef_open), waves.w > 0.5);
    let density = saturate((max(coming, afloat) * (0.75 + 0.5 * streaks) + crest) * surf * exp(-max(off, 0.0) * (1.0 - surf) / 2.0)) * near_shore;
    // (thin foam in the small cells only: in the large ones it was a net of long veins)
    let shore = mix(density, foam_lace(density, mix(walls_fine, min(walls, walls_fine), smoothstep(0.3, 0.7, density))) * (0.8 + 0.2 * tear) * mix(scraps, 1.0, smoothstep(0.25, 0.6, density)), lace_near);
    foam = saturate(foam + shore);
    // Whitecaps where the wind sea's crests pinch, sparse out at sea
    foam = saturate(foam + smoothstep(0.5, 0.9, compression) * 0.6 * scale);

    // Bevy's lighting for the surface itself: the sun's glint and shadows; foam is the only
    // diffuse part
    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.flags = 0u;
    pbr_input.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr_input.V = v;
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    pbr_input.N = normalize(mix(normal, vec3<f32>(0.0, 1.0, 0.0), foam * 0.7));
    pbr_input.material.base_color = vec4<f32>(vec3<f32>(0.95, 0.97, 0.98) * foam, 1.0);
    pbr_input.material.perceptual_roughness = mix(0.1, 0.8, foam);
    // No specular from Bevy's lighting: its flat ambient term put a bright warm-grey veil
    // over the whole sea (the sky's reflection and the sun's glint are done here instead)
    pbr_input.material.reflectance = vec3<f32>(mix(0.0, 0.5, foam));
    // The sky's reflection is added below, by Fresnel: none from the flat ambient light
    pbr_input.specular_occlusion = 0.0;
    pbr_input.material.metallic = 0.0;
    var colour = pbr_functions::apply_pbr_lighting(pbr_input).rgb;

    // Reflected sky, by Fresnel; the light from below fills in the rest
    let r = reflect(-v, pbr_input.N);
    let cos_theta = saturate(dot(pbr_input.N, v));
    let fresnel = 0.02 + 0.98 * pow(1.0 - cos_theta, 5.0);
    // (not too pure a blue: the tonemapper turns saturated blue violet)
    // (a strong gradient: what the swell's slopes reflect, and so what draws its lines)
    let horizon = vec3<f32>(0.16, 0.36, 0.56);
    let zenith = vec3<f32>(0.02, 0.09, 0.22);
    // (calibrated on the Teahupo'o photograph: from the air the open sea is very dark, a
    // deep teal-navy; it reflects the sky well above the horizon, not the bright band at it)
    var sky = mix(horizon, zenith, pow(saturate(r.y), 0.35)) * sun * 0.0062
        * (0.25 + 0.75 * smoothstep(0.0, 0.5, towards_sun.y));
    // The island, trees and mountains mirrored in the water, where the screen holds them
@if(DEPTH_PREPASS && VIEW_TRANSMISSION_TEXTURE) {
    let mirrored = screen_reflection(p, r);
    sky = mix(sky, mirrored.rgb, mirrored.a);
}
    colour += ((in_water + through) * (1.0 - fresnel) + sky * fresnel) * (1.0 - foam);
    // The sun's glint: a sharp lobe around the mirror direction, widened by the waves
    let glint = pow(saturate(dot(r, towards_sun)), 900.0) * 6.0 + pow(saturate(dot(r, towards_sun)), 60.0) * 0.08;
    colour += sun * glint * fresnel * (1.0 - foam);
    // Foam is lit by the whole sky as well as the sun: white with a cool tint, not the low
    // sun's gold alone
    colour += vec3<f32>(0.75, 0.84, 0.95) * dot(sun, vec3<f32>(0.3, 0.5, 0.2)) * 0.035 * foam;

    var out: FragmentOutput;
    // The sun's glint off calm water can exceed half-float range: an infinity there turned
    // whole frames black. Kept bright, but finite
    colour = select(min(colour, vec3<f32>(4000.0)), vec3<f32>(0.0), colour != colour);
    // The foam overlay over the FFT ocean: only the surf, lit by sun and sky, blended
    if waves.w > 0.5 {
        let d = deck_reflection(p, xz);
        let foam_a = select(saturate(foam * 1.15), 0.0, foam != foam);
        if foam_a < 0.01 && d.a < 0.004 {
            discard;
        }
        let foam_c = vec3<f32>(0.92, 0.95, 0.98) * (dot(sun, vec3<f32>(0.3, 0.5, 0.2)) * (0.035 + 0.25 * max(towards_sun.y, 0.0)));
        // Foam over the reflection
        let alpha = foam_a + d.a * (1.0 - foam_a);
        let lit = (foam_c * foam_a + d.rgb * d.a * (1.0 - foam_a)) / max(alpha, 1e-4);
        out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(lit, alpha));
        return out;
    }
    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, 1.0));
    return out;
}
