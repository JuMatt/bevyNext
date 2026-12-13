import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import package::meshlet::bindings::{InstancedOffset, raster_instance};

@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(0) var<storage, read> meshlet_visibility_buffer: array<u64>;
@elif(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
@group(0) @binding(0) var meshlet_visibility_buffer: texture_storage_2d<r64uint, read>;
@elif(MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(0) var<storage, read> meshlet_visibility_buffer: array<u32>;
@else
@group(0) @binding(0) var meshlet_visibility_buffer: texture_storage_2d<r32uint, read>;
@group(0) @binding(1) var<storage, read> meshlet_raster_clusters: array<InstancedOffset>;  // Per cluster
@group(0) @binding(2) var<storage, read> meshlet_instance_material_ids: array<u32>; // Per entity instance

@if(MESHLET_VISIBILITY_BUFFER_STORAGE)
var<immediate> view_size: vec2<u32>;

/// Reads the storage-buffer visibility buffer, treating anything outside the view as empty.
@if(MESHLET_VISIBILITY_BUFFER_STORAGE && !MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
fn load_visibility(position: vec2<f32>) -> u32 {
    let coord = vec2<u32>(position);
    if any(coord >= view_size) { return 0u; }
    return meshlet_visibility_buffer[coord.y * view_size.x + coord.x];
}

@if(MESHLET_VISIBILITY_BUFFER_STORAGE && MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
fn load_visibility(position: vec2<f32>) -> u64 {
    let coord = vec2<u32>(position);
    if any(coord >= view_size) { return 0lu; }
    return meshlet_visibility_buffer[coord.y * view_size.x + coord.x];
}

/// This pass writes out the depth texture.
@fragment
fn resolve_depth(in: FullscreenVertexOutput) -> @builtin(frag_depth) f32 {
    @if(MESHLET_VISIBILITY_BUFFER_STORAGE)
    let visibility = load_visibility(in.position.xy);
    @else
    let visibility = textureLoad(meshlet_visibility_buffer, vec2<u32>(in.position.xy)).r;
    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
    let depth = u32(visibility >> 32u);
    @else
    let depth = visibility;

    if depth == 0u { discard; }

    return bitcast<f32>(depth);
}

/// This pass writes out the material depth texture.
@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
@fragment
fn resolve_material_depth(in: FullscreenVertexOutput) -> @builtin(frag_depth) f32 {
    @if(MESHLET_VISIBILITY_BUFFER_STORAGE)
    let visibility = load_visibility(in.position.xy);
    @else
    let visibility = textureLoad(meshlet_visibility_buffer, vec2<u32>(in.position.xy)).r;

    let depth = visibility >> 32u;
    if depth == 0lu { discard; }

    let cluster_id = u32(visibility) >> 7u;
    let instance_id = raster_instance(meshlet_raster_clusters[cluster_id]);
    let material_id = meshlet_instance_material_ids[instance_id];
    return f32(material_id) / 65535.0;
}
