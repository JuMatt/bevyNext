import package::render::{
    mesh_view_types::POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE,
    mesh_view_bindings as view_bindings,
    shadow_sampling::{
        SPOT_SHADOW_TEXEL_SIZE, sample_shadow_cubemap, sample_shadow_cubemap_pcss,
        sample_shadow_map, sample_shadow_map_pcss,
    }
};

import package::render::virtual_shadow_types::{
    LEVELS, PAGES, PAGE, SIDE, PAGE_TEXELS, AIR_LEVEL, texel_size, level_at, table_slot, texel_slot,
};

import bevy_render::{
    color_operations::hsv_to_rgb,
    maths::{orthonormalize, PI_2}
};

const flip_z: vec3<f32> = vec3<f32>(1.0, 1.0, -1.0);

fn fetch_point_shadow(
    light_id: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let light = &view_bindings::clustered_lights.data[light_id];

    // because the shadow maps align with the axes and the frustum planes are at 45 degrees
    // we can get the worldspace depth by taking the largest absolute axis
    let surface_to_light = (*light).position_radius.xyz - frag_position.xyz;
    let surface_to_light_abs = abs(surface_to_light);
    let distance_to_light = max(surface_to_light_abs.x, max(surface_to_light_abs.y, surface_to_light_abs.z));

    // The normal bias here is already scaled by the texel size at 1 world unit from the light.
    // The texel size increases proportionally with distance from the light so multiplying by
    // distance to light scales the normal bias to the texel size at the fragment distance.
    let normal_offset = (*light).shadow_normal_bias * distance_to_light * surface_normal.xyz;
    let depth_offset = (*light).shadow_depth_bias * normalize(surface_to_light.xyz);
    let offset_position = frag_position.xyz + normal_offset + depth_offset;

    // similar largest-absolute-axis trick as above, but now with the offset fragment position
    let frag_ls = offset_position.xyz - (*light).position_radius.xyz ;
    let abs_position_ls = abs(frag_ls);
    let major_axis_magnitude = max(abs_position_ls.x, max(abs_position_ls.y, abs_position_ls.z));

    // NOTE: These simplifications come from multiplying:
    // projection * vec4(0, 0, -major_axis_magnitude, 1.0)
    // and keeping only the terms that have any impact on the depth.
    // Projection-agnostic approach:
    let zw = -major_axis_magnitude * (*light).light_custom_data.xy + (*light).light_custom_data.zw;
    let depth = zw.x / zw.y;

    // If soft shadows are enabled, use the PCSS path. Cubemaps assume a
    // left-handed coordinate space, so we have to flip the z-axis when
    // sampling.
    if ((*light).soft_shadow_size > 0.0) {
        return sample_shadow_cubemap_pcss(
            frag_ls * flip_z,
            distance_to_light,
            depth,
            light_id,
            (*light).soft_shadow_size,
            frag_coord_xy,
        );
    }

    // Do the lookup, using HW PCF and comparison. Cubemaps assume a left-handed
    // coordinate space, so we have to flip the z-axis when sampling.
    return sample_shadow_cubemap(frag_ls * flip_z, distance_to_light, depth, light_id, frag_coord_xy);
}

fn fetch_spot_shadow(
    light_id: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    near_z: f32,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let light = &view_bindings::clustered_lights.data[light_id];

    let surface_to_light = (*light).position_radius.xyz - frag_position.xyz;

    // construct the light view matrix
    var spot_dir = vec3<f32>((*light).light_custom_data.x, 0.0, (*light).light_custom_data.y);
    // reconstruct spot dir from x/z and y-direction flag
    spot_dir.y = sqrt(max(0.0, 1.0 - spot_dir.x * spot_dir.x - spot_dir.z * spot_dir.z));
    if (((*light).flags & POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE) != 0u) {
        spot_dir.y = -spot_dir.y;
    }

    // view matrix z_axis is the reverse of transform.forward()
    let fwd = -spot_dir;
    let distance_to_light = dot(fwd, surface_to_light);
    let offset_position =
        -surface_to_light
        + ((*light).shadow_depth_bias * normalize(surface_to_light))
        + (surface_normal.xyz * (*light).shadow_normal_bias) * distance_to_light;

    let light_inv_rot = orthonormalize(fwd);

    // because the matrix is a pure rotation matrix, the inverse is just the transpose, and to calculate
    // the product of the transpose with a vector we can just post-multiply instead of pre-multiplying.
    // this allows us to keep the matrix construction code identical between CPU and GPU.
    let projected_position = offset_position * light_inv_rot;

    // divide xy by perspective matrix "f" and by -projected.z (projected.z is -projection matrix's w)
    // to get ndc coordinates
    let f_div_minus_z = 1.0 / ((*light).spot_light_tan_angle * -projected_position.z);
    let shadow_xy_ndc = projected_position.xy * f_div_minus_z;
    // convert to uv coordinates
    let shadow_uv = shadow_xy_ndc * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5);

    let depth = near_z / -projected_position.z;

    // If soft shadows are enabled, use the PCSS path.
    let array_index = i32(light_id) + view_bindings::lights.spot_light_shadowmap_offset;
    if ((*light).soft_shadow_size > 0.0) {
        return sample_shadow_map_pcss(
            shadow_uv,
            depth,
            array_index,
            frag_coord_xy,
            SPOT_SHADOW_TEXEL_SIZE,
            (*light).soft_shadow_size,
        );
    }

    return sample_shadow_map(
        shadow_uv,
        depth,
        array_index,
        frag_coord_xy,
        SPOT_SHADOW_TEXEL_SIZE,
    );
}

fn get_cascade_index(light_id: u32, view_z: f32) -> u32 {
    return get_cascade_index_at(light_id, view_z, -view_z);
}

/// The first cascade that reaches a point `view_z` deep in the view and `range` from the camera
/// (a far bound below 0 is of a cascade that lies around the camera: `Cascade::around`).
fn get_cascade_index_at(light_id: u32, view_z: f32, range: f32) -> u32 {
    let light = &view_bindings::lights.directional_lights[light_id];

    for (var i: u32 = 0u; i < (*light).num_cascades; i = i + 1u) {
        let bound = (*light).cascades[i].far_bound;
        if (select(-view_z, range, bound < 0.0) < abs(bound)) {
            return i;
        }
    }
    return (*light).num_cascades;
}

/// Converts from world space to the uv position in the light's shadow map.
///
/// The depth is stored in the return value's z coordinate. If the return value's
/// w coordinate is 0.0, then we landed outside the shadow map entirely.
fn world_to_directional_light_local(
    light_id: u32,
    cascade_index: u32,
    offset_position: vec4<f32>
) -> vec4<f32> {
    let light = &view_bindings::lights.directional_lights[light_id];
    let cascade = &(*light).cascades[cascade_index];

    let offset_position_clip = (*cascade).clip_from_world * offset_position;
    if (offset_position_clip.w <= 0.0) {
        return vec4(0.0);
    }
    let offset_position_ndc = offset_position_clip.xyz / offset_position_clip.w;
    // No shadow outside the orthographic projection volume
    if (any(offset_position_ndc.xy < vec2<f32>(-1.0)) || offset_position_ndc.z < 0.0
            || any(offset_position_ndc > vec3<f32>(1.0))) {
        return vec4(0.0);
    }

    // compute texture coordinates for shadow lookup, compensating for the Y-flip difference
    // between the NDC and texture coordinates
    let flip_correction = vec2<f32>(0.5, -0.5);
    let light_local = offset_position_ndc.xy * flip_correction + vec2<f32>(0.5, 0.5);

    let depth = offset_position_ndc.z;

    return vec4(light_local, depth, 1.0);
}

fn sample_directional_cascade(
    light_id: u32,
    cascade_index: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let light = &view_bindings::lights.directional_lights[light_id];
    let cascade = &(*light).cascades[cascade_index];

    // The normal bias is scaled to the texel size.
    let normal_offset = (*light).shadow_normal_bias * (*cascade).texel_size * surface_normal.xyz;
    let depth_offset = (*light).shadow_depth_bias * (*light).direction_to_light.xyz;
    let offset_position = vec4<f32>(frag_position.xyz + normal_offset + depth_offset, frag_position.w);

    let light_local = world_to_directional_light_local(light_id, cascade_index, offset_position);
    if (light_local.w == 0.0) {
        return 1.0;
    }

    let array_index = i32((*light).depth_texture_base_index + cascade_index);
    let texel_size = (*cascade).texel_size;

    // If soft shadows are enabled, use the PCSS path.
    if ((*light).soft_shadow_size > 0.0) {
        return sample_shadow_map_pcss(
            light_local.xy,
            light_local.z,
            array_index,
            frag_coord_xy,
            texel_size,
            (*light).soft_shadow_size,
        );
    }

    return sample_shadow_map(
        light_local.xy,
        light_local.z,
        array_index,
        frag_coord_xy,
        texel_size,
    );
}

/// Whether virtual shadow maps stand in for the cascades (`meshlet/virtual_shadows.rs`).
fn virtual_shadows_in_use() -> bool {
    return view_bindings::virtual_shadows.params.detail.w > 0.5;
}

/// The depth kept for a texel of a level, 0 (nothing between it and the light) where its page is not there.
fn virtual_shadow_texel(level: u32, at: vec2<i32>) -> f32 {
    if any(at < vec2<i32>(0)) || any(at >= vec2<i32>(i32(SIDE))) { return 0.0; }
    let texel = vec2<u32>(at);
    let page = view_bindings::virtual_shadows.params.corners[level].xy + vec2<i32>(texel / PAGE);
    let place = view_bindings::virtual_shadows.table[table_slot(level, page)].x;
    if place == 0u { return 0.0; }
    return bitcast<f32>(view_bindings::virtual_shadow_pool[(place - 1u) * PAGE_TEXELS + texel_slot(texel & vec2<u32>(PAGE - 1u))]);
}

/// The sun's light that gets to `position` past what the virtual shadow maps have between: 0 to 1.
///
/// A level is taken whose texels are about as large as the pixel, some pixels taking the next already, more
/// and more of them towards where it takes over. The shade's edge is as soft as the sun is wide, the more
/// so the further off what casts it is: how far is looked up first, then the light averaged over the width
/// of that penumbra. Both by a few points a pixel, others each frame: the temporal filter makes the rest.
fn fetch_virtual_shadow(position: vec3<f32>, surface_normal: vec3<f32>, frag_coord_xy: vec2<f32>) -> f32 {
    let params = &view_bindings::virtual_shadows.params;
    let frame = f32((*params).frame & 63u);
    // (interleaved gradient noise, another each frame)
    let shifted = frag_coord_xy + 5.588238 * frame;
    let noise = fract(52.9829189 * fract(0.06711056 * shifted.x + 0.00583715 * shifted.y));
    let wanted = level_at(position - (*params).eye.xyz, (*params).detail.x, (*params).moving.xyz);
    let first = u32(wanted) + u32(noise < smoothstep(0.55, 0.95, fract(wanted)));

    for (var level = first; level < LEVELS; level++) {
        let size = texel_size(level);
        let turn = (*params).light_from_world[level];
        let to_light = vec3<f32>(turn[0].z, turn[1].z, turn[2].z);
        let shifted_to = position + surface_normal * size * 1.2 + to_light * size * 1.0;
        let p = (turn * vec4<f32>(shifted_to, 1.0)).xyz;
        let at = (p.xy - (*params).windows[level].xy) / size;
        if any(at < vec2<f32>(1.0)) || any(at >= vec2<f32>(f32(SIDE) - 1.0)) { continue; }
        let page = (*params).corners[level].xy + vec2<i32>(vec2<u32>(at) / PAGE);
        if view_bindings::virtual_shadows.table[table_slot(level, page)].x == 0u { continue; }
        let depth = p.z * (*params).depth.x + (*params).windows[level].z;

        // What stands before it: how far off, on average
        let widest = clamp((*params).detail.z * (*params).depth.z / size, 1.5, 28.0);
        let round = noise * PI_2;
        var off = 0.0;
        var found = 0.0;
        const SEEK: i32 = 6;
        for (var i = 0; i < SEEK; i++) {
            let a = round + f32(i) * 2.3999632;
            let q = at + vec2<f32>(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / f32(SEEK)) * widest;
            let there = virtual_shadow_texel(level, vec2<i32>(floor(q)));
            if there > depth {
                off += there - depth;
                found += 1.0;
            }
        }
        if found == 0.0 { return 1.0; }
        let soft = clamp(off / found / (*params).depth.x * (*params).detail.z / size, 0.75, widest);
        // (all of it in the shade: no need to look again)
        var lit = 0.0;
        const TAPS: i32 = 8;
        for (var i = 0; i < TAPS; i++) {
            let a = round + 1.1 + f32(i) * 2.3999632;
            let q = at + vec2<f32>(cos(a), sin(a)) * sqrt((f32(i) + noise) / f32(TAPS)) * soft;
            lit += f32(virtual_shadow_texel(level, vec2<i32>(floor(q))) <= depth);
        }
        return lit / f32(TAPS);
    }
    return 1.0;
}

/// The same for a point of the air, by one look at a coarse level: whether it lies in the sun.
fn fetch_virtual_shadow_in_air(position: vec3<f32>) -> f32 {
    let params = &view_bindings::virtual_shadows.params;
    for (var level = AIR_LEVEL; level < LEVELS; level++) {
        let p = ((*params).light_from_world[level] * vec4<f32>(position, 1.0)).xyz;
        let at = (p.xy - (*params).windows[level].xy) / texel_size(level);
        if any(at < vec2<f32>(1.0)) || any(at >= vec2<f32>(f32(SIDE) - 1.0)) { continue; }
        let page = (*params).corners[level].xy + vec2<i32>(vec2<u32>(at) / PAGE);
        if view_bindings::virtual_shadows.table[table_slot(level, page)].x == 0u { continue; }
        return f32(virtual_shadow_texel(level, vec2<i32>(floor(at))) <= p.z * (*params).depth.x + (*params).windows[level].z);
    }
    return 1.0;
}

fn fetch_directional_shadow(
    light_id: u32,
    frag_position: vec4<f32>,
    surface_normal: vec3<f32>,
    view_z: f32,
    frag_coord_xy: vec2<f32>,
) -> f32 {
    let light = &view_bindings::lights.directional_lights[light_id];
    let range = distance(frag_position.xyz, view_bindings::view.world_position);
    let cascade_index = get_cascade_index_at(light_id, view_z, range);

    // (the cascades then have what is not drawn as meshlets: what moves, near by)
    var paged = 1.0;
    if light_id == 0u && virtual_shadows_in_use() {
        paged = fetch_virtual_shadow(frag_position.xyz, surface_normal, frag_coord_xy);
        if paged <= 0.0 { return 0.0; }
    }

    if (cascade_index >= (*light).num_cascades) {
        return paged;
    }

    var shadow = sample_directional_cascade(
        light_id,
        cascade_index,
        frag_position,
        surface_normal,
        frag_coord_xy,
    );

    // Blend with the next cascade, if there is one.
    let next_cascade_index = cascade_index + 1u;
    let bound = (*light).cascades[cascade_index].far_bound;
    let this_far_bound = abs(bound);
    let reached = select(-view_z, range, bound < 0.0);
    let next_near_bound = (1.0 - (*light).cascades_overlap_proportion) * this_far_bound;
    if (next_cascade_index < (*light).num_cascades) {
        if (reached >= next_near_bound) {
            let next_shadow = sample_directional_cascade(
                light_id,
                next_cascade_index,
                frag_position,
                surface_normal,
                frag_coord_xy,
            );
            shadow = mix(shadow, next_shadow, (reached - next_near_bound) / (this_far_bound - next_near_bound));
        }
    } else if (bound < 0.0) {
        // The last one's shadows thin out instead of ending
        shadow = mix(shadow, 1.0, smoothstep(next_near_bound, this_far_bound, reached));
    }
    return shadow * paged;
}

fn cascade_debug_visualization(
    output_color: vec3<f32>,
    light_id: u32,
    view_z: f32,
) -> vec3<f32> {
    let overlay_alpha = 0.95;
    let cascade_index = get_cascade_index(light_id, view_z);
    let cascade_color_hsv = vec3(
        f32(cascade_index) / f32(u32(constants::MAX_CASCADES_PER_LIGHT) + 1u) * PI_2,
        1.0,
        0.5
    );
    let cascade_color = hsv_to_rgb(cascade_color_hsv);
    return vec3<f32>(
        (1.0 - overlay_alpha) * output_color.rgb + overlay_alpha * cascade_color
    );
}
