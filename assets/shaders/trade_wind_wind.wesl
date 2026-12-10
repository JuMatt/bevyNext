// The wind made visible (`meshlet_forest/journey.rs`, design section 4): spray torn off the
// crests of the swell and carried downwind, and streaks in the air that run the way to go,
// faint until the wind is asked. Every particle is placed here from the time alone (nothing
// is simulated): a quad drawn out along the wind and turned to the eye.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{view, globals},
};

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
    if kind < 0.6 {
        // Spray: born on a crest of the swell, thrown up a little and carried on downwind,
        // faster than the wave it came off, for a second or so
        let dir = swell.xy;
        let perp = vec2<f32>(-dir.y, dir.x);
        let eye_map = eye.xz + swell_phase.yz;
        let k = max(swell.w, 1e-4);
        // (its crest: one of seven about the eye, the same one until the eye has passed three
        // more; its place along it: within 130 m either side)
        let crest_eye = (k * dot(eye_map, dir) + swell_phase.x) / TAU;
        let own = floor(seed.z * 7.0);
        let crest = own + 7.0 * round((crest_eye - own) / 7.0);
        let span = 260.0;
        let lateral0 = seed.x * span;
        let lateral = lateral0 + span * round((dot(eye_map, perp) - lateral0) / span);
        let period = 1.1 + 0.9 * fract(seed.y * 7.13);
        let age = fract(t / period + life_seed);
        // (where the crest is now at that place along it, the bend of the crests undone)
        let bend = 0.5 * sin(0.006 * lateral + 0.7);
        let along_crest = (TAU * crest - swell_phase.x - bend) / k;
        let carried = (wind.z * 0.9 - more.y) * age * period + (seed.y - 0.5) * 3.0;
        let place = dir * (along_crest + carried) + perp * lateral - swell_phase.yz;
        let top = swell_height(dir * along_crest + perp * lateral);
        let rise = (0.15 + 0.7 * fract(seed.y * 3.7)) * (1.0 + 0.6 * asked);
        let y = more.x + top + 0.1 + rise * (1.0 - (1.0 - age * 1.6) * (1.0 - age * 1.6));
        centre = vec3<f32>(place.x, y, place.y);
        along = normalize(vec3<f32>(dir.x, 0.25 - 0.9 * age, dir.y));
        long = (1.4 + 3.2 * fract(seed.x * 11.3)) * (0.6 + 0.7 * age);
        width = 0.22 + 0.4 * fract(seed.z * 5.9) + 0.7 * age;
        // (only the higher crests of a group throw spray, more of it the harder it blows)
        let high = smoothstep(0.75 * swell.z, 1.15 * swell.z, top);
        let share = step(fract(seed.x * 17.7 + seed.z * 3.1), 0.35 + 0.65 * asked);
        alpha = light.a * high * share * smoothstep(0.0, 0.12, age) * (1.0 - smoothstep(0.45, 1.0, age)) * (0.75 + 0.25 * asked);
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
    out.world_normal = to_eye;
    out.uv = corner;
    out.uv_b = vec2<f32>(alpha, kind);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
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
    // (mist: a soft round puff, white in the day's light)
    if in.uv_b.y >= 0.6 && in.uv_b.y < 0.7 && more.w > 0.25 && more.w < 0.75 {
        // (a gaussian, so that many overlap into a veil and none has an edge)
        let r = max(exp(-3.2 * dot(in.uv, in.uv)) - 0.04, 0.0);
        return vec4<f32>(light.rgb, in.uv_b.x * r);
    }
    return vec4<f32>(colour, in.uv_b.x * body * mix(0.4, 0.5, streak));
}
