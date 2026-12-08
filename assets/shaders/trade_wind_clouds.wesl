// Volumetric cumulus for the Trade Wind bench (`meshlet_forest`).
//
// Drawn on a downward-facing plane at the cloud base, which follows the camera. Each fragment
// marches its view ray through the slab of cloud above the plane: a 2D shape field gives the
// cloud masses, a height profile rounds their bases and tops, and 3D detail noise erodes their
// edges. A short march towards the sun gives each sample its light, so cloud bodies self-shadow,
// bases go grey and the edges facing the sun glow. The clouds are fixed in the world and drift
// with the wind; only the plane moves.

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
/// x: base altitude, y: thickness in metres, z: view-ray steps, w: longest march in metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> slab: vec4<f32>;
/// xy: map coordinates (x, z) of the render origin. The clouds are fixed to the map, and what
/// is drawn sits near a moving origin (`origin.rs`): positions here are map coordinates.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> origin: vec4<f32>;

const LIGHT_STEPS: i32 = 3;
const LIGHT_STEP_LENGTH: f32 = 140.0;
/// Extinction per metre of the densest cloud.
const SIGMA: f32 = 0.022;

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

/// Density 0 to 1 at a world point. `detailed` adds the edge erosion, which the light march skips.
fn density(p: vec3<f32>, detailed: bool) -> f32 {
    let h = (p.y - slab.x) / slab.y;
    if h <= 0.0 || h >= 1.0 {
        return 0.0;
    }
    let drift = vec3<f32>(params.z, 0.0, params.w) * globals.time;
    let q = p - drift;
    // Cumulus: flat bases, and a dome whose top rises with how far the cloud mass beats the
    // coverage threshold, so the thick middle of a cloud towers over its thin edges
    let excess = (shape(q.xz) - params.x) / params.y;
    if excess <= 0.0 {
        return 0.0;
    }
    // Towers of different heights across one cloud mass, so tops are not one smooth dome
    let towers = 0.55 + 0.45 * value_noise(q.xz / 520.0 + vec2<f32>(3.1, 7.7));
    let top = saturate(sqrt(excess * 0.9)) * towers;
    var d = smoothstep(0.0, 0.06, h) * saturate((top - h) * 6.0);
    if d <= 0.0 {
        return 0.0;
    }
    if detailed {
        // Billows: rounded lumps, larger towards the top (cauliflower), eating the cloud's
        // outer shell more than its core
        // Larger than one march step, or jittered rays hit and miss them pixel by pixel
        let size = mix(170.0, 380.0, h);
        let r = q / size + vec3<f32>(0.0, globals.time * -0.004, 0.0);
        // Two octaves: a finer one only shows as grain with a short, jittered march
        let billow = value_noise3(r) * 0.65 + value_noise3(r * 2.3) * 0.35;
        d -= (1.0 - saturate(d * 1.2)) * billow * 1.45;
    }
    return saturate(d * 1.1);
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

/// Wispy cirrus streaks on a thin layer `CIRRUS_ALTITUDE` up: noise stretched along the high
/// wind, thresholded into strands. Returns opacity, 0 to about 0.5.
const CIRRUS_ALTITUDE: f32 = 8000.0;
fn cirrus(xz: vec2<f32>) -> f32 {
    let drift = vec2<f32>(params.z, params.w) * globals.time * 3.0;
    let q = xz - drift;
    // Streaks run along a direction a little off the low wind
    let along = normalize(vec2<f32>(0.9, 0.45));
    let p = vec2<f32>(dot(q, along) / 9000.0, dot(q, vec2<f32>(-along.y, along.x)) / 900.0);
    var sum = 0.0;
    var amplitude = 0.5;
    var r = p;
    for (var octave = 0; octave < 4; octave++) {
        sum += amplitude * value_noise(r);
        r = r * vec2<f32>(2.3, 2.0) + vec2<f32>(5.1, 1.7);
        amplitude *= 0.5;
    }
    // Patches of streaks, with clear sky between them
    let patches = value_noise(xz / 14000.0 + vec2<f32>(3.0, 7.0));
    return smoothstep(0.5, 0.8, sum / 0.9375) * smoothstep(0.45, 0.75, patches) * 0.09;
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
    let masses = smoothstep(0.4, 0.7, sum / 0.9375);
    // Cloudlets, stretched across the wind
    let along = normalize(DECK_WIND);
    let r = vec2<f32>(dot(q, along) / 520.0, dot(q, vec2<f32>(-along.y, along.x)) / 300.0);
    let lets = value_noise(r) * 0.6 + value_noise(r * 2.3 + 11.0) * 0.4;
    return masses * smoothstep(0.25, 0.75, lets * 0.55 + masses * 0.45) * 0.75;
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
    if eye.y >= base {
        discard;
    }
    let cirrus_ray = normalize(in.world_position.xyz + shift - eye);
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
    let march = max(min(min(t_exit - t_enter, slab.w), t_scene - t_enter), 0.0);
    let soft = smoothstep(0.0, 250.0, t_scene - t_enter);
    let steps = i32(slab.z);
    let step_length = march / slab.z;

    // Per-pixel start offset hides the banding of a coarse march. White noise: the interleaved
    // gradient pattern used before showed as diagonal hatching with only a few steps
    let jitter = hash3(vec3<f32>(in.position.xy, 7.31));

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
    let ground_bounce = sunlight * vec3<f32>(0.20, 0.26, 0.17) * 0.3;

    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    // No march steps: the cheap flat layer. Cloud masses from the same coverage field, soft
    // edges eaten by finer noise, lit from a second sample towards the sun (denser there means
    // in shade) with grey-blue undersides; a few texture lookups instead of a volume march
    if steps == 0 {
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
    var t = t_enter + step_length * jitter;
    for (var i = 0; i < steps; i++) {
        let p = eye + ray * t;
        t += step_length;
        let d = density(p, true);
        if d <= 0.0 {
            continue;
        }
        // Light reaching this sample through the cloud between it and the sun
        var optical = 0.0;
        for (var j = 1; j <= LIGHT_STEPS; j++) {
            optical += density(p + towards_sun * (LIGHT_STEP_LENGTH * f32(j)), false);
        }
        // Single scattering, plus a softer term standing in for light scattered many times
        // inside the cloud, which is what makes real cumulus white rather than grey
        let tau = optical * LIGHT_STEP_LENGTH * SIGMA;
        let sun_transmittance = exp(-tau) + 0.6 * exp(-tau * 0.2);
        // Darker just inside the edge facing away from the sun ("powder")
        let powder = 1.0 - exp(-d * 6.0);
        let h = saturate((p.y - base) / slab.y);
        let ambient = mix(ground_bounce, sky_above, h);
        let scattered = sunlight * sun_transmittance * phase * 12.566 * mix(0.5, 1.0, powder)
            + ambient;

        let extinction = d * SIGMA;
        let sample_transmittance = exp(-extinction * step_length);
        // Energy-conserving integration of the step
        light += transmittance * scattered * (1.0 - sample_transmittance);
        transmittance *= sample_transmittance;
        if transmittance < 0.02 {
            break;
        }
    }

    var alpha = (1.0 - transmittance) * soft;
    // Fade towards the horizon, where the atmosphere would hide them
    let distance = t_enter;
    let fade = 1.0 - smoothstep(9000.0, 24000.0, distance);

    // Cirrus behind the cumulus
    let t_cirrus = (CIRRUS_ALTITUDE - eye.y) / max(cirrus_ray.y, 1e-3);
    // (behind any mountain in the way: the high layers were painted over peaks that rise above
    // the eye, pale streaks across them)
    let cirrus_alpha = cirrus(eye.xz + cirrus_ray.xz * t_cirrus)
        * (1.0 - smoothstep(20000.0, 60000.0, t_cirrus)) * select(1.0, 0.0, t_scene < t_cirrus);
    let cirrus_colour = sunlight * vec3<f32>(0.92, 0.95, 1.0) * 0.95;

    // The high deck, behind everything else: lit pink and gold from below at sunset
    let t_deck = (DECK_ALTITUDE - eye.y) / max(cirrus_ray.y, 1e-3);
    let deck_a = deck_alpha(eye.xz + cirrus_ray.xz * t_deck, globals.time)
        * (1.0 - smoothstep(60000.0, 160000.0, t_deck)) * select(0.0, 1.0, cirrus_ray.y > 0.0)
        * select(1.0, 0.0, t_scene < t_deck);
    let deck_c = deck_colour(cirrus_ray, towards_sun, sunlight * 3.14159, deck_a);
    if alpha <= 0.003 && cirrus_alpha <= 0.003 && deck_a <= 0.003 {
        discard;
    }
    var colour = light / max(alpha, 1e-4);
    colour = mix(colour, sunlight * vec3<f32>(0.75, 0.80, 0.86), (1.0 - fade) * 0.6);
    alpha *= fade;
    // Cumulus over cirrus over the deck
    let back_a = cirrus_alpha + deck_a * (1.0 - cirrus_alpha);
    let back_c = (cirrus_colour * cirrus_alpha + deck_c * deck_a * (1.0 - cirrus_alpha)) / max(back_a, 1e-4);
    let total = alpha + back_a * (1.0 - alpha);
    colour = (colour * alpha + back_c * back_a * (1.0 - alpha)) / max(total, 1e-4);
    colour = select(min(colour, vec3<f32>(4000.0)), vec3<f32>(0.0), colour != colour);
    return vec4<f32>(colour, select(total, 0.0, total != total));
}
