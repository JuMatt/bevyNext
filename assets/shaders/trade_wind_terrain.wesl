// Vertex shader of the `tahiti` terrain (`examples/3d/meshlet_forest/tahiti.rs`).
//
// The terrain carries the forest canopy as bumps (its height above the ground is in the second
// UV set's x). Near the camera, where real trees stand, the canopy sinks back to the ground and
// darkens to the forest floor, so the far forest hands over to the trees without a seam.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::view,
};
import super::trade_wind_ground::{ground_level, ground_point, ground_colour, ground_normal};

/// x, y: distances where the canopy rises from the under-canopy to full height; z, w: where it
/// rises from the ground to the under-canopy, in metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fade: vec4<f32>;
/// The fine patch's inner rectangle (min x, min z, max x, max z).
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> fine_patch: vec4<f32>;

/// Height share of the canopy kept among the real trees: none. (Half of it, to close the gaps
/// between the trees, stood over the small plants and drew scales on every steep slope; the
/// grown trees close the canopy themselves)
const UNDER: f32 = 0.0;
/// How light the lower canopy is beside the tops of the trees: it lies in the crowns' shade,
/// the dark between the crowns of any photograph from the air. (At 0.75, sunlit green domes
/// showed through every gap)
const UNDER_LIGHT: f32 = 0.3;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    let level = ground_level(mesh_functions::get_tag(vertex_in.instance_index), world.xyz, view.world_position);
    let ground = ground_point(vertex.uv, vertex.uv_b, level);
    world = vec4<f32>(world.xyz + ground.shift, 1.0);
    let canopy = ground.canopy;
    let distance = length(world.xz - view.world_position.xz);
    let under_canopy = smoothstep(fade.z, fade.w, distance);
    let rise = mix(under_canopy * UNDER, 1.0, smoothstep(fade.x, fade.y, distance));
    world.y -= canopy * (1.0 - rise);
    // Chunk vertices under the fine patch go well below it, out of sight
    let in_patch = all(world.xz > fine_patch.xy) && all(world.xz < fine_patch.zw);
    if in_patch && !ground.of_patch {
        world.y -= 60.0;
    }
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    // A hair nearer than the depth prepass drew it (2 cm at 1 km). The main pass keeps a
    // pixel only where its depth is not behind the prepass's, and the two pipelines round
    // this displaced position differently: a few pixels a frame lost the test and kept the
    // clear colour, new ones each frame while the camera moved (pale blue specks over the
    // dark forest in fast, low flight)
    out.position.z *= 1.00002;
    out.world_normal = mesh_functions::mesh_normal_local_to_world(ground_normal(vertex.normal, level), vertex_in.instance_index);
    // The canopy texture's coordinates (the map's, a tile every 32 m), from a point near the
    // camera (a multiple of 64 m, so the tiles stay where they were): small numbers, where
    // world positions tens of kilometres from the origin step by 2 mm, coarser than a grain
    // of the sand the fragment shader draws with them
    let anchor = round(view.world_position.xz / 64.0) * 64.0;
    out.uv = (world.xz - anchor) / 32.0;
    out.uv_b = vec2<f32>(canopy, ground.share);
    let painted = ground_colour(vertex.color, level);
    // Near by: the forest floor, undergrowth a little darker and yellower than the canopy it
    // replaces; among the trees, the lower canopy, in the crowns' shade
    let floor = painted.rgb * vec3<f32>(1.05, 1.0, 0.8);
    let shaded = painted.rgb * UNDER_LIGHT;
    var colour = mix(floor, shaded, under_canopy);
    colour = mix(colour, painted.rgb, smoothstep(fade.x, fade.y, distance));
    // (as the canopy rises, not wherever it is above nothing: the fine patch's border lies 3 cm
    // over the ground, and was shaded as the forest's, a dark band on beaches and through the
    // water that followed the bird)
    out.color = vec4<f32>(mix(painted.rgb, colour, smoothstep(0.3, 2.5, canopy)), painted.a);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}
