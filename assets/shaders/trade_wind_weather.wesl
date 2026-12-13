// The journey's weather for the Trade Wind bench (`meshlet_forest/journey.rs`): the tower of
// cloud over the high island, the squall's wall, the sea of cloud seen from above, and the haze,
// rain and murk that close the world in.
//
// Each is drawn on the inside of a box (front faces culled, no depth test), so there is one
// fragment a pixel whether the eye is inside the box or outside it. The fragment marches its
// view ray through the thing itself, which is described in map coordinates by the uniforms, and
// stops at whatever the depth prepass has there.

import bevy_pbr::render::{
    mesh_view_bindings as view_bindings,
    mesh_view_bindings::{globals, view, lights},
    forward_io::VertexOutput,
};
import bevy_pbr::atmosphere::bruneton_functions::transmittance_lut_r_mu_to_uv;
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

/// x: 0 the tower, 1 the squall, 2 the sea of cloud, 3 the haze; y: how much of it is there
/// (0 to 1); z: a flash of lightning inside it (0 to 1).
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> kind: vec4<f32>;
/// Tower: centre x, z, base and top altitude. Squall: a point on its foot (x, z) and the way it
/// moves (x, z). Sea of cloud: its crests' altitude over the high island, its relief, the
/// island's middle (x, z). Haze: scale height, rain.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> place: vec4<f32>;
/// Tower: its cap's radius and lean (x, z), how much it is a cap (0 the tall tower seen from out
/// at sea, 1 a cap of cumulus on the summits). Squall: top altitude, depth behind the front,
/// half its length. Sea of cloud: how much lower its crests are far out, and how far out half
/// of that is reached. Haze: gloom (0 day, 1 storm).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> extent: vec4<f32>;
/// xy: map coordinates (x, z) of the render origin.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> origin: vec4<f32>;
/// rgb: the haze's colour (as drawn); w: how far one sees, metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> haze: vec4<f32>;
/// The land's shape, coarse (the highest of 8 by 8 cells, metres over 2048): the map rectangle
/// it covers (x, z of its north-west corner, its size), and the texture.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> ground_rect: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var ground_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var ground_sampler: sampler;
/// A cube of noise that repeats (`cloud_detail` in `meshlet_forest.rs`). Red: billows, round
/// bulges of three sizes, 3, 6 and 12 across; green: smooth noise; blue: finer billows.
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var detail_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var detail_sampler: sampler;
/// The tower seen from out at sea, grown as a solid shape (`docs/trade_wind/grow_tower.py`): metres to
/// its surface, over [`TOWER_WIDTH`], negative inside.
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var tower_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var tower_sampler: sampler;

/// The land's height under a map point, metres (0 at sea).
fn ground_at(xz: vec2<f32>) -> f32 {
    let uv = (xz - ground_rect.xy) / ground_rect.zw;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
        return 0.0;
    }
    return textureSampleLevel(ground_texture, ground_sampler, uv, 0.0).r * 2048.0;
}

fn hash2(p: vec2<f32>) -> f32 {
    // (an integer hash of the cell: no `sin`, which was most of the sea of cloud's cost)
    let i = vec2<u32>(vec2<i32>(floor(p * 64.0)));
    var h = (i.x * 0x8da6b343u) ^ (i.y * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

/// Four numbers 0 to 1 for an integer cell, from one hash.
fn hash4(c: vec2<f32>) -> vec4<f32> {
    let i = vec2<u32>(vec2<i32>(c));
    var h = (i.x * 0x8da6b343u) ^ (i.y * 0xd8163841u) ^ 0x9e3779b9u;
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    let g = (h ^ (h >> 16u)) * 0x7feb352du;
    return vec4<f32>(f32(h & 0xffu), f32((h >> 8u) & 0xffu), f32((h >> 16u) & 0xffu), f32(g >> 24u)) * (1.0 / 255.0);
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let x00 = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let x10 = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let x01 = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let x11 = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

/// Sunlight reaching a map point after the atmosphere above it, as drawn (see the clouds).
fn sunlight_at(p: vec3<f32>, towards_sun: vec3<f32>) -> vec3<f32> {
    let light = lights.directional_lights[0].color.rgb * view.exposure / 3.14159;
    @if(ATMOSPHERE) {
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

/// How much of what is `distance` away the haze leaves, for something standing `height` above
/// the sea (high things are seen through thinner air).
fn through_haze(distance: f32, height: f32) -> f32 {
    return exp(-2.2 * distance / (haze.w * (1.0 + height / 2500.0)));
}

fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (12.566 * pow(1.0 + g2 - 2.0 * g * cos_theta, 1.5));
}

/// Where a ray meets a box: (enter, leave), leave < enter if it misses.
fn box_span(eye: vec3<f32>, ray: vec3<f32>, low: vec3<f32>, high: vec3<f32>) -> vec2<f32> {
    let inv = 1.0 / (ray + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(ray) < vec3<f32>(1e-6)));
    let a = (low - eye) * inv;
    let b = (high - eye) * inv;
    let near = min(a, b);
    let far = max(a, b);
    return vec2<f32>(max(max(near.x, near.y), max(near.z, 0.0)), min(far.x, min(far.y, far.z)));
}

// ---------------------------------------------------------------- the tower

/// Where a cap's base lies, metres: the height at which the trade wind's air condenses, a little
/// under the highest summits, and how far the tallest of its towers stand above it.
const CAP_LOW: f32 = 1780.0;
const CAP_TALL: f32 = 4300.0;

/// The tall tower's volume: metres it is wide, its texels, and where in it the flat base is
/// (`grow_tower.py`).
const TOWER_WIDTH: f32 = 24000.0;
const TOWER_TEXELS: vec3<f32> = vec3<f32>(176.0, 108.0, 176.0);
const TOWER_FLOOR: f32 = 0.03;

/// Metres outside the tall tower at a map point, negative inside. `fine`: with the heads that are
/// smaller than the volume's texels.
fn tower_distance(p: vec3<f32>, fine: bool) -> f32 {
    let l = vec3<f32>(p.x - place.x, p.y - place.z, p.z - place.y) / TOWER_WIDTH + vec3<f32>(0.5, TOWER_FLOOR, 0.5);
    let tall = TOWER_TEXELS.y / TOWER_TEXELS.x;
    let texel = 1.0 / TOWER_TEXELS.x;
    let q = clamp(l, vec3<f32>(texel), vec3<f32>(1.0 - texel, tall - texel, 1.0 - texel));
    var d = (textureSampleLevel(tower_texture, tower_sampler, vec3<f32>(q.x, q.y / tall, q.z), 0.0).r + length(l - q)) * TOWER_WIDTH;
    if fine && abs(d) < 420.0 {
        // (it boils, but slowly: from where it is seen it stands still, which is how it is known
        // for a sign of land)
        let still = p - vec3<f32>(0.0, globals.time * 1.5, 0.0);
        let heads = textureSampleLevel(detail_texture, detail_sampler, still / 4200.0, 0.0);
        let small = textureSampleLevel(detail_texture, detail_sampler, still / 1500.0 + vec3<f32>(0.31, 0.12, 0.73), 0.0);
        d += (0.5 - heads.r) * 300.0 + (0.5 - small.r) * 130.0;
    }
    return d;
}

/// The tower from far out at sea: a bank of cumulus over the mountains and two great heads above
/// it, as solid as a cloud is from there, its sunlit sides white and its own shade on it.
fn tall_tower(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32, jitter: f32) -> vec4<f32> {
    let half = TOWER_WIDTH * 0.5;
    let low = vec3<f32>(place.x - half, place.z - 60.0, place.y - half);
    let high = vec3<f32>(place.x + half, place.z + TOWER_WIDTH * (TOWER_TEXELS.y / TOWER_TEXELS.x - TOWER_FLOOR), place.y + half);
    let span = box_span(eye, ray, low, high);
    let t1 = min(span.y, t_scene);
    if t1 <= span.x {
        return vec4<f32>(0.0);
    }
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let cos_theta = dot(ray, towards_sun);
    // (the sun's light at its foot and at its heads: at dusk the sea is dark and they still burn)
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let sun_low = sunlight_at(vec3<f32>(place.x, place.z + 1000.0, place.y), towards_sun) * 1.35;
    let sun_high = sunlight_at(vec3<f32>(place.x, place.z + 11000.0, place.y), towards_sun) * 1.35;
    let by_day = smoothstep(0.1, 0.4, towards_sun.y);
    let phase_0 = mix(0.92, henyey_greenstein(cos_theta, 0.7) * 12.566, 0.32);
    let phase_1 = mix(1.0, henyey_greenstein(cos_theta, 0.35) * 12.566, 0.35);
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var height = 0.0;
    var weight = 0.0;
    var t = span.x;
    for (var i = 0; i < 72; i++) {
        if t >= t1 {
            break;
        }
        let p = eye + ray * t;
        let pixel = t * 0.00085;
        let d = tower_distance(p, true);
        if d > 0.0 {
            t += max(d * 0.72, pixel * 0.7) * mix(0.8, 1.0, jitter);
            continue;
        }
        let dt = max(70.0, pixel) * mix(0.8, 1.2, jitter);
        let density = saturate(-d / 170.0 + 0.15);
        // Through how much of itself the sun comes
        var tau = 0.0;
        var reach = 0.0;
        for (var j = 0; j < 5; j++) {
            let stride = array<f32, 5>(120.0, 240.0, 520.0, 1100.0, 2300.0)[j];
            let v = tower_distance(p + towards_sun * (reach + stride * mix(0.35, 0.65, jitter)), j < 2);
            reach += stride;
            tau += saturate((40.0 - v) / 260.0) * stride * 0.0062;
            if tau > 5.0 || v > 2600.0 {
                break;
            }
        }
        // How much of the sky it sees
        let open = clamp(0.5 + tower_distance(p + vec3<f32>(0.0, 750.0, 0.0), false) / 1500.0, 0.08, 1.0);
        let h = saturate((p.y - place.z) / 12000.0);
        let sunlight = mix(sun_low, sun_high, h);
        let luminance = dot(sunlight, luma);
        let cloud_sun = mix(sunlight, vec3<f32>(luminance) * vec3<f32>(1.0, 0.985, 0.955), 0.6 * by_day);
        let cloud_sky = mix(cloud_sun, vec3<f32>(luminance), 0.5) * vec3<f32>(0.60, 0.78, 1.08);
        let sun = phase_0 * exp(-tau) + 0.40 * phase_1 * exp(-tau * 0.40) + 0.12 * exp(-tau * 0.13);
        let scattered = cloud_sun * sun * 0.37 + cloud_sky * open * 0.13
            + vec3<f32>(0.7, 0.8, 1.0) * kind.z * 0.8 * exp(-length(p.xz - place.xy) / 5000.0);
        let through = exp(-density * 0.011 * dt);
        let seen = transmittance * (1.0 - through);
        light += seen * scattered;
        height += seen * p.y;
        weight += seen;
        transmittance *= through;
        if transmittance < 0.02 {
            transmittance = 0.0;
            break;
        }
        t += dt;
    }
    let alpha = 1.0 - transmittance;
    if alpha < 0.004 {
        return vec4<f32>(0.0);
    }
    // The air between: its foot is lost in the haze of the sea, its heads stand clear above it. (What
    // the air puts in front of it is what it puts in front of the sky there: so much less of it is
    // drawn, and it goes into whatever sky is behind)
    let seen = through_haze(t, height / max(weight, 1e-4));
    return vec4<f32>(light / alpha, alpha * seen * kind.y);
}

/// What the high island wears on a fair day, seen from near (`targets/target_midday_ridge.jpg`):
/// a bank of cumulus over the whole of its mountains, its base flat at the height where the
/// trade wind's air condenses, just touching the highest summit, its top towers of very
/// different heights, the tallest over the middle. The slopes and every other peak stand clear
/// below it. (It came down to 950 m and wrapped the mountain: from Moorea Tahiti was a flat
/// slab with a row of cones on it, its skyline gone.)
fn cap_density(p: vec3<f32>, detailed: bool) -> f32 {
    let above = p.y - CAP_LOW;
    if above <= -60.0 || above >= CAP_TALL {
        return 0.0;
    }
    // Over the mountains' mass: the land's height, smoothed over a few kilometres
    let reach = 2400.0;
    let mass = (ground_at(p.xz + vec2<f32>(reach, reach * 0.3)) + ground_at(p.xz - vec2<f32>(reach, reach * 0.3))
        + ground_at(p.xz + vec2<f32>(-reach * 0.3, reach)) + ground_at(p.xz - vec2<f32>(-reach * 0.3, reach))) * 0.25;
    let body = saturate((mass - 300.0) / 600.0);
    if body <= 0.0 {
        return 0.0;
    }
    // Its towers: how high the cloud stands here
    let drift = vec2<f32>(globals.time * 1.5, 0.0);
    let big = noise2((p.xz + drift) / 5200.0 + 3.7);
    let mid = noise2((p.xz + drift) / 2100.0 + 11.3);
    let heaps = smoothstep(0.25, 0.85, big) * 0.65 + mid * 0.35;
    let middle = smoothstep(700.0, 1500.0, mass);
    let top = CAP_TALL * body * (0.1 + 0.3 * heaps + 0.6 * middle * (0.35 + 0.65 * big));
    // Metres into the cloud from its top and sides, then out and in again by the bulges a
    // cumulus is made of at every size
    var d = (top - above) * 0.55;
    if d <= -330.0 {
        return 0.0;
    }
    let rise = vec3<f32>(0.0, -globals.time * 2.5, 0.0);
    let bulges = textureSampleLevel(detail_texture, detail_sampler, (p + rise) / 3400.0, select(2.0, 0.0, detailed));
    d += (bulges.r - 0.5) * 680.0 * body;
    if detailed && d < 400.0 {
        let fine = textureSampleLevel(detail_texture, detail_sampler, (p + rise) / 1250.0 + vec3<f32>(0.31, 0.12, 0.73), 0.0);
        d += (fine.r - 0.5) * 240.0;
    }
    // (the base ragged by a few tens of metres)
    return saturate(d / 130.0) * smoothstep(0.0, 90.0, above + 60.0 * bulges.g);
}

/// The cloud over the high island: the tall tower from afar, the cap on its summits from near, the
/// one fading into the other as the canoe comes closer (by night: between chapters).
fn tower(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32, jitter: f32) -> vec4<f32> {
    let cap = extent.w;
    if cap <= 0.0 {
        return tall_tower(eye, ray, t_scene, jitter);
    }
    let near = cap_of_cloud(eye, ray, t_scene, jitter) * vec4<f32>(1.0, 1.0, 1.0, cap);
    if cap >= 1.0 {
        return near;
    }
    let far = tall_tower(eye, ray, t_scene, jitter) * vec4<f32>(1.0, 1.0, 1.0, 1.0 - cap);
    let alpha = near.a + far.a * (1.0 - near.a);
    return vec4<f32>((near.rgb * near.a + far.rgb * far.a * (1.0 - near.a)) / max(alpha, 1e-4), alpha);
}

fn cap_of_cloud(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32, jitter: f32) -> vec4<f32> {
    let reach = extent.x * 1.95;
    let centre = place.xy + extent.yz * 0.5;
    let low = vec3<f32>(centre.x - reach, CAP_LOW - 80.0, centre.y - reach);
    let high = vec3<f32>(centre.x + reach, CAP_LOW + CAP_TALL, centre.y + reach);
    let span = box_span(eye, ray, low, high);
    let t0 = span.x;
    let t1 = min(span.y, t_scene);
    if t1 <= t0 {
        return vec4<f32>(0.0);
    }
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let cos_theta = dot(ray, towards_sun);
    let phase = max(mix(henyey_greenstein(cos_theta, 0.55), henyey_greenstein(cos_theta, -0.2), 0.35), 0.6 / 12.566);
    let middle = vec3<f32>(place.x, mix(place.z, place.w, 0.5), place.y);
    let sunlight = sunlight_at(middle, towards_sun);
    let sky_above = sunlight * vec3<f32>(0.50, 0.62, 0.86) * 0.6;
    let sea_below = sunlight * vec3<f32>(0.16, 0.22, 0.30) * 0.35;
    // (the nearer, the finer: from the far sea it is a few pixels tall)
    let steps = 48;
    let dt = (t1 - t0) / f32(steps);
    let sigma = 0.0032;
    let light_step = 650.0;
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var t = t0 + dt * jitter;
    var t_first = -1.0;
    for (var i = 0; i < steps; i++) {
        let p = eye + ray * t;
        t += dt;
        let d = cap_density(p, true);
        if d <= 0.0 {
            continue;
        }
        if t_first < 0.0 {
            t_first = t;
        }
        var optical = 0.0;
        for (var j = 1; j <= 3; j++) {
            optical += cap_density(p + towards_sun * (light_step * f32(j)), false);
        }
        let tau = optical * light_step * sigma;
        // (what is scattered on and on inside: less of it in a cap, whose shaded side and base
        // are grey-blue on a photograph, half as bright as its tops)
        let sun_through = exp(-tau) + 0.3 * exp(-tau * 0.22);
        let h = saturate((p.y - place.z) / (place.w - place.z));
        let powder = 1.0 - exp(-d * 5.0);
        // (the base in the shade of all that stands on it)
        let ambient = mix(sea_below, sky_above, smoothstep(0.0, 0.35, h));
        var scattered = (sunlight * sun_through * phase * 12.566 * mix(0.55, 1.0, powder) * 0.8 + ambient)
            * 0.62;
        // Lightning in its heart
        scattered += vec3<f32>(0.7, 0.8, 1.0) * kind.z * 2.5 * exp(-length(p.xz - place.xy) / (extent.x * 0.6)) * (1.0 - h);
        let through = exp(-d * sigma * dt);
        light += transmittance * scattered * (1.0 - through);
        transmittance *= through;
        if transmittance < 0.02 {
            break;
        }
    }
    let alpha = 1.0 - transmittance;
    if alpha < 0.004 {
        return vec4<f32>(0.0);
    }
    var colour = light / alpha;
    // Far off it pales into the air it is seen through
    let seen = through_haze(max(t_first, t0), mix(place.z, place.w, 0.6));
    colour = mix(haze.rgb, colour, seen);
    return vec4<f32>(colour, alpha * mix(0.75, 1.0, seen) * kind.y);
}

// ---------------------------------------------------------------- the squall

/// The squall at a map point: x density (0 to 1), y how light it is there (0 the black of its
/// base, 1 the white of rain and spray).
fn squall_at(p: vec3<f32>) -> vec2<f32> {
    let dir = place.zw;
    let rel = p.xz - place.xy;
    // (s: metres ahead of the front; u: along it)
    let s = dot(rel, dir);
    let u = dot(rel, vec2<f32>(-dir.y, dir.x));
    let top = extent.x;
    let y = p.y;
    if y >= top || y < 0.0 {
        return vec2<f32>(0.0);
    }
    // The shelf: the cloud's leading edge runs out ahead of the rain, low and laminar
    let nose = 900.0 * exp(-pow((y - 650.0) / 330.0, 2.0)) + 500.0 * smoothstep(1200.0, top, y);
    let w = vec3<f32>(u, y, s);
    let rag = (noise3(w / 1100.0 + vec3<f32>(globals.time * 0.012, 0.0, 0.0)) - 0.5) * 700.0 + (noise3(w / 310.0) - 0.5) * 220.0;
    let fine = (noise3(w / 120.0 + vec3<f32>(0.0, globals.time * 0.02, 0.0)) - 0.5) * 90.0;
    let inside = nose + rag + fine - s;
    if inside <= 0.0 {
        return vec2<f32>(0.0);
    }
    let edge = saturate(inside / 150.0);
    // Cloud above its base, rain below it: shafts of it, thick and thin along the front
    let base = 420.0 + 160.0 * noise2(vec2<f32>(u, s) / 900.0);
    let cloud = smoothstep(base - 120.0, base + 160.0, y);
    let shafts = 0.25 + 0.75 * smoothstep(0.3, 0.75, noise2(vec2<f32>(u / 650.0, s / 2200.0 + globals.time * 0.01)));
    let streak = 0.8 + 0.2 * noise2(vec2<f32>(u / 45.0 + y * 0.012, s / 300.0));
    // (the rain begins a little behind the shelf's lip)
    let rain = smoothstep(350.0, 900.0, inside) * shafts * streak * 0.5;
    // A white line at its foot: rain and spray beaten off the sea
    let foot = smoothstep(45.0, 0.0, y) * smoothstep(350.0, 600.0, inside) * (1.0 - smoothstep(900.0, 1500.0, inside)) * 0.3;
    let roof = 1.0 - smoothstep(top - 700.0, top, y + rag * 0.4);
    let density = edge * roof * max(mix(rain, 1.0, cloud), foot);
    // Black under the shelf, paler up its face and in the rain
    // (deeper in, darker: its own bulk between it and the sky)
    let deep = saturate(inside / 2500.0);
    let dark = 0.06 + 0.5 * smoothstep(1300.0, top, y) * (1.0 - 0.6 * deep) + 0.08 * (1.0 - edge);
    let light = mix(mix(0.2, 0.3, shafts) * (1.0 - 0.4 * deep), dark, cloud);
    return vec2<f32>(density, mix(light, 0.42, foot * (1.0 - cloud)));
}

fn squall(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32, jitter: f32) -> vec4<f32> {
    let dir = place.zw;
    let side = vec2<f32>(-dir.y, dir.x);
    // The box in the front's own axes (u along, y up, s ahead)
    let rel = eye.xz - place.xy;
    let e = vec3<f32>(dot(rel, side), eye.y, dot(rel, dir));
    let r = vec3<f32>(dot(ray.xz, side), ray.y, dot(ray.xz, dir));
    let span = box_span(e, r, vec3<f32>(-extent.z, 0.0, -extent.y), vec3<f32>(extent.z, extent.x, 1900.0));
    let t0 = span.x;
    let t1 = min(min(span.y, t_scene), t0 + 6500.0);
    if t1 <= t0 {
        return vec4<f32>(0.0);
    }
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let sunlight = sunlight_at(vec3<f32>(place.x, 1500.0, place.y), towards_sun);
    // (lit by the sky more than the sun: slate, a little green in the rain)
    let bright = dot(sunlight, vec3<f32>(0.2126, 0.7152, 0.0722)) * 1.6;
    let cloud_light = bright * vec3<f32>(0.72, 0.82, 1.0);
    let rain_light = bright * vec3<f32>(0.80, 0.90, 0.98);
    let steps = 36;
    let dt = (t1 - t0) / f32(steps);
    let sigma = 0.0034;
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var t = t0 + dt * jitter;
    var t_first = -1.0;
    for (var i = 0; i < steps; i++) {
        let p = eye + ray * t;
        t += dt;
        let s = squall_at(p);
        if s.x <= 0.0 {
            continue;
        }
        if t_first < 0.0 {
            t_first = t;
        }
        var shade = mix(cloud_light, rain_light, smoothstep(0.25, 0.5, s.y)) * s.y;
        shade += vec3<f32>(0.75, 0.82, 1.0) * kind.z * 1.6 * smoothstep(300.0, 1500.0, p.y);
        let through = exp(-s.x * sigma * dt);
        light += transmittance * shade * (1.0 - through);
        transmittance *= through;
        if transmittance < 0.02 {
            break;
        }
    }
    let alpha = 1.0 - transmittance;
    if alpha < 0.004 {
        return vec4<f32>(0.0);
    }
    var colour = light / alpha;
    let seen = through_haze(max(t_first, t0), 900.0);
    colour = mix(haze.rgb, colour, seen);
    return vec4<f32>(colour, alpha * kind.y);
}

// ---------------------------------------------------------------- the sea of cloud

/// A billow: rounded on top, creased between (0 to 1).
fn billow(p: vec2<f32>) -> f32 {
    let n = noise2(p);
    return 1.0 - abs(2.0 * n - 1.0);
}

/// Heaps: the rounded tops of cumulus packed side by side, as a sea of cloud is made (0 to 1):
/// a dome in each cell of a jittered grid (`p` in cells), its own size and height, the highest
/// of its neighbours' and its own; between them, creases. `tall`: how far a few of them stand
/// above the rest (0 all alike, 1 one in four or so twice the others).
fn heaps(p: vec2<f32>, tall: f32) -> f32 {
    // (the four cells nearest: the domes are kept within reach of them, centred in their
    // cell's middle half and no wider than three quarters of a cell)
    let base = floor(p - 0.5);
    var best = 0.0;
    for (var j = 0; j <= 1; j++) {
        for (var i = 0; i <= 1; i++) {
            let c = base + vec2<f32>(f32(i), f32(j));
            let n = hash4(c);
            let centre = c + 0.25 + 0.5 * n.xy;
            let size = 0.5 + 0.28 * n.z;
            let d = length(p - centre) / size;
            let r = n.w;
            let height = mix(0.6 + 0.4 * r, 0.45 + 0.55 * r * r * r * 1.8, tall);
            // (rounded over, its sides sloping into the next: not a hemisphere's wall)
            let dome = pow(max(1.0 - d * d, 0.0), 0.8) * height;
            best = max(best, dome);
        }
    }
    return best;
}

/// The highest the sea of cloud's crests stand at `xz`: piled against the high island by the
/// trade wind (`place.x` over its middle, `place.zw`), lower out to sea by `extent.x` (half of
/// that `extent.y` metres out), so the far islands' teeth stand out of it.
fn floor_top(xz: vec2<f32>) -> f32 {
    let d = length(xz - place.zw) / extent.y;
    return place.x - extent.x * (1.0 - exp(-d * d * 0.69));
}

/// The top of the cloud at `xz`, as an altitude: long low swells of it, heaped with cumulus
/// tops of a kilometre or so (a few standing well above the rest) and, here and there, of a
/// few hundred metres. (`fine`: with those; the march's coarse form leaves them out.)
fn cloud_top(xz: vec2<f32>, fine: bool) -> f32 {
    let q = xz + vec2<f32>(globals.time * 2.0, globals.time * 0.7);
    let rot = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    // (the heaps' cells warped a little, so they do not line up)
    let warp = vec2<f32>(noise2(q / 2100.0), noise2(q / 2100.0 + 9.0)) * 900.0;
    // (where the big heaps crowd and where the floor lies flat between them)
    let crowd = smoothstep(0.25, 0.75, noise2(q / 5200.0 + 3.0));
    var h = 0.3 * noise2(q / 7400.0) + 0.5 * heaps(rot * (q + warp) / 1250.0, 1.0) * mix(0.45, 1.0, crowd);
    if fine {
        // (the smaller heaps stand on the big ones' shoulders, not in every hollow)
        h += 0.13 * heaps((q - warp) / 420.0 + vec2<f32>(5.0, 2.0), 0.8) * smoothstep(0.15, 0.5, h);
    } else {
        h += 0.08;
    }
    return floor_top(xz) - place.y * (1.0 - h);
}

/// The small heaps on the big ones, as height in metres: puffs of a hundred metres and of
/// thirty, rounded, packed (drawn in the shading only).
fn cauliflower(q: vec2<f32>) -> f32 {
    let rot = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    // (lumpy in patches, smoother between: a sea of cloud is not one texture)
    let patchy = 0.35 + 0.65 * smoothstep(0.2, 0.8, noise2(q / 900.0 + vec2<f32>(4.0, 8.0)));
    return patchy * (12.0 * heaps(rot * q / 140.0 + vec2<f32>(2.7, 9.1), 0.9) + 5.0 * heaps(q / 50.0 + vec2<f32>(6.3, 1.9), 0.6));
}

/// How dense the sea of cloud is at `p`, `below` metres under its top there: a soft skin a few
/// tens of metres thick, eaten into by small round puffs, so its edges are fluffy and the
/// light goes a little way into it.
fn sea_skin(p: vec3<f32>, below: f32, close: bool) -> f32 {
    let w = p + vec3<f32>(globals.time * 2.0, globals.time * 0.6, globals.time * 0.7);
    var puff = noise3(w / 34.0);
    if close {
        puff = puff * 0.62 + noise3(w / 12.0 + vec3<f32>(4.1, 2.3, 7.7)) * 0.38;
    }
    return saturate((below - 26.0 * (1.0 - puff) + 4.0) / 22.0);
}

/// The light on the sea of cloud's top at `p`, seen along `ray`: `normal` the heaps' form
/// there, `fine` with the cauliflower on it too, `crease` 0 in the creases between its puffs
/// to 1 on their tops.
fn cloud_sea_light(p: vec3<f32>, normal: vec3<f32>, fine: vec3<f32>, crease: f32, ray: vec3<f32>, h0: f32) -> vec3<f32> {
    let towards_sun = lights.directional_lights[0].direction_to_light;
    // (its light white, a little warm: the low sun's orange taken mostly out of it, as the eye
    // takes it out of anything so white)
    let sun_raw = sunlight_at(p, towards_sun);
    let sun_grey = dot(sun_raw, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sunlight = mix(vec3<f32>(sun_grey) * vec3<f32>(1.05, 1.0, 0.92), sun_raw, 0.45);
    // Long soft shadows in the folds: the crests between here and the sun, along the light
    // (a sun 20 degrees up throws a 150 m heap's shadow 400 m)
    let flat_sun = normalize(vec3<f32>(towards_sun.x, max(towards_sun.y, 0.05), towards_sun.z));
    var shadow = 1.0;
    for (var k = 1; k <= 4; k++) {
        let along = 55.0 * f32(k * k);
        let ahead = p + flat_sun * along;
        let over = cloud_top(ahead.xz, k == 1) - ahead.y;
        shadow = min(shadow, saturate(1.0 - over / (45.0 + along * 0.4)));
    }
    // (a cloud's shadow on cloud is soft and never deep: the light goes through its edges)
    shadow = mix(0.25, 1.0, shadow * shadow * (3.0 - 2.0 * shadow));
    // A cloud's terminator is soft: light goes into it and comes out round the side
    // (the small puffs take a little of the sun and most of the sky: lit from above they
    // read as the bumps they are, where a low sun alone made dimples of them)
    let ndl = dot(normalize(mix(normal, fine, 0.75)), towards_sun);
    let diffuse = pow(saturate((ndl + 0.3) / 1.3), 1.6) * mix(0.72, 1.0, crease);
    // (light that went in on the lit side and comes out of the shaded one, warm-white; the
    // more cloud below, the more)
    let depth = saturate((floor_top(p.xz) - h0) / place.y);
    let through = sunlight * vec3<f32>(1.0, 0.97, 0.94) * 0.15 * (1.0 - 0.5 * depth);
    // The sky's blue from above, less in the hollows
    let sky_light = sunlight * vec3<f32>(0.34, 0.47, 0.86) * (0.14 + 0.3 * saturate(fine.y) * fine.y) * mix(0.75, 1.0, crease) * (1.0 - 0.4 * depth);
    var colour = sunlight * 1.0 * diffuse * shadow + through + sky_light;
    // Silver at the rims toward the sun
    let rim = pow(1.0 - saturate(dot(fine, -ray)), 3.0);
    colour += sunlight * pow(saturate(dot(ray, towards_sun) * 0.5 + 0.5), 4.0) * rim * 0.5 * shadow;
    return colour;
}

/// Mist torn off the cloud where it laps round a summit: rags drawn up the slope and
/// streaming off downwind, in front of the rock along `ray`, which meets it at `t_scene`.
fn sea_wisps(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32) -> vec4<f32> {
    let g = eye + ray * t_scene;
    let floor_here = cloud_top(g.xz, false);
    let over = g.y - floor_here;
    if over < -40.0 || over > 240.0 || t_scene > 20000.0 {
        return vec4<f32>(0.0);
    }
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let sun_raw = sunlight_at(g, towards_sun);
    let sun = mix(vec3<f32>(dot(sun_raw, vec3<f32>(0.2126, 0.7152, 0.0722))), sun_raw, 0.45);
    let veil = sun * 0.95 + sun * vec3<f32>(0.34, 0.47, 0.86) * 0.35;
    let wind = vec2<f32>(0.8, 0.6);
    // (the last 160 m of the ray before the rock, in five steps; the floor under them taken
    // as level)
    let span = min(160.0, t_scene);
    let dt = span / 5.0;
    var transmittance = 1.0;
    for (var i = 0; i < 5; i++) {
        let p = eye + ray * (t_scene - span + dt * (f32(i) + 0.5));
        let up = p.y - floor_here;
        let along = dot(p.xz, wind);
        let across = dot(p.xz, vec2<f32>(-wind.y, wind.x));
        let w = vec3<f32>(along / 320.0 - globals.time * 0.03, across / 45.0, p.y / 40.0);
        let rag = noise3(w) * 0.6 + noise3(w * vec3<f32>(3.0, 2.2, 2.2) + vec3<f32>(3.1, 1.7, 5.3)) * 0.4;
        let density = exp(-max(up, 0.0) / 35.0) * smoothstep(0.55, 0.85, rag);
        transmittance *= exp(-density * 0.01 * dt);
    }
    return vec4<f32>(veil, (1.0 - transmittance) * smoothstep(0.0, 300.0, t_scene));
}

fn cloud_sea(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32) -> vec4<f32> {
    let top = max(place.x, floor_top(eye.xz)) + 10.0;
    let towards_sun = lights.directional_lights[0].direction_to_light;
    if eye.y <= cloud_top(eye.xz, false) - 0.1 * place.y {
        return vec4<f32>(0.0);
    }
    var wisp = vec4<f32>(0.0);
    if t_scene < 1e8 {
        wisp = sea_wisps(eye, ray, t_scene);
    }
    // From above the highest crest: straight down to it first
    var t = 0.0;
    if eye.y > top {
        if ray.y >= -1e-4 {
            return vec4<f32>(wisp.rgb, wisp.a * kind.y);
        }
        t = (eye.y - top) / -ray.y;
    }
    var hit = false;
    var t_before = t;
    for (var i = 0; i < 56; i++) {
        let p = eye + ray * t;
        // (the march follows the coarse heaps only, raised by the skin's depth; the finer
        // form is found in the skin below)
        let above = p.y - (cloud_top(p.xz, false) + 12.0);
        if above < 0.0 {
            hit = true;
            break;
        }
        if p.y > top && ray.y >= 0.0 {
            break;
        }
        t_before = t;
        // (as far as the cloud is below, less when the ray grazes it; never so far as to step
        // over a crest; the search after closes in on the surface)
        t += clamp(above * 0.8 / max(-ray.y, 0.12), 25.0 + t * 0.004, 90.0 + t * 0.08);
        if t > 220000.0 {
            // The far horizon: the sea of cloud itself, flat
            hit = ray.y < 0.0;
            break;
        }
    }
    if !hit {
        // (past the last step and still going down: the floor at the horizon, in the haze)
        if ray.y < 0.0 && t_scene > 1e8 {
            let sun_far = sunlight_at(eye + ray * 150000.0, towards_sun);
            return vec4<f32>(sun_far * vec3<f32>(0.62, 0.72, 0.9) * 1.05, kind.y);
        }
        return vec4<f32>(wisp.rgb, wisp.a * kind.y);
    }
    // (where the ray first meets the coarse form, closely)
    var a = t_before;
    var b = t;
    for (var k = 0; k < 7; k++) {
        let m = 0.5 * (a + b);
        let pm = eye + ray * m;
        if pm.y - (cloud_top(pm.xz, false) + 12.0) < 0.0 { b = m; } else { a = m; }
    }
    t = b;
    if a > t_scene {
        return vec4<f32>(wisp.rgb, wisp.a * kind.y);
    }
    // The light, once, where the ray comes to the cloud: the top's own shading (its form,
    // its shadows), with a cauliflower of small heaps on it near the eye, in the shading alone
    let near = t < 25000.0;
    let close = t < 3000.0;
    let p_hit = eye + ray * t;
    let h = cloud_top(p_hit.xz, near);
    let e = 8.0 + t * 0.008;
    let hx = cloud_top(p_hit.xz + vec2<f32>(e, 0.0), near);
    let hz = cloud_top(p_hit.xz + vec2<f32>(0.0, e), near);
    let qc = p_hit.xz + vec2<f32>(globals.time * 2.0, globals.time * 0.7);
    var c0 = 0.0;
    var cx = 0.0;
    var cz = 0.0;
    if t < 7000.0 {
        let curd = 1.0 - smoothstep(1500.0, 7000.0, t);
        c0 = cauliflower(qc) * curd;
        cx = cauliflower(qc + vec2<f32>(e, 0.0)) * curd;
        cz = cauliflower(qc + vec2<f32>(0.0, e)) * curd;
    }
    let normal = normalize(vec3<f32>(h - hx, e * 0.32, h - hz));
    let fine = normalize(vec3<f32>(h - hx + c0 - cx, e * 0.32, h - hz + c0 - cz));
    // (0 in the creases between puffs, 1 on their tops; far off, where there are none, 1)
    let far_off = smoothstep(1500.0, 7000.0, t);
    let crease = mix(saturate(c0 / 9.0), 1.0, far_off);
    let lit = cloud_sea_light(p_hit, normal, fine, crease, ray, h);
    // Through the skin: from a little before the coarse form, in steps that grow with
    // distance, until it is opaque or the ground is met. (The top is taken as the plane it
    // makes where the ray comes to it: the skin is a few tens of metres of the ray but where
    // it grazes)
    let slope = vec2<f32>(hx - h, hz - h) / e;
    let dt = clamp(t * 0.005, 5.0, 70.0) / max(sqrt(abs(ray.y)), 0.4);
    var tt = max(a - dt, 0.0);
    var transmittance = 1.0;
    var colour = vec3<f32>(0.0);
    for (var i = 0; i < 10; i++) {
        if tt > t_scene {
            break;
        }
        let p = eye + ray * tt;
        let below = h + dot(slope, p.xz - p_hit.xz) - p.y;
        if below > -30.0 {
            var density = 1.0;
            if near {
                density = sea_skin(p, below, close);
            } else {
                density = saturate((below + 8.0) / 20.0);
            }
            if density > 0.001 {
                // (deeper in, the light that reaches it is the cloud's own, dimmer and bluer)
                let inner = exp(-max(below, 0.0) / 70.0);
                let shade = mix(lit * vec3<f32>(0.62, 0.68, 0.8), lit, inner);
                let through = exp(-density * 0.09 * dt);
                colour += transmittance * shade * (1.0 - through);
                transmittance *= through;
                if transmittance < 0.02 {
                    break;
                }
            }
        }
        tt += dt;
    }
    // (what the steps did not reach is the cloud's body, opaque, unless the ground is nearer)
    if tt <= t_scene {
        colour += transmittance * lit * vec3<f32>(0.7, 0.75, 0.86);
        transmittance = 0.0;
    } else {
        // (and ground that is under the cloud's top is inside it: hidden but for a ragged
        // margin where it comes out)
        let g = eye + ray * t_scene;
        let torn = noise2(g.xz / 45.0 + globals.time * 0.04) * 0.7 + noise2(g.xz / 13.0) * 0.3;
        let inside = smoothstep(0.0, 25.0 + 70.0 * torn, h + dot(slope, g.xz - p_hit.xz) - g.y);
        colour += transmittance * inside * lit * vec3<f32>(0.8, 0.84, 0.92);
        transmittance *= 1.0 - inside;
    }
    let alpha = 1.0 - transmittance;
    if alpha < 0.004 {
        return vec4<f32>(wisp.rgb, wisp.a * kind.y);
    }
    colour /= alpha;
    // Far off it goes into the air: paler, bluer, toward the horizon
    let sun_raw = sunlight_at(eye + ray * t, towards_sun);
    let seen = exp(-t / 90000.0);
    colour = mix(sun_raw * vec3<f32>(0.62, 0.72, 0.9) * 1.05, colour, seen);
    // (the mist in front of a rock that stands out of the cloud)
    let out = mix(colour, wisp.rgb, wisp.a);
    return vec4<f32>(out, (alpha + wisp.a * (1.0 - alpha)) * kind.y);
}

// ---------------------------------------------------------------- the haze

/// Haze, rain and murk: how much of the view along `ray` the air hides, out to `distance`. The
/// haze thins with height (`place.x` its scale height), so the horizon goes before the zenith.
fn haze_between(eye: vec3<f32>, ray: vec3<f32>, distance: f32) -> f32 {
    let k = 3.0 / haze.w;
    let b = 1.0 / place.x;
    let slope = ray.y * b;
    var optical: f32;
    if abs(slope * distance) < 1e-3 {
        optical = k * distance * exp(-max(eye.y, 0.0) * b);
    } else {
        optical = k * exp(-max(eye.y, 0.0) * b) * (1.0 - exp(-slope * distance)) / slope;
    }
    return 1.0 - exp(-max(optical, 0.0));
}

fn haze_veil(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32) -> vec4<f32> {
    // To what the prepass has, the sea, or as far as the air goes
    var distance = min(t_scene, 400000.0);
    if ray.y < -1e-4 {
        distance = min(distance, max(eye.y, 0.0) / -ray.y);
    }
    // (on a clear day it begins far off, as the physical air's haze does: see
    // `AtmosphereSettings::aerial_view_onset`; close weather hides what is near)
    let onset = 18000.0 * smoothstep(40000.0, 120000.0, haze.w);
    distance = distance * distance / (distance + onset);
    let hidden = haze_between(eye, ray, distance);
    if hidden < 0.003 {
        return vec4<f32>(0.0);
    }
    // Brighter towards a low sun, and a flash lights it all from within
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let glow = pow(saturate(dot(ray, towards_sun)), 8.0) * (1.0 - extent.x) * smoothstep(0.35, 0.0, towards_sun.y);
    var colour = haze.rgb * (1.0 + 0.8 * glow) + vec3<f32>(1.0, 0.75, 0.5) * glow * 0.12;
    colour += vec3<f32>(0.6, 0.7, 1.0) * kind.z * (0.5 + 0.8 * saturate(ray.y + 0.3));
    return vec4<f32>(colour, hidden * kind.y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let shift = vec3<f32>(origin.x, 0.0, origin.y);
    let eye = view.world_position + shift;
    let ray = normalize(in.world_position.xyz - view.world_position);
    var t_scene = 1e9;
@if(DEPTH_PREPASS) {
    let depth = prepass_depth(in.position, 0u);
    if depth > 0.0 {
        let uv = in.position.xy / view.viewport.zw;
        let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
        let w = view.world_from_clip * clip;
        t_scene = length(w.xyz / w.w - view.world_position);
    }
}
    let jitter = hash3(vec3<f32>(in.position.xy, 3.17 + fract(globals.time)));
    var out = vec4<f32>(0.0);
    let which = i32(kind.x + 0.5);
    if which == 0 {
        out = tower(eye, ray, t_scene, jitter);
    } else if which == 1 {
        out = squall(eye, ray, t_scene, jitter);
    } else if which == 2 {
        out = cloud_sea(eye, ray, t_scene);
    } else {
        out = haze_veil(eye, ray, t_scene);
    }
    if out.a <= 0.003 {
        discard;
    }
    let colour = select(min(out.rgb, vec3<f32>(4000.0)), vec3<f32>(0.0), out.rgb != out.rgb);
    return vec4<f32>(colour, saturate(out.a));
}
