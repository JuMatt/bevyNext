//! Virtual shadow maps: clusters drawn into the pages they touch, small ones in software, large ones in
//! hardware (`virtual_shadows.rs`). Each texel goes where its page is kept, if the page is drawn in this
//! frame; of what falls on one, the nearest to the light stays.

import package::render::virtual_shadow_types::{
    LEVELS, PAGES, PAGE, SIDE, PAGE_TEXELS, VirtualShadows, texel_size, table_slot, texel_slot,
};
import package::meshlet::bindings::{
    InstancedOffset,
    MESHLET_FADE_NONE,
    MESHLET_FADE_PIXELS,
    MESHLET_FADE_PIXELS_OUT,
    MESHLET_CROWN_DEPTH,
    SHARE_FIXED,
    fades_in_pieces,
    get_meshlet_triangle_count,
    get_meshlet_vertex_count,
    get_meshlet_vertex_id,
    get_meshlet_vertex_position,
    meshlet_indices,
    meshlet_instance_uniforms,
    meshlet_piece_scale,
    meshlet_wind_offset,
    meshlets,
    raster_crown,
    raster_fade,
    raster_instance,
    raster_meshlet,
    raster_share,
    share_has_pixel,
};
import package::render::{
    mesh_functions::mesh_position_local_to_world,
    mesh_types::MESH_FLAGS_MESHLET_TWO_SIDED_BIT,
};
import bevy_render::maths::affine3_to_square;

struct ShadowCluster {
    instance: u32,
    meshlet: u32,
    level: u32,
}

@group(1) @binding(0) var<storage, read> shadows: VirtualShadows;
@group(1) @binding(1) var<storage, read> masks: array<u32>;
@group(1) @binding(2) var<storage, read> raster: array<ShadowCluster>;
@group(1) @binding(3) var<storage, read> counts: array<u32>;
@group(1) @binding(4) var<storage, read_write> pool: array<atomic<u32>>;

struct Constants {
    raster_slots: u32,
    wind_time: f32,
}
var<immediate> constants: Constants;

const DRAW: u32 = LEVELS * PAGES;

/// Where a page of a level is kept, in texels of the pool, if it is drawn in this frame; else -1.
fn page_place(level: u32, page: vec2<u32>) -> i32 {
    if (masks[DRAW + level * PAGES + page.y] & (1u << page.x)) == 0u { return -1; }
    let place = shadows.table[table_slot(level, shadows.params.corners[level].xy + vec2<i32>(page))].x;
    return select(i32((place - 1u) * PAGE_TEXELS), -1, place == 0u);
}

fn put(place: i32, at: vec2<u32>, z: f32) {
    let slot = u32(place) + texel_slot(at & vec2<u32>(PAGE - 1u));
    let depth = bitcast<u32>(clamp(z, 0.0, 1.0));
    // (looked at first: most of what falls here is behind something else already)
    if atomicLoad(&pool[slot]) < depth { atomicMax(&pool[slot], depth); }
}

/// Of a level: texels and depth from the world.
fn to_texels(level: u32, world: vec3<f32>) -> vec3<f32> {
    let at = (shadows.params.light_from_world[level] * vec4<f32>(world, 1.0)).xyz;
    return vec3<f32>((at.xy - shadows.params.windows[level].xy) / texel_size(level), at.z * shadows.params.depth.x + shadows.params.windows[level].z);
}

/// Where the grain of what is drawn on a share of its texels begins: it stays on the ground as the window moves.
fn grain_from(level: u32) -> vec2<f32> {
    return -vec2<f32>((shadows.params.corners[level].xy & vec2<i32>(15)) * i32(PAGE));
}

/// How much further from the light a cluster is put, as a depth.
fn set_back(cluster: InstancedOffset) -> f32 {
    let fade = raster_fade(cluster);
    if fade == MESHLET_FADE_NONE { return raster_share(cluster) * 2.0 * shadows.params.depth.x; }
    if fade == MESHLET_FADE_PIXELS && raster_crown(cluster) { return MESHLET_CROWN_DEPTH * shadows.params.depth.x; }
    return 0.0;
}

@if(SHADOW_SOFTWARE)
var<workgroup> corners: array<vec3<f32>, 256>;

@if(SHADOW_SOFTWARE)
struct Pen {
    /// Where the page is kept that is written to.
    place: i32,
    grained: bool,
    out: bool,
    share: f32,
    anchor: vec2<f32>,
}

@if(SHADOW_SOFTWARE)
var<private> pen: Pen;

@if(SHADOW_SOFTWARE)
fn draw(x: f32, y: f32, z: f32) {
    if pen.grained && share_has_pixel(vec2<f32>(x, y), pen.share, pen.anchor, SHARE_FIXED) == pen.out { return; }
    put(pen.place, vec2<u32>(vec2<f32>(x, y)), z);
}

@if(SHADOW_SOFTWARE)
fn edge(a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    return (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
}

@if(SHADOW_SOFTWARE)
fn least(v: vec3<f32>) -> f32 { return min(v.x, min(v.y, v.z)); }
@if(SHADOW_SOFTWARE)
fn most(v: vec3<f32>) -> f32 { return max(v.x, max(v.y, v.z)); }

/// `visibility_buffer_software_raster.wesl`, for a shadow map.
@if(SHADOW_SOFTWARE)
@compute
@workgroup_size(128) // a cluster a workgroup: one or two of its points a thread, then one triangle
fn rasterize(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_index) index: u32,
) {
    let n = group.x + group.y * groups.x;
    if n >= min(counts[8], constants.raster_slots) { return; }
    let entry = raster[n];
    let cluster = InstancedOffset(entry.instance, entry.meshlet);
    var meshlet = meshlets[raster_meshlet(cluster)];
    let fade = raster_fade(cluster);
    let share = raster_share(cluster);
    let pieces = get_meshlet_triangle_count(&meshlet) / 2u;
    let back = set_back(cluster);
    let instance = meshlet_instance_uniforms[raster_instance(cluster)];
    let world_from_local = affine3_to_square(instance.world_from_local);

    for (var i = 0u; i <= 128u; i += 128u) {
        let point = index + i;
        if point >= get_meshlet_vertex_count(&meshlet) { break; }
        var position = get_meshlet_vertex_position(&meshlet, point);
        if fades_in_pieces(fade) {
            let scale = meshlet_piece_scale(fade, share, point >> 2u, pieces);
            if scale <= 0.0 { continue; }
            let stem = get_meshlet_vertex_position(&meshlet, point & ~3u);
            position = stem + (position - stem) * scale;
        }
        let still = mesh_position_local_to_world(world_from_local, vec4(position, 1.0)).xyz;
        let at = to_texels(entry.level, still + meshlet_wind_offset(instance, still, constants.wind_time));
        corners[point] = vec3<f32>(at.xy, at.z - back);
    }
    workgroupBarrier();

    if index >= get_meshlet_triangle_count(&meshlet) { return; }
    if fades_in_pieces(fade) && meshlet_piece_scale(fade, share, index >> 1u, pieces) <= 0.0 { return; }
    pen.grained = fade == MESHLET_FADE_PIXELS || fade == MESHLET_FADE_PIXELS_OUT;
    pen.out = fade == MESHLET_FADE_PIXELS_OUT;
    pen.share = share;
    pen.anchor = grain_from(entry.level);

    let ids = meshlet.start_index_id + index * 3u + vec3<u32>(0u, 1u, 2u);
    // (y goes up here, not down: the corners in their own order)
    let a = corners[get_meshlet_vertex_id(ids[0])];
    var b = corners[get_meshlet_vertex_id(ids[1])];
    var c = corners[get_meshlet_vertex_id(ids[2])];
    var area = edge(a.xy, b.xy, c.xy);
    // (of a crown's closed surface what faces away from the light is behind the rest of it)
    if area < 0.0 && (instance.flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) != 0u && !raster_crown(cluster) {
        let d = b;
        b = c;
        c = d;
        area = -area;
    }
    if area <= 0.0 { return; }

    tri.x = vec3(b.y - c.y, c.y - a.y, a.y - b.y);
    tri.y = vec3(c.x - b.x, a.x - c.x, b.x - a.x);
    tri.z = vec3(a.z, b.z, c.z) / area;
    let last = f32(SIDE) - 1.0;
    let low = clamp(floor(vec2(least(vec3(a.x, b.x, c.x)), least(vec3(a.y, b.y, c.y)))), vec2(0.0), vec2(last));
    let high = clamp(ceil(vec2(most(vec3(a.x, b.x, c.x)), most(vec3(a.y, b.y, c.y)))), vec2(0.0), vec2(last));
    // Page by page, those only that are drawn: most of what lies about them is not
    let first = vec2<u32>(low) / PAGE;
    let end = vec2<u32>(high) / PAGE;
    for (var py = first.y; py <= end.y; py++) {
        for (var px = first.x; px <= end.x; px++) {
            pen.place = page_place(entry.level, vec2<u32>(px, py));
            if pen.place < 0 { continue; }
            let corner = vec2<f32>(vec2<u32>(px, py) * PAGE);
            let from_ = max(low, corner);
            let to = min(high, corner + f32(PAGE) - 1.0);
            let start = from_ + 0.5;
            fill(from_, to, vec3(edge(b.xy, c.xy, start), edge(c.xy, a.xy, start), edge(a.xy, b.xy, start)));
        }
    }
}

/// A triangle: how what its edges say of a point, and its depth, change with x and y.
@if(SHADOW_SOFTWARE)
struct Triangle {
    x: vec3<f32>,
    y: vec3<f32>,
    z: vec3<f32>,
}

@if(SHADOW_SOFTWARE)
var<private> tri: Triangle;

/// What of it lies between two texels of one page; `w`: what its edges say of the first.
@if(SHADOW_SOFTWARE)
fn fill(low: vec2<f32>, high: vec2<f32>, w: vec3<f32>) {
    var w_row = w;
    var z_row = dot(tri.z, w);
    let z_x = dot(tri.z, tri.x);
    let z_y = dot(tri.z, tri.y);
    if high.x - low.x > 4.0 {
        // Along each row, from where the triangle begins to where it ends
        let slope = -tri.x;
        let open = slope < vec3(0.0);
        let per = select(1.0 / slope, vec3(1e8), slope == vec3(0.0));
        let wide = vec3(high.x - low.x);
        for (var y = low.y; y <= high.y; y += 1.0) {
            let cross = w_row * per;
            let start = max(ceil(most(select(vec3(0.0), cross, open))), 0.0);
            let to = min(least(select(cross, wide, open)), wide.x);
            var w = w_row + tri.x * start;
            var z = z_row + z_x * start;
            for (var x = start + low.x; x <= to + low.x; x += 1.0) {
                if least(w) >= 0.0 { draw(x, y, z); }
                w += tri.x;
                z += z_x;
            }
            w_row += tri.y;
            z_row += z_y;
        }
    } else {
        for (var y = low.y; y <= high.y; y += 1.0) {
            var w = w_row;
            var z = z_row;
            for (var x = low.x; x <= high.x; x += 1.0) {
                if least(w) >= 0.0 { draw(x, y, z); }
                w += tri.x;
                z += z_x;
            }
            w_row += tri.y;
            z_row += z_y;
        }
    }
}

@if(!SHADOW_SOFTWARE)
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) level: u32,
    /// As in `visibility_buffer_hardware_raster.wesl`.
    @location(1) @interpolate(flat) share: f32,
    /// 1 for what is drawn from one side only.
    @location(2) @interpolate(flat) one_sided: u32,
}

@if(!SHADOW_SOFTWARE)
fn nothing() -> VertexOutput {
    var out: VertexOutput;
    // (three points in one: no triangle)
    out.position = vec4<f32>(2.0, 2.0, 0.5, 1.0);
    return out;
}

@if(!SHADOW_SOFTWARE)
@vertex
fn vertex(@builtin(instance_index) n: u32, @builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let entry = raster[constants.raster_slots - 1u - n];
    let cluster = InstancedOffset(entry.instance, entry.meshlet);
    var meshlet = meshlets[raster_meshlet(cluster)];
    let fade = raster_fade(cluster);
    let share = raster_share(cluster);
    let triangle = vertex_index / 3u;
    let triangles = get_meshlet_triangle_count(&meshlet);
    if triangle >= triangles { return nothing(); }
    var scale = 1.0;
    if fades_in_pieces(fade) {
        scale = meshlet_piece_scale(fade, share, triangle >> 1u, triangles / 2u);
        if scale <= 0.0 { return nothing(); }
    }
    let point = get_meshlet_vertex_id(meshlet.start_index_id + vertex_index);
    var position = get_meshlet_vertex_position(&meshlet, point);
    if fades_in_pieces(fade) {
        let stem = get_meshlet_vertex_position(&meshlet, point & ~3u);
        position = stem + (position - stem) * scale;
    }
    let instance = meshlet_instance_uniforms[raster_instance(cluster)];
    let world_from_local = affine3_to_square(instance.world_from_local);
    let still = mesh_position_local_to_world(world_from_local, vec4(position, 1.0)).xyz;
    let at = to_texels(entry.level, still + meshlet_wind_offset(instance, still, constants.wind_time));
    var out: VertexOutput;
    // (texel rows from the top of the target down)
    out.position = vec4<f32>(at.x / f32(SIDE) * 2.0 - 1.0, 1.0 - at.y / f32(SIDE) * 2.0, at.z - set_back(cluster), 1.0);
    out.level = entry.level;
    out.one_sided = u32((instance.flags & MESH_FLAGS_MESHLET_TWO_SIDED_BIT) == 0u || raster_crown(cluster));
    out.share = 2.0;
    if fade == MESHLET_FADE_PIXELS { out.share = share; }
    if fade == MESHLET_FADE_PIXELS_OUT { out.share = -share; }
    return out;
}

@if(!SHADOW_SOFTWARE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) {
    // (rows go down the target where they go up in the light's space: front is back)
    if front && in.one_sided != 0u { return; }
    let at = vec2<u32>(in.position.xy);
    let place = page_place(in.level, at / PAGE);
    if place < 0 { return; }
    if in.share <= 1.0 && share_has_pixel(vec2<f32>(at), abs(in.share), grain_from(in.level), SHARE_FIXED) == (in.share < 0.0) { return; }
    put(place, at, in.position.z);
}
