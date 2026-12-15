import package::meshlet::bindings::{
    MeshletAabb,
    DispatchIndirectArgs,
    InstancedOffset,
    depth_pyramid,
    view,
    previous_view,
    meshlet_instance_uniforms,
};
import bevy_render::maths::affine3_to_square;
import package::render::mesh_types::MESH_FLAGS_MESHLET_NEAR_DETAIL_BIT;

/// Metres of simplification error treated as none (see `lod_error_is_imperceptible`).
const MESHLET_ERROR_FLOOR: f32 = 0.025;
/// For instances with `MeshletNearDetail`: a perspective camera's allowed error is this share of its
/// pixel error out to `MESHLET_NEAR_FROM` metres, the whole of it from `MESHLET_NEAR_TO` on. Within
/// 120 m those trees keep the detail they had at 60 m, their single leaves, instead of their coarser
/// levels (voxel faces, blocky) (Trade Wind's user: "more generous in the 30m - 400m area, less
/// blocky", then "lets try 120m", for the trees behind the beaches). Past that the leaves are about
/// a pixel and finer only costs.
const MESHLET_NEAR_ERROR: f32 = 0.5;
const MESHLET_NEAR_FROM: f32 = 120.0;
const MESHLET_NEAR_TO: f32 = 200.0;

/// The share of the pixel error allowed `d` world units off for the instance: all of it, unless it
/// has `MeshletNearDetail`. It never falls with the distance, so a coarser level is never let
/// through nearer than a finer one is: the cut stays consistent.
fn near_error_share(d: f32, instance_id: u32) -> f32 {
    if (meshlet_instance_uniforms[instance_id].flags & MESH_FLAGS_MESHLET_NEAR_DETAIL_BIT) == 0u {
        return 1.0;
    }
    return mix(MESHLET_NEAR_ERROR, 1.0, smoothstep(MESHLET_NEAR_FROM, MESHLET_NEAR_TO, d));
}

/// Whether `simplification_error` covers less than `max_pixel_error` pixels of the view.
///
/// Shadow views pass `lod_camera`, the position of the camera the shadow is drawn for and the
/// factor turning error over distance into a fraction of that camera's allowed error (zero
/// to disable). Detail the camera could not resolve on the caster itself is then left out of
/// the shadow as well, however fine the shadow map is.
///
/// https://github.com/zeux/meshoptimizer/blob/1e48e96c7e8059321de492865165e9ef071bffba/demo/nanite.cpp#L115
fn lod_error_is_imperceptible(lod_sphere: vec4<f32>, simplification_error: f32, instance_id: u32, max_pixel_error: f32, lod_camera: vec4<f32>) -> bool {
    let world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local);
    let world_scale = max(length(world_from_local[0]), max(length(world_from_local[1]), length(world_from_local[2])));
    let camera_pos = view.world_position;
    // Detail finer than `MESHLET_ERROR_FLOOR` metres counts as no error, so no level finer than
    // that is drawn however near the camera. A tree's finest leaves (a million triangles) seen
    // from inside a canopy cost 57 ms of vertex work for nothing visible. Subtracting keeps
    // errors ordered, so the selection stays consistent across the hierarchy
    let world_error = max(simplification_error * world_scale - MESHLET_ERROR_FLOOR, 0.0);

    if lod_camera.w > 0.0 {
        let world_sphere_center = (world_from_local * vec4<f32>(lod_sphere.xyz, 1.0)).xyz;
        let d = distance(world_sphere_center, lod_camera.xyz) - lod_sphere.w * world_scale;
        if world_error * lod_camera.w < max(d, 0.05) {
            return true;
        }
    }

    let projection = view.clip_from_view;
    if projection[3][3] == 1.0 {
        // Orthographic
        let proj = projection[1][1];
        let height = 2.0 / proj;
        let norm_error = world_error / height;
        return norm_error * view.viewport.w < max_pixel_error;
    } else {
        // Perspective
        var near = projection[3][2];
        let world_sphere_center = (world_from_local * vec4<f32>(lod_sphere.xyz, 1.0)).xyz;
        let world_sphere_radius = lod_sphere.w * world_scale;
        let d_pos = world_sphere_center - camera_pos;
        let d = sqrt(dot(d_pos, d_pos)) - world_sphere_radius;
        let norm_error = world_error / max(d, near) * projection[1][1] * 0.5;
        return norm_error * view.viewport.w < max_pixel_error * near_error_share(d, instance_id);
    }
}

/// The largest simplification error, in the mesh's units, that `lod_error_is_imperceptible` lets
/// pass for `lod_sphere`: what a mesh that changes with distance measures the distance by.
fn tolerated_error(lod_sphere: vec4<f32>, instance_id: u32, max_pixel_error: f32, lod_camera: vec4<f32>) -> f32 {
    let world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local);
    let world_scale = max(length(world_from_local[0]), max(length(world_from_local[1]), length(world_from_local[2])));
    let world_sphere_center = (world_from_local * vec4<f32>(lod_sphere.xyz, 1.0)).xyz;
    let radius = lod_sphere.w * world_scale;
    var world_error = 0.0;
    if lod_camera.w > 0.0 {
        world_error = max(distance(world_sphere_center, lod_camera.xyz) - radius, 0.05) / lod_camera.w;
    }
    let projection = view.clip_from_view;
    if projection[3][3] == 1.0 {
        world_error = max(world_error, max_pixel_error * 2.0 / (projection[1][1] * view.viewport.w));
    } else {
        let d = max(distance(world_sphere_center, view.world_position) - radius, projection[3][2]);
        world_error = max(world_error, max_pixel_error * near_error_share(d, instance_id) * d * 2.0 / (projection[1][1] * view.viewport.w));
    }
    return (world_error + MESHLET_ERROR_FLOOR) / world_scale;
}

/// The share of a run's leaves still drawn where `error` is tolerated (over 1.43 all of them):
/// `foliage_share` in `from_mesh.rs`.
fn foliage_share(error: f32, thin: vec2<f32>) -> f32 {
    let t = (error - thin.x) / (thin.y - thin.x);
    if t < 0.167 {
        return mix(1.4286, 0.5, smoothstep(0.0, 0.167, t));
    }
    let near = mix(thin.x, thin.y, 0.167) / error;
    return 0.5 * near * near * (1.0 - smoothstep(0.45, 1.0, t));
}

/// The same for leaves that grow as the others go: `loose_foliage_share` in `from_mesh.rs`.
fn loose_foliage_share(error: f32, thin: vec2<f32>) -> f32 {
    let times = error / thin.x;
    if times < 1.2 {
        return mix(1.4286, 1.0, smoothstep(1.0, 1.2, times));
    }
    let t = (error - thin.x) / (thin.y - thin.x);
    return max(1.44 / (times * times), 0.0625) * (1.0 - smoothstep(0.5, 1.0, t));
}

/// How much of an instance is drawn `distance` metres from the camera (`MeshletFade`): all of it
/// nearer than its own place between the two distances, nothing from there on, pixel by pixel
/// over the last tenth; or all of them alike over the whole way.
fn instance_share(instance_id: u32, distance: f32) -> f32 {
    let packed = meshlet_instance_uniforms[instance_id].first_vertex_index;
    if packed == 0u { return 1.0; }
    let between = unpack2x16float(packed);
    // (`MeshletFade::together`)
    if between.x < 0.0 { return 1.0 - smoothstep(-between.x, between.y, distance); }
    // (its own place from which way it is turned: the same wherever the render origin is, and
    // whichever entity draws it)
    let turned = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local)[0].xyz;
    let end = mix(between.x, between.y, fract(atan2(turned.z, turned.x) * 7.0));
    return saturate((end - distance) / (end * 0.1));
}

fn normalize_plane(p: vec4<f32>) -> vec4<f32> {
    return p / length(p.xyz);
}

/// https://fgiesen.wordpress.com/2012/08/31/frustum-planes-from-the-projection-matrix/
/// https://fgiesen.wordpress.com/2010/10/17/view-frustum-culling/
/// `aabb` grown by how far wind can move the instance's vertices, in its local units (kept in
/// the instance's `tag`, zero without wind).
fn with_wind_margin(aabb: MeshletAabb, instance_id: u32) -> MeshletAabb {
    let margin = bitcast<f32>(meshlet_instance_uniforms[instance_id].tag);
    return MeshletAabb(aabb.center, aabb.half_extent + vec3<f32>(margin));
}

fn aabb_in_frustum(aabb_in: MeshletAabb, instance_id: u32) -> bool {
    let aabb = with_wind_margin(aabb_in, instance_id);
    let world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local);
    return aabb_in_clip_frustum(aabb, view.clip_from_world * world_from_local);
}

/// Whether a box given in world space is at least partly inside the view frustum.
fn world_aabb_in_frustum(aabb: MeshletAabb) -> bool {
    return aabb_in_clip_frustum(aabb, view.clip_from_world);
}

fn aabb_in_clip_frustum(aabb: MeshletAabb, clip_from_local: mat4x4<f32>) -> bool {
    let row_major = transpose(clip_from_local);
    let planes = array(
        row_major[3] + row_major[0],
        row_major[3] - row_major[0],
        row_major[3] + row_major[1],
        row_major[3] - row_major[1],
        row_major[2],
    );

    for (var i = 0; i < 5; i++) {
        let plane = normalize_plane(planes[i]);
        let flipped = aabb.half_extent * sign(plane.xyz);
        if dot(aabb.center + flipped, plane.xyz) <= -plane.w {
            return false;
        }
    }
    return true;
}

struct ScreenAabb {
    min: vec3<f32>,
    max: vec3<f32>,
}

fn min8(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>, e: vec3<f32>, f: vec3<f32>, g: vec3<f32>, h: vec3<f32>) -> vec3<f32> {
    return min(min(min(a, b), min(c, d)), min(min(e, f), min(g, h)));
}

fn max8(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>, e: vec3<f32>, f: vec3<f32>, g: vec3<f32>, h: vec3<f32>) -> vec3<f32> {
    return max(max(max(a, b), max(c, d)), max(max(e, f), max(g, h)));
}

fn min8_4(a: vec4<f32>, b: vec4<f32>, c: vec4<f32>, d: vec4<f32>, e: vec4<f32>, f: vec4<f32>, g: vec4<f32>, h: vec4<f32>) -> vec4<f32> {
    return min(min(min(a, b), min(c, d)), min(min(e, f), min(g, h)));
}

/// https://zeux.io/2023/01/12/approximate-projected-bounds/
fn project_aabb(clip_from_local: mat4x4<f32>, near: f32, aabb: MeshletAabb, out: ptr<function, ScreenAabb>) -> bool {
    let extent = aabb.half_extent * 2.0;
    let sx = clip_from_local * vec4<f32>(extent.x, 0.0, 0.0, 0.0);
    let sy = clip_from_local * vec4<f32>(0.0, extent.y, 0.0, 0.0);
    let sz = clip_from_local * vec4<f32>(0.0, 0.0, extent.z, 0.0);

    let p0 = clip_from_local * vec4<f32>(aabb.center - aabb.half_extent, 1.0);
    let p1 = p0 + sz;
    let p2 = p0 + sy;
    let p3 = p2 + sz;
    let p4 = p0 + sx;
    let p5 = p4 + sz;
    let p6 = p4 + sy;
    let p7 = p6 + sz;

    let depth = min8_4(p0, p1, p2, p3, p4, p5, p6, p7).w;
    // do not occlusion cull if we are inside the aabb
    if depth < near {
        return false;
    }

    let dp0 = p0.xyz / p0.w;
    let dp1 = p1.xyz / p1.w;
    let dp2 = p2.xyz / p2.w;
    let dp3 = p3.xyz / p3.w;
    let dp4 = p4.xyz / p4.w;
    let dp5 = p5.xyz / p5.w;
    let dp6 = p6.xyz / p6.w;
    let dp7 = p7.xyz / p7.w;
    let min = min8(dp0, dp1, dp2, dp3, dp4, dp5, dp6, dp7);
    let max = max8(dp0, dp1, dp2, dp3, dp4, dp5, dp6, dp7);
    var vaabb = vec4<f32>(min.xy, max.xy);
    // convert ndc to texture coordinates by rescaling and flipping Y
    vaabb = vaabb.xwzy * vec4<f32>(0.5, -0.5, 0.5, -0.5) + 0.5;
    (*out).min = vec3<f32>(vaabb.xy, min.z);
    (*out).max = vec3<f32>(vaabb.zw, max.z);
    return true;
}

fn sample_hzb(smin: vec2<u32>, smax: vec2<u32>, mip: i32) -> f32 {
    let texel = vec4<u32>(0, 1, 2, 3);
    let sx = min(smin.x + texel, smax.xxxx);
    let sy = min(smin.y + texel, smax.yyyy);
    // TODO: switch to min samplers when wgpu has them
    // sampling 16 times a finer mip is worth the extra cost for better culling
    let a = sample_hzb_row(sx, sy.x, mip);
    let b = sample_hzb_row(sx, sy.y, mip);
    let c = sample_hzb_row(sx, sy.z, mip);
    let d = sample_hzb_row(sx, sy.w, mip);
    return min(min(a, b), min(c, d));
}

fn sample_hzb_row(sx: vec4<u32>, sy: u32, mip: i32) -> f32 {
    let a = textureLoad(depth_pyramid, vec2(sx.x, sy), mip).x;
    let b = textureLoad(depth_pyramid, vec2(sx.y, sy), mip).x;
    let c = textureLoad(depth_pyramid, vec2(sx.z, sy), mip).x;
    let d = textureLoad(depth_pyramid, vec2(sx.w, sy), mip).x;
    return min(min(a, b), min(c, d));
}

fn occlusion_cull_screen_aabb(aabb: ScreenAabb, screen: vec2<f32>) -> bool {
    let hzb_size = vec2<f32>(textureDimensions(depth_pyramid).xy);
    let aabb_min = aabb.min.xy * hzb_size;
    let aabb_max = aabb.max.xy * hzb_size;

    let min_texel = vec2<u32>(max(aabb_min, vec2<f32>(0.0)));
    let max_texel = vec2<u32>(min(aabb_max, hzb_size - 1.0));
    let size = max_texel - min_texel;
    let max_size = max(size.x, size.y);

    // note: add 1 before max because the unsigned overflow behavior is intentional
    // it wraps around firstLeadingBit(0) = ~0 to 0
    // TODO: we actually sample a 4x4 block, so ideally this would be `max(..., 3u) - 3u`.
    var mip = max(firstLeadingBit(max_size) + 1u, 2u) - 2u;

    if any((max_texel >> vec2(mip)) > (min_texel >> vec2(mip)) + 3) {
        mip += 1u;
    }

    let smin = min_texel >> vec2<u32>(mip);
    let smax = max_texel >> vec2<u32>(mip);

    let curr_depth = sample_hzb(smin, smax, i32(mip));
    return aabb.max.z <= curr_depth;
}

/// The smallest clip-space w that `project_aabb` takes as in front of the near plane, for a
/// `clip_from_world` matrix.
///
/// An orthographic view's w is always 1, and casters in front of its near plane are drawn
/// anyway (shadow views do not clip depth), so nothing is ever behind it. (It was worked out as
/// `[3][2] / [2][2]`, which holds for a projection but not for `clip_from_world`: an arbitrary
/// number, set by the light's direction and the camera's place. Above 1, every box of the view
/// was taken as crossing the near plane, so nothing was culled by occlusion and every cluster
/// went to the hardware rasterizer.)
fn near_plane_w(clip_from_world: mat4x4<f32>) -> f32 {
    return select(clip_from_world[3][2], 0.0, clip_from_world[3][3] == 1.0);
}

fn occlusion_cull_projection() -> mat4x4<f32> {
    @if(MESHLET_FIRST_CULLING_PASS)
    return previous_view.clip_from_world;
    @else
    return view.clip_from_world;
}

fn occlusion_cull_clip_from_local(instance_id: u32) -> mat4x4<f32> {
    @if(MESHLET_FIRST_CULLING_PASS)
    let prev_world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].previous_world_from_local);
    @if(MESHLET_FIRST_CULLING_PASS)
    return previous_view.clip_from_world * prev_world_from_local;
    @if(!MESHLET_FIRST_CULLING_PASS)
    let world_from_local = affine3_to_square(meshlet_instance_uniforms[instance_id].world_from_local);
    @if(!MESHLET_FIRST_CULLING_PASS)
    return view.clip_from_world * world_from_local;
}

fn should_occlusion_cull_aabb(aabb_in: MeshletAabb, instance_id: u32) -> bool {
    let aabb = with_wind_margin(aabb_in, instance_id);
    let near = near_plane_w(occlusion_cull_projection());
    let clip_from_local = occlusion_cull_clip_from_local(instance_id);
    return should_occlusion_cull_clip_aabb(aabb, clip_from_local, near);
}

/// Occlusion test for a box given in world space, such as a cell.
fn should_occlusion_cull_world_aabb(aabb: MeshletAabb) -> bool {
    let projection = occlusion_cull_projection();
    let near = near_plane_w(projection);
    return should_occlusion_cull_clip_aabb(aabb, projection, near);
}

fn should_occlusion_cull_clip_aabb(aabb: MeshletAabb, clip_from_local: mat4x4<f32>, near: f32) -> bool {
    var screen_aabb = ScreenAabb(vec3<f32>(0.0), vec3<f32>(0.0));
    if project_aabb(clip_from_local, near, aabb, &screen_aabb) {
        return occlusion_cull_screen_aabb(screen_aabb, view.viewport.zw);
    }
    return false;
}
