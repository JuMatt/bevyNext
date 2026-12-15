use super::{
    meshlet_mesh_manager::MeshletMeshManager, MeshletCell, MeshletFade, MeshletMesh,
    MeshletMesh3d, MeshletNearDetail, MeshletTwoSided, MeshletWind, MeshletWindSway,
};
use crate::{
    meshlet::asset::MeshletAabb, MeshFlags, MeshTransforms, MeshUniform, PreviousGlobalTransform,
    RenderMaterialInstances,
};
use bevy_asset::{AssetEvent, AssetId, AssetServer, Assets, UntypedAssetId};
use bevy_camera::visibility::{InheritedVisibility, RenderLayers};
use bevy_ecs::{
    change_detection::{DetectChanges, Ref},
    entity::{Entity, EntityHashMap},
    message::MessageReader,
    query::Has,
    resource::Resource,
    system::{Local, Query, Res, ResMut, SystemState},
};
use bevy_light::{NotShadowCaster, NotShadowReceiver};
use bevy_math::{Affine3A, UVec2, Vec2, Vec3, Vec3A};
use bevy_platform::collections::{HashMap, HashSet};
use bevy_render::{
    material_bind_groups::{MaterialBindingId, RenderMaterialBindings},
    render_resource::{
        encase::{internal::WriteInto, StorageBuffer as EncaseStorageBuffer},
        Buffer, BufferDescriptor, BufferUsages, ShaderSize, ShaderType, StorageBuffer,
    },
    renderer::{RenderDevice, RenderQueue},
    sync_world::MainEntity,
    MainWorld,
};
use bevy_transform::components::{GlobalTransform, Transform};
use core::ops::{DerefMut, Range};
use range_alloc::RangeAllocator;

/// Instances a GPU culling workgroup takes from one cell. Must match `cull_instances.wesl`.
pub const MESHLET_CELL_CHUNK_SIZE: u32 = 128;

/// A cell as the GPU culls it: a world-space bounding box over a range of instances.
#[derive(ShaderType, Clone, Copy, Default)]
pub struct MeshletGpuCell {
    pub center: Vec3,
    pub first_instance: u32,
    pub half_extent: Vec3,
    pub instance_count: u32,
}

/// Manages data for each entity with a [`MeshletMesh`].
///
/// Every such entity is a cell: one instance, or one per transform of its [`MeshletCell`]. The
/// instances of a cell occupy a contiguous range of the instance buffers, which persist across
/// frames. A cell's range is only written again when the cell changes.
#[derive(Resource)]
pub struct InstanceManager {
    /// Amount of cells in the scene.
    pub scene_cell_count: u32,
    /// Amount of instance slots in the instance buffers, including free ones.
    pub instance_capacity: u32,
    /// Total amount of instance chunks over all cells (see [`MESHLET_CELL_CHUNK_SIZE`]).
    pub scene_chunk_count: u32,
    /// The max BVH depth of any instance in the scene. This is used to control the number of
    /// dependent dispatches emitted for BVH traversal.
    pub max_bvh_depth: u32,

    /// Per-cell [`MainEntity`], [`RenderLayers`], and [`NotShadowCaster`], in the order of
    /// [`Self::cells`].
    pub cell_entities: Vec<(MainEntity, RenderLayers, bool)>,
    /// Per-cell bounds and instance range, rebuilt every frame.
    pub cells: StorageBuffer<Vec<MeshletGpuCell>>,

    /// Per-instance [`MeshUniform`].
    pub instance_uniforms: PersistentArray<MeshUniform>,
    /// Per-instance model-space AABB.
    pub instance_aabbs: PersistentArray<MeshletAabb>,
    /// Per-instance material ID.
    pub instance_material_ids: PersistentArray<u32>,
    /// Per-instance index to the root node of the instance's BVH.
    pub instance_bvh_root_nodes: PersistentArray<u32>,

    /// What is known of every cell, by entity.
    records: EntityHashMap<CellRecord>,
    /// Free and used instance slots.
    allocator: RangeAllocator<u32>,
    /// Counts extractions, to find cells that were not seen in the latest one.
    frame: u32,

    /// Next material ID available.
    next_material_id: u32,
    /// Map of material asset to material ID.
    material_id_lookup: HashMap<UntypedAssetId, u32>,
    /// Set of material IDs used in the scene.
    material_ids_present_in_scene: HashSet<u32>,
}

/// What the instance buffers currently hold for one cell.
struct CellRecord {
    instances: Range<u32>,
    world_aabb: MeshletAabb,
    mesh: AssetId<MeshletMesh>,
    root_bvh_node: u32,
    bvh_depth: u32,
    material_slot: u32,
    flags: u32,
    material_id: u32,
    /// The material the cell was written with, when it was known.
    material_asset: Option<UntypedAssetId>,
    /// Wind displacement per square metre of height (see `MeshletWind`).
    wind: Vec2,
    /// The distances its instances come in between ([`MeshletFade`]), packed for the shaders.
    fade: u32,
    /// The entity moved when the cell was last written, so its instances still carry the
    /// previous transform and must be written again once it stops.
    moving: bool,
    layers: RenderLayers,
    not_shadow_caster: bool,
    last_seen: u32,
}

impl InstanceManager {
    pub fn new() -> Self {
        Self {
            scene_cell_count: 0,
            instance_capacity: 0,
            scene_chunk_count: 0,
            max_bvh_depth: 0,

            cell_entities: Vec::new(),
            cells: {
                let mut buffer = StorageBuffer::default();
                buffer.set_label(Some("meshlet_cells"));
                buffer
            },
            instance_uniforms: PersistentArray::new("meshlet_instance_uniforms"),
            instance_aabbs: PersistentArray::new("meshlet_instance_aabbs"),
            instance_material_ids: PersistentArray::new("meshlet_instance_material_ids"),
            instance_bvh_root_nodes: PersistentArray::new("meshlet_instance_bvh_root_nodes"),

            records: EntityHashMap::default(),
            allocator: RangeAllocator::new(0..0),
            frame: 0,

            next_material_id: 0,
            material_id_lookup: HashMap::default(),
            material_ids_present_in_scene: HashSet::default(),
        }
    }

    /// Get the material ID for a [`crate::Material`].
    pub fn get_material_id(&mut self, material_asset_id: UntypedAssetId) -> u32 {
        *self
            .material_id_lookup
            .entry(material_asset_id)
            .or_insert_with(|| {
                self.next_material_id += 1;
                self.next_material_id
            })
    }

    pub fn material_present_in_scene(&self, material_id: &u32) -> bool {
        self.material_ids_present_in_scene.contains(material_id)
    }

    /// Reserves `count` instance slots, growing the buffers when none are free.
    fn allocate(&mut self, count: u32) -> Range<u32> {
        if let Ok(range) = self.allocator.allocate_range(count) {
            return range;
        }
        let end = self.allocator.initial_range().end;
        self.allocator.grow_to(end + count.max(end / 2));
        self.allocator
            .allocate_range(count)
            .expect("instance slots were just added")
    }

    /// Writes every instance of a cell.
    fn write_cell(
        &mut self,
        range: Range<u32>,
        world: &Affine3A,
        previous_world: &Affine3A,
        locals: Option<&[Transform]>,
        mesh_aabb: MeshletAabb,
        root_bvh_node: u32,
        material_slot: MaterialBindingId,
        flags: MeshFlags,
        material_id: u32,
        wind: Vec2,
        fade: u32,
    ) -> MeshletAabb {
        let count = range.len();
        let mut uniforms = Vec::with_capacity(count);
        let mut bounds_min = Vec3A::INFINITY;
        let mut bounds_max = Vec3A::NEG_INFINITY;
        let identity = [Transform::IDENTITY];
        for local in locals.unwrap_or(&identity) {
            let local = local.compute_affine();
            let world_from_local = *world * local;
            let previous_world_from_local = *previous_world * local;

            let mut flags = MeshFlags::from_bits_retain(flags.bits());
            if world_from_local.matrix3.determinant().is_sign_positive() {
                flags |= MeshFlags::SIGN_DETERMINANT_MODEL_3X3;
            }
            let transforms = MeshTransforms {
                world_from_local: world_from_local.into(),
                previous_world_from_local: previous_world_from_local.into(),
                flags: flags.bits(),
            };
            let mut uniform = MeshUniform::new(
                &transforms,
                0,
                material_slot.slot,
                None,
                None,
                None,
                None,
                None,
            );
            // Meshlets have no vertex buffer: this carries how the instance fades with distance
            // (`instance_share` in `cull_shared.wesl`)
            uniform.first_vertex_index = fade;
            if wind != Vec2::ZERO {
                // Meshlets have no lightmaps or tags: these carry the wind and how far it can
                // move a vertex, in local units, for culling (`meshlet_wind_offset`)
                let m = world_from_local.matrix3;
                let top =
                    (mesh_aabb.center.y + mesh_aabb.half_extent.y).max(0.0) * m.y_axis.length();
                let reach = wind.length() * top * top * 1.41;
                let scale = m
                    .x_axis
                    .length()
                    .min(m.y_axis.length())
                    .min(m.z_axis.length());
                uniform.lightmap_uv_rect = UVec2::new(wind.x.to_bits(), wind.y.to_bits());
                uniform.tag = (reach / scale.max(1e-6)).to_bits();
            }
            uniforms.push(uniform);

            // World bounds of the instance's box
            let center = world_from_local.transform_point3a(mesh_aabb.center.into());
            let m = world_from_local.matrix3;
            let half = Vec3A::from(mesh_aabb.half_extent);
            let half_extent =
                m.x_axis.abs() * half.x + m.y_axis.abs() * half.y + m.z_axis.abs() * half.z;
            bounds_min = bounds_min.min(center - half_extent);
            bounds_max = bounds_max.max(center + half_extent);
        }

        let start = range.start;
        self.instance_uniforms.write(start, uniforms);
        self.instance_aabbs.write(start, vec![mesh_aabb; count]);
        self.instance_material_ids
            .write(start, vec![material_id; count]);
        self.instance_bvh_root_nodes
            .write(start, vec![root_bvh_node; count]);

        MeshletAabb {
            center: ((bounds_min + bounds_max) * 0.5).into(),
            half_extent: ((bounds_max - bounds_min) * 0.5).into(),
        }
    }

    /// Frees the cells that were not seen in the latest extraction, then lists the cells for
    /// the GPU.
    fn finish_extraction(&mut self) {
        let frame = self.frame;
        let allocator = &mut self.allocator;
        self.records.retain(|_, record| {
            if record.last_seen == frame {
                return true;
            }
            allocator.free_range(record.instances.clone());
            false
        });

        self.cell_entities.clear();
        let cells = self.cells.get_mut();
        cells.clear();
        self.max_bvh_depth = 0;
        self.scene_chunk_count = 0;
        for (entity, record) in &self.records {
            self.cell_entities.push((
                (*entity).into(),
                record.layers.clone(),
                record.not_shadow_caster,
            ));
            let instance_count = record.instances.len() as u32;
            cells.push(MeshletGpuCell {
                center: record.world_aabb.center,
                first_instance: record.instances.start,
                half_extent: record.world_aabb.half_extent,
                instance_count,
            });
            self.max_bvh_depth = self.max_bvh_depth.max(record.bvh_depth);
            self.scene_chunk_count += instance_count.div_ceil(MESHLET_CELL_CHUNK_SIZE);
        }
        self.scene_cell_count = cells.len() as u32;
        self.instance_capacity = self.allocator.initial_range().end;
    }

    /// Uploads what changed since the last upload.
    pub fn upload(&mut self, render_device: &RenderDevice, render_queue: &RenderQueue) {
        self.cells.write_buffer(render_device, render_queue);
        let capacity = self.instance_capacity as usize;
        self.instance_uniforms
            .upload(capacity, render_device, render_queue);
        self.instance_aabbs
            .upload(capacity, render_device, render_queue);
        self.instance_material_ids
            .upload(capacity, render_device, render_queue);
        self.instance_bvh_root_nodes
            .upload(capacity, render_device, render_queue);
    }
}

pub fn extract_meshlet_mesh_entities(
    mut meshlet_mesh_manager: ResMut<MeshletMeshManager>,
    mut instance_manager: ResMut<InstanceManager>,
    // TODO: Replace main_world and system_state when Extract<ResMut<Assets<MeshletMesh>>> is possible
    mut main_world: ResMut<MainWorld>,
    mesh_material_ids: Res<RenderMaterialInstances>,
    render_material_bindings: Res<RenderMaterialBindings>,
    mut system_state: Local<
        Option<
            SystemState<(
                Query<(
                    Entity,
                    Ref<MeshletMesh3d>,
                    Ref<GlobalTransform>,
                    Option<&PreviousGlobalTransform>,
                    Option<Ref<MeshletCell>>,
                    Option<&RenderLayers>,
                    Has<NotShadowReceiver>,
                    Has<NotShadowCaster>,
                    Has<MeshletTwoSided>,
                    Has<MeshletNearDetail>,
                    &InheritedVisibility,
                    Option<&MeshletWindSway>,
                    Option<&MeshletFade>,
                )>,
                Option<Res<MeshletWind>>,
                Res<AssetServer>,
                ResMut<Assets<MeshletMesh>>,
                MessageReader<AssetEvent<MeshletMesh>>,
            )>,
        >,
    >,
) {
    // Get instances query
    if system_state.is_none() {
        *system_state = Some(SystemState::new(&mut main_world));
    }
    let system_state = system_state.as_mut().unwrap();
    let (instances_query, wind_settings, asset_server, mut assets, mut asset_events) =
        system_state.get_mut(&mut main_world).unwrap();
    let wind_settings = wind_settings.as_deref().copied().unwrap_or_default();
    let wind_base = wind_settings.direction.normalize_or_zero() * wind_settings.strength;

    let instance_manager = instance_manager.deref_mut();
    instance_manager.frame = instance_manager.frame.wrapping_add(1);
    let frame = instance_manager.frame;

    // Material IDs stay with their material from frame to frame. They used to be handed out
    // again every frame, in whatever order the pipeline preparation met the materials; with
    // more than one view preparing materials (a prepass for ambient occlusion, say) that order
    // changed between frames, and since the cells' stored IDs are corrected a frame late, whole
    // sets of cells were shaded with another material for a frame (flickering trees). The
    // numbering restarts only before it outgrows the 16-bit material depth.
    if instance_manager.next_material_id >= MAX_MATERIAL_ID {
        instance_manager.next_material_id = 0;
        instance_manager.material_id_lookup.clear();
    }
    instance_manager.material_ids_present_in_scene.clear();

    // Free GPU buffer space for any modified or dropped MeshletMesh assets
    let mut assets_changed = false;
    for asset_event in asset_events.read() {
        assets_changed = true;
        if let AssetEvent::Unused { id } | AssetEvent::Modified { id } = asset_event {
            meshlet_mesh_manager.remove(id);
        }
    }
    // Whether a cell that has not changed can be taken as it was last frame, without looking
    // anything up for it: nearly every cell of a streamed forest, every frame. (Looking each
    // one up cost 10 ms a frame with 50,000 cells, and the extraction holds up both the main
    // and the render thread.)
    let steady = !assets_changed && !render_material_bindings.is_changed();

    let debug = std::env::var("MESHLET_DEBUG").is_ok();
    let mut unbound = 0;
    let mut unknown = 0;
    for (
        entity,
        meshlet_mesh,
        transform,
        previous_transform,
        cell,
        render_layers,
        not_shadow_receiver,
        not_shadow_caster,
        two_sided,
        near_detail,
        inherited_visibility,
        sway,
        fade,
    ) in &instances_query
    {
        // Skip hidden cells; their slots are freed below
        if !inherited_visibility.get() {
            continue;
        }

        let flags = {
            let mut flags = if not_shadow_receiver {
                MeshFlags::empty()
            } else {
                MeshFlags::SHADOW_RECEIVER
            };
            if two_sided {
                flags |= MeshFlags::MESHLET_TWO_SIDED;
            }
            if near_detail {
                flags |= MeshFlags::MESHLET_NEAR_DETAIL;
            }
            flags
        };
        let wind = sway.map_or(Vec2::ZERO, |sway| wind_base * sway.0);
        let fade = fade.map_or(0, |fade| {
            // (below 0: `MeshletFade::together`)
            let from = if fade.together { -fade.from } else { fade.from };
            u32::from(half::f16::from_f32(from).to_bits())
                | (u32::from(half::f16::from_f32(fade.to).to_bits()) << 16)
        });
        if steady
            && !transform.is_changed()
            && !meshlet_mesh.is_changed()
            && !cell.as_ref().is_some_and(DetectChanges::is_changed)
            && let Some(record) = instance_manager.records.get_mut(&entity)
            && !record.moving
            && record.mesh == meshlet_mesh.id()
            && record.flags == flags.bits()
            && record.wind == wind
            && record.fade == fade
            && record.not_shadow_caster == not_shadow_caster
            && match render_layers {
                Some(layers) => record.layers == *layers,
                None => record.layers == RenderLayers::default(),
            }
            && match mesh_material_ids.mesh_material(entity.into()) {
                // (no view sees the cell: its material is not listed, and has not changed)
                None => true,
                material => material == record.material_asset,
            }
        {
            record.last_seen = frame;
            continue;
        }

        // Skip cells with an unloaded MeshletMesh asset
        // TODO: This is a semi-expensive check
        if asset_server.is_managed(meshlet_mesh.id())
            && !asset_server.is_loaded_with_dependencies(meshlet_mesh.id())
        {
            continue;
        }

        // Upload the cell's MeshletMesh asset data if not done already done
        let (root_bvh_node, mesh_aabb, bvh_depth) =
            meshlet_mesh_manager.queue_upload_if_needed(meshlet_mesh.id(), &mut assets);

        // Where the cell's material is among its kind's. A cell's material instance is not
        // known while no view sees the cell (`extract_mesh_materials`): the slot it had is
        // kept then, not the dummy one (slot 0 is another material: a new cell of leaves
        // shaded as bark, or cut out by another texture's alpha down to the clear colour,
        // for a frame: specks of sky colour over the forest as cells stream in)
        let material_asset = mesh_material_ids.mesh_material(entity.into()).or_else(|| {
            instance_manager
                .records
                .get(&entity)
                .and_then(|record| record.material_asset)
        });
        let mut material_binding =
            material_asset.and_then(|material| render_material_bindings.get(&material).cloned());
        if material_binding.is_none()
            && let Some(record) = instance_manager.records.get(&entity)
        {
            material_binding = Some(MaterialBindingId {
                slot: record.material_slot.into(),
                ..Default::default()
            });
        }
        if material_binding.is_none() && debug {
            unbound += 1;
        }
        // Use a dummy binding ID if the mesh has no material
        let material_binding = material_binding.unwrap_or_default();
        let material_slot = u32::from(material_binding.slot);

        let locals = cell.as_ref().map(|cell| &cell.instances[..]);
        let count = locals.map_or(1, <[Transform]>::len) as u32;
        let world = transform.affine();
        // (a new entity's previous transform is not set before its second frame, and reads as no
        // transform at all: for its first frame whatever stood under a parent far from the world's
        // origin had come from there, and temporal upscaling drew something else in its place)
        let known = instance_manager.records.contains_key(&entity);
        let previous_world = previous_transform.filter(|_| known).map_or(world, |t| t.0);
        let moved = transform.is_changed() && previous_world != world;
        let layers = render_layers.cloned().unwrap_or_default();

        let existing = instance_manager.records.get(&entity);
        let reuse = existing.filter(|r| r.instances.len() as u32 == count && count > 0);
        let needs_write = match reuse {
            None => true,
            Some(record) => {
                transform.is_changed()
                    || record.moving
                    || cell.as_ref().is_some_and(DetectChanges::is_changed)
                    || meshlet_mesh.is_changed()
                    || record.mesh != meshlet_mesh.id()
                    || record.root_bvh_node != root_bvh_node
                    || record.material_slot != material_slot
                    || record.flags != flags.bits()
                    || record.wind != wind
                    || record.fade != fade
            }
        };

        if count == 0 {
            // An empty cell draws nothing
            if let Some(record) = instance_manager.records.remove(&entity) {
                instance_manager.allocator.free_range(record.instances);
            }
            continue;
        }

        let (range, material_id) = match (existing, reuse.is_some()) {
            (Some(record), true) => (record.instances.clone(), record.material_id),
            (Some(record), false) => {
                let (old, material_id) = (record.instances.clone(), record.material_id);
                instance_manager.allocator.free_range(old);
                (instance_manager.allocate(count), material_id)
            }
            (None, _) => {
                // The ID its material has had since another cell first used it, when it is
                // known already (0, shaded by nothing, until `queue_material_meshlet_meshes`
                // otherwise)
                let known = mesh_material_ids
                    .mesh_material(entity.into())
                    .and_then(|material| instance_manager.material_id_lookup.get(&material))
                    .copied();
                if known.is_none() && debug {
                    unknown += 1;
                }
                (instance_manager.allocate(count), known.unwrap_or(0))
            }
        };

        let flag_bits = flags.bits();
        let moving = if needs_write {
            moved
        } else {
            instance_manager.records[&entity].moving
        };
        let world_aabb = if needs_write {
            instance_manager.write_cell(
                range.clone(),
                &world,
                &previous_world,
                locals,
                mesh_aabb,
                root_bvh_node,
                material_binding,
                flags,
                material_id,
                wind,
                fade,
            )
        } else {
            instance_manager.records[&entity].world_aabb
        };

        instance_manager.records.insert(
            entity,
            CellRecord {
                instances: range,
                world_aabb,
                mesh: meshlet_mesh.id(),
                root_bvh_node,
                bvh_depth,
                material_slot,
                flags: flag_bits,
                material_id,
                material_asset,
                wind,
                fade,
                moving,
                layers,
                not_shadow_caster,
                last_seen: frame,
            },
        );
    }

    if unknown > 0 {
        bevy_log::info!("MESHLET_DEBUG: frame {}: {unknown} new cells whose material has no id yet", instance_manager.frame);
    }
    if unbound > 0 {
        bevy_log::info!("MESHLET_DEBUG: frame {}: {unbound} cells drawn with no material binding", instance_manager.frame);
    }
    instance_manager.finish_extraction();
}

/// Material IDs are written to a 16-bit material depth; the numbering restarts before this.
const MAX_MATERIAL_ID: u32 = 60_000;

/// For each cell in the scene, record what material ID its material was assigned in the `prepare_material_meshlet_meshes` systems,
/// and note that the material is used by at least one entity in the scene.
pub fn queue_material_meshlet_meshes(
    mut instance_manager: ResMut<InstanceManager>,
    render_material_instances: Res<RenderMaterialInstances>,
) {
    let instance_manager = instance_manager.deref_mut();

    let debug = std::env::var("MESHLET_DEBUG").is_ok();
    let (mut no_instance, mut no_id, mut unset) = (0, 0, 0);
    for (entity, record) in instance_manager.records.iter_mut() {
        let main_entity: MainEntity = (*entity).into();
        let Some(material_id) = render_material_instances
            .instances
            .get(&main_entity)
            .and_then(|material_instance| {
                instance_manager
                    .material_id_lookup
                    .get(&material_instance.asset_id)
            })
        else {
            if debug {
                if render_material_instances.instances.contains_key(&main_entity) {
                    no_id += 1;
                } else {
                    no_instance += 1;
                }
                if record.material_id == 0 {
                    unset += 1;
                }
            }
            continue;
        };
        instance_manager
            .material_ids_present_in_scene
            .insert(*material_id);
        if record.material_id != *material_id {
            record.material_id = *material_id;
            instance_manager.instance_material_ids.write(
                record.instances.start,
                vec![*material_id; record.instances.len()],
            );
        }
    }
    if debug {
        let absent = instance_manager
            .records
            .values()
            .filter(|r| !instance_manager.material_ids_present_in_scene.contains(&r.material_id))
            .count();
        if absent > 0 || no_instance > 0 {
            bevy_log::info!("MESHLET_DEBUG: frame {}: {absent} cells of {} whose material is not marked present; {no_instance} cells have no material instance", instance_manager.frame, instance_manager.records.len());
        }
    }
    if debug && unset > 0 {
        bevy_log::info!("MESHLET_DEBUG: frame {}: {unset} cells without a material id ({no_instance} have no material instance, {no_id} a material without an id)", instance_manager.frame);
    }
}

/// A GPU array that persists across frames, written in ranges.
pub struct PersistentArray<T> {
    label: &'static str,
    data: Vec<T>,
    buffer: Option<Buffer>,
    /// Element ranges written since the last upload.
    dirty: Vec<Range<u32>>,
    /// Bytes between elements on the GPU.
    stride: u64,
}

impl<T: ShaderType + ShaderSize + WriteInto + Clone> PersistentArray<T> {
    fn new(label: &'static str) -> Self {
        Self {
            label,
            data: Vec::new(),
            buffer: None,
            dirty: Vec::new(),
            stride: 0,
        }
    }

    /// Replaces the elements from `start` on, growing the array when needed.
    fn write(&mut self, start: u32, values: Vec<T>) {
        let Some(first) = values.first() else {
            return;
        };
        if self.stride == 0 {
            self.stride = (encode(&[first.clone(), first.clone(), first.clone()]).len()
                - encode(core::slice::from_ref(first)).len()) as u64
                / 2;
        }
        let start_index = start as usize;
        let end = start_index + values.len();
        if self.data.len() < end {
            self.data.resize(end, first.clone());
        }
        self.data[start_index..end].clone_from_slice(&values);
        self.dirty.push(start..end as u32);
    }

    pub fn binding(&self) -> Option<bevy_render::render_resource::BindingResource<'_>> {
        self.buffer
            .as_ref()
            .map(|buffer| buffer.as_entire_binding())
    }

    /// Uploads the written ranges, or everything when the buffer has to grow to hold
    /// `capacity` elements.
    fn upload(
        &mut self,
        capacity: usize,
        render_device: &RenderDevice,
        render_queue: &RenderQueue,
    ) {
        if self.data.is_empty() {
            return;
        }
        let needed = self.stride * capacity.max(self.data.len()) as u64;
        if self
            .buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size() < needed)
        {
            self.buffer = Some(render_device.create_buffer(&BufferDescriptor {
                label: Some(self.label),
                size: needed,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.dirty.clear();
            self.dirty.push(0..self.data.len() as u32);
        }
        if self.dirty.is_empty() {
            return;
        }

        // Merge touching ranges into as few writes as possible
        self.dirty.sort_unstable_by_key(|range| range.start);
        let mut merged: Vec<Range<u32>> = Vec::new();
        for range in self.dirty.drain(..) {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
        }

        let buffer = self.buffer.as_ref().unwrap();
        // Encode in pieces so a large first upload needs no second copy of everything
        const PIECE: u32 = 1 << 16;
        for range in merged {
            let mut start = range.start;
            while start < range.end {
                let end = range.end.min(start + PIECE);
                let bytes = encode(&self.data[start as usize..end as usize]);
                let len = ((end - start) as u64 * self.stride) as usize;
                render_queue.write_buffer(buffer, start as u64 * self.stride, &bytes[..len]);
                start = end;
            }
        }
    }
}

/// Lays out elements the way a WGSL storage array holds them.
fn encode<T: ShaderType + ShaderSize + WriteInto>(values: &[T]) -> Vec<u8> {
    let mut buffer = EncaseStorageBuffer::new(Vec::new());
    buffer
        .write(values)
        .expect("encoding meshlet instance data");
    buffer.into_inner()
}
