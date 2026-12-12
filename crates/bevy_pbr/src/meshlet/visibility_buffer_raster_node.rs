use super::{
    pipelines::MeshletPipelines,
    resource_manager::{MeshletViewBindGroups, MeshletViewResources, ResourceManager},
};
use crate::{LightEntity, ShadowView};
use bevy_color::LinearRgba;
use bevy_core_pipeline::prepass::PreviousViewUniformOffset;
use bevy_ecs::prelude::*;
use bevy_math::UVec2;
use bevy_render::{
    camera::ExtractedCamera,
    diagnostic::RecordDiagnostics,
    globals::GlobalsBuffer,
    render_resource::*,
    renderer::{RenderContext, RenderDevice, ViewQuery},
    view::{ExtractedView, ViewDepthStencilTexture, ViewUniformOffset},
};

/// `MESHLET_COUNTS=1`: logs every 60 frames how many clusters each pass of each view
/// rasterized, in software and in hardware, read back from the GPU.
#[derive(Default)]
pub struct RasterCounts {
    enabled: Option<bool>,
    frame: u32,
    /// This frame's readback buffer and the names of the passes copied to it so far.
    current: Option<(Buffer, Vec<String>)>,
    /// Buffers whose copies were submitted at the given frame, to be mapped a few frames later.
    submitted: Option<(u32, Buffer, Vec<String>)>,
}

impl RasterCounts {
    const MAX_PASSES: usize = 16;

    fn begin_frame(&mut self, device: &RenderDevice) {
        if !*self
            .enabled
            .get_or_insert_with(|| std::env::var_os("MESHLET_COUNTS").is_some())
        {
            return;
        }
        self.frame += 1;
        if let Some((frame, buffer, names)) = self.submitted.take() {
            if self.frame < frame + 4 {
                self.submitted = Some((frame, buffer, names));
            } else {
                let mapped = buffer.clone();
                device.map_buffer(&buffer.slice(..), MapMode::Read, move |result| {
                    if result.is_err() {
                        return;
                    }
                    let Ok(data) = mapped.slice(..).get_mapped_range() else {
                        return;
                    };
                    let totals: &[u32] = bytemuck::cast_slice(&data);
                    let (mut software, mut hardware) = (0, 0);
                    for (name, total) in names.iter().zip(totals.chunks_exact(2)) {
                        bevy_log::info!(
                            "MESHLET_COUNTS: {name}: {} clusters in software, {} in hardware",
                            total[0] - software,
                            total[1] - hardware
                        );
                        (software, hardware) = (total[0], total[1]);
                    }
                });
            }
        }
        if self.frame % 60 == 0 {
            let buffer = device.create_buffer(&BufferDescriptor {
                label: Some("meshlet_raster_counts_readback"),
                size: 8 * Self::MAX_PASSES as u64,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.current = Some((buffer, Vec::new()));
        }
    }

    /// Copies the running totals after a raster pass.
    fn after_pass(&mut self, ctx: &mut RenderContext, totals: &Buffer, name: impl Into<String>) {
        if let Some((buffer, names)) = &mut self.current
            && names.len() < Self::MAX_PASSES
        {
            let offset = 8 * names.len() as u64;
            ctx.command_encoder()
                .copy_buffer_to_buffer(totals, 0, buffer, offset, 8);
            names.push(name.into());
        }
    }

    fn end_frame(&mut self) {
        if let Some((buffer, names)) = self.current.take() {
            self.submitted = Some((self.frame, buffer, names));
        }
    }
}

///
/// Rasterize meshlets into a depth buffer, and optional visibility buffer + material depth buffer for shading passes.
// TODO: Reuse compute/render passes between logical passes where possible, as they're expensive
pub fn meshlet_visibility_buffer_raster(
    world: &World,
    view: ViewQuery<(
        &ExtractedView,
        &ExtractedCamera,
        &ViewDepthStencilTexture,
        &ViewUniformOffset,
        &PreviousViewUniformOffset,
        &MeshletViewBindGroups,
        &MeshletViewResources,
    )>,
    view_light_query: Query<(
        &ShadowView,
        &LightEntity,
        &ViewUniformOffset,
        &PreviousViewUniformOffset,
        &MeshletViewBindGroups,
        &MeshletViewResources,
    )>,
    resource_manager: Res<ResourceManager>,
    render_device: Res<RenderDevice>,
    mut counts: Local<RasterCounts>,
    mut ctx: RenderContext,
) {
    let (
        camera_view,
        camera,
        view_depth,
        view_offset,
        previous_view_offset,
        meshlet_view_bind_groups,
        meshlet_view_resources,
    ) = view.into_inner();

    let Some((
        clear_visibility_buffer_pipeline,
        clear_visibility_buffer_shadow_view_pipeline,
        first_instance_cull_pipeline,
        second_instance_cull_pipeline,
        first_bvh_cull_pipeline,
        second_bvh_cull_pipeline,
        first_meshlet_cull_pipeline,
        second_meshlet_cull_pipeline,
        downsample_depth_first_pipeline,
        downsample_depth_second_pipeline,
        downsample_depth_first_shadow_view_pipeline,
        downsample_depth_second_shadow_view_pipeline,
        visibility_buffer_software_raster_pipeline,
        visibility_buffer_software_raster_shadow_view_pipeline,
        visibility_buffer_hardware_raster_pipeline,
        visibility_buffer_hardware_raster_shadow_view_pipeline,
        visibility_buffer_hardware_raster_shadow_view_unclipped_pipeline,
        resolve_depth_pipeline,
        resolve_depth_shadow_view_pipeline,
        resolve_material_depth_pipeline,
        remap_1d_to_2d_dispatch_pipeline,
        fill_counts_pipeline,
    )) = MeshletPipelines::get(world)
    else {
        return;
    };

    // The time the material resolve sees as `globals.time`, so both move vertices alike
    let wind_time = world
        .get_resource::<GlobalsBuffer>()
        .map_or(0.0, |globals| globals.buffer.get().time());

    counts.begin_frame(&render_device);
    let totals = &resource_manager.visibility_buffer_raster_cluster_prev_counts;

    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();

    ctx.command_encoder()
        .push_debug_group("meshlet_visibility_buffer_raster");
    let time_span =
        diagnostics.time_span(ctx.command_encoder(), "meshlet_visibility_buffer_raster");

    ctx.command_encoder().clear_buffer(
        &resource_manager.visibility_buffer_raster_cluster_prev_counts,
        0,
        None,
    );

    clear_visibility_buffer_pass(
        &mut ctx,
        &meshlet_view_bind_groups.clear_visibility_buffer,
        clear_visibility_buffer_pipeline,
        meshlet_view_resources.view_size,
    );

    ctx.command_encoder().push_debug_group("meshlet_first_pass");
    first_cull(
        &mut ctx,
        meshlet_view_bind_groups,
        meshlet_view_resources,
        [0.0; 4],
        view_offset,
        previous_view_offset,
        first_instance_cull_pipeline,
        first_bvh_cull_pipeline,
        first_meshlet_cull_pipeline,
        remap_1d_to_2d_dispatch_pipeline,
    );
    raster_pass(
        true,
        &mut ctx,
        &meshlet_view_resources.visibility_buffer_software_raster_indirect_args,
        &meshlet_view_resources.visibility_buffer_hardware_raster_indirect_args,
        &meshlet_view_resources.dummy_render_target.default_view,
        meshlet_view_bind_groups,
        view_offset,
        visibility_buffer_software_raster_pipeline,
        visibility_buffer_hardware_raster_pipeline,
        fill_counts_pipeline,
        Some(camera),
        meshlet_view_resources.rightmost_slot,
        wind_time,
    );
    counts.after_pass(&mut ctx, totals, "main view, first pass");
    ctx.command_encoder().pop_debug_group();

    meshlet_view_resources
        .depth_pyramid
        .downsample_depth_with_ctx(
            "downsample_depth",
            &mut ctx,
            meshlet_view_resources.view_size,
            &meshlet_view_bind_groups.downsample_depth,
            downsample_depth_first_pipeline,
            downsample_depth_second_pipeline,
        );

    ctx.command_encoder()
        .push_debug_group("meshlet_second_pass");
    second_cull(
        &mut ctx,
        meshlet_view_bind_groups,
        meshlet_view_resources,
        [0.0; 4],
        view_offset,
        previous_view_offset,
        second_instance_cull_pipeline,
        second_bvh_cull_pipeline,
        second_meshlet_cull_pipeline,
        remap_1d_to_2d_dispatch_pipeline,
    );
    raster_pass(
        false,
        &mut ctx,
        &meshlet_view_resources.visibility_buffer_software_raster_indirect_args,
        &meshlet_view_resources.visibility_buffer_hardware_raster_indirect_args,
        &meshlet_view_resources.dummy_render_target.default_view,
        meshlet_view_bind_groups,
        view_offset,
        visibility_buffer_software_raster_pipeline,
        visibility_buffer_hardware_raster_pipeline,
        fill_counts_pipeline,
        Some(camera),
        meshlet_view_resources.rightmost_slot,
        wind_time,
    );
    counts.after_pass(&mut ctx, totals, "main view, second pass");
    ctx.command_encoder().pop_debug_group();

    resolve_depth(
        &mut ctx,
        view_depth.get_attachment(StoreOp::Store),
        meshlet_view_bind_groups,
        resolve_depth_pipeline,
        camera,
        meshlet_view_resources.view_size,
    );
    resolve_material_depth(
        &mut ctx,
        meshlet_view_resources,
        meshlet_view_bind_groups,
        resolve_material_depth_pipeline,
        camera,
    );
    meshlet_view_resources
        .depth_pyramid
        .downsample_depth_with_ctx(
            "downsample_depth",
            &mut ctx,
            meshlet_view_resources.view_size,
            &meshlet_view_bind_groups.downsample_depth,
            downsample_depth_first_pipeline,
            downsample_depth_second_pipeline,
        );
    ctx.command_encoder().pop_debug_group();
    time_span.end(ctx.command_encoder());

    for (
        shadow_view,
        light_type,
        view_offset,
        previous_view_offset,
        meshlet_view_bind_groups,
        meshlet_view_resources,
    ) in view_light_query.iter()
    {
        // Let casters stop refining once the camera could no longer see the difference.
        // Only for perspective cameras, where error shrinks with distance.
        let shadow_lod_camera = if meshlet_view_resources.lod_camera_pixel_error > 0.0
            && camera_view.clip_from_view.w_axis.w != 1.0
        {
            let camera_position = camera_view.world_from_view.translation();
            let pixels_per_unit_at_unit_distance =
                camera_view.clip_from_view.y_axis.y * 0.5 * camera_view.viewport.w as f32;
            [
                camera_position.x,
                camera_position.y,
                camera_position.z,
                pixels_per_unit_at_unit_distance / meshlet_view_resources.lod_camera_pixel_error,
            ]
        } else {
            [0.0; 4]
        };

        let shadow_visibility_buffer_hardware_raster_pipeline =
            if let LightEntity::Directional { .. } = light_type {
                visibility_buffer_hardware_raster_shadow_view_unclipped_pipeline
            } else {
                visibility_buffer_hardware_raster_shadow_view_pipeline
            };

        ctx.command_encoder().push_debug_group(&format!(
            "meshlet_visibility_buffer_raster: {}",
            shadow_view.pass_name
        ));
        let time_span_shadow =
            diagnostics.time_span(ctx.command_encoder(), shadow_view.pass_name.clone());

        clear_visibility_buffer_pass(
            &mut ctx,
            &meshlet_view_bind_groups.clear_visibility_buffer,
            clear_visibility_buffer_shadow_view_pipeline,
            meshlet_view_resources.view_size,
        );

        ctx.command_encoder().push_debug_group("meshlet_first_pass");
        first_cull(
            &mut ctx,
            meshlet_view_bind_groups,
            meshlet_view_resources,
            shadow_lod_camera,
            view_offset,
            previous_view_offset,
            first_instance_cull_pipeline,
            first_bvh_cull_pipeline,
            first_meshlet_cull_pipeline,
            remap_1d_to_2d_dispatch_pipeline,
        );
        raster_pass(
            true,
            &mut ctx,
            &meshlet_view_resources.visibility_buffer_software_raster_indirect_args,
            &meshlet_view_resources.visibility_buffer_hardware_raster_indirect_args,
            &meshlet_view_resources.dummy_render_target.default_view,
            meshlet_view_bind_groups,
            view_offset,
            visibility_buffer_software_raster_shadow_view_pipeline,
            shadow_visibility_buffer_hardware_raster_pipeline,
            fill_counts_pipeline,
            None,
            meshlet_view_resources.rightmost_slot,
            wind_time,
        );
        counts.after_pass(
            &mut ctx,
            totals,
            format!("{}, first pass", shadow_view.pass_name),
        );
        ctx.command_encoder().pop_debug_group();

        meshlet_view_resources
            .depth_pyramid
            .downsample_depth_with_ctx(
                "downsample_depth",
                &mut ctx,
                meshlet_view_resources.view_size,
                &meshlet_view_bind_groups.downsample_depth,
                downsample_depth_first_shadow_view_pipeline,
                downsample_depth_second_shadow_view_pipeline,
            );

        ctx.command_encoder()
            .push_debug_group("meshlet_second_pass");
        second_cull(
            &mut ctx,
            meshlet_view_bind_groups,
            meshlet_view_resources,
            shadow_lod_camera,
            view_offset,
            previous_view_offset,
            second_instance_cull_pipeline,
            second_bvh_cull_pipeline,
            second_meshlet_cull_pipeline,
            remap_1d_to_2d_dispatch_pipeline,
        );
        raster_pass(
            false,
            &mut ctx,
            &meshlet_view_resources.visibility_buffer_software_raster_indirect_args,
            &meshlet_view_resources.visibility_buffer_hardware_raster_indirect_args,
            &meshlet_view_resources.dummy_render_target.default_view,
            meshlet_view_bind_groups,
            view_offset,
            visibility_buffer_software_raster_shadow_view_pipeline,
            shadow_visibility_buffer_hardware_raster_pipeline,
            fill_counts_pipeline,
            None,
            meshlet_view_resources.rightmost_slot,
            wind_time,
        );
        counts.after_pass(
            &mut ctx,
            totals,
            format!("{}, second pass", shadow_view.pass_name),
        );
        ctx.command_encoder().pop_debug_group();

        resolve_depth(
            &mut ctx,
            shadow_view.depth_attachment.get_attachment(StoreOp::Store),
            meshlet_view_bind_groups,
            resolve_depth_shadow_view_pipeline,
            camera,
            meshlet_view_resources.view_size,
        );
        meshlet_view_resources
            .depth_pyramid
            .downsample_depth_with_ctx(
                "downsample_depth",
                &mut ctx,
                meshlet_view_resources.view_size,
                &meshlet_view_bind_groups.downsample_depth,
                downsample_depth_first_shadow_view_pipeline,
                downsample_depth_second_shadow_view_pipeline,
            );
        ctx.command_encoder().pop_debug_group();
        time_span_shadow.end(ctx.command_encoder());
    }
    counts.end_frame();
}

// TODO: Replace this with vkCmdClearColorImage once wgpu supports it
fn clear_visibility_buffer_pass(
    ctx: &mut RenderContext,
    clear_visibility_buffer_bind_group: &BindGroup,
    clear_visibility_buffer_pipeline: &ComputePipeline,
    view_size: UVec2,
) {
    let command_encoder = ctx.command_encoder();
    let mut clear_visibility_buffer_pass =
        command_encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("clear_visibility_buffer"),
            timestamp_writes: None,
        });
    clear_visibility_buffer_pass.set_pipeline(clear_visibility_buffer_pipeline);
    clear_visibility_buffer_pass.set_immediates(0, bytemuck::bytes_of(&view_size));
    clear_visibility_buffer_pass.set_bind_group(0, clear_visibility_buffer_bind_group, &[]);
    clear_visibility_buffer_pass.dispatch_workgroups(
        view_size.x.div_ceil(16),
        view_size.y.div_ceil(16),
        1,
    );
}

fn first_cull(
    ctx: &mut RenderContext,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    meshlet_view_resources: &MeshletViewResources,
    lod_camera: [f32; 4],
    view_offset: &ViewUniformOffset,
    previous_view_offset: &PreviousViewUniformOffset,
    first_instance_cull_pipeline: (&ComputePipeline, &ComputePipeline),
    first_bvh_cull_pipeline: &ComputePipeline,
    first_meshlet_cull_pipeline: &ComputePipeline,
    remap_1d_to_2d_pipeline: Option<&ComputePipeline>,
) {
    let (first_cell_cull_pipeline, first_instance_cull_pipeline) = first_instance_cull_pipeline;
    let immediates = [
        meshlet_view_resources.scene_cell_count,
        meshlet_view_resources.chunk_capacity,
        meshlet_view_resources.rightmost_slot,
    ];
    let mut pass = cull_pass(
        "meshlet_first_instance_cull",
        ctx,
        &meshlet_view_bind_groups.first_instance_cull,
        view_offset,
        previous_view_offset,
        first_cell_cull_pipeline,
        &immediates,
    );
    pass.dispatch_workgroups(meshlet_view_resources.scene_cell_count.div_ceil(128), 1, 1);
    pass.set_pipeline(first_instance_cull_pipeline);
    pass.set_bind_group(
        0,
        &meshlet_view_bind_groups.first_instance_chunk_cull,
        &[view_offset.offset, previous_view_offset.offset],
    );
    pass.dispatch_workgroups_indirect(&meshlet_view_resources.first_chunk_dispatch, 0);
    drop(pass);

    ctx.command_encoder()
        .push_debug_group("meshlet_first_bvh_cull");
    let mut ping = true;
    for _ in 0..meshlet_view_resources.max_bvh_depth {
        cull_pass(
            "meshlet_first_bvh_cull_dispatch",
            ctx,
            if ping {
                &meshlet_view_bind_groups.first_bvh_cull_ping
            } else {
                &meshlet_view_bind_groups.first_bvh_cull_pong
            },
            view_offset,
            previous_view_offset,
            first_bvh_cull_pipeline,
            &[
                ping as u32,
                meshlet_view_resources.rightmost_slot,
                meshlet_view_resources.lod_pixel_error.to_bits(),
                lod_camera[0].to_bits(),
                lod_camera[1].to_bits(),
                lod_camera[2].to_bits(),
                lod_camera[3].to_bits(),
            ],
        )
        .dispatch_workgroups_indirect(
            if ping {
                &meshlet_view_resources.first_bvh_cull_dispatch_front
            } else {
                &meshlet_view_resources.first_bvh_cull_dispatch_back
            },
            0,
        );
        ctx.command_encoder().clear_buffer(
            if ping {
                &meshlet_view_resources.first_bvh_cull_count_front
            } else {
                &meshlet_view_resources.first_bvh_cull_count_back
            },
            0,
            Some(4),
        );
        ctx.command_encoder().clear_buffer(
            if ping {
                &meshlet_view_resources.first_bvh_cull_dispatch_front
            } else {
                &meshlet_view_resources.first_bvh_cull_dispatch_back
            },
            0,
            Some(4),
        );
        ping = !ping;
    }
    ctx.command_encoder().pop_debug_group();

    let mut pass = cull_pass(
        "meshlet_first_meshlet_cull",
        ctx,
        &meshlet_view_bind_groups.first_meshlet_cull,
        view_offset,
        previous_view_offset,
        first_meshlet_cull_pipeline,
        &[
            meshlet_view_resources.rightmost_slot,
            meshlet_view_resources.lod_pixel_error.to_bits(),
            lod_camera[0].to_bits(),
            lod_camera[1].to_bits(),
            lod_camera[2].to_bits(),
            lod_camera[3].to_bits(),
        ],
    );
    pass.dispatch_workgroups_indirect(&meshlet_view_resources.front_meshlet_cull_dispatch, 0);
    remap_1d_to_2d(
        pass,
        remap_1d_to_2d_pipeline,
        meshlet_view_bind_groups.remap_1d_to_2d_dispatch.as_ref(),
    );
}

fn second_cull(
    ctx: &mut RenderContext,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    meshlet_view_resources: &MeshletViewResources,
    lod_camera: [f32; 4],
    view_offset: &ViewUniformOffset,
    previous_view_offset: &PreviousViewUniformOffset,
    second_instance_cull_pipeline: (&ComputePipeline, &ComputePipeline, &ComputePipeline),
    second_bvh_cull_pipeline: &ComputePipeline,
    second_meshlet_cull_pipeline: &ComputePipeline,
    remap_1d_to_2d_pipeline: Option<&ComputePipeline>,
) {
    let (second_cell_cull_pipeline, second_instance_cull_pipeline, second_candidate_cull_pipeline) =
        second_instance_cull_pipeline;
    let immediates = [
        meshlet_view_resources.scene_cell_count,
        meshlet_view_resources.chunk_capacity,
        meshlet_view_resources.rightmost_slot,
    ];
    let mut pass = cull_pass(
        "meshlet_second_instance_cull",
        ctx,
        &meshlet_view_bind_groups.second_instance_cull,
        view_offset,
        previous_view_offset,
        second_candidate_cull_pipeline,
        &immediates,
    );
    pass.dispatch_workgroups_indirect(&meshlet_view_resources.second_pass_dispatch, 0);
    pass.set_pipeline(second_cell_cull_pipeline);
    pass.dispatch_workgroups_indirect(&meshlet_view_resources.second_pass_cell_dispatch, 0);
    pass.set_pipeline(second_instance_cull_pipeline);
    pass.set_bind_group(
        0,
        &meshlet_view_bind_groups.second_instance_chunk_cull,
        &[view_offset.offset, previous_view_offset.offset],
    );
    pass.dispatch_workgroups_indirect(&meshlet_view_resources.second_chunk_dispatch, 0);
    drop(pass);

    ctx.command_encoder()
        .push_debug_group("meshlet_second_bvh_cull");
    let mut ping = true;
    for _ in 0..meshlet_view_resources.max_bvh_depth {
        cull_pass(
            "meshlet_second_bvh_cull_dispatch",
            ctx,
            if ping {
                &meshlet_view_bind_groups.second_bvh_cull_ping
            } else {
                &meshlet_view_bind_groups.second_bvh_cull_pong
            },
            view_offset,
            previous_view_offset,
            second_bvh_cull_pipeline,
            &[
                ping as u32,
                meshlet_view_resources.rightmost_slot,
                meshlet_view_resources.lod_pixel_error.to_bits(),
                lod_camera[0].to_bits(),
                lod_camera[1].to_bits(),
                lod_camera[2].to_bits(),
                lod_camera[3].to_bits(),
            ],
        )
        .dispatch_workgroups_indirect(
            if ping {
                &meshlet_view_resources.second_bvh_cull_dispatch_front
            } else {
                &meshlet_view_resources.second_bvh_cull_dispatch_back
            },
            0,
        );
        ping = !ping;
    }
    ctx.command_encoder().pop_debug_group();

    let mut pass = cull_pass(
        "meshlet_second_meshlet_cull",
        ctx,
        &meshlet_view_bind_groups.second_meshlet_cull,
        view_offset,
        previous_view_offset,
        second_meshlet_cull_pipeline,
        &[
            meshlet_view_resources.rightmost_slot,
            meshlet_view_resources.lod_pixel_error.to_bits(),
            lod_camera[0].to_bits(),
            lod_camera[1].to_bits(),
            lod_camera[2].to_bits(),
            lod_camera[3].to_bits(),
        ],
    );
    pass.dispatch_workgroups_indirect(&meshlet_view_resources.back_meshlet_cull_dispatch, 0);
    remap_1d_to_2d(
        pass,
        remap_1d_to_2d_pipeline,
        meshlet_view_bind_groups.remap_1d_to_2d_dispatch.as_ref(),
    );
}

fn cull_pass<'a>(
    label: &'static str,
    ctx: &'a mut RenderContext,
    bind_group: &'a BindGroup,
    view_offset: &'a ViewUniformOffset,
    previous_view_offset: &'a PreviousViewUniformOffset,
    pipeline: &'a ComputePipeline,
    immediates: &[u32],
) -> ComputePass<'a> {
    let command_encoder = ctx.command_encoder();
    let mut pass = command_encoder.begin_compute_pass(&ComputePassDescriptor {
        label: Some(label),
        timestamp_writes: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(
        0,
        bind_group,
        &[view_offset.offset, previous_view_offset.offset],
    );
    pass.set_immediates(0, bytemuck::cast_slice(immediates));
    pass
}

fn remap_1d_to_2d(
    mut pass: ComputePass,
    pipeline: Option<&ComputePipeline>,
    bind_group: Option<&BindGroup>,
) {
    if let (Some(pipeline), Some(bind_group)) = (pipeline, bind_group) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}

fn raster_pass(
    first_pass: bool,
    ctx: &mut RenderContext,
    visibility_buffer_software_raster_indirect_args: &Buffer,
    visibility_buffer_hardware_raster_indirect_args: &Buffer,
    dummy_render_target: &TextureView,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    view_offset: &ViewUniformOffset,
    visibility_buffer_software_raster_pipeline: &ComputePipeline,
    visibility_buffer_hardware_raster_pipeline: &RenderPipeline,
    fill_counts_pipeline: &ComputePipeline,
    camera: Option<&ExtractedCamera>,
    raster_cluster_rightmost_slot: u32,
    wind_time: f32,
) {
    let mut software_pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some(if first_pass {
                "raster_software_first"
            } else {
                "raster_software_second"
            }),
            timestamp_writes: None,
        });
    software_pass.set_pipeline(visibility_buffer_software_raster_pipeline);
    software_pass.set_bind_group(
        0,
        &meshlet_view_bind_groups.visibility_buffer_raster,
        &[view_offset.offset],
    );
    software_pass.set_immediates(0, &wind_time.to_le_bytes());
    software_pass.dispatch_workgroups_indirect(visibility_buffer_software_raster_indirect_args, 0);
    drop(software_pass);

    let mut hardware_pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(if first_pass {
            "raster_hardware_first"
        } else {
            "raster_hardware_second"
        }),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: dummy_render_target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(LinearRgba::BLACK.into()),
                store: StoreOp::Discard,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(viewport) = camera.and_then(|camera| camera.viewport.as_ref()) {
        hardware_pass.set_camera_viewport(viewport);
    }
    hardware_pass.set_render_pipeline(visibility_buffer_hardware_raster_pipeline);
    hardware_pass.set_immediates(
        0,
        bytemuck::cast_slice(&[raster_cluster_rightmost_slot, wind_time.to_bits()]),
    );
    hardware_pass.set_bind_group(
        0,
        &meshlet_view_bind_groups.visibility_buffer_raster,
        &[view_offset.offset],
    );
    hardware_pass.draw_indirect(visibility_buffer_hardware_raster_indirect_args, 0);
    drop(hardware_pass);

    let mut fill_counts_pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("fill_counts"),
            timestamp_writes: None,
        });
    fill_counts_pass.set_pipeline(fill_counts_pipeline);
    fill_counts_pass.set_bind_group(0, &meshlet_view_bind_groups.fill_counts, &[]);
    fill_counts_pass.dispatch_workgroups(1, 1, 1);
}

fn resolve_depth(
    ctx: &mut RenderContext,
    depth_stencil_attachment: RenderPassDepthStencilAttachment,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    resolve_depth_pipeline: &RenderPipeline,
    camera: &ExtractedCamera,
    view_size: UVec2,
) {
    let mut resolve_pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("resolve_depth"),
        color_attachments: &[],
        depth_stencil_attachment: Some(depth_stencil_attachment),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(viewport) = &camera.viewport {
        resolve_pass.set_camera_viewport(viewport);
    }
    resolve_pass.set_render_pipeline(resolve_depth_pipeline);
    resolve_pass.set_immediates(0, bytemuck::bytes_of(&view_size));
    resolve_pass.set_bind_group(0, &meshlet_view_bind_groups.resolve_depth, &[]);
    resolve_pass.draw(0..3, 0..1);
}

fn resolve_material_depth(
    ctx: &mut RenderContext,
    meshlet_view_resources: &MeshletViewResources,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    resolve_material_depth_pipeline: &RenderPipeline,
    camera: &ExtractedCamera,
) {
    if let (Some(material_depth), Some(resolve_material_depth_bind_group)) = (
        meshlet_view_resources.material_depth.as_ref(),
        meshlet_view_bind_groups.resolve_material_depth.as_ref(),
    ) {
        let mut resolve_pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("resolve_material_depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &material_depth.default_view,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.0),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(viewport) = &camera.viewport {
            resolve_pass.set_camera_viewport(viewport);
        }
        resolve_pass.set_render_pipeline(resolve_material_depth_pipeline);
        resolve_pass.set_immediates(0, bytemuck::bytes_of(&meshlet_view_resources.view_size));
        resolve_pass.set_bind_group(0, resolve_material_depth_bind_group, &[]);
        resolve_pass.draw(0..3, 0..1);
    }
}
