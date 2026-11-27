//! The `tahiti` layout: the island of Tahiti at 1:1 from a 30 m elevation model
//! (`assets/trade_wind/tahiti/height.r32`, written by `docs/trade_wind/dem_to_raw.py`).
//!
//! - The world is a local flat plane: x east, z south, y up, metres, origin at the centre of
//!   the elevation grid.
//! - The ground is the elevation model plus procedural detail below its 30 m resolution:
//!   fractal noise stronger on steep ground, gullies, and flattened beaches at sea level.
//! - The terrain is streamed as chunks of 64 x 64 model cells (about 1.9 km), each drawn at the
//!   level of detail its distance asks for, from 7 m quads near the camera to 236 m far away;
//!   meshes are built on background threads and kept while near. Chunk borders have skirts so
//!   neighbouring levels never show gaps. Forest more than about 1.5 km away is drawn as
//!   canopy-coloured bumps on the terrain, like the `valley` layout's far forest.
//! - The model carries no bathymetry, so the sea floor is made up from the distance to the
//!   coast: a lagoon a few metres deep out to a fringing reef 400 to 1,200 m off shore, with
//!   passes where rivers meet the sea, then a steep drop to deep ocean. The ocean shader
//!   (`assets/shaders/trade_wind_ocean.wesl`) colours the water by that depth, breaks foam on
//!   the reef crest and along the shore, and moves its surface with a few wave trains.

use bevy::{
    asset::RenderAssetUsages,
    pbr::{ExtendedMaterial, MaterialExtension},
    image::{ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat},
    shader::ShaderRef,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::{path::PathBuf, sync::Arc};

/// Elevation model cells per chunk side.
const CHUNK: usize = 64;
/// Quads per chunk side at each level of detail, finest first.
const LOD_QUADS: [usize; 6] = [256, 128, 64, 32, 16, 8];
/// Distance in metres up to which each level is used (the last one beyond).
const LOD_DISTANCE: [f32; 5] = [700.0, 1800.0, 4500.0, 10_000.0, 22_000.0];
/// Levels built for every chunk at start, so the whole island always shows.
const ALWAYS_BUILT: usize = 4;
/// Coarsest level of terrain that casts shadows, when [`SHADOW_LOD_ENABLED`]. Off: near
/// terrain in two cascades cost about 10 ms, and the island's relief reads from its normals.
const SHADOW_LOD: usize = 1;
const SHADOW_LOD_ENABLED: bool = false;
/// Height of the forest canopy drawn as terrain bumps, in metres.
const CANOPY_HEIGHT: f32 = 18.0;
/// Coarsest level whose canopy bumps follow single crowns.
const CROWN_DETAIL_LOD: usize = 2;

/// The elevation model and everything derived from it.
pub struct Dem {
    pub width: usize,
    pub height: usize,
    /// Metres per cell east and south.
    pub east: f32,
    pub south: f32,
    data: Vec<f32>,
    /// Distance in metres from each cell to the nearest land cell (0 on land).
    coast: Vec<f32>,
    /// Distance in metres from each land cell to the nearest sea cell (0 at sea).
    inland: Vec<f32>,
}

impl Dem {
    pub fn load() -> Self {
        let root = std::env::var("BEVY_ASSET_ROOT")
            .or_else(|_| std::env::var("CARGO_MANIFEST_DIR"))
            .unwrap_or_else(|_| ".".into());
        let folder = PathBuf::from(root).join("assets/trade_wind/tahiti");
        let meta = std::fs::read_to_string(folder.join("height.json"))
            .expect("assets/trade_wind/tahiti/height.json: run docs/trade_wind/dem_to_raw.py");
        let number = |key: &str| -> f64 {
            let at = meta.find(&format!("\"{key}\"")).expect(key);
            let rest = &meta[at + key.len() + 3..];
            let end = rest.find([',', '\n', '}']).unwrap();
            rest[..end].trim().parse().expect(key)
        };
        let (width, height) = (number("width") as usize, number("height") as usize);
        let bytes = std::fs::read(folder.join("height.r32")).expect("height.r32");
        let data: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        assert_eq!(data.len(), width * height, "height.r32 does not match height.json");
        let (east, south) = (number("metres_east") as f32, number("metres_south") as f32);
        let land: Vec<bool> = data.iter().map(|&h| h > 0.5).collect();
        let coast = distance_field(&land, width, height, east, south);
        let sea: Vec<bool> = land.iter().map(|l| !l).collect();
        let inland = distance_field(&sea, width, height, east, south);
        Self { width, height, east, south, data, coast, inland }
    }

    /// Half the size of the grid in metres (x, z).
    pub fn half_extent(&self) -> Vec2 {
        Vec2::new(self.width as f32 * self.east, self.height as f32 * self.south) * 0.5
    }

    /// Fractional grid coordinates of world `x`, `z`.
    fn grid(&self, x: f32, z: f32) -> Vec2 {
        let half = self.half_extent();
        Vec2::new((x + half.x) / self.east - 0.5, (z + half.y) / self.south - 0.5)
    }

    fn bilinear(&self, field: &[f32], x: f32, z: f32) -> f32 {
        let g = self.grid(x, z);
        let (w, h) = (self.width as i32, self.height as i32);
        let (i, j) = (g.x.floor() as i32, g.y.floor() as i32);
        let (fx, fz) = (g.x - i as f32, g.y - j as f32);
        let at = |i: i32, j: i32| field[(j.clamp(0, h - 1) * w + i.clamp(0, w - 1)) as usize];
        let top = at(i, j) * (1.0 - fx) + at(i + 1, j) * fx;
        let bottom = at(i, j + 1) * (1.0 - fx) + at(i + 1, j + 1) * fx;
        top * (1.0 - fz) + bottom * fz
    }

    /// The elevation model alone, in metres.
    pub fn model(&self, x: f32, z: f32) -> f32 {
        self.bilinear(&self.data, x, z)
    }

    /// Metres to the nearest land, at sea.
    pub fn coast_distance(&self, x: f32, z: f32) -> f32 {
        self.bilinear(&self.coast, x, z)
    }

    /// Metres to the sea, on land.
    pub fn inland_distance(&self, x: f32, z: f32) -> f32 {
        self.bilinear(&self.inland, x, z)
    }

    /// Slope of the elevation model (rise over run).
    pub fn slope(&self, x: f32, z: f32) -> f32 {
        let d = 30.0;
        let dx = self.model(x + d, z) - self.model(x - d, z);
        let dz = self.model(x, z + d) - self.model(x, z - d);
        Vec2::new(dx, dz).length() / (2.0 * d)
    }

    /// The ground in metres: the model, procedural detail below its resolution, beaches
    /// flattened at the shore, and a sea floor made up from the distance to the coast.
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        let model = self.model(x, z);
        if model <= 0.5 {
            return -self.sea_depth(x, z);
        }
        let slope = self.slope(x, z);
        let inland = self.inland_distance(x, z);
        // Beaches: a gentle rise over the first tens of metres
        let beach = (inland / 60.0).clamp(0.0, 1.0);
        // Detail: rolling relief everywhere, sharper and stronger on steep ground
        let rough = fbm(x / 140.0, z / 140.0, 5) * (2.0 + 10.0 * slope.min(1.5));
        let fine = fbm(x / 18.0 + 31.0, z / 18.0 - 7.0, 3) * (0.3 + 1.5 * slope.min(1.5));
        let detail = (rough + fine) * beach;
        (model * (0.35 + 0.65 * beach) + detail).max(0.3 * beach)
    }

    /// Water depth in metres at sea: a lagoon inside a fringing reef, passes in front of
    /// river mouths, then the outer slope down to deep ocean.
    pub fn sea_depth(&self, x: f32, z: f32) -> f32 {
        let d = self.coast_distance(x, z);
        let reef = self.reef_distance(x, z);
        if d < reef {
            // Lagoon: sandy, a metre deep at the shore, deeper towards the reef, with patches
            let t = d / reef;
            let patches = fbm(x / 90.0, z / 90.0, 3) * 1.5;
            (0.6 + 7.0 * t.powf(0.8) + patches).max(0.3) * self.pass_factor(x, z)
        } else {
            // Reef crest just awash, then the outer slope
            let out = d - reef;
            0.4 + out * 0.35 + (out / 120.0).powi(2) * 60.0
        }
    }

    /// Distance from the coast to the reef crest, in metres.
    pub fn reef_distance(&self, x: f32, z: f32) -> f32 {
        700.0 + 450.0 * fbm(x / 2500.0 + 5.0, z / 2500.0 - 3.0, 2)
    }

    /// Deeper lagoon (and an open reef) at passes, every few kilometres along the coast.
    fn pass_factor(&self, x: f32, z: f32) -> f32 {
        let n = fbm(x / 1800.0 - 11.0, z / 1800.0 + 4.0, 2);
        1.0 + 4.0 * ((n - 0.32) / 0.1).clamp(0.0, 1.0)
    }

    /// Whether the reef is open (a pass) here.
    pub fn is_pass(&self, x: f32, z: f32) -> bool {
        self.pass_factor(x, z) > 3.0
    }

    /// Forest cover on land, 0 to 1: forest nearly everywhere, but beaches, the coastal plain
    /// (towns, fields), bare cliffs and a few clearings are open.
    pub fn forest_cover(&self, x: f32, z: f32) -> f32 {
        if self.model(x, z) <= 0.5 {
            return 0.0;
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let inland = smooth(80.0, 400.0, self.inland_distance(x, z));
        let slope = self.slope(x, z);
        let cliffs = 1.0 - smooth(1.3, 2.2, slope);
        let clearings = smooth(-0.3, -0.1, fbm(x / 700.0 + 2.0, z / 700.0 + 9.0, 3) + 0.25 - 0.35 * (1.0 - inland));
        (inland * cliffs * clearings).clamp(0.0, 1.0)
    }

    /// The ground's colour (sRGB) at `x`, `z`, before the canopy texture.
    fn colour(&self, x: f32, z: f32, normal: Vec3) -> Vec3 {
        let model = self.model(x, z);
        if model <= 0.5 {
            // Sea floor, under the opaque ocean: only seen at the shoreline
            return Vec3::new(0.55, 0.52, 0.44);
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let steep = 1.0 - normal.y;
        let rock = Vec3::new(0.16, 0.15, 0.14);
        let sand = Vec3::new(0.42, 0.38, 0.31);
        let grass = Vec3::new(0.24, 0.44, 0.07) * (0.9 + 0.2 * fbm(x / 60.0, z / 60.0, 2));
        let forest = Vec3::new(0.06, 0.20, 0.03) * (0.85 + 0.3 * fbm(x / 300.0 + 3.0, z / 300.0, 3));
        let cover = self.forest_cover(x, z);
        let mut c = grass.lerp(forest, cover);
        c = c.lerp(rock, smooth(0.45, 0.7, steep) * (1.0 - cover * 0.6));
        c.lerp(sand, 1.0 - smooth(15.0, 50.0, self.inland_distance(x, z)))
    }
}

/// Two-pass chamfer distance (metres) to the nearest `true` cell.
fn distance_field(target: &[bool], w: usize, h: usize, east: f32, south: f32) -> Vec<f32> {
    let diagonal = (east * east + south * south).sqrt();
    let mut d: Vec<f32> = target.iter().map(|&t| if t { 0.0 } else { f32::MAX }).collect();
    let relax = |d: &mut Vec<f32>, i: usize, j: usize, di: i32, dj: i32, cost: f32| {
        let (ni, nj) = (i as i32 + di, j as i32 + dj);
        if ni < 0 || nj < 0 || ni >= w as i32 || nj >= h as i32 {
            return;
        }
        let candidate = d[nj as usize * w + ni as usize] + cost;
        if candidate < d[j * w + i] {
            d[j * w + i] = candidate;
        }
    };
    for j in 0..h {
        for i in 0..w {
            relax(&mut d, i, j, -1, 0, east);
            relax(&mut d, i, j, 0, -1, south);
            relax(&mut d, i, j, -1, -1, diagonal);
            relax(&mut d, i, j, 1, -1, diagonal);
        }
    }
    for j in (0..h).rev() {
        for i in (0..w).rev() {
            relax(&mut d, i, j, 1, 0, east);
            relax(&mut d, i, j, 0, 1, south);
            relax(&mut d, i, j, 1, 1, diagonal);
            relax(&mut d, i, j, -1, 1, diagonal);
        }
    }
    d.iter().map(|&v| v.min(1.0e6)).collect()
}

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    h as f32 / u32::MAX as f32
}

/// Value noise in -0.5..0.5.
fn value_noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - i as f32, y - j as f32);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash2(i, j) + (hash2(i + 1, j) - hash2(i, j)) * u;
    let b = hash2(i, j + 1) + (hash2(i + 1, j + 1) - hash2(i, j + 1)) * u;
    a + (b - a) * v - 0.5
}

/// Fractal value noise, about -0.5..0.5.
pub fn fbm(x: f32, y: f32, octaves: u32) -> f32 {
    let (mut sum, mut amplitude, mut total) = (0.0, 1.0, 0.0);
    let (mut x, mut y) = (x, y);
    for _ in 0..octaves {
        sum += amplitude * value_noise(x, y);
        total += amplitude;
        amplitude *= 0.5;
        let (nx, ny) = (x * 1.6 - y * 1.2, x * 1.2 + y * 1.6);
        x = nx + 17.3;
        y = ny - 4.1;
    }
    sum / total
}

/// Treetops seen from afar, 0 (gap) to 1 (top of a crown), on jittered points `size` apart.
fn crowns(x: f32, z: f32, size: f32) -> f32 {
    let (cx, cz) = ((x / size).floor() as i32, (z / size).floor() as i32);
    let mut best = 0.0_f32;
    for dj in -1..=1 {
        for di in -1..=1 {
            let (i, j) = (cx + di, cz + dj);
            let centre = Vec2::new(
                (i as f32 + 0.15 + hash2(i, j) * 0.7) * size,
                (j as f32 + 0.15 + hash2(j + 7, i - 3) * 0.7) * size,
            );
            let radius = size * (0.55 + hash2(i - 11, j + 5) * 0.35);
            let d = Vec2::new(x, z).distance(centre) / radius;
            best = best.max((1.0 - d * d).max(0.0).sqrt());
        }
    }
    best
}

/// The terrain surface drawn at a given level: the ground plus, on forest, the canopy, and the
/// canopy's share (0 to 1) of the colour.
fn surface(dem: &Dem, x: f32, z: f32, lod: usize) -> (f32, f32) {
    let ground = dem.ground(x, z);
    let cover = dem.forest_cover(x, z);
    if cover <= 0.0 {
        return (ground, 0.0);
    }
    let bumps = if lod <= CROWN_DETAIL_LOD {
        0.55 + 0.35 * crowns(x, z, 9.0) + 0.2 * crowns(x + 5.0, z - 3.0, 26.0)
    } else {
        0.78
    };
    (ground + CANOPY_HEIGHT * cover * bumps, cover * bumps)
}

/// Builds the mesh of chunk (`cx`, `cz`) at level `lod`.
fn chunk_mesh(dem: &Dem, cx: usize, cz: usize, lod: usize) -> Mesh {
    let quads = LOD_QUADS[lod];
    let half = dem.half_extent();
    let origin = Vec2::new(
        (cx * CHUNK) as f32 * dem.east - half.x,
        (cz * CHUNK) as f32 * dem.south - half.y,
    );
    let size = Vec2::new(CHUNK as f32 * dem.east, CHUNK as f32 * dem.south);
    let step = size / quads as f32;
    let row = quads + 1;
    // Heights with a one-sample border, for normals
    let sample = |i: i32, j: i32| {
        let p = origin + Vec2::new(i as f32, j as f32) * step;
        surface(dem, p.x, p.y, lod)
    };
    let border = row + 2;
    let mut heights = vec![(0.0, 0.0); border * border];
    for j in 0..border {
        for i in 0..border {
            heights[j * border + i] = sample(i as i32 - 1, j as i32 - 1);
        }
    }
    let at = |i: usize, j: usize| heights[(j + 1) * border + (i + 1)];
    let (mut positions, mut normals, mut colours, mut uvs, mut canopies) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for j in 0..row {
        for i in 0..row {
            let p = origin + Vec2::new(i as f32, j as f32) * step;
            let (y, canopy) = at(i, j);
            // How far the canopy stands above the ground, for the shader to sink it near by
            canopies.push([y - dem.ground(p.x, p.y), 0.0]);
            let dx = heights[(j + 1) * border + i + 2].0 - heights[(j + 1) * border + i].0;
            let dz = heights[(j + 2) * border + i + 1].0 - heights[j * border + i + 1].0;
            let normal = Vec3::new(-dx, 2.0 * step.x, -dz * step.x / step.y).normalize();
            positions.push([p.x, y, p.y]);
            normals.push(normal.to_array());
            let mut c = dem.colour(p.x, p.y, normal);
            // Canopy: crowns lit on top, gaps dark
            if canopy > 0.0 {
                // Lit crown tops, dark gaps between them
                c *= 0.45 + 0.8 * canopy * canopy;
            }
            colours.push(Color::srgb(c.x, c.y, c.z).to_linear().to_f32_array());
            uvs.push([p.x / 32.0, p.y / 32.0]);
        }
    }
    let mut indices = Vec::with_capacity(quads * quads * 6 + quads * 24);
    for j in 0..quads {
        for i in 0..quads {
            let a = (j * row + i) as u32;
            let (b, c, d) = (a + 1, a + row as u32, a + row as u32 + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    // Skirts down from each border, so coarser neighbours never open gaps
    let skirt = step.x.max(step.y) * 1.5 + 4.0;
    let edges: [Vec<usize>; 4] = [
        (0..row).collect(),                                // north, west to east
        (0..row).map(|i| (row - 1) * row + i).rev().collect(), // south, east to west
        (0..row).map(|j| j * row).rev().collect(),         // west, south to north
        (0..row).map(|j| j * row + row - 1).collect(),     // east, north to south
    ];
    for edge in edges {
        let first = positions.len() as u32;
        for &v in &edge {
            let [x, y, z] = positions[v];
            positions.push([x, y - skirt, z]);
            normals.push(normals[v]);
            colours.push(colours[v]);
            uvs.push(uvs[v]);
            canopies.push(canopies[v]);
        }
        for k in 0..edge.len() - 1 {
            let (top_a, top_b) = (edge[k] as u32, edge[k + 1] as u32);
            let (low_a, low_b) = (first + k as u32, first + k as u32 + 1);
            indices.extend_from_slice(&[top_a, top_b, low_a, top_b, low_b, low_a]);
            indices.extend_from_slice(&[top_a, low_a, top_b, top_b, low_a, low_b]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, canopies)
        .with_inserted_indices(Indices::U32(indices))
}

/// Distances in metres over which the terrain's canopy rises from the ground, around the
/// camera, where real trees take over.
pub const CANOPY_FADE: (f32, f32) = (330.0, 480.0);

/// The terrain material: [`StandardMaterial`] with the canopy sinking near the camera.
pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct TerrainExtension {
    /// x, y: [`CANOPY_FADE`].
    #[uniform(100)]
    pub fade: Vec4,
}

impl MaterialExtension for TerrainExtension {
    fn vertex_shader() -> ShaderRef {
        "shaders/trade_wind_terrain.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/trade_wind_terrain_prepass.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_terrain_fragment.wesl".into()
    }
}

/// The island's streaming state.
#[derive(Resource)]
pub struct Island {
    pub dem: Arc<Dem>,
    chunks: Vec<Chunk>,
}

struct Chunk {
    cx: usize,
    cz: usize,
    entity: Entity,
    /// Centre and lowest/highest point, for distances.
    centre: Vec3,
    meshes: [Option<Handle<Mesh>>; 6],
    pending: HashMap<usize, Task<Mesh>>,
    shown: usize,
}

/// Material of the ocean surface (`assets/shaders/trade_wind_ocean.wesl`).
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct OceanMaterial {
    /// x, z of the grid's north-west corner, metres per texel east and south.
    #[uniform(0)]
    pub grid: Vec4,
    /// Wind direction x, z, wave strength, unused.
    #[uniform(1)]
    pub waves: Vec4,
    /// Per texel: sea depth (m), distance to the coast (m), distance to the reef crest (m,
    /// negative inside the lagoon), whether the reef is open here (0 or 1).
    #[texture(2, sample_type = "float", filterable = false)]
    pub sea: Handle<Image>,
}

impl Material for OceanMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_ocean.wesl".into()
    }
}

/// The sea texture: depth, coast distance, reef distance and passes, one texel per model cell.
fn sea_texture(dem: &Dem) -> Image {
    let half = dem.half_extent();
    let mut data = Vec::with_capacity(dem.width * dem.height * 16);
    for j in 0..dem.height {
        for i in 0..dem.width {
            let x = (i as f32 + 0.5) * dem.east - half.x;
            let z = (j as f32 + 0.5) * dem.south - half.y;
            let land = dem.data[j * dem.width + i] > 0.5;
            let coast = dem.coast[j * dem.width + i];
            let depth = if land { -dem.data[j * dem.width + i] } else { dem.sea_depth(x, z) };
            let reef = coast - dem.reef_distance(x, z);
            let pass = if dem.is_pass(x, z) { 1.0f32 } else { 0.0 };
            for v in [depth, coast, reef, pass] {
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: dem.width as u32,
            height: dem.height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());
    image
}

/// Spawns the island's terrain chunks (coarse levels built now), the ocean, and the island's
/// state. Returns the island.
pub fn spawn(
    commands: &mut Commands,
    dem: Arc<Dem>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<TerrainMaterial>,
    images: &mut Assets<Image>,
    ocean_materials: &mut Assets<OceanMaterial>,
    canopy_texture: Handle<Image>,
) {
    let started = std::time::Instant::now();
    let material = materials.add(TerrainMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(canopy_texture),
            perceptual_roughness: 0.9,
            reflectance: 0.3,
            ..default()
        },
        extension: TerrainExtension {
            fade: Vec4::new(CANOPY_FADE.0, CANOPY_FADE.1, 0.0, 0.0),
        },
    });
    let chunks_x = dem.width.div_ceil(CHUNK);
    let chunks_z = dem.height.div_ceil(CHUNK);
    let half = dem.half_extent();
    let mut chunks = Vec::new();
    // Coarse levels of every chunk with land, built in parallel
    let pool = AsyncComputeTaskPool::get();
    let mut tasks = Vec::new();
    for cz in 0..chunks_z {
        for cx in 0..chunks_x {
            // Skip open sea: the ocean covers it
            let mut land = false;
            'scan: for j in (cz * CHUNK).saturating_sub(4)..((cz + 1) * CHUNK + 4).min(dem.height) {
                for i in (cx * CHUNK).saturating_sub(4)..((cx + 1) * CHUNK + 4).min(dem.width) {
                    if dem.data[j * dem.width + i] > 0.5 || dem.coast[j * dem.width + i] < 40.0 {
                        land = true;
                        break 'scan;
                    }
                }
            }
            if !land {
                continue;
            }
            let levels: Vec<(usize, Task<Mesh>)> = (ALWAYS_BUILT..LOD_QUADS.len())
                .map(|lod| {
                    let dem = dem.clone();
                    (lod, pool.spawn(async move { chunk_mesh(&dem, cx, cz, lod) }))
                })
                .collect();
            tasks.push((cx, cz, levels));
        }
    }
    for (cx, cz, levels) in tasks {
        let mut chunk_meshes: [Option<Handle<Mesh>>; 6] = Default::default();
        for (lod, task) in levels {
            chunk_meshes[lod] = Some(meshes.add(block_on(task)));
        }
        let centre_xz = Vec2::new(
            ((cx * CHUNK) as f32 + CHUNK as f32 * 0.5) * dem.east - half.x,
            ((cz * CHUNK) as f32 + CHUNK as f32 * 0.5) * dem.south - half.y,
        );
        let centre = Vec3::new(centre_xz.x, dem.ground(centre_xz.x, centre_xz.y).max(0.0), centre_xz.y);
        let coarsest = LOD_QUADS.len() - 1;
        let entity = commands
            .spawn((
                Mesh3d(chunk_meshes[coarsest].clone().unwrap()),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
            ))
            .id();
        chunks.push(Chunk {
            cx,
            cz,
            entity,
            centre,
            meshes: chunk_meshes,
            pending: HashMap::default(),
            shown: coarsest,
        });
    }

    // The ocean: one plane far past the horizon; all its detail is in the shader
    let sea = images.add(sea_texture(&dem));
    let ocean = ocean_materials.add(OceanMaterial {
        grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
        waves: Vec4::new(0.8, 0.6, 1.0, 0.0),
        sea,
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(400_000.0, 400_000.0))),
        MeshMaterial3d(ocean),
        Transform::from_xyz(0.0, 0.0, 0.0),
        NotShadowCaster,
    ));
    info!(
        "Tahiti: {} terrain chunks, coarse levels built in {:.1} s.",
        chunks.len(),
        started.elapsed().as_secs_f32()
    );
    commands.insert_resource(Island { dem, chunks });
}

/// The level of detail chunk `chunk` wants at `distance` metres.
fn wanted_lod(distance: f32) -> usize {
    LOD_DISTANCE
        .iter()
        .position(|&d| distance < d)
        .unwrap_or(LOD_DISTANCE.len())
}

/// Picks each chunk's level by its distance to the camera, starts building missing fine levels
/// on background threads (nearest first, a few at a time), shows the finest ready level up to
/// the wanted one, and drops fine meshes of chunks that are far again.
pub fn stream_terrain(
    mut commands: Commands,
    island: Option<ResMut<Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Query<&mut Mesh3d>,
) {
    let (Some(mut island), Some(camera)) = (island, cameras.iter().next()) else {
        return;
    };
    let eye = camera.translation();
    let pool = AsyncComputeTaskPool::get();
    let dem = island.dem.clone();
    let half_chunk = Vec2::new(CHUNK as f32 * dem.east, CHUNK as f32 * dem.south) * 0.5;
    let mut in_flight: usize = island.chunks.iter().map(|c| c.pending.len()).sum();
    // Nearest chunks first
    let mut order: Vec<(f32, usize)> = island
        .chunks
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let d = (c.centre.xz() - eye.xz()).abs() - half_chunk;
            let horizontal = d.max(Vec2::ZERO).length();
            let vertical = (eye.y - c.centre.y).max(0.0) * 0.5;
            (Vec2::new(horizontal, vertical).length(), k)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (distance, k) in order {
        let chunk = &mut island.chunks[k];
        let wanted = wanted_lod(distance);
        // Collect finished builds
        let mut finished = Vec::new();
        for (&lod, task) in chunk.pending.iter_mut() {
            if let Some(mesh) = block_on(future::poll_once(task)) {
                finished.push((lod, mesh));
            }
        }
        for (lod, mesh) in finished {
            chunk.pending.remove(&lod);
            in_flight -= 1;
            chunk.meshes[lod] = Some(meshes.add(mesh));
        }
        // Start the wanted level if it is missing
        if chunk.meshes[wanted].is_none() && !chunk.pending.contains_key(&wanted) && in_flight < 6 {
            let dem = dem.clone();
            let (cx, cz) = (chunk.cx, chunk.cz);
            chunk
                .pending
                .insert(wanted, pool.spawn(async move { chunk_mesh(&dem, cx, cz, wanted) }));
            in_flight += 1;
        }
        // Show the finest ready level not finer than wanted
        let best = (wanted..LOD_QUADS.len())
            .find(|&lod| chunk.meshes[lod].is_some())
            .unwrap_or(LOD_QUADS.len() - 1);
        if best != chunk.shown {
            if let Ok(mut mesh) = shown.get_mut(chunk.entity) {
                mesh.0 = chunk.meshes[best].clone().unwrap();
            }
            // Only near terrain casts shadows: a cascade full of distant mountains costs
            // more than the whole forest, and the far slopes are shaded by their normals
            if best <= SHADOW_LOD && SHADOW_LOD_ENABLED {
                commands.entity(chunk.entity).remove::<NotShadowCaster>();
            } else {
                commands.entity(chunk.entity).insert(NotShadowCaster);
            }
            chunk.shown = best;
        }
        // Drop fine levels two steps finer than needed
        for lod in 0..ALWAYS_BUILT {
            if lod + 2 <= wanted && lod != chunk.shown {
                chunk.meshes[lod] = None;
            }
        }
    }
}

/// One kind of tree the island streams: its meshes, materials and size range.
pub struct TreeKind {
    pub bark: Handle<bevy::pbr::experimental::meshlet::MeshletMesh>,
    pub leaves: Handle<bevy::pbr::experimental::meshlet::MeshletMesh>,
    pub bark_material: Handle<StandardMaterial>,
    pub leaf_material: Handle<StandardMaterial>,
    /// Scale range.
    pub scale: (f32, f32),
    pub palm: bool,
}

/// The real trees around the camera, in cells of [`TREE_CELL`] metres.
#[derive(Resource)]
pub struct Forest {
    pub kinds: Vec<TreeKind>,
    cells: HashMap<(i32, i32), Vec<Entity>>,
}

impl Forest {
    pub fn new(kinds: Vec<TreeKind>) -> Self {
        Self { kinds, cells: HashMap::default() }
    }
}

/// Side in metres of a cell of streamed trees.
const TREE_CELL: f32 = 64.0;
/// Trees stand within this many metres of the camera.
const TREE_RADIUS: f32 = 470.0;
/// Planting grid spacing in metres.
const TREE_SPACING: f32 = 4.6;

/// Coconut palms per planting point: along the shore and over the coastal plain.
fn palm_density(dem: &Dem, x: f32, z: f32) -> f32 {
    let inland = dem.inland_distance(x, z);
    if dem.model(x, z) <= 0.5 || inland < 12.0 {
        return 0.0;
    }
    let shore = (1.0 - ((inland - 40.0) / 250.0).clamp(0.0, 1.0)) * 0.16;
    let plain = (1.0 - dem.forest_cover(x, z)) * (1.0 - (dem.slope(x, z) * 3.0).min(1.0)) * 0.03;
    // In groves: dense here, none there
    shore.max(plain) * (2.2 * (fbm(x / 120.0 + 40.0, z / 120.0, 2) + 0.1)).clamp(0.0, 2.0)
}

/// The trees of one cell, by kind: positions from a jittered grid, kept by forest cover (for
/// broadleaf trees) or by [`palm_density`].
fn plant_cell(dem: &Dem, kinds: &[TreeKind], key: (i32, i32)) -> Vec<Vec<Transform>> {
    let broadleaf: Vec<usize> = (0..kinds.len()).filter(|&k| !kinds[k].palm).collect();
    let palms: Vec<usize> = (0..kinds.len()).filter(|&k| kinds[k].palm).collect();
    let mut out = vec![Vec::new(); kinds.len()];
    let per_side = (TREE_CELL / TREE_SPACING) as i32;
    for gj in 0..per_side {
        for gi in 0..per_side {
            let seed = ((key.0 * 92_821 + key.1 * 68_917) * 131 + gj * per_side + gi) as u32;
            let h = |k: u32| {
                let mut v = seed.wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
                v ^= v >> 15;
                v = v.wrapping_mul(0x2c1b_3c6d);
                v ^= v >> 12;
                v as f32 / u32::MAX as f32
            };
            let x = key.0 as f32 * TREE_CELL + (gi as f32 + 0.5 + (h(1) - 0.5) * 0.9) * TREE_SPACING;
            let z = key.1 as f32 * TREE_CELL + (gj as f32 + 0.5 + (h(2) - 0.5) * 0.9) * TREE_SPACING;
            if dem.model(x, z) <= 0.5 {
                continue;
            }
            let cover = dem.forest_cover(x, z);
            let (kind, chance) = if h(3) < palm_density(dem, x, z) && !palms.is_empty() {
                (palms[(h(4) * palms.len() as f32) as usize % palms.len()], 1.0)
            } else if !broadleaf.is_empty() {
                // Closed forest: every point with real cover gets a tree
                (broadleaf[(h(4) * broadleaf.len() as f32) as usize % broadleaf.len()], cover.sqrt())
            } else {
                continue;
            };
            if h(5) >= chance {
                continue;
            }
            let (lo, hi) = kinds[kind].scale;
            let scale = lo + (hi - lo) * h(6);
            out[kind].push(
                Transform::from_xyz(x, dem.ground(x, z) - 0.3, z)
                    .with_rotation(Quat::from_rotation_y(h(7) * std::f32::consts::TAU))
                    .with_scale(Vec3::splat(scale)),
            );
        }
    }
    out
}

/// Spawns the tree cells within [`TREE_RADIUS`] of the camera, nearest first and a few per
/// frame, and despawns cells that are out of reach again.
pub fn stream_trees(
    mut commands: Commands,
    forest: Option<ResMut<Forest>>,
    island: Option<Res<Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
) {
    use bevy::pbr::experimental::meshlet::{MeshletCell, MeshletMesh3d, MeshletTwoSided, MeshletWindSway};
    let (Some(mut forest), Some(island), Some(camera)) = (forest, island, cameras.iter().next()) else {
        return;
    };
    let eye = camera.translation().xz();
    let reach = (TREE_RADIUS / TREE_CELL).ceil() as i32 + 1;
    let centre = ((eye.x / TREE_CELL).floor() as i32, (eye.y / TREE_CELL).floor() as i32);
    let distance = |key: (i32, i32)| {
        let lo = Vec2::new(key.0 as f32, key.1 as f32) * TREE_CELL;
        eye.clamp(lo, lo + Vec2::splat(TREE_CELL)).distance(eye)
    };
    forest.cells.retain(|key, entities| {
        if distance(*key) <= TREE_RADIUS + TREE_CELL {
            return true;
        }
        for &entity in entities.iter() {
            commands.entity(entity).despawn();
        }
        false
    });
    let mut missing: Vec<((i32, i32), f32)> = (-reach..=reach)
        .flat_map(|di| (-reach..=reach).map(move |dj| (centre.0 + di, centre.1 + dj)))
        .filter(|key| !forest.cells.contains_key(key))
        .map(|key| (key, distance(key)))
        .filter(|(_, d)| *d <= TREE_RADIUS)
        .collect();
    missing.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (key, _) in missing.into_iter().take(12) {
        let planted = plant_cell(&island.dem, &forest.kinds, key);
        let mut entities = Vec::new();
        for (kind, transforms) in planted.into_iter().enumerate() {
            if transforms.is_empty() {
                continue;
            }
            let k = &forest.kinds[kind];
            let cell = MeshletCell::new(transforms);
            entities.push(
                commands
                    .spawn((
                        MeshletMesh3d(k.bark.clone()),
                        MeshMaterial3d(k.bark_material.clone()),
                        MeshletWindSway(super::TREE_SWAY),
                        cell.clone(),
                    ))
                    .id(),
            );
            entities.push(
                commands
                    .spawn((
                        MeshletMesh3d(k.leaves.clone()),
                        MeshMaterial3d(k.leaf_material.clone()),
                        MeshletWindSway(super::TREE_SWAY * if k.palm { 3.0 } else { 1.0 }),
                        MeshletTwoSided,
                        cell,
                    ))
                    .id(),
            );
        }
        forest.cells.insert(key, entities);
    }
}

/// A coconut palm, trunk and fronds (one unit = one metre at scale 1), from `seed`.
pub fn palm_meshes(seed: u32) -> (Mesh, Mesh) {
    let h = |k: u32| hash2(seed as i32 * 31 + k as i32, k as i32 * 7 - seed as i32);
    let mut trunk = super::MeshBuilder::default();
    let mut fronds = super::MeshBuilder::default();
    let height = 9.0 + h(1) * 5.0;
    // The trunk leans and curves back up towards the light
    let lean_dir = {
        let a = h(2) * std::f32::consts::TAU;
        Vec3::new(a.cos(), 0.0, a.sin())
    };
    let lean = 0.12 + h(3) * 0.25;
    let spine = |t: f32| Vec3::Y * (height * t) + lean_dir * (height * lean * (t * 1.6 - t * t * 0.8));
    const RINGS: usize = 14;
    const SIDES: usize = 8;
    for r in 0..=RINGS {
        let t = r as f32 / RINGS as f32;
        let centre = spine(t);
        let radius = 0.2 - 0.07 * t + 0.08 * (1.0 - (t * 6.0).min(1.0));
        let up = (spine((t + 0.01).min(1.0)) - spine((t - 0.01).max(0.0))).normalize();
        let side = up.cross(Vec3::Z).normalize_or(Vec3::X);
        let other = up.cross(side);
        for s in 0..=SIDES {
            let a = s as f32 / SIDES as f32 * std::f32::consts::TAU;
            let n = side * a.cos() + other * a.sin();
            // Ring scars every half metre
            let scar = 1.0 + 0.04 * ((t * height * 12.0).sin());
            trunk.vertex(centre + n * radius * scar, n, [s as f32 / SIDES as f32, t * height]);
        }
    }
    for r in 0..RINGS {
        for s in 0..SIDES {
            let a = (r * (SIDES + 1) + s) as u32;
            let b = a + (SIDES + 1) as u32;
            trunk.indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    // Fronds from the crown, arching out and down, with leaflets hanging from each side
    let crown = spine(1.0);
    let count = 14 + (h(4) * 6.0) as u32;
    for f in 0..count {
        let fh = |k: u32| h(100 + f * 13 + k);
        let azimuth = f as f32 / count as f32 * std::f32::consts::TAU + fh(1) * 0.4;
        let out = Vec3::new(azimuth.cos(), 0.0, azimuth.sin());
        let length = 3.8 + fh(2) * 1.6;
        // Younger fronds point up, older ones droop
        let rise = 0.9 - fh(3) * 1.5;
        let point = |t: f32| crown + out * (length * t) + Vec3::Y * (length * (rise * t - 0.75 * t * t));
        const SEGMENTS: usize = 26;
        for k in 1..SEGMENTS {
            let t = k as f32 / SEGMENTS as f32;
            let p = point(t);
            let along = (point(t + 0.02) - point(t - 0.02)).normalize();
            let across = along.cross(Vec3::Y).normalize_or(Vec3::X);
            let leaflet = 1.1 * (1.0 - (t - 0.35).abs() * 1.1).clamp(0.25, 1.0);
            for side in [-1.0f32, 1.0] {
                // Leaflets hang down and slightly forward
                let dir = (across * side * 0.75 + Vec3::NEG_Y * 0.55 + along * 0.3).normalize();
                let tip = p + dir * leaflet;
                let width = along * 0.11;
                let normal = dir.cross(along).normalize_or(Vec3::Y) * side;
                let normal = if normal.y < 0.0 { -normal } else { normal };
                let a = fronds.vertex(p - width, normal, [0.0, 0.0]);
                let b = fronds.vertex(p + width, normal, [1.0, 0.0]);
                let c = fronds.vertex(tip, normal, [0.5, 1.0]);
                fronds.indices.extend_from_slice(&[a, b, c]);
            }
        }
        // The rachis itself, a thin strip
        for k in 0..SEGMENTS {
            let (t0, t1) = (k as f32 / SEGMENTS as f32, (k + 1) as f32 / SEGMENTS as f32);
            let (p0, p1) = (point(t0), point(t1));
            let across = (p1 - p0).cross(Vec3::Y).normalize_or(Vec3::X) * 0.04 * (1.0 - t0 * 0.7);
            let n = (p1 - p0).cross(across).normalize_or(Vec3::Y);
            let a = fronds.vertex(p0 - across, n, [0.0, 0.0]);
            let b = fronds.vertex(p0 + across, n, [1.0, 0.0]);
            let c = fronds.vertex(p1 - across, n, [0.0, 1.0]);
            let d = fronds.vertex(p1 + across, n, [1.0, 1.0]);
            fronds.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (trunk.into_mesh(), fronds.into_mesh())
}
