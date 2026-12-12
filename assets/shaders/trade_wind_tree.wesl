// The island's trees: Bevy's standard material plus the terrain's lighting bake, so the
// mountains' shadows (long at sunset, far past the shadow cascades) and the sky a valley
// floor loses darken the forest as they darken the ground under it.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    mesh_view_bindings::{view, globals, lights},
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@if(MESHLET_MESH_MATERIAL_PASS)
import bevy_pbr::meshlet::visibility_buffer_resolve::resolve_vertex_output;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var bake: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var bake_sampler: sampler;
/// x, z of the bake's north-west corner, metres per texel east and south.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> bake_grid: vec4<f32>;
/// Baked bounce light (`bounce_bake` in `tahiti.rs`): sunlit terrain this point sees.
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var bounce_map: texture_2d<f32>;
/// The bake's bounce (coloured by the surfaces it came off), relative to the open sky's light
const BOUNCE_LIGHT: f32 = 1.0;

/// The crown in the model's space: centre x, y, z and horizontal radius.
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> crown: vec4<f32>;
/// x: 1 for leaves; y: 1 for a rock; z: 1 for what stands on the ground.
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> tree_flags: vec4<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(106) var relief_near: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var relief_far: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var relief_sampler: sampler;

// ---- The land's relief and light around the camera (`relief.rs`): the terrain's and the trees'
// shaders hold the same code ----
const RELIEF_SPACING: vec2<f32> = vec2<f32>(4.0, 12.0);
const RELIEF_SIDE: f32 = 2048.0;
/// How far from the camera a level goes, in texels: its tiles less the one the camera is in.
const RELIEF_REACH: f32 = 768.0;

struct Relief {
    /// The ground's normal, finer than the mesh's.
    normal: vec3<f32>,
    /// The sun seen, 0 to 1, with the sharp edge of a shadow cast by land.
    sun: f32,
    /// The share of the sky seen.
    sky: f32,
    /// How much of this there is here: 0 past its reach and where it is not traced yet.
    weight: f32,
}

fn relief_at(map: vec2<f32>) -> Relief {
    let off = abs(map - view.world_position.xz - globals.origin);
    let far = max(off.x, off.y);
    let a = textureSampleLevel(relief_near, relief_sampler, map / (RELIEF_SIDE * RELIEF_SPACING.x), 0.0);
    let b = textureSampleLevel(relief_far, relief_sampler, map / (RELIEF_SIDE * RELIEF_SPACING.y), 0.0);
    let reach = RELIEF_SPACING * RELIEF_REACH;
    let wa = (1.0 - smoothstep(reach.x * 0.8, reach.x, far)) * smoothstep(0.0, 0.05, a.a);
    let wb = (1.0 - smoothstep(reach.y * 0.8, reach.y, far)) * smoothstep(0.0, 0.05, b.a) * (1.0 - wa);
    let total = wa + wb;
    var out: Relief;
    out.weight = total;
    if total <= 0.0 {
        out.normal = vec3<f32>(0.0, 1.0, 0.0);
        out.sun = 1.0;
        out.sky = 1.0;
        return out;
    }
    let xz = (a.xy * wa + b.xy * wb) / total;
    out.normal = normalize(vec3<f32>(xz.x, sqrt(max(1.0 - dot(xz, xz), 0.01)), xz.y));
    // (each level's depth in the shadow first: mixed as depths, two edges gave a third)
    out.sun = (smoothstep(0.5, -0.5, a.b) * wa + smoothstep(0.5, -0.5, b.b) * wb) / total;
    out.sky = (a.a * wa + b.a * wb) / total;
    return out;
}

/// Half the height of a crown beside its radius, and how far into it the sun gets, in radii.
const CROWN_TALL: f32 = 0.75;
const CROWN_OPEN: f32 = 0.3;
/// The leaves' light seen in bulk beside single leaves'.
const CROWN_LIGHT: f32 = 1.15;

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

/// As the terrain's (`trade_wind_terrain_fragment.wesl`).
const SKY_SHARE: f32 = 0.35;

@fragment
fn fragment(
@if(MESHLET_MESH_MATERIAL_PASS)
    @builtin(position) frag_coord: vec4<f32>,
@if(!MESHLET_MESH_MATERIAL_PASS)
    vertex_output: VertexOutput,
@if(!MESHLET_MESH_MATERIAL_PASS)
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(MESHLET_MESH_MATERIAL_PASS)
    let vertex_output = resolve_vertex_output(frag_coord);
@if(MESHLET_MESH_MATERIAL_PASS)
    let is_front = true;

    var pbr_input = pbr_input_from_standard_material(vertex_output, is_front);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);

    // How much of the sun a point inside its own crown sees, past the shadow maps
    var crown_sun = 1.0;
    // 1 at the top of a crown, which stands clear of its neighbours, 0 from below its middle
    var crown_top = 0.0;
@if(MESHLET_MESH_MATERIAL_PASS) {
    // The crown as one shape, from the distance where single leaves stop resolving: leaves
    // shaded by the normal of a dome around the crown's centre (lit side, shaded side, darker
    // rim), the inside of the crown less open to the sky, and each tree a little different
    // in tone, as real canopy reads from a distance; near by, the leaves' own shading
    {
        let leaf = tree_flags.x > 0.5;
        let o = vertex_output.instance_origin;
        let up = vec3<f32>(0.0, o.w, 0.0);
        let centre = o.xyz + vertex_output.instance_axis_x * crown.x + up * crown.y + vertex_output.instance_axis_z * crown.z;
        let radius = crown.w * length(vertex_output.instance_axis_x);
        let rel = vertex_output.world_position.xyz - centre;
        let distance = length(vertex_output.world_position.xyz - view.world_position.xyz);
        let far = smoothstep(15.0, 60.0, distance);
        // Inside the crown: the outer shell's leaves shade it (and the branches in it, whose
        // pale bark poked through the distant canopy as light specks)
        let depth = saturate(length(rel / vec3<f32>(radius, radius * 0.6, radius)));
        let inner = smoothstep(0.35, 0.95, depth);
        // Past the shadow maps nothing shaded a crown but its neighbours (the bake): its inside
        // and its far side were lit as its top, and the forest from the air had half the
        // contrast of a photograph. The sun reaches a leaf through what is left of the crown
        // towards it: the way out of the crown's ellipsoid, thinning exponentially
        // (a rock or a fern, drawn by this shader too, has no crown: its radius is zero)
        if crown.w > 0.0 {
            crown_top = smoothstep(-0.1, 0.6, rel.y / (radius * CROWN_TALL));
            let to_sun = lights.directional_lights[0].direction_to_light;
            let size = vec3<f32>(radius, radius * CROWN_TALL, radius);
            let inside = rel / size;
            let along = to_sun / size;
            let a = dot(along, along);
            let b = dot(inside, along);
            let way = max((sqrt(max(b * b - a * (dot(inside, inside) - 1.0), 0.0)) - b) / a, 0.0);
            crown_sun = mix(1.0, 0.04 + 0.96 * exp(-way / (radius * CROWN_OPEN)), smoothstep(120.0, 280.0, distance));
        }
        if leaf {
            // (flattened: tropical crowns are broader than tall)
            let dome = normalize(vec3<f32>(rel.x, rel.y * 1.6 + radius * 0.35, rel.z));
            pbr_input.N = normalize(mix(pbr_input.N, dome, far * 0.75));
            pbr_input.diffuse_occlusion *= mix(0.45, 1.0, inner);
            // A leaf mirrors what it faces: in a crown, other leaves, and the sky only from its
            // outer shell. (Only the diffuse light was dimmed: shaded leaves kept the whole
            // sky's glint and the crowns' shade was blue-grey, where a photograph's is green)
            pbr_input.specular_occlusion *= mix(0.1, 0.5, inner);
            // Seen in bulk leaves are matte: the dome's normals, all alike, gathered their
            // glints into a grey film over the whole crown
            pbr_input.material.reflectance *= 1.0 - 0.8 * far;
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.9, far);
            // Per tree: brightness and a shift between yellow- and blue-green
            let h = hash2(floor(o.xz * 0.37) + 0.5);
            let tone = mix(vec3<f32>(0.86, 0.9, 0.95), vec3<f32>(1.12, 1.08, 0.9), h);
            // (the dome's normals face the sky more than single leaves do: about 20 % more
            // light, measured, mostly taken back so the canopy only gains structure)
            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(1.0), tone * CROWN_LIGHT, far), pbr_input.material.base_color.a);
        } else {
            let in_crown = 1.0 - smoothstep(0.9, 1.2, depth);
            let shade = mix(1.0, 0.35, in_crown * far);
            pbr_input.diffuse_occlusion *= shade;
            pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, pbr_input.material.base_color.a);
        }
    }
}

    // (the bake is laid out on the map; world positions are near a moving origin, which
    // `globals.origin` gives. Not through this material: changing a material leaves the
    // meshlet pass without it for a frame, and the whole forest blinked when the origin moved)
    let uv = (vertex_output.world_position.xz + globals.origin - bake_grid.xy) / (bake_grid.zw * vec2<f32>(textureDimensions(bake)));
    let baked = textureSampleLevel(bake, bake_sampler, uv, 0.0);
    // (the bake's 30 m cells: a soft edge rather than a stepped one where the shadow ends)
    let bounce_sample = textureSampleLevel(bounce_map, bake_sampler, uv, 0.0);
    // The crowns' shade on each other (the bounce bake's alpha over the terrain's sun): the
    // nearest shadow maps resolve it crown by crown, the coarser ones beyond about 100 m cannot,
    // and the forest there looked sunlit, a shadow front following the camera. From 30 to 140 m
    // the bake's share takes over, so the forest has the same shade near and far, and the near
    // maps add only the detail
    let crown_shade = saturate(bounce_sample.a / max(baked.b, 0.02));
    // (the crowns' tops stand in the sun: their neighbours shade what is below)
    let self_shade = mix(1.0, mix(crown_shade, 1.0, crown_top), smoothstep(30.0, 140.0, length(vertex_output.world_position.xz - view.world_position.xz)));
    let relief = relief_at(vertex_output.world_position.xz + globals.origin);
    let sun_seen = mix(smoothstep(0.15, 0.85, baked.b), relief.sun, relief.weight) * self_shade;
    // Crowns stand 20 to 30 m above the ground the bake measured: they see more of the sky
    // (things on the ground see what the ground sees: `tree_flags.z`)
    let sky_seen = mix(mix(baked.a, relief.sky, relief.weight), 1.0, select(0.35, 0.0, tree_flags.z > 0.5));
    let bounce = bounce_sample.rgb * BOUNCE_LIGHT;
    let outside = any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0));
    let lit = select((sun_seen + SKY_SHARE * (sky_seen + bounce)) / (1.0 + SKY_SHARE), vec3<f32>(1.0), outside);
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * lit, pbr_input.material.base_color.a);
    // And on the sun itself, as a shadow map would: through the albedo it dimmed only the
    // leaves' diffuse light, while their glint (specular, bright facing a low sun) stayed, and
    // past the near shadow maps the forest sparkled gold where it should be in shade
    pbr_input.directional_shadow_factor *= select(sun_seen, 1.0, outside) * crown_sun;

@if(MESHLET_MESH_MATERIAL_PASS) {
    // Where a plant or a rock meets the ground little light gets in: its foot is darker, and
    // a plant's lower leaves are under its upper ones. (No ray is traced for this: the
    // screen-space ambient occlusion that would give it costs 15 ms here.)
    if tree_flags.z > 0.5 {
        let above = vertex_output.world_position.y - vertex_output.instance_origin.y;
        let reach = mix(0.45, 0.28, step(0.001, tree_flags.y)) * vertex_output.instance_origin.w;
        let contact = mix(0.62, 1.0, smoothstep(-0.05, reach, above));
        pbr_input.diffuse_occlusion *= contact;
        pbr_input.specular_occlusion *= contact;
    }
}

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(vertex_output, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4<f32>(select(min(out.color.rgb, vec3<f32>(4000.0)), vec3<f32>(0.0), out.color.rgb != out.color.rgb), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
