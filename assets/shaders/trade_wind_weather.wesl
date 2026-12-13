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
/// A square of the sea of cloud that repeats, grown as a solid shape (`docs/trade_wind/grow_cloudsea.py`):
/// how far its surface is, 1 for half a kilometre, negative inside.
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var sea_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var sea_sampler: sampler;
/// The cumulus' own noise (`trade_wind_cumulus.wesl`). r: heads on heads, g: the same finer, b: smooth swirls.
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var puff_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var puff_sampler: sampler;
/// What the story has cut into the sea of cloud. 0 to 3: the middle of a canyon from its head to its
/// mouth, two points (x, z) to a vector. 4: its half width, how deep it is cut at its head and at its
/// mouth, whether there is one. 5: where the cloud ends (a point of the edge, and the way out).
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var<uniform> carve: array<vec4<f32>, 6>;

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
    // (the shelf is laid up in plates, one jutting over the next, worn smooth by the air that runs up it;
    // over it the cloud boils up in heads)
    let shelf = smoothstep(260.0, 420.0, y) * smoothstep(1500.0, 1000.0, y);
    let rung = fract(y / 150.0 + 0.9 * noise2(vec2<f32>(u / 2600.0, s / 1500.0)) + 0.25 * noise2(vec2<f32>(u / 420.0, 3.0)));
    let plates = (smoothstep(0.0, 0.75, rung) - smoothstep(0.82, 1.0, rung) - 0.45) * 210.0 * shelf;
    let heads = (textureSampleLevel(detail_texture, detail_sampler, (w + vec3<f32>(0.0, -globals.time * 6.0, 0.0)) / 2600.0, 0.0).r - 0.5) * 1150.0 * smoothstep(1100.0, 1900.0, y);
    let fine = (noise3(w / 120.0 + vec3<f32>(0.0, globals.time * 0.02, 0.0)) - 0.5) * 90.0 * (1.0 - 0.6 * shelf) + plates + heads;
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
    let dark = 0.035 + 0.62 * smoothstep(1250.0, top * 0.86, y) * (1.0 - 0.6 * deep) + 0.07 * (1.0 - edge) + 0.05 * shelf * smoothstep(0.35, 0.85, rung);
    // (the rain is the slate of the cloud over it, lighter only where a shaft of it is thin)
    let light = mix(mix(0.15, 0.085, shafts) * (1.0 - 0.45 * deep), dark, cloud);
    return vec2<f32>(density, mix(light, 0.5, saturate(foot * 2.4) * (1.0 - cloud)));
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
        var shade = mix(rain_light, cloud_light, smoothstep(400.0, 700.0, p.y)) * s.y;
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

/// The square's side and height in metres, its texel, and the height in it where the banks' crests are
/// (a tower stands half a kilometre over them, the valleys lie as far under).
const SEA_SIDE: f32 = 18000.0;
const SEA_TALL: f32 = 1620.0;
const SEA_TEXEL: f32 = 45.0;
const SEA_CREST: f32 = 1050.0;
const SEA_OVER: f32 = 620.0;

/// The altitude of the sea of cloud's crests at `xz`: piled against the high island by the trade wind
/// (`place.x` over its middle, `place.zw`), lower out to sea by `extent.x` (half of that `extent.y`
/// metres out), so the far islands' teeth stand out of it.
fn floor_top(xz: vec2<f32>) -> f32 {
    let d = length(xz - place.zw) / extent.y;
    return place.x - extent.x * (1.0 - exp(-d * d * 0.69));
}

/// Metres to the grown square's surface at `y` metres up in it.
fn sea_tile(q: vec2<f32>, y: f32) -> f32 {
    let j = clamp(y, SEA_TEXEL * 0.5, SEA_TALL - SEA_TEXEL * 0.5);
    let at = vec3<f32>(q.x / SEA_SIDE, j / SEA_TALL, q.y / SEA_SIDE);
    return textureSampleLevel(sea_texture, sea_sampler, at, 0.0).r * 500.0 + y - j;
}

/// Smooth noise over the plan, 0 to 1, some three features to a turn of the noise's cube.
fn slow_noise(q: vec2<f32>) -> f32 {
    return textureSampleLevel(puff_texture, puff_sampler, vec3<f32>(q.x, 0.37, q.y), 2.0).b;
}

/// How much of the second square there is about `p` (see [`sea_body`]).
fn sea_mix(p: vec3<f32>) -> f32 {
    return smoothstep(0.44, 0.56, slow_noise((p.xz + vec2<f32>(2.0, 0.7) * globals.time) / 21000.0));
}

/// Metres outside the sea of cloud's smooth body at `p`, negative inside. `mixed`: [`sea_mix`] near there.
fn sea_body(p: vec3<f32>, mixed: f32) -> f32 {
    let q = p.xz + vec2<f32>(2.0, 0.7) * globals.time;
    let top = floor_top(p.xz);
    // (far out, where it lies low, it is flatter too)
    let tall = mix(0.72, 1.0, saturate((top - place.x) / extent.x + 1.0));
    var y = (p.y - top) / tall + SEA_CREST;
    var slack = tall;
    if carve[4].w > 0.0 {
        // A canyon: the same cloud let down, its heads on the canyon's walls
        var near = 1e12;
        var along = 0.0;
        for (var k = 0; k < 7; k++) {
            let both = carve[k / 2];
            let a = select(both.xy, both.zw, (k & 1) == 1);
            let b = select(both.zw, carve[(k + 1) / 2].xy, (k & 1) == 1);
            let ab = b - a;
            let s = saturate(dot(p.xz - a, ab) / dot(ab, ab));
            let off = p.xz - a - ab * s;
            let far = dot(off, off);
            if far < near {
                near = far;
                along = (f32(k) + s) / 7.0;
            }
        }
        let width = carve[4].x;
        if near < width * width * 4.0 {
            let r = sqrt(near) / width + (slow_noise(q / 2400.0) - 0.5) * 0.7;
            let cut = 1.0 - smoothstep(0.5, 1.4, r);
            y += cut * mix(carve[4].y, carve[4].z, along);
            slack *= mix(1.0, 0.5, 4.0 * cut * (1.0 - cut));
        }
        // And where it ends: a cliff of cloud, its heads tumbling down it
        let out = dot(p.xz - carve[5].xy, carve[5].zw) + (slow_noise(q / 8000.0 + 0.4) - 0.5) * 2400.0 + (slow_noise(q / 2100.0) - 0.5) * 600.0;
        if out > -900.0 {
            let past = smoothstep(-900.0, 900.0, out);
            y += 2600.0 * past * past;
            slack *= mix(1.0, 0.3, saturate(past * 4.0));
        }
    }
    // Two squares, the second larger and turned, each where the other is let down: none is seen twice
    var d = 1e6;
    if mixed < 0.97 {
        d = sea_tile(q, y) + 230.0 * mixed;
    }
    if mixed > 0.03 {
        let r = vec2<f32>(q.x * 0.6 + q.y * 0.8, q.y * 0.6 - q.x * 0.8) / 1.22 + 4100.0;
        d = min(d, sea_tile(r, (y - SEA_CREST) / 1.22 + SEA_CREST) * 1.22 + 230.0 * (1.0 - mixed));
    }
    // (its base, eight hundred metres under its crests)
    return max(d * slack, top - 800.0 - p.y);
}

/// The same with the heads that are smaller than its texels. x: metres outside; y: how far out the
/// heads stand here, 0 in a crease to 1.
fn sea_carved(p: vec3<f32>, d: f32, lod: f32, fine: bool) -> vec2<f32> {
    let still = p + vec3<f32>(2.2 * globals.time, -0.9 * globals.time, 0.8 * globals.time);
    let heads = textureSampleLevel(puff_texture, puff_sampler, still / 620.0, lod).r;
    var e = d + (0.47 - heads) * 104.0;
    if fine && lod < 2.6 && e < 30.0 && e > -60.0 {
        let small = textureSampleLevel(puff_texture, puff_sampler, still / 250.0 + vec3<f32>(0.3, 0.0, 0.7), lod + 1.2).g;
        let torn = textureSampleLevel(puff_texture, puff_sampler, still / 900.0, max(lod - 0.5, 0.0)).b;
        e += (0.5 - small) * 38.0 + max(torn - 0.5, 0.0) * 34.0;
    }
    return vec2<f32>(e, heads);
}

/// How far past the edge of the noise's reach a stride may not go.
const SEA_REACH: f32 = 72.0;

/// The sea of cloud: marched as the cumulus are, through clear air by the distance to it, then
/// through its first tens of metres, lit by what of the sun and the sky gets to it there.
fn cloud_sea(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32, jitter: f32) -> vec4<f32> {
    let far = 62000.0;
    let top = max(place.x, floor_top(eye.xz)) + SEA_OVER;
    var t = 0.0;
    if eye.y > top {
        if ray.y >= -1e-5 {
            return vec4<f32>(0.0);
        }
        t = (top - eye.y) / ray.y;
    }
    let t1 = min(t_scene, far);
    if t >= t1 {
        return vec4<f32>(0.0);
    }
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let cos_theta = dot(ray, towards_sun);
    let pixels = 0.5 * view.viewport.w * view.clip_from_view[1][1];
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var met = 0.0;
    var weight = 0.0;
    var outside = true;
    var last = 0.0;
    var lit = vec3<f32>(0.0);
    var lit_at = -1e9;
    // (whether the steps ran out with the ray still over the cloud)
    var spent = true;
    var mixed = 0.0;
    var mixed_at = -1e9;
    for (var i = 0; i < 72; i++) {
        if t >= t1 {
            spent = false;
            break;
        }
        let p = eye + ray * t;
        if p.y > top && ray.y >= 0.0 {
            spent = false;
            break;
        }
        let pixel = t / pixels;
        let least = max(8.0, t * 0.0085);
        if t - mixed_at > 250.0 + t * 0.03 {
            mixed_at = t;
            mixed = sea_mix(p);
        }
        let d = sea_body(p, mixed);
        if d > SEA_REACH + 30.0 {
            t += max((d - SEA_REACH) * mix(0.88, 1.0, jitter), least);
            outside = true;
            last = 0.0;
            continue;
        }
        let lod = max(log2(pixel / 3.2), 0.0);
        let e = sea_carved(p, d, lod, true);
        if e.x > 0.0 {
            last = max(e.x * 0.75, least) * mix(0.78, 1.0, jitter);
            t += last;
            outside = true;
            continue;
        }
        // (back to about where the surface is, after a long stride: see the cumulus)
        if outside && last > 16.0 {
            t -= min(-e.x, last * 0.92);
            outside = false;
            last = 0.0;
            continue;
        }
        outside = false;
        let dt = max(11.0, pixel * 2.2) * mix(0.8, 1.2, jitter);
        // (thinning out before what stands in it: a summit comes up through it)
        let density = saturate(-e.x / 38.0) * smoothstep(0.0, 1.0, (t_scene - t) / (90.0 + t * 0.012));
        // Its light, worked out where the ray comes in, and again some way on
        if t - lit_at > max(120.0, dt * 3.5) {
            lit_at = t;
            var tau = 0.0;
            var reach = 0.0;
            for (var j = 0; j < 5; j++) {
                let span = array<f32, 5>(30.0, 55.0, 120.0, 300.0, 820.0)[j];
                let at = p + towards_sun * (reach + span * mix(0.35, 0.65, jitter));
                reach += span;
                var v = sea_body(at, mixed);
                if j < 2 && t < 9000.0 && v < SEA_REACH + 30.0 {
                    v = sea_carved(at, v, lod + 0.6, false).x;
                }
                tau += saturate((8.0 - v) / 60.0) * span * 0.030;
                if tau > 5.0 || v > 900.0 {
                    break;
                }
            }
            let sunlight = sunlight_at(p, towards_sun) * 1.35;
            let luminance = dot(sunlight, vec3<f32>(0.2126, 0.7152, 0.0722));
            let low_sun = 1.0 - smoothstep(0.10, 0.42, towards_sun.y);
            // (the sun's light a little warm on it, the sky's lilac and blue, the two close in value:
            // nothing on a sea of cloud is grey)
            let cloud_sun = mix(sunlight, vec3<f32>(luminance) * vec3<f32>(1.03, 0.985, 0.925), 0.55);
            let above_air = dot(lights.directional_lights[0].color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) * view.exposure / 3.14159 * 1.35;
            let cloud_sky = mix(vec3<f32>(luminance) * vec3<f32>(0.60, 0.69, 1.03), above_air * 0.5 * saturate(towards_sun.y * 5.0 + 0.35) * vec3<f32>(0.62, 0.66, 1.04), low_sun);
            let open = clamp(0.42 + sea_body(p + vec3<f32>(0.0, 260.0, 0.0), mixed) / 450.0, 0.08, 1.0) * mix(0.55, 1.12, smoothstep(0.25, 0.7, e.y));
            let crease = mix(0.58, 1.08, smoothstep(0.2, 0.64, e.y));
            let phase_0 = mix(0.92, henyey_greenstein(cos_theta, 0.7) * 12.566, 0.34);
            let phase_1 = mix(1.0, henyey_greenstein(cos_theta, 0.35) * 12.566, 0.35);
            // Straight from the sun; what has bounced about in it and comes out warm wherever it is
            // thin (a crest before the sun glows, a wall of it lights up from behind); the sky. (With
            // the sun behind the eye nothing is in shade, and it is the creases and the hollows, which
            // light leaves by fewer ways, that give it its form)
            let sun = phase_0 * exp(-tau) * mix(0.74, 1.04, smoothstep(0.2, 0.6, e.y)) + (0.34 * phase_1 * exp(-tau * 0.38) + 0.13 * exp(-tau * 0.11)) * crease;
            lit = cloud_sun * sun * 0.235 + cloud_sky * open * 0.175;
        }
        // (and deep in it a bright, even white, from everywhere at once)
        let through = exp(-density * 0.062 * dt);
        let seen = transmittance * (1.0 - through);
        light += seen * lit;
        met += seen * t;
        weight += seen;
        transmittance *= through;
        if transmittance < 0.02 {
            transmittance = 0.0;
            spent = false;
            break;
        }
        t += dt;
    }
    // (a ray that grazed it for so long meets it soon after: a hole there showed the sea, a dark dust
    // along every far crest)
    if (spent && ray.y < 0.02 && t_scene > 20000.0) || (t >= far && t_scene > far && ray.y < 0.0) {
        if lit_at < 0.0 {
            let sun = sunlight_at(eye + ray * t, towards_sun) * 1.35;
            let grey = dot(sun, vec3<f32>(0.2126, 0.7152, 0.0722));
            lit = mix(sun, vec3<f32>(grey), 0.55) * vec3<f32>(0.40, 0.41, 0.47);
        }
        light += transmittance * lit;
        met += transmittance * t;
        weight += transmittance;
        transmittance = 0.0;
    }
    var alpha = 1.0 - transmittance;
    if alpha < 0.004 {
        return vec4<f32>(0.0);
    }
    met /= max(weight, 1e-4);
    var colour = light / max(alpha, 1e-4);
    // The air between: each bank further off is paler, bluer and softer, into the sky's own edge
    let sun_raw = sunlight_at(eye + ray * met, towards_sun) * 0.95;
    let haze = 1.0 - exp(-met / 46000.0);
    colour = mix(colour, mix(sun_raw, vec3<f32>(dot(sun_raw, vec3<f32>(0.2126, 0.7152, 0.0722))), 0.5) * vec3<f32>(0.60, 0.71, 0.90), haze);
    // (the last of it, along the horizon, thins into the sky behind it: no line is drawn there)
    alpha *= 1.0 - 0.92 * smoothstep(-0.028, 0.0, ray.y) * smoothstep(24000.0, 50000.0, met);
    return vec4<f32>(colour, alpha * kind.y);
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
    // (and in the rain it lets a stone's throw be seen clear: fog that began at the eye washed the
    // sea under her out with all the rest)
    let onset = 18000.0 * smoothstep(40000.0, 120000.0, haze.w) + 0.32 * haze.w * place.y
        + 0.10 * haze.w * (1.0 - smoothstep(15000.0, 40000.0, haze.w)) * (1.0 - place.y);
    distance = distance * distance / (distance + onset);
    let hidden = haze_between(eye, ray, distance);
    if hidden < 0.003 {
        return vec4<f32>(0.0);
    }
    // Brighter towards a low sun, and a flash lights it all from within
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let glow = pow(saturate(dot(ray, towards_sun)), 8.0) * (1.0 - extent.x) * smoothstep(0.35, 0.0, towards_sun.y);
    var colour = haze.rgb * (1.0 + 0.8 * glow) + vec3<f32>(1.0, 0.75, 0.5) * glow * 0.12;
    if place.y > 0.02 {
        colour *= mix(1.0, storm_sky(eye, ray, distance), place.y);
    }
    // In the cloud: white all round, and brighter the way the sun and the open sky are, which is the way
    // out; dim below
    let within = (1.0 - smoothstep(250.0, 1200.0, haze.w)) * (1.0 - place.y);
    if within > 0.0 {
        let up = normalize(towards_sun + vec3<f32>(0.0, 0.9, 0.0));
        let open = saturate(dot(ray, up) * 0.5 + 0.5);
        let billow = textureSampleLevel(detail_texture, detail_sampler, (eye + ray * 46.0 + vec3<f32>(0.0, -globals.time * 2.0, 0.0)) / 240.0, 0.0).r - 0.5;
        colour *= mix(1.0, (0.62 + 0.85 * open * open * open * open) * (1.0 + 0.22 * billow), within);
    }
    if kind.z > 0.001 {
        colour += flash_between(eye, ray, distance) / max(hidden, 0.04);
    }
    return vec4<f32>(colour, hidden * kind.y);
}

/// How light the murk of a storm is along `ray`, beside its mean: torn cloud tearing past low overhead,
/// and curtains of rain standing off, one behind the other. (One grey all over, it was no weather but
/// a want of it)
fn storm_sky(eye: vec3<f32>, ray: vec3<f32>, distance: f32) -> f32 {
    let wind = place.zw * globals.time;
    var tone = 1.0;
    let ceiling = 190.0;
    if ray.y > 0.02 && eye.y < ceiling {
        let t = (ceiling - eye.y) / ray.y;
        let p = eye.xz + ray.xz * t - wind * 1.5;
        let broad = textureSampleLevel(detail_texture, detail_sampler, vec3<f32>(p.x, 0.0, p.y) / 2100.0, 0.0).r;
        let torn = textureSampleLevel(detail_texture, detail_sampler, vec3<f32>(p.x * 0.8, 170.0 + globals.time * 3.0, p.y) / 620.0, 0.0).r;
        let fine = textureSampleLevel(detail_texture, detail_sampler, vec3<f32>(p.x, 90.0, p.y) / 190.0, 0.0).r;
        let lump = broad * 0.5 + torn * 0.36 + fine * 0.14;
        // (darkest where it hangs lowest; far off the rain between hides it)
        tone += (mix(0.36, 1.5, smoothstep(0.38, 0.64, lump)) - 1.0) * exp(-0.17 * t / haze.w) * smoothstep(0.02, 0.10, ray.y);
    }
    // The curtains, by the way they stand in, each slanted by the wind
    let bearing = atan2(ray.z, ray.x);
    let rise = max(ray.y, -0.02);
    for (var k = 0; k < 2; k++) {
        // (read round a circle: the bearing itself jumps where it comes round to itself, and drew a line)
        let turn = bearing + rise * (0.25 - 0.4 * f32(k)) + globals.time * (0.005 + 0.002 * f32(k));
        let at = vec2<f32>(cos(turn), sin(turn));
        let wide = noise2(at * (7.0 + 8.0 * f32(k)) + vec2<f32>(f32(k) * 17.3 + 31.0, globals.time * 0.02));
        let curtain = smoothstep(0.35, 0.8, wide) * (0.75 + 0.25 * noise2(at * 160.0 + vec2<f32>(57.0, rise * 2.0)));
        tone *= 1.0 - (0.30 - 0.08 * f32(k)) * curtain * smoothstep(0.75, 0.05, rise) * saturate(distance / haze.w);
    }
    return tone;
}

/// Lightning in the rain: what the air between here and `distance` sends on of the light of a bolt that
/// stands at `extent.yz`, `extent.w` tall, and the torn cloud it goes up into, lit from under.
/// (The whole sky at once, as it was, is daylight, not a flash)
fn flash_between(eye: vec3<f32>, ray: vec3<f32>, distance: f32) -> vec3<f32> {
    let flat = max(length(ray.xz), 1e-3);
    let way = ray.xz / flat;
    let to = extent.yz - eye.xz;
    // A line of light, its strength going with one over the distance from it: summed along the ray
    let near = dot(to, way);
    let off = max(abs(to.x * way.y - to.y * way.x), 5.0);
    let reach = min(distance, haze.w * 1.6) * flat;
    let along = (asinh_((reach - near) / off) + asinh_(near / off)) / flat;
    var light = max(along, 0.0) * exp(-1.1 * max(near, 0.0) / haze.w) * 0.052 * vec3<f32>(0.60, 0.70, 1.0);
    // The cloud's torn underside
    let ceiling = 230.0;
    if ray.y > 0.03 && eye.y < ceiling {
        let t = (ceiling - eye.y) / ray.y;
        if t < distance {
            let p = eye + ray * t;
            let lumps = textureSampleLevel(detail_texture, detail_sampler, vec3<f32>(p.x, 0.0, p.z) / 1500.0, 0.0).r * 0.65
                + textureSampleLevel(detail_texture, detail_sampler, vec3<f32>(p.x, 300.0, p.z) / 460.0, 0.0).r * 0.35;
            let away = length(p.xz - extent.yz) / 230.0;
            light += vec3<f32>(0.55, 0.62, 0.95) * (0.10 + smoothstep(0.34, 0.72, lumps)) * 0.75 / (1.0 + 0.35 * away * away) * exp(-0.75 * t / haze.w);
        }
    }
    return light * kind.z;
}

fn asinh_(x: f32) -> f32 {
    return sign(x) * log(abs(x) + sqrt(x * x + 1.0));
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
        out = cloud_sea(eye, ray, t_scene, jitter);
    } else {
        out = haze_veil(eye, ray, t_scene);
    }
    if out.a <= 0.003 {
        discard;
    }
    let colour = select(min(out.rgb, vec3<f32>(4000.0)), vec3<f32>(0.0), out.rgb != out.rgb);
    return vec4<f32>(colour, saturate(out.a));
}
