// The terrain's vertices (`grid_mesh` in `tahiti.rs`): each knows what it is at its mesh's level of
// detail and at the next, and goes over into that with distance, so that by the distance where the
// levels are exchanged they are the same. Shared by the terrain's two vertex shaders.

/// The two numbers from 0 to 1 packed in one (`pair`): at this level of detail, at the next.
fn here(v: f32) -> f32 {
    return (v - floor(v / 4096.0) * 4096.0) / 4095.0;
}

fn next(v: f32) -> f32 {
    return floor(v / 4096.0) / 4095.0;
}

/// How far a vertex at `world` has gone over into the next level of detail, 0 to 1. `tag`: by which
/// distance it has, and how high its chunk's middle stands (`level_tag`; 0 for the fine patch round
/// the camera, which goes by the distance itself).
fn ground_level(tag: u32, world: vec3<f32>, eye: vec3<f32>) -> f32 {
    let until = f32(tag & 0xffffu);
    if until == 0.0 { return 0.0; }
    let centre = tag >> 16u;
    if centre == 0u {
        return smoothstep(until * 0.45, until, distance(world, eye));
    }
    // (as `stream_terrain` measures it: seen from high up it is further)
    let over = max(eye.y - (f32(centre) - 1000.0), 0.0) * 0.5;
    return smoothstep(until * 0.7, until, length(vec2<f32>(distance(world.xz, eye.xz), over)));
}

struct GroundPoint {
    /// How far the vertex is from where its mesh has it.
    shift: vec3<f32>,
    /// How far the canopy drawn here stands over the ground.
    canopy: f32,
    /// The share of beach sand, or sediment (below 0).
    share: f32,
    /// Whether it is the fine patch's.
    of_patch: bool,
}

fn ground_point(uv: vec2<f32>, uv_b: vec2<f32>, level: f32) -> GroundPoint {
    var out: GroundPoint;
    out.shift = vec3<f32>(here(uv.y) - 0.5, 0.0, next(uv.y) - 0.5) * 64.0 * level;
    out.shift.y = uv.x * level;
    let cover = abs(uv_b.x) - 1.0;
    out.canopy = mix(here(cover), next(cover), level) * 32.0;
    out.share = mix(here(uv_b.y), next(uv_b.y), level) * 2.0 - 1.0;
    out.of_patch = uv_b.x < 0.0;
    return out;
}

/// The ground's normal as its mesh's level has it and as the next has it, gone over into the latter by `level`
/// (`grid_mesh`: x and z of each, the up of it worked out, for the ground faces up).
fn ground_normal(packed: vec3<f32>, level: f32) -> vec3<f32> {
    let here = vec3<f32>(here(packed.x), 0.0, here(packed.y)) * 2.0 - 1.0;
    let next = vec3<f32>(next(packed.x), 0.0, next(packed.y)) * 2.0 - 1.0;
    let a = vec3<f32>(here.x, sqrt(max(1.0 - here.x * here.x - here.z * here.z, 0.0)), here.z);
    let b = vec3<f32>(next.x, sqrt(max(1.0 - next.x * next.x - next.z * next.z, 0.0)), next.z);
    return normalize(mix(a, b, level));
}

fn ground_colour(packed: vec4<f32>, level: f32) -> vec4<f32> {
    let a = vec4<f32>(here(packed.x), here(packed.y), here(packed.z), here(packed.w));
    let b = vec4<f32>(next(packed.x), next(packed.y), next(packed.z), next(packed.w));
    return mix(a * a, b * b, level) * 2.0;
}
