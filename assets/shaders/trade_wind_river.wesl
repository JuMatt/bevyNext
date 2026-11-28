// Rivers, cascades and waterfalls of the `tahiti` layout (`examples/3d/meshlet_forest/rivers.rs`).
//
// Each river is a ribbon: the first UV set holds the position across it (-1 at the left bank,
// 1 at the right) and the distance downstream in metres, the second the water's slope (drop
// over run) and the river's half width. Everything moves downstream at a speed that grows with
// the slope: ripples on calm stretches, white streaks on rapids, and where the slope is that of
// a cliff, a falling curtain of white water. Clear stream water shows its stony bed, tinted by
// depth; the sky reflects by Fresnel; Bevy's lighting adds the sun.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{globals, view, lights},
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_types,
    pbr_functions,
};

@if(DEPTH_PREPASS)
import bevy_pbr::render::{
    mesh_view_bindings::depth_prepass_texture,
    view_transformations::{depth_ndc_to_view_z, position_world_to_view},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tint: vec4<f32>;

/// Depth of water under this pixel, in metres, measured against the scene behind it (the depth
/// prepass); negative when there is no prepass.
fn measured_depth(in: VertexOutput, v: vec3<f32>) -> f32 {
@if(DEPTH_PREPASS) {
    let raw = textureLoad(depth_prepass_texture, vec2<i32>(in.position.xy), 0);
    let scene_z = depth_ndc_to_view_z(raw);
    let water_z = position_world_to_view(in.world_position.xyz).z;
    // View space looks down -z: the scene lies further (more negative) than the water
    let behind = max(water_z - scene_z, 0.0);
    // Along the ray, then straight down
    let along = behind * length(in.world_position.xyz - view.world_position.xyz) / max(-water_z, 1e-3);
    return along * max(abs(v.y), 0.05);
}
    return -1.0;
}

/// Slopes at which water turns to rapids, and to a waterfall (`rivers.rs`).
const RAPIDS: f32 = 0.12;
const FALL: f32 = 0.45;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(127.1, 311.7));
    return fract(sin(dot(q, vec2<f32>(12.9898, 78.233)) + q.x * q.y) * 43758.5453);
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

/// The water sits in a bed carved finer than the far terrain's meshes: past the fine patch
/// the terrain's triangles bridge over the bed and would bury the water. Drawn a little
/// towards the camera, in proportion to the distance (about the terrain's error there), it
/// shows; ridges still hide it, being far thicker than that.
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    let to_eye = view.world_position.xyz - world.xyz;
    let distance = length(to_eye);
    // Pulled along the view ray (which never moves it on screen, only wins the depth test):
    // a few cm near, more past 150 m, where the terrain's coarser meshes cut across the
    // carved channel and would otherwise hide the water
    let pulled = world.xyz + to_eye / max(distance, 1e-3)
        * min(0.15 + max(distance - 150.0, 0.0) * 0.008, distance * 0.2);
    out.world_position = world;
    out.position = position_world_to_clip(pulled);
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

/// Slope of the ripple pattern at `x` across, `y` downstream.
fn ripple(x: f32, y: f32) -> vec2<f32> {
    let q = vec2<f32>(x * 0.9, y * 0.6);
    let n0 = value_noise(q);
    let n1 = value_noise(q + vec2<f32>(0.37, 0.0));
    let n2 = value_noise(q + vec2<f32>(0.0, 0.37));
    return vec2<f32>(n1 - n0, n2 - n0);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let across = in.uv.x;
    let along = in.uv.y;
    // (a lake carries minus its depth there instead of a slope)
    let slope = max(in.uv_b.x, 0.0);
    let lake_depth = max(-in.uv_b.x, 0.0);
    let half_width = in.uv_b.y;
    let lake = half_width > 39.0;
    let p = in.world_position.xyz;
    let to_eye = view.world_position.xyz - p;
    let distance = length(to_eye);
    let v = to_eye / distance;

    // Flow: metres per second downstream, faster in the middle than at the banks
    let speed = (1.0 + 9.0 * saturate(slope)) * (1.0 - 0.6 * across * across);
    let t = globals.time;
    let x = across * half_width;
    // Ripples carried downstream (two layers half a cycle apart, crossfaded, so the pattern
    // never stretches)
    let cycle = 2.0;
    let phase_a = fract(t / cycle);
    let phase_b = fract(t / cycle + 0.5);
    let wa = 1.0 - abs(phase_a * 2.0 - 1.0);
    var slope_n = ripple(x, along - speed * cycle * phase_a) * wa
        + ripple(x, along - speed * cycle * phase_b + 13.0) * (1.0 - wa);
    if lake {
        slope_n = vec2<f32>(value_noise(p.xz * 0.5 + t * 0.3) - 0.5, value_noise(p.xz * 0.5 - t * 0.27 + 5.0) - 0.5) * 0.3;
    }
    let fade = 1.0 / (1.0 + distance / 150.0);
    let rough = 0.25 + 1.2 * saturate(slope / RAPIDS);
    let normal = normalize(vec3<f32>(-slope_n.x * rough * fade, 1.0, -slope_n.y * rough * fade));

    // White water: streaks stretched downstream on rapids, the whole width on falls, and a
    // line of foam where the water meets the banks
    let rapids = smoothstep(RAPIDS * 0.6, FALL, slope);
    let falls = smoothstep(FALL * 0.8, FALL * 1.4, slope);
    let streak = value_noise(vec2<f32>(x * 1.6, (along - t * speed) * 0.25))
        * 0.6 + value_noise(vec2<f32>(x * 4.0, (along - t * speed * 1.3) * 0.7)) * 0.4;
    var foam = rapids * smoothstep(0.55 - 0.35 * rapids, 0.85, streak);
    foam = max(foam, falls * (0.75 + 0.25 * streak));
    foam = max(foam, smoothstep(0.75, 0.95, abs(across)) * 0.25 * select(1.0, 0.2, lake) * (0.5 + streak));
    foam = saturate(foam);

    // Clear water over a stony bed: deeper in the middle, red absorbed first
    // (a lake is deep: dark blue-green, its bed lost)
    // The real depth where the prepass gives it (no stripes from per-vertex guesses), else
    // the shapes the mesh carries
    let guessed = select(max(0.15, (1.0 - across * across) * clamp(half_width * 0.08, 0.3, 2.0)), lake_depth, lake);
    let measured = measured_depth(in, v);
    let depth = select(guessed, min(measured, 30.0), measured >= 0.0);
    // Dark basalt boulders and pebbles, wet (linear colour)
    let stones = 0.035 + 0.03 * value_noise(p.xz * 1.3) + 0.02 * value_noise(p.xz * 4.1);
    let bed = vec3<f32>(stones, stones * 1.05, stones * 1.0);
    // A lake's water is darker than a stream's (tannins, silt): its bed fades within metres
    let absorption = select(vec3<f32>(0.5, 0.12, 0.09), vec3<f32>(1.1, 0.55, 0.42), lake);
    let transmittance = exp(-absorption * depth * 2.2);
    let sun = lights.directional_lights[0].color.rgb * view.exposure;
    let towards_sun = lights.directional_lights[0].direction_to_light;
    let light_in = sun * max(towards_sun.y, 0.0) + sun * vec3<f32>(0.14, 0.18, 0.25);
    // (clear but dark mountain water, a faint green from the forest above)
    let column = select(vec3<f32>(0.002, 0.008, 0.006), vec3<f32>(0.0012, 0.005, 0.0085), lake);
    let in_water = bed / 3.14159 * light_in * transmittance + column * light_in * (1.0 - transmittance.g);

    var pbr_input = pbr_types::pbr_input_new();
    pbr_input.flags = 0u;
    pbr_input.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr_input.V = v;
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = in.world_normal;
    pbr_input.N = normalize(mix(normal, vec3<f32>(0.0, 1.0, 0.0), foam * 0.6));
    pbr_input.material.base_color = vec4<f32>(vec3<f32>(0.92, 0.95, 0.96) * foam, 1.0);
    pbr_input.material.perceptual_roughness = mix(0.08, 0.75, foam);
    pbr_input.material.reflectance = vec3<f32>(mix(0.0, 0.5, foam));
    // The sky's reflection is added below, by Fresnel: none from the flat ambient light
    pbr_input.specular_occlusion = 0.0;
    var colour = pbr_functions::apply_pbr_lighting(pbr_input).rgb;

    let r = reflect(-v, pbr_input.N);
    let fresnel = 0.02 + 0.98 * pow(1.0 - saturate(dot(pbr_input.N, v)), 5.0);
    let sky = mix(vec3<f32>(0.62, 0.72, 0.86), vec3<f32>(0.22, 0.40, 0.78), pow(saturate(r.y), 0.5)) * sun * 0.05;
    // In a forested valley much of the sky is trees: a darker, greener reflection
    // A stream narrower than the crowns over it mirrors their dark undersides, almost no sky
    // (a sky reflection there read as a hole in the forest floor); open rivers see more sky
    let under_trees = select(mix(0.97, 0.7, smoothstep(3.0, 8.0, half_width)), 0.3, lake);
    let mirrored = mix(sky * 0.85, vec3<f32>(0.025, 0.05, 0.025) * sun * 0.05, under_trees);
    colour += (in_water * (1.0 - fresnel) + mirrored * fresnel) * (1.0 - foam);

    // Clear water: mostly the bed seen through it, the reflection taking over at grazing
    // angles; white water is opaque. The edge thins out over the stones, and from afar the
    // water all but vanishes (falls keep a faint white thread)
    let edge = 1.0 - smoothstep(0.7, 1.0, abs(across));
    let clear = mix(0.18, 0.6, fresnel);
    var alpha = max(clear, foam * 0.9) * max(edge, falls);
    // (streams vanish under the canopy from the air; the big rivers' water glints in their
    // gravel beds for kilometres, as from a plane)
    let big = smoothstep(5.0, 9.0, half_width);
    alpha *= max(1.0 - smoothstep(mix(350.0, 1500.0, big), mix(1500.0, 5000.0, big), distance), falls * 0.12);
    // Streams under the canopy: from more than a stone's throw only the trees show
    alpha *= mix(1.0 - smoothstep(60.0, 160.0, distance), 1.0, smoothstep(2.5, 6.0, half_width));
    // A lake: the bed shows through where it shoals, deep water is dark and opaque
    // (with the depth measured, shallows fade to nothing: the real shore shows through)
    let shallow_alpha = select(0.55, 0.0, measured >= 0.0);
    alpha = select(alpha, max(mix(shallow_alpha, 0.97, saturate(depth / 3.0)), clear * saturate(depth * 2.0)), lake);
    // A river's edge too, where its depth is known
    alpha = select(alpha, alpha * saturate(depth * 4.0), !lake && measured >= 0.0);

    var out: FragmentOutput;
    colour = select(min(colour, vec3<f32>(4000.0)), vec3<f32>(0.0), colour != colour);
    out.color = pbr_functions::main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, alpha));
    return out;
}
