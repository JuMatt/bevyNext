// The trade wind's cumulus (`examples/3d/meshlet_forest/cumulus.rs`): solid clouds grown offline
// (`docs/trade_wind/grow_clouds.py`), each a distance field, placed over the map.
//
// A view ray strides through clear air by a plan of how far the nearest cloud is, then by the
// clouds' own distances, so its samples go where there is cloud: the last tens of metres before it
// turns opaque, and a few towards the sun from each. A cube of noise carves the surface into heads
// on heads, down to a few metres. Seen from below, beside, above or within.

import bevy_pbr::render::{
    mesh_view_bindings as view_bindings,
    mesh_view_bindings::{globals, view, lights},
    forward_io::VertexOutput,
};
import bevy_pbr::atmosphere::bruneton_functions::transmittance_lut_r_mu_to_uv;
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

/// x: how many of the clouds stand, 0 to 1; y: their base's height; z: how bright the sun makes
/// them; w: samples along a ray at most.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: vec4<f32>;
/// xy: map coordinates (x, z) of the render origin; zw: the wind, metres a second.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> place: vec4<f32>;
/// Clouds that stand over a summit and do not drift: centre x, base height, centre z, width; then
/// turn, volume, height over the volume's own, how grown (0: none).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> caps: array<vec4<f32>, 16>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var volumes: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var volume_sampler: sampler;
/// r: heads on heads, g: the same finer, b: smooth swirls.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var noise: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var noise_sampler: sampler;
/// The plan (`cumulus.rs`): first the clouds over each cell, up to four (their number and one
/// more, 0 none), then each cloud: centre x, z, width, turn; volume, when it stands (`sky.x`
/// beyond this), its base over the others', its height over the volume's own.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var plan: texture_2d<f32>;
/// Metres on the map to the nearest cloud of any height (r), and to the nearest that reaches 700,
/// 1400 and 2300 m over their base (g, b, a: `STOREYS` in `cumulus.rs`).
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var clear: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var clear_sampler: sampler;
/// x: how far clouds are looked for, metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<uniform> seeing: vec4<f32>;

/// As `cumulus.rs` has them.
const TILE: f32 = 98304.0;
const CELLS: f32 = 64.0;
const VOLUMES: f32 = 8.0;
/// A volume's height over its width, and where in it the flat base is (`grow_clouds.py`).
const TALL: f32 = 80.0 / 112.0;
const FLOOR: f32 = 0.045;
const TEXEL: f32 = 1.0 / 112.0;
/// The highest a cloud reaches over the common base, and how far below it the lowest hangs.
const REACH: f32 = 5200.0;
const HANG: f32 = 160.0;

/// Extinction in metres: real cumulus is opaque within a few tens of metres, which is what gives
/// it a surface.
const SIGMA: f32 = 0.075;
const SIGMA_SUN: f32 = 0.034;

struct Cloud {
    centre: vec3<f32>,
    width: f32,
    turn: vec2<f32>,
    volume: f32,
    squash: f32,
    grown: f32,
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn cap(k: i32) -> Cloud {
    let a = caps[k * 2];
    let b = caps[k * 2 + 1];
    return Cloud(a.xyz, a.w, vec2<f32>(cos(b.x), sin(b.x)), b.y, b.z, b.w);
}

/// Cloud `i` of the plan, where it stands nearest `q`.
fn cloud_of(i: i32, q: vec2<f32>) -> Cloud {
    let at = vec2<i32>((i % 32) * 2, 64 + i / 32);
    let a = textureLoad(plan, at, 0);
    let b = textureLoad(plan, at + vec2<i32>(1, 0), 0);
    let off = a.xy - q;
    let centre = q + off - TILE * round(off / TILE);
    return Cloud(vec3<f32>(centre.x, sky.y + b.z, centre.y), a.z, vec2<f32>(cos(a.w), sin(a.w)), b.x, b.w, saturate((sky.x - b.y) / 0.12));
}

/// Metres outside the smooth body of `c` at `p` (negative inside); far from it, no more than the
/// true distance.
fn body(c: Cloud, p: vec3<f32>) -> f32 {
    let r = p - c.centre;
    let l = vec3<f32>(r.x * c.turn.x + r.z * c.turn.y, r.y / c.squash, r.z * c.turn.x - r.x * c.turn.y) / c.width + vec3<f32>(0.5, FLOOR, 0.5);
    let q = clamp(l, vec3<f32>(TEXEL), vec3<f32>(1.0 - TEXEL, TALL - TEXEL, 1.0 - TEXEL));
    let d = textureSampleLevel(volumes, volume_sampler, vec3<f32>(q.x, q.y / TALL, (q.z + c.volume) / VOLUMES), 0.0).r;
    // (a cloud not yet grown, or on its way out, is the same one drawn in)
    return (d + length(l - q)) * c.width * min(c.squash, 1.0) + (1.0 - c.grown) * 0.09 * c.width;
}

/// The same with its heads, and close by (`fine`) the smallest of them and what the wind tears.
/// `still`: where the noise is read, which moves with the air. x: metres outside; y: how far out
/// the heads stand here, 0 in a crease to 1.
fn carved(c: Cloud, p: vec3<f32>, still: vec3<f32>, d: f32, lod: f32, fine: bool) -> vec2<f32> {
    let over = p.y - c.centre.y;
    let rise = saturate(over / 260.0);
    // (large clouds carry large heads too)
    let large = saturate((c.width - 1500.0) / 5000.0);
    let heads = textureSampleLevel(noise, noise_sampler, still / 620.0, lod).r;
    var e = d + (0.46 - heads) * (34.0 + 96.0 * rise);
    if large > 0.0 {
        let larger = textureSampleLevel(noise, noise_sampler, still / 2300.0 + 0.37, max(lod - 1.9, 0.0)).r;
        e += (0.46 - larger) * 420.0 * large * rise;
    }
    if fine && abs(e) < 60.0 {
        let torn = textureSampleLevel(noise, noise_sampler, still / 900.0, max(lod - 0.5, 0.0)).b;
        let small = textureSampleLevel(noise, noise_sampler, still / 260.0 + vec3<f32>(0.3, 0.0, 0.7), lod + 1.2).g;
        e += (0.5 - small) * (14.0 + 26.0 * rise) + max(torn - 0.5, 0.0) * 46.0 * (1.0 - 0.6 * rise);
    }
    // The flat base: level from afar, uneven by some tens of metres, more under a large cloud,
    // shreds hanging from it
    var floor_here = 14.0 * (heads - 0.5);
    if over < 220.0 {
        let hang = textureSampleLevel(noise, noise_sampler, vec3<f32>(still.x, still.y * 0.4, still.z) / 1700.0, max(lod - 1.4, 0.0)).b;
        floor_here += (hang - 0.5) * mix(70.0, 330.0, large);
    }
    return vec2<f32>(max(e, -over * 0.9 + floor_here), heads);
}

/// Sunlight at a point of the map, after the air above it: the radiance of a white surface facing
/// the sun, exposed.
fn sunlight_at(p: vec3<f32>, towards_sun: vec3<f32>) -> vec3<f32> {
    let light = lights.directional_lights[0].color.rgb * view.exposure / 3.14159;
@if(ATMOSPHERE) {
    let p_as = (view_bindings::atmosphere.world_to_atmosphere * vec4(p - vec3<f32>(place.x, 0.0, place.y), 1.0)).xyz;
    let r = max(length(p_as), view_bindings::atmosphere.inner_radius + 1.0);
    let uv = transmittance_lut_r_mu_to_uv(view_bindings::atmosphere, r, dot(towards_sun, normalize(p_as)));
    return light * textureSampleLevel(view_bindings::atmosphere_transmittance_texture, view_bindings::atmosphere_transmittance_sampler, uv, 0.0).rgb;
}
    return light;
}

fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(1.0 + g2 - 2.0 * g * cos_theta, 1.5);
}

/// Where a ray meets an ellipsoid: in and out, or out before in.
fn meets(eye: vec3<f32>, ray: vec3<f32>, centre: vec3<f32>, size: vec3<f32>) -> vec2<f32> {
    let o = (eye - centre) / size;
    let r = ray / size;
    let a = dot(r, r);
    let b = dot(o, r);
    let h = b * b - a * (dot(o, o) - 1.0);
    if h <= 0.0 {
        return vec2<f32>(1.0, -1.0);
    }
    let s = sqrt(h);
    return vec2<f32>(-b - s, -b + s) / a;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let shift = vec3<f32>(place.x, 0.0, place.y);
    let eye = view.world_position + shift;
    let ray = normalize(in.world_position.xyz + shift - eye);
    // The layer the clouds live in
    let low = sky.y - HANG;
    let high = sky.y + REACH;
    var t0 = 0.0;
    let far = seeing.x;
    var t1 = far;
    if abs(ray.y) > 1e-5 {
        let a = (low - eye.y) / ray.y;
        let b = (high - eye.y) / ray.y;
        t0 = max(min(a, b), 0.0);
        t1 = min(max(a, b), far);
    } else if eye.y < low || eye.y > high {
        discard;
    }
    // What stands before it
    var t_scene = 1e9;
@if(DEPTH_PREPASS) {
    let depth = prepass_depth(in.position, 0u);
    if depth > 0.0 {
        let uv = in.position.xy / view.viewport.zw;
        let w = view.world_from_clip * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
        t_scene = length(w.xyz / w.w + shift - eye);
    }
}
    t1 = min(t1, t_scene);
    if t1 <= t0 {
        discard;
    }

    let towards_sun = lights.directional_lights[0].direction_to_light;
    let cos_theta = dot(ray, towards_sun);
    let drift = vec3<f32>(place.z, 0.0, place.w) * globals.time;
    // (the noise drifts a little faster than the clouds, and rises: they boil)
    let boil = vec3<f32>(place.z * 0.12, 1.1, place.w * 0.12) * globals.time;
    let jitter = hash3(vec3<f32>(in.position.xy, 5.31 + f32(globals.frame_count % 64u) * 1.618));

    // The summits' clouds this ray may meet
    var cap_in = 1e9;
    var cap_out = -1.0;
    var near_caps = 0u;
    var spans: array<vec2<f32>, 8>;
    for (var k = 0; k < 8; k++) {
        let c = caps[k * 2];
        if caps[k * 2 + 1].w <= 0.0 {
            continue;
        }
        let tall = c.w * caps[k * 2 + 1].z;
        let m = meets(eye, ray, c.xyz + vec3<f32>(0.0, tall * 0.2, 0.0), vec3<f32>(c.w * 0.66, tall * 0.42, c.w * 0.66));
        if m.y > max(m.x, 0.0) && m.x < t1 {
            near_caps |= 1u << u32(k);
            spans[k] = m;
            cap_in = min(cap_in, max(m.x, 0.0));
            cap_out = max(cap_out, m.y);
        }
    }

    let sunlight = sunlight_at(vec3<f32>(eye.x, sky.y + 700.0, eye.z), towards_sun) * sky.z;
    let luminance = dot(sunlight, vec3<f32>(0.2126, 0.7152, 0.0722));
    // (white by day: what lights a cumulus is the sun and the whole sky together; the colours of a
    // low sun as they are)
    let cloud_sun = mix(sunlight, vec3<f32>(luminance) * vec3<f32>(1.0, 0.985, 0.955), 0.6 * smoothstep(0.1, 0.4, towards_sun.y));
    // (the sky keeps its light while the sun's goes: a low sun comes through forty times the air,
    // and what a cloud turns away from it is lit by all the blue and rose overhead. Taken from the
    // sun's own light alone, an evening cloud was one colour all over, salmon)
    let low_sun = 1.0 - smoothstep(0.10, 0.42, towards_sun.y);
    let above_air = dot(lights.directional_lights[0].color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) * view.exposure / 3.14159 * sky.z;
    let evening = above_air * 0.5 * saturate(towards_sun.y * 5.0 + 0.35) * vec3<f32>(0.62, 0.70, 1.04);
    let cloud_sky = mix(mix(cloud_sun, vec3<f32>(luminance), 0.5) * vec3<f32>(0.60, 0.78, 1.08), evening, low_sun);
    let ground = cloud_sun * vec3<f32>(0.20, 0.25, 0.27);
    // Light straight from the sun goes on mostly forwards (the bright rim of a cloud before the
    // sun); what has bounced more often, less and less so
    let phase_0 = mix(0.92, henyey_greenstein(cos_theta, 0.7), 0.32);
    let phase_1 = mix(1.0, henyey_greenstein(cos_theta, 0.35), 0.35);

    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var met = 0.0;
    var weight = 0.0;
    var outside = true;
    var last = 0.0;
    var t = t0;
    let level = length(ray.xz);
    let steps = i32(sky.w);
    for (var i = 0; i < steps; i++) {
        if t >= t1 {
            break;
        }
        let p = eye + ray * t;
        let q = p - drift;
        // What a pixel covers here
        let pixel = t * 0.00085;
        // (far off, longer strides: rays along the horizon pass a hundred clouds, and spent their
        // samples on the near ones before they reached the far)
        let least = max(9.0, t * 0.0034);
        var d = 1e9;
        // (and how far it is to where another summit's cloud may begin)
        var ahead = 1e9;
        var nearest: Cloud;
        var capped = false;
        let offs = textureSampleLevel(clear, clear_sampler, q.xz / TILE, 0.0);
        // (only the clouds that reach up to here count; on the way down, as far as that holds)
        let up = p.y - sky.y;
        var off = offs.r;
        var under = -1e6;
        if up > 4300.0 && ray.y > 0.0 && t > cap_out {
            // (over them all)
            break;
        } else if up > 2300.0 {
            off = offs.a;
            under = 2300.0;
        } else if up > 1400.0 {
            off = offs.b;
            under = 1400.0;
        } else if up > 700.0 {
            off = offs.g;
            under = 700.0;
        }
        if ray.y < 0.0 {
            ahead = (up - under) / -ray.y + 1.0;
        }
        if off > 120.0 || sky.x <= 0.0 {
            d = select(off, 4000.0, sky.x <= 0.0) / max(level, 0.05);
        } else {
            let cell = vec2<i32>(floor(fract(q.xz / TILE) * CELLS));
            let over = textureLoad(plan, cell, 0);
            for (var n = 0; n < 4; n++) {
                let index = i32(over[n]) - 1;
                if index < 0 {
                    break;
                }
                let c = cloud_of(index, q.xz);
                if c.grown <= 0.0 {
                    continue;
                }
                let e = body(c, q);
                if e < d {
                    d = e;
                    nearest = c;
                }
            }
            // (nothing over this cell: on to the next)
            d = min(d, TILE / CELLS * 0.5);
        }
        if near_caps != 0u && t < cap_out {
            if t < cap_in {
                // (no further than to where the summits' clouds may begin)
                if t + d > cap_in && d > 120.0 {
                    t = cap_in + 0.5;
                    continue;
                }
            } else {
                for (var k = 0; k < 8; k++) {
                    if (near_caps & (1u << u32(k))) == 0u || t > spans[k].y {
                        continue;
                    }
                    if t < spans[k].x {
                        ahead = min(ahead, spans[k].x - t + 0.5);
                        continue;
                    }
                    let c = cap(k);
                    let e = body(c, p);
                    if e < d {
                        d = e;
                        nearest = c;
                        capped = true;
                    }
                }
            }
        }
        // (past the reach of the noise, straight on: larger clouds' heads stand further out)
        let outward = select(75.0 + 228.0 * saturate((nearest.width - 1500.0) / 5000.0), 75.0, nearest.width <= 0.0);
        if d > outward + 40.0 {
            t += min((d - outward) * mix(0.9, 1.0, jitter), ahead);
            continue;
        }
        let here = select(q, p, capped);
        let still = here - boil + nearest.volume * 137.0;
        let lod = max(log2(pixel / 3.2), 0.0);
        let e = carved(nearest, here, still, d, lod, true);
        if e.x > 0.0 {
            last = max(e.x * 0.78, least) * mix(0.78, 1.0, jitter);
            t += last;
            outside = true;
            continue;
        }
        // Just come in, by a stride of its own length: back to about where the surface is, so that
        // it lies where it does and not a different way in for every pixel (a grain all over the
        // shaded sides)
        if outside && last > 18.0 {
            t -= min(-e.x, last * 0.92);
            outside = false;
            last = 0.0;
            continue;
        }
        outside = false;
        let dt = max(13.0, pixel * 2.4) * mix(0.8, 1.2, jitter);
        // (thinning out before what stands behind: a peak comes up through a cloud, it does not
        // cut it)
        let density = saturate(-e.x / 34.0) * smoothstep(0.0, 1.0, (t_scene - t) / (120.0 + t * 0.012));

        // Through how much cloud the sun comes: near samples with the heads, which shade each
        // other; further ones of the whole body
        var tau = 0.0;
        var reach = 0.0;
        for (var j = 0; j < 5; j++) {
            let span = array<f32, 5>(28.0, 46.0, 90.0, 190.0, 420.0)[j] * select(1.0, 1.7, nearest.width > 4000.0);
            let at = here + towards_sun * (reach + span * mix(0.35, 0.65, jitter));
            reach += span;
            var v = body(nearest, at);
            if j < 2 && v < outward + 40.0 {
                v = carved(nearest, at, at - here + still, v, lod + 0.6, false).x;
            }
            tau += saturate((6.0 - v) / 50.0) * span * SIGMA_SUN;
            // (no light left to lose, or nothing more in the way)
            if tau > 5.0 || v > 400.0 {
                break;
            }
        }
        // How much of the sky it sees: how deep it lies under its own cloud, and in a crease
        let above = body(nearest, here + vec3<f32>(0.0, 170.0, 0.0));
        let open = clamp(0.5 + above / 300.0, 0.05, 1.0) * mix(0.62, 1.1, smoothstep(0.25, 0.7, e.y));
        let height = saturate((here.y - nearest.centre.y) / 500.0);
        // (a crease between two heads is darker whatever the sun does: light leaves it by fewer ways)
        let crease = mix(0.72, 1.06, smoothstep(0.2, 0.62, e.y));
        let once = phase_0 * exp(-tau) * mix(1.0, mix(0.62, 1.04, smoothstep(0.2, 0.6, e.y)), low_sun);
        let sun = once + (0.36 * phase_1 * exp(-tau * 0.42) + 0.1 * exp(-tau * 0.14) * mix(0.2, 1.0, height)) * crease * mix(1.0, 0.7, low_sun);
        // (measured against the photograph: tops just under white, the body a tenth darker, the
        // shaded sides and the base a pale blue grey, two thirds as light to the eye)
        // (and deep inside light still finds its way, from everywhere at once: a bird in a cloud is
        // in a bright grey, not in the dark)
        let deep = (cloud_sun * 0.062 + cloud_sky * 0.03) * smoothstep(-40.0, -260.0, e.x);
        let scattered = cloud_sun * sun * 0.37 + cloud_sky * open * 0.105 + ground * (1.0 - 0.75 * height) * 0.17 + deep;

        let through = exp(-density * SIGMA * dt);
        let seen = transmittance * (1.0 - through);
        light += seen * scattered;
        met += seen * t;
        weight += seen;
        transmittance *= through;
        if transmittance < 0.02 {
            transmittance = 0.0;
            break;
        }
        t += dt;
    }
    var alpha = 1.0 - transmittance;
    if alpha < 0.003 {
        discard;
    }
    met /= max(weight, 1e-4);
    var colour = light / max(alpha, 1e-4);
    // The air between
    let haze = 1.0 - exp(-met / 52000.0);
    let horizon = mix(sunlight, vec3<f32>(luminance), 0.5) * vec3<f32>(0.62, 0.74, 0.88);
    colour = mix(colour, horizon, haze);
    alpha *= 1.0 - smoothstep(far * 0.62, far * 0.98, met);
    colour = select(min(colour, vec3<f32>(4000.0)), vec3<f32>(0.0), colour != colour);
    return vec4<f32>(colour, select(alpha, 0.0, alpha != alpha));
}
