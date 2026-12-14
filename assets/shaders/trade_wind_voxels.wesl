// Light from voxels (`meshlet_forest/voxel_light.rs`): each voxel over the land is a probe that sends rays out
// through the map of what stands there, eight at a time until it has sent all sixty-four, and keeps the average
// of what they find: how much of the sky is seen and where, and how much light the sunlit land and trees send.

struct Work {
    /// A tile whose probes have their turn: its level, its first column (x, z), and the round; 16 more if what
    /// is shown stays until the last.
    jobs: array<vec4<i32>, 8>,
    /// Towards the sun.
    sun: vec4<f32>,
    /// The camera's place on the map (x, z).
    eye: vec4<f32>,
}

@group(0) @binding(0) var<uniform> work: Work;
@group(0) @binding(1) var ground_map: texture_2d_array<f32>;
@group(0) @binding(2) var floor_map: texture_2d_array<f32>;
@group(0) @binding(3) var matter_map: texture_3d<f32>;
@group(0) @binding(4) var wrap: sampler;
@group(0) @binding(5) var relief_near: texture_2d<f32>;
@group(0) @binding(6) var relief_far: texture_2d<f32>;
@group(0) @binding(7) var canopy_shades: texture_2d_array<f32>;
/// Two a probe, summed over the rays so far: what the sun sends by way of what it falls on, and the share of the
/// sky; the way the sky is seen, and how bright in the sky's light what hides it is.
@group(0) @binding(8) var<storage, read_write> found: array<vec4<f32>>;
@group(0) @binding(9) var sunlit_map: texture_storage_3d<rgba16float, write>;
@group(0) @binding(10) var sky_map: texture_storage_3d<rgba16float, write>;

const LEVELS: u32 = 5u;
const SPACING: array<f32, 5> = array<f32, 5>(2.0, 4.0, 8.0, 16.0, 32.0);
const SIDE: f32 = 128.0;
const TILE: i32 = 16;
/// Columns from the camera's own tile to the end of what is kept.
const REACH: f32 = 48.0;
const LAYERS: f32 = 16.0;
const LAYER: f32 = 2.5;
const HIGHEST: f32 = 40.0;
const LOW: f32 = -100.0;
const RANGE: f32 = 2500.0;
const DENSEST: f32 = 0.8;
/// Rays: 64 ways, evenly spread, eight of them a round.
const RAYS: u32 = 8u;
const WAYS: f32 = 64.0;
/// How wide a ray is beside its length, and how far it goes in a step beside how far it has come.
const WIDE: f32 = 0.22;
const STRIDE: f32 = 0.36;
const STEPS: u32 = 22u;
/// Of the light that falls on foliage, how much comes out again, beside what one leaf throws back: some goes
/// through it and some on to the next.
const LEAVES_SEND: f32 = 1.5;

/// Whether a level has the map at a point, its tiles filled.
fn has(level: u32, p: vec2<f32>) -> bool {
    let tile = f32(TILE) * SPACING[level];
    let off = abs(floor(p / tile) - floor(work.eye.xy / tile));
    return max(off.x, off.y) <= 3.0;
}

fn ground_at(level: u32, p: vec2<f32>) -> f32 {
    return textureSampleLevel(ground_map, wrap, p / (SIDE * SPACING[level]), level, 0.0).r * RANGE + LOW;
}

/// The foliage at a point so far over the ground: its colour, and what it takes of a ray over a metre.
fn matter_at(level: u32, p: vec2<f32>, above: f32) -> vec4<f32> {
    let layer = clamp(above / LAYER, 0.5, LAYERS - 0.5);
    let at = vec3<f32>(p / (SIDE * SPACING[level]), (f32(level) * LAYERS + layer) / (LAYERS * f32(LEVELS)));
    let m = textureSampleLevel(matter_map, wrap, at, 0.0);
    return vec4<f32>(m.rgb * m.rgb, m.a * DENSEST);
}

/// The land's way up at a point, and how deep it lies in the land's own shade, in metres (`relief.rs`).
struct Land {
    normal: vec3<f32>,
    shade: f32,
}

fn land_at(p: vec2<f32>) -> Land {
    let off = max(abs(p.x - work.eye.x), abs(p.y - work.eye.y));
    var t = textureSampleLevel(relief_near, wrap, p / (2048.0 * 4.0), 0.0);
    if off > 2900.0 || t.a <= 0.0 { t = textureSampleLevel(relief_far, wrap, p / (2048.0 * 12.0), 0.0); }
    return Land(normalize(vec3<f32>(t.x, sqrt(max(1.0 - dot(t.xy, t.xy), 0.01)), t.y)), t.b);
}

/// How much of the sun gets to a point: past the land, and past the plants that stand towards it
/// (`canopy_shade.rs`: how high their shade reaches over each point).
fn sun_at(p: vec3<f32>, above: f32, land_shade: f32) -> f32 {
    let past_land = smoothstep(4.0, -4.0, land_shade - above);
    if past_land <= 0.0 { return 0.0; }
    let off = length(p.xz - work.eye.xy);
    // (its two coarser maps: a ray is wider than a leaf)
    var layer = 2;
    var spacing = 3.2;
    if off > 1000.0 { layer = 3; spacing = 8.0; }
    if off > 2700.0 { return past_land; }
    let height = textureSampleLevel(canopy_shades, wrap, p.xz / (spacing * 1024.0), layer, 0.0).r * RANGE + LOW;
    return past_land * mix(0.04, 1.0, smoothstep(-1.5, 1.5, p.y - height + 0.5));
}

@compute
@workgroup_size(4, 4, 4)
fn trace(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) id: vec3<u32>) {
    let job = work.jobs[group.z >> 2u];
    let cell = vec3<u32>(group.xy, group.z & 3u) * 4u + id;
    let level = u32(job.x);
    let spacing = SPACING[level];
    let column = job.yz + vec2<i32>(cell.xy);
    let slot = vec2<u32>(column & vec2<i32>(127));
    let place = vec3<u32>(slot, level * u32(LAYERS) + cell.z);
    let foot = textureLoad(ground_map, slot, level, 0).r * RANGE + LOW;
    let at = vec3<f32>((f32(column.x) + 0.5) * spacing, foot + (f32(cell.z) + 0.5) * LAYER, (f32(column.y) + 0.5) * spacing);

    var sunlit = vec3<f32>(0.0);
    var sky = 0.0;
    var way = vec3<f32>(0.0);
    var hidden = 0.0;
    for (var ray = 0u; ray < RAYS; ray++) {
        // (a spiral from pole to pole, every eighth of its points a round)
        let n = f32(ray * 8u + (u32(job.w & 15) * 5u) % 8u) + 0.5;
        let up = 1.0 - 2.0 * n / WAYS;
        let round = n * 2.3999632;
        let direction = vec3<f32>(cos(round) * sqrt(1.0 - up * up), up, sin(round) * sqrt(1.0 - up * up));
        var through = 1.0;
        // (from the edge of its own voxel)
        var t = max(0.9 * spacing * length(direction.xz), 1.1 * LAYER * abs(direction.y));
        for (var step = 0u; step < STEPS; step++) {
            let p = at + direction * t;
            let wide = t * WIDE;
            // The level whose columns are as wide as the ray, or the first coarser one that has the place
            var l = max(level, u32(clamp(log2(wide), 0.0, f32(LEVELS) - 1.0)));
            while l < LEVELS && !has(l, p.xz) { l++; }
            if l >= LEVELS { break; }
            let stride = max(SPACING[l] * 0.75, t * STRIDE);
            let ground = ground_at(l, p.xz);
            let above = p.y - ground;
            if above < 0.0 {
                // The ground
                let land = land_at(p.xz);
                let colour = textureSampleLevel(floor_map, wrap, p.xz / (SIDE * SPACING[l]), l, 0.0).rgb;
                let on = vec3<f32>(p.x, ground + 0.4, p.z);
                sunlit += through * colour * sun_at(on, 0.4, land.shade) * max(dot(land.normal, work.sun.xyz), 0.0);
                hidden += through * dot(colour, vec3<f32>(0.3, 0.5, 0.2)) * 0.6;
                through = 0.0;
                break;
            }
            if above < HIGHEST {
                let m = matter_at(l, p.xz, above);
                if m.a > 0.002 {
                    // (what of the step lies in it: no more than the way up or down out of it)
                    let taken = 1.0 - exp(-m.a * stride);
                    let lit = sun_at(p, above, land_at(p.xz).shade);
                    sunlit += through * taken * m.rgb * LEAVES_SEND * lit * 0.6;
                    hidden += through * taken * dot(m.rgb, vec3<f32>(0.3, 0.5, 0.2)) * LEAVES_SEND * 0.5;
                    through *= 1.0 - taken;
                    if through < 0.02 {
                        through = 0.0;
                        break;
                    }
                }
            } else if direction.y > 0.0 && above > 900.0 {
                break;
            }
            t += stride;
        }
        sky += through;
        way += through * direction;
    }
    let at_slot = ((level * u32(LAYERS) + cell.z) * 128u + slot.y) * 128u + slot.x;
    let round = job.w & 15;
    var light = vec4<f32>(sunlit, sky);
    var seen = vec4<f32>(way, hidden);
    if round > 0 {
        light += found[at_slot * 2u];
        seen += found[at_slot * 2u + 1u];
    }
    found[at_slot * 2u] = light;
    found[at_slot * 2u + 1u] = seen;
    // (a probe that has light to show keeps it until all its rays are back)
    if job.w >= 16 && round < 7 { return; }
    let one = 1.0 / (f32(RAYS) * f32(round + 1));
    textureStore(sunlit_map, place, light * one);
    textureStore(sky_map, place, seen * one);
}
