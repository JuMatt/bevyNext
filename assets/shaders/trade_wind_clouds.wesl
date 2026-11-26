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

/// x: coverage threshold (0 overcast, 1 clear), y: edge softness, zw: wind in m/s.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: vec4<f32>;
/// w: brightness scale on the sunlight (xyz unused: the sun comes from the scene's light).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> sun: vec4<f32>;
/// x: base altitude, y: thickness in metres, z: view-ray steps, w: longest march in metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> slab: vec4<f32>;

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
    // Flat-ish bases, rounded tops: cloud needs more coverage the higher it goes
    let profile = smoothstep(0.0, 0.12, h) * (1.0 - smoothstep(0.35, 1.0, h));
    let coverage = shape(q.xz) * profile;
    var d = (coverage - params.x) / params.y;
    if d <= 0.0 {
        return 0.0;
    }
    if detailed {
        // Billows: 3D noise rising with the cloud, eating most at thin edges
        let r = q * (1.0 / 150.0) + vec3<f32>(0.0, globals.time * -0.004, 0.0);
        let billow = value_noise3(r) * 0.65 + value_noise3(r * 2.7) * 0.35;
        d -= (1.0 - saturate(d)) * billow * 1.3;
    }
    return saturate(d);
}

/// Sunlight reaching a world point, after the atmosphere above it, in exposed units comparable
/// to the radiance of a white surface facing the sun.
fn sunlight_at(p: vec3<f32>, towards_sun: vec3<f32>) -> vec3<f32> {
    let light = lights.directional_lights[0].color.rgb * view.exposure / 3.14159;
    @if(ATMOSPHERE) {
        // Bevy's procedural atmosphere: the sun reddens and dims as it nears the horizon
        let p_as = (view_bindings::atmosphere.world_to_atmosphere * vec4(p, 1.0)).xyz;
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

fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (12.566 * pow(1.0 + g2 - 2.0 * g * cos_theta, 1.5));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let eye = view.world_position;
    let base = slab.x;
    let top = slab.x + slab.y;
    if eye.y >= base {
        discard;
    }
    let to_plane = in.world_position.xyz - eye;
    let ray = normalize(to_plane);
    // The plane is at the base, so the march starts here and leaves through the top
    let t_enter = length(to_plane);
    let t_exit = t_enter * (top - eye.y) / (base - eye.y);
    let march = min(t_exit - t_enter, slab.w);
    let steps = i32(slab.z);
    let step_length = march / slab.z;

    // Per-pixel start offset hides the banding of a coarse march
    let jitter = fract(52.9829189 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715))));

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

    var alpha = 1.0 - transmittance;
    if alpha <= 0.003 {
        discard;
    }
    var colour = light / alpha;

    // Fade towards the horizon, where the atmosphere would hide them
    let distance = t_enter;
    let fade = 1.0 - smoothstep(7000.0, 17000.0, distance);
    colour = mix(colour, sunlight * vec3<f32>(0.75, 0.80, 0.86), (1.0 - fade) * 0.6);
    alpha *= fade;
    return vec4<f32>(colour, alpha);
}
