import package::atmosphere::{
    bindings::{view, settings},
    bruneton_functions::sample_transmittance_lut_segment,
    functions::{
        sample_transmittance_lut,
        sample_sky_view_lut, direction_world_to_atmosphere,
        uv_to_ray_direction, uv_to_ndc, sample_aerial_view_lut,
        sample_sun_radiance, ndc_to_camera_dist, raymarch_atmosphere, 
        get_view_position, max_atmosphere_distance
    },
};

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@if(DUAL_SOURCE_BLENDING)
enable dual_source_blending;

@if(MULTISAMPLED)
@group(0) @binding(13) var depth_texture: texture_depth_multisampled_2d;
@else
@group(0) @binding(13) var depth_texture: texture_depth_2d;

struct RenderSkyOutput {
    @if(DUAL_SOURCE_BLENDING)
    @location(0) @blend_src(0) inscattering: vec4<f32>,
    @if(DUAL_SOURCE_BLENDING)
    @location(0) @blend_src(1) transmittance: vec4<f32>,
    @else
    @location(0) inscattering: vec4<f32>,
}

@fragment
fn main(in: FullscreenVertexOutput) -> RenderSkyOutput {
    let depth = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);

    let ray_dir_ws = uv_to_ray_direction(in.uv);
    let world_pos = get_view_position();
    let r = length(world_pos);
    let up = normalize(world_pos);
    let mu = dot(ray_dir_ws, up);
    let max_samples = settings.sky_max_samples;
    let should_raymarch = settings.rendering_method == 1u;

    var transmittance: vec3<f32>;
    var inscattering: vec3<f32>;

    let sun_radiance = sample_sun_radiance(ray_dir_ws);

    if depth == 0.0 {
        let ray_dir_as = direction_world_to_atmosphere(ray_dir_ws);
        transmittance = sample_transmittance_lut(r, mu);
        inscattering = sample_sky_view_lut(r, ray_dir_as);
        if should_raymarch {
            let t_max = max_atmosphere_distance(r, mu);
            let result = raymarch_atmosphere(world_pos, ray_dir_ws, t_max, max_samples, in.uv, true);
            inscattering = result.inscattering;
            transmittance = result.transmittance;
        }
        inscattering += sun_radiance * transmittance;
    } else {
        // (`AtmosphereSettings::aerial_view_onset`)
        let seen = ndc_to_camera_dist(vec3(uv_to_ndc(in.uv), depth));
        var t = seen * seen / max(seen + settings.aerial_view_onset, 1.0);
        // (`AtmosphereSettings::aerial_view_reach`)
        if settings.aerial_view_reach > 0.0 {
            t = t / (1.0 + t / settings.aerial_view_reach);
        }
        inscattering = sample_aerial_view_lut(in.uv, t);
        transmittance = sample_transmittance_lut_segment(r, mu, t);
        // (The table gives a segment as a ratio of two whole rays', and for level ones both are
        // next to nothing: a band at the eye's own height lost its blue, on rock a stone's throw
        // off as on the horizon. No air is thicker than the sea's: its extinction, with some haze,
        // is the least that gets through.)
        transmittance = max(transmittance, exp(-vec3<f32>(5.8e-6, 13.6e-6, 33.1e-6) * 1.25 * t));
        if should_raymarch {
            let result = raymarch_atmosphere(world_pos, ray_dir_ws, t, max_samples, in.uv, false);
            inscattering = result.inscattering;
            transmittance = result.transmittance;
        }
        // (`AtmosphereSettings::aerial_view_saturation`)
        let grey = dot(inscattering, vec3<f32>(0.2126, 0.7152, 0.0722));
        inscattering = mix(vec3<f32>(grey), inscattering, settings.aerial_view_saturation);
        // (`AtmosphereSettings::aerial_view_horizon`: into the sky just over the horizon there)
        if settings.aerial_view_horizon > 0.0 {
            let far = seen / settings.aerial_view_horizon;
            let melt = 1.0 - exp(-far * far * far * far);
            let over = normalize(vec3<f32>(ray_dir_ws.x, max(ray_dir_ws.y, 0.012), ray_dir_ws.z));
            inscattering = mix(inscattering, sample_sky_view_lut(r, direction_world_to_atmosphere(over)), melt);
            transmittance *= 1.0 - melt;
        }
    }

    // exposure compensation
    inscattering *= view.exposure;

    // (Trade Wind: nothing that is not a number leaves this pass. Over a sea drawn out to the
    // horizon the grazing rays reach the limits of the tables.)
    if !(all(transmittance >= vec3(0.0)) && all(transmittance <= vec3(1.0))) {
        transmittance = clamp(transmittance, vec3(0.0), vec3(1.0));
    }
    if !(all(inscattering >= vec3(0.0)) && all(inscattering < vec3(65000.0))) {
        inscattering = clamp(inscattering, vec3(0.0), vec3(65000.0));
    }
    
    @if(DUAL_SOURCE_BLENDING)
    return RenderSkyOutput(vec4(inscattering, 0.0), vec4(transmittance, 1.0));
    @if(!DUAL_SOURCE_BLENDING)
    let mean_transmittance = (transmittance.r + transmittance.g + transmittance.b) / 3.0;
    @if(!DUAL_SOURCE_BLENDING)
    return RenderSkyOutput(vec4(inscattering, mean_transmittance));
    
}
