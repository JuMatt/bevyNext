//! The island's props: rocks, driftwood, shells and low plants along the rivers and on the
//! beaches, as cells of meshlet instances streamed around the camera like the trees.
//!
//! The pieces are photogrammetry from Poly Haven (CC0), converted by
//! `docs/trade_wind/props_kit.py` into `assets/trade_wind/props/<piece>.mesh` and three maps per
//! set (`<set>_diff.png`, `_nor.png`, `_arm.png`). Plants' leaves are cut out of their cards
//! into real geometry there: the cluster renderer draws no alpha cut-outs.
//!
//! No pop-in: a piece is planted from the distance where it is about two pixels tall (three
//! tiers by size, each with its own cells and reach), against ground of its own colour.
//!
//! `PROPS=0` switches the layer off; `PROPS_LOG=1` logs what each tier holds.

use super::origin::MapOrigin;
use super::tahiti::{Dem, Island, TreeBake, TreeBakeExtension, TreeMaterial};
use bevy::{
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    pbr::experimental::meshlet::{
        MeshletBuildSettings, MeshletCell, MeshletMesh, MeshletMesh3d, MeshletTwoSided, MeshletWindSway,
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    },
    platform::collections::HashMap,
    prelude::*,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::PathBuf,
    sync::Arc,
};

/// What a piece is, for the planting rules.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    /// A mossy boulder, 1 to 3 m.
    Boulder,
    /// A small scan of dark rock, scaled up into boulders and down into cobbles.
    Rock,
    /// A plate of beach rubble, 4.6 m across.
    Rubble,
    Log,
    Branch,
    Shell,
    Fern,
    Broadleaf,
}

/// (piece, texture set, class)
const PIECES: &[(&str, &str, Class)] = &[
    ("moss_rock_01", "moss_rocks_1", Class::Boulder),
    ("moss_rock_02", "moss_rocks_1", Class::Boulder),
    ("moss_rock_03", "moss_rocks_1", Class::Boulder),
    ("moss_rock_04", "moss_rocks_1", Class::Boulder),
    ("moss_rock_05", "moss_rocks_1", Class::Boulder),
    ("moss_rock_06", "moss_rocks_1", Class::Boulder),
    ("moss_rock_07", "moss_rocks_2", Class::Boulder),
    ("moss_rock_08", "moss_rocks_2", Class::Boulder),
    ("moss_rock_09", "moss_rocks_2", Class::Boulder),
    ("moss_rock_10", "moss_rocks_2", Class::Boulder),
    ("moss_rock_11", "moss_rocks_2", Class::Boulder),
    ("moss_rock_12", "moss_rocks_2", Class::Boulder),
    ("moss_rock_13", "moss_rocks_2", Class::Boulder),
    ("rock_07", "rock_07", Class::Rock),
    ("rock_09", "rock_09", Class::Rock),
    ("stone_01", "stone_01", Class::Rock),
    ("sand_rocks", "sand_rocks", Class::Rubble),
    ("driftwood_trunk", "driftwood", Class::Log),
    ("branch_a", "branches", Class::Branch),
    ("branch_b", "branches", Class::Branch),
    ("branch_c", "branches", Class::Branch),
    ("shell", "shell", Class::Shell),
    ("fern_a", "fern", Class::Fern),
    ("fern_b", "fern", Class::Fern),
    ("fern_c", "fern", Class::Fern),
    ("fern_d", "fern", Class::Fern),
    ("anthurium_a", "anthurium", Class::Broadleaf),
    ("anthurium_b", "anthurium", Class::Broadleaf),
    ("anthurium_c", "anthurium", Class::Broadleaf),
    ("anthurium_d", "anthurium", Class::Broadleaf),
    ("calathea_a", "calathea", Class::Broadleaf),
    ("calathea_b", "calathea", Class::Broadleaf),
    ("calathea_c", "calathea", Class::Broadleaf),
];

/// A tier of props: pieces of one size, in cells of `cell` metres out to `reach` metres.
#[derive(Clone, Copy)]
struct Tier {
    cell: f32,
    reach: f32,
    /// Metres between the points tried.
    spacing: f32,
    shadows: bool,
}

/// Boulders, logs and rubble; low plants; cobbles, branches and shells.
// (reach: where a piece of the tier's size is about two pixels tall at 720p; 30 % further
// since the user asked for the vegetation to reach further, 10 December)
const TIERS: [Tier; 3] = [
    Tier { cell: 128.0, reach: 1040.0, spacing: 3.0, shadows: true },
    Tier { cell: 64.0, reach: 390.0, spacing: 0.9, shadows: true },
    Tier { cell: 32.0, reach: 182.0, spacing: 0.7, shadows: false },
];

/// A piece ready to plant.
#[derive(Clone)]
struct Piece {
    mesh: Handle<MeshletMesh>,
    set: usize,
    class: Class,
    /// Its size in metres as modelled.
    size: Vec3,
}

/// A boulder or a log as something to bump into: an upright dome, about.
#[derive(Clone, Copy)]
pub struct Solid {
    /// The middle of its foot (map coordinates).
    pub at: Vec3,
    pub radius: f32,
    pub height: f32,
}

impl Kit {
    /// What lies within `reach` metres of a point of the map, and is more than a stone.
    pub fn solids_about(&self, p: Vec2, reach: f32) -> impl Iterator<Item = &Solid> {
        let cell = TIERS[0].cell;
        let (a, b) = (((p - reach - 4.0) / cell).floor().as_ivec2(), ((p + reach + 4.0) / cell).floor().as_ivec2());
        (a.y..=b.y)
            .flat_map(move |z| (a.x..=b.x).map(move |x| (x, z)))
            .filter_map(|key| self.solid.get(&key))
            .flatten()
            .filter(move |solid| solid.at.xz().distance(p) < reach + solid.radius)
    }
}

/// What the planting threads know of a piece.
#[derive(Clone, Copy)]
struct PieceInfo {
    class: Class,
    size: Vec3,
}

#[derive(Resource)]
pub struct Kit {
    pieces: Vec<Piece>,
    info: Arc<Vec<PieceInfo>>,
    /// Each set's plain material, and its material with the island's lighting bake (made once
    /// the bake exists).
    sets: Vec<(Handle<StandardMaterial>, bool, f32)>,
    baked: Vec<Handle<TreeMaterial>>,
    cells: [HashMap<(i32, i32), Vec<Entity>>; 3],
    pending: [HashMap<(i32, i32), Task<Vec<Vec<Transform>>>>; 3],
    /// The boulders and logs of the first tier's cells, for who walks among them.
    solid: HashMap<(i32, i32), Vec<Solid>>,
    /// The story's own rocks ([`PLACED`]), and each set's material wet.
    placed: Vec<Entity>,
    wet: Vec<Option<Handle<TreeMaterial>>>,
}

/// The kit being read and baked on background threads.
#[derive(Resource)]
pub struct KitLoading {
    meshes: Vec<Option<Task<(MeshletMesh, Vec3)>>>,
    done: Vec<Option<(MeshletMesh, Vec3)>>,
    textures: Vec<Option<Task<[Image; 3]>>>,
    images: Vec<Option<[Image; 3]>>,
    sets: Vec<&'static str>,
}

fn root() -> PathBuf {
    PathBuf::from(std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into())).join("assets/trade_wind")
}

/// Reads a `.mesh` written by `props_kit.py`: the mesh and its size.
fn read_mesh(path: &std::path::Path) -> Option<(Mesh, Vec3, u64)> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 12 || &bytes[..4] != b"TWPM" {
        return None;
    }
    let count = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let (vertices, indices) = (count(4), count(8));
    if bytes.len() < 12 + vertices * 32 + indices * 4 {
        return None;
    }
    let float = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (mut positions, mut normals, mut uvs) = (Vec::with_capacity(vertices), Vec::with_capacity(vertices), Vec::with_capacity(vertices));
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for v in 0..vertices {
        let at = 12 + v * 32;
        let p = [float(at), float(at + 4), float(at + 8)];
        lo = lo.min(Vec3::from(p));
        hi = hi.max(Vec3::from(p));
        positions.push(p);
        normals.push([float(at + 12), float(at + 16), float(at + 20)]);
        uvs.push([float(at + 24), float(at + 28)]);
    }
    let start = 12 + vertices * 32;
    let indices: Vec<u32> = (0..indices).map(|i| count(start + i * 4) as u32).collect();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices));
    Some((mesh, hi - lo, bytes.len() as u64))
}

/// Starts reading the kit, if the island has one (`assets/trade_wind/props`).
pub fn load_kit(mut commands: Commands) {
    if super::env_or("PROPS", 1u8) == 0 || !root().join("props/moss_rock_01.mesh").exists() {
        return;
    }
    let pool = AsyncComputeTaskPool::get();
    let meshes = PIECES
        .iter()
        .map(|&(name, _, class)| {
            Some(pool.spawn(async move {
                let path = root().join(format!("props/{name}.mesh"));
                let (mesh, size, bytes) = read_mesh(&path).unwrap_or_else(|| panic!("could not read {}", path.display()));
                // (the cache is named after the source's size: a new conversion bakes again)
                // (what is thin goes where it is too small to see: kept, a branch twenty metres off was
                // a few loose triangles)
                let thin = matches!(class, Class::Branch | Class::Log);
                let cache = root().join(format!("cache/prop_{name}_{bytes}{}.meshlet", if thin { "_thin" } else { "" }));
                if let Some(baked) = File::open(&cache).ok().and_then(|f| MeshletMesh::read_from(&mut BufReader::new(f)).ok()) {
                    return (baked, size);
                }
                let settings = MeshletBuildSettings { two_sided: false, drop_small_pieces: thin, ..default() };
                let baked = MeshletMesh::from_mesh_with(&mesh, MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR, settings)
                    .unwrap_or_else(|e| panic!("{name} does not convert to a meshlet mesh: {e:?}"));
                if let Ok(file) = File::create(&cache) {
                    let _ = baked.write_to(&mut BufWriter::new(file));
                }
                (baked, size)
            }))
        })
        .collect::<Vec<_>>();
    let mut sets: Vec<&'static str> = Vec::new();
    for &(_, set, _) in PIECES {
        if !sets.contains(&set) {
            sets.push(set);
        }
    }
    let textures = sets
        .iter()
        .map(|&set| {
            Some(pool.spawn(async move {
                [("diff", true), ("nor", false), ("arm", false)]
                    .map(|(map, srgb)| super::texture_with_mips(&format!("trade_wind/props/{set}_{map}.png"), srgb))
            }))
        })
        .collect::<Vec<_>>();
    commands.insert_resource(KitLoading {
        done: vec![None; meshes.len()],
        images: (0..textures.len()).map(|_| None).collect(),
        meshes,
        textures,
        sets,
    });
}

/// Collects the kit as its pieces finish, and makes the [`Kit`] when all have.
pub fn finish_kit(
    mut commands: Commands,
    loading: Option<ResMut<KitLoading>>,
    mut meshlets: ResMut<Assets<MeshletMesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(mut loading) = loading else {
        return;
    };
    let loading = &mut *loading;
    for (slot, done) in loading.meshes.iter_mut().zip(&mut loading.done) {
        if let Some(task) = slot
            && let Some(result) = block_on(future::poll_once(task))
        {
            *done = Some(result);
            *slot = None;
        }
    }
    for (slot, done) in loading.textures.iter_mut().zip(&mut loading.images) {
        if let Some(task) = slot
            && let Some(result) = block_on(future::poll_once(task))
        {
            *done = Some(result);
            *slot = None;
        }
    }
    if loading.done.iter().any(Option::is_none) || loading.images.iter().any(Option::is_none) {
        return;
    }
    let sets: Vec<(Handle<StandardMaterial>, bool, f32)> = loading
        .sets
        .iter()
        .zip(loading.images.iter_mut())
        .map(|(&set, maps)| {
            let [diff, nor, arm] = maps.take().unwrap();
            let plant = matches!(set, "fern" | "anthurium" | "calathea");
            let arm = images.add(arm);
            // The scans as photographed, a little darker under the forest's light. (A
            // procedural moss and a recolouring to basalt in the shader were tried and
            // dropped: they flattened what makes a scan look real. The river's rocks are the
            // mossy scans, moss and all; the bare ones are the beaches'.)
            let tint = match set {
                "moss_rocks_1" | "moss_rocks_2" => Color::srgb(0.82, 0.84, 0.8),
                "rock_07" | "stone_01" => Color::srgb(0.5, 0.5, 0.53),
                "rock_09" | "sand_rocks" => Color::srgb(0.7, 0.7, 0.72),
                "fern" | "anthurium" | "calathea" => Color::srgb(0.8, 0.86, 0.72),
                "driftwood" | "branches" => Color::srgb(0.7, 0.68, 0.64),
                _ => Color::WHITE,
            };
            let material = materials.add(StandardMaterial {
                base_color: tint,
                base_color_texture: Some(images.add(diff)),
                normal_map_texture: Some(images.add(nor)),
                metallic_roughness_texture: Some(arm.clone()),
                occlusion_texture: Some(arm),
                perceptual_roughness: 1.0,
                metallic: 1.0,
                reflectance: if plant { 0.3 } else { 0.25 },
                diffuse_transmission: if plant { 0.25 } else { 0.0 },
                ..default()
            });
            let moss = if matches!(set, "moss_rocks_1" | "moss_rocks_2" | "rock_07" | "rock_09" | "stone_01" | "sand_rocks") { 1.0 } else { 0.0 };
            (material, plant, moss)
        })
        .collect();
    let pieces: Vec<Piece> = PIECES
        .iter()
        .zip(loading.done.iter_mut())
        .map(|(&(_, set, class), done)| {
            let (mesh, size) = done.take().unwrap();
            Piece { mesh: meshlets.add(mesh), set: loading.sets.iter().position(|s| *s == set).unwrap(), class, size }
        })
        .collect();
    info!("Props: {} pieces in {} sets ready.", pieces.len(), sets.len());
    let info = Arc::new(pieces.iter().map(|p| PieceInfo { class: p.class, size: p.size }).collect());
    commands.insert_resource(Kit { pieces, info, sets, baked: Vec::new(), cells: default(), pending: default(), solid: default(), placed: Vec::new(), wet: Vec::new() });
    commands.remove_resource::<KitLoading>();
}

fn hash(a: i32, b: i32, k: u32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ k.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// Smooth noise in 0..1 with features `scale` metres across.
fn noise(x: f32, z: f32, scale: f32, k: u32) -> f32 {
    let (u, v) = (x / scale, z / scale);
    let (i, j) = (u.floor(), v.floor());
    let (fu, fv) = (u - i, v - j);
    let (su, sv) = (fu * fu * (3.0 - 2.0 * fu), fv * fv * (3.0 - 2.0 * fv));
    let (i, j) = (i as i32, j as i32);
    let a = hash(i, j, k) + (hash(i + 1, j, k) - hash(i, j, k)) * su;
    let b = hash(i, j + 1, k) + (hash(i + 1, j + 1, k) - hash(i, j + 1, k)) * su;
    a + (b - a) * sv
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Places kept clear of props (map x, z, and a radius): the journey's perches on the ground,
/// so the bird is not perched inside a fern and the camera does not look at it through one.
/// Changing it plants the cells about the changed places again (`KEEP_CLEAR_CHANGED`).
pub static KEEP_CLEAR: std::sync::Mutex<Vec<Vec3>> = std::sync::Mutex::new(Vec::new());
pub static KEEP_CLEAR_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How a placed piece looks: as scanned; wet and black, as the shore's rocks are; or out in the wind,
/// its moss in cushions with bare rock and lichen between.
#[derive(Clone, Copy, PartialEq)]
pub enum Coat {
    Scanned,
    Wet,
    Weathered,
}

/// A rock or a plant put somewhere on purpose: which piece, where (map coordinates), and its coat.
#[derive(Clone, Copy)]
pub struct Placed {
    pub piece: &'static str,
    pub at: Transform,
    pub coat: Coat,
}

/// The rocks the story has placed (the ledge she lands on out of the storm, the mountain's top).
static PLACED: std::sync::Mutex<Vec<Placed>> = std::sync::Mutex::new(Vec::new());
static PLACED_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn place(rocks: Vec<Placed>) {
    if let Ok(mut placed) = PLACED.lock() {
        *placed = rocks;
    }
    PLACED_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The best place to stand on `rocks` within `reach` metres of `about`: high, fairly level, and
/// towards `towards` rather than away from it. None if there is nothing there.
pub fn stand_on(rocks: &[Placed], about: Vec2, reach: f32, towards: Vec2) -> Option<Vec3> {
    const CELL: f32 = 0.08;
    let n = (reach / CELL) as i32;
    let side = (2 * n + 1) as usize;
    let mut tops = vec![f32::MIN; side * side];
    for rock in rocks {
        let Some((mesh, size, _)) = read_mesh(&root().join(format!("props/{}.mesh", rock.piece))) else { continue };
        if rock.at.translation.xz().distance(about) > reach + size.length() * rock.at.scale.max_element() {
            continue;
        }
        let Some(positions) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()) else { continue };
        let points: Vec<Vec3> = positions.iter().map(|q| rock.at.transform_point(Vec3::from(*q))).collect();
        let Some(Indices::U32(indices)) = mesh.indices() else { continue };
        for tri in indices.chunks_exact(3) {
            let [a, b, c] = [points[tri[0] as usize], points[tri[1] as usize], points[tri[2] as usize]];
            let q = [a, b, c].map(|v| (v.xz() - about) / CELL);
            let (lo, hi) = (q[0].min(q[1]).min(q[2]).ceil().as_ivec2(), q[0].max(q[1]).max(q[2]).floor().as_ivec2());
            let det = (q[1] - q[0]).perp_dot(q[2] - q[0]);
            if det.abs() < 1e-9 {
                continue;
            }
            for j in lo.y.max(-n)..=hi.y.min(n) {
                for i in lo.x.max(-n)..=hi.x.min(n) {
                    let p = Vec2::new(i as f32, j as f32) - q[0];
                    let (v, w) = (p.perp_dot(q[2] - q[0]) / det, (q[1] - q[0]).perp_dot(p) / det);
                    if v >= 0.0 && w >= 0.0 && v + w <= 1.0 {
                        let slot = (j + n) as usize * side + (i + n) as usize;
                        tops[slot] = tops[slot].max(a.y + (b.y - a.y) * v + (c.y - a.y) * w);
                    }
                }
            }
        }
    }
    let mut best: Option<(f32, Vec3)> = None;
    for j in 2..side - 2 {
        for i in 2..side - 2 {
            let h = tops[j * side + i];
            let off = Vec2::new(i as f32 - n as f32, j as f32 - n as f32) * CELL;
            if h == f32::MIN || off.length() > reach {
                continue;
            }
            let (mut low, mut high) = (h, h);
            for (di, dj) in [(-2i32, 0i32), (2, 0), (0, -2), (0, 2), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let g = tops[(j as i32 + dj) as usize * side + (i as i32 + di) as usize];
                (low, high) = (low.min(g), high.max(g));
            }
            let score = h - 2.5 * (high - low) + 0.22 * off.dot(towards);
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, Vec3::new(about.x + off.x, h, about.y + off.y)));
            }
        }
    }
    best.map(|b| b.1)
}

/// Plants cell `key` of tier `tier`: each piece's instances, in map coordinates.
fn plant(dem: &Dem, pieces: &[PieceInfo], tier: usize, key: (i32, i32)) -> Vec<Vec<Transform>> {
    let t = TIERS[tier];
    let clear: Vec<Vec3> = KEEP_CLEAR.lock().map(|c| c.clone()).unwrap_or_default();
    let mut out = vec![Vec::new(); pieces.len()];
    let of = |class: Class| -> Vec<usize> { (0..pieces.len()).filter(|&k| pieces[k].class == class).collect() };
    let (boulders, rocks, rubble, logs, branches, shells, ferns, broadleaves) = (
        of(Class::Boulder),
        of(Class::Rock),
        of(Class::Rubble),
        of(Class::Log),
        of(Class::Branch),
        of(Class::Shell),
        of(Class::Fern),
        of(Class::Broadleaf),
    );
    let origin = Vec2::new(key.0 as f32, key.1 as f32) * t.cell;
    // Where anything can stand, at 8 m: by a river, or on the shore. Most cells have neither.
    const COARSE: f32 = 8.0;
    let side = (t.cell / COARSE) as i32;
    let per = (COARSE / t.spacing).ceil() as i32;
    let area = (COARSE / per as f32).powi(2);
    for cj in 0..side {
        for ci in 0..side {
            let c = origin + (Vec2::new(ci as f32, cj as f32) + 0.5) * COARSE;
            let by_river = dem.rivers.nearest(c.x, c.y).is_some_and(|(d, _, half, _)| d - half < 60.0);
            let shore = dem.model(c.x, c.y) > -4.0 && dem.sand(c.x, c.y) > 0.02 && dem.inland_distance(c.x, c.y) < 70.0;
            // (the summits, and the open scrub of every crest and wall)
            let on_summit = dem.summit(c.x, c.y) > 0.05 || dem.scrub(c.x, c.y) > 0.05;
            if !by_river && !shore && !on_summit {
                continue;
            }
            for pj in 0..per {
                for pi in 0..per {
                    let (gi, gj) = (
                        ((origin.x / COARSE) as i32 + ci) * per + pi,
                        ((origin.y / COARSE) as i32 + cj) * per + pj,
                    );
                    let seed = tier as u32 * 16;
                    let h = |k: u32| hash(gi, gj, seed + k);
                    let p = origin
                        + Vec2::new(ci as f32, cj as f32) * COARSE
                        + (Vec2::new(pi as f32, pj as f32) + Vec2::new(h(0), h(1))) * (COARSE / per as f32);
                    let (x, z) = (p.x, p.y);
                    if clear.iter().any(|c| (x - c.x).powi(2) + (z - c.y).powi(2) < c.z * c.z) {
                        continue;
                    }
                    let chance = h(2);
                    // (the cheapest tests first: most points are turned down by them)
                    let river = dem.rivers.nearest(x, z).map(|(d, level, half, _)| (d - half, level, half));
                    let edge = river.map_or(f32::MAX, |r| r.0);
                    let sand = if shore { dem.sand(x, z) } else { 0.0 };
                    let summit = if on_summit { dem.summit(x, z).max(dem.scrub(x, z)) } else { 0.0 };
                    if edge > 52.0 && sand < 0.05 && summit < 0.05 {
                        continue;
                    }
                    // What stands here, if anything: (piece, height wanted in metres, share sunk)
                    let mut choice: Option<(usize, f32, f32)> = None;
                    let pick = |group: &[usize], u: f32| group[((u * group.len() as f32) as usize).min(group.len() - 1)];
                    let rocky_shore = noise(x, z, 110.0, 7) > 0.6;
                    match tier {
                        0 => {
                            // Boulders in and beside rivers, most in the small steep ones
                            if let Some((edge, _, half)) = river
                                && edge < 5.0
                            {
                                let density = 0.03 + (0.004 - 0.03) * smoothstep(2.0, 10.0, half);
                                let mid = if edge < -half * 0.4 && half > 4.0 { 0.4 } else { 1.0 };
                                if chance < density * mid * area {
                                    choice = Some((pick(&boulders, h(4)), 0.45 + 1.1 * h(5) * h(5), 0.3));
                                } else if chance > 1.0 - 0.0012 * area && edge < 2.0 {
                                    choice = Some((pick(&logs, h(4)), 0.0, 0.25));
                                }
                            }
                            // (no rocks or rubble on the beaches: the scans that fit a river
                            // bed looked dumped on sand)
                            if choice.is_none() && sand > 0.6 && chance > 1.0 - 0.0006 * area {
                                choice = Some((pick(&logs, h(4)), 0.0, 0.3));
                            }
                        }
                        1 => {
                            // Low plants: thick on the banks, thinning over 50 m into the
                            // jungle's floor, in clumps; small at the water, the broad-leaved
                            // ones waist-high further in, under the trees
                            // (in a glade only at the water's edge: its ground is grass)
                            if (0.25..50.0).contains(&edge) && sand < 0.4 && (edge < 4.0 || dem.glade(x, z) > 0.5) {
                                let clump = 0.3 + 1.4 * smoothstep(0.3, 0.75, noise(x, z, 7.0, 3));
                                let inland = smoothstep(4.0, 20.0, edge);
                                let density = (1.1 * (1.0 - smoothstep(3.0, 16.0, edge)) + 0.3 * (1.0 - smoothstep(30.0, 50.0, edge))) * clump;
                                if chance < density * area {
                                    choice = Some(if h(3) < 0.55 - 0.15 * inland {
                                        (pick(&ferns, h(4)), 0.5 + 0.7 * h(5) + 0.5 * inland * h(13), 0.03)
                                    } else {
                                        (pick(&broadleaves, h(4)), 0.45 + 0.8 * h(5) + 0.9 * inland * h(13), 0.03)
                                    });
                                }
                            }
                        }
                        _ => {
                            // Cobbles along the water's edge and on gravel bars; branches on
                            // the banks; cobbles, branches and shells on the beaches
                            let bar = if edge < 8.0 { dem.rivers.sediment(x, z) } else { 0.0 };
                            if edge.abs() < 2.5 || bar > 0.3 {
                                if chance < 0.55 * area {
                                    choice = Some((pick(&boulders, h(4)), 0.1 + 0.32 * h(5) * h(5), 0.35));
                                } else if chance > 1.0 - 0.02 * area {
                                    choice = Some((pick(&branches, h(4)), 0.0, 0.2));
                                }
                            } else if sand > 0.6 {
                                if chance > 1.0 - 0.012 * area {
                                    choice = Some((pick(&branches, h(4)), 0.0, 0.25));
                                } else if chance > 1.0 - 0.03 * area {
                                    choice = Some((pick(&shells, h(4)), 0.0, 0.3));
                                }
                            }
                        }
                    }
                    // The high crests, above the trees: boulders and outcrops of mossy basalt,
                    // ferns between them, stones underfoot
                    if choice.is_none() && summit > 0.05 {
                        let clump = 0.4 + 1.2 * smoothstep(0.35, 0.7, noise(x, z, 9.0, 5));
                        match tier {
                            0 => {
                                // (fewer than at first: over the carpet, each a dark dot)
                                // (and none on the steep faces, where nothing would lie)
                                if chance < 0.02 * summit * clump * clump * area && dem.slope(x, z) < 0.8 {
                                    choice = Some((pick(&boulders, h(4)), 0.5 + 2.6 * h(5) * h(5) * h(5), 0.3));
                                }
                            }
                            1 => {
                                if chance < 0.55 * summit * clump * area {
                                    choice = Some((pick(&ferns, h(4)), 0.35 + 0.6 * h(5), 0.03));
                                }
                            }
                            _ => {
                                if chance < 0.12 * summit * area {
                                    choice = Some((pick(&boulders, h(4)), 0.08 + 0.3 * h(5) * h(5), 0.35));
                                }
                            }
                        }
                    }
                    let Some((piece, height, sunk)) = choice else {
                        continue;
                    };
                    let ground = dem.ground(x, z);
                    let class = pieces[piece].class;
                    // Not out at sea, and plants not in the water; things of the beach above
                    // the swash
                    if ground < -0.5 {
                        continue;
                    }
                    if let Some((edge, level, _)) = river
                        && matches!(class, Class::Fern | Class::Broadleaf)
                        && (ground < level + 0.05 || edge < 0.0)
                    {
                        continue;
                    }
                    if edge > 52.0 && matches!(class, Class::Log | Class::Branch | Class::Shell) && !(0.25..2.2).contains(&ground) {
                        continue;
                    }
                    let size = pieces[piece].size;
                    // (the slope of the ground as drawn, not the model's: the crests' walls are
                    // steeper than the model has them. A rock on a slope is sunk by it, or its
                    // downhill side stood out from the face like a shelf; none on the steepest)
                    let mut sunk = sunk;
                    if matches!(class, Class::Boulder | Class::Rock) {
                        let d = 1.5;
                        let drawn = Vec2::new(dem.ground(x + d, z) - dem.ground(x - d, z), dem.ground(x, z + d) - dem.ground(x, z - d)).length() / (2.0 * d);
                        if drawn > 1.2 {
                            continue;
                        }
                        sunk += 0.45 * drawn;
                    }
                    let scale = if height > 0.0 { height / size.y.max(0.01) } else { 0.8 + 0.5 * h(6) };
                    // Rocks lie as they fell: any heading, a little tilted, wider or flatter
                    let (tilt, squash) = match class {
                        Class::Boulder | Class::Rock => (0.25, Vec3::new(0.85 + 0.4 * h(9), 0.8 + 0.4 * h(10), 0.85 + 0.4 * h(11))),
                        Class::Log | Class::Branch => (0.08, Vec3::ONE),
                        Class::Rubble | Class::Shell => (0.03, Vec3::ONE),
                        Class::Fern | Class::Broadleaf => (0.1, Vec3::new(1.0, 0.85 + 0.3 * h(9), 1.0)),
                    };
                    let rotation = Quat::from_rotation_y(h(7) * std::f32::consts::TAU)
                        * Quat::from_rotation_x((h(8) - 0.5) * 2.0 * tilt)
                        * Quat::from_rotation_z((h(12) - 0.5) * 2.0 * tilt);
                    out[piece].push(
                        Transform::from_xyz(x, ground - size.y * scale * sunk, z)
                            .with_rotation(rotation)
                            .with_scale(squash * scale),
                    );
                }
            }
        }
    }
    out
}

/// Cells planted at once on background threads, per tier.
const PLANTING_AT_ONCE: usize = 24;

/// Keeps each tier's cells within its reach of the camera.
pub fn stream_props(
    mut commands: Commands,
    kit: Option<ResMut<Kit>>,
    island: Option<Res<Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    tree_bake: Option<Res<TreeBake>>,
    standard: Res<Assets<StandardMaterial>>,
    mut tree_materials: ResMut<Assets<TreeMaterial>>,
    origin: Res<MapOrigin>,
    time: Res<Time<Real>>,
    mut next_log: Local<f32>,
) {
    let (Some(mut kit), Some(island), Some(camera), Some(tree_bake)) = (kit, island, cameras.iter().next(), tree_bake) else {
        return;
    };
    let kit = &mut *kit;
    if kit.baked.is_empty() {
        // (the trees' material: the mountains' baked shadows and the canopy's shade fall on
        // the props as on everything else)
        kit.baked = kit
            .sets
            .iter()
            .map(|(material, _, moss)| {
                tree_materials.add(TreeMaterial {
                    base: standard.get(material).cloned().unwrap_or_default(),
                    extension: TreeBakeExtension {
                        bake: tree_bake.bake.clone(),
                        bake_grid: tree_bake.grid,
                        bounce: tree_bake.bounce.clone(),
                        crown: Vec4::ZERO,
                        flags: Vec4::new(0.0, *moss, 1.0, 0.0),
                        relief_near: crate::relief::map(0),
                        relief_far: crate::relief::map(1),
                        tile_albedo: (*moss > 0.0).then(|| tree_bake.rock[0].clone()),
                        tile_normal: (*moss > 0.0).then(|| tree_bake.rock[1].clone()),
                        cloud_shades: crate::cumulus::SHADE_MAP,
                        canopy_shades: crate::canopy_shade::SHADE_MAP,
                        voxel_ground: crate::voxel_light::GROUND,
                        voxel_sunlit: crate::voxel_light::SUNLIT,
                        voxel_sky: crate::voxel_light::SKY,
                        form_a: None,
                        form_b: None,
                        form_sizes: [Vec4::ONE; super::tahiti::GROWN.len()],
                    },
                })
            })
            .collect();
    }
    if PLACED_CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        for entity in kit.placed.drain(..) {
            commands.entity(entity).despawn();
        }
        kit.wet.resize(kit.sets.len() * 2, None);
        let placed = PLACED.lock().map(|p| p.clone()).unwrap_or_default();
        // (one entity for all of a piece in one coat)
        let mut groups: Vec<(&'static str, Coat, Vec<Transform>)> = Vec::new();
        for p in placed {
            match groups.iter_mut().find(|g| g.0 == p.piece && g.1 == p.coat) {
                Some(g) => g.2.push(p.at),
                None => groups.push((p.piece, p.coat, vec![p.at])),
            }
        }
        for (piece, coat, at) in groups {
            let Some(k) = PIECES.iter().position(|p| p.0 == piece) else { continue };
            let set = kit.pieces[k].set;
            let plain = kit.baked[set].clone();
            let slot = match coat {
                Coat::Scanned => None,
                Coat::Wet => Some(set * 2),
                Coat::Weathered => Some(set * 2 + 1),
            };
            let material = match slot {
                None => plain,
                Some(slot) => kit.wet[slot]
                    .get_or_insert_with(|| {
                        let mut own = tree_materials.get(&plain).cloned().unwrap();
                        if coat == Coat::Wet {
                            own.base.base_color = Color::srgb(0.30, 0.31, 0.33);
                            own.base.perceptual_roughness = 0.6;
                            own.base.reflectance = 0.5;
                            own.extension.flags.y = 2.0;
                        } else {
                            own.extension.flags.y = 3.0;
                        }
                        tree_materials.add(own)
                    })
                    .clone(),
            };
            let cell = (ChildOf(origin.root), MeshletMesh3d(kit.pieces[k].mesh.clone()), MeshMaterial3d(material), MeshletCell::new(at));
            kit.placed.push(commands.spawn(cell).id());
        }
    }
    let eye3 = origin.map(camera.translation());
    let eye = eye3.xz();
    let pool = AsyncComputeTaskPool::get();
    // (places newly kept clear: the cells about them are planted again)
    if KEEP_CLEAR_CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        let clear: Vec<Vec3> = KEEP_CLEAR.lock().map(|c| c.clone()).unwrap_or_default();
        for (tier, t) in TIERS.iter().enumerate() {
            let near = |key: &(i32, i32)| {
                let lo = Vec2::new(key.0 as f32, key.1 as f32) * t.cell;
                clear.iter().any(|c| c.xy().clamp(lo, lo + Vec2::splat(t.cell)).distance(c.xy()) <= c.z)
            };
            kit.cells[tier].retain(|key, entities| {
                if !near(key) {
                    return true;
                }
                for &entity in entities.iter() {
                    commands.entity(entity).despawn();
                }
                false
            });
            kit.pending[tier].retain(|key, _| !near(key));
        }
    }
    for (tier, t) in TIERS.iter().enumerate() {
        let distance = |key: (i32, i32)| {
            let lo = Vec2::new(key.0 as f32, key.1 as f32) * t.cell;
            eye.clamp(lo, lo + Vec2::splat(t.cell)).distance(eye)
        };
        kit.cells[tier].retain(|key, entities| {
            if distance(*key) <= t.reach + t.cell {
                return true;
            }
            for &entity in entities.iter() {
                commands.entity(entity).despawn();
            }
            false
        });
        kit.pending[tier].retain(|key, _| distance(*key) <= t.reach);
        if tier == 0 {
            kit.solid.retain(|key, _| distance(*key) <= t.reach + t.cell);
        }
        let mut finished = Vec::new();
        for (&key, task) in kit.pending[tier].iter_mut() {
            if let Some(planted) = block_on(future::poll_once(task)) {
                finished.push((key, planted));
            }
        }
        for (key, planted) in finished {
            kit.pending[tier].remove(&key);
            if tier == 0 {
                let of = |(piece, at): (usize, &Transform)| {
                    let size = kit.pieces[piece].size * at.scale;
                    (size.y > 0.3).then(|| Solid { at: at.translation, radius: (size.x + size.z) * 0.22, height: size.y * 0.92 })
                };
                let solid = planted.iter().enumerate().flat_map(|(piece, all)| all.iter().map(move |at| (piece, at))).filter_map(of).collect();
                kit.solid.insert(key, solid);
            }
            let mut entities = Vec::new();
            for (piece, transforms) in planted.into_iter().enumerate() {
                if transforms.is_empty() {
                    continue;
                }
                let p = &kit.pieces[piece];
                let plant = kit.sets[p.set].1;
                let mut entity = commands.spawn((
                    ChildOf(origin.root),
                    MeshletMesh3d(p.mesh.clone()),
                    MeshMaterial3d(kit.baked[p.set].clone()),
                    MeshletCell::new(transforms),
                ));
                if plant {
                    // (leaves from both sides; they move in the wind as the trees' do, far
                    // more for their height)
                    entity.insert((MeshletTwoSided, MeshletWindSway(super::TREE_SWAY * 60.0)));
                }
                if !t.shadows || (tier as u32) >= super::env_or("PROP_SHADOWS", 3u32) {
                    entity.insert(NotShadowCaster);
                }
                entities.push(entity.id());
            }
            kit.cells[tier].insert(key, entities);
        }
        let room = PLANTING_AT_ONCE.saturating_sub(kit.pending[tier].len());
        if room == 0 {
            continue;
        }
        let reach = (t.reach / t.cell).ceil() as i32 + 1;
        let centre = ((eye.x / t.cell).floor() as i32, (eye.y / t.cell).floor() as i32);
        let mut wanted: Vec<((i32, i32), f32)> = (-reach..=reach)
            .flat_map(|di| (-reach..=reach).map(move |dj| (centre.0 + di, centre.1 + dj)))
            .filter(|key| !kit.cells[tier].contains_key(key) && !kit.pending[tier].contains_key(key))
            .map(|key| (key, distance(key)))
            .filter(|(_, d)| *d <= t.reach)
            .collect();
        if wanted.len() > room {
            wanted.select_nth_unstable_by(room, |a, b| a.1.total_cmp(&b.1));
            wanted.truncate(room);
        }
        for (key, _) in wanted {
            let (dem, info) = (island.dem.clone(), kit.info.clone());
            kit.pending[tier].insert(key, pool.spawn(async move { plant(&dem, &info, tier, key) }));
        }
    }
    if std::env::var("PROPS_LOG").is_ok() && time.elapsed_secs() >= *next_log {
        *next_log = time.elapsed_secs() + 3.0;
        let count = |tier: usize| (kit.cells[tier].len(), kit.cells[tier].values().map(Vec::len).sum::<usize>(), kit.pending[tier].len());
        info!("PROPS_LOG: (cells, entities, pending) boulders {:?}, plants {:?}, small {:?}", count(0), count(1), count(2));
    }
}
