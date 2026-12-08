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
/// moves (x, z). Sea of cloud: its top's altitude, its relief. Haze: scale height, rain.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> place: vec4<f32>;
/// Tower: radius, lean of its top (x, z), how much it is a cap (0 the tall tower with its
/// anvil, 1 a cap of cumulus on the summits). Squall: top altitude, depth behind the front,
/// half its length. Haze: gloom (0 day, 1 storm).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> extent: vec4<f32>;
/// xy: map coordinates (x, z) of the render origin.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> origin: vec4<f32>;
/// rgb: the haze's colour (as drawn); w: how far one sees, metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> haze: vec4<f32>;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(127.1, 311.7));
    return fract(sin(dot(q, vec2<f32>(12.9898, 78.233)) + q.x * q.y) * 43758.5453);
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

/// Density 0 to 1 of the tower of cloud at a map point: a cluster of cumulus turrets on a flat
/// base, narrowing as they rise, the tallest spreading into an anvil that leans downwind.
fn tower_density(p: vec3<f32>, detailed: bool) -> f32 {
    let h = (p.y - place.z) / (place.w - place.z);
    if h <= 0.0 || h >= 1.0 {
        return 0.0;
    }
    let lean = extent.yz * h * h;
    let r = length(p.xz - place.xy - lean) / extent.x;
    let cap = extent.w;
    // (a cap: a broad dome, wide at its base and rounding over, with no anvil)
    let tower_shape = mix(1.0, 0.66, smoothstep(0.05, 0.6, h)) + 0.35 * (1.0 - smoothstep(0.0, 0.16, h)) + 0.85 * smoothstep(0.72, 0.95, h);
    let cap_shape = 1.05 * sqrt(max(1.0 - h * h * 1.1, 0.0)) + 0.2 * (1.0 - smoothstep(0.0, 0.2, h));
    let envelope = mix(tower_shape, cap_shape, cap);
    if r > envelope + 0.75 {
        return 0.0;
    }
    // Turrets: lumps a few kilometres across (a cap's, one or two), rising slowly
    let q = (p + vec3<f32>(0.0, -globals.time * 3.0, 0.0)) / mix(2700.0, 1500.0, cap);
    let lumps = noise3(q) * 0.62 + noise3(q * 2.13 + vec3<f32>(7.3, 1.1, 4.7)) * 0.38;
    var d = envelope - r + (lumps - 0.5) * mix(1.45, 1.7, cap);
    d *= smoothstep(0.0, 0.035, h) * (1.0 - smoothstep(0.9, 1.0, h));
    if d <= 0.0 {
        return 0.0;
    }
    if detailed {
        // Cauliflower: eats the shell, not the core
        let b = noise3(p / 820.0) * 0.6 + noise3(p / 340.0 + vec3<f32>(3.0, 9.0, 1.0)) * 0.4;
        d -= (1.0 - saturate(d * 1.6)) * b * 0.85;
    }
    return saturate(d * 3.2);
}

fn tower(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32, jitter: f32) -> vec4<f32> {
    let reach = extent.x * 2.6;
    let centre = place.xy + extent.yz * 0.5;
    let low = vec3<f32>(centre.x - reach, place.z, centre.y - reach);
    let high = vec3<f32>(centre.x + reach, place.w, centre.y + reach);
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
    let steps = 40;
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
        let d = tower_density(p, true);
        if d <= 0.0 {
            continue;
        }
        if t_first < 0.0 {
            t_first = t;
        }
        var optical = 0.0;
        for (var j = 1; j <= 3; j++) {
            optical += tower_density(p + towards_sun * (light_step * f32(j)), false);
        }
        let tau = optical * light_step * sigma;
        let sun_through = exp(-tau) + 0.55 * exp(-tau * 0.22);
        let h = saturate((p.y - place.z) / (place.w - place.z));
        let powder = 1.0 - exp(-d * 5.0);
        // (the base in the shade of all that stands on it)
        let ambient = mix(sea_below, sky_above, smoothstep(0.0, 0.35, h));
        var scattered = sunlight * sun_through * phase * 12.566 * mix(0.55, 1.0, powder) * 0.8 + ambient;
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
/// of its neighbours' and its own; between them, creases.
fn heaps(p: vec2<f32>) -> f32 {
    // (the four cells nearest: the domes are kept within reach of them, centred in their
    // cell's middle half and no wider than three quarters of a cell)
    let base = floor(p - 0.5);
    var best = 0.0;
    for (var j = 0; j <= 1; j++) {
        for (var i = 0; i <= 1; i++) {
            let c = base + vec2<f32>(f32(i), f32(j));
            let centre = c + 0.25 + 0.5 * vec2<f32>(hash2(c), hash2(c + 19.7));
            let size = 0.5 + 0.28 * hash2(c + 41.3);
            let d = length(p - centre) / size;
            let dome = sqrt(max(1.0 - d * d, 0.0)) * (0.6 + 0.4 * hash2(c + 7.1));
            best = max(best, dome);
        }
    }
    return best;
}

/// The top of the cloud at `xz`, as an altitude: broad swells of it, heaped with cumulus
/// tops of a kilometre and, in the shading, of a few hundred metres.
fn cloud_top(xz: vec2<f32>, fine: bool) -> f32 {
    let q = xz + vec2<f32>(globals.time * 2.0, globals.time * 0.7);
    let rot = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    // (the heaps' cells warped a little, so they do not line up)
    let warp = vec2<f32>(noise2(q / 2100.0), noise2(q / 2100.0 + 9.0)) * 700.0;
    var h = 0.22 * noise2(q / 6200.0) + 0.55 * heaps(rot * (q + warp) / 1100.0);
    if fine {
        h += 0.18 * heaps((q - warp) / 380.0 + vec2<f32>(5.0, 2.0)) + 0.05 * billow(rot * q / 120.0);
    } else {
        h += 0.1;
    }
    return place.x - place.y * (1.0 - h);
}

fn cloud_sea(eye: vec3<f32>, ray: vec3<f32>, t_scene: f32) -> vec4<f32> {
    let top = place.x;
    if eye.y <= cloud_top(eye.xz, false) - 0.1 * place.y {
        return vec4<f32>(0.0);
    }
    // From above the highest crest: straight down to it first
    var t = 0.0;
    if eye.y > top {
        if ray.y >= -1e-4 {
            return vec4<f32>(0.0);
        }
        t = (eye.y - top) / -ray.y;
    }
    var hit = false;
    var t_before = t;
    for (var i = 0; i < 64; i++) {
        let p = eye + ray * t;
        // (the march follows the coarse heaps only; the fine ones are found by the search
        // below and drawn in the shading: nine cells a scale is dear at every step)
        let above = p.y - cloud_top(p.xz, false);
        if above < 0.0 {
            hit = true;
            break;
        }
        if p.y > top && ray.y >= 0.0 {
            break;
        }
        t_before = t;
        // (as far as the cloud is below, less when the ray grazes it; never so far as to step
        // over a crest)
        t += clamp(above * 0.7 / max(-ray.y, 0.12), 12.0, 80.0 + t * 0.07);
        if t > 220000.0 {
            // The far horizon: the sea of cloud itself, flat
            hit = ray.y < 0.0;
            break;
        }
    }
    if !hit {
        return vec4<f32>(0.0);
    }
    var a = t_before;
    var b = t;
    for (var k = 0; k < 5; k++) {
        let m = 0.5 * (a + b);
        let p = eye + ray * m;
        if p.y - cloud_top(p.xz, false) < 0.0 { b = m; } else { a = m; }
    }
    t = b;
    if t > t_scene {
        return vec4<f32>(0.0);
    }
    let p = eye + ray * t;
    let fine = t < 30000.0;
    let e = 14.0 + t * 0.012;
    let h0 = cloud_top(p.xz, fine);
    let hx = cloud_top(p.xz + vec2<f32>(e, 0.0), fine);
    let hz = cloud_top(p.xz + vec2<f32>(0.0, e), fine);
    // (the relief drawn steeper than it is: a sea of cloud is all in its shading)
    // (and a finer curdling than the march follows, in the shading alone)
    let q = p.xz + vec2<f32>(globals.time * 2.0, globals.time * 0.7);
    let curd = select(0.0, 1.0, fine) * 26.0 * (1.0 - smoothstep(3000.0, 9000.0, t));
    let c0 = billow(q / 85.0);
    let cx = billow((q + vec2<f32>(e, 0.0)) / 85.0);
    let cz = billow((q + vec2<f32>(0.0, e)) / 85.0);
    let normal = normalize(vec3<f32>(h0 - hx + (c0 - cx) * curd, e * 0.35, h0 - hz + (c0 - cz) * curd));
    let towards_sun = lights.directional_lights[0].direction_to_light;
    // (its light white, a little warm: the dawn's orange taken mostly out of it, as the eye
    // takes it out of anything so white)
    let sun_raw = sunlight_at(p, towards_sun);
    let sun_grey = dot(sun_raw, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sunlight = mix(vec3<f32>(sun_grey) * vec3<f32>(1.04, 1.0, 0.94), sun_raw, 0.35);
    // Long soft shadows in the folds: the crests between here and the sun, a few steps along
    // the light (a low sun throws them hundreds of metres)
    var shadow = 1.0;
    for (var k = 1; k <= 4; k++) {
        let along = 90.0 * f32(k * k);
        let ahead = p + towards_sun * along;
        let over = cloud_top(ahead.xz, false) - ahead.y;
        shadow = min(shadow, saturate(1.0 - over / (25.0 + along * 0.12)));
    }
    let lit = saturate(dot(normal, towards_sun));
    let wrap = saturate(dot(normal, towards_sun) * 0.6 + 0.4);
    // The hollows blue with the sky's light, the crests white
    let depth = saturate((top - h0) / place.y);
    let sky_light = sunlight * vec3<f32>(0.38, 0.52, 0.95) * mix(0.5, 0.26, depth);
    // (in a crest's shadow only the sky lights it, with a little light wrapped round)
    var colour = sunlight * (0.06 + 0.9 * mix(wrap * 0.22, lit, shadow)) * mix(1.0, 0.7, depth * depth) + sky_light;
    // Silver at the edges toward the sun
    colour += sunlight * pow(saturate(dot(ray, towards_sun)), 6.0) * 0.3 * (1.0 - abs(normal.y));
    let seen = exp(-t / 120000.0);
    colour = mix(sunlight * vec3<f32>(0.78, 0.85, 0.97) * 1.0, colour, seen);
    // Wisps where it laps round a mountain: torn, not a clean line
    let torn = noise2(p.xz / 60.0 + globals.time * 0.05) * 0.7 + noise2(p.xz / 17.0) * 0.3;
    let lap = smoothstep(0.0, 60.0 + 260.0 * torn, t_scene - t);
    return vec4<f32>(colour, lap * kind.y);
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
