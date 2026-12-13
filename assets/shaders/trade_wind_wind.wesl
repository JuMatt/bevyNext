// The wind made visible (`meshlet_forest/journey.rs`, design section 4): spray torn off the
// crests of the swell and carried downwind, and streaks in the air that run the way to go,
// faint until the wind is asked. Every particle is placed here from the time alone (nothing
// is simulated): a quad drawn out along the wind and turned to the eye.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{view, globals, lights},
};
@if(DEPTH_PREPASS) import bevy_pbr::prepass::utils::prepass_depth;
@if(DEPTH_PREPASS) import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

/// xz: where the streaks run (unit); z: the wind's speed, m/s; w: how much it has been asked (0 to 1).
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> wind: vec4<f32>;
/// The swell: its heading (x, z), amplitude, wavenumber (as the water's shader has it).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> swell: vec4<f32>;
/// Its phase at the origin, the origin's place (x, z), its groups' phase.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> swell_phase: vec4<f32>;
/// rgb: the light the spray gives back; a: how much spray there is (none over land).
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> light: vec4<f32>;
/// x: the sea's height as drawn; y: the swell's speed; z: how strongly the streaks show unasked;
/// w: 1 when the lift streaks are asked for.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> more: vec4<f32>;
/// The air's rise about the bird (m/s): an 8 by 8 grid, four cells to a vector.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> lift: array<vec4<f32>, 16>;
/// The grid's middle (x, the bird's height, z) and the size of a cell, metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<uniform> lift_grid: vec4<f32>;
/// The ground's height in each cell of the grid (the sea's where there is no land).
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var<uniform> ground: array<vec4<f32>, 16>;

/// rgb: the mist's colour, the air's own.
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var<uniform> mist: vec4<f32>;

/// The ground's height at `p` (x, z), from the grid.
fn ground_here(p: vec2<f32>) -> f32 {
    let cell = clamp((p - lift_grid.xz) / lift_grid.w + 4.0, vec2<f32>(0.0), vec2<f32>(7.999));
    let n = u32(cell.y) * 8u + u32(cell.x);
    return ground[n / 4u][n % 4u];
}

/// The air's rise at `p` (x, z), from the grid (nothing outside it).
fn lift_here(p: vec2<f32>) -> f32 {
    let cell = (p - lift_grid.xz) / lift_grid.w + 4.0;
    if any(cell < vec2<f32>(0.0)) || any(cell >= vec2<f32>(8.0)) {
        return 0.0;
    }
    let n = u32(cell.y) * 8u + u32(cell.x);
    return lift[n / 4u][n % 4u];
}

const TAU: f32 = 6.2831853;

fn swell_theta(p: vec2<f32>) -> f32 {
    let dir = swell.xy;
    let across = dot(p, vec2<f32>(-dir.y, dir.x));
    return swell.w * dot(p, dir) + swell_phase.x + 0.5 * sin(0.006 * across + 0.7);
}

fn swell_height(p: vec2<f32>) -> f32 {
    let dir = swell.xy;
    let along = dot(p, dir);
    let across = dot(p, vec2<f32>(-dir.y, dir.x));
    let theta = swell_theta(p);
    let group = 0.8 + 0.2 * sin(0.011 * along + 0.6 * sin(0.004 * across) + swell_phase.w);
    return swell.z * group * (cos(theta) + 0.28 * cos(2.0 * theta) + 0.08 * cos(3.0 * theta));
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let seed = vertex.position;
    let corner = vertex.uv_b * 2.0 - 1.0;
    let kind = vertex.uv.x;
    let life_seed = vertex.uv.y;
    let t = globals.time;
    let eye = view.world_position;
    let asked = wind.w;
    var centre: vec3<f32>;
    var along: vec3<f32>;
    var long: f32;
    var width: f32;
    var alpha: f32;
    // (how bright a drop is: 1, more where the sun glints in it; carried to the fragment in
    // the normal, which nothing here lights)
    var glint = 1.0;
    if kind < 0.6 {
        // Spray: bursts of drops torn off the peaks of the higher crests as they break, thrown
        // up and downwind and falling back within a second, glinting where the sun is behind
        // them. Only about the eye: from further off a crest's spray is its foam. (Drawn as
        // soft quads a metre long it read as white cloud lying on the sea)
        let dir = swell.xy;
        let perp = vec2<f32>(-dir.y, dir.x);
        let eye_map = eye.xz + swell_phase.yz;
        let k = max(swell.w, 1e-4);
        // (its crest: one of the three nearest the eye; its burst: one of 40 along 120 m of
        // the crest abreast of the eye)
        let crest_eye = (k * dot(eye_map, dir) + swell_phase.x) / TAU;
        let own = floor(seed.z * 3.0);
        let crest = own + 3.0 * round((crest_eye - own) / 3.0);
        let burst = floor(seed.x * 40.0);
        let span = 120.0;
        let lateral0 = (burst + 0.5) / 40.0 * span + (fract(burst * 0.731 + own * 0.37) - 0.5) * 2.5;
        let lateral = lateral0 + span * round((dot(eye_map, perp) - lateral0) / span);
        let period = 2.4 + 2.6 * fract(burst * 0.618 + own * 0.29);
        let since = fract(t / period + fract(burst * 0.37 + own * 0.21)) * period;
        let bend = 0.5 * sin(0.006 * lateral + 0.7);
        let along_crest = (TAU * crest - swell_phase.x - bend) / k;
        let top = swell_height(dir * along_crest + perp * lateral);
        // Each drop's own throw
        let up = 1.2 + 3.0 * fract(seed.y * 7.13) * (1.0 + 0.5 * asked);
        let downwind = 2.0 + 0.45 * wind.z + 3.0 * fract(seed.y * 3.31);
        let sideways = (fract(seed.z * 9.73) - 0.5) * 3.0;
        let flat = dir * (along_crest + downwind * since) + perp * (lateral + sideways * since) - swell_phase.yz;
        let y = more.x + top + 0.15 + up * since - 4.9 * since * since;
        centre = vec3<f32>(flat.x, y, flat.y);
        let velocity = vec3<f32>(dir.x * downwind + perp.x * sideways, up - 9.8 * since, dir.y * downwind + perp.y * sideways);
        along = normalize(velocity);
        long = 0.05 + 0.035 * length(velocity);
        width = 0.025 + 0.03 * fract(seed.x * 5.9);
        // (only the higher crests of a group break, more of them the harder it blows)
        let high = smoothstep(0.72 * swell.z, 1.1 * swell.z, top);
        let share = step(fract(seed.x * 17.7 + seed.z * 3.1), 0.45 + 0.55 * asked);
        let to = length(centre - eye);
        alpha = light.a * high * share * (1.0 - smoothstep(0.55, 0.95, since)) * smoothstep(1.5, 4.0, to) * (1.0 - smoothstep(45.0, 80.0, to));
        // (a flash as it turns: the fragment adds the sun through it)
        glint = 1.0 + 2.0 * step(0.93, fract(seed.y * 31.7 + t * 2.3));
        alpha *= step(more.x - 0.3, centre.y);
    } else if kind < 0.7 && more.w > 0.25 && more.w < 0.75 {
        // Mist drawn up the slope where the air rises over it (and spray blown up the falls,
        // where the valley wind's lift is strongest): soft puffs lifting off the ground and
        // carried up and on, more and faster the stronger the lift. What shows the lift
        // when no aid is asked for (design section 15: "spray blown upward, mist")
        let span = lift_grid.w * 8.0;
        let period = 4.5 + 3.5 * fract(seed.z * 7.7);
        let age = fract(t / period + life_seed);
        let foot = lift_grid.xz + (seed.xz - 0.5) * span;
        let rise = lift_here(foot);
        let g = ground_here(foot);
        let drift = vec3<f32>(wind.x, 0.0, wind.y);
        let up = vec3<f32>(0.0, 1.2 + 0.9 * rise, 0.0) + drift * (1.0 + 0.4 * rise);
        centre = vec3<f32>(foot.x, g + 2.0 + seed.y * 10.0, foot.y) + up * age * period;
        along = normalize(up + vec3<f32>(0.0, 0.6, 0.0));
        width = 18.0 + 14.0 * fract(seed.x * 5.3) + 22.0 * age;
        long = width * 1.8;
        let to = length(centre - eye);
        let share = step(fract(seed.x * 31.7 + seed.z * 5.1), 0.55);
        alpha = 0.06 * share * smoothstep(0.5, 2.2, rise) * smoothstep(20.0, 60.0, to) * (1.0 - smoothstep(380.0, 520.0, to))
            * smoothstep(0.0, 0.35, age) * (1.0 - smoothstep(0.4, 1.0, age));
        alpha *= step(more.x + 0.3, centre.y);
    } else if kind < 0.7 && more.w > 0.75 {
        // A lift streak (an aid): a soft thread rising where the air rises, drifting with the
        // wind, the more of them and the faster the stronger the lift
        let span = lift_grid.w * 8.0;
        let period = 2.2 + 1.6 * fract(seed.z * 7.7);
        let age = fract(t / period + life_seed);
        let foot = lift_grid.xz + (seed.xz - 0.5) * span;
        let rise = lift_here(foot);
        let wind_dir = vec3<f32>(wind.x, 0.0, wind.y);
        let up = vec3<f32>(0.0, 1.0, 0.0) * (1.5 + 1.2 * rise) + wind_dir * 1.5;
        centre = vec3<f32>(foot.x, lift_grid.y - 14.0 + seed.y * 26.0, foot.y) + up * age * period;
        along = normalize(up);
        long = 2.0 + 2.5 * fract(seed.y * 13.3) + 0.6 * rise;
        width = 0.05 + 0.04 * fract(seed.x * 5.3);
        let to = length(centre - eye);
        alpha = smoothstep(0.4, 2.0, rise) * smoothstep(3.0, 9.0, to) * (1.0 - smoothstep(60.0, 90.0, to))
            * smoothstep(0.0, 0.25, age) * (1.0 - smoothstep(0.6, 1.0, age)) * 0.9;
        alpha *= step(more.x + 0.3, centre.y);
    } else {
        // A streak in the air: a thread of the wind itself, running the way to go; it curls
        // a little as it runs, and is there for a couple of seconds
        let box = vec3<f32>(110.0, 26.0, 110.0);
        let dir = normalize(vec3<f32>(wind.x, 0.0, wind.y));
        let period = 1.6 + 1.4 * fract(seed.z * 9.1);
        let age = fract(t / period + life_seed);
        let run = dir * (wind.z * 1.6 + 6.0) * t;
        let home = seed * box + run;
        let rel = (fract((home - eye) / box + 0.5) - 0.5) * box;
        let curl = vec3<f32>(sin(t * 0.9 + seed.x * 40.0), 0.5 * sin(t * 1.3 + seed.y * 31.0), cos(t * 0.8 + seed.z * 37.0)) * 0.9;
        centre = eye + rel + curl + vec3<f32>(0.0, 3.0, 0.0);
        along = normalize(dir + curl * 0.12);
        long = (2.5 + 5.0 * fract(seed.y * 13.3)) * (0.7 + 0.6 * asked);
        width = 0.035 + 0.03 * fract(seed.x * 5.3);
        let near = smoothstep(4.0, 12.0, length(rel));
        let far = 1.0 - smoothstep(35.0, 55.0, length(rel));
        let share = step(fract(seed.x * 23.1 + seed.y * 7.7), 0.25 + 0.75 * asked);
        alpha = (more.z + asked) * share * near * far * smoothstep(0.0, 0.2, age) * (1.0 - smoothstep(0.6, 1.0, age));
        // (never under the sea)
        alpha *= step(more.x + 0.3, centre.y);
    }
    // Turned to the eye, drawn out along its way
    let to_eye = normalize(eye - centre);
    let side = normalize(cross(along, to_eye));
    var world = centre + along * (corner.x * long * 0.5) + side * (corner.y * width * 0.5);
    if alpha <= 0.002 {
        world = eye - vec3<f32>(0.0, 2000.0, 0.0);
    }
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = vec3<f32>(glint, 0.0, 0.0);
    out.uv = corner;
    out.uv_b = vec2<f32>(alpha, kind);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

fn rag_hash(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}

/// Smooth noise, 0 to 1.
fn rag_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(rag_hash(i), rag_hash(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let b = mix(rag_hash(i + vec3<f32>(0.0, 1.0, 0.0)), rag_hash(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let c = mix(rag_hash(i + vec3<f32>(0.0, 0.0, 1.0)), rag_hash(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let d = mix(rag_hash(i + vec3<f32>(0.0, 1.0, 1.0)), rag_hash(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Soft all round: thick at its middle, nothing at its edges and ends
    let across = 1.0 - in.uv.y * in.uv.y;
    let along = 1.0 - in.uv.x * in.uv.x;
    let body = across * across * along;
    let streak = step(0.6, in.uv_b.y);
    // (spray is water: it takes the day's light; a streak is only air made to be seen)
    // (a streak a little paler than the light, never brighter than it: a fixed white added to
    // it shone like rain across a night scene)
    let grey = min(dot(light.rgb, vec3<f32>(0.333)), 1.0);
    let colour = mix(light.rgb, light.rgb * 0.75 + vec3<f32>(0.25 * grey), streak);
    // (a drop of spray: small, round, bright, glinting)
    if in.uv_b.y < 0.6 {
        let r = 1.0 - saturate(dot(in.uv, in.uv));
        // (glinting: the sun through the drop toward the eye)
        let sun = lights.directional_lights[0].direction_to_light;
        let toward = saturate(dot(normalize(in.world_position.xyz - view.world_position), sun));
        return vec4<f32>(light.rgb * (in.world_normal.x + 3.5 * pow(toward, 8.0)), in.uv_b.x * r);
    }
    // (mist: a soft round puff, white in the day's light)
    if in.uv_b.y >= 0.6 && in.uv_b.y < 0.7 && more.w > 0.25 && more.w < 0.75 {
        // (a gaussian, so that many overlap into a veil and none has an edge)
        // (and torn: rags of it, drawn out upwards as they rise; whole, a puff against a dark wall was a
        // white ball)
        let q = in.world_position.xyz / vec3<f32>(9.0, 15.0, 9.0) - vec3<f32>(0.0, globals.time * 0.22, 0.0);
        let torn = rag_noise(q) * 0.55 + rag_noise(q * 2.4 + 5.3) * 0.3 + rag_noise(q * 5.9 + 1.7) * 0.15;
        var r = max(exp(-2.8 * dot(in.uv, in.uv)) - 0.07, 0.0) * smoothstep(0.30, 0.80, torn) * 1.2;
        // (it thins where it comes up against the trees: cut by their crowns it was a sheet of paper
        // stuck through them)
        @if(DEPTH_PREPASS) {
            let behind = -depth_ndc_to_view_z(prepass_depth(in.position, 0u));
            let here = -depth_ndc_to_view_z(in.position.z);
            r *= smoothstep(0.0, 22.0, behind - here);
        }
        return vec4<f32>(mist.rgb, in.uv_b.x * r);
    }
    return vec4<f32>(colour, in.uv_b.x * body * mix(0.4, 0.5, streak));
}
