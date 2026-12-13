@if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(0) var<storage, read_write> meshlet_visibility_buffer: array<u64>;
@elif(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT)
@group(0) @binding(0) var meshlet_visibility_buffer: texture_storage_2d<r64uint, write>;
@elif(MESHLET_VISIBILITY_BUFFER_STORAGE)
@group(0) @binding(0) var<storage, read_write> meshlet_visibility_buffer: array<u32>;
@else
@group(0) @binding(0) var meshlet_visibility_buffer: texture_storage_2d<r32uint, write>;
var<immediate> view_size: vec2<u32>;

@compute
@workgroup_size(16, 16, 1)
fn clear_visibility_buffer(@builtin(global_invocation_id) global_id: vec3<u32>) {
    if any(global_id.xy >= view_size) { return; }

    @if(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT && MESHLET_VISIBILITY_BUFFER_STORAGE) {
    meshlet_visibility_buffer[global_id.y * view_size.x + global_id.x] = 0lu;
    } @elif(MESHLET_VISIBILITY_BUFFER_RASTER_PASS_OUTPUT) {
    textureStore(meshlet_visibility_buffer, global_id.xy, vec4(0lu));
    } @elif(MESHLET_VISIBILITY_BUFFER_STORAGE) {
    meshlet_visibility_buffer[global_id.y * view_size.x + global_id.x] = 0u;
    } @else {
    textureStore(meshlet_visibility_buffer, global_id.xy, vec4(0u));
    }
}
