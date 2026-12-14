use super::{
    pipelines::MeshletPipelines,
    resource_manager::{MeshletViewBindGroups, MeshletViewResources, ResourceManager},
    virtual_shadows::VirtualShadows,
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

/// `MESHLET_COUNTS=1`: logs every 61 frames (so that staggered cascades all come round) how many clusters each pass of each view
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
        if self.frame % 61 == 0 {
            let buffer = device.create_buffer(&BufferDescriptor {
                label: Some("meshlet_raster_counts_readback"),
                size: 8 * Self::MAX_PASSES as u64,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.current = Some((buffer, Vec::new()));
        }
    }

    /// Whether this frame's counts are read back (its passes then end where they are).
    fn recording(&self) -> bool {
        self.current.is_some()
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
///
/// Everything between two hardware rasterizations is one compute pass (Trade Wind fork): from
/// clearing the visibility buffer through the culling to the software rasterization; then the
/// depth pyramid, the second culling and its rasterization; then the pyramid for the next frame,
/// and on into the next view. Some forty passes a view before, each with the GPU idle around it.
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
    virtual_shadows: Res<VirtualShadows>,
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
        empty_queue_pipeline,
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

    let mut pass = open_pass(&mut ctx, "meshlet_first_pass");
    clear_visibility_buffer(
        &mut pass,
        &meshlet_view_bind_groups.clear_visibility_buffer,
        clear_visibility_buffer_pipeline,
        meshlet_view_resources.view_size,
    );
    // (a camera judges by itself: in the place of one to judge by, below zero, is how far the crowns over it are open)
    let own_camera = [0.0, 0.0, 0.0, -meshlet_view_resources.open_crowns];
    first_cull(
        &mut pass,
        meshlet_view_bind_groups,
        meshlet_view_resources,
        own_camera,
        view_offset,
        previous_view_offset,
        first_instance_cull_pipeline,
        first_bvh_cull_pipeline,
        first_meshlet_cull_pipeline,
        remap_1d_to_2d_dispatch_pipeline,
        empty_queue_pipeline,
    );
    software_raster(
        &mut pass,
        meshlet_view_resources,
        meshlet_view_bind_groups,
        view_offset,
        visibility_buffer_software_raster_pipeline,
        wind_time,
    );
    drop(pass);
    hardware_raster(
        "raster_hardware_first",
        &mut ctx,
        meshlet_view_resources,
        meshlet_view_bind_groups,
        view_offset,
        visibility_buffer_hardware_raster_pipeline,
        Some(camera),
        wind_time,
    );

    let mut pass = open_pass(&mut ctx, "meshlet_second_pass");
    fill_counts(&mut pass, meshlet_view_bind_groups, fill_counts_pipeline);
    if counts.recording() {
        drop(pass);
        counts.after_pass(&mut ctx, totals, "main view, first pass");
        pass = open_pass(&mut ctx, "meshlet_second_pass");
    }
    meshlet_view_resources
        .depth_pyramid
        .downsample_depth_in_pass(
            &mut pass,
            meshlet_view_resources.view_size,
            &meshlet_view_bind_groups.downsample_depth,
            downsample_depth_first_pipeline,
            downsample_depth_second_pipeline,
        );
    second_cull(
        &mut pass,
        meshlet_view_bind_groups,
        meshlet_view_resources,
        own_camera,
        view_offset,
        previous_view_offset,
        second_instance_cull_pipeline,
        second_bvh_cull_pipeline,
        second_meshlet_cull_pipeline,
        remap_1d_to_2d_dispatch_pipeline,
    );
    software_raster(
        &mut pass,
        meshlet_view_resources,
        meshlet_view_bind_groups,
        view_offset,
        visibility_buffer_software_raster_pipeline,
        wind_time,
    );
    drop(pass);
    hardware_raster(
        "raster_hardware_second",
        &mut ctx,
        meshlet_view_resources,
        meshlet_view_bind_groups,
        view_offset,
        visibility_buffer_hardware_raster_pipeline,
        Some(camera),
        wind_time,
    );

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

    // (the pass that ends a view begins the next one, unless something is to be measured between;
    // `MESHLET_SPLIT=1`: each stage of a shadow view a pass of its own, with its name, for a GPU
    // trace to tell apart)
    static SPLIT: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var_os("MESHLET_SPLIT").is_some());
    let keeps_open = diagnostics.is_none() && !counts.recording() && !*SPLIT;
    let mut pass = open_pass(&mut ctx, "meshlet_end_of_view");
    fill_counts(&mut pass, meshlet_view_bind_groups, fill_counts_pipeline);
    meshlet_view_resources
        .depth_pyramid
        .downsample_depth_in_pass(
            &mut pass,
            meshlet_view_resources.view_size,
            &meshlet_view_bind_groups.downsample_depth,
            downsample_depth_first_pipeline,
            downsample_depth_second_pipeline,
        );
    let mut open = Some(pass);
    if !keeps_open {
        open = None;
        counts.after_pass(&mut ctx, totals, "main view, second pass");
    }
    // (with nothing to record, as when the pass stays open, this leaves the encoder alone)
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
        // (its meshlets are in the virtual shadow maps)
        if virtual_shadows.in_use() {
            break;
        }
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

        let time_span_shadow = (!keeps_open)
            .then(|| diagnostics.time_span(ctx.command_encoder(), shadow_view.pass_name.clone()));

        let mut pass = open
            .take()
            .unwrap_or_else(|| open_pass(&mut ctx, "shadow_first_cull"));
        clear_visibility_buffer(
            &mut pass,
            &meshlet_view_bind_groups.clear_visibility_buffer,
            clear_visibility_buffer_shadow_view_pipeline,
            meshlet_view_resources.view_size,
        );
        first_cull(
            &mut pass,
            meshlet_view_bind_groups,
            meshlet_view_resources,
            shadow_lod_camera,
            view_offset,
            previous_view_offset,
            first_instance_cull_pipeline,
            first_bvh_cull_pipeline,
            first_meshlet_cull_pipeline,
            remap_1d_to_2d_dispatch_pipeline,
            empty_queue_pipeline,
        );
        if *SPLIT {
            drop(pass);
            pass = open_pass(&mut ctx, "shadow_first_software");
        }
        software_raster(
            &mut pass,
            meshlet_view_resources,
            meshlet_view_bind_groups,
            view_offset,
            visibility_buffer_software_raster_shadow_view_pipeline,
            wind_time,
        );
        drop(pass);
        hardware_raster(
            "raster_hardware_first",
            &mut ctx,
            meshlet_view_resources,
            meshlet_view_bind_groups,
            view_offset,
            shadow_visibility_buffer_hardware_raster_pipeline,
            None,
            wind_time,
        );

        let mut pass = open_pass(&mut ctx, "meshlet_second_pass");
        fill_counts(&mut pass, meshlet_view_bind_groups, fill_counts_pipeline);
        if counts.recording() {
            drop(pass);
            counts.after_pass(
                &mut ctx,
                totals,
                format!("{}, first pass", shadow_view.pass_name),
            );
            pass = open_pass(&mut ctx, "meshlet_second_pass");
        }
        meshlet_view_resources
            .depth_pyramid
            .downsample_depth_in_pass(
                &mut pass,
                meshlet_view_resources.view_size,
                &meshlet_view_bind_groups.downsample_depth,
                downsample_depth_first_shadow_view_pipeline,
                downsample_depth_second_shadow_view_pipeline,
            );
        second_cull(
            &mut pass,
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
        software_raster(
            &mut pass,
            meshlet_view_resources,
            meshlet_view_bind_groups,
            view_offset,
            visibility_buffer_software_raster_shadow_view_pipeline,
            wind_time,
        );
        drop(pass);
        hardware_raster(
            "raster_hardware_second",
            &mut ctx,
            meshlet_view_resources,
            meshlet_view_bind_groups,
            view_offset,
            shadow_visibility_buffer_hardware_raster_pipeline,
            None,
            wind_time,
        );

        resolve_depth(
            &mut ctx,
            shadow_view.depth_attachment.get_attachment(StoreOp::Store),
            meshlet_view_bind_groups,
            resolve_depth_shadow_view_pipeline,
            camera,
            meshlet_view_resources.view_size,
        );

        let mut pass = open_pass(&mut ctx, "meshlet_end_of_view");
        fill_counts(&mut pass, meshlet_view_bind_groups, fill_counts_pipeline);
        meshlet_view_resources
            .depth_pyramid
            .downsample_depth_in_pass(
                &mut pass,
                meshlet_view_resources.view_size,
                &meshlet_view_bind_groups.downsample_depth,
                downsample_depth_first_shadow_view_pipeline,
                downsample_depth_second_shadow_view_pipeline,
            );
        open = Some(pass);
        if !keeps_open {
            open = None;
            counts.after_pass(
                &mut ctx,
                totals,
                format!("{}, second pass", shadow_view.pass_name),
            );
            if let Some(span) = time_span_shadow {
                span.end(ctx.command_encoder());
            }
        }
    }
    drop(open);
    ctx.command_encoder().pop_debug_group();
    counts.end_frame();
}

/// A compute pass that does not hold on to its encoder's borrow, for a view's stages to share. (The
/// encoder must not be used until it is dropped: wgpu checks that as it runs.)
pub fn open_pass(ctx: &mut RenderContext, label: &str) -> ComputePass<'static> {
    ctx.command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some(label),
            timestamp_writes: None,
        })
        .forget_lifetime()
}

// TODO: Replace this with vkCmdClearColorImage once wgpu supports it
fn clear_visibility_buffer(
    pass: &mut ComputePass,
    clear_visibility_buffer_bind_group: &BindGroup,
    clear_visibility_buffer_pipeline: &ComputePipeline,
    view_size: UVec2,
) {
    pass.set_pipeline(clear_visibility_buffer_pipeline);
    pass.set_immediates(0, bytemuck::bytes_of(&view_size));
    pass.set_bind_group(0, clear_visibility_buffer_bind_group, &[]);
    pass.dispatch_workgroups(view_size.x.div_ceil(16), view_size.y.div_ceil(16), 1);
}

fn first_cull(
    pass: &mut ComputePass,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    meshlet_view_resources: &MeshletViewResources,
    lod_camera: [f32; 4],
    view_offset: &ViewUniformOffset,
    previous_view_offset: &PreviousViewUniformOffset,
    first_instance_cull_pipeline: (&ComputePipeline, &ComputePipeline),
    first_bvh_cull_pipeline: &ComputePipeline,
    first_meshlet_cull_pipeline: &ComputePipeline,
    remap_1d_to_2d_pipeline: Option<&ComputePipeline>,
    empty_queue_pipeline: &ComputePipeline,
) {
    let (first_cell_cull_pipeline, first_instance_cull_pipeline) = first_instance_cull_pipeline;
    let immediates = [
        meshlet_view_resources.scene_cell_count,
        meshlet_view_resources.chunk_capacity,
        meshlet_view_resources.rightmost_slot,
    ];
    set_cull(
        pass,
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

    let mut ping = true;
    for _ in 0..meshlet_view_resources.max_bvh_depth {
        set_cull(
            pass,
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
        );
        pass.dispatch_workgroups_indirect(
            if ping {
                &meshlet_view_resources.first_bvh_cull_dispatch_front
            } else {
                &meshlet_view_resources.first_bvh_cull_dispatch_back
            },
            0,
        );
        pass.set_pipeline(empty_queue_pipeline);
        pass.set_bind_group(
            0,
            if ping {
                &meshlet_view_bind_groups.empty_queue_front
            } else {
                &meshlet_view_bind_groups.empty_queue_back
            },
            &[],
        );
        pass.dispatch_workgroups(1, 1, 1);
        ping = !ping;
    }

    set_cull(
        pass,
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
    pass: &mut ComputePass,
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
    set_cull(
        pass,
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

    let mut ping = true;
    for _ in 0..meshlet_view_resources.max_bvh_depth {
        set_cull(
            pass,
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
        );
        pass.dispatch_workgroups_indirect(
            if ping {
                &meshlet_view_resources.second_bvh_cull_dispatch_front
            } else {
                &meshlet_view_resources.second_bvh_cull_dispatch_back
            },
            0,
        );
        ping = !ping;
    }

    set_cull(
        pass,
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

fn set_cull(
    pass: &mut ComputePass,
    bind_group: &BindGroup,
    view_offset: &ViewUniformOffset,
    previous_view_offset: &PreviousViewUniformOffset,
    pipeline: &ComputePipeline,
    immediates: &[u32],
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(
        0,
        bind_group,
        &[view_offset.offset, previous_view_offset.offset],
    );
    pass.set_immediates(0, bytemuck::cast_slice(immediates));
}

fn remap_1d_to_2d(
    pass: &mut ComputePass,
    pipeline: Option<&ComputePipeline>,
    bind_group: Option<&BindGroup>,
) {
    if let (Some(pipeline), Some(bind_group)) = (pipeline, bind_group) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}

fn software_raster(
    pass: &mut ComputePass,
    meshlet_view_resources: &MeshletViewResources,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    view_offset: &ViewUniformOffset,
    pipeline: &ComputePipeline,
    wind_time: f32,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(
        0,
        &meshlet_view_bind_groups.visibility_buffer_raster,
        &[view_offset.offset],
    );
    pass.set_immediates(0, &wind_time.to_le_bytes());
    pass.dispatch_workgroups_indirect(
        &meshlet_view_resources.visibility_buffer_software_raster_indirect_args,
        0,
    );
}

fn hardware_raster(
    label: &'static str,
    ctx: &mut RenderContext,
    meshlet_view_resources: &MeshletViewResources,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    view_offset: &ViewUniformOffset,
    pipeline: &RenderPipeline,
    camera: Option<&ExtractedCamera>,
    wind_time: f32,
) {
    let mut hardware_pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &meshlet_view_resources.dummy_render_target.default_view,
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
    hardware_pass.set_render_pipeline(pipeline);
    hardware_pass.set_immediates(
        0,
        bytemuck::cast_slice(&[meshlet_view_resources.rightmost_slot, wind_time.to_bits()]),
    );
    hardware_pass.set_bind_group(
        0,
        &meshlet_view_bind_groups.visibility_buffer_raster,
        &[view_offset.offset],
    );
    hardware_pass.draw_indirect(
        &meshlet_view_resources.visibility_buffer_hardware_raster_indirect_args,
        0,
    );
}

fn fill_counts(
    pass: &mut ComputePass,
    meshlet_view_bind_groups: &MeshletViewBindGroups,
    pipeline: &ComputePipeline,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &meshlet_view_bind_groups.fill_counts, &[]);
    pass.dispatch_workgroups(1, 1, 1);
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
