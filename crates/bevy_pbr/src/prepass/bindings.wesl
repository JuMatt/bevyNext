struct PreviousViewUniforms {
    view_from_world: mat4x4<f32>,
    clip_from_world: mat4x4<f32>,
    unjittered_clip_from_world: mat4x4<f32>,
    clip_from_view: mat4x4<f32>,
    world_from_clip: mat4x4<f32>,
    view_from_clip: mat4x4<f32>,
}

@group(0) @binding(2) var<uniform> previous_view_uniforms: PreviousViewUniforms;

// The prepass view bind group has the globals at binding 1 (binding 11 in the main pass)
@group(0) @binding(1) var<uniform> globals: bevy_render::globals::Globals;

// Material bindings will be in @group(2)
