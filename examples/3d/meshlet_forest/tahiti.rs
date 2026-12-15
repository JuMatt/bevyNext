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
    mesh::{Indices, MeshTag, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use std::{path::PathBuf, sync::Arc};
use super::origin::MapOrigin;

#[path = "rivers.rs"]
pub mod rivers;
#[path = "ocean_fft.rs"]
pub mod ocean_fft;

/// Elevation model cells per chunk side.
const CHUNK: usize = 64;
/// Quads per chunk side at each level of detail, finest first.
const LOD_QUADS: [usize; 6] = [256, 128, 64, 32, 16, 8];
/// Distance in metres up to which each level is used (the last one beyond).
// (a level further out than at first: a skyline 5 km away was drawn every 60 m, each summit a
// tent of four triangles 20 pixels wide)
// (and the second, 15 m a triangle, as far as the trees stand, 6 km: on the 30 m one, which cuts
// the crests off, the trees of every skyline floated over it)
const LOD_DISTANCE: [f32; 5] = [800.0, 6000.0, 9000.0, 16_000.0, 32_000.0];
/// Levels built for every chunk at start, so the whole island always shows.
const ALWAYS_BUILT: usize = 4;
/// Coarsest level of terrain that casts shadows, when [`SHADOW_LOD_ENABLED`]. Off: near
/// terrain in two cascades cost about 10 ms, and the island's relief reads from its normals.
const SHADOW_LOD: usize = 1;
const SHADOW_LOD_ENABLED: bool = false;
/// Height of the forest canopy drawn as terrain bumps, in metres.
const CANOPY_HEIGHT: f32 = 24.0;
/// Below this height (m) the forest grows to its full stature everywhere.
const STATURE_FROM: f32 = 380.0;
/// The tree line, as a zone height (see [`Dem::zone_height`]), in metres.
const TREE_LINE: f32 = 1800.0;

/// How tall the forest grows at zone height `h` metres, 0 to 1 of the lowland canopy's 24 m:
/// full in the lowlands, some three quarters at 800 m (montane forest), a third at 1,250 m
/// (cloud forest), a few metres of dwarf trees near the tree line, none above it. The terrain
/// shader has the same (`stature`).
pub fn stature_at(h: f32) -> f32 {
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    (1.0 - 0.78 * smooth(STATURE_FROM, 1600.0, h)) * (1.0 - smooth(TREE_LINE - 150.0, TREE_LINE + 80.0, h))
}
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
    /// Per cell, 0 to 1: how much the terrain was authored to match a photograph.
    authored: Vec<f32>,
    /// The photographed moss's height map (`mountain_moss_diffh_2k.png`'s alpha), 2048 x 2048:
    /// the shader shades the crests' thickets with it, and the ground near the eye takes the
    /// same thickets as relief (see [`Dem::thickets`]). Empty without it.
    moss: Vec<u8>,
    /// The atolls' rings ([`KNOWN_ATOLLS`]), found from their motus.
    atolls: Vec<Atoll>,
    /// Rivers, waterfalls and lakes found in the model.
    pub rivers: rivers::Rivers,
    /// Longitude and latitude of the north-west cell's corner, degrees per cell.
    pub geo: (f64, f64, f64, f64),
    /// World x, z of the grid's north-west corner. The world's origin is the centre of Tahiti's
    /// own grid, where it was when Tahiti was the whole map.
    pub corner: Vec2,
    /// Tahiti's window in the grid: first column and row, columns and rows.
    pub main: (usize, usize, usize, usize),
    /// The Leeward Islands' barrier reefs and motus, where the map has them.
    leeward: Option<Leeward>,
}

/// The Leeward Islands' reefs (`reef_rim.r32` and `motus.u8` beside the map, written by
/// `docs/trade_wind/add_leeward_islands.py`), over their window of the grid: per cell, metres
/// from the barrier reef's crest (negative inside it, in the lagoon), and 1 on a motu's land.
/// Their lagoons are kilometres wide and their motus stand on the reef: the reef made up from
/// the distance to the nearest land ([`Dem::reef_distance`]) ringed every motu with a reef of
/// its own and left the ocean's depths in the middle of Bora Bora's lagoon.
struct Leeward {
    col: usize,
    row: usize,
    width: usize,
    height: usize,
    rim: Vec<f32>,
    motu: Vec<u8>,
    /// The reef flats' share of each cell, 0 to 255 (`reef_flat.u8`, traced from satellite
    /// pictures by `docs/trade_wind/leeward_reefs.py`; empty without it).
    flat: Vec<u8>,
    /// A lagoon's own depths, finer than the map's cells, where a picture gave them
    /// (`lagoon_depth.u16`, `docs/trade_wind/lagoon_depth.py`: Bora Bora's).
    fine: Option<FineDepth>,
}

/// Depths on their own grid (centimetres; 65535 where there are none): its first texel's middle at
/// `row0`, `col0` of the map's grid (counted in cells from its north-west corner, a cell's middle at
/// a half), `row_step` and `col_step` map cells a texel.
struct FineDepth {
    row0: f32,
    col0: f32,
    rows: usize,
    cols: usize,
    row_step: f32,
    col_step: f32,
    data: Vec<u16>,
}

/// The map's folder under `assets/trade_wind`, the first of these that is there: `society` (the
/// Society Islands: the Windward Islands and the Leeward Islands, Huahine, Raiatea, Taha'a and
/// Bora Bora, written by `docs/trade_wind/add_leeward_islands.py`), `islands` (Tahiti, Moorea,
/// Tetiaroa and Maiao, written by `docs/trade_wind/merge_islands.py`), or `tahiti` alone.
/// `MAP=islands` or `MAP=tahiti` asks for a smaller one.
fn map_folder(root: &str) -> PathBuf {
    let base = PathBuf::from(root).join("assets/trade_wind");
    let wanted = std::env::var("MAP").ok();
    wanted
        .iter()
        .map(String::as_str)
        .chain(["society", "islands", "tahiti"])
        .map(|name| base.join(name))
        .find(|folder| folder.join("height.json").exists())
        .unwrap_or_else(|| base.join("tahiti"))
}

impl Dem {
    pub fn load() -> Self {
        let loading = std::time::Instant::now();
        let root = std::env::var("BEVY_ASSET_ROOT")
            .or_else(|_| std::env::var("CARGO_MANIFEST_DIR"))
            .unwrap_or_else(|_| ".".into());
        let folder = map_folder(&root);
        let meta = std::fs::read_to_string(folder.join("height.json"))
            .expect("assets/trade_wind/tahiti/height.json: run docs/trade_wind/dem_to_raw.py");
        let number = |key: &str| -> f64 {
            let at = meta.find(&format!("\"{key}\"")).expect(key);
            let rest = &meta[at + key.len() + 3..];
            let end = rest.find([',', '\n', '}']).unwrap();
            rest[..end].trim().parse().expect(key)
        };
        let optional = |key: &str, default: f64| if meta.contains(&format!("\"{key}\"")) { number(key) } else { default };
        let (width, height) = (number("width") as usize, number("height") as usize);
        let bytes = std::fs::read(folder.join("height.r32")).expect("height.r32");
        let data: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        assert_eq!(data.len(), width * height, "height.r32 does not match height.json");
        let (east, south) = (number("metres_east") as f32, number("metres_south") as f32);
        // The model's 30 m cells round Tahiti's knife-edge ridges and needle peaks off: an
        // unsharp mask gives them back their edges, strongest high up
        // Cells edited to match reference photographs (`height.r32` differing from
        // `height_orig.r32`, see `docs/trade_wind/fit_skyline.py`) are authored: no sharpening
        // and no procedural crests there, or their fitted silhouettes would move again
        let authored = authored_mask(&folder, &data, width, height);
        let sharp = sharpen(&data, width, height);
        let raw = data.clone();
        let mut data: Vec<f32> = data.iter().zip(&sharp).zip(&authored).map(|((&d, &s), &a)| s + (d - s) * a).collect();
        // The sea is only water joined to the map's edge: low cells inland (the model puts some
        // valley floors at or below 0, the Papenoo's 2 km up its valley) are land, or rivers
        // ended in them and they rendered as little seas with beaches in the forest
        // The model's voids on the cloud-capped summits were filled by smooth interpolation:
        // perfectly smooth patches that the lighting showed as soft square blocks. Ridged
        // detail replaces them, away from the cells fitted to photographs
        // (`VOIDS=0` keeps the model's interpolated patches as they are)
        let filled_voids = if super::env_or("VOIDS", 1u8) != 0 {
            fill_voids(&mut data, &raw, width, height, east, south, &folder)
        } else {
            0
        };
        eprintln!("Tahiti: {filled_voids} cells of interpolated ground given relief.");
        // (`WALLS=0` keeps the model's slopes)
        // (off: as mesas with flat walls the mountains looked nothing like the photographs of
        // Teahupo'o's or Tahiti's valleys, sharp pyramids fluted from crest to floor; `WALLS=1`
        // for them)
        if super::env_or("WALLS", 0u8) != 0 {
            let walled = raise_walls(&mut data, width, height, east, south, &authored);
            eprintln!("Tahiti: {walled} cells of the high ground drawn up into walls.");
        }
        let filled_pockets = fill_inland_sea(&mut data, width, height);
        if filled_pockets > 0 {
            info!("Tahiti: {filled_pockets} inland cells below sea level made land.");
        }
        let land: Vec<bool> = data.iter().map(|&h| h > 0.5).collect();
        let coast = distance_field(&land, width, height, east, south);
        let sea: Vec<bool> = land.iter().map(|l| !l).collect();
        let inland = distance_field(&sea, width, height, east, south);
        let corner = Vec2::new(
            optional("x0", -(width as f64) * east as f64 * 0.5) as f32,
            optional("z0", -(height as f64) * south as f64 * 0.5) as f32,
        );
        let main = (
            optional("main_col", 0.0) as usize,
            optional("main_row", 0.0) as usize,
            optional("main_width", width as f64) as usize,
            optional("main_height", height as f64) as usize,
        );
        let mut rivers = rivers::Rivers::find(&data, width, height, east, south, corner);
        let geo = (number("lon0"), number("lat0"), number("dlon"), number("dlat"));
        // Lake Vaihiria, Tahiti's one natural lake (about 470 m up, sources say), dammed by an
        // old landslide. The model has its basin: a closed hollow floored at 464 m, its rim
        // overflowing at about 479 m, centred near 17.6759 S 149.4166 W; broad at its north
        // end, narrowing south to where the valley rises and its stream comes in (the delta
        // in the photographs, which look north down the lake from above it). Measured on a
        // photograph, cars on its far shore give it about 230 m across there.
        let world = |lat: f64, lon: f64| {
            Vec2::new(
                ((lon - geo.0) / geo.2) as f32 * east + corner.x,
                ((geo.1 - lat) / geo.3) as f32 * south + corner.y,
            )
        };
        rivers.add_lake(world(-17.6759, -149.4166), Vec2::new(-0.43, -0.90), Vec2::new(210.0, 100.0), 472.0);
        let moss: Vec<u8> = std::fs::read(PathBuf::from(&root).join("assets/trade_wind/pbr/textures/mountain_moss_diffh_2k.png"))
            .ok()
            .and_then(|bytes| {
                Image::from_buffer(
                    &bytes,
                    bevy::image::ImageType::Extension("png"),
                    bevy::image::CompressedImageFormats::NONE,
                    false,
                    ImageSampler::Default,
                    RenderAssetUsages::RENDER_WORLD,
                )
                .ok()
            })
            .and_then(|image| match image.texture_descriptor.format {
                TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => Some(image),
                _ => image.convert(TextureFormat::Rgba8Unorm),
            })
            .and_then(|image| image.data)
            .map(|data| data.chunks_exact(4).map(|p| p[3]).collect())
            .unwrap_or_default();
        eprintln!("Tahiti: the moss's height map for the crests' thickets: {} texels.", moss.len());
        let leeward = (|| {
            let rim = std::fs::read(folder.join("reef_rim.r32")).ok()?;
            let motu = std::fs::read(folder.join("motus.u8")).ok()?;
            let (col, row) = (optional("leeward_col", -1.0), optional("leeward_row", -1.0));
            let (w, h) = (optional("leeward_width", 0.0) as usize, optional("leeward_height", 0.0) as usize);
            let rim: Vec<f32> = rim.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            if col < 0.0 || row < 0.0 || rim.len() != w * h || motu.len() != w * h {
                eprintln!("Tahiti: the Leeward Islands' reefs do not match the map: left out.");
                return None;
            }
            let flat = std::fs::read(folder.join("reef_flat.u8")).ok().filter(|f| f.len() == w * h).unwrap_or_default();
            let fine = (|| {
                let text = std::fs::read_to_string(folder.join("lagoon_depth.json")).ok()?;
                let field = |key: &str| -> Option<f64> {
                    let at = text.find(&format!("\"{key}\""))?;
                    let rest = &text[at + key.len() + 3..];
                    rest[..rest.find([',', '\n', '}'])?].trim().parse().ok()
                };
                let (rows, cols) = (field("rows")? as usize, field("cols")? as usize);
                let bytes = std::fs::read(folder.join("lagoon_depth.u16")).ok()?;
                let data: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                (data.len() == rows * cols).then(|| FineDepth {
                    row0: field("row0").unwrap_or(0.0) as f32,
                    col0: field("col0").unwrap_or(0.0) as f32,
                    rows,
                    cols,
                    row_step: field("row_step").unwrap_or(1.0) as f32,
                    col_step: field("col_step").unwrap_or(1.0) as f32,
                    data,
                })
            })();
            if let Some(f) = &fine {
                eprintln!("Tahiti: a lagoon's own depths, {} x {} texels of {:.1} m.", f.cols, f.rows, f.col_step * east);
            }
            Some(Leeward { col: col as usize, row: row as usize, width: w, height: h, rim, motu, flat, fine })
        })();
        let mut dem = Self { width, height, east, south, data, coast, inland, authored, moss, atolls: Vec::new(), rivers, geo, corner, main, leeward };
        dem.atolls = KNOWN_ATOLLS.iter().filter_map(|&(_, lat, lon)| Atoll::find(&dem, dem.world_at(lat, lon))).collect();
        dem.flatten_motus();
        dem.report_rivers();
        let name = folder.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        eprintln!("Tahiti: the map `{name}`, {width} x {height} cells, read and worked out in {:.1} s.", loading.elapsed().as_secs_f32());
        dem
    }

    /// The motus of the atolls as they are: sand and coral rubble two to four metres over the sea,
    /// highest along the ocean, where storms throw it up, and lowest by the lagoon. The elevation
    /// model saw the tops of their trees and made each a wooded hill, up to twenty metres high.
    fn flatten_motus(&mut self) {
        let half = self.half_extent();
        let mut flat = Vec::new();
        for j in 0..self.height {
            for i in 0..self.width {
                let k = j * self.width + i;
                if self.data[k] <= 0.5 {
                    continue;
                }
                let (x, z) = ((i as f32 + 0.5) * self.east - half.x, (j as f32 + 0.5) * self.south - half.y);
                // (an atoll's ring, or the Leeward Islands' reef: its crest lies `ATOLL_CREST`
                // outside the ring as an atoll's does)
                let rim = self.atoll_rim(x, z).or_else(|| self.leeward_motu(x, z).then(|| self.leeward_rim(x, z).unwrap_or(0.0) + ATOLL_CREST));
                let Some(rim) = rim else { continue };
                let smooth = |a: f32, b: f32, v: f32| {
                    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                let inland = self.inland[k];
                let height = 1.1 + 1.1 * smooth(10.0, 90.0, inland) + 1.3 * smooth(-260.0, -20.0, rim) * smooth(20.0, 70.0, inland) + 0.6 * fbm(x / 90.0 + 5.0, z / 90.0 - 8.0, 2);
                flat.push((k, height.max(0.9)));
            }
        }
        for (k, height) in flat {
            self.data[k] = height;
        }
    }

    /// The middles of the atolls on the map.
    pub fn atolls(&self) -> Vec<Vec2> {
        self.atolls.iter().map(|atoll| atoll.centre).collect()
    }

    /// Whether `x`, `z` belongs to an atoll, or is a motu on the Leeward Islands' reefs.
    pub fn on_atoll(&self, x: f32, z: f32) -> bool {
        self.atoll_rim(x, z).is_some() || self.leeward_motu(x, z)
    }

    /// Metres from the Leeward Islands' barrier reef's crest at `x`, `z` (negative inside it),
    /// where the map has their reefs and `x`, `z` lies in their window.
    fn leeward_rim(&self, x: f32, z: f32) -> Option<f32> {
        let l = self.leeward.as_ref()?;
        let g = self.grid(x, z) - Vec2::new(l.col as f32, l.row as f32);
        if g.x < 0.0 || g.y < 0.0 || g.x > (l.width - 1) as f32 || g.y > (l.height - 1) as f32 {
            return None;
        }
        let (i, j) = ((g.x as usize).min(l.width - 2), (g.y as usize).min(l.height - 2));
        let (fx, fz) = (g.x - i as f32, g.y - j as f32);
        let at = |i: usize, j: usize| l.rim[j * l.width + i];
        let top = at(i, j) * (1.0 - fx) + at(i + 1, j) * fx;
        let bottom = at(i, j + 1) * (1.0 - fx) + at(i + 1, j + 1) * fx;
        Some(top * (1.0 - fz) + bottom * fz)
    }

    /// How much of `x`, `z` is a reef flat in the Leeward Islands' lagoons (0 to 1), where the
    /// map has them traced.
    fn leeward_flat(&self, x: f32, z: f32) -> Option<f32> {
        let l = self.leeward.as_ref().filter(|l| !l.flat.is_empty())?;
        let g = self.grid(x, z) - Vec2::new(l.col as f32, l.row as f32);
        if g.x < 0.0 || g.y < 0.0 || g.x > (l.width - 1) as f32 || g.y > (l.height - 1) as f32 {
            return None;
        }
        let (i, j) = ((g.x as usize).min(l.width - 2), (g.y as usize).min(l.height - 2));
        let (fx, fz) = (g.x - i as f32, g.y - j as f32);
        let at = |i: usize, j: usize| l.flat[j * l.width + i] as f32 / 255.0;
        let top = at(i, j) * (1.0 - fx) + at(i + 1, j) * fx;
        let bottom = at(i, j + 1) * (1.0 - fx) + at(i + 1, j + 1) * fx;
        Some(top * (1.0 - fz) + bottom * fz)
    }

    /// A lagoon's depth at `x`, `z` from its own fine grid (see [`FineDepth`]), where it has one.
    fn fine_depth(&self, x: f32, z: f32) -> Option<f32> {
        let f = self.leeward.as_ref()?.fine.as_ref()?;
        // (the map's grid as `lagoon_depth.py` counts it: a cell's middle at a half)
        let g = self.grid(x, z) + Vec2::splat(0.5);
        let (tc, tr) = ((g.x - f.col0) / f.col_step, (g.y - f.row0) / f.row_step);
        if tc < 0.0 || tr < 0.0 || tc >= (f.cols - 1) as f32 || tr >= (f.rows - 1) as f32 {
            return None;
        }
        let (i, j) = (tc as usize, tr as usize);
        let (fx, fz) = (tc - i as f32, tr - j as f32);
        let mut sum = 0.0;
        let mut weight = 0.0;
        for (di, dj, w) in [(0, 0, (1.0 - fx) * (1.0 - fz)), (1, 0, fx * (1.0 - fz)), (0, 1, (1.0 - fx) * fz), (1, 1, fx * fz)] {
            let v = f.data[(j + dj) * f.cols + i + di];
            if v != u16::MAX {
                sum += v as f32 / 100.0 * w;
                weight += w;
            }
        }
        (weight > 0.5).then(|| sum / weight)
    }

    /// Whether `x`, `z` is a motu's land on the Leeward Islands' reefs.
    fn leeward_motu(&self, x: f32, z: f32) -> bool {
        let Some(l) = self.leeward.as_ref() else { return false };
        let g = self.grid(x, z) + Vec2::splat(0.5) - Vec2::new(l.col as f32, l.row as f32);
        if g.x < 0.0 || g.y < 0.0 {
            return false;
        }
        let (i, j) = (g.x as usize, g.y as usize);
        i < l.width && j < l.height && l.motu[j * l.width + i] != 0
    }

    /// Where the coconuts stand on a motu, 0 to 1: old plantations gone wild and what the sea has
    /// sown, in groves, the native wood between them.
    pub fn grove(x: f32, z: f32) -> f32 {
        let n = fbm(x / 230.0 - 14.0, z / 230.0 + 6.0, 2) + 0.45 * fbm(x / 70.0 + 2.0, z / 70.0 - 9.0, 2);
        let t = ((n + 0.1) / 0.3).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How far `x`, `z` lies outside an atoll's ring, in metres (negative in its lagoon), if it
    /// is near one: the ring being the line its motus stand on, carried on through the gaps
    /// between them, as the reef is.
    fn atoll_rim(&self, x: f32, z: f32) -> Option<f32> {
        self.atolls.iter().find_map(|atoll| atoll.rim(Vec2::new(x, z)))
    }

    /// Metres from the reef crest at `x`, `z` at sea: negative inside it (in a lagoon),
    /// positive out on the ocean side. The fringing reef's `reef_distance` off the coast, or an
    /// atoll's ring, whose crest runs a little outside its motus.
    pub fn reef_offset(&self, x: f32, z: f32) -> f32 {
        if let Some(rim) = self.atoll_rim(x, z) {
            return rim - ATOLL_CREST;
        }
        self.coast_distance(x, z) - self.reef_distance(x, z)
    }

    /// Longitude and latitude of world `x`, `z`.
    pub fn lon_lat(&self, x: f32, z: f32) -> (f64, f64) {
        let half = self.half_extent();
        let (lon0, lat0, dlon, dlat) = self.geo;
        (lon0 + ((x + half.x) / self.east) as f64 * dlon, lat0 - ((z + half.y) / self.south) as f64 * dlat)
    }

    /// Logs the largest rivers (by catchment at the mouth) and the tallest waterfalls, with
    /// their positions, to check them against the map.
    fn report_rivers(&self) {
        let mut mouths: Vec<(f32, Vec2, usize)> = self
            .rivers
            .rivers
            .iter()
            // Only rivers that reach the sea: the others are tributaries
            .filter(|r| r.points.last().unwrap().level < 1.0)
            .map(|r| {
                let p = r.points.last().unwrap();
                (p.area, p.xz, r.points.len())
            })
            .collect();
        mouths.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (area, xz, n) in mouths.iter().take(12) {
            let (lon, lat) = self.lon_lat(xz.x, xz.y);
            println!("  river: {area:6.1} km2 at its end ({lat:.4}, {lon:.4}) world ({:.0}, {:.0}), {:.1} km", xz.x, xz.y, *n as f32 * 0.01);
        }
        let mut falls: Vec<&rivers::Fall> = self.rivers.falls.iter().collect();
        falls.sort_by(|a, b| b.drop.total_cmp(&a.drop));
        for f in falls.iter().take(12) {
            let (lon, lat) = self.lon_lat(f.top.x, f.top.z);
            println!(
                "  fall: {:4.0} m drop from {:4.0} m, catchment {:5.1} km2 ({lat:.4}, {lon:.4})",
                f.drop, f.top.y, f.area
            );
        }
        for lake in &self.rivers.lakes {
            let (i, j) = lake.cells[0];
            let half = self.half_extent();
            let (lon, lat) = self.lon_lat((i as f32 + 0.5) * self.east - half.x, (j as f32 + 0.5) * self.south - half.y);
            println!("  lake: level {:.0} m, {:.2} km2 ({lat:.4}, {lon:.4})", lake.level, lake.cells.len() as f32 * self.east * self.south / 1e6);
        }
    }

    /// From the grid's north-west corner to the world's origin, in metres (x, z): half the
    /// grid's size when Tahiti is the whole map.
    pub fn half_extent(&self) -> Vec2 {
        -self.corner
    }

    /// The elevation model, coarse, for shaders that need only the shape of the land (the
    /// weather's caps of cloud, `trade_wind_weather.wesl`): one texel per `step` cells, the
    /// highest of them (a cap must not cut a peak), metres over 2048 in a byte. With the map
    /// rectangle it covers: x, z of its north-west corner, its size.
    pub fn coarse_heights(&self, step: usize) -> (Image, Vec4) {
        let (w, h) = (self.width.div_ceil(step), self.height.div_ceil(step));
        let mut data = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let mut top = 0.0_f32;
                for jj in j * step..((j + 1) * step).min(self.height) {
                    for ii in i * step..((i + 1) * step).min(self.width) {
                        top = top.max(self.data[jj * self.width + ii]);
                    }
                }
                data.push(((top.max(0.0) / 2048.0).min(1.0) * 255.0).round() as u8);
            }
        }
        let mut image = Image::new(
            Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            data,
            TextureFormat::R8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        (image, Vec4::new(self.corner.x, self.corner.y, (w * step) as f32 * self.east, (h * step) as f32 * self.south))
    }

    /// Latitude and longitude of a world x, z (the inverse of [`Dem::world_at`]).
    pub fn lat_lon(&self, p: Vec2) -> (f64, f64) {
        let (lon0, lat0, dlon, dlat) = self.geo;
        let q = p - self.corner;
        (lat0 - (q.y / self.south) as f64 * dlat, lon0 + (q.x / self.east) as f64 * dlon)
    }

    /// World x, z of a latitude and longitude.
    pub fn world_at(&self, lat: f64, lon: f64) -> Vec2 {
        let (lon0, lat0, dlon, dlat) = self.geo;
        Vec2::new(((lon - lon0) / dlon) as f32 * self.east, ((lat0 - lat) / dlat) as f32 * self.south) + self.corner
    }

    /// Where the sand is white. Tahiti is a young volcano and its own beaches are black basalt
    /// sand (Lafayette, Pointe Venus, Papenoo and the east coast, Taharuu at Papara, Teahupoo,
    /// Tautira); coral sand, white, lies where a wide lagoon feeds the shore: the west coast
    /// from Punaauia to Paea (Toaroto, Vaiava at PK 18, Rohotu) and Maui beach on the south
    /// coast. Moorea, Tetiaroa and Maiao are white. Returns Tahiti's rectangle (min x, min z,
    /// max x, max z) and the white stretches inside it as circles (x, z, radius; 0 unused).
    pub fn sand_zones(&self) -> SandZones {
        let nw = self.world_at(-17.47, -149.66);
        let se = self.world_at(-17.93, -149.10);
        let spots: [(f64, f64, f32); 6] = [
            (-17.615, -149.618, 1900.0),
            (-17.640, -149.614, 1900.0),
            (-17.665, -149.602, 1900.0),
            (-17.690, -149.592, 1900.0),
            (-17.712, -149.586, 1700.0),
            (-17.776, -149.297, 900.0),
        ];
        let mut white = [Vec4::ZERO; 8];
        for (slot, (lat, lon, radius)) in white.iter_mut().zip(spots) {
            let p = self.world_at(lat, lon);
            *slot = Vec4::new(p.x, p.y, radius, 0.0);
        }
        SandZones { tahiti: Vec4::new(nw.x, nw.y, se.x, se.y), white }
    }

    /// 1 where the sand at `x`, `z` is white coral sand, 0 where it is black (as the terrain's
    /// shader works it out from [`Dem::sand_zones`]).
    pub fn white_sand(&self, x: f32, z: f32) -> f32 {
        let zones = self.sand_zones();
        let t = zones.tahiti;
        let inside = |a: f32, b: f32, v: f32| ((v - a) / 400.0).clamp(0.0, 1.0).min(((b - v) / 400.0).clamp(0.0, 1.0));
        let mut black = inside(t.x, t.z, x) * inside(t.y, t.w, z);
        for w in zones.white {
            if w.z > 0.0 {
                let d = Vec2::new(x - w.x, z - w.y).length() / w.z;
                let k = ((1.0 - d) / 0.35).clamp(0.0, 1.0);
                black *= 1.0 - k * k * (3.0 - 2.0 * k);
            }
        }
        1.0 - black
    }

    /// The grid's size in metres (x, z).
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width as f32 * self.east, self.height as f32 * self.south)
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

    /// The elevation model through a smooth (Catmull-Rom) interpolation: where the straight
    /// one draws a summit cell as a four-sided tent and a ridge as a row of them, this one
    /// draws a rounded top and a continuous crest.
    fn model_smooth(&self, x: f32, z: f32) -> f32 {
        let g = self.grid(x, z);
        let (w, h) = (self.width as i32, self.height as i32);
        let (i, j) = (g.x.floor() as i32, g.y.floor() as i32);
        let (fx, fz) = (g.x - i as f32, g.y - j as f32);
        let at = |i: i32, j: i32| self.data[(j.clamp(0, h - 1) * w + i.clamp(0, w - 1)) as usize];
        let cubic = |a: f32, b: f32, c: f32, d: f32, t: f32| {
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        };
        let row = |jj: i32| cubic(at(i - 1, jj), at(i, jj), at(i + 1, jj), at(i + 2, jj), fx);
        cubic(row(j - 1), row(j), row(j + 1), row(j + 2), fz)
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
        self.ground_at(x, z, 0.0)
    }

    /// The ground as a mesh with vertices `spacing` metres apart can hold it: relief finer
    /// than about two spacings is left out. Sampled at its vertices all the same, that relief
    /// is noise: a far mountain's skyline, drawn every 60 or 120 m, came out as a row of
    /// random spikes that changed with every level of detail.
    pub fn ground_at(&self, x: f32, z: f32, spacing: f32) -> f32 {
        // The shoreline from a signed distance (land positive), not the model's 30 m cells,
        // which drew low islands and points with stair-stepped edges; noise wobbles it so it
        // reads as a natural shore at any scale
        let wobble = (fbm(x / 45.0 + 17.0, z / 45.0 - 3.0, 3)) * 14.0 + fbm(x / 11.0, z / 11.0, 2) * 4.0;
        let signed = self.inland_distance(x, z) - self.coast_distance(x, z) + wobble;
        let shore = ((signed + 8.0) / 16.0).clamp(0.0, 1.0);
        let shore = shore * shore * (3.0 - 2.0 * shore);
        if shore < 1.0 {
            let sea = -self.sea_depth(x, z).max(0.4);
            let land = if self.model(x, z) > 0.5 { self.land_ground(x, z, spacing) } else { 0.6 };
            return sea + (land.max(0.4) - sea) * shore;
        }
        self.land_ground(x, z, spacing)
    }

    /// Where `x`, `z` lies about the still water's edge, by the sums [`Dem::ground_at`] lays the beach out with: a
    /// measure that is 0 on the edge and grows inland, about a metre a metre, and how much the ground rises there for
    /// each metre of it.
    fn about_the_edge(&self, x: f32, z: f32, spacing: f32) -> [f32; 2] {
        let wobble = (fbm(x / 45.0 + 17.0, z / 45.0 - 3.0, 3)) * 14.0 + fbm(x / 11.0, z / 11.0, 2) * 4.0;
        let signed = self.inland_distance(x, z) - self.coast_distance(x, z) + wobble;
        if signed.abs() > 70.0 {
            return [signed, 0.1];
        }
        let sea = -self.sea_depth(x, z).max(0.4);
        let land = (if self.model(x, z) > 0.5 { self.land_ground(x, z, spacing) } else { 0.6 }).max(0.4);
        // (the share of the way from the sea floor to the land at which it is level with the sea; and where along
        // the sixteen metres of beach that share is reached)
        let share = -sea / (land - sea);
        let t = 0.5 - ((1.0 - 2.0 * share).asin() / 3.0).sin();
        [signed - (16.0 * t - 8.0), (land - sea) * 6.0 * t * (1.0 - t) / 16.0]
    }

    /// The ground on land (see [`Dem::ground`]).
    fn land_ground(&self, x: f32, z: f32, spacing: f32) -> f32 {
        // How much of relief `wavelength` metres across a mesh of this spacing keeps: all of
        // it at four vertices a wave, none at two
        let keep = |wavelength: f32| {
            let t = ((spacing - wavelength * 0.25) / (wavelength * 0.25)).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        };
        let straight = self.model(x, z);
        let free = 1.0 - self.bilinear(&self.authored, x, z);
        // High ground through the smooth interpolation (see `model_smooth`): no tents on the
        // skyline. Not in the lowlands, where the rivers were found on the straight one
        let high_ground = ((straight - 200.0) / 250.0).clamp(0.0, 1.0) * free;
        let model = if high_ground > 0.0 {
            straight + (self.model_smooth(x, z) - straight) * high_ground
        } else {
            straight
        }
        .max(0.6);
        let slope = self.slope(x, z);
        let inland = self.inland_distance(x, z);
        // Beaches: a gentle rise over the first tens of metres
        let beach = (inland / 60.0).clamp(0.0, 1.0);
        // Detail: rolling relief everywhere, sharper and stronger on steep ground
        let rough = fbm(x / 140.0, z / 140.0, 5) * (2.0 + 10.0 * slope.min(1.5)) * keep(140.0);
        let fine = if keep(18.0) > 0.0 { fbm(x / 18.0 + 31.0, z / 18.0 - 7.0, 3) * (0.3 + 1.5 * slope.min(1.5)) * keep(18.0) } else { 0.0 };
        // The slopes carved by their water (`Dem::erosion`): gullies branching down every
        // slope, spurs and knife ridges between them; none on flat ground
        let steep = ((slope - 0.12) / 0.6).clamp(0.0, 1.0);
        let gullies = if steep > 0.0 { self.erosion(x, z, model, &keep) } else { 0.0 };
        // Valley floors are flat where a river runs: the detail fades towards its banks
        let clear = self.rivers.clearance(x, z);
        // Knife-edge crests: the model's 30 m cells round every ridge and summit off. Where the
        // ground stands above its surroundings (convex) and high, ridged noise (sharp creases
        // where plain noise is smooth) raises a crest with steep flanks, so tops come to an
        // edge or a point at any resolution
        let ring = 75.0;
        let around = (self.model(x + ring, z) + self.model(x - ring, z) + self.model(x, z + ring) + self.model(x, z - ring)) * 0.25;
        let convex = ((model - around) / 35.0).clamp(0.0, 1.0);
        let high = ((model - 250.0) / 400.0).clamp(0.0, 1.0);
        // (what these islands' skylines are made of, on photographs of Moorea's and Tahiti's
        // ridges: not needles but an edge of blunt basalt teeth, knobs and notches tens of
        // metres across, each steep-sided and round-topped under its scrub. So: one broad
        // crease for the knife edge, and on it knobs at two sizes, steep at the sides)
        let crest = if convex * high * free > 0.0 {
            let ridged = |px: f32, pz: f32, o: u32| {
                let n = fbm(px, pz, o);
                let r = 1.0 - crease(n * 2.2, spacing / 160.0).min(1.0);
                r * r
            };
            let knob = |size: f32, ox: f32, oz: f32| crowns(x + ox, z + oz, size).powf(0.6);
            // (each term less its own mean, so leaving one out moves nothing on average)
            // (the knobs along some stretches of a crest, not all: one every 23 m all along
            // read as a saw's teeth)
            let stretch = ((fbm(x / 260.0 - 17.0, z / 260.0 + 3.0, 2) + 0.05) / 0.2).clamp(0.0, 1.0);
            ((ridged(x / 160.0 + 3.0, z / 160.0 - 7.0, 3) * 20.0 - 5.0) * keep(160.0)
                + (knob(64.0, 13.0, -7.0) * 13.0 - 5.5) * keep(64.0) * (0.4 + 0.6 * stretch)
                + (knob(23.0, -5.0, 31.0) * 4.5 - 1.5) * keep(23.0) * stretch * 0.6)
                * convex * high * free
        } else {
            0.0
        };
        // Cliffs are stacks of lava flows: on steep ground the layers stand out as benches a
        // few metres high, risers between them, the same levels along the whole face
        let strata = if steep > 0.3 && free > 0.0 && keep(12.0) > 0.0 {
            let level = model / 13.0 + fbm(x / 400.0 - 2.0, z / 400.0 + 6.0, 2) * 1.5 + fbm(x / 130.0 + 5.0, z / 130.0 - 1.0, 2) * 1.2;
            // (on the summits' cones level layers made rings, a stack of stone round each one:
            // there they break off and fade, a few ledges here and there)
            let summits = ((model - 1500.0) / 400.0).clamp(0.0, 1.0);
            let kept = ((fbm(x / 60.0 - 9.0, z / 60.0 + 4.0, 2) - 0.1) / 0.15).clamp(0.0, 1.0);
            let broken = 1.0 - summits * (1.0 - 0.5 * kept);
            let f = level - level.floor();
            // (a riser over the first third of each layer, a bench over the rest)
            let step = (f / 0.35).min(1.0);
            let step = step * step * (3.0 - 2.0 * step);
            // (only where the face is steep enough to show them: on a vegetated slope of 40
            // degrees they read as a contour map's lines)
            // (and not along the crests: there each layer's step stood up as a tooth, and a
            // crest climbing through them was a saw)
            (step - f) * 13.0 * 0.32 * ((slope - 0.9) / 0.7).clamp(0.0, 1.0) * free * keep(12.0) * broken * (1.0 - 0.9 * convex)
        } else {
            0.0
        };
        // The high massif as the 30 m model cannot hold it, nor the radar it came from (its
        // steepest summits were holes in the survey, filled smooth: domes): every crest drawn
        // up into a knife edge (the ground standing above its surroundings raised, up to 35 m,
        // so its flanks steepen into it), and the slopes fluted by ravines a few hundred
        // metres apart and tens deep, spurs between them, as Tahiti's and Moorea's high
        // cones are on photographs
        let massif = if model > 650.0 && free > 0.0 {
            let smooth = |a: f32, b: f32, v: f32| {
                let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let knife = smooth(650.0, 1100.0, model) * (model - around).clamp(0.0, 35.0) * keep(150.0);
            // (the ravines of the high slopes are the erosion's, `Dem::erosion`)
            let ravines = 0.0;
            // On the summits, crags: ridged noise (sharp creases where plain noise is round),
            // fins and teeth of rock tens of metres high, and the notches between them
            let crags = if model > 1350.0 {
                let ridged = |px: f32, pz: f32, wavelength: f32| {
                    let r = 1.0 - crease(fbm(px, pz, 3) * 2.4, spacing / wavelength).min(1.0);
                    r * r * r
                };
                // (on the highest summits the same creases as teeth with notches cut between
                // them, so the summits keep their height and come to a saw-toothed crest)
                let level = 0.3 + 0.7 * smooth(1450.0, 2000.0, model);
                ((ridged(x / 230.0 - 4.0, z / 230.0 + 11.0, 230.0) - level) * 60.0 * keep(230.0) + (ridged(x / 85.0 + 7.0, z / 85.0 - 2.0, 85.0) - level) * 22.0 * keep(85.0))
                    * smooth(1350.0, 1750.0, model)
            } else {
                0.0
            };
            // (on the highest summits only cut into, never raised: the summits keep their height)
            let shape = knife + ravines;
            let shape = if shape > 0.0 { shape * (1.0 - 0.85 * smooth(1750.0, 2150.0, model)) } else { shape };
            // Up close on the summits, rough rock: knobs, cracks and steps a few metres high
            let rubble = if model > 1550.0 && keep(26.0) > 0.0 {
                let ridged = |px: f32, pz: f32| {
                    let r = 1.0 - (fbm(px, pz, 3) * 2.0).abs().min(1.0);
                    r * r
                };
                ((ridged(x / 26.0 + 3.0, z / 26.0 - 5.0) - 0.45) * 7.0 * keep(26.0) + (ridged(x / 9.0 - 1.0, z / 9.0 + 2.0) - 0.45) * 2.2 * keep(9.0))
                    * smooth(1550.0, 1900.0, model)
                    * slope.min(1.0)
            } else {
                0.0
            };
            (shape + crags + rubble) * free * clear
        } else {
            0.0
        };
        let massif = massif - self.arete(x, z, spacing) * free * clear;
        // Near the eye, on the scrub of the open crests and the walls (no tall canopy), the
        // thickets as relief (the shader's shading of them, made solid)
        let massif = if keep(6.0) > 0.0 && model > 400.0 && free > 0.0 {
            let open = 1.0 - (self.canopy_height(x, z) / 2.0).clamp(0.0, 1.0);
            let high = ((model - 400.0) / 250.0).clamp(0.0, 1.0);
            massif + self.thickets(x, z) * open * high * keep(6.0) * free * clear
        } else {
            massif
        };
        // Walls: chutes the rain has cut down every sheer face and the ribs of rock between them,
        // some thirty metres apart and smaller ones in those. The model's cells hold none of it,
        // nor do the faces shaped after photographs: they stood as smooth as plaster. (Noise on
        // the map: the steeper the face the taller it draws it out)
        let wall = ((slope - 0.8) / 0.7).clamp(0.0, 1.0);
        let flutes = if wall > 0.0 && keep(13.0) + keep(36.0) > 0.0 {
            let ridged = |px: f32, pz: f32, o: u32| {
                let r = 1.0 - (fbm(px, pz, o) * 2.3).abs().min(1.0);
                r * r
            };
            ((ridged(x / 36.0 + 8.0, z / 36.0 - 3.0, 2) - 0.42) * 15.0 * keep(36.0) + (ridged(x / 13.0 - 2.0, z / 13.0 + 9.0, 2) - 0.42) * 5.5 * keep(13.0)) * wall * wall * (0.5 + 0.5 * free)
        } else {
            0.0
        };
        let detail = (rough + fine + gullies + crest + strata + flutes) * beach * (0.25 + 0.75 * clear) + massif;
        // What 30 m cells cannot hold, down to a metre: hummocks, hollows and roots on land;
        // on the beach a berm where the waves stop, scalloped into cusps, and low dunes behind
        let hummocks = (fbm(x / 6.5 + 5.0, z / 6.5 - 3.0, 3) * 0.28 + fbm(x / 2.1, z / 2.1, 2) * 0.07)
            * ((inland - 40.0) / 60.0).clamp(0.0, 1.0);
        let cusps = 0.65 + 0.35 * (fbm(x / 22.0 + 9.0, z / 22.0, 2) * 2.4).sin();
        let berm = 0.55 * (-((inland - 11.0) / 5.0).powi(2)).exp() * cusps;
        let dunes = fbm(x / 11.0 - 4.0, z / 11.0 + 2.0, 3).max(0.0) * 0.9
            * (-((inland - 38.0) / 16.0).powi(2)).exp();
        let shore_detail = berm + dunes + hummocks;
        // The swash zone rises faster than the beach behind it
        let swash = (inland / 9.0).clamp(0.0, 1.0).sqrt() * 0.45;
        // Never below 30 cm on land (the swash zone excepted), or the sea shows through
        let g = ((model * (0.35 + 0.65 * beach) + detail).max(0.3 * beach) + shore_detail + swash * (1.0 - beach))
            .max(0.3 * beach + 0.1);
        // The foreshore, as the lidar survey of Tahiti's north-west shore has it (Litto3D 2015,
        // the natural stretches): the ground climbs about 1 in 9 from the waterline, a metre
        // and a half up some 12 m in, whatever stands behind. The elevation model's 30 m cells
        // know nothing of that: where a hill reaches the coast they made a bank of sand
        // several metres high falling straight into the sea, with no beach for a wave to run
        // up. So a ceiling over the first metres, lifting off steeply behind them
        // (behind it a backshore rising gently for 25 m more, then whatever the land does: a
        // bank lifting off at once made every beach a mound)
        let foreshore = 0.35 + 0.11 * inland.min(12.0) + 0.1 * (inland - 12.0).clamp(0.0, 25.0) + (inland - 37.0).max(0.0) * 0.5 + berm * 0.5;
        let g = g.min(foreshore.max(0.4));
        // River beds and lake floors cut in last
        let carved = self.rivers.carve(x, z, g);
        // Land stays above the sea, or the ocean shows through it in the sea texture's square
        // cells (a fan graded at a river mouth went below it)
        if carved.is_finite() { carved.max(0.3) } else { model }
    }

    /// How far to lower the ground at `x`, `z` below the model, in metres, so that its
    /// crests come to an edge (for a mesh of `spacing`: see [`Dem::ground_at`]). Tahiti's ridges
    /// are arêtes: a crest a few metres wide, walls falling from it at 50 to 70 degrees for
    /// hundreds of metres into the next valley. The 30 m model rounds every one into a broad
    /// back, and its summits, holes in the radar survey filled smooth, into domes: from the
    /// air the massif was a cluster of sugar loaves. So the ground under each crest is taken
    /// down, the more the nearer the crest, to nothing at the crest itself (which keeps its
    /// height) and nothing 200 m below it (the valleys are left as they are).
    ///
    /// How far below its crest a point lies comes from the model's slope and curvature across
    /// the crest (a parabola's: the slope across squared over twice the curvature), so no
    /// crest line need be found: the curvature's most convex direction is across the ridge,
    /// and the slope along a ridge does not count. On a dome both directions are convex, and
    /// both count.
    fn arete(&self, x: f32, z: f32, spacing: f32) -> f32 {
        const BELOW: f32 = 200.0;
        const STRENGTH: f32 = 1.4;
        let h = self.model(x, z);
        // (from 200 m: the spurs between the valleys come to edges low down too)
        let up = ((h - 200.0) / 350.0).clamp(0.0, 1.0);
        if up <= 0.0 {
            return 0.0;
        }
        let s = 45.0;
        let at = |dx: f32, dz: f32| self.model(x + dx * s, z + dz * s);
        let (e, w, n, so) = (at(1.0, 0.0), at(-1.0, 0.0), at(0.0, -1.0), at(0.0, 1.0));
        let g = Vec2::new(e - w, so - n) / (2.0 * s);
        let hxx = (e - 2.0 * h + w) / (s * s);
        let hzz = (so - 2.0 * h + n) / (s * s);
        let hxz = (at(1.0, 1.0) - at(1.0, -1.0) - at(-1.0, 1.0) + at(-1.0, -1.0)) / (4.0 * s * s);
        // The curvature's two directions: `l1` the most convex (most negative)
        let mean = 0.5 * (hxx + hzz);
        let spread = (0.25 * (hxx - hzz) * (hxx - hzz) + hxz * hxz).sqrt();
        let (l1, l2) = (mean - spread, mean + spread);
        // (convex across: anything flatter is a slope or a valley, left alone)
        if l1 > -2e-4 {
            return 0.0;
        }
        let e1 = if hxz.abs() > 1e-7 {
            Vec2::new(hxz, l1 - hxx).normalize_or(Vec2::X)
        } else if hxx < hzz {
            Vec2::X
        } else {
            Vec2::Y
        };
        let e2 = e1.perp();
        let below_1 = g.dot(e1).powi(2) / (2.0 * -l1);
        // (along a ridge the curvature is near zero, and its slope there is the ridge
        // climbing, not a flank: counted as the second direction is as convex as the first)
        let dome = ((l2 / l1 - 0.3) / 0.4).clamp(0.0, 1.0);
        let below_2 = if l2 < 0.0 { (g.dot(e2).powi(2) / (2.0 * -l2)).min(BELOW) } else { BELOW };
        let below = below_1 + dome * below_2;
        let t = below / BELOW;
        if t >= 1.0 {
            return 0.0;
        }
        // (the edge as sharp as the mesh can draw it: rounded over a spacing and a half
        // either side of the crest, by this crest's own curvature. Sharper, a crest running
        // across the mesh's grid touched a vertex every cell or two, and each stood up as a
        // tooth: a far ridge came out a comb, a near one a saw. The ground the bird meets is
        // rounded as the nearest mesh draws it)
        let reach = 1.5 * spacing.max(7.5);
        let soft = -l1 * reach * reach / (2.0 * BELOW);
        let edge = (t + soft).sqrt() - soft.sqrt();
        STRENGTH * BELOW * edge * (1.0 - t) * (1.0 - t) * up
    }

    /// The thickets of the crests' scrub as relief, metres about their mean: the photographed
    /// moss's cushions read 130 m a tile, as the terrain shader reads them for its thickets'
    /// light and shade (`plant_cover`: its read from above), each some 5 m across and up to
    /// a metre and a half high, so that near the eye a crest's line is lumpy with them.
    fn thickets(&self, x: f32, z: f32) -> f32 {
        const SIZE: usize = 2048;
        if self.moss.len() != SIZE * SIZE {
            return 0.0;
        }
        let u = ((0.97 * x - 13.0) / 130.0).rem_euclid(1.0) * SIZE as f32 - 0.5;
        let v = ((0.97 * z + 21.0) / 130.0).rem_euclid(1.0) * SIZE as f32 - 0.5;
        let (i, j) = (u.floor() as i64, v.floor() as i64);
        let (fu, fv) = (u - i as f32, v - j as f32);
        let at = |i: i64, j: i64| self.moss[(j.rem_euclid(SIZE as i64) as usize) * SIZE + i.rem_euclid(SIZE as i64) as usize] as f32 / 255.0;
        let top = at(i, j) + (at(i + 1, j) - at(i, j)) * fu;
        let bottom = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * fu;
        let h = top + (bottom - top) * fv;
        // (its mean is about 0.7; the cushions' tops rounder than their gaps)
        (h - 0.7) * 3.0
    }

    /// The slopes as their water carves them, metres about the model: gullies at five sizes,
    /// 420 m apart down to 26, each running down the slope as the larger ones have already
    /// shaped it, so the smaller branch into the larger as tributaries do (an erosion filter,
    /// after Rune Skovbo Johansen's, 2023, and Clay John's), with spurs and knife ridges between
    /// them; deeper the steeper the slope. As the photographs of Teahupo'o's and every Tahitian
    /// valley show, every slope fluted from crest to floor. (Before: gullies at three sizes all
    /// running straight down the model's 30 m slope, parallel stripes.) `keep` drops the sizes
    /// a mesh this coarse cannot hold.
    fn erosion(&self, x: f32, z: f32, model: f32, keep: &dyn Fn(f32) -> f32) -> f32 {
        // The model's slope, rise over run (from its 30 m cells)
        let d = 30.0;
        let mut grad = Vec2::new(self.model(x + d, z) - self.model(x - d, z), self.model(x, z + d) - self.model(x, z - d)) / (2.0 * d);
        // (less on the coastal flats, more up the mountains)
        let up = 0.45 + 0.55 * ((model - 60.0) / 500.0).clamp(0.0, 1.0);
        let mut h = 0.0;
        for (k, (wavelength, depth)) in [(420.0f32, 95.0f32), (210.0, 46.0), (105.0, 17.0), (52.0, 6.0), (26.0, 2.2)].into_iter().enumerate() {
            let kept = keep(wavelength);
            let slope = grad.length();
            if kept <= 0.0 || slope < 0.05 {
                break;
            }
            let (g, dg) = gully_gradient(x, z, -grad / slope, wavelength, 91 + k as i32 * 7);
            // (deeper the steeper: a gully is cut as deep as its slope lets the water run)
            let a = depth * ((slope - 0.1) / 0.9).clamp(0.0, 1.4) * up * kept;
            // (its mean, about -0.38, taken off: the ground neither raised nor lowered on average)
            h += a * (g + 0.38);
            grad += a * dg;
        }
        h
    }

    /// Direction straight down the elevation model's slope (unit, or zero on flat ground).
    pub fn downhill(&self, x: f32, z: f32) -> Vec2 {
        let d = 30.0;
        let dx = self.model(x + d, z) - self.model(x - d, z);
        let dz = self.model(x, z + d) - self.model(x, z - d);
        (-Vec2::new(dx, dz)).normalize_or_zero()
    }

    /// Water depth in metres at sea: a lagoon inside a fringing reef, passes in front of
    /// river mouths, then the outer slope down to deep ocean.
    pub fn sea_depth(&self, x: f32, z: f32) -> f32 {
        if let Some(rim) = self.atoll_rim(x, z) {
            return atoll_depth(rim, self.coast_distance(x, z), x, z);
        }
        let d = self.coast_distance(x, z);
        let reef = self.reef_distance(x, z);
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // How open the reef is here: 0, or up to 1 in a pass
        let pass = (self.pass_factor(x, z) - 1.0) / 4.0;
        // The Leeward Islands' lagoons as satellite pictures have them: the reef flats (white sand
        // and coral a metre or so down: the turquoise) where traced, and between them and the
        // shore the lagoon itself, 10 to 17 m deep, the deep blue round the high islands; shoaling
        // to every beach. (Their lagoons are far wider than Tahiti's, and their flats lie where
        // the pictures show them, not at a set share of the way out.)
        if d < reef && let Some(flat) = self.leeward_flat(x, z) {
            let inside = reef - d;
            // A lagoon's own depths, from a picture of it, where it has them: coral heads on its
            // flats finer than its texels, and shoaling to the beaches as below
            if let Some(fine) = self.fine_depth(x, z) {
                let heads = fbm(x / 38.0 + 4.0, z / 38.0, 3) * 0.22 * (1.0 - smooth(1.5, 4.0, fine));
                let shore = 0.25 + 0.05 * d + 0.0003 * d * d;
                let crest = 0.4 + 0.012 * inside;
                return (fine + heads).max(0.3).min(shore).min(crest.max(0.4));
            }
            let shallow = 0.6 + 0.5 * smooth(-0.3, 0.3, fbm(x / 210.0 - 3.0, z / 210.0 + 7.0, 2)) + 0.4 * smooth(0.0, 120.0, inside)
                - 0.35 * smooth(0.15, 0.45, fbm(x / 60.0 + 1.0, z / 60.0 - 5.0, 3));
            let deep = 10.5 + 3.0 * fbm(x / 420.0 + 1.0, z / 420.0 + 9.0, 2) + 4.0 * smooth(300.0, 1400.0, d.min(inside * 2.0));
            // Coral heads and holes on the flats' edges and in the lagoon
            let heads = fbm(x / 38.0 + 4.0, z / 38.0, 3) * 0.7 * flat;
            let lagoon = (deep + (shallow - deep) * flat + heads).max(0.3);
            // (to the beach: some 8 m down 100 m out, 1 m at 15)
            let shore = 0.25 + 0.05 * d + 0.0003 * d * d;
            // (and up to the crest from inside: the flat's last tens of metres)
            let crest = 0.4 + 0.012 * inside;
            return lagoon.min(shore).min(crest.max(0.4));
        }
        if d < reef {
            // A barrier reef's lagoon, from the shore out, as on Moorea and Tahiti (satellite
            // imagery, and the reef surveys' zones: fringing reef, channel, back reef, crest):
            // - a fringing reef against the shore, a metre of water over a flat;
            // - where the lagoon is wide enough, the channel: deep, dark blue water along
            //   the shore, deepest a third of the way out, coming and going along the coast;
            // - the back reef: a broad flat of pale sand and coral heads a metre or two
            //   down, the bright turquoise band, shoaling to the crest;
            // - passes: deep cuts from the open sea into the channel and the bays.
            // Depths from the lidar survey of the lagoon off Faa'a (Litto3D 2015): the reef
            // flat lies 0.8 to 1.7 m down (1.2 at its middle), its crest 0.3 to 0.8 m under
            // the surface; the channel is a trough, not a bowl, its floor nearly level. (The
            // survey's channel is 18 m deep with walls of some 50 m; drawn so, with the open
            // ocean's clear water, it was the deep sea's own navy in hard-edged bands round
            // every shore and motu. The picture wanted is a turquoise lagoon: the channel is
            // kept at 9 to 12 m, a blue-teal, its walls sloping over 150 m.)
            let t = d / reef;
            let inside = reef - d;
            let flat = 0.5 + 0.9 * smooth(0.0, 0.12, t) + 0.3 * smooth(0.3, 0.6, t) - 1.1 * smooth(-160.0, -25.0, -inside);
            let wide = smooth(380.0, 850.0, reef);
            let along = 0.35 + 0.65 * smooth(-0.25, 0.25, fbm(x / 1300.0 + 3.0, z / 1300.0 - 8.0, 2));
            // (its edges wander: bays and spurs of the flat, tens of metres across)
            let across = d + fbm(x / 170.0 - 6.0, z / 170.0 + 2.0, 3) * 70.0 * wide;
            let wall = 150.0;
            let trough = smooth(0.13 * reef, 0.13 * reef + wall, across) * (1.0 - smooth(0.47 * reef - wall, 0.47 * reef, across));
            let floor = 10.5 + 3.0 * fbm(x / 420.0 + 1.0, z / 420.0 + 9.0, 2);
            let channel = trough * wide * along * floor;
            // Coral heads standing off the sand, and holes in it
            let heads = fbm(x / 38.0 + 4.0, z / 38.0, 3) * 0.7 * smooth(0.15, 0.5, t) * (1.0 - trough);
            let lagoon = (flat + channel + heads).max(0.3);
            lagoon + (22.0 - lagoon).max(0.0) * pass * smooth(0.02, 0.2, t)
        } else {
            // Outside the crest, as the same survey has the fore reef: a ramp of spurs down
            // to 4 m over the first 55 m, then steepening, 8 m down at 90 m, 15 at 125, 30 at
            // 170, 46 at 250; then the island's flank falling away. A pass cuts a deep
            // channel through the crest
            let out = d - reef;
            let ramp = 0.5 + 3.5 * (out / 55.0).min(1.0).powf(1.4);
            let o = (out - 55.0).max(0.0);
            let fore = 0.05 * o.min(120.0) + (o.min(120.0) / 120.0).powi(2) * 20.0 + (o - 120.0).max(0.0) * 0.2
                + ((o - 200.0).max(0.0) / 400.0).powi(2) * 60.0;
            let slope = ramp + fore;
            slope.max(26.0 * pass.max(self.known_pass(x, z)))
        }
    }

    /// Distance from the coast to the reef crest, in metres.
    pub fn reef_distance(&self, x: f32, z: f32) -> f32 {
        // The Leeward Islands' reefs are where they are (see [`Leeward`]), their edge irregular
        // as below
        if let Some(rim) = self.leeward_rim(x, z) {
            return self.coast_distance(x, z) - rim + fbm(x / 170.0 + 13.0, z / 170.0 - 4.0, 3) * 70.0 + fbm(x / 40.0 - 2.0, z / 40.0 + 9.0, 2) * 18.0;
        }
        let made_up = 700.0 + 450.0 * fbm(x / 2500.0 + 5.0, z / 2500.0 - 3.0, 2);
        // At Teahupo'o the reef runs close in, about 400 m out (satellite imagery)
        // At Teahupo'o the reef's outer edge meets the pass close in (about 350 m out) and runs
        // out to sea away from it on both sides, so its breakers make a V opening seawards
        // (satellite imagery, and the photographs from over the pass)
        let teahupoo = Vec2::new(12_430.0, 16_675.0);
        let axis = Vec2::new(0.366, -0.930);
        let d = Vec2::new(x, z) - teahupoo;
        let lateral = (d.x * axis.y - d.y * axis.x).abs();
        let local = 330.0 + lateral * 2.6;
        let near = 1.0 - ((d.length() - 1500.0) / 2000.0).clamp(0.0, 1.0);
        let base = made_up + (local.min(made_up.max(local)) - made_up) * near;
        // An irregular edge: lobes of coral and indents, as on satellite imagery
        base + fbm(x / 170.0 + 13.0, z / 170.0 - 4.0, 3) * 70.0 + fbm(x / 40.0 - 2.0, z / 40.0 + 9.0, 2) * 18.0
    }

    /// Deeper lagoon (and an open reef) at passes, every few kilometres along the coast, and
    /// at the real passes of [`KNOWN_PASSES`].
    fn pass_factor(&self, x: f32, z: f32) -> f32 {
        let n = fbm(x / 1800.0 - 11.0, z / 1800.0 + 4.0, 2);
        // (none made up on the Leeward Islands' reefs, drawn as they are; where a lagoon's own
        // depths come up to its reef deep, the reef is open: a pass, as Bora Bora's Teavanui)
        let made_up = if self.leeward_flat(x, z).is_some() {
            let near_crest = self.leeward_rim(x, z).map_or(0.0, |rim| 1.0 - ((rim.abs() - 150.0) / 250.0).clamp(0.0, 1.0));
            let deep = self.fine_depth(x, z).map_or(0.0, |d| ((d - 5.0) / 6.0).clamp(0.0, 1.0));
            near_crest * deep
        } else {
            ((n - 0.32) / 0.1).clamp(0.0, 1.0)
        };
        1.0 + 4.0 * made_up.max(self.known_pass(x, z))
    }

    /// How hard the sea breaks on the shore at `x`, `z`, 0.22 to 1: a lap behind a barrier
    /// reef, surf where a pass lets the swell in (the river mouths, where Tahiti's black
    /// surf beaches are). The sea's shader takes the same from its texture's pass channel.
    pub fn surf(&self, x: f32, z: f32) -> f32 {
        0.22 + 0.78 * (self.pass_factor(x, z) - 1.0) / 4.0
    }

    /// How much `x`, `z` lies in one of the real passes (1 in its channel).
    fn known_pass(&self, x: f32, z: f32) -> f32 {
        let (lon0, lat0, dlon, dlat) = self.geo;
        let half = self.half_extent();
        let mut strength = 0.0f32;
        for &(_, lat, lon, radius) in KNOWN_PASSES {
            let px = ((lon - lon0) / dlon) as f32 * self.east - half.x;
            let pz = ((lat0 - lat) / dlat) as f32 * self.south - half.y;
            let d = Vec2::new(x - px, z - pz).length() / radius;
            strength = strength.max(1.0 - ((d - 0.6) / 0.4).clamp(0.0, 1.0));
        }
        strength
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
        // (Tahiti's coastal plain is wooded, gardens and palms, to within a few tens of metres of
        // the beach: a 400 m ramp left it open grass, which the low sun lit tan, a pale glow
        // along every distant coast)
        let model = self.model(x, z);
        // (a motu is a few hundred metres across, wooded to the edge of its beach)
        let inland = if self.on_atoll(x, z) { smooth(20.0, 62.0, self.inland_distance(x, z)) } else { smooth(30.0, 160.0, self.inland_distance(x, z)) };
        let slope = self.slope(x, z);
        // Trees hold on steep ground, Tahiti's valley walls are forest to the crest, but not
        // on the sheerest faces, and less the higher they stand (thin soil, wind, cloud): from
        // about 66 degrees in the lowlands, from 52 on the high walls, where ferns and moss
        // over the basalt's layers take over (the terrain shader's cliffs)
        let sheer = 2.2 - 0.9 * smooth(300.0, 1300.0, model);
        let cliffs = 1.0 - smooth(sheer, sheer + 1.1, slope);
        let clearings = smooth(-0.3, -0.1, fbm(x / 700.0 + 2.0, z / 700.0 + 9.0, 3) + 0.25 - 0.35 * (1.0 - inland));
        // No forest in river beds or lakes; none above the tree line (see `zone_height`); none
        // on the story's bare rock
        let tree_line = if model > 900.0 { 1.0 - self.summit(x, z) } else { 1.0 };
        // The narrow crests from 500 m up: scrub, not forest (wind, cloud, a soil a hand deep:
        // on photographs Moorea's crests, Mouaputa's at 830 m, are a mat of shrubs, ferns and
        // rosettes over rock, the forest below them on the flanks)
        let exposed = if model > 450.0 {
            let ring = 60.0;
            let around = (self.model(x + ring, z) + self.model(x - ring, z) + self.model(x, z + ring) + self.model(x, z - ring)) * 0.25;
            smooth(8.0, 30.0, model - around) * smooth(450.0, 750.0, model)
        } else {
            0.0
        };
        (inland * cliffs * clearings * self.rivers.clearance(x, z) * tree_line * (1.0 - 0.9 * exposed) * self.glade(x, z) * self.bare(x, z)).clamp(0.0, 1.0)
    }

    /// How much the ground at `x`, `z` is the open scrub of the crests and the walls, 0 to 1:
    /// high, with no tall canopy (the terrain shader's open ground). Ferns and rocks of the
    /// props layer are strewn on it.
    pub fn scrub(&self, x: f32, z: f32) -> f32 {
        let model = self.model(x, z);
        if model < 450.0 {
            return 0.0;
        }
        let open = 1.0 - (self.canopy_height(x, z) / 1.5).clamp(0.0, 1.0);
        open * ((model - 450.0) / 250.0).clamp(0.0, 1.0)
    }

    /// The forest's height here, in metres: the canopy's (24 m) times its cover times its
    /// stature (lower and lower up the mountain, see [`stature_at`]). What the terrain draws
    /// over the ground, and what the bird meets flying over the trees.
    pub fn canopy_height(&self, x: f32, z: f32) -> f32 {
        let cover = self.forest_cover(x, z);
        if cover <= 0.0 {
            return 0.0;
        }
        CANOPY_HEIGHT * cover * self.stature(x, z)
    }

    /// How tall the forest grows here, 0 to 1 of the lowland canopy (see [`stature_at`]).
    pub fn stature(&self, x: f32, z: f32) -> f32 {
        let model = self.model(x, z);
        if model < STATURE_FROM {
            // (on a motu's sand, in the salt wind, the wood is half as tall)
            return if self.on_atoll(x, z) { 0.56 } else { 1.0 };
        }
        stature_at(self.zone_height(x, z))
    }

    /// The height the vegetation's zones follow at `x`, `z`, in metres: the ground's own, made
    /// higher on exposed crests and spurs (wind and cloud: on Tahiti and Moorea the ridges are
    /// scrub and moss hundreds of metres below the forest in the ravines beside them) and
    /// lower in sheltered hollows, with a ragged edge (tongues of forest up the gullies).
    pub fn zone_height(&self, x: f32, z: f32) -> f32 {
        let model = self.model(x, z);
        if model < STATURE_FROM {
            return model;
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let ring = 75.0;
        let around = (self.model(x + ring, z) + self.model(x - ring, z) + self.model(x, z + ring) + self.model(x, z - ring)) * 0.25;
        let relief = ((model - around) / 35.0).clamp(-1.0, 1.0);
        let ragged = fbm(x / 110.0 + 8.0, z / 110.0 - 3.0, 3) + 0.5 * fbm(x / 31.0 - 2.0, z / 31.0 + 6.0, 2);
        model + relief.max(0.0) * 260.0 * smooth(450.0, 950.0, model) + relief.min(0.0) * 160.0 + ragged * 220.0
    }

    /// 0 on the story's bare rock ([`BARE`]), 1 elsewhere, ragged at its edge.
    pub fn bare(&self, x: f32, z: f32) -> f32 {
        let mut open = 1.0f32;
        for &(lat, lon, radius) in BARE {
            let c = self.world_at(lat, lon);
            let d = Vec2::new(x - c.x, z - c.y).length() / radius;
            let ragged = d + 0.3 * fbm(x / 14.0 - 5.0, z / 14.0 + 2.0, 3);
            open = open.min(((ragged - 0.7) / 0.3).clamp(0.0, 1.0));
        }
        open
    }

    /// 0 in the glades the story needs open, 1 elsewhere: the grassy flat behind the beach at
    /// the valley mouth inside the Hava'e pass, where the journey's canoe lands and its
    /// people settle (`journey.rs`).
    pub fn glade(&self, x: f32, z: f32) -> f32 {
        let mut open = 1.0f32;
        for &(lat, lon, radius) in GLADES {
            let c = self.world_at(lat, lon);
            let d = Vec2::new(x - c.x, z - c.y).length() / radius;
            // (a ragged edge: tongues of forest into the grass)
            let ragged = d + 0.25 * fbm(x / 28.0 + 3.0, z / 28.0 - 7.0, 3);
            open = open.min(((ragged - 0.75) / 0.25).clamp(0.0, 1.0));
        }
        open
    }

    /// How much `x`, `z` lies above the tree line, 0 to 1: the knife ridges and summits,
    /// where the cloud forest's last dwarf trees give way to scrub, ferns, moss and bare
    /// basalt in the wind and the cloud. Tahiti's tree line by height: tall lowland forest
    /// to some 500 m, montane forest lower and lower above, then the cloud forest of dwarf
    /// mossy trees (Metrosideros, Weinmannia, tree ferns) from about 1,000 m, and on the
    /// summits from about 1,800 m (Aorai, Orohena) a subalpine scrub over rock. The crests
    /// reach it lower (see [`Dem::zone_height`]).
    pub fn summit(&self, x: f32, z: f32) -> f32 {
        let model = self.model(x, z);
        if model < 900.0 {
            return 0.0;
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        smooth(TREE_LINE - 150.0, TREE_LINE + 80.0, self.zone_height(x, z))
    }

    /// Share of bare river sediment (fans at mouths and inlets, gravel bars) on the ground.
    pub fn mud(&self, x: f32, z: f32) -> f32 {
        let m = self.rivers.sediment(x, z);
        if m <= 0.0 {
            return 0.0;
        }
        // Not up the valley's walls, where the model rises steeply
        let flat = 1.0 - ((self.slope(x, z) - 0.25) / 0.2).clamp(0.0, 1.0);
        m * flat
    }

    /// Share of beach sand on the ground, 0 to 1: the shore band, and the sea floor next to it.
    pub fn sand(&self, x: f32, z: f32) -> f32 {
        if self.model(x, z) <= 0.5 {
            return 1.0;
        }
        let t = ((self.inland_distance(x, z) - 15.0) / 35.0).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }

    /// The sea floor at `x`, `z` (where the model is at or below the sea): its colour (sRGB)
    /// and how much of it is bare sand, 0 to 1. Pale sand in the lagoon, dark coral and rubble
    /// on the reef flat and crest, dark rock down the outer slope. The sand share goes to the
    /// shader (as the beach's does), which draws its grains and drifts where there is sand and
    /// leaves the coral and rock this colour.
    pub fn sea_floor(&self, x: f32, z: f32) -> (Vec3, f32) {
        // (satellite imagery of Moorea: the back reef is the lagoon's brightest band, white
        // sand under a metre or two of water, speckled with dark coral heads that thicken
        // into a brown pavement in the last tens of metres before the crest; the fringing
        // reef against the shore is darker, coral and weed; the channel's floor is sand)
        let depth = self.sea_depth(x, z);
        let coast = self.coast_distance(x, z);
        let width = self.reef_distance(x, z);
        let reef = self.reef_offset(x, z);
        // (in an atoll's lagoon, how far across from the motus' line to the middle: its back
        // reef against the ring, the lagoon's floor further in)
        let t = match self.atoll_rim(x, z) {
            Some(rim) => (1.0 - (-rim / 600.0).clamp(0.0, 1.0)).max(0.0),
            None => (coast / width.max(1.0)).clamp(0.0, 1.0),
        };
        // (off a black beach the floor is the same basalt sand, paler out in the lagoon
        // where the reef's own sand takes over)
        let white = self.white_sand(x, z).max(((coast - 60.0) / 240.0).clamp(0.0, 1.0));
        // (white coral sand: the lagoon's turquoise is the water over it, not a beige of its own)
        let sand = Vec3::new(0.2, 0.2, 0.19).lerp(Vec3::new(0.62, 0.61, 0.54), white) * (0.94 + 0.12 * fbm(x / 25.0, z / 25.0, 2));
        let coral = Vec3::new(0.13, 0.11, 0.07) * (0.7 + 0.6 * fbm(x / 9.0 + 3.0, z / 9.0, 3));
        let rock = Vec3::new(0.05, 0.055, 0.05);
        // Coral heads: scattered on the back reef, denser towards the crest
        let heads = fbm(x / 21.0 + 9.0, z / 21.0, 3) + 0.45 * fbm(x / 70.0 - 3.0, z / 70.0 + 5.0, 2);
        let scattered = ((heads - 0.38 + 0.3 * t) / 0.08).clamp(0.0, 1.0) * ((t - 0.4) / 0.2).clamp(0.0, 1.0);
        // The reef flat behind the crest: whole for its first tens of metres, then breaking up
        // into pieces of reef and rock, rubble and sand between, over the next 150 m (the user,
        // with a photograph over Punaauia's lagoon), and the fringing reef at the shore
        let band = ((reef + 170.0) / 140.0).clamp(0.0, 1.0);
        let pieces = fbm(x / 16.0 + 2.0, z / 16.0 - 6.0, 3) + 0.5 * fbm(x / 55.0 - 8.0, z / 55.0 + 1.0, 2);
        let pavement = (band * 1.6 - 0.55 + pieces * 1.4).clamp(0.0, 1.0) * ((reef + 170.0) / 30.0).clamp(0.0, 1.0);
        let atoll = self.atoll_rim(x, z).is_some();
        let fringe = if atoll { 0.0 } else { (1.0 - (t / 0.1).clamp(0.0, 1.0)) * ((fbm(x / 30.0, z / 30.0 + 7.0, 3) + 0.25) / 0.3).clamp(0.0, 1.0) * 0.7 };
        // (in an atoll's lagoon, its coral heads where its floor comes up near the surface)
        // (and not its shallows else: those are sand the swell has carried in, clean and white but for
        // a head here and there)
        let heads_up = if atoll && reef < -ATOLL_CREST - 150.0 { ((1.8 - depth) / 0.8).clamp(0.0, 1.0) * (patch_reefs(x, z) * 3.0).min(1.0) } else { 0.0 };
        let scattered = if atoll { scattered * ((reef + 330.0) / 160.0).clamp(0.12, 1.0) } else { scattered };
        // (fewer of them than the satellite pictures have: the user found the patches muddy. On the
        // Leeward Islands' broad lagoons, the heads sparse and the pavement only at the crest)
        let leeward = self.leeward_flat(x, z).is_some();
        let (scattered, pavement, fringe) = if leeward {
            (scattered * 0.25, pavement * ((reef + 60.0) / 40.0).clamp(0.0, 1.0), fringe * 0.3)
        } else {
            (scattered * 0.5, pavement, fringe * 0.5)
        };
        let living = scattered.max(pavement).max(fringe).max(heads_up);
        let bare = ((reef - 60.0) / 140.0).clamp(0.0, 1.0).max(((depth - 28.0) / 30.0).clamp(0.0, 1.0));
        let c = sand.lerp(coral, living).lerp(rock, bare);
        (c, (1.0 - living) * (1.0 - bare))
    }

    /// The ground's colour (sRGB) at `x`, `z`, before the canopy texture.
    fn colour(&self, x: f32, z: f32, normal: Vec3) -> Vec3 {
        let model = self.model(x, z);
        if model <= 0.5 {
            // Sea floor, seen through the water
            return self.sea_floor(x, z).0;
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let steep = 1.0 - normal.y;
        // Bare faces are mossy basalt, not grey stone
        let rock = Vec3::new(0.17, 0.20, 0.12);
        // The mean of the shader's sand texture, so the far beach matches the near one
        let sand = Vec3::new(0.21, 0.2, 0.19).lerp(Vec3::new(0.74, 0.70, 0.62), self.white_sand(x, z));
        // (an olive tropical grass, not lawn green)
        let grass = Vec3::new(0.16, 0.27, 0.07) * (0.9 + 0.2 * fbm(x / 60.0, z / 60.0, 2));
        // Rainforest canopy: a bright, yellowish green in the sun (the shader adds the crowns)
        // (brighter and greener than it was: the photographs' rainforest in the sun is a vivid
        // green, and the trees' own models, near, are as light)
        let forest = Vec3::new(0.075, 0.245, 0.035) * (0.85 + 0.3 * fbm(x / 300.0 + 3.0, z / 300.0, 3));
        let cover = self.forest_cover(x, z);
        let mut c = grass.lerp(forest, cover);
        // (the high crests: moss and scrub over dark basalt)
        let summit = self.summit(x, z);
        if summit > 0.0 {
            let scrub = Vec3::new(0.2, 0.26, 0.11).lerp(Vec3::new(0.19, 0.19, 0.16), (fbm(x / 9.0, z / 9.0 + 4.0, 3) + 0.2).clamp(0.0, 1.0));
            c = c.lerp(scrub, summit);
        }
        c = c.lerp(rock, smooth(0.6, 0.85, steep) * (1.0 - cover * 0.8));
        // Lake Vaihiria: a grassy flat at its outlet; at the inlet the river's delta, brown mud
        // and grey gravel in braided channels, with grass on the higher bars
        for lake in &self.rivers.known_lakes {
            let p = Vec2::new(x, z);
            let flat_enough = 1.0 - smooth(0.12, 0.3, steep);
            c = c.lerp(Vec3::new(0.30, 0.47, 0.14), lake.meadow(p) * flat_enough);
            let r = lake.radius_at(p);
            // The basin's shore is wet mud all round
            let shore = 1.0 - ((r - 0.97) / 0.12).clamp(0.0, 1.0);
            c = c.lerp(Vec3::new(0.25, 0.21, 0.17), shore);
        }
        let c = c.lerp(sand, self.sand(x, z));
        // River sediment, over beach sand too (its average colour; the shader draws it)
        c.lerp(Vec3::new(0.30, 0.26, 0.21), self.mud(x, z))
    }
}

/// The atolls on the map: name, latitude, longitude (degrees) of a point in its lagoon.
const KNOWN_ATOLLS: &[(&str, f64, f64)] = &[("Tetiaroa", -17.015, -149.566)];

/// Metres outside an atoll's motus to its reef crest, where the ocean's swell breaks.
const ATOLL_CREST: f32 = 120.0;

/// An atoll's ring: its middle, and in each of 72 directions round it how far out the motus
/// stand (on the reef, which runs on through the gaps between them: carried across a gap
/// from the motus either side).
pub struct Atoll {
    centre: Vec2,
    radius: [f32; 72],
    /// How far out to treat the sea round it as the atoll's.
    reach: f32,
}

impl Atoll {
    /// The ring round `near` (a point in the lagoon), from the land within 6 km of it.
    fn find(dem: &Dem, near: Vec2) -> Option<Self> {
        let mut land = Vec::new();
        for j in -120..=120 {
            for i in -120..=120 {
                let p = near + Vec2::new(i as f32, j as f32) * 50.0;
                if dem.model(p.x, p.y) > 0.5 {
                    land.push(p);
                }
            }
        }
        if land.len() < 20 {
            return None;
        }
        // (the middle of the ring's extent: its land's centroid leans towards its larger motus)
        let (lo, hi) = land.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let centre = (lo + hi) * 0.5;
        // The ring: the outline round all its motus (their convex hull; the reef runs from motu
        // to motu, and one long motu reaching into the lagoon must not pull it in), its
        // distance from the middle in each of 72 directions
        let mut points = land.clone();
        points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
        let mut hull: Vec<Vec2> = Vec::new();
        for pass in 0..2 {
            let start = hull.len();
            let ordered: Vec<Vec2> = if pass == 0 { points.clone() } else { points.iter().rev().copied().collect() };
            for p in ordered {
                while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                    hull.pop();
                }
                hull.push(p);
            }
            hull.pop();
        }
        let radius: [f32; 72] = std::array::from_fn(|k| {
            let angle = (k as f32 + 0.5) / 72.0 * std::f32::consts::TAU;
            let dir = Vec2::new(angle.cos(), angle.sin());
            // (where the ray from the middle leaves the outline)
            let mut best = 0.0f32;
            for e in 0..hull.len() {
                let (a, b) = (hull[e] - centre, hull[(e + 1) % hull.len()] - centre);
                let edge = b - a;
                let denom = dir.perp_dot(edge);
                if denom.abs() < 1e-6 {
                    continue;
                }
                let t = a.perp_dot(edge) / denom;
                let u = a.perp_dot(dir) / denom;
                if t > 0.0 && (0.0..=1.0).contains(&u) {
                    best = best.max(t);
                }
            }
            best
        });
        // (rounded: a reef bends from motu to motu, where the outline ran straight)
        let mut radius = radius;
        for _ in 0..3 {
            let r = radius;
            radius = std::array::from_fn(|k| (r[(k + 71) % 72] + 2.0 * r[k] + r[(k + 1) % 72]) * 0.25);
        }
        let reach = radius.iter().copied().fold(0.0, f32::max) + 1500.0;
        eprintln!("Tahiti: an atoll's ring found round ({:.0}, {:.0}), {:.1} to {:.1} km across.",
            centre.x, centre.y, 2.0 * radius.iter().copied().fold(f32::MAX, f32::min) / 1000.0, 2.0 * (reach - 1500.0) / 1000.0);
        Some(Self { centre, radius, reach })
    }

    /// See [`Dem::atoll_rim`].
    fn rim(&self, p: Vec2) -> Option<f32> {
        let d = p - self.centre;
        let distance = d.length();
        if distance > self.reach {
            return None;
        }
        // (the radii are measured in the middle of each 5 degree step)
        let a = ((d.y.atan2(d.x) / std::f32::consts::TAU).rem_euclid(1.0) * 72.0 - 0.5).rem_euclid(72.0);
        let k = a.floor() as usize % 72;
        let t = a - a.floor();
        let r = self.radius[k] + (self.radius[(k + 1) % 72] - self.radius[k]) * t;
        // (its edge wanders, in lobes and indents, as reefs do on satellite imagery)
        Some(distance - r + fbm(p.x / 320.0 + 5.0, p.y / 320.0 - 2.0, 3) * 90.0)
    }
}

/// Water depth by an atoll's ring, `rim` metres outside it (negative in its lagoon) and `coast`
/// metres from the nearest motu: as on Tetiaroa, a reef flat under half a metre to a metre of water
/// all along the ring and between its motus. Inside it lies what the swell has carried over it: an
/// apron of white sand some hundreds of metres wide and knee to waist deep, its edge in lobes, with
/// bars on it that are nearly dry, and tongues of it trailing off the motus' ends. From its edge the
/// floor goes down to a basin, pale sand 4 to 10 m deep, studded with coral heads that come up near
/// the surface. Outside, the crest, then the fore reef falling to the ocean as off Tahiti's reef.
fn atoll_depth(rim: f32, coast: f32, x: f32, z: f32) -> f32 {
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    if rim < 0.0 {
        let inside = -rim;
        // (the apron's edge: lobes a few hundred metres across, scallops on them)
        let edge = 430.0 + 420.0 * fbm(x / 520.0 + 3.0, z / 520.0 - 4.0, 2) + 130.0 * fbm(x / 120.0 - 8.0, z / 120.0 + 1.0, 2);
        let edge = edge.max(130.0);
        let floor = 4.6 + 3.4 * fbm(x / 900.0 + 7.0, z / 900.0 - 2.0, 2) + 3.6 * smooth(1000.0, 2400.0, inside);
        // On the apron: ripples of sand, bars nearly dry, the lanes between them waist deep
        let bars = fbm(x / 150.0 + 2.0, z / 95.0 - 6.0, 3);
        let apron = 0.55 + 0.75 * smooth(0.0, 1.0, inside / edge) - 0.95 * smooth(0.08, 0.34, bars) + 0.5 * smooth(0.0, -0.3, bars);
        let down = smooth(edge, edge + 260.0, inside);
        let open = apron.max(0.12) + (floor - apron.max(0.12)) * down;
        // (the sand along a motu's own beach, and the tongue off its end)
        let shore = 0.12 + coast * 0.012 + 0.00006 * coast * coast;
        let open = open.min(shore.max(0.12));
        (open - (open - 0.9).max(0.0) * patch_reefs(x, z) * smooth(edge + 60.0, edge + 320.0, inside)).max(0.12)
    } else if rim < ATOLL_CREST {
        0.5 + 0.3 * smooth(0.0, ATOLL_CREST, rim)
    } else {
        let out = rim - ATOLL_CREST;
        let ramp = 0.8 + 3.2 * (out / 55.0).min(1.0).powf(1.4);
        let o = (out - 55.0).max(0.0);
        ramp + 0.05 * o.min(120.0) + (o.min(120.0) / 120.0).powi(2) * 20.0 + (o - 120.0).max(0.0) * 0.25
            + ((o - 200.0).max(0.0) / 400.0).powi(2) * 60.0
    }
}

/// The patch reefs of an atoll's lagoon, 0 to 1: heads of coral rising to a metre under the surface,
/// in clusters.
fn patch_reefs(x: f32, z: f32) -> f32 {
    ((fbm(x / 45.0 + 3.0, z / 45.0 - 9.0, 3) - 0.18) / 0.14).clamp(0.0, 1.0) * ((fbm(x / 400.0 - 4.0, z / 400.0 + 1.0, 2) + 0.15) / 0.3).clamp(0.0, 1.0)
}

/// Real passes through the reef: name, latitude, longitude (degrees), radius (m). The
/// positions are approximate (public sources agree to a few hundred metres).
/// Glades kept clear of forest: latitude, longitude, radius in metres (see [`Dem::glade`]).
const GLADES: &[(f64, f64, f32)] = &[(-17.856137, -149.251059, 175.0)];

/// Bare rock the story needs (latitude, longitude, radius in metres): the black rock at the shore
/// of Tahiti's west coast where chapter 4 ends and chapter 5 dawns (`journey.rs` finds it as the
/// steepest ground a few metres up at the water's edge there, clear of rivers; the forest
/// covered the first spot it found, and the dawn under the trees was black).
pub const BARE: &[(f64, f64, f32)] = &[(-17.60274, -149.61398, 30.0), (-17.609825, -149.495237, 26.0)];

const KNOWN_PASSES: &[(&str, f64, f64, f32)] = &[
    // Hava'e pass, the Teahupo'o break, off the village (-17.8465, -149.267)
    // The Hava'e pass at Teahupo'o (-17.85983, -149.25263 on satellite imagery), a channel
    // through the reef running in to the shore along the photographs' line of sight
    ("Hava'e (Teahupo'o)", -17.85983, -149.25263, 300.0),
    ("Hava'e outer", -17.86235, -149.25367, 280.0),
    ("Hava'e channel", -17.85820, -149.25196, 380.0),
    // and the bay inside it, deep and dark in front of the village
    ("Hava'e bay", -17.85600, -149.25100, 520.0),
    // Moorea: the Tareu pass into Opunohu Bay, which the journey's canoe is led through
    ("Tareu outer", -17.4790, -149.8530, 320.0),
    ("Tareu", -17.4830, -149.8530, 320.0),
    ("Tareu inner", -17.4880, -149.8525, 380.0),
];

/// 0 to 1 per cell: where `height.r32` was edited away from `height_orig.r32` (if present),
/// spread over a few cells so the edits blend in.
/// Raises every sea cell (height 0.5 or less) not joined to the map's edge through sea cells to
/// just above the land threshold, a little above its lowest land neighbour's level is not
/// needed: the river tracing's priority flood drains it. Returns how many cells it raised.
fn fill_inland_sea(data: &mut [f32], w: usize, h: usize) -> usize {
    let mut ocean = vec![false; w * h];
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..w {
        stack.push(i);
        stack.push((h - 1) * w + i);
    }
    for j in 0..h {
        stack.push(j * w);
        stack.push(j * w + w - 1);
    }
    while let Some(k) = stack.pop() {
        if ocean[k] || data[k] > 0.5 {
            continue;
        }
        ocean[k] = true;
        let (i, j) = (k % w, k / w);
        if i > 0 { stack.push(k - 1); }
        if i + 1 < w { stack.push(k + 1); }
        if j > 0 { stack.push(k - w); }
        if j + 1 < h { stack.push(k + w); }
    }
    let mut count = 0;
    for k in 0..w * h {
        if data[k] <= 0.5 && !ocean[k] {
            data[k] = 0.8;
            count += 1;
        }
    }
    count
}

/// Finds the elevation model's interpolated voids (high ground with no relief at all, which
/// real summits never have) and adds ridged, erosion-like relief there, feathered over a few
/// cells into the measured ground around, and nothing within 150 m (less up to 600 m) of the cells edited to
/// match photographs (`height_orig.r32`). Returns how many cells it changed.
fn fill_voids(data: &mut [f32], raw: &[f32], w: usize, h: usize, east: f32, south: f32, folder: &std::path::Path) -> usize {
    let at = |d: &[f32], i: i32, j: i32| d[(j.clamp(0, h as i32 - 1) as usize) * w + i.clamp(0, w as i32 - 1) as usize];
    // Curvature on the model as read (the sharpening adds some to the voids too): real
    // ground here has a median of about 6 m per cell, the voids under 0.1 m but for creases
    // where their interpolated planes meet
    let mut lap = vec![0.0f32; w * h];
    for j in 1..h as i32 - 1 {
        for i in 1..w as i32 - 1 {
            let c = at(raw, i, j);
            lap[j as usize * w + i as usize] =
                (4.0 * c - at(raw, i - 1, j) - at(raw, i + 1, j) - at(raw, i, j - 1) - at(raw, i, j + 1)).abs();
        }
    }
    // A void: mean curvature over a 9 x 9 window under about 1.5 m, on high ground; eased in
    let r = 4i32;
    let mut weight = vec![0.0f32; w * h];
    for j in 0..h as i32 {
        for i in 0..w as i32 {
            // (above the coastal plains, which are smooth for real)
            if at(raw, i, j) < 60.0 {
                continue;
            }
            let mut sum = 0.0;
            for dj in -r..=r {
                for di in -r..=r {
                    sum += at(&lap, i + di, j + dj);
                }
            }
            let mean = sum / ((2 * r + 1) * (2 * r + 1)) as f32;
            // (a lake is level: no relief on water)
            let level = (at(raw, i - 3, j) - at(raw, i + 3, j)).abs() + (at(raw, i, j - 3) - at(raw, i, j + 3)).abs() < 0.05;
            let t = if level { 0.0 } else { ((2.5 - mean) / 1.2).clamp(0.0, 1.0) * ((at(raw, i, j) - 60.0) / 60.0).clamp(0.0, 1.0) };
            weight[j as usize * w + i as usize] = t * t * (3.0 - 2.0 * t);
        }
    }
    // Not near the photo-fitted cells
    if let Ok(bytes) = std::fs::read(folder.join("height_orig.r32")) {
        let orig: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        if orig.len() == data.len() {
            let keep = (600.0 / east.min(south)).ceil() as i32;
            for k in 0..w * h {
                if (raw[k] - orig[k]).abs() > 0.5 {
                    let (i, j) = ((k % w) as i32, (k / w) as i32);
                    for dj in -keep..=keep {
                        for di in -keep..=keep {
                            let (a, b) = (i + di, j + dj);
                            if a >= 0 && b >= 0 && a < w as i32 && b < h as i32 {
                                // (none within 150 m of a fitted cell, full by 600 m)
                                let d = ((di * di + dj * dj) as f32).sqrt() / keep as f32;
                                let m = &mut weight[b as usize * w + a as usize];
                                *m *= ((d - 0.25) / 0.75).clamp(0.0, 1.0);
                            }
                        }
                    }
                }
            }
        }
    }
    // The interpolation's planes meet in creases (the blocks' edges): smoothed out first, a
    // blur of about 400 m (three passes of a 15-cell box, rows then columns)
    let mut blurred = data.to_vec();
    let mut tmp = vec![0.0f32; w * h];
    let br = 7i32;
    for _ in 0..3 {
        for j in 0..h {
            for i in 0..w as i32 {
                let mut acc = 0.0;
                for d in -br..=br {
                    acc += blurred[j * w + (i + d).clamp(0, w as i32 - 1) as usize];
                }
                tmp[j * w + i as usize] = acc / (2 * br + 1) as f32;
            }
        }
        for j in 0..h as i32 {
            for i in 0..w {
                let mut acc = 0.0;
                for d in -br..=br {
                    acc += tmp[(j + d).clamp(0, h as i32 - 1) as usize * w + i];
                }
                blurred[j as usize * w + i] = acc / (2 * br + 1) as f32;
            }
        }
    }
    for k in 0..w * h {
        if weight[k] > 0.0 {
            data[k] += (blurred[k] - data[k]) * weight[k];
        }
    }
    // Ridged relief: sharp crests from the noise's zero crossings, 600 m down to 75 m, about
    // 220 m from crest to gully (as the measured ridges around), zero on average so the summit keeps its height
    let relief = |k: usize| {
        let (x, z) = ((k % w) as f32 * east, (k / w) as f32 * south);
        let mut sum = 0.0;
        let mut amplitude = 1.0;
        let mut wavelength = 600.0;
        for octave in 0..4 {
            // (each octave turned, so no lattice lines up with the model's grid)
            let a = octave as f32 * 0.9 + 0.4;
            let (rx, rz) = (x * a.cos() - z * a.sin(), x * a.sin() + z * a.cos());
            let n = value_noise(rx / wavelength + octave as f32 * 13.7, rz / wavelength - octave as f32 * 7.3);
            let ridge = 1.0 - (n * 2.0).abs();
            sum += amplitude * ridge * ridge;
            amplitude *= 0.5;
            wavelength *= 0.5;
        }
        sum / 1.875 * 220.0
    };
    // Zero on average over the voids, so the summits keep their measured heights
    let (mut total, mut count) = (0.0f64, 0.0f64);
    for k in 0..w * h {
        if weight[k] > 0.0 {
            total += (relief(k) * weight[k]) as f64;
            count += weight[k] as f64;
        }
    }
    let mean = if count > 0.0 { (total / count) as f32 } else { 0.0 };
    let mut changed = 0;
    for k in 0..w * h {
        let m = weight[k];
        if m > 0.0 {
            data[k] += (relief(k) - mean) * m;
            changed += 1;
        }
    }
    changed
}

/// The largest (or, with `min`, smallest) value within `radius` cells along each row, then
/// each column: a square neighbourhood's maximum or minimum, in time independent of the
/// radius (van Herk's running blocks).
fn neighbourhood(data: &[f32], w: usize, h: usize, radius: usize, min: bool) -> Vec<f32> {
    let pick = |a: f32, b: f32| if min { a.min(b) } else { a.max(b) };
    let pass = |src: &[f32], n: usize, count: usize, at: &dyn Fn(usize, usize) -> usize| -> Vec<f32> {
        let mut out = vec![0.0f32; src.len()];
        let k = 2 * radius + 1;
        let mut forward = vec![0.0f32; n];
        let mut backward = vec![0.0f32; n];
        for line in 0..count {
            for i in 0..n {
                let v = src[at(line, i)];
                forward[i] = if i % k == 0 { v } else { pick(forward[i - 1], v) };
            }
            for i in (0..n).rev() {
                let v = src[at(line, i)];
                backward[i] = if i % k == k - 1 || i == n - 1 { v } else { pick(backward[i + 1], v) };
            }
            for i in 0..n {
                let lo = i.saturating_sub(radius);
                let hi = (i + radius).min(n - 1);
                out[at(line, i)] = pick(backward[lo], forward[hi]);
            }
        }
        out
    };
    let rows = pass(data, w, h, &|line, i| line * w + i);
    pass(&rows, h, w, &|line, i| i * w + line)
}

/// A box blur `radius` cells wide, rows then columns.
fn box_blur(data: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let pass = |src: &[f32], n: usize, count: usize, at: &dyn Fn(usize, usize) -> usize| -> Vec<f32> {
        let mut out = vec![0.0f32; src.len()];
        for line in 0..count {
            let mut sum = 0.0f64;
            let mut seen = 0usize;
            for i in 0..=radius.min(n - 1) {
                sum += src[at(line, i)] as f64;
                seen += 1;
            }
            for i in 0..n {
                out[at(line, i)] = (sum / seen as f64) as f32;
                if i + radius + 1 < n {
                    sum += src[at(line, i + radius + 1)] as f64;
                    seen += 1;
                }
                if i >= radius {
                    sum -= src[at(line, i - radius)] as f64;
                    seen -= 1;
                }
            }
        }
        out
    };
    let rows = pass(data, w, h, &|line, i| line * w + i);
    pass(&rows, h, w, &|line, i| i * w + line)
}

/// The high ground's walls, as these islands have them: Tohivea, Mouaroa, the Diadème, the
/// heads of Tahiti's valleys rise out of their forest in walls of rock some hundreds of metres
/// high, 70 and 80 degrees, under a crown of scrub (photographs). The 30 m model draws them all
/// as slopes of 40 to 55 degrees from foot to top. So where the ground rises far above its
/// surroundings, each point's height between the low ground around it (within about a
/// kilometre) and the top above it (within some 450 m) is remapped: the lower slopes and the
/// crown gentler, the rise between them pressed into a wall in the upper part. Valley floors
/// and summits keep their heights. Not on the cells fitted to photographs. Returns how many
/// cells changed.
fn raise_walls(data: &mut [f32], w: usize, h: usize, east: f32, south: f32, authored: &[f32]) -> usize {
    let cell = 0.5 * (east + south);
    let land: Vec<f32> = data.iter().map(|&v| v.max(0.0)).collect();
    let base = box_blur(&neighbourhood(&land, w, h, (1000.0 / cell) as usize, true), w, h, (250.0 / cell) as usize);
    let top = box_blur(&neighbourhood(&land, w, h, (450.0 / cell) as usize, false), w, h, (150.0 / cell) as usize);
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // The wall: a steep sigmoid in the remapped height, centred in the upper part
    const CENTRE: f32 = 0.62;
    const STEEP: f32 = 7.0;
    let sigmoid = |t: f32| {
        let a = ((0.0 - CENTRE) * STEEP).tanh();
        let b = ((1.0 - CENTRE) * STEEP).tanh();
        (((t - CENTRE) * STEEP).tanh() - a) / (b - a)
    };
    let mut changed = 0;
    for i in 0..data.len() {
        let v = data[i];
        if v < 100.0 {
            continue;
        }
        let relief = top[i] - base[i];
        let strength = smooth(280.0, 600.0, relief) * (1.0 - authored[i]);
        if strength <= 0.0 {
            continue;
        }
        let t = ((v - base[i]) / relief.max(1.0)).clamp(0.0, 1.0);
        // (most of the rise in the wall, some left on the lower slopes; above the wall the
        // crown keeps the model's own shape, so it comes to its peak, not a mesa's flat top)
        let crown = 1.0 - smooth(CENTRE + 0.04, 1.0, t);
        let remapped = t + (sigmoid(t) - t) * 0.8 * strength * crown;
        let new = base[i] + remapped * relief;
        // (never above the top it was measured against, nor below the low ground)
        data[i] = new.clamp(base[i].min(v), top[i].max(v));
        changed += 1;
    }
    changed
}

fn authored_mask(folder: &std::path::Path, data: &[f32], w: usize, h: usize) -> Vec<f32> {
    let Ok(bytes) = std::fs::read(folder.join("height_orig.r32")) else {
        return vec![0.0; w * h];
    };
    let orig: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    if orig.len() != data.len() {
        return vec![0.0; w * h];
    }
    // Grow by 3 cells (from each edited cell out: they are few, the map's cells many)
    let mut out = vec![0.0f32; w * h];
    for (k, (a, b)) in data.iter().zip(&orig).enumerate() {
        if (a - b).abs() <= 0.5 {
            continue;
        }
        let (i, j) = ((k % w) as i32, (k / w) as i32);
        for dj in -3i32..=3 {
            for di in -3i32..=3 {
                let (a, b) = (i + di, j + dj);
                if a >= 0 && b >= 0 && a < w as i32 && b < h as i32 {
                    let d = ((di * di + dj * dj) as f32).sqrt();
                    let m = &mut out[b as usize * w + a as usize];
                    *m = m.max(1.0 - d / 4.0);
                }
            }
        }
    }
    out
}

/// Sharpens a heightfield: each land cell is pushed away from the average of its
/// surroundings (an unsharp mask, a Gaussian blur of 4 cells), more so the higher it
/// stands, so ridges sharpen into edges and peaks into points while the coast stays put.
fn sharpen(data: &[f32], w: usize, h: usize) -> Vec<f32> {
    let blur = |src: &[f32], sigma: f32| -> Vec<f32> {
        let r = (sigma * 2.5).ceil() as i32;
        let kernel: Vec<f32> = (-r..=r).map(|k| (-(k * k) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let total: f32 = kernel.iter().sum();
        // (rows shared out between threads: the Society Islands' map has 61 million cells)
        let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        let rows_per = h.div_ceil(threads);
        let kernel = &kernel;
        let mut tmp = vec![0.0f32; w * h];
        std::thread::scope(|scope| {
            for (t, part) in tmp.chunks_mut(w * rows_per).enumerate() {
                scope.spawn(move || {
                    for (k, v) in part.iter_mut().enumerate() {
                        let (i, j) = (k % w, t * rows_per + k / w);
                        let mut acc = 0.0;
                        for (t, k) in (-r..=r).zip(kernel) {
                            let x = (i as i32 + t).clamp(0, w as i32 - 1) as usize;
                            acc += src[j * w + x] * k;
                        }
                        *v = acc / total;
                    }
                });
            }
        });
        let tmp = &tmp;
        let mut out = vec![0.0f32; w * h];
        std::thread::scope(|scope| {
            for (t, part) in out.chunks_mut(w * rows_per).enumerate() {
                scope.spawn(move || {
                    for (k, v) in part.iter_mut().enumerate() {
                        let (i, j) = (k % w, t * rows_per + k / w);
                        let mut acc = 0.0;
                        for (t, k) in (-r..=r).zip(kernel) {
                            let y = (j as i32 + t).clamp(0, h as i32 - 1) as usize;
                            acc += tmp[y * w + i] * k;
                        }
                        *v = acc / total;
                    }
                });
            }
        });
        out
    };
    // Only the broad scale: a cell-sized one amplified the model's noise into rows of spikes
    let wide = blur(data, 4.0);
    data.iter()
        .enumerate()
        .map(|(k, &z)| {
            if z <= 0.5 {
                return z;
            }
            let high = ((z - 150.0) / 600.0).clamp(0.0, 1.0);
            let delta = (0.75 * high * (z - wide[k])).clamp(-80.0, 80.0);
            // Never down to the sea
            (z + delta).max((z * 0.6).max(1.0))
        })
        .collect()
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

/// `|v|` with its crease rounded as a mesh `share` of the noise's wavelength apart can draw it
/// (ridged noise's crease is sharper than any spacing: sampled every 30 or 60 m, a far ridge
/// of it came out a comb, a tooth wherever a vertex fell on the crease).
fn crease(v: f32, share: f32) -> f32 {
    let e = 1.2 * share;
    (v * v + e * e).sqrt() - e
}

/// Fractal value noise, about -0.5..0.5.
/// Gullies running down a slope (direction `downhill`), `spacing` metres apart: a sum of
/// stripes across the slope, each centred on a jittered grid point and faded with distance
/// from it (an erosion filter: Gabor kernels aligned with the flow), shaped so the crests
/// between gullies are sharp and their floors rounded. Returns about -1 (floor) to 0 (crest).
fn gully(x: f32, z: f32, downhill: Vec2, spacing: f32, seed: i32) -> f32 {
    let p = Vec2::new(x, z) / spacing;
    let cell = p.floor();
    let across = Vec2::new(-downhill.y, downhill.x);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for dj in -1..=1 {
        for di in -1..=1 {
            let c = cell + Vec2::new(di as f32, dj as f32);
            let (ci, cj) = (c.x as i32, c.y as i32);
            let centre = c + Vec2::new(hash2(ci + seed, cj), hash2(cj - seed, ci + 7));
            let d = p - centre;
            let w = (-d.length_squared() * 1.6).exp();
            let phase = hash2(ci * 3 + seed, cj * 5 - seed) * std::f32::consts::TAU;
            sum += w * (d.dot(across) * std::f32::consts::TAU + phase).cos();
            weight += w;
        }
    }
    let s = sum / weight.max(1e-4);
    // 0 at the crests, 1 in the floors
    // (clamped: rounding can take it just below 0, and a negative power is NaN, which as a
    // vertex height blacked out whole frames)
    let floor = (0.5 - 0.5 * s).clamp(0.0, 1.0);
    -floor.powf(1.6)
}

/// [`gully`] and its gradient, per metre (the way it rises), for the erosion filter: the
/// direction `downhill` held fixed, as the filter does.
fn gully_gradient(x: f32, z: f32, downhill: Vec2, spacing: f32, seed: i32) -> (f32, Vec2) {
    let p = Vec2::new(x, z) / spacing;
    let cell = p.floor();
    let across = Vec2::new(-downhill.y, downhill.x);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    let (mut dsum, mut dweight) = (Vec2::ZERO, Vec2::ZERO);
    for dj in -1..=1 {
        for di in -1..=1 {
            let c = cell + Vec2::new(di as f32, dj as f32);
            let (ci, cj) = (c.x as i32, c.y as i32);
            let centre = c + Vec2::new(hash2(ci + seed, cj), hash2(cj - seed, ci + 7));
            let d = p - centre;
            let w = (-d.length_squared() * 1.6).exp();
            let dw = d * (-3.2 * w);
            let phase = hash2(ci * 3 + seed, cj * 5 - seed) * std::f32::consts::TAU;
            let arg = d.dot(across) * std::f32::consts::TAU + phase;
            let (sin, cos) = arg.sin_cos();
            sum += w * cos;
            dsum += dw * cos - across * (std::f32::consts::TAU * sin * w);
            weight += w;
            dweight += dw;
        }
    }
    let weight = weight.max(1e-4);
    let s = sum / weight;
    let ds = (dsum - dweight * s) / weight;
    let floor = (0.5 - 0.5 * s).clamp(0.0, 1.0);
    let value = -floor.powf(1.6);
    let dvalue = if floor > 0.0 { ds * (0.8 * floor.powf(0.6)) } else { Vec2::ZERO };
    (value, dvalue / spacing)
}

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

/// A point of the terrain surface: height, the canopy's share (0 to 1) of the colour, the
/// ground under the canopy, and how far the point is moved sideways (x, z: see [`flutes`]).
type Surface = [f32; 5];

/// Sideways relief on bare, near-vertical faces, in metres (x, z). A height field cannot carve
/// a wall: 20 m of height on an 80 degree face moves it 3 m, and a cliff 200 m high across
/// one cell of the model came out as one smooth slab. Real faces here are fluted, ribs and
/// chutes running down them tens of metres apart (rain does it, as on any steep volcanic
/// island). So the mesh's points are pushed out and in along the fall line's horizontal, by
/// the same ribbing the gullies use, at two sizes.
///
/// What is planted there moves with it (`planting.rs`). Fading to nothing at a chunk's edges, where
/// neighbours at other levels of detail must meet.
pub fn flutes(dem: &Dem, x: f32, z: f32, spacing: f32) -> Vec2 {
    // (`FLUTES=0` turns them off)
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| super::env_or("FLUTES", 1u8) != 0) {
        return Vec2::ZERO;
    }
    let slope = dem.slope(x, z);
    if slope < 2.0 {
        return Vec2::ZERO;
    }
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let keep = |wavelength: f32| 1.0 - smooth(wavelength * 0.25, wavelength * 0.5, spacing);
    let size = Vec2::new(CHUNK as f32 * dem.east, CHUNK as f32 * dem.south);
    let local = ((Vec2::new(x, z) - dem.corner) / size).fract_gl();
    let edge = local.min(Vec2::ONE - local).min_element();
    let weight = smooth(2.0, 3.2, slope) * smooth(0.0, 0.05, edge) * (1.0 - dem.bilinear(&dem.authored, x, z));
    if weight <= 0.0 {
        return Vec2::ZERO;
    }
    let out = dem.downhill(x, z);
    // (not where the ground falls the other way close behind: the two sides of a thin crest were
    // carved through each other, and stood as spikes beside it)
    let behind = Vec2::new(x, z) - out * 26.0;
    let weight = weight * smooth(0.1, 0.7, dem.downhill(behind.x, behind.y).dot(out));
    if weight <= 0.0 {
        return Vec2::ZERO;
    }
    let ribs = (gully(x, z, out, 90.0, 51) + 0.45) * 12.0 * keep(90.0) + (gully(x, z, out, 34.0, 67) + 0.45) * 5.0 * keep(34.0);
    out * ribs * weight
}

/// The terrain surface a mesh with vertices `spacing` metres apart draws (see
/// [`Dem::ground_at`]): the ground plus, on forest, the canopy.
fn surface(dem: &Dem, x: f32, z: f32, lod: usize, spacing: f32) -> Surface {
    let ground = dem.ground_at(x, z, spacing);
    let shift = flutes(dem, x, z, spacing);
    let cover = dem.forest_cover(x, z);
    if cover <= 0.0 {
        return [ground, 0.0, ground, shift.x, shift.y];
    }
    let bumps = if lod <= CROWN_DETAIL_LOD {
        0.55 + 0.35 * crowns(x, z, 9.0) + 0.2 * crowns(x + 5.0, z - 3.0, 26.0)
    } else {
        0.78
    };
    // (lower up the mountain: see `stature_at`)
    [ground + CANOPY_HEIGHT * cover * bumps * dem.stature(x, z), cover * bumps, ground, shift.x, shift.y]
}

/// Metres between the vertices of a chunk at level `lod`.
fn lod_spacing(dem: &Dem, lod: usize) -> f32 {
    dem.east.max(dem.south) * (CHUNK as f32 / LOD_QUADS[lod] as f32)
}

/// Builds the mesh of chunk (`cx`, `cz`) at level `lod`.
fn chunk_mesh(dem: &Dem, cx: usize, cz: usize, lod: usize) -> Mesh {
    let half = dem.half_extent();
    let origin = Vec2::new(
        (cx * CHUNK) as f32 * dem.east - half.x,
        (cz * CHUNK) as f32 * dem.south - half.y,
    );
    let size = Vec2::new(CHUNK as f32 * dem.east, CHUNK as f32 * dem.south);
    let points = |lod: usize| {
        let (quads, spacing) = (LOD_QUADS[lod], lod_spacing(dem, lod));
        ground_points(dem, origin, size / quads as f32, quads + 1, 1, &|x, z| surface(dem, x, z, lod, spacing))
    };
    let fine = points(lod);
    let quads = LOD_QUADS[lod];
    // What the next level has at each of these points: every other one is its own, the rest lie on
    // its triangles' edges (each quad split along its b-c diagonal)
    let next = if lod + 1 < LOD_QUADS.len() {
        let coarse = points(lod + 1);
        let row = LOD_QUADS[lod + 1] + 1;
        let at = |i: usize, j: usize| coarse[j * row + i];
        (0..fine.len())
            .map(|k| {
                let (i, j) = (k % (quads + 1), k / (quads + 1));
                let (a, b) = (i / 2, j / 2);
                match (i % 2, j % 2) {
                    (0, 0) => at(a, b),
                    (1, 0) => at(a, b).towards(&at(a + 1, b), 0.5),
                    (0, _) => at(a, b).towards(&at(a, b + 1), 0.5),
                    _ => at(a + 1, b).towards(&at(a, b + 1), 0.5),
                }
            })
            .collect()
    } else {
        fine.clone()
    };
    grid_mesh(&fine, &next, quads, size / quads as f32, false)
}

/// What says to the terrain's vertex shader how a mesh goes over into the next level of detail
/// (`ground_level` in `trade_wind_ground.wesl`): the distance by which it has, in metres (0: there
/// is none), and how high its chunk's middle stands, as [`stream_terrain`] measures the distance.
fn level_tag(lod: usize, centre: f32) -> MeshTag {
    let until = LOD_DISTANCE.get(lod).map_or(0, |&d| d as u32);
    MeshTag::new(until | (((centre + 1000.0).clamp(1.0, 65_535.0) as u32) << 16))
}

/// Side of the fine terrain patch around the camera, in metres, and its quads along it.
const PATCH_SIZE: f32 = 600.0;
const PATCH_QUADS: usize = 480;
/// Width of the patch's border, over the chunks it lies among.
const PATCH_BORDER: f32 = 14.0;
/// How far from the camera the patch has gone over into the chunks' surface, in metres: nearer than
/// its border ever is (see [`update_patch`]). (At 112 m, over the last forty, the ground grew its
/// detail a second in front of a bird at 130 km/h)
const PATCH_UNTIL: u32 = 232;
/// Threads of its own that lay it out: among the forest's and the far ground's work it waited its
/// turn, and came when the camera was there already.
const PATCH_THREADS: usize = 6;

/// The surface the finest chunk level draws, at points of the fine patch: its triangles over the
/// level-0 lattice, so the patch can meet it exactly.
struct Lattice {
    /// The lattice's first point (in its own steps) and how many there are along a side.
    first: Vec2,
    side: usize,
    points: Vec<Ground>,
}

impl Lattice {
    fn new(dem: &Dem, origin: Vec2) -> Self {
        let half = dem.half_extent();
        let step = Vec2::new(dem.east, dem.south) * (CHUNK as f32 / LOD_QUADS[0] as f32);
        let first = ((origin + half) / step).floor() - 1.0;
        let side = (PATCH_SIZE / step.min_element()).ceil() as usize + 4;
        let spacing = lod_spacing(dem, 0);
        let points = ground_points(dem, first * step - half, step, side, PATCH_THREADS, &|x, z| surface(dem, x, z, 0, spacing));
        Self { first, side, points }
    }

    fn at(&self, dem: &Dem, p: Vec2) -> Ground {
        let step = Vec2::new(dem.east, dem.south) * (CHUNK as f32 / LOD_QUADS[0] as f32);
        let g = (p + dem.half_extent()) / step - self.first;
        let cell = g.floor();
        let f = g - cell;
        let at = |i: usize, j: usize| self.points[(cell.y as usize + j) * self.side + cell.x as usize + i];
        // The chunks split each quad along its b-c diagonal
        if f.x + f.y <= 1.0 {
            at(0, 0).between(&at(1, 0), &at(0, 1), f.x, f.y)
        } else {
            at(1, 1).between(&at(0, 1), &at(1, 0), 1.0 - f.x, 1.0 - f.y)
        }
    }
}

/// The ground over a square of the map as the chunks' two finest levels draw it. Their triangles
/// cut a narrow crest off, and what stands on it stood in the air beside it from a few hundred
/// metres on.
pub struct DrawnGround {
    /// For each level: the steps between its points, the first one (in steps), how many there are
    /// along a side, and their heights.
    levels: [(Vec2, Vec2, usize, Vec<f32>); 2],
    half: Vec2,
}

impl DrawnGround {
    pub fn new(dem: &Dem, corner: Vec2, side: f32) -> Self {
        let half = dem.half_extent();
        let levels = [0, 1].map(|lod| {
            let step = Vec2::new(dem.east, dem.south) * (CHUNK as f32 / LOD_QUADS[lod] as f32);
            let first = ((corner + half) / step).floor();
            let count = (side / step.min_element()).ceil() as usize + 2;
            let spacing = lod_spacing(dem, lod);
            let heights = (0..count * count)
                .map(|k| {
                    let p = (first + Vec2::new((k % count) as f32, (k / count) as f32)) * step - half;
                    dem.ground_at(p.x, p.y, spacing)
                })
                .collect();
            (step, first, count, heights)
        });
        Self { levels, half }
    }

    /// The lower of the two at `p`.
    pub fn lowest(&self, p: Vec2) -> f32 {
        let at = |(step, first, count, heights): &(Vec2, Vec2, usize, Vec<f32>)| {
            let g = ((p + self.half) / *step - *first).clamp(Vec2::ZERO, Vec2::splat(*count as f32 - 1.001));
            let (i, j) = (g.x as usize, g.y as usize);
            let f = g - Vec2::new(i as f32, j as f32);
            let h = |a: usize, b: usize| heights[(j + b) * count + i + a];
            // (each quad split along its b-c diagonal)
            if f.x + f.y <= 1.0 {
                h(0, 0) + (h(1, 0) - h(0, 0)) * f.x + (h(0, 1) - h(0, 0)) * f.y
            } else {
                h(1, 1) + (h(0, 1) - h(1, 1)) * (1.0 - f.x) + (h(1, 0) - h(1, 1)) * (1.0 - f.y)
            }
        };
        at(&self.levels[0]).min(at(&self.levels[1]))
    }
}

/// The land of the fine patch as the sea meets it, for the water's shader and the sand's: at each of its points how high
/// the ground is, how many metres inland of the still water's edge the point lies, how hard the sea breaks there (0 to 1)
/// and how steep the beach is at the water (`shore.wesl` in `bevy_fft`). None where there is no shore.
fn shore_map(dem: &Dem, origin: Vec2, points: &[Ground]) -> Option<Image> {
    let row = PATCH_QUADS + 1;
    let step = PATCH_SIZE / PATCH_QUADS as f32;
    let mut places = vec![[0.0f32; 2]; row * row];
    let rows = row.div_ceil(PATCH_THREADS);
    std::thread::scope(|scope| {
        for (t, part) in places.chunks_mut(rows * row).enumerate() {
            scope.spawn(move || {
                for (k, place) in part.iter_mut().enumerate() {
                    let p = origin + Vec2::new((k % row) as f32, (t * rows + k / row) as f32) * step;
                    *place = dem.about_the_edge(p.x, p.y, step);
                }
            });
        }
    });
    // (the coast comes from cells of thirty metres and turns corners where they meet: the water goes round them)
    let mut evened = vec![0.0f32; row * row];
    for _ in 0..3 {
        for (k, out) in evened.iter_mut().enumerate() {
            let (i, j) = (k % row, k / row);
            *out = (places[j * row + i.saturating_sub(1)][0] + 2.0 * places[k][0] + places[j * row + (i + 1).min(row - 1)][0]) * 0.25;
        }
        for (k, place) in places.iter_mut().enumerate() {
            let (i, j) = (k % row, k / row);
            place[0] = (evened[j.saturating_sub(1) * row + i] + 2.0 * evened[k] + evened[(j + 1).min(row - 1) * row + i]) * 0.25;
        }
    }
    let (mut lowest, mut highest) = (f32::MAX, f32::MIN);
    for place in &places {
        (lowest, highest) = (lowest.min(place[0]), highest.max(place[0]));
    }
    if lowest > 4.0 || highest < -30.0 {
        return None;
    }
    // (two maps side by side: that of the places, and on its right which way goes inland from each)
    let mut data = vec![[0.0f32; 4]; 2 * row * row];
    for (k, place) in places.iter().enumerate() {
        let (i, j) = (k % row, k / row);
        let at = |i: usize, j: usize| places[j * row + i][0];
        let (left, right, before, after) = (i.saturating_sub(1), (i + 1).min(row - 1), j.saturating_sub(1), (j + 1).min(row - 1));
        let way = Vec2::new((at(right, j) - at(left, j)) / (right - left) as f32, (at(i, after) - at(i, before)) / (after - before) as f32) / step;
        // (true metres: the measure grows faster where the shore's wobble runs with it, slower where against it)
        let pace = way.length().clamp(0.4, 2.5);
        let p = origin + Vec2::new(i as f32, j as f32) * step;
        let surf = if place[0].abs() < 60.0 { (dem.surf(p.x, p.y) - 0.22) / 0.78 } else { 0.0 };
        let up = way.normalize_or(Vec2::X);
        data[j * 2 * row + i] = [points[k].at.y - points[k].canopy, place[0] / pace, surf, place[1] * pace];
        data[j * 2 * row + row + i] = [up.x, up.y, 0.0, 0.0];
    }
    Some(Image::new(
        Extent3d { width: 2 * row as u32, height: row as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

/// The fine patch: the full surface at a metre's spacing, and the chunks' under it, which it has
/// become by some hundred metres from the camera.
fn patch_mesh(dem: &Dem, origin: Vec2) -> (Mesh, Option<Image>) {
    let step = Vec2::splat(PATCH_SIZE / PATCH_QUADS as f32);
    let mut fine = ground_points(dem, origin, step, PATCH_QUADS + 1, PATCH_THREADS, &|x, z| surface(dem, x, z, 0, step.x));
    let shore = shore_map(dem, origin, &fine);
    let lattice = Lattice::new(dem, origin);
    let mut next = Vec::with_capacity(fine.len());
    for (k, point) in fine.iter_mut().enumerate() {
        let (i, j) = (k % (PATCH_QUADS + 1), k / (PATCH_QUADS + 1));
        let mut coarse = lattice.at(dem, origin + Vec2::new(i as f32, j as f32) * step);
        // A couple of centimetres up at the border, where it overlaps the coarse surface
        let edge = i.min(j).min(PATCH_QUADS - i).min(PATCH_QUADS - j) as f32 * step.x;
        let lift = 0.03 * (1.0 - edge / PATCH_BORDER).clamp(0.0, 1.0);
        point.at.y += lift;
        coarse.at.y += lift;
        next.push(coarse);
    }
    (grid_mesh(&fine, &next, PATCH_QUADS, step, true), shore)
}

/// A point of the terrain as a mesh draws it.
#[derive(Clone, Copy, Default)]
struct Ground {
    at: Vec3,
    /// How far the canopy drawn on it stands over the ground.
    canopy: f32,
    /// How much of it is beach sand, or sediment (below 0).
    share: f32,
    colour: Vec4,
    normal: Vec3,
}

impl Ground {
    fn towards(&self, other: &Self, t: f32) -> Self {
        Self {
            at: self.at.lerp(other.at, t),
            canopy: self.canopy + (other.canopy - self.canopy) * t,
            share: self.share + (other.share - self.share) * t,
            colour: self.colour.lerp(other.colour, t),
            normal: self.normal.lerp(other.normal, t),
        }
    }

    /// A point of the triangle of these three, `u` of the way to the second and `v` to the third.
    fn between(&self, second: &Self, third: &Self, u: f32, v: f32) -> Self {
        let sum = |a: Vec3, b: Vec3, c: Vec3| a + (b - a) * u + (c - a) * v;
        let one = |a: f32, b: f32, c: f32| a + (b - a) * u + (c - a) * v;
        Self {
            at: sum(self.at, second.at, third.at),
            canopy: one(self.canopy, second.canopy, third.canopy),
            share: one(self.share, second.share, third.share),
            colour: self.colour + (second.colour - self.colour) * u + (third.colour - self.colour) * v,
            normal: sum(self.normal, second.normal, third.normal),
        }
    }
}

/// The terrain at `row` x `row` points `step` metres apart from `origin`; `sample` gives the
/// surface height, the canopy's share of the colour, the ground under it and how far the point is
/// moved sideways.
fn ground_points(
    dem: &Dem,
    origin: Vec2,
    step: Vec2,
    row: usize,
    threads: usize,
    sample: &(dyn Fn(f32, f32) -> Surface + Sync),
) -> Vec<Ground> {
    // Heights with a one-sample border, for normals
    let border = row + 2;
    let mut heights = vec![[0.0f32; 5]; border * border];
    let fill = |first: usize, part: &mut [Surface]| {
        for (k, out) in part.iter_mut().enumerate() {
            let (i, j) = (k % border, first + k / border);
            let p = origin + Vec2::new(i as f32 - 1.0, j as f32 - 1.0) * step;
            *out = sample(p.x, p.y);
        }
    };
    if threads > 1 {
        let rows = border.div_ceil(threads);
        std::thread::scope(|scope| {
            for (t, part) in heights.chunks_mut(rows * border).enumerate() {
                let fill = &fill;
                scope.spawn(move || fill(t * rows, part));
            }
        });
        let heights = &heights;
        let rows = row.div_ceil(threads);
        return std::thread::scope(|scope| {
            let parts: Vec<_> = (0..threads)
                .map(|t| scope.spawn(move || lit_points(dem, origin, step, row, heights, t * rows..((t + 1) * rows).min(row))))
                .collect();
            parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
        });
    }
    fill(0, &mut heights);
    lit_points(dem, origin, step, row, &heights, 0..row)
}

/// Some rows of [`ground_points`], from the heights at all of them and one more all round.
fn lit_points(dem: &Dem, origin: Vec2, step: Vec2, row: usize, heights: &[Surface], rows: std::ops::Range<usize>) -> Vec<Ground> {
    let border = row + 2;
    let mut points = Vec::with_capacity(row * rows.len());
    for j in rows {
        for i in 0..row {
            let p = origin + Vec2::new(i as f32, j as f32) * step;
            let [y, canopy, ground, shift_x, shift_z] = heights[(j + 1) * border + (i + 1)];
            // How far the canopy stands above the ground, for the shader to sink it near by,
            // and how much of the ground is beach sand, for the shader's sand detail
            // (mud as a negative share: sand and mud never meet)
            // (on the sea floor, the share of it that is bare sand: coral and rock keep the
            // colour `Dem::sea_floor` gives them, and the shader leaves them be)
            let floor = (dem.model(p.x, p.y) <= 0.5).then(|| dem.sea_floor(p.x, p.y));
            let sand = floor.map_or_else(|| dem.sand(p.x, p.y), |f| f.1);
            let mud = dem.mud(p.x, p.y);
            let share = if mud > sand { -mud } else { sand };
            // The normal from the points as they are drawn, moved sideways or not (see `flutes`)
            // (of the ground: with the canopy drawn on it, whose bumps are for far away, the
            // floor of the forest was lit as a field of domes, and their steep sides were rock)
            let point = |ii: usize, jj: usize| {
                let s = heights[jj * border + ii];
                Vec3::new((ii as f32 - 1.0) * step.x + s[3], s[2], (jj as f32 - 1.0) * step.y + s[4])
            };
            let east = point(i + 2, j + 1) - point(i, j + 1);
            let south = point(i + 1, j + 2) - point(i + 1, j);
            let normal = south.cross(east).normalize_or(Vec3::Y);
            let normal = if normal.y < 0.0 { -normal } else { normal };
            let mut c = floor.map_or_else(|| dem.colour(p.x, p.y, normal), |f| f.0);
            // Canopy: crowns lit on top, gaps dark, as much as there is forest (`canopy` is cover
            // times the crowns' bumps: at the forest's edge, where cover thins out and light
            // gets in, the old factor darkened the ground most, a dark band along every edge)
            if canopy > 0.0 {
                let cover = dem.forest_cover(p.x, p.y).max(1e-3);
                let bumps = (canopy / cover).min(1.2);
                c *= 1.0 + (0.45 + 0.8 * bumps * bumps - 1.0) * cover;
            }
            // The carving's light and shade: crests and spurs paler, gullies darker, from the
            // ground's curvature here (as every photograph of a Tahitian slope has it: what
            // draws the slopes' fluting from afar, with the sky's light falling into the gullies
            // less). At every level of detail, for the carving that level holds
            if floor.is_none() {
                let g = |ii: usize, jj: usize| heights[jj * border + ii][2];
                let (ci, cj) = (i + 1, j + 1);
                let here = g(ci, cj);
                let curvature = (g(ci + 1, cj) + g(ci - 1, cj) - 2.0 * here) / (step.x * step.x)
                    + (g(ci, cj + 1) + g(ci, cj - 1) - 2.0 * here) / (step.y * step.y);
                c *= (1.0 - curvature * 45.0).clamp(0.68, 1.3);
            }
            // Alpha (unused by the opaque material): height above the water a fan of sediment
            // runs into, over 1.5 m, for the shader's wet line
            let mut colour = Vec4::from_array(Color::srgb(c.x, c.y, c.z).to_linear().to_f32_array());
            if share < 0.0 {
                if let (_, Some((fan, _))) = dem.rivers.fan_at(p) {
                    colour.w = ((ground - fan.level) / 1.5).clamp(0.0, 1.0);
                }
            }
            // (on sand: how hard the sea breaks on this shore, for the shader's shore break)
            if share > 0.0 {
                colour.w = dem.surf(p.x, p.y);
            }
            points.push(Ground { at: Vec3::new(p.x + shift_x, y, p.y + shift_z), canopy: y - ground, share, colour, normal });
        }
    }
    points
}

/// Two numbers from 0 to 1 in one, 12 bits each, which an `f32` holds exactly: what something is
/// at a mesh's level of detail, and at the next (`here` and `next` in `trade_wind_ground.wesl`).
fn pair(here: f32, next: f32) -> f32 {
    let fixed = |v: f32| (v.clamp(0.0, 1.0) * 4095.0).round();
    fixed(here) + fixed(next) * 4096.0
}

/// A terrain mesh of `quads` x `quads` from its points and what the next level of detail has at
/// each of them, for the vertex shader to go over into it with distance: no level is ever
/// exchanged for another that looks different. (`patch`: the fine patch around the camera)
fn grid_mesh(here: &[Ground], next: &[Ground], quads: usize, step: Vec2, patch: bool) -> Mesh {
    let row = quads + 1;
    let (mut positions, mut normals, mut colours, mut uvs, mut covers) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (a, b) in here.iter().zip(next) {
        positions.push(a.at.to_array());
        // (this level's normal and the next's, x and z of each, for the vertex shader to go over from the one to the other
        // as it does with the positions: the normal it had of its own changed at once where a level took over, and the
        // fine patch came in over a mountain's whole face at once, other slopes, other light, other rock)
        let packed = |n: Vec3| {
            let n = n.normalize_or(Vec3::Y);
            (n.x * 0.5 + 0.5, n.z * 0.5 + 0.5)
        };
        let ((ax, az), (bx, bz)) = (packed(a.normal), packed(b.normal));
        normals.push([pair(ax, bx), pair(az, bz), 0.0]);
        colours.push([0, 1, 2, 3].map(|k| pair((a.colour[k] * 0.5).max(0.0).sqrt(), (b.colour[k] * 0.5).max(0.0).sqrt())));
        // (sideways 32 m each way at most: `flutes`)
        let aside = (b.at - a.at) / 64.0 + 0.5;
        uvs.push([b.at.y - a.at.y, pair(aside.x, aside.z)]);
        // (below 0: the patch)
        let canopy = pair(a.canopy / 32.0, b.canopy / 32.0) + 1.0;
        covers.push([if patch { -canopy } else { canopy }, pair(a.share * 0.5 + 0.5, b.share * 0.5 + 0.5)]);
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
            covers.push(covers[v]);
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
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, covers)
        .with_inserted_indices(Indices::U32(indices))
}

/// Distances in metres over which the terrain's canopy rises from the ground, around the
/// camera, where real trees take over.
/// (follows [`tree_radius`]: the canopy is full again just past the last real trees)
pub fn canopy_fade() -> (f32, f32) {
    let r = tree_radius();
    // (over the last few hundred metres of the real trees: no line where they end)
    (r - 350.0_f32.min(r * 0.4), r + 10.0)
}

/// The terrain material: [`StandardMaterial`] with the canopy sinking near the camera.
pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct TerrainExtension {
    /// x, y: [`canopy_fade`]; z, w: where the lower canopy among the trees would rise.
    #[uniform(100)]
    pub fade: Vec4,
    /// Beach sand (Poly Haven's CC0 `sand_03`): albedo, OpenGL normal, AO/roughness/metal.
    #[texture(101)]
    #[sampler(102)]
    pub sand_albedo: Handle<Image>,
    #[texture(103)]
    pub sand_normal: Handle<Image>,
    #[texture(105)]
    pub sand_arm: Handle<Image>,
    /// x, z of the bake's north-west corner, metres per texel east and south.
    #[uniform(107)]
    pub bake_grid: Vec4,
    /// [`lighting_bake`]: normal x, z, sun, sky.
    #[texture(108)]
    #[sampler(109)]
    pub bake: Handle<Image>,
    /// Baked bounce light (see `bounce_bake`).
    #[texture(123)]
    pub bounce: Handle<Image>,
    /// The fine patch's inner rectangle (min x, min z, max x, max z): the chunks bury their
    /// vertices inside it, under the patch.
    #[uniform(110)]
    pub patch: Vec4,
    /// River sediment (Poly Haven's CC0 `brown_mud_03` and `ganges_river_pebbles`): albedo,
    /// OpenGL normal, AO/roughness/metal of each.
    #[texture(111)]
    #[sampler(112)]
    pub mud_albedo: Handle<Image>,
    #[texture(113)]
    pub mud_normal: Handle<Image>,
    #[texture(115)]
    pub gravel_albedo: Handle<Image>,
    #[texture(117)]
    pub gravel_normal: Handle<Image>,
    #[texture(119)]
    pub gravel_arm: Handle<Image>,
    /// The rainforest floor near the camera (leaf litter; height in the albedo's alpha).
    #[texture(121)]
    pub floor_albedo: Handle<Image>,
    #[texture(122)]
    pub floor_normal: Handle<Image>,
    /// x, y: map coordinates of the render origin (see `origin.rs`), for what is fixed to the map.
    #[uniform(124)]
    pub origin: Vec4,
    /// The mountains' photographed moss, rock and lichen rock (ambientCG's Moss002 and Rock012,
    /// Poly Haven's mossy_rock, all CC0; `docs/trade_wind/mountain_textures.py`): colour with
    /// height in alpha, and OpenGL normal with occlusion in alpha, one array layer each.
    #[texture(127, dimension = "2d_array")]
    #[sampler(128)]
    pub mountain_colour: Handle<Image>,
    #[texture(129, dimension = "2d_array")]
    pub mountain_normal: Handle<Image>,
    /// The foliage tiles, as on the trees: what grows on the ground between them.
    #[texture(133, dimension = "2d_array")]
    pub tile_albedo: Handle<Image>,
    #[texture(134, dimension = "2d_array")]
    pub tile_normal: Handle<Image>,
    /// The clouds' shade (`cumulus::SHADE_MAP`).
    #[texture(135, dimension = "2d_array")]
    pub cloud_shades: Handle<Image>,
    /// The foam's pattern (`sea::FOAM_MAP`), for the swash.
    #[texture(136)]
    pub foam: Handle<Image>,
    /// The forest's shade (`canopy_shade::SHADE_MAP`).
    #[texture(137, dimension = "2d_array")]
    pub canopy_shades: Handle<Image>,
    /// The light from voxels (`voxel_light.rs`).
    #[texture(138, dimension = "2d_array")]
    pub voxel_ground: Handle<Image>,
    #[texture(139, dimension = "3d")]
    pub voxel_sunlit: Handle<Image>,
    #[texture(140, dimension = "3d")]
    pub voxel_sky: Handle<Image>,
    /// The land as the sea meets it ([`shore_map`]), and where it lies: x, z of its first point, metres between them,
    /// how many along a side (0: there is none).
    #[texture(141, sample_type = "float", filterable = false)]
    pub shore_map: Option<Handle<Image>>,
    #[uniform(142)]
    pub shore_rect: Vec4,
    /// What the bird left in the sand ([`SandMarks`]).
    #[uniform(125)]
    pub marks: SandMarkList,
    /// Where the sand is white and where black ([`Dem::sand_zones`]), in map coordinates.
    #[uniform(126)]
    pub sand_zones: SandZones,
    /// The land's relief and light around the camera (`relief.rs`), finer and coarser.
    #[texture(130)]
    #[sampler(132)]
    pub relief_near: Handle<Image>,
    #[texture(131)]
    pub relief_far: Handle<Image>,
}

/// See [`Dem::sand_zones`].
#[derive(Clone, ShaderType)]
pub struct SandZones {
    pub tahiti: Vec4,
    pub white: [Vec4; 8],
}

/// The most marks the sand keeps: the oldest go as new ones are made.
pub const SAND_MARKS: usize = 64;

/// [`SandMarks`] as the terrain's shader reads them, in render coordinates: `bounds` a circle
/// round them all (x, z, radius) and their number; each x, z, heading angle, kind.
#[derive(Clone, ShaderType)]
pub struct SandMarkList {
    pub bounds: Vec4,
    pub items: [Vec4; SAND_MARKS],
}

impl Default for SandMarkList {
    fn default() -> Self {
        Self { bounds: Vec4::ZERO, items: [Vec4::ZERO; SAND_MARKS] }
    }
}

/// What the bird leaves in the sand, drawn by the terrain's shader (`sand_marks` there): map
/// x, z, the angle of the bird's heading, and the kind (1 the hollow where it lay, 2 a push
/// along on its belly with the feet's prints either side, 3 the feet's prints of a landing or
/// a takeoff).
#[derive(Resource, Default)]
pub struct SandMarks {
    marks: std::collections::VecDeque<Vec4>,
    changed: bool,
}

impl SandMarks {
    pub const HOLLOW: f32 = 1.0;
    pub const PUSH: f32 = 2.0;
    pub const FEET: f32 = 3.0;

    /// A mark at map position `at` (x, z), the bird heading along `heading` (x, z).
    pub fn press(&mut self, at: Vec2, heading: Vec2, kind: f32) {
        if self.marks.len() == SAND_MARKS {
            self.marks.pop_front();
        }
        self.marks.push_back(Vec4::new(at.x, at.y, heading.y.atan2(heading.x), kind));
        self.changed = true;
    }
}

/// Hands the marks to the terrain's material when one was made or the origin moved.
pub fn apply_sand_marks(
    mut marks: ResMut<SandMarks>,
    origin: Res<MapOrigin>,
    mut terrain: ResMut<Assets<TerrainMaterial>>,
    mut applied: Local<Option<Vec2>>,
) {
    if marks.marks.is_empty() || (!marks.changed && *applied == Some(origin.offset)) {
        return;
    }
    marks.changed = false;
    *applied = Some(origin.offset);
    let mut list = SandMarkList::default();
    let o = origin.offset;
    let mut centre = Vec2::ZERO;
    for (slot, m) in list.items.iter_mut().zip(&marks.marks) {
        *slot = Vec4::new(m.x - o.x, m.y - o.y, m.z, m.w);
        centre += slot.xy();
    }
    centre /= marks.marks.len() as f32;
    let radius = list.items[..marks.marks.len()].iter().map(|m| m.xy().distance(centre)).fold(0.0, f32::max) + 0.7;
    list.bounds = Vec4::new(centre.x, centre.y, radius, marks.marks.len() as f32);
    let ids: Vec<_> = terrain.ids().collect();
    for id in ids {
        if let Some(mut m) = terrain.get_mut(id) {
            m.extension.marks = list.clone();
        }
    }
}

impl MaterialExtension for TerrainExtension {
    fn vertex_shader() -> ShaderRef {
        "shaders/trade_wind_terrain.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/trade_wind_terrain_prepass.wesl".into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/trade_wind_terrain_prepass.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_terrain_fragment.wesl".into()
    }
}

/// The lighting bakes redone for a sun that has moved (the journey's days): ask by setting
/// `wanted` (the direction towards the sun, map axes). Baked on a worker thread, a few
/// seconds, then written into the images the terrain and the trees already hold.
#[derive(Resource, Default)]
pub struct SunBake {
    pub wanted: Option<Vec3>,
    /// A sun likely to be wanted next (free flight's other hour, while the title is up): baked
    /// when nothing else is to be, into the spare, so that it is swapped in at once. (Baked
    /// only when the flight had begun, the island stood black under the midday sun, in the
    /// sunset's shadows, for its first five seconds)
    pub ahead: Option<Vec3>,
    baked: Option<Vec3>,
    task: Option<Task<(Vec3, Vec<u8>, Vec<u8>)>>,
    /// Whether the bake under way is for [`Self::ahead`].
    task_is_ahead: bool,
    /// The bakes last replaced, kept to swap back at once (free flight's sunset and midday,
    /// each with its own): their sun, the ground's bake and the bounce's.
    spare: Option<(Vec3, Vec<u8>, Vec<u8>)>,
}

impl SunBake {
    /// The sun the bakes in use were made for, once one was made here.
    pub fn baked(&self) -> Option<Vec3> {
        self.baked
    }
    /// The bakes made at load were for `towards` (the sun the island was spawned with).
    pub fn made_for(&mut self, towards: Vec3) {
        self.baked.get_or_insert(towards);
    }
}

/// Puts bakes for one sun into the images the terrain, the trees, the grass and the water hold,
/// keeping those they replace (made for `was`) as the spare.
fn install_bake(state: &mut SunBake, bake: &TreeBake, calm: Option<&FftCalm>, images: &mut Assets<Image>, sun: Vec3, ground: Vec<u8>, bounce: Vec<u8>) {
    // The land's shadow on the water goes with it (the calm map's second channel): made once
    // for the first sun, it laid the bench's low sun's long mountain shadows across the sea at
    // every hour of the journey
    if let Some(mut image) = calm.and_then(|calm| images.get_mut(&calm.map)) {
        if let Some(data) = image.data.as_mut() {
            for (texel, baked) in data.chunks_mut(4).zip(ground.chunks(4)) {
                texel[1] = baked[2];
            }
        }
    }
    let old_ground = images.get_mut(&bake.bake).and_then(|mut image| image.data.replace(ground));
    let old_bounce = images.get_mut(&bake.bounce).and_then(|mut image| image.data.replace(bounce));
    if let (Some(was), Some(g), Some(b)) = (state.baked, old_ground, old_bounce) {
        state.spare = Some((was, g, b));
    }
    state.baked = Some(sun);
}

pub fn rebake_sun(mut state: ResMut<SunBake>, island: Option<Res<Island>>, bake: Option<Res<TreeBake>>, calm: Option<Res<FftCalm>>, mut images: ResMut<Assets<Image>>) {
    let (Some(island), Some(bake)) = (island, bake) else {
        return;
    };
    if let Some(task) = state.task.as_mut() {
        if let Some((sun, ground, bounce)) = block_on(future::poll_once(task)) {
            state.task = None;
            // (one baked ahead waits as the spare, unless its sun has come to be wanted since)
            if state.task_is_ahead && state.wanted.is_none_or(|wanted| wanted.dot(sun) < 0.9962) {
                state.spare = Some((sun, ground, bounce));
            } else {
                install_bake(&mut state, &bake, calm.as_deref(), &mut images, sun, ground, bounce);
            }
        }
        return;
    }
    // (not for a sun under the horizon, nor for one that has moved less than 5 degrees)
    let due = state.wanted.filter(|wanted| wanted.y >= 0.02 && state.baked.is_none_or(|b| b.dot(*wanted) <= 0.9962));
    let wanted = match (due, state.ahead) {
        (Some(wanted), _) => wanted,
        (None, Some(ahead)) if [state.baked, state.spare.as_ref().map(|s| s.0)].iter().flatten().all(|b| b.dot(ahead) <= 0.99996) => ahead,
        _ => return,
    };
    // The spare, if it was made for this sun: swapped back in at once
    if state.spare.as_ref().is_some_and(|(sun, _, _)| sun.dot(wanted) > 0.99996) {
        let (sun, ground, bounce) = state.spare.take().unwrap();
        install_bake(&mut state, &bake, calm.as_deref(), &mut images, sun, ground, bounce);
        return;
    }
    let dem = island.dem.clone();
    state.task_is_ahead = due.is_none();
    state.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        let bake_image = lighting_bake(&dem, wanted);
        let sun_on_water: Vec<u8> = bake_image.data.as_deref().unwrap_or_default().chunks(4).map(|t| t[2]).collect();
        let mut bounce_image = bounce_bake(&dem, &bake_image, wanted);
        let canopy = canopy_sun(&dem, wanted, &sun_on_water);
        if let Some(data) = bounce_image.data.as_mut() {
            for (texel, c) in data.chunks_mut(4).zip(&canopy) {
                texel[3] = *c;
            }
        }
        (wanted, bake_image.data.unwrap_or_default(), bounce_image.data.unwrap_or_default())
    }));
}

/// Where the mountain already keeps the sun off everything about the eye (a valley at dawn, a whole
/// coast under a peak), the trees' own shadows are shadows in the shade: the bake has the light at
/// nothing there, and the shadow maps, at their dearest just then with the sun so low, show nothing.
/// They are not drawn, nor the shafts of sun in the air. (At the ledge of the journey's fifth
/// morning: 18 ms of a 57 ms frame.)
pub fn shadows_in_the_shade(
    mut commands: Commands,
    time: Res<Time<Real>>,
    bake: Option<Res<TreeBake>>,
    images: Res<Assets<Image>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut lights: Query<(Entity, &mut DirectionalLight, Has<bevy::light::VolumetricLight>)>,
    origin: Res<MapOrigin>,
    mut state: Local<(f32, bool, bool)>,
) {
    let (next, shaded, shafts) = &mut *state;
    let (Some(bake), Some(eye)) = (bake, cameras.iter().next()) else { return };
    if time.elapsed_secs() < *next || super::env_or("SHADOWS", 1u8) == 0 {
        return;
    }
    *next = time.elapsed_secs() + 0.25;
    let Some(image) = images.get(&bake.bake) else { return };
    let Some(data) = image.data.as_ref() else { return };
    let (w, h) = (image.width() as i32, image.height() as i32);
    let at = (origin.map(eye.translation()).xz() - bake.grid.xy()) / bake.grid.zw();
    // (as far as the last shadow map reaches, and a little more to come out of the shade than to
    // go into it)
    let reach = if *shaded { 9 } else { 8 };
    let (ci, cj) = (at.x as i32, at.y as i32);
    let mut most = 0u8;
    for j in cj - reach..=cj + reach {
        for i in ci - reach..=ci + reach {
            if i >= 0 && j >= 0 && i < w && j < h {
                most = most.max(data[(j as usize * w as usize + i as usize) * 4 + 2]);
            } else {
                most = 255;
            }
        }
    }
    let now = most < if *shaded { 14 } else { 6 };
    if super::env_or("SHADE_LOG", 0u8) != 0 {
        let row: Vec<u8> = (-8..=8).map(|i| data[((cj * w + ci + i).clamp(0, w * h - 1) as usize) * 4 + 2]).collect();
        info!("SHADE_LOG: most {most} at texel {ci},{cj}; west to east {row:?}");
    }
    for (entity, mut light, volumetric) in &mut lights {
        *shafts |= volumetric;
        if light.shadow_maps_enabled == now {
            light.shadow_maps_enabled = !now;
            if now {
                commands.entity(entity).remove::<bevy::light::VolumetricLight>();
            } else if *shafts {
                commands.entity(entity).insert(bevy::light::VolumetricLight);
            }
            info!("Shadow maps {}: the mountain {} the sun here.", if now { "off" } else { "on" }, if now { "has" } else { "leaves" });
        }
    }
    *shaded = now;
}

/// The island's streaming state.
#[derive(Resource)]
pub struct Island {
    pub dem: Arc<Dem>,
    chunks: Vec<Chunk>,
    material: Handle<TerrainMaterial>,
    patch: Patch,
}

/// No fine patch: a rectangle nothing is inside.
const NO_PATCH: Vec4 = Vec4::new(1.0e9, 1.0e9, -1.0e9, -1.0e9);

/// The fine terrain patch around the camera.
struct Patch {
    entity: Entity,
    /// North-west corner of the patch shown, if any.
    shown: Option<Vec2>,
    pending: Option<(Vec2, std::sync::Mutex<std::sync::mpsc::Receiver<(Mesh, Option<Image>)>>)>,
    /// The map of its shore, if it has one.
    shore: Option<Handle<Image>>,
    /// Where the camera was last, and how far it goes a frame.
    eye: Vec2,
    pace: Vec2,
}

/// How far from the patch's centre the camera may get before it is laid out again, in metres.
const PATCH_STRAY: f32 = 45.0;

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
    /// x, y: map coordinates of the render origin (see `origin.rs`); z: the reef's surf in sets
    /// (0 a lull, 1 a set), w: 1 while there are sets (`journey::pass_sets`).
    #[uniform(7)]
    pub origin: Vec4,
    /// Per texel: sea depth (m), distance to the coast (m), distance to the reef crest (m,
    /// negative inside the lagoon), whether the reef is open here (0 or 1).
    #[texture(2, sample_type = "float", filterable = false)]
    pub sea: Handle<Image>,
    /// The beach sand, for the sea floor seen through the water.
    #[texture(3)]
    #[sampler(4)]
    pub sand: Handle<Image>,
    /// The wind sea, a looping spectrum ([`ocean_fft::ocean_texture`]).
    #[texture(5, dimension = "2d_array")]
    #[sampler(6)]
    pub spectrum: Handle<Image>,
    /// The foam's pattern (`sea::FOAM_MAP`).
    #[texture(8)]
    #[sampler(9)]
    pub foam: Handle<Image>,
}

impl Material for OceanMaterial {
    // Drawn after the opaque scene, whose colour it reads for its reflections (not as the foam
    // overlay over the FFT ocean, `waves.w` = 1, which is plain alpha-blended)
    fn reads_view_transmission_texture(&self) -> bool {
        self.waves.w < 0.5
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.waves.w > 0.5 { AlphaMode::Blend } else { AlphaMode::Opaque }
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/trade_wind_ocean_prepass.wesl".into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/trade_wind_ocean_prepass.wesl".into()
    }

    fn vertex_shader() -> ShaderRef {
        "shaders/trade_wind_ocean.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_ocean.wesl".into()
    }
}

/// Material of the rivers and waterfalls (`assets/shaders/trade_wind_river.wesl`). The mesh
/// carries everything: across the river and metres downstream in the first UV set, the
/// water's slope and depth in the second.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct RiverMaterial {
    /// Unused; a material needs a binding.
    #[uniform(0)]
    pub tint: Vec4,
    /// The light from voxels (`voxel_light.rs`): how much of the sky a fall in its gorge sees.
    #[texture(1, dimension = "2d_array")]
    #[sampler(4)]
    pub voxel_ground: Handle<Image>,
    #[texture(2, dimension = "3d")]
    pub voxel_sunlit: Handle<Image>,
    #[texture(3, dimension = "3d")]
    pub voxel_sky: Handle<Image>,
}

impl RiverMaterial {
    fn new() -> Self {
        Self {
            tint: Vec4::ONE,
            voxel_ground: crate::voxel_light::GROUND,
            voxel_sunlit: crate::voxel_light::SUNLIT,
            voxel_sky: crate::voxel_light::SKY,
        }
    }
}

impl Material for RiverMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/trade_wind_river.wesl".into()
    }

    // Not in the depth prepass: it would hide the ground under its pulled-forward surface
    fn enable_prepass() -> bool {
        false
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_river.wesl".into()
    }

    // Blended, so the water's edge fades over the wet stones of its banks
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

/// A plunge (`rivers::terrace`): the water in the air between a lip and its pool, the foam it beats up there and the
/// spray that hangs over it. What its shader is told: normal, the way it falls outwards (x, z) with half the width of the
/// lip (y); first texture coordinates, its place across, -1 to 1, and how many metres it has fallen; second, the
/// whole drop, and 300 and the number of the sheet. 400 is the foam on the pool, 200 a puff of spray.
///
/// Water leaves a lip at a walk and falls in a curve, over whatever of the wall stands in its way. (It was one flat pane from
/// the lip to the pool, and the rock stood out through it in triangles.)
#[allow(clippy::too_many_arguments)]
fn falling_water(
    dem: &Dem,
    lip: &rivers::Point,
    foot: &rivers::Point,
    centre: Vec3,
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    uvs: &mut Vec<[f32; 2]>,
    flow: &mut Vec<[f32; 2]>,
    indices: &mut Vec<u32>,
) {
    let out = (foot.xz - lip.xz).normalize_or(Vec2::X);
    let side = Vec2::new(-out.y, out.x);
    let drop = lip.level - foot.level + 0.5;
    let half = lip.half_width;
    // (how far it has fanned out, as a share of the lip's width, after so much of its fall)
    let fan = |fallen: f32| 1.0 + 0.85 * fallen.powf(0.8);
    const ACROSS: usize = 5;
    const DOWN: usize = 8;
    // Where the wall lets it by: for a few places across and down, the first step out from the lip that is clear of rock
    let clear: Vec<f32> = (0..DOWN * ACROSS)
        .map(|k| {
            let fallen = (k / ACROSS) as f32 / (DOWN - 1) as f32;
            let u = (k % ACROSS) as f32 / (ACROSS - 1) as f32 * 2.0 - 1.0;
            let from = lip.xz + side * (u * half * fan(fallen));
            let level = lip.level - drop * fallen;
            (0..=16).map(|step| step as f32 * 0.6).find(|d| dem.ground(from.x + out.x * d, from.y + out.y * d) < level - 0.2).unwrap_or(9.6)
        })
        .collect();
    let rock = |u: f32, fallen: f32| {
        let (x, y) = ((u.clamp(-1.0, 1.0) * 0.5 + 0.5) * (ACROSS - 1) as f32, fallen.clamp(0.0, 1.0) * (DOWN - 1) as f32);
        let (i, j) = ((x as usize).min(ACROSS - 2), (y as usize).min(DOWN - 2));
        let (fx, fy) = (x - i as f32, y - j as f32);
        let at = |i: usize, j: usize| clear[j * ACROSS + i];
        (at(i, j) * (1.0 - fx) + at(i + 1, j) * fx) * (1.0 - fy) + (at(i, j + 1) * (1.0 - fx) + at(i + 1, j + 1) * fx) * fy
    };
    // Three sheets, the one on the rock first: what is in front is drawn over what is behind
    const ROWS: usize = 26;
    const COLUMNS: usize = 12;
    for (sheet, forward, wide) in [(0, -0.18, 1.12), (1, 0.12, 1.0), (2, 0.6, 1.18)] {
        let first = positions.len() as u32;
        let mut reached = vec![0.0f32; COLUMNS + 1];
        for row in 0..=ROWS {
            // (closer together at the lip, where it curves)
            let fallen = (row as f32 / ROWS as f32).powf(1.5);
            let metres = drop * fallen;
            let seconds = ((1.2_f32 * 1.2 + 2.0 * 9.81 * metres).sqrt() - 1.2) / 9.81;
            for column in 0..=COLUMNS {
                let u = (column as f32 / COLUMNS as f32 * 2.0 - 1.0) * wide;
                let thrown = 1.35 * seconds + 0.1 + forward * (fallen * 4.0).min(1.0);
                let clear = rock(u, fallen) + (0.3 + forward).max(0.12) * (fallen * 6.0).min(1.0);
                let d = thrown.max(clear).max(reached[column]);
                reached[column] = d;
                let at = lip.xz + out * (d - if row == 0 { 0.6 } else { 0.0 }) + side * (u * half * fan(fallen));
                positions.push([at.x - centre.x, lip.level + 0.06 - metres - centre.y, at.y - centre.z]);
                normals.push([out.x, half, out.y]);
                uvs.push([u, metres]);
                flow.push([drop, 300.0 + sheet as f32]);
            }
        }
        let step = COLUMNS as u32 + 1;
        for row in 0..ROWS as u32 {
            for column in 0..COLUMNS as u32 {
                let a = first + row * step + column;
                let (b, c, d) = (a + 1, a + step, a + step + 1);
                indices.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
            }
        }
    }
    let land = lip.xz + out * (1.35 * (2.0 * drop / 9.81).sqrt()).max(rock(0.0, 1.0) + 0.3);
    // The foam it beats up where it lands
    let reach = half * fan(1.0) + 1.4;
    let first = positions.len() as u32;
    for (u, v) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let at = land + side * (u * reach * 1.15) + out * (v * reach * 0.95 + reach * 0.25);
        positions.push([at.x - centre.x, foot.level + 0.1 - centre.y, at.y - centre.z]);
        normals.push([out.x, half, out.y]);
        uvs.push([u, v]);
        flow.push([drop, 400.0]);
    }
    indices.extend_from_slice(&[first, first + 1, first + 2, first + 2, first + 1, first + 3, first, first + 2, first + 1, first + 1, first + 2, first + 3]);
    // Its spray: puffs that always face the eye, each at its own place (the shader unfolds them)
    for (k, (aside, ahead, up, size)) in [(0.0, 0.2, 0.12, 0.30), (-0.8, 0.9, 0.08, 0.24), (0.8, 1.1, 0.1, 0.26), (0.1, 2.0, 0.06, 0.28), (-0.2, 0.4, 0.34, 0.24)].into_iter().enumerate() {
        let size = (drop * size).clamp(3.0, 11.0);
        let at = land + side * (aside * half * 1.3) + out * (ahead * 1.8);
        let first = positions.len() as u32;
        for (u, v) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            positions.push([at.x - centre.x, foot.level + size * 0.55 + drop * up - centre.y, at.y - centre.z]);
            normals.push([size, k as f32, drop]);
            uvs.push([u, v]);
            flow.push([0.0, 200.0]);
        }
        indices.extend_from_slice(&[first, first + 1, first + 2, first + 2, first + 1, first + 3, first, first + 2, first + 1, first + 1, first + 2, first + 3]);
    }
}

/// `FALLS_LIST=1`: every plunge that is drawn, the nearest to Papeete first: its height, how much water comes to it, and where
/// to stand to look at it (`GAME_POSE` on foot).
fn list_falls(dem: &Dem) {
    let here = dem.world_at(-17.5370, -149.5760);
    let mut falls: Vec<(f32, f32, f32, Vec2, f32)> = Vec::new();
    for river in dem.rivers.rivers.iter().filter(|river| river.points.last().is_some_and(|p| p.area >= 3.0)) {
        for pair in river.points.windows(2) {
            let height = pair[1].plunge - pair[0].plunge;
            if height < 8.0 {
                continue;
            }
            let out = (pair[1].xz - pair[0].xz).normalize_or(Vec2::X);
            let stand = pair[1].xz + out * (10.0 + height * 0.8);
            falls.push((stand.distance(here), height, pair[0].area, stand, (-out.x).atan2(out.y).to_degrees()));
        }
    }
    falls.sort_by(|a, b| a.0.total_cmp(&b.0));
    info!("FALLS_LIST: {} plunges.", falls.len());
    for (away, height, area, stand, yaw) in falls.iter().take(60) {
        info!("FALLS_LIST: {:.1} km off, {height:.0} m, {area:.1} km2: GAME_POSE={:.0},0,{:.0},{yaw:.0}", away / 1000.0, stand.x, stand.y);
    }
}

/// `SURF_LIST=1`: the beaches the sea breaks hardest on, two kilometres apart at the least, and where to stand to look along
/// them (`GAME_POSE` on foot).
fn list_surf(dem: &Dem) {
    let half = dem.half_extent();
    let mut beaches: Vec<(f32, Vec2, f32)> = Vec::new();
    for j in (2..dem.height - 2).step_by(3) {
        for i in (2..dem.width - 2).step_by(3) {
            let k = j * dem.width + i;
            if dem.data[k] > 0.5 || dem.coast[k] > 45.0 {
                continue;
            }
            let at = Vec2::new((i as f32 + 0.5) * dem.east - half.x, (j as f32 + 0.5) * dem.south - half.y);
            let surf = dem.surf(at.x, at.y);
            if surf > 0.5 {
                let d = |q: Vec2| dem.inland_distance(q.x, q.y) - dem.coast_distance(q.x, q.y);
                let up = Vec2::new(d(at + Vec2::X * 40.0) - d(at - Vec2::X * 40.0), d(at + Vec2::Y * 40.0) - d(at - Vec2::Y * 40.0)).normalize_or(Vec2::X);
                beaches.push((surf, at, up.y.atan2(up.x).to_degrees()));
            }
        }
    }
    beaches.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<Vec2> = Vec::new();
    for (surf, at, yaw) in beaches {
        if kept.iter().all(|k| k.distance(at) > 2000.0) && kept.len() < 24 {
            kept.push(at);
            info!("SURF_LIST: surf {surf:.2}: GAME_POSE={:.0},0,{:.0},{:.0} ({:.2} m of beach sand there)", at.x, at.y, yaw.rem_euclid(360.0), dem.sand(at.x, at.y));
        }
    }
}

/// A river's ribbon: its water surface from bank to bank, a little past the water's edge so
/// the banks hide its border.
fn river_mesh(dem: &Dem, river: &rivers::River) -> Option<(Mesh, Vec3)> {
    let p = &river.points;
    if p.len() < 2 {
        return None;
    }
    // Vertices relative to the river's middle point, where its entity stands, so its
    // visibility range is measured from the river and not the world's origin
    let centre = p[p.len() / 2].xz.extend(p[p.len() / 2].level).xzy();
    let (mut positions, mut normals, mut uvs, mut flow) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Where the river reaches the sea its ribbon ends, narrowing to nothing over its last 25 m
    // (the water sinks into the sand and spreads into the shore break): run on into the sea,
    // it ended in a square of river water lying on the waves
    // (the water's edge as the ground is drawn: the model's own coast lies further out, and
    // the ribbon ran on under the sea to it, seen through the water as a square)
    let end = (1..p.len()).find(|&k| dem.ground(p[k].xz.x, p[k].xz.y) < 0.2).unwrap_or(p.len() - 1);
    // (and where one runs into a lake: the same narrowing there reads as the river losing
    // itself in still water)
    let mut to_end = vec![0.0f32; end + 1];
    for k in (0..end).rev() {
        to_end[k] = to_end[k + 1] + p[k].xz.distance(p[k + 1].xz);
    }
    let p = &p[..=end];
    let mut along = 0.0;
    for k in 0..p.len() {
        let dir = (p[(k + 1).min(p.len() - 1)].xz - p[k.saturating_sub(1)].xz).normalize_or(Vec2::X);
        let side = Vec2::new(-dir.y, dir.x);
        if k > 0 {
            along += p[k].xz.distance(p[k - 1].xz);
        }
        // (no ribbon where a lake swallows the river)
        let narrowing = (to_end[k] / 25.0).clamp(0.0, 1.0).sqrt();
        let half = if p[k].half_width > 0.0 { (p[k].half_width + 0.6) * narrowing } else { 0.0 };
        for s in [-1.0f32, 1.0] {
            let xz = p[k].xz + side * half * s;
            // On the bed as carved: where a fan grades the ground below the course's level, the
            // water follows it down instead of floating over it; and at each edge never above the
            // bank there (where the ground falls away across the river, a level surface hung in
            // the air past it)
            let bed = dem.ground(p[k].xz.x, p[k].xz.y) + rivers::depth_for(p[k].area) + 0.15;
            let bank = dem.ground(xz.x, xz.y) + 0.04;
            let level = p[k].level.min(bed).min(bank);
            positions.push([xz.x - centre.x, level + 0.05 - centre.y, xz.y - centre.z]);
            uvs.push([s, along]);
            normals.push([0.0, 1.0, 0.0]);
            // (the pool under a plunge lies still: its slope, taken over some twenty metres of course, had the drop in it,
            // and it was drawn as rapids, a white bar across the foot of every fall)
            let slope = if p[k].plunge > 0.0 { p[k].slope.min(0.03) } else { p[k].slope };
            flow.push([slope, p[k].half_width]);
        }
    }
    // (from here to the next point the water is in the air: `falling_water`)
    let plunges = |k: usize| k + 1 < p.len() && p[k + 1].plunge - p[k].plunge >= 8.0;
    let mut indices = Vec::new();
    for k in 0..p.len() as u32 - 1 {
        if plunges(k as usize) {
            continue;
        }
        let (a, b, c, d) = (k * 2, k * 2 + 1, k * 2 + 2, k * 2 + 3);
        // Both windings: which side faces up depends on which way the river turns
        indices.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
    }
    for k in 0..p.len() - 1 {
        if plunges(k) {
            falling_water(dem, &p[k], &p[k + 1], centre, &mut positions, &mut normals, &mut uvs, &mut flow, &mut indices);
        }
    }
    Some((
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, flow)
            .with_inserted_indices(Indices::U32(indices)),
        centre,
    ))
}

/// Spawns every river and lake: a mesh each, drawn out to a distance that grows with the
/// river (a stream vanishes a few kilometres off, the Papenoo stays to 20 km).
fn spawn_rivers(
    commands: &mut Commands,
    dem: &Dem,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<RiverMaterial>,
    root: Entity,
) {
    use bevy::camera::visibility::VisibilityRange;
    let material = materials.add(RiverMaterial::new());
    if std::env::var("SURF_LIST").is_ok() {
        list_surf(dem);
    }
    if std::env::var("FALLS_LIST").is_ok() {
        list_falls(dem);
    }
    for river in &dem.rivers.rivers {
        // Streams under 3 km2 stay under the canopy, unseen: no ribbon
        let area = river.points.last().map_or(1.0, |p| p.area);
        if area < 3.0 {
            continue;
        }
        let Some((mesh, centre)) = river_mesh(dem, river) else { continue };
        // Plus half the river's own length: the range is measured to its middle
        let length = river.points.len() as f32 * 10.0;
        let reach = (2500.0 + 2000.0 * area.sqrt()).min(20_000.0) + length * 0.5;
        commands.spawn((
            ChildOf(root),
            Transform::from_translation(centre),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
            VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: reach * 0.8..reach,
                use_aabb: false,
            },
        ));
    }
    // Lakes placed on rivers (Vaihiria): a disc out to just past the ragged shore, under the
    // rising ground there
    for lake in &dem.rivers.known_lakes {
        // Rings out to just past the ragged shore, each vertex carrying the basin's depth
        // there (second UV set, x, negative): deep in the middle, shoaling to the shore and
        // over the inlet's delta
        const SEGMENTS: usize = 128;
        const RINGS: [f32; 5] = [0.0, 0.3, 0.6, 0.85, 1.08];
        let side = Vec2::new(-lake.axis.y, lake.axis.x);
        let world = |q: Vec2| lake.centre + lake.axis * q.x + side * q.y;
        let (mut positions, mut hints) = (Vec::new(), Vec::new());
        for (ring, &f) in RINGS.iter().enumerate() {
            let count = if ring == 0 { 1 } else { SEGMENTS };
            for k in 0..count {
                let a = k as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
                let mut q = Vec2::new(a.cos() * lake.radii.x, a.sin() * lake.radii.y);
                let r = lake.radius_at(world(q));
                q *= f / r.max(1e-3);
                let w = world(q);
                let rr = f.min(1.0);
                let depth = 0.4 + 14.0 * (1.0 - rr * rr).max(0.0).sqrt() * (1.0 - 0.92 * dem.rivers.fan_at(w).0);
                positions.push([w.x - lake.centre.x, 0.05, w.y - lake.centre.y]);
                hints.push([-depth, 40.0]);
            }
        }
        let mut indices: Vec<u32> = Vec::new();
        let ring_start = |ring: usize| if ring == 0 { 0 } else { 1 + (ring - 1) * SEGMENTS } as u32;
        for k in 0..SEGMENTS as u32 {
            let (b, c) = (1 + k, 1 + (k + 1) % SEGMENTS as u32);
            indices.extend_from_slice(&[0, b, c, 0, c, b]);
        }
        for ring in 1..RINGS.len() - 1 {
            let (inner, outer) = (ring_start(ring), ring_start(ring + 1));
            for k in 0..SEGMENTS as u32 {
                let k1 = (k + 1) % SEGMENTS as u32;
                let (a, b, c, d) = (inner + k, inner + k1, outer + k, outer + k1);
                indices.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
            }
        }
        let count = positions.len();
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; count])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, hints)
            .with_inserted_indices(Indices::U32(indices));
        commands.spawn((
            ChildOf(root),
            Transform::from_xyz(lake.centre.x, lake.level, lake.centre.y),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
        ));
    }
    // Lakes: a flat quad per cell at the lake's level
    let half = dem.half_extent();
    for lake in &dem.rivers.lakes {
        let (mut positions, mut uvs, mut flow, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for &(i, j) in &lake.cells {
            let x0 = i as f32 * dem.east - half.x;
            let z0 = j as f32 * dem.south - half.y;
            let base = positions.len() as u32;
            for (dx, dz) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                positions.push([x0 + dx * dem.east, lake.level, z0 + dz * dem.south]);
                uvs.push([0.0, 0.0]);
                flow.push([0.0, 40.0]);
            }
            indices.extend_from_slice(&[base, base + 2, base + 1, base + 1, base + 2, base + 3]);
        }
        let count = positions.len();
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, flow)
            .with_inserted_indices(Indices::U32(indices));
        commands.spawn((ChildOf(root), Mesh3d(meshes.add(mesh)), MeshMaterial3d(material.clone()), NotShadowCaster));
    }
}

/// Whether the sea is `bevy_fft`'s GPU FFT ocean (`OCEAN=fft`, the default) rather than this
/// file's own shader (`OCEAN=classic`).
pub fn fft_ocean() -> bool {
    // (read once: the terrain's chunks ask for every cell they look at, and a map of the
    // Society Islands has 61 million; reading the environment each time took most of 10 s)
    static FFT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FFT.get_or_init(|| super::env_or("OCEAN", "fft".to_string()) != "classic")
}

/// The wind the sea is made for, metres a second: the trade wind's sea, and the stronger,
/// far-off wind whose swell the largest cascade carries.
pub const SEA_WIND: f32 = 9.0;
pub const SWELL_WIND: f32 = 14.0;

/// The FFT ocean's cascades: tile sizes in metres, largest first, each keeping a band of
/// wavelengths so every wave is counted once.
const FFT_CASCADE_TILES: [f32; 4] = [1024.0, 256.0, 48.0, 9.0];

fn fft_cascade_band(index: usize) -> (f32, f32) {
    let handoff = |i: usize| 6.0 * std::f32::consts::TAU / FFT_CASCADE_TILES[i];
    let k_min = if index == 0 { 0.0 } else { handoff(index) };
    let k_max = if index + 1 < FFT_CASCADE_TILES.len() { handoff(index + 1) } else { f32::INFINITY };
    (k_min, k_max)
}

/// The calm map for the FFT water (`bevy_fft` patched with `calm_map`): how much of the waves'
/// displacement each point keeps. Waves fade over the last few metres of depth, so the water
/// stays at one level against beaches and river mouths, and the lagoon inside the reef is
/// calmer than the open sea, as it is.
#[derive(Resource)]
pub struct FftCalm {
    pub map: Handle<Image>,
    pub rect: Vec4,
}

/// The reef at `x`, `z` for the waves breaking on it: metres from its crest (negative inside
/// the lagoon), and how much the ocean's swell breaks there, 0 to 1: on every closed reef and
/// an atoll's ring, not in a pass, nor on open water far from any reef or in a lagoon's
/// depths. The water's shader reads both from the calm map (`water_reef_wave` in `bevy_fft`)
/// and `journey_air::reef_wave` from here: change them together.
pub fn reef_surf(dem: &Dem, x: f32, z: f32) -> (f32, f32) {
    if dem.model(x, z) > 0.5 || dem.coast_distance(x, z) > 4000.0 {
        return (1000.0, 0.0);
    }
    let offset = dem.reef_offset(x, z);
    if !(-160.0..=300.0).contains(&offset) {
        return (offset, 0.0);
    }
    let open = 1.0 - (dem.pass_factor(x, z) - 1.0) / 4.0;
    (offset, open.clamp(0.0, 1.0))
}

fn calm_texture(dem: &Dem, sun: &[u8]) -> Image {
    let half = dem.half_extent();
    let w = dem.width;
    let mut data = vec![0u8; w * dem.height * 4];
    // (rows shared out between threads: the Society Islands' map has 61 million cells)
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let rows_per = dem.height.div_ceil(threads);
    std::thread::scope(|scope| {
        for (t, rows) in data.chunks_mut(w * rows_per * 4).enumerate() {
            scope.spawn(move || {
                for (k, texel) in rows.chunks_mut(4).enumerate() {
                    let (i, j) = (k % w, t * rows_per + k / w);
                    let x = (i as f32 + 0.5) * dem.east - half.x;
                    let z = (j as f32 + 0.5) * dem.south - half.y;
                    let calm = if dem.data[j * w + i] > 0.5 {
                        0.0
                    } else if dem.coast[j * w + i] > 4000.0 {
                        // (the open sea: nothing to work out)
                        1.0
                    } else {
                        let depth = dem.sea_depth(x, z);
                        let shallow = ((depth - 0.3) / 6.0).clamp(0.0, 1.0);
                        let shallow = shallow * shallow * (3.0 - 2.0 * shallow);
                        let lagoon = dem.reef_offset(x, z) < 0.0;
                        shallow * if lagoon { 0.35 } else { 1.0 }
                    };
                    // The land's baked shadow on the water (the lighting bake's sun visibility)
                    let shade = sun.get(j * w + i).copied().unwrap_or(255);
                    // The reef, for the waves breaking on it (`water_reef_wave`): metres from its
                    // crest (negative inside, 128 m either way, a metre a step), and how much the
                    // swell breaks there (none in a pass, nor far from any reef)
                    let (offset, exposure) = reef_surf(dem, x, z);
                    texel.copy_from_slice(&[(calm * 255.0) as u8, shade, ((offset + 128.0).clamp(0.0, 255.0)) as u8, (exposure * 255.0) as u8]);
                }
            });
        }
    });
    let mut image = Image::new(
        Extent3d { width: dem.width as u32, height: dem.height as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        // (kept on the CPU too: [`rebake_sun`] writes the land's shadow into it again)
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

/// Spawns the FFT ocean's cascades; [`spawn_fft_surface`] adds the surface once they are ready.
fn spawn_fft_ocean(commands: &mut Commands) {
    use bevy_fft::prelude::*;
    // (few whitecaps, gone soon: at the defaults what lingers of them covered the open sea in fine
    // white lines, from the air a pane of cracked glass. `SEA_FOAM`, how much lingers)
    commands.insert_resource(bevy_fft::water::WaterFoamSettings {
        residual_yield: super::env_or("SEA_FOAM", 0.7),
        residual_half_life: 1.6,
        ..Default::default()
    });
    let n = 256u32;
    for (index, &tile) in FFT_CASCADE_TILES.iter().enumerate() {
        let (band_k_min, band_k_max) = fft_cascade_band(index);
        commands.spawn((
            FftSource::square_inverse_only(n),
            // The largest cascade carries the long southern swell that breaks at Teahupo'o (a
            // strong wind spectrum, swell-shaped), the others the trade-wind sea
            OceanSimSettings {
                texture_size: n,
                tile_size: tile,
                band_k_min,
                band_k_max,
                wind_speed: if index == 0 { super::env_or("OCEAN_SWELL_WIND", SWELL_WIND) } else { super::env_or("OCEAN_WIND", SEA_WIND) },
                swell: if index == 0 { 0.9 } else { 0.3 },
                ..default()
            },
            OceanCascade { index: index as u32 },
            OceanH0Uniform::default(),
            OceanDynamicUniform::default(),
            OceanFoamUniform::default(),
            OceanFoamPhase(0),
        ));
    }
}

/// The FFT ocean's surface, once its cascades have their textures: `bevy_fft`'s water material
/// (terrain-aware transmission and refraction, screen-space reflection, foam) on a clipmap
/// that follows the camera out past the horizon.
pub fn spawn_fft_surface(
    mut commands: Commands,
    mut materials: ResMut<Assets<bevy_fft::prelude::WaterSurfaceMaterial>>,
    cascades: Query<&bevy_fft::prelude::OceanCascade, With<bevy_fft::prelude::FftTextures>>,
    existing: Query<(), With<bevy_fft::prelude::WaterSurfaceTag>>,
    calm: Option<Res<FftCalm>>,
    origin: Res<MapOrigin>,
) {
    use bevy::material::OpaqueRendererMethod;
    use bevy_fft::prelude::*;
    if !existing.is_empty() || cascades.iter().count() < FFT_CASCADE_TILES.len() {
        return;
    }
    let mut extension = WaterSurfaceExtension::default();
    // Clear tropical water over the reef: the bed shows in the shallows, deep water is navy.
    // Only a transmissive material compiles the library's optics (bevy_fft
    // docs/water_rendering.md); `BEVY_FFT_WATER_VIEW` shows its stages for debugging
    extension.optics.enabled = 1;
    // (red taken a little faster than the clearest ocean's: over the lagoons' white sand the water
    // goes turquoise within a metre or two, as on photographs, not beige)
    extension.optics.extinction = JerlovWaterType::OceanI.extinction() + Vec3::new(0.14, 0.008, 0.0);
    extension.optics.max_distance = 160.0;
    extension.optics.trace_steps = 6;
    if let Some(calm) = &calm {
        extension.calm_map = Some(calm.map.clone());
        extension.calm_rect = calm.rect - Vec4::new(origin.offset.x, origin.offset.y, 0.0, 0.0);
    }
    // The deep water's own colour, from the photographs of Teahupo'o at sunset: a dark navy
    extension.optics.scattering = Vec3::new(0.004, 0.024, 0.04);
    extension.optics.debug_view = match std::env::var("BEVY_FFT_WATER_VIEW").as_deref() {
        Ok("depth") => 1,
        Ok("transmission") => 2,
        Ok("coverage") => 3,
        Ok("refraction") => 4,
        Ok("transmitted") => 5,
        Ok("lit") => 6,
        Ok("bottom") => 7,
        Ok("background") => 8,
        Ok("scale") => 9,
        Ok("normal") => 10,
        Ok("sun") => 11,
        Ok("rough") => 12,
        _ => 0,
    };
    let material = WaterSurfaceMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            specular_transmission: 1.0,
            ior: 1.333,
            reflectance: 0.356,
            perceptual_roughness: 0.08,
            metallic: 0.0,
            opaque_render_method: OpaqueRendererMethod::Forward,
            ..default()
        },
        extension,
    };
    // A quadtree: frustum-culled tiles growing with distance. 17 levels: root tiles of 131 km,
    // so the sea reaches about 196 km around the camera, past the horizon even from 2 km up
    commands.spawn((
        MeshMaterial3d(materials.add(material)),
        WaterSurfaceTag,
        super::origin::Unplaced,
        NotShadowCaster,
        WaterQuadtree { levels: 17, ..default() },
    ));
    info!("Tahiti: FFT ocean surface ready.");
}

/// Marks the surf and sky layer drawn over the FFT ocean.
#[derive(Component)]
pub struct SurfLayer;

/// Marks the ocean's grid, which follows the camera.
#[derive(Component)]
pub struct OceanSurface;

/// The ocean's grid: rings around the centre, 5 cm apart near it and growing by 6 % a ring
/// to 200 km, so the vertex spacing grows with the distance to the camera, as the waves the
/// grid can carry do.
fn ocean_mesh() -> Mesh {
    const SEGMENTS: usize = 180;
    let mut radii = vec![0.0f32];
    let mut r = 1.5f32;
    while r < 200_000.0 {
        radii.push(r);
        r *= 1.06;
    }
    radii.push(200_000.0);
    let mut positions = vec![[0.0f32, 0.0, 0.0]];
    for &radius in &radii[1..] {
        for k in 0..SEGMENTS {
            let a = k as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            positions.push([radius * a.cos(), 0.0, radius * a.sin()]);
        }
    }
    let mut indices: Vec<u32> = Vec::new();
    let ring = |i: usize, k: usize| (1 + (i - 1) * SEGMENTS + k % SEGMENTS) as u32;
    for k in 0..SEGMENTS {
        indices.extend_from_slice(&[0, ring(1, k + 1), ring(1, k)]);
    }
    for i in 1..radii.len() - 1 {
        for k in 0..SEGMENTS {
            let (a, b, c, d) = (ring(i, k), ring(i, k + 1), ring(i + 1, k), ring(i + 1, k + 1));
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    let count = positions.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count])
        .with_inserted_indices(Indices::U32(indices))
}

/// Lighting baked from the full-resolution ground, one texel per model cell: the surface
/// normal (x, z), whether the sun reaches the ground (soft, from a march towards the sun over
/// the heightfield), and how much of the sky it sees (horizon angles in eight directions).
/// The sun does not move, so the mountains shadow each other and their ravines darken at no
/// cost per frame, and the far terrain keeps the 30 m relief its coarse meshes lose.
/// Baked bounce light per 30 m cell, in linear RGB, from the finished lighting bake: the
/// light that the sunlit, sun-facing surfaces around a point reflect towards it, each by its
/// own colour (canopy a dark green, beach sand a bright beige, mud brown, water almost
/// nothing), sampled in eight directions at 30, 90 and 250 m and weighted by the share of
/// the point's view that is terrain rather than sky. So a valley under a sunlit slope gets a
/// green fill, a shadowed one stays dark, and the beach's edge of the forest a warm one from
/// the sand, but no green appears where no forest is: the one bounce a path tracer would
/// find, for the whole island, at no cost per frame.
fn bounce_bake(dem: &Dem, bake: &Image, towards_sun: Vec3) -> Image {
    let (w, h) = (dem.width, dem.height);
    let half = dem.half_extent();
    let data = bake.data.as_ref().expect("lighting bake data");
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let rows_per = h.div_ceil(threads);
    // Each cell's reflected sunlight: albedo times sun visibility times the cosine to the sun,
    // relative to a flat, sunlit, white cell
    let mut reflected = vec![Vec3::ZERO; w * h];
    std::thread::scope(|scope| {
        for (t, rows) in reflected.chunks_mut(w * rows_per).enumerate() {
            scope.spawn(move || {
                for (k, out) in rows.iter_mut().enumerate() {
                    let (i, j) = (k % w, t * rows_per + k / w);
                    let x = (i as f32 + 0.5) * dem.east - half.x;
                    let z = (j as f32 + 0.5) * dem.south - half.y;
                    let albedo = if dem.data[j * w + i] <= 0.5 {
                        Vec3::new(0.02, 0.03, 0.035)
                    } else {
                        let forest = Vec3::new(0.055, 0.09, 0.035);
                        let sand = Vec3::new(0.5, 0.42, 0.3);
                        let mud = Vec3::new(0.12, 0.1, 0.08);
                        forest.lerp(mud, dem.mud(x, z).clamp(0.0, 1.0)).lerp(sand, dem.sand(x, z).clamp(0.0, 1.0))
                    };
                    let t4 = &data[(j * w + i) * 4..(j * w + i) * 4 + 4];
                    let nx = t4[0] as f32 / 255.0 * 2.0 - 1.0;
                    let nz = t4[1] as f32 / 255.0 * 2.0 - 1.0;
                    let n = Vec3::new(nx, (1.0 - nx * nx - nz * nz).max(0.0).sqrt(), nz);
                    *out = albedo * (t4[2] as f32 / 255.0) * n.dot(towards_sun).max(0.0) / towards_sun.y.max(0.15);
                }
            });
        }
    });
    let reflected = &reflected;
    let clamp = |i: i32, j: i32| (j.clamp(0, h as i32 - 1) as usize) * w + i.clamp(0, w as i32 - 1) as usize;
    let normal = |k: usize| {
        let nx = data[k * 4] as f32 / 255.0 * 2.0 - 1.0;
        let nz = data[k * 4 + 1] as f32 / 255.0 * 2.0 - 1.0;
        Vec3::new(nx, (1.0 - nx * nx - nz * nz).max(0.0).sqrt(), nz)
    };
    let height = |k: usize| dem.data[k].max(0.0);
    let mut out = vec![0u8; w * h * 4];
    std::thread::scope(|scope| {
        for (t, rows) in out.chunks_mut(w * 4 * rows_per).enumerate() {
            let (clamp, normal, height) = (&clamp, &normal, &height);
            scope.spawn(move || {
                for (k, texel) in rows.chunks_mut(4).enumerate() {
                    let (i, j) = ((k % w) as i32, (t * rows_per + k / w) as i32);
                    let here = clamp(i, j);
                    let (n_r, h_r) = (normal(here), height(here) + 1.5);
                    // Each sample is a patch of the surrounding surface; it lights this point by
                    // the cosine at both ends (it must face this point, and this point face it):
                    // a plane does not light itself, and a flat plain sees nothing to bounce
                    let mut seen = Vec3::ZERO;
                    let mut weight = 0.0;
                    for a in 0..8 {
                        let angle = a as f32 * std::f32::consts::FRAC_PI_4;
                        for (r, wt) in [(30.0f32, 1.0f32), (90.0, 0.7), (250.0, 0.4)] {
                            let p = Vec2::new(angle.cos(), angle.sin()) * r;
                            let there = clamp(i + (p.x / dem.east).round() as i32, j + (p.y / dem.south).round() as i32);
                            let v = Vec3::new(p.x, height(there) - h_r, p.y).normalize();
                            let facing = normal(there).dot(-v).max(0.0) * n_r.dot(v).max(0.0);
                            seen += reflected[there] * facing * wt;
                            weight += wt;
                        }
                    }
                    let b = (seen / weight * 20.0).clamp(Vec3::ZERO, Vec3::ONE);
                    texel[0] = (b.x * 255.0) as u8;
                    texel[1] = (b.y * 255.0) as u8;
                    texel[2] = (b.z * 255.0) as u8;
                    texel[3] = 255;
                }
            });
        }
    });
    let mut image = Image::new(
        Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        out,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

fn lighting_bake(dem: &Dem, towards_sun: Vec3) -> Image {
    let (w, h) = (dem.width, dem.height);
    let half = dem.half_extent();
    let started = std::time::Instant::now();
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    // The ground at every cell centre, as drawn (land with its detail, sea floor clamped to
    // sea level: the water hides it)
    let mut ground = vec![0.0f32; w * h];
    std::thread::scope(|scope| {
        for (t, rows) in ground.chunks_mut(w * h.div_ceil(threads)).enumerate() {
            let first = t * h.div_ceil(threads);
            scope.spawn(move || {
                for (k, g) in rows.iter_mut().enumerate() {
                    let (i, j) = (k % w, first + k / w);
                    let x = (i as f32 + 0.5) * dem.east - half.x;
                    let z = (j as f32 + 0.5) * dem.south - half.y;
                    *g = dem.ground(x, z).max(0.0);
                }
            });
        }
    });
    let ground = &ground;
    let highest = ground.iter().cloned().fold(0.0f32, f32::max);
    let at = |i: i32, j: i32| ground[(j.clamp(0, h as i32 - 1) as usize) * w + i.clamp(0, w as i32 - 1) as usize];
    // The highest ground per block of 2, 4, 8... cells a side: far along the sun's ray the
    // steps are many cells long, and reading single cells there missed the narrow peaks
    // between two steps (their shadows came out as streaks)
    let mut coarse: Vec<(usize, usize, Vec<f32>)> = Vec::new();
    while coarse.len() < 6 {
        let (pw, ph, prev): (usize, usize, &[f32]) = match coarse.last() {
            Some((pw, ph, prev)) => (*pw, *ph, prev),
            None => (w, h, ground),
        };
        let (cw, ch) = (pw.div_ceil(2), ph.div_ceil(2));
        let mut level = vec![0.0f32; cw * ch];
        for (k, v) in level.iter_mut().enumerate() {
            let (i, j) = (k % cw * 2, k / cw * 2);
            let (i1, j1) = ((i + 1).min(pw - 1), (j + 1).min(ph - 1));
            *v = prev[j * pw + i].max(prev[j * pw + i1]).max(prev[j1 * pw + i]).max(prev[j1 * pw + i1]);
        }
        coarse.push((cw, ch, level));
    }
    // Each block then takes the highest of itself and its eight neighbours: interpolating
    // between blocks can no longer read lower than the ground under the point (interpolated
    // as they were, a peak faded between two block centres and its shadow came out ribbed)
    for (cw, ch, level) in coarse.iter_mut() {
        let (cw, ch) = (*cw, *ch);
        let mut rows = level.clone();
        for j in 0..ch {
            for i in 0..cw {
                rows[j * cw + i] = level[j * cw + i.saturating_sub(1)].max(level[j * cw + i]).max(level[j * cw + (i + 1).min(cw - 1)]);
            }
        }
        for j in 0..ch {
            for i in 0..cw {
                level[j * cw + i] = rows[j.saturating_sub(1) * cw + i].max(rows[j * cw + i]).max(rows[(j + 1).min(ch - 1) * cw + i]);
            }
        }
    }
    let coarse = &coarse;
    // The ground `(x, z)` cells from cell `(i, j)`'s centre, as high as anything within about
    // `reach` cells of there (the blocks' heights, interpolated)
    let block = |l: usize, i: i32, j: i32, x: f32, z: f32| -> f32 {
        if l == 0 {
            return at(i + x.round() as i32, j + z.round() as i32);
        }
        let (cw, ch, level) = &coarse[l - 1];
        let size = (1u32 << l) as f32;
        let u = (i as f32 + 0.5 + x) / size - 0.5;
        let v = (j as f32 + 0.5 + z) / size - 0.5;
        let (u0, v0) = (u.floor(), v.floor());
        let read = |a: f32, b: f32| level[(b.clamp(0.0, *ch as f32 - 1.0) as usize) * cw + a.clamp(0.0, *cw as f32 - 1.0) as usize];
        let (fu, fv) = (u - u0, v - v0);
        let top = read(u0, v0) + (read(u0 + 1.0, v0) - read(u0, v0)) * fu;
        let bottom = read(u0, v0 + 1.0) + (read(u0 + 1.0, v0 + 1.0) - read(u0, v0 + 1.0)) * fu;
        top + (bottom - top) * fv
    };
    // The highest ground within 64 cells of there, at least
    let clear = |i: i32, j: i32, x: f32, z: f32| -> f32 {
        let (cw, ch, level) = &coarse[coarse.len() - 1];
        let size = (1u32 << coarse.len()) as f32;
        let u = ((i as f32 + 0.5 + x) / size).floor().clamp(0.0, *cw as f32 - 1.0) as usize;
        let v = ((j as f32 + 0.5 + z) / size).floor().clamp(0.0, *ch as f32 - 1.0) as usize;
        level[v * cw + u]
    };
    // (between two sizes of block, a mix of both: the shadow does not widen in steps)
    let highest_near = |i: i32, j: i32, x: f32, z: f32, reach: f32| -> f32 {
        if reach < 2.0 {
            return block(0, i, j, x, z);
        }
        let l = (reach.log2() - 1.0).clamp(0.0, coarse.len() as f32 - 1.0);
        let low = l as usize;
        let near = block(low, i, j, x, z);
        near + (block(low + 1, i, j, x, z) - near) * (l - low as f32)
    };
    let horizontal = Vec2::new(towards_sun.x, towards_sun.z);
    let sun_dir = horizontal.normalize_or(Vec2::X);
    let tan_sun = towards_sun.y / horizontal.length().max(1e-4);
    let mut data = vec![0u8; w * h * 4];
    std::thread::scope(|scope| {
        for (t, texels) in data.chunks_mut(w * 4 * h.div_ceil(threads)).enumerate() {
            let first = t * h.div_ceil(threads);
            scope.spawn(move || {
                for (k, texel) in texels.chunks_mut(4).enumerate() {
                    let (i, j) = ((k % w) as i32, (first + k / w) as i32);
                    let h0 = at(i, j);
                    // Normal by central differences
                    let dx = (at(i + 1, j) - at(i - 1, j)) / (2.0 * dem.east);
                    let dz = (at(i, j + 1) - at(i, j - 1)) / (2.0 * dem.south);
                    let n = Vec3::new(-dx, 1.0, -dz).normalize();
                    // Sun: march towards it until the ray clears the highest peak; the
                    // closest the terrain comes to the ray, relative to the distance, gives a
                    // soft edge (a penumbra)
                    let step = dem.east.min(dem.south);
                    // (the soft edge no wider than a third of the sun's own height: at 4
                    // degrees the 0.06 of higher suns nearly equals it, and a shadow then
                    // faded over seven times its length)
                    let soft = (0.3 * tan_sun).clamp(0.01, 0.06);
                    let mut lit = 1.0f32;
                    let mut d = step;
                    // (no limit on the distance: a 4 degree sun throws Tahiti's shadow 32 km,
                    // and a march cut at 12 km ended Moorea's on a hard, ragged line in the
                    // middle of the channel)
                    loop {
                        let ray = h0 + 1.5 + d * tan_sun;
                        if ray > highest {
                            break;
                        }
                        let p = sun_dir * d;
                        // Nothing near reaches the ray (the widest blocks: all the ground
                        // within 64 cells): on to where that stops being known. Most of the
                        // open sea is done in a few of these
                        if clear(i, j, p.x / dem.east, p.y / dem.south) + d * soft < ray {
                            d += step * 60.0;
                            continue;
                        }
                        // (steps of a fiftieth of the distance: at a fifteenth, each step's
                        // rise of the ray showed as a band across the shadow's soft end)
                        let stride = 1.0 + d / 5000.0;
                        let g = highest_near(i, j, p.x / dem.east, p.y / dem.south, stride);
                        lit = lit.min(((ray - g) / (d * soft)).clamp(0.0, 1.0));
                        if lit <= 0.0 {
                            break;
                        }
                        d += step * stride;
                    }
                    // Sky: highest horizon angle in eight directions, out to about 1.5 km
                    let mut open = 0.0f32;
                    for a in 0..8 {
                        let angle = a as f32 * std::f32::consts::FRAC_PI_4;
                        let dir = Vec2::new(angle.cos(), angle.sin());
                        let mut horizon = 0.0f32;
                        for r in [40.0f32, 90.0, 180.0, 350.0, 700.0, 1400.0] {
                            let p = dir * r;
                            let g = at(i + (p.x / dem.east).round() as i32, j + (p.y / dem.south).round() as i32);
                            horizon = horizon.max((g - h0) / r);
                        }
                        // Sine of the horizon's elevation: the share of this direction's sky lost
                        open += 1.0 - horizon / (1.0 + horizon * horizon).sqrt();
                    }
                    texel[0] = ((n.x * 0.5 + 0.5) * 255.0) as u8;
                    texel[1] = ((n.z * 0.5 + 0.5) * 255.0) as u8;
                    texel[2] = (lit * 255.0) as u8;
                    texel[3] = (open / 8.0 * 255.0) as u8;
                }
            });
        }
    });
    info!("Tahiti: lighting baked in {:.1} s.", started.elapsed().as_secs_f32());
    let mut image = Image::new(
        Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

/// The sun the forest's crowns get, per elevation-model cell (0 to 255), counting the crowns
/// around them as well as the terrain (`terrain_sun`, the lighting bake's): at a low sun, a
/// flat forest's crowns shade each other (only their tops catch it), so the far forest, past
/// the shadow maps, gets the same shade as the near one the shadow maps darken. The crowns
/// are sampled at three heights and the lit share averaged; on bare ground it is the terrain's.
fn canopy_sun(dem: &Dem, towards_sun: Vec3, terrain_sun: &[u8]) -> Vec<u8> {
    let (w, h) = (dem.width, dem.height);
    let half = dem.half_extent();
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let rows_per = h.div_ceil(threads);
    // The ground and the crowns' height over it (the drawn canopy's mean: cover times 24 m
    // times its bumps, about 0.78)
    let mut ground = vec![0.0f32; w * h];
    let mut crowns = vec![0.0f32; w * h];
    std::thread::scope(|scope| {
        for (t, (g_rows, c_rows)) in ground.chunks_mut(w * rows_per).zip(crowns.chunks_mut(w * rows_per)).enumerate() {
            scope.spawn(move || {
                for (k, (g, c)) in g_rows.iter_mut().zip(c_rows.iter_mut()).enumerate() {
                    let (i, j) = (k % w, t * rows_per + k / w);
                    let x = (i as f32 + 0.5) * dem.east - half.x;
                    let z = (j as f32 + 0.5) * dem.south - half.y;
                    *g = dem.ground(x, z).max(0.0);
                    *c = 0.78 * dem.canopy_height(x, z);
                }
            });
        }
    });
    let (ground, crowns) = (&ground, &crowns);
    // Crowns stand at uneven heights (emergents over the rest, cell by cell): a smooth canopy
    // top is never shaded in a height field, and the low sun then lit every flat forest, while
    // the shadow maps, with the real trees, show only the highest tops catching it
    let uneven = |i: i32, j: i32| 0.7 + 0.6 * hash2(i * 7 + 13, j * 11 - 5);
    let top = |i: i32, j: i32| {
        let (ci, cj) = (i.clamp(0, w as i32 - 1), j.clamp(0, h as i32 - 1));
        let k = cj as usize * w + ci as usize;
        ground[k] + crowns[k] * uneven(ci, cj)
    };
    let horizontal = Vec2::new(towards_sun.x, towards_sun.z);
    let sun_dir = horizontal.normalize_or(Vec2::X);
    let tan_sun = towards_sun.y / horizontal.length().max(1e-4);
    let step = dem.east.min(dem.south);
    let mut out = vec![255u8; w * h];
    std::thread::scope(|scope| {
        for (t, rows) in out.chunks_mut(w * rows_per).enumerate() {
            scope.spawn(move || {
                for (k, o) in rows.iter_mut().enumerate() {
                    let (i, j) = ((k % w) as i32, (t * rows_per + k / w) as i32);
                    let cell = j as usize * w + i as usize;
                    let terrain = terrain_sun[cell] as f32 / 255.0;
                    let crown = crowns[cell];
                    if crown < 1.0 {
                        *o = terrain_sun[cell];
                        continue;
                    }
                    let mut lit_sum = 0.0;
                    for share in [0.25f32, 0.5, 0.75, 0.95] {
                        let h0 = ground[cell] + crown * uneven(i, j) * share;
                        let mut lit = 1.0f32;
                        let mut d = step;
                        // Crowns shade each other over a few hundred metres at most
                        while d < 700.0 {
                            let ray = h0 + d * tan_sun;
                            let p = sun_dir * d;
                            let g = top(i + (p.x / dem.east).round() as i32, j + (p.y / dem.south).round() as i32);
                            // (a soft edge: a crown is not a wall)
                            lit = lit.min(((ray - g) / (2.0 + d * 0.02) + 0.5).clamp(0.0, 1.0));
                            if lit <= 0.0 {
                                break;
                            }
                            d += step;
                        }
                        lit_sum += lit;
                    }
                    *o = ((lit_sum / 4.0) * terrain * 255.0) as u8;
                }
            });
        }
    });
    out
}

/// A half-precision float's bits (to the nearest; beyond the largest, the largest).
fn half_bits(v: f32) -> u16 {
    let b = v.clamp(-65504.0, 65504.0).to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let mant = b & 0x7f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (mant | 0x80_0000) >> (1 - exp);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    sign | ((((exp as u32) << 10) | (mant >> 13)) + ((mant >> 12) & 1)) as u16
}

/// The sea texture: depth, coast distance, reef distance and passes, one texel per model cell,
/// in half floats (a map of the Society Islands has 61 million cells: in full floats this
/// texture alone was a gigabyte).
fn sea_texture(dem: &Dem) -> Image {
    let half = dem.half_extent();
    let (w, h) = (dem.width, dem.height);
    let mut data = vec![0u8; w * h * 8];
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let rows_per = h.div_ceil(threads);
    std::thread::scope(|scope| {
        for (t, rows) in data.chunks_mut(w * rows_per * 8).enumerate() {
            scope.spawn(move || {
                for (k, texel) in rows.chunks_mut(8).enumerate() {
                    let (i, j) = (k % w, t * rows_per + k / w);
                    let cell = j * w + i;
                    let land = dem.data[cell] > 0.5;
                    let coast = dem.coast[cell];
                    // The open sea, kilometres past any reef: deep, nothing to work out (most
                    // of a map of islands)
                    let values = if coast > 4000.0 {
                        [1000.0, coast, coast - 700.0, 0.0]
                    } else {
                        let x = (i as f32 + 0.5) * dem.east - half.x;
                        let z = (j as f32 + 0.5) * dem.south - half.y;
                        let depth = if land { -dem.data[cell] } else { dem.sea_depth(x, z) };
                        [depth, coast, dem.reef_offset(x, z), if dem.is_pass(x, z) { 1.0f32 } else { 0.0 }]
                    };
                    for (v, bytes) in values.iter().zip(texel.chunks_mut(2)) {
                        bytes.copy_from_slice(&half_bits(*v).to_le_bytes());
                    }
                }
            });
        }
    });
    let mut image = Image::new(
        Extent3d {
            width: dem.width as u32,
            height: dem.height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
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
    sand: [Handle<Image>; 3],
    sediment: [Handle<Image>; 7],
    mountain: [Handle<Image>; 2],
    tiles: FoliageTiles,
    towards_sun: Vec3,
    river_materials: &mut Assets<RiverMaterial>,
    origin: &mut MapOrigin,
) {
    origin.ready = true;
    let root = origin.root;
    // (`RIVERS=0` leaves them out, to tell their pixels from others)
    if super::env_or("RIVERS", 1u8) != 0 {
        spawn_rivers(commands, &dem, meshes, river_materials, root);
    }
    let started = std::time::Instant::now();
    let bake_image = lighting_bake(&dem, towards_sun);
    let sun_on_water: Vec<u8> = bake_image.data.as_deref().unwrap_or_default().chunks(4).map(|t| t[2]).collect();
    let mut bounce_image = bounce_bake(&dem, &bake_image, towards_sun);
    // The crowns' own sun (with the crowns around them) in the bounce bake's spare alpha
    let canopy_started = std::time::Instant::now();
    let canopy = canopy_sun(&dem, towards_sun, &sun_on_water);
    if let Some(data) = bounce_image.data.as_mut() {
        for (texel, c) in data.chunks_mut(4).zip(&canopy) {
            texel[3] = *c;
        }
    }
    info!("Tahiti: canopy sun baked in {:.1} s.", canopy_started.elapsed().as_secs_f32());
    // `BAKE_DUMP=dir` writes both bakes raw (RGBA8, the elevation model's size) for inspection
    if let Ok(dir) = std::env::var("BAKE_DUMP") {
        let _ = std::fs::write(format!("{dir}/bake_{}x{}.rgba", dem.width, dem.height), bake_image.data.as_deref().unwrap_or_default());
        let _ = std::fs::write(format!("{dir}/bounce_{}x{}.rgba", dem.width, dem.height), bounce_image.data.as_deref().unwrap_or_default());
    }
    let bounce = images.add(bounce_image);
    let bake = images.add(bake_image);
    commands.insert_resource(TreeBake { bake: bake.clone(), bounce: bounce.clone(), grid: Vec4::new(-dem.half_extent().x, -dem.half_extent().y, dem.east, dem.south), rock: mountain.clone() });
    let half = dem.half_extent();
    let material = materials.add(TerrainMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(canopy_texture),
            perceptual_roughness: 0.9,
            reflectance: 0.3,
            ..default()
        },
        extension: TerrainExtension {
            // (the crowns drawn on the ground begin where the real ones end)
            fade: Vec4::new(canopy_fade().0, canopy_fade().1, canopy_fade().0, canopy_fade().1),
            sand_albedo: sand[0].clone(),
            sand_normal: sand[1].clone(),
            sand_arm: sand[2].clone(),
            bake_grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
            bake,
            bounce,
            patch: NO_PATCH,
            shore_map: None,
            shore_rect: Vec4::ZERO,
            mud_albedo: sediment[0].clone(),
            mud_normal: sediment[1].clone(),
            gravel_albedo: sediment[2].clone(),
            gravel_normal: sediment[3].clone(),
            gravel_arm: sediment[4].clone(),
            floor_albedo: sediment[5].clone(),
            floor_normal: sediment[6].clone(),
            mountain_colour: mountain[0].clone(),
            mountain_normal: mountain[1].clone(),
            tile_albedo: tiles.albedo,
            tile_normal: tiles.normal,
            cloud_shades: crate::cumulus::SHADE_MAP,
            foam: crate::sea::FOAM_MAP,
            canopy_shades: crate::canopy_shade::SHADE_MAP,
            voxel_ground: crate::voxel_light::GROUND,
            voxel_sunlit: crate::voxel_light::SUNLIT,
            voxel_sky: crate::voxel_light::SKY,
            origin: Vec4::ZERO,
            marks: SandMarkList::default(),
            sand_zones: dem.sand_zones(),
            relief_near: crate::relief::map(0),
            relief_far: crate::relief::map(1),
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
                    // (with the FFT ocean's real transmission the lagoon's and reef's floor must be
                    // there to be seen: out to 2.5 km from the coast)
                    let reach = if fft_ocean() { 2500.0 } else { 40.0 };
                    // (and an atoll's whole lagoon, kilometres from its motus)
                    let lagoon = || {
                        let half = dem.half_extent();
                        let p = Vec2::new((i as f32 + 0.5) * dem.east - half.x, (j as f32 + 0.5) * dem.south - half.y);
                        dem.atoll_rim(p.x, p.y).is_some_and(|rim| rim < 200.0)
                    };
                    if dem.data[j * dem.width + i] > 0.5 || dem.coast[j * dem.width + i] < reach || (fft_ocean() && lagoon()) {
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
                ChildOf(root),
                Mesh3d(chunk_meshes[coarsest].clone().unwrap()),
                MeshMaterial3d(material.clone()),
                level_tag(coarsest, centre.y),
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

    // The ocean: a grid that follows the camera, waves in its vertex shader
if fft_ocean() {
        spawn_fft_ocean(commands);
        commands.insert_resource(FftCalm {
            map: images.add(calm_texture(&dem, &sun_on_water)),
            rect: Vec4::new(-half.x, -half.y, dem.size().x, dem.size().y),
        });
        // The reef's surf over it: this file's breakers (lip, rolling whitewater, sets along an
        // irregular crest, shore break), drawn alone as a blended layer just above the water
        let foam = ocean_materials.add(OceanMaterial {
            grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
            origin: Vec4::ZERO,
            waves: Vec4::new(0.8, 0.6, 1.0, 1.0),
            sea: images.add(sea_texture(&dem)),
            sand: sand[0].clone(),
            spectrum: images.add(ocean_fft::ocean_texture(Vec2::new(0.8, 0.6), 9.0)),
            foam: crate::sea::FOAM_MAP,
        });
        commands.spawn((
            Mesh3d(meshes.add(ocean_mesh())),
            MeshMaterial3d(foam),
            // `SURF=0` hides it (to see the FFT water alone)
            if std::env::var("SURF").is_ok_and(|v| v == "0") { Visibility::Hidden } else { Visibility::Inherited },
            // (just above sea level: higher, it floated over the low ground of river mouths)
            Transform::from_xyz(0.0, 0.12, 0.0),
            NotShadowCaster,
            bevy::camera::visibility::NoFrustumCulling,
            SurfLayer,
        ));
    } else {
        let ocean = ocean_materials.add(OceanMaterial {
            grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
            origin: Vec4::ZERO,
            waves: Vec4::new(0.8, 0.6, 1.0, 0.0),
            sea: images.add(sea_texture(&dem)),
            sand: sand[0].clone(),
            spectrum: images.add(ocean_fft::ocean_texture(Vec2::new(0.8, 0.6), 9.0)),
            foam: crate::sea::FOAM_MAP,
        });
        commands.spawn((
        Mesh3d(meshes.add(ocean_mesh())),
        MeshMaterial3d(ocean),
        Transform::from_xyz(0.0, 0.0, 0.0),
        NotShadowCaster,
        // It moves with the camera: never culled by its old bounds
        bevy::camera::visibility::NoFrustumCulling,
        OceanSurface,
    ));
    }
    info!(
        "Tahiti: {} terrain chunks, coarse levels built in {:.1} s.",
        chunks.len(),
        started.elapsed().as_secs_f32()
    );
    let patch = Patch {
        entity: commands
            .spawn((ChildOf(root), MeshMaterial3d(material.clone()), MeshTag::new(PATCH_UNTIL), NotShadowCaster, Visibility::Hidden))
            .id(),
        shown: None,
        pending: None,
        shore: None,
        eye: Vec2::ZERO,
        pace: Vec2::ZERO,
    };
    commands.insert_resource(Island { dem, chunks, material, patch });
}

/// Keeps the fine patch around the camera: rebuilt in the background once the camera has moved
/// [`PATCH_STRAY`] from its centre, hidden from high up (where it is the chunks' surface all over:
/// [`PATCH_UNTIL`]), and the chunks told where to bury themselves under it.
fn update_patch(
    commands: &mut Commands,
    island: &mut Island,
    eye: Vec3,
    offset: Vec2,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
    materials: &mut Assets<TerrainMaterial>,
    waters: &mut Assets<bevy_fft::prelude::WaterSurfaceMaterial>,
) {
    let dem = island.dem.clone();
    // How near the ground is anywhere the patch would draw it near by: a mountain's face beside or ahead is as near as
    // the ground under the eye. (By that alone it came in over a whole wall at once, a hundred metres from it, flown at
    // level over the valley below)
    let above = if std::env::var("PATCH").is_ok_and(|v| v == "0") {
        f32::INFINITY
    } else {
        let mut least = eye.y - dem.ground(eye.x, eye.z).max(0.0);
        for ring in [70.0_f32, 140.0, 210.0] {
            for k in 0..12 {
                let q = eye.xz() + Vec2::from_angle((k as f32 + ring / 70.0 * 0.5) / 12.0 * std::f32::consts::TAU) * ring;
                least = least.min(Vec2::new(ring, (eye.y - dem.ground(q.x, q.y).max(0.0)).max(0.0)).length());
            }
        }
        least
    };
    // (the shader compares it with world positions: in render coordinates)
    let set_rect = |materials: &mut Assets<TerrainMaterial>, handle: &Handle<TerrainMaterial>, rect: Vec4| {
        let rect = if rect == NO_PATCH { rect } else { rect - Vec4::new(offset.x, offset.y, offset.x, offset.y) };
        if let Some(mut material) = materials.get_mut(handle)
            && material.extension.patch != rect
        {
            material.extension.patch = rect;
        }
    };
    // What the sea and the sand are told of the shore: where its map lies, in render coordinates
    let set_shore = |materials: &mut Assets<TerrainMaterial>, waters: &mut Assets<bevy_fft::prelude::WaterSurfaceMaterial>, handle: &Handle<TerrainMaterial>, shore: Option<(&Handle<Image>, Vec2)>| {
        let rect = shore.map_or(Vec4::ZERO, |(_, at)| (at - offset).extend(PATCH_SIZE / PATCH_QUADS as f32).extend(PATCH_QUADS as f32 + 1.0));
        let map = shore.map(|(map, _)| map.clone());
        if materials.get(handle).is_some_and(|m| m.extension.shore_rect != rect || m.extension.shore_map != map)
            && let Some(mut material) = materials.get_mut(handle)
        {
            (material.extension.shore_rect, material.extension.shore_map) = (rect, map.clone());
        }
        let stale: Vec<_> = waters.iter().filter(|(_, m)| m.extension.shore_rect != rect || m.extension.shore_map != map).map(|(id, _)| id).collect();
        for id in stale {
            if let Some(mut material) = waters.get_mut(id) {
                (material.extension.shore_rect, material.extension.shore_map) = (rect, map.clone());
            }
        }
    };
    if above > 220.0 {
        if island.patch.shown.take().is_some() {
            commands.entity(island.patch.entity).insert(Visibility::Hidden);
            set_rect(materials, &island.material, NO_PATCH);
            island.patch.shore = None;
            set_shore(materials, waters, &island.material, None);
        }
        return;
    }
    // A finished build replaces the patch shown
    if let Some((origin, made)) = &mut island.patch.pending
        && let Ok((mesh, shore)) = made.get_mut().unwrap().try_recv()
    {
        let origin = *origin;
        island.patch.pending = None;
        island.patch.shore = shore.map(|map| images.add(map));
        if stream_log() {
            info!("STREAM_LOG: patch moved to {origin}");
        }
        commands
            .entity(island.patch.entity)
            .insert((Mesh3d(meshes.add(mesh)), Visibility::Visible));
        island.patch.shown = Some(origin);
        // The chunks bury what lies inside the patch's border
        let inner = PATCH_BORDER;
        set_rect(
            materials,
            &island.material,
            Vec4::new(origin.x + inner, origin.y + inner, origin.x + PATCH_SIZE - inner, origin.y + PATCH_SIZE - inner),
        );
    }
    // (again every frame: the render origin may have moved)
    if let Some(origin) = island.patch.shown {
        let inner = PATCH_BORDER;
        set_rect(
            materials,
            &island.material,
            Vec4::new(origin.x + inner, origin.y + inner, origin.x + PATCH_SIZE - inner, origin.y + PATCH_SIZE - inner),
        );
        let shore = island.patch.shore.clone();
        set_shore(materials, waters, &island.material, shore.as_ref().map(|map| (map, origin)));
    }
    // (laid out round where the camera will be when it is ready: it goes on meanwhile)
    let gone = eye.xz() - island.patch.eye;
    island.patch.eye = eye.xz();
    if gone.length() < 10.0 {
        island.patch.pace = island.patch.pace.lerp(gone, 0.1);
    }
    let ahead = eye.xz() + (island.patch.pace * 30.0).clamp_length_max(40.0);
    let centre = |origin: Vec2| origin + Vec2::splat(PATCH_SIZE * 0.5);
    let far = island.patch.shown.is_none_or(|origin| centre(origin).distance(ahead) > PATCH_STRAY);
    if far && island.patch.pending.is_none() {
        // On whole steps of its own, so that a patch has its points where the last one had them
        let snap = PATCH_SIZE / PATCH_QUADS as f32 * 8.0;
        let origin = ((ahead - Vec2::splat(PATCH_SIZE * 0.5)) / snap).round() * snap;
        let dem = dem.clone();
        let (made, pending) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let mesh = patch_mesh(&dem, origin);
            if stream_log() {
                info!("STREAM_LOG: a patch laid out in {:.0} ms", started.elapsed().as_secs_f32() * 1000.0);
            }
            let _ = made.send(mesh);
        });
        island.patch.pending = Some((origin, std::sync::Mutex::new(pending)));
    }
}

/// Tells the materials where the render origin is, when it moved (see `origin.rs`).
pub fn apply_origin(
    origin: Res<MapOrigin>,
    island: Option<Res<Island>>,
    calm: Option<Res<FftCalm>>,
    mut terrain: ResMut<Assets<TerrainMaterial>>,
    mut world_origin: ResMut<bevy::render::globals::WorldOrigin>,
    mut oceans: ResMut<Assets<OceanMaterial>>,
    mut waters: ResMut<Assets<bevy_fft::prelude::WaterSurfaceMaterial>>,
    mut applied: Local<Option<Vec2>>,
    mut shifted: MessageReader<super::origin::OriginShifted>,
    foam: Option<ResMut<bevy_fft::water::WaterOriginShift>>,
) {
    // The sea's foam, carried from frame to frame by world position, moves with the world
    if let Some(mut foam) = foam {
        for super::origin::OriginShifted(delta) in shifted.read() {
            foam.0 -= *delta;
        }
    }
    let Some(island) = island else {
        return;
    };
    let o = origin.offset;
    // For the trees' shader (`globals.origin`): their materials are left alone, see there
    if world_origin.0 != o {
        world_origin.0 = o;
    }
    if *applied == Some(o) {
        return;
    }
    // (materials made later are given the offset as they are made; until the sea's surface
    // exists this runs again)
    let shift = Vec4::new(o.x, o.y, 0.0, 0.0);
    let dem = &island.dem;
    let grid = Vec4::new(dem.corner.x, dem.corner.y, dem.east, dem.south);
    let ids: Vec<_> = terrain.ids().collect();
    for id in ids {
        if let Some(mut m) = terrain.get_mut(id) {
            m.extension.bake_grid = grid - shift;
            m.extension.origin = shift;
        }
    }
    let ids: Vec<_> = oceans.ids().collect();
    for id in ids {
        if let Some(mut m) = oceans.get_mut(id) {
            // (z and w are the reef's sets, `journey::pass_sets`)
            (m.origin.x, m.origin.y) = (shift.x, shift.y);
        }
    }
    let ids: Vec<_> = waters.ids().collect();
    let mut sea = calm.is_none();
    for id in ids {
        if let (Some(mut m), Some(calm)) = (waters.get_mut(id), &calm) {
            m.extension.calm_rect = calm.rect - shift;
            sea = true;
        }
    }
    if sea {
        *applied = Some(o);
    }
}

/// `STREAM_LOG=1`: what the streaming changed, to set beside a run of stills (`FRAMES`).
fn stream_log() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("STREAM_LOG").is_ok())
}

/// The level of detail chunk `chunk` wants at `distance` metres.
fn wanted_lod(distance: f32) -> usize {
    LOD_DISTANCE
        .iter()
        .position(|&d| distance < d)
        .unwrap_or(LOD_DISTANCE.len())
}

/// The flat floor of the deep sea (see [`follow_ocean`]).
#[derive(Component)]
pub struct DeepFloor;

/// Keeps the ocean's grid centred under the camera (its waves are fixed in the world).
pub fn follow_ocean(
    mut commands: Commands,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut oceans: Query<&mut Transform, (With<OceanSurface>, Without<SurfLayer>)>,
    mut layers: Query<&mut Transform, With<SurfLayer>>,
    island: Option<Res<Island>>,
    mut floor: Local<Option<Entity>>,
    mut floors: Query<&mut Transform, (With<DeepFloor>, Without<OceanSurface>, Without<SurfLayer>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let eye = camera.translation();
    // The deep sea's floor: flat, 400 m down, under the camera, wherever the map has none (the
    // terrain's chunks stop a few kilometres off the reefs). The water over it is as dark as
    // over no floor at all, but the water's optics measure their depth against something.
    if island.is_some() {
        match *floor {
            None => {
                *floor = Some(
                    commands
                        .spawn((
                            DeepFloor,
                            Mesh3d(meshes.add(Plane3d::default().mesh().size(1.0, 1.0))),
                            MeshMaterial3d(materials.add(StandardMaterial {
                                base_color: Color::srgb(0.02, 0.03, 0.045),
                                perceptual_roughness: 1.0,
                                reflectance: 0.0,
                                ..default()
                            })),
                            Transform::from_xyz(eye.x, -400.0, eye.z).with_scale(Vec3::new(160_000.0, 1.0, 160_000.0)),
                            NotShadowCaster,
                            bevy::camera::visibility::NoFrustumCulling,
                        ))
                        .id(),
                );
            }
            Some(_) => {
                for mut transform in &mut floors {
                    // (in steps of a kilometre: nothing on it to see slide)
                    transform.translation = Vec3::new((eye.x / 1000.0).round() * 1000.0, -400.0, (eye.z / 1000.0).round() * 1000.0);
                }
            }
        }
    }
    for mut transform in &mut oceans {
        transform.translation = Vec3::new(eye.x, transform.translation.y, eye.z);
    }
    // The surf and sky layer over the FFT water rides above its crests (the swell rose through
    // a sheet at sea level and hid it in patches): higher when seen from higher, where a few
    // metres of parallax are invisible
    for mut transform in &mut layers {
        transform.translation = Vec3::new(eye.x, (eye.y * 0.012).clamp(0.12, 3.5), eye.z);
    }
}

pub fn stream_terrain(
    mut commands: Commands,
    island: Option<ResMut<Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut shown: Query<&mut Mesh3d>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    mut waters: ResMut<Assets<bevy_fft::prelude::WaterSurfaceMaterial>>,
    origin: Res<MapOrigin>,
) {
    let (Some(mut island), Some(camera)) = (island, cameras.iter().next()) else {
        return;
    };
    // (the map is asked in map coordinates: see `origin.rs`)
    let eye = origin.map(camera.translation());
    update_patch(&mut commands, &mut island, eye, origin.offset, &mut meshes, &mut images, &mut materials, &mut waters);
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
        // Start the wanted level if it is missing, and the one wanted a little nearer: it is the
        // same as this one where it takes over, and no longer some way on
        for lod in [wanted, wanted_lod(distance * 0.86)] {
            if chunk.meshes[lod].is_none() && !chunk.pending.contains_key(&lod) && in_flight < 6 {
                let dem = dem.clone();
                let (cx, cz) = (chunk.cx, chunk.cz);
                chunk
                    .pending
                    .insert(lod, pool.spawn(async move { chunk_mesh(&dem, cx, cz, lod) }));
                in_flight += 1;
            }
        }
        // Show the finest ready level not finer than wanted, or the finer one shown until it is
        // (it has become the next one by this distance)
        let best = if chunk.meshes[wanted].is_none() && chunk.shown < wanted {
            chunk.shown
        } else {
            (wanted..LOD_QUADS.len())
                .find(|&lod| chunk.meshes[lod].is_some())
                .unwrap_or(LOD_QUADS.len() - 1)
        };
        if best != chunk.shown {
            if stream_log() {
                info!("STREAM_LOG: chunk {k} level {} to {best}, {distance:.0} m away", chunk.shown);
            }
            if let Ok(mut mesh) = shown.get_mut(chunk.entity) {
                mesh.0 = chunk.meshes[best].clone().unwrap();
            }
            commands.entity(chunk.entity).insert(level_tag(best, chunk.centre.y));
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

/// The island's tree material: the standard material plus the terrain's lighting bake
/// (`trade_wind_tree.wesl`), so mountain shadows and sky occlusion reach the canopy.
pub type TreeMaterial = bevy::pbr::ExtendedMaterial<StandardMaterial, TreeBakeExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct TreeBakeExtension {
    #[texture(100)]
    #[sampler(101)]
    pub bake: Handle<Image>,
    /// x, z of the bake's north-west corner, metres per texel east and south.
    #[uniform(102)]
    pub bake_grid: Vec4,
    /// Baked bounce light (see `bounce_bake`).
    #[texture(103)]
    pub bounce: Handle<Image>,
    /// The crown in the model's own space: centre x, y, z and horizontal radius; for leaves.
    #[uniform(104)]
    pub crown: Vec4,
    /// x: 1 for leaves, 0 for bark.
    #[uniform(105)]
    pub flags: Vec4,
    /// The land's relief and light around the camera (`relief.rs`), finer and coarser.
    #[texture(106)]
    #[sampler(108)]
    pub relief_near: Handle<Image>,
    #[texture(107)]
    pub relief_far: Handle<Image>,
    /// The foliage tiles of `docs/trade_wind/grow_trees.py`, a layer a kind of leaf: albedo and
    /// how open each point is; normal and height. For the grown trees (`flags.w`).
    #[texture(109, dimension = "2d_array")]
    #[sampler(111)]
    pub tile_albedo: Option<Handle<Image>>,
    #[texture(110, dimension = "2d_array")]
    pub tile_normal: Option<Handle<Image>>,
    /// The clouds' shade (`cumulus::SHADE_MAP`).
    #[texture(112, dimension = "2d_array")]
    pub cloud_shades: Handle<Image>,
    /// The grown plants' crowns seen from all round, a layer a plant in `GROWN`'s order: which way
    /// they face and how open; their tone, how far out they stand, heads and creases.
    #[texture(113, dimension = "2d_array")]
    pub form_a: Option<Handle<Image>>,
    #[texture(114, dimension = "2d_array")]
    pub form_b: Option<Handle<Image>>,
    /// Each one's radius, its foot over the ground and its height over that.
    #[uniform(115)]
    pub form_sizes: [Vec4; GROWN.len()],
    /// The forest's shade (`canopy_shade::SHADE_MAP`).
    #[texture(116, dimension = "2d_array")]
    pub canopy_shades: Handle<Image>,
    /// The light from voxels (`voxel_light.rs`).
    #[texture(117, dimension = "2d_array")]
    pub voxel_ground: Handle<Image>,
    #[texture(118, dimension = "3d")]
    pub voxel_sunlit: Handle<Image>,
    #[texture(119, dimension = "3d")]
    pub voxel_sky: Handle<Image>,
}

impl bevy::pbr::MaterialExtension for TreeBakeExtension {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_tree.wesl".into()
    }
    fn deferred_fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_tree.wesl".into()
    }
    fn meshlet_mesh_fragment_shader() -> bevy::shader::ShaderRef {
        "shaders/trade_wind_tree.wesl".into()
    }
}

/// The lighting bake, for the trees' materials.
#[derive(Resource, Clone)]
pub struct TreeBake {
    pub bake: Handle<Image>,
    pub bounce: Handle<Image>,
    pub grid: Vec4,
    /// The mountain's own rock and moss (the terrain's layers: colour with height, normal), the grain
    /// of rocks seen close to.
    pub rock: [Handle<Image>; 2],
}

/// The crown of a tree model (a GLB whose leaf material's name contains "leaves" or "leaf"):
/// the centre of its leaves' bounds and their mean horizontal half extent, in model units.
/// Falls back to a generic broadleaf crown if the file can't be read.
pub fn crown_of(path: &str) -> Vec4 {
    let fallback = Vec4::new(0.0, 0.65, 0.0, 0.35);
    let Ok(bytes) = std::fs::read(path) else {
        return fallback;
    };
    if bytes.len() < 20 {
        return fallback;
    }
    let len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes[20..(20 + len).min(bytes.len())]) else {
        return fallback;
    };
    let materials = json["materials"].as_array().cloned().unwrap_or_default();
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for mesh in json["meshes"].as_array().into_iter().flatten() {
        for prim in mesh["primitives"].as_array().into_iter().flatten() {
            let name = prim["material"].as_u64().and_then(|m| materials.get(m as usize)).and_then(|m| m["name"].as_str()).unwrap_or("");
            if !name.to_lowercase().contains("lea") {
                continue;
            }
            let Some(acc) = prim["attributes"]["POSITION"].as_u64().map(|a| &json["accessors"][a as usize]) else {
                continue;
            };
            let v = |k: &str| Vec3::new(acc[k][0].as_f64().unwrap_or(0.0) as f32, acc[k][1].as_f64().unwrap_or(0.0) as f32, acc[k][2].as_f64().unwrap_or(0.0) as f32);
            lo = lo.min(v("min"));
            hi = hi.max(v("max"));
        }
    }
    if lo.x > hi.x {
        return fallback;
    }
    let c = (lo + hi) * 0.5;
    Vec4::new(c.x, c.y, c.z, ((hi.x - lo.x) + (hi.z - lo.z)) * 0.25)
}

/// One kind of tree the island streams: its meshes, materials and size range.
#[derive(Clone)]
pub struct TreeKind {
    pub bark: Handle<bevy::pbr::experimental::meshlet::MeshletMesh>,
    /// What is too thin to be seen from a hundred metres on, where its bark is without it ([`TWIGS_OUT`]).
    pub twigs: Option<Handle<bevy::pbr::experimental::meshlet::MeshletMesh>>,
    pub leaves: Handle<bevy::pbr::experimental::meshlet::MeshletMesh>,
    pub bark_material: Handle<StandardMaterial>,
    pub leaf_material: Handle<StandardMaterial>,
    /// The crown in the model's space: centre and horizontal radius (see [`crown_of`]).
    pub crown: Vec4,
    /// Scale range.
    pub scale: (f32, f32),
    /// Extra horizontal scale range: open-grown tropical crowns are broader than the
    /// forest-grown models.
    pub widen: (f32, f32),
    /// Relative share of the planting points of its group (broadleaf or palm).
    pub weight: f32,
    pub palm: bool,
    /// What `docs/trade_wind/grow_trees.py` grew, if it did.
    pub grown: Option<Grown>,
}

/// A grown plant's place in the forest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grown {
    pub sort: Sort,
    /// Its crown's radius in metres, at scale 1.
    pub radius: f32,
    /// Its number among [`GROWN`].
    pub number: usize,
}

/// The sorts of grown plants, each with two or three variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    /// The great dark domes (mape, mango).
    Mape,
    /// Purau: lower, paler, sprawling.
    Purau,
    /// Albizia: wide pale umbrellas standing over the rest.
    Albizia,
    /// The small trees between them.
    Small,
    /// The shrubs of ridges and steep slopes.
    Scrub,
    /// Thickets of false staghorn fern.
    Fern,
}

impl Grown {
    /// By the name of the plant's file (`Mape_A`).
    pub fn named(name: &str) -> Option<Self> {
        let (sort, radius) = match name {
            "Mape_A" => (Sort::Mape, 7.2),
            "Mape_B" => (Sort::Mape, 6.2),
            "Mape_C" => (Sort::Mape, 8.2),
            "Purau_A" => (Sort::Purau, 5.0),
            "Purau_B" => (Sort::Purau, 4.2),
            "Purau_C" => (Sort::Purau, 5.8),
            "Albizia_A" => (Sort::Albizia, 9.5),
            "Albizia_B" => (Sort::Albizia, 8.0),
            "Small_A" => (Sort::Small, 3.0),
            "Small_B" => (Sort::Small, 2.6),
            "Small_C" => (Sort::Small, 3.4),
            "Scrub_A" => (Sort::Scrub, 2.2),
            "Scrub_B" => (Sort::Scrub, 1.7),
            "Scrub_C" => (Sort::Scrub, 2.8),
            "Fern_A" => (Sort::Fern, 2.6),
            "Fern_B" => (Sort::Fern, 2.0),
            _ => return None,
        };
        Some(Self { sort, radius, number: GROWN.iter().position(|grown| *grown == name)? })
    }
}

/// The grown plants the island uses, in the forest's order.
pub const GROWN: [&str; 16] = [
    "Mape_A", "Mape_B", "Mape_C", "Purau_A", "Purau_B", "Purau_C", "Albizia_A", "Albizia_B", "Small_A", "Small_B", "Small_C", "Scrub_A",
    "Scrub_B", "Scrub_C", "Fern_A", "Fern_B",
];
/// The kinds of leaf, in the order of their tiles' layers (`LAYERS` in `grow_trees.py`).
/// (then the patches of wood and of ferns and shrubs seen from above, for the land past the last of
/// them: `make_canopy`)
pub const FOLIAGE_TILES: [&str; 7] = ["broad", "purau", "feather", "scrub", "fern", "wood", "heath"];

/// The foliage tiles and the crowns' forms, for the grown trees' material.
#[derive(Resource, Clone)]
pub struct FoliageTiles {
    pub albedo: Handle<Image>,
    pub normal: Handle<Image>,
    pub forms: [Handle<Image>; 2],
    pub form_sizes: [Vec4; GROWN.len()],
}

/// The sizes of the grown plants' crowns (`form_sizes` in `grow_trees.py`).
pub fn form_sizes() -> [Vec4; GROWN.len()] {
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    let bytes = std::fs::read(format!("{root}/assets/trade_wind/grown/forms.bin")).unwrap_or_default();
    let rows: Vec<Vec4> = bytes.chunks_exact(16).map(|row| Vec4::from_array(bytemuck::pod_read_unaligned(row))).collect();
    if rows.len() != GROWN.len() {
        warn!("assets/trade_wind/grown/forms.bin does not match the grown plants: run docs/trade_wind/grow_trees.py");
    }
    std::array::from_fn(|k| rows.get(k).copied().unwrap_or(Vec4::ONE))
}

/// The real trees around the camera, planted in blocks of [`BLOCK_CELLS`] by as many cells.
#[derive(Resource)]
pub struct Forest {
    pub kinds: Vec<TreeKind>,
    /// Each kind's bark and leaf materials with the bake, made once the bake exists.
    baked: Vec<(Handle<TreeMaterial>, Handle<TreeMaterial>)>,
    blocks: HashMap<(i32, i32), Block>,
    /// Blocks being planted on background threads.
    pending: HashMap<(i32, i32), (bool, Task<BlockTrees>)>,
    /// The kinds again, for those threads.
    shared: Arc<Vec<TreeKind>>,
    /// What other entities have taken the place of, and for how many frames yet it is drawn all
    /// the same: those take a frame or two to be drawn themselves, and the hillside was bare for
    /// it (they are the same trees in the same places: two of one show as one).
    leaving: Vec<(u32, Drawn)>,
}

/// A block's trees: for each of its cells, where they stand, by kind.
pub type BlockTrees = Vec<Vec<(usize, bevy::pbr::experimental::meshlet::MeshletCell)>>;

struct Block {
    trees: BlockTrees,
    /// Whether its small plants are in it ([`fine_plants`]).
    fine: bool,
    drawn: Drawn,
    /// How high its highest tree's foot stands, metres.
    top: f32,
}

/// How a block is drawn.
enum Drawn {
    /// Cell by cell, near: each cell's leaves by kind, its bark where that is drawn
    /// ([`LEAVES_ONLY`]), and its twigs where those are ([`TWIGS_OUT`]).
    Cells(Vec<[Vec<Entity>; 3]>),
    /// As one, far off ([`WHOLE_BLOCKS`]): one entity for all its trees of a kind.
    Whole(Vec<Entity>),
    /// Not at all: it lies under the sea of cloud the camera is above ([`CloudFloor`]).
    Hidden,
}

/// The closed sea of cloud the camera is above, if it is (the journey's chapter 5): the height of
/// its crests over the middle of the high island, and where that is (`journey::cloud_floor`). What
/// stands under its hollows is not seen, and 150,000 clusters of forest were drawn there.
#[derive(Resource, Default, PartialEq)]
pub struct CloudFloor(pub Option<(f32, Vec2, Option<crate::game::journey::Cut>)>);

impl Drawn {
    fn despawn(&mut self, commands: &mut Commands) {
        let mut all = |entities: &mut Vec<Entity>| {
            for entity in entities.drain(..) {
                commands.entity(entity).despawn();
            }
        };
        match self {
            Drawn::Cells(cells) => cells.iter_mut().flatten().for_each(all),
            Drawn::Whole(leaves) => all(leaves),
            Drawn::Hidden => {}
        }
    }
}

impl Forest {
    /// What stands in the cells that a rectangle of the map touches, by kind. `None` while some of
    /// it is not planted yet (with its small plants, if `fine`); what is further from the camera
    /// than anything is planted (`eye`) counts as bare.
    pub fn standing(&self, min: Vec2, max: Vec2, fine: bool, eye: Vec2) -> Option<Vec<(usize, Arc<[Transform]>)>> {
        let (a, b) = ((min / BLOCK).floor().as_ivec2(), (max / BLOCK).floor().as_ivec2());
        let mut out = Vec::new();
        for z in a.y..=b.y {
            for x in a.x..=b.x {
                let corner = Vec2::new(x as f32, z as f32) * BLOCK;
                let Some(block) = self.blocks.get(&(x, z)).filter(|block| block.fine || !fine) else {
                    if eye.clamp(corner, corner + BLOCK).distance(eye) > tree_radius() - 10.0 {
                        continue;
                    }
                    return None;
                };
                for (k, cell) in block.trees.iter().enumerate() {
                    let cell_min = corner + Vec2::new((k as i32 % BLOCK_CELLS) as f32, (k as i32 / BLOCK_CELLS) as f32) * TREE_CELL;
                    if cell_min.cmpgt(max).any() || (cell_min + TREE_CELL).cmplt(min).any() {
                        continue;
                    }
                    out.extend(cell.iter().map(|(kind, trees)| (*kind, trees.instances.clone())));
                }
            }
        }
        Some(out)
    }

    pub fn new(kinds: Vec<TreeKind>) -> Self {
        let shared = Arc::new(kinds.clone());
        Self { kinds, baked: Vec::new(), blocks: HashMap::default(), pending: HashMap::default(), shared, leaving: Vec::new() }
    }
}

/// Blocks planted at once on background threads (each takes one some ten milliseconds: the ground
/// under each of its points, rivers, slopes).
const PLANTING_AT_ONCE: usize = 12;

/// Side in metres of a cell of streamed trees.
pub const TREE_CELL: f32 = 64.0;
/// Cells along a block's side, and the block's own in metres. Trees are planted, kept and drawn
/// far off by the block: by the cell, six kilometres of forest would be 27,000 cells and some
/// 300,000 entities to look after every frame.
pub const BLOCK_CELLS: i32 = 4;
pub const BLOCK: f32 = TREE_CELL * BLOCK_CELLS as f32;
/// Out to here a block has its small trees, shrubs and ferns too (grown plants:
/// `planting::plant_block`); past it they are a pixel or two, and the ground is drawn as them.
/// (`FINE_PLANTS`)
fn fine_plants() -> f32 {
    static REACH: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *REACH.get_or_init(|| super::env_or("FINE_PLANTS", 1400.0))
}
/// From this far (metres to its nearest point) a block is drawn as one, without its understory,
/// hidden under the canopy. Its trees are the same, where they were: a tree this far off is one
/// cluster of a few dozen triangles, the coarsest voxels of its own leaves.
const WHOLE_BLOCKS: f32 = 1000.0;
/// Where the small trees, the shrubs and the ferns come in, each at its own distance
/// ([`MeshletFade`]), and the trunks: nearer than what they are drawn with does
/// ([`WHOLE_BLOCKS`], [`LEAVES_ONLY`]).
const SMALL_IN: (f32, f32) = (600.0, 960.0);
const BARK_IN: (f32, f32) = (520.0, 680.0);
/// Between these distances a tree's twigs, branches less than four centimetres thick, thin out pixel by
/// pixel: from where they are more than a pixel wide to where they are half of one. (To 95 m it cost half a
/// millisecond more, and nothing more was seen.) (They went all at once at
/// 35 to 45 m, and in an open crown that was seen. `TWIGS_OUT=from,to` for other distances.)
static TWIGS_OUT: std::sync::LazyLock<(f32, f32)> = std::sync::LazyLock::new(|| {
    let text = super::env_or("TWIGS_OUT", String::new());
    text.split_once(',').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))).unwrap_or((28.0, 64.0))
});
/// The trees within this many metres of the sea (`SHORE_DETAIL`, 0 for none) keep their finer
/// detail further from the camera ([`MeshletNearDetail`]: as at 60 m out to 120 m): the trees behind
/// a beach, as one sees them from the lagoon, not blocky. The island's inside keeps the usual, for
/// the frame rate (the user: "only trees that are within 300M from the shore, rest of the islands
/// could use the old setting").
fn shore_detail() -> f32 {
    static REACH: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *REACH.get_or_init(|| super::env_or("SHORE_DETAIL", 300.0))
}

/// Trees stand within this many metres of the camera (`TREE_RADIUS`); the canopy the terrain
/// draws carries the forest past them.
///
/// Four and a half kilometres: past that a crown is two or three pixels, and the far forest is lit
/// and speckled as they are (six, when it was painted differently, cost a third more trees).
/// (2.2 km before, when a far tree cost a few clusters and not one, and past it the slopes were a
/// painted canopy that read as cobbles.)
pub fn tree_radius() -> f32 {
    static RADIUS: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *RADIUS.get_or_init(|| super::env_or("TREE_RADIUS", 4500.0))
}
/// Spacing in metres of the fine planting grid: palms, the understory, the high scrub.
const TREE_SPACING: f32 = 8.0;

/// Canopy trees along a cell's side: one every 16 m (`CANOPY_PER_SIDE`, an even number, so the
/// staggered rows of neighbouring cells go on).
///
/// Their crowns are 15 to 33 m across, 24 on average: 16 m apart, about two overlap over any
/// point, as in a closed rain forest. They stood 8 m apart, on the fine grid: seven crowns
/// over every point, several times the leaves of a real forest, which hid each other, read
/// from the air as one even speckle with no crown to be told from the next, and were most of
/// the frame's cost.
fn canopy_per_side() -> i32 {
    static COUNT: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *COUNT.get_or_init(|| super::env_or("CANOPY_PER_SIDE", 4))
}

/// Share of the fine grid's points under the canopy with an understory tree (`UNDERSTORY`).
fn understory_share() -> f32 {
    static SHARE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SHARE.get_or_init(|| super::env_or("UNDERSTORY", 0.3))
}

/// Coconut palms per planting point: along the shore and over the coastal plain.
pub fn palm_density(dem: &Dem, x: f32, z: f32) -> f32 {
    let inland = dem.inland_distance(x, z);
    if dem.on_atoll(x, z) {
        // (right down to the sand: nothing on a motu stands more than a few metres over the sea)
        if dem.model(x, z) <= 0.5 || inland < 9.0 || !dry_foot(dem, x, z, 0.9) {
            return 0.0;
        }
        let edge = 1.0 - ((inland - 30.0) / 60.0).clamp(0.0, 1.0);
        return (0.5 * Dem::grove(x, z)).max(0.2 * edge) + 0.03;
    }
    if dem.model(x, z) <= 0.5 || inland < 12.0 || !dry_foot(dem, x, z, 1.2) {
        return 0.0;
    }
    let shore = (1.0 - ((inland - 40.0) / 250.0).clamp(0.0, 1.0)) * 0.16;
    // (on the coastal plain: not on a mountain's bare shoulder)
    let plain = (1.0 - dem.forest_cover(x, z)) * (1.0 - (dem.slope(x, z) * 3.0).min(1.0)) * 0.03 * (1.0 - ((dem.model(x, z) - 40.0) / 60.0).clamp(0.0, 1.0));
    // In groves: dense here, none there
    shore.max(plain) * (2.2 * (fbm(x / 120.0 + 40.0, z / 120.0, 2) + 0.1)).clamp(0.0, 2.0)
}

/// Whether a trunk can stand at `x`, `z` with its roots out of the sea: the drawn ground (whose
/// shoreline wanders some 20 m about the model's, see [`Dem::ground_at`]) at least `above`
/// metres up at the foot and a metre and a half around it, above the swash. (Palms 12 m
/// inland by the model stood in the sea where the drawn shore had wandered inland.)
pub fn dry_foot(dem: &Dem, x: f32, z: f32, above: f32) -> bool {
    dem.ground(x, z) >= above
        && [(1.5, 0.0), (-1.5, 0.0), (0.0, 1.5), (0.0, -1.5)].iter().all(|&(dx, dz)| dem.ground(x + dx, z + dz) >= above * 0.6)
}

/// The trees of one cell, by kind: positions from a jittered grid, kept by forest cover (for
/// broadleaf trees) or by [`palm_density`].
/// From this far (metres to a cell's nearest point) a cell draws its trees' leaves alone: their
/// trunks and twigs are a pixel wide and inside the crowns. (Only the bark comes and goes: the
/// leaves stay as they are, so nothing is seen to change there.)
const LEAVES_ONLY: f32 = 700.0;

fn plant_cell(dem: &Dem, kinds: &[TreeKind], key: (i32, i32)) -> Vec<Vec<Transform>> {
    let broadleaf: Vec<usize> = (0..kinds.len()).filter(|&k| !kinds[k].palm).collect();
    let palms: Vec<usize> = (0..kinds.len()).filter(|&k| kinds[k].palm).collect();
    let saplings: Vec<usize> = broadleaf.iter().copied().filter(|&k| kinds[k].weight < 1.0).collect();
    let canopy: Vec<usize> = broadleaf.iter().copied().filter(|&k| kinds[k].weight >= 1.0).collect();
    let mut out = vec![Vec::new(); kinds.len()];
    // A kind of the group, by weight, from `u` in 0..1
    let pick = |group: &[usize], u: f32| {
        let total: f32 = group.iter().map(|&k| kinds[k].weight).sum();
        let mut left = u * total;
        for &k in group {
            left -= kinds[k].weight;
            if left <= 0.0 {
                return k;
            }
        }
        group[group.len() - 1]
    };
    // The canopy on its own wide grid, its rows staggered; then the fine grid's palms, scrub and
    // understory
    for (crowns, per_side) in [(true, canopy_per_side()), (false, (TREE_CELL / TREE_SPACING) as i32)] {
    let spacing = TREE_CELL / per_side as f32;
    for gj in 0..per_side {
        for gi in 0..per_side {
            let seed = ((key.0 * 92_821 + key.1 * 68_917) * 131 + gj * per_side + gi) as u32 ^ if crowns { 0x5bd1_e995 } else { 0 };
            let h = |k: u32| {
                let mut v = seed.wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
                v ^= v >> 15;
                v = v.wrapping_mul(0x2c1b_3c6d);
                v ^= v >> 12;
                v as f32 / u32::MAX as f32
            };
            let stagger = if crowns { (gj & 1) as f32 * 0.5 - 0.25 } else { 0.0 };
            let x = key.0 as f32 * TREE_CELL + (gi as f32 + 0.5 + stagger + (h(1) - 0.5) * 0.9) * spacing;
            let z = key.1 as f32 * TREE_CELL + (gj as f32 + 0.5 + (h(2) - 0.5) * 0.9) * spacing;
            // No trees, palms included, in rivers, lakes or on the lake's delta and meadow
            if dem.model(x, z) <= 0.5 || dem.rivers.clearance(x, z) < 0.6 {
                continue;
            }
            let cover = dem.forest_cover(x, z);
            let near_shore = dem.inland_distance(x, z) < 45.0;
            // How tall trees grow here (lower up the mountain, dwarf in the cloud forest)
            let stature = dem.stature(x, z);
            // Above the tree line, scrub: the understory's saplings, kept low, in clumps, only
            // near by
            let scrub = if cover < 0.05 && dem.model(x, z) > 900.0 { dem.summit(x, z) } else { 0.0 };
            let palm = h(3) < palm_density(dem, x, z) && !palms.is_empty();
            let (kind, chance) = if crowns {
                // Closed forest: every point with real cover gets a tree (where no palm would
                // stand, as on the fine grid, and none among the scrub above the tree line)
                if palm || scrub > 0.0 || canopy.is_empty() {
                    continue;
                }
                (pick(&canopy, h(4)), cover.sqrt())
            } else if palm {
                // (the hard leaners, the odd seeds, only at the water's edge)
                (if near_shore { pick(&palms, h(4)) } else { palms[((h(4) * 3.0) as usize).min(2) * 2 % palms.len()] }, 1.0)
            } else if scrub > 0.0 && !saplings.is_empty() {
                // (in thickets, none between them: scattered single bushes read as dots)
                let clump = ((fbm(x / 30.0 + 3.0, z / 30.0 - 1.0, 2) - 0.12) / 0.12).clamp(0.0, 1.0);
                (saplings[((h(4) * saplings.len() as f32) as usize).min(saplings.len() - 1)], 0.6 * scrub * clump * (1.0 - dem.slope(x, z) / 1.6).clamp(0.0, 1.0))
            } else if !saplings.is_empty() {
                (pick(&saplings, h(4)), cover.sqrt() * understory_share())
            } else {
                continue;
            };
            if h(5) >= chance {
                continue;
            }
            // No trunk in the sea
            if !dry_foot(dem, x, z, 0.8) {
                continue;
            }
            let sapling = !kinds[kind].palm && kinds[kind].weight < 1.0;
            let (lo, hi) = kinds[kind].scale;
            // (up the mountain the same trees, smaller: the saplings less, they are small
            // already; above the tree line the saplings as knee- to head-high scrub)
            let stunted = if kinds[kind].palm {
                1.0
            } else if scrub > 0.0 {
                0.22 + 0.2 * h(10)
            } else if sapling {
                stature.sqrt().max(0.4)
            } else {
                stature.max(0.18)
            };
            let scale = (lo + (hi - lo) * h(6)) * stunted;
            let (wlo, whi) = kinds[kind].widen;
            let wide = scale * (wlo + (whi - wlo) * h(8));
            out[kind].push(
                Transform::from_xyz(x, dem.ground(x, z) - 0.3, z)
                    .with_rotation(Quat::from_rotation_y(if kinds[kind].palm && near_shore {
                        // Leaning out over the water (the mesh leans towards +x)
                        let d = |qx: f32, qz: f32| dem.inland_distance(qx, qz);
                        let sea = Vec2::new(d(x - 20.0, z) - d(x + 20.0, z), d(x, z - 20.0) - d(x, z + 20.0));
                        (-sea.y).atan2(sea.x) + (h(7) - 0.5) * 1.2
                    } else {
                        h(7) * std::f32::consts::TAU
                    }))
                    .with_scale(Vec3::new(wide, scale, wide)),
            );
        }
    }
    }
    out
}

/// Plants the blocks within [`tree_radius`] of the camera, nearest first, on background threads,
/// and draws each for its distance; those out of reach again go.
pub fn stream_trees(
    mut commands: Commands,
    forest: Option<ResMut<Forest>>,
    island: Option<Res<Island>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    tree_bake: Option<Res<TreeBake>>,
    standard: Res<Assets<StandardMaterial>>,
    mut tree_materials: ResMut<Assets<TreeMaterial>>,
    origin: Res<MapOrigin>,
    floor: Res<CloudFloor>,
    tiles: Option<Res<FoliageTiles>>,
) {
    use bevy::pbr::experimental::meshlet::{MeshletCell, MeshletFade, MeshletMesh3d, MeshletNearDetail, MeshletTwoSided, MeshletWindSway};
    let (Some(mut forest), Some(island), Some(camera), Some(tree_bake)) =
        (forest, island, cameras.iter().next(), tree_bake)
    else {
        return;
    };
    let forest = &mut *forest;
    if forest.baked.is_empty() {
        let mut make = |h: &Handle<StandardMaterial>, crown: Vec4, leaf: bool, grown: bool, palm: bool| {
            let tiles = tiles.as_deref().filter(|_| grown);
            tree_materials.add(TreeMaterial {
                base: standard.get(h).cloned().unwrap_or_default(),
                extension: TreeBakeExtension {
                    bake: tree_bake.bake.clone(),
                    // (in map coordinates: the shader adds `globals.origin` to its positions)
                    bake_grid: tree_bake.grid,
                    bounce: tree_bake.bounce.clone(),
                    // (a grown tree's own surfaces say how open they are: it has no crown)
                    crown: if grown { Vec4::ZERO } else { crown },
                    flags: Vec4::new(
                        // (2: a palm, whose fronds stand clear of each other: no dome)
                        if leaf && super::env_or("CROWNS", 1u8) != 0 { if palm { 2.0 } else { 1.0 } } else { 0.0 },
                        0.0,
                        0.0,
                        if grown && leaf { 1.0 } else { 0.0 },
                    ),
                    relief_near: crate::relief::map(0),
                    relief_far: crate::relief::map(1),
                    tile_albedo: tiles.map(|t| t.albedo.clone()),
                    tile_normal: tiles.map(|t| t.normal.clone()),
                    cloud_shades: crate::cumulus::SHADE_MAP,
                    canopy_shades: crate::canopy_shade::SHADE_MAP,
                    voxel_ground: crate::voxel_light::GROUND,
                    voxel_sunlit: crate::voxel_light::SUNLIT,
                    voxel_sky: crate::voxel_light::SKY,
                    form_a: tiles.map(|t| t.forms[0].clone()),
                    form_b: tiles.map(|t| t.forms[1].clone()),
                    form_sizes: tiles.map_or([Vec4::ONE; GROWN.len()], |t| t.form_sizes),
                },
            })
        };
        // (variants of one species share theirs)
        let mut made: HashMap<AssetId<StandardMaterial>, (Handle<TreeMaterial>, Handle<TreeMaterial>)> = HashMap::default();
        forest.baked = forest
            .kinds
            .iter()
            .map(|k| {
                made.entry(k.leaf_material.id())
                    .or_insert_with(|| {
                        let grown = k.grown.is_some();
                        (make(&k.bark_material, k.crown, false, grown, k.palm), make(&k.leaf_material, k.crown, true, grown, k.palm))
                    })
                    .clone()
            })
            .collect();
    }
    let eye = origin.map(camera.translation()).xz();
    // Metres from the eye to the nearest point of a square of the map
    let distance = |corner: Vec2, side: f32| eye.clamp(corner, corner + Vec2::splat(side)).distance(eye);
    let block_corner = |key: (i32, i32)| Vec2::new(key.0 as f32, key.1 as f32) * BLOCK;
    let cell_corner = |key: (i32, i32), cell: usize| {
        block_corner(key) + Vec2::new((cell as i32 % BLOCK_CELLS) as f32, (cell as i32 / BLOCK_CELLS) as f32) * TREE_CELL
    };
    let (kinds, baked) = (&forest.kinds, &forest.baked);
    let root = origin.root;
    // (whether a cell stands within `shore_detail` of the sea, any of its corners or its middle)
    let dem = &island.dem;
    let reach = shore_detail();
    let near_shore = |key: (i32, i32), cell: usize| -> bool {
        let c = cell_corner(key, cell);
        reach > 0.0 && [Vec2::splat(0.5), Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].iter().any(|f| {
            let p = c + *f * TREE_CELL;
            dem.inland_distance(p.x, p.y) < reach
        })
    };
    let leaving = &mut forest.leaving;
    leaving.retain_mut(|(frames, drawn)| {
        *frames -= 1;
        if *frames == 0 {
            if stream_log() {
                info!("STREAM_LOG: a block's former trees go");
            }
            drawn.despawn(&mut commands);
        }
        *frames > 0
    });
    // The forest's edge, tree by tree, over the canopy the terrain draws under it ([`canopy_fade`])
    let edge = (tree_radius() * 0.86, tree_radius() * 0.99);
    let leaves = |commands: &mut Commands, kind: usize, trees: MeshletCell, near: bool| {
        let mut e = commands.spawn((
                ChildOf(root),
                MeshletMesh3d(kinds[kind].leaves.clone()),
                MeshMaterial3d(baked[kind].1.clone()),
                MeshletWindSway(super::TREE_SWAY * if kinds[kind].palm { 3.0 } else { 1.0 }),
                MeshletTwoSided,
                {
                    let small = kinds[kind].grown.is_some_and(|grown| matches!(grown.sort, Sort::Small | Sort::Scrub | Sort::Fern));
                    let (from, to) = if small { SMALL_IN } else { edge };
                    MeshletFade { from, to, together: false }
                },
                trees,
            ));
        if near {
            e.insert(MeshletNearDetail);
        }
        e.id()
    };
    let bark = |commands: &mut Commands, kind: usize, trees: MeshletCell, near: bool| {
        let mut e = commands.spawn((
            ChildOf(root),
            MeshletMesh3d(kinds[kind].bark.clone()),
            MeshMaterial3d(baked[kind].0.clone()),
            MeshletWindSway(super::TREE_SWAY),
            MeshletFade { from: BARK_IN.0, to: BARK_IN.1, together: false },
            trees,
        ));
        if near {
            e.insert(MeshletNearDetail);
        }
        e.id()
    };
    let twigs = |commands: &mut Commands, kind: usize, trees: MeshletCell, near: bool| {
        let mesh = kinds[kind].twigs.clone()?;
        let twigs = (
            ChildOf(root),
            MeshletMesh3d(mesh),
            MeshMaterial3d(baked[kind].0.clone()),
            MeshletWindSway(super::TREE_SWAY),
            MeshletFade { from: TWIGS_OUT.0, to: TWIGS_OUT.1, together: true },
            trees,
        );
        let mut e = commands.spawn(twigs);
        if near {
            e.insert(MeshletNearDetail);
        }
        Some(e.id())
    };
    let draw = |commands: &mut Commands, key: (i32, i32), trees: &BlockTrees, whole: bool| -> Drawn {
        if !whole {
            let cells = trees.iter().enumerate().map(|(k, cell)| {
                let near = near_shore(key, k);
                [cell.iter().map(|(kind, t)| leaves(commands, *kind, t.clone(), near)).collect(), Vec::new(), Vec::new()]
            });
            return Drawn::Cells(cells.collect());
        }
        let mut all: Vec<Vec<Transform>> = vec![Vec::new(); kinds.len()];
        for (kind, t) in trees.iter().flatten() {
            let large = match kinds[*kind].grown {
                Some(grown) => !matches!(grown.sort, Sort::Small | Sort::Scrub | Sort::Fern),
                None => kinds[*kind].palm || kinds[*kind].weight >= 1.0,
            };
            if large {
                all[*kind].extend_from_slice(&t.instances);
            }
        }
        let some = all.into_iter().enumerate().filter(|(_, t)| !t.is_empty());
        Drawn::Whole(some.map(|(kind, t)| leaves(commands, kind, MeshletCell::new(t), false)).collect())
    };
    forest.blocks.retain(|key, block| {
        let d = distance(block_corner(*key), BLOCK);
        if d > tree_radius() + BLOCK {
            block.drawn.despawn(&mut commands);
            return false;
        }
        // (a tree stands up to 35 m above its foot)
        let hidden = floor.0.is_some_and(|(top, centre, cut)| {
            let at = block_corner(*key) + BLOCK * 0.5;
            let hollows = crate::game::journey::cloud_floor(top, centre, at).0 - crate::game::journey::FLOOR_HOLLOWS;
            block.top + 35.0 < hollows && !cut.is_some_and(|cut| cut.open_at(at))
        });
        if hidden {
            if !matches!(block.drawn, Drawn::Hidden) {
                block.drawn.despawn(&mut commands);
                block.drawn = Drawn::Hidden;
            }
            return true;
        } else if matches!(block.drawn, Drawn::Hidden) {
            block.drawn = draw(&mut commands, *key, &block.trees, d > WHOLE_BLOCKS);
        }
        // (with 80 m of hysteresis)
        let whole = matches!(block.drawn, Drawn::Whole(_));
        if (whole && d < WHOLE_BLOCKS) || (!whole && d > WHOLE_BLOCKS + 80.0) {
            if stream_log() {
                info!("STREAM_LOG: block {key:?} drawn {} from here on, {d:.0} m away", if whole { "cell by cell" } else { "as one" });
            }
            let drawn = draw(&mut commands, *key, &block.trees, !whole);
            leaving.push((4, std::mem::replace(&mut block.drawn, drawn)));
        }
        // Near by, the bark comes and goes with distance, cell by cell; nearer still, the twigs
        if let Drawn::Cells(cells) = &mut block.drawn {
            for (k, [_, wood, fine]) in cells.iter_mut().enumerate() {
                let d = distance(cell_corner(*key, k), TREE_CELL);
                if wood.is_empty() && d < LEAVES_ONLY {
                    let near = near_shore(*key, k);
                    *wood = block.trees[k].iter().map(|(kind, t)| bark(&mut commands, *kind, t.clone(), near)).collect();
                }
                if fine.is_empty() && d < TWIGS_OUT.1 + 25.0 {
                    let near = near_shore(*key, k);
                    *fine = block.trees[k].iter().filter_map(|(kind, t)| twigs(&mut commands, *kind, t.clone(), near)).collect();
                }
                for (drawn, reach) in [(wood, LEAVES_ONLY + 60.0), (fine, TWIGS_OUT.1 + 60.0)] {
                    if d > reach {
                        for entity in drawn.drain(..) {
                            commands.entity(entity).despawn();
                        }
                    }
                }
            }
        }
        true
    });
    forest.pending.retain(|key, _| distance(block_corner(*key), BLOCK) <= tree_radius());
    let grown = kinds.iter().any(|kind| kind.grown.is_some());
    let fine_at = |key: (i32, i32)| grown && distance(block_corner(key), BLOCK) < fine_plants();
    // What the background threads have finished
    let mut finished = Vec::new();
    for (&key, (fine, task)) in forest.pending.iter_mut() {
        if let Some(trees) = block_on(future::poll_once(task)) {
            finished.push((key, *fine, trees));
        }
    }
    for (key, fine, trees) in finished {
        forest.pending.remove(&key);
        // (its large trees again, where they were, and the small ones among them)
        if stream_log() {
            info!("STREAM_LOG: block {key:?} planted{}, {:.0} m away", if fine { " with its small plants" } else { "" }, distance(block_corner(key), BLOCK));
        }
        if let Some(coarse) = forest.blocks.remove(&key) {
            leaving.push((4, coarse.drawn));
        }
        let drawn = draw(&mut commands, key, &trees, distance(block_corner(key), BLOCK) > WHOLE_BLOCKS);
        let top = trees.iter().flatten().flat_map(|(_, t)| t.instances.iter()).map(|t| t.translation.y).fold(f32::MIN, f32::max);
        forest.blocks.insert(key, Block { trees, fine, drawn, top });
    }
    // Blocks to plant, the nearest first
    let room = PLANTING_AT_ONCE.saturating_sub(forest.pending.len());
    if room == 0 {
        return;
    }
    let reach = (tree_radius() / BLOCK).ceil() as i32 + 1;
    let centre = ((eye.x / BLOCK).floor() as i32, (eye.y / BLOCK).floor() as i32);
    let mut wanted: Vec<((i32, i32), f32)> = (-reach..=reach)
        .flat_map(|di| (-reach..=reach).map(move |dj| (centre.0 + di, centre.1 + dj)))
        .filter(|key| !forest.pending.contains_key(key) && forest.blocks.get(key).is_none_or(|block| !block.fine && fine_at(*key)))
        .map(|key| (key, distance(block_corner(key), BLOCK)))
        .filter(|(_, d)| *d <= tree_radius())
        .collect();
    if wanted.len() > room {
        wanted.select_nth_unstable_by(room, |a, b| a.1.total_cmp(&b.1));
        wanted.truncate(room);
    }
    let pool = AsyncComputeTaskPool::get();
    for (key, _) in wanted {
        let (dem, kinds) = (island.dem.clone(), forest.shared.clone());
        let fine = fine_at(key);
        let plant = pool.spawn(async move {
            if grown {
                return crate::planting::plant_block(&dem, &kinds, key, fine);
            }
            (0..BLOCK_CELLS * BLOCK_CELLS)
                .map(|k| {
                    let cell = (key.0 * BLOCK_CELLS + k % BLOCK_CELLS, key.1 * BLOCK_CELLS + k / BLOCK_CELLS);
                    let planted = plant_cell(&dem, &kinds, cell).into_iter().enumerate();
                    planted.filter(|(_, t)| !t.is_empty()).map(|(kind, t)| (kind, MeshletCell::new(t))).collect()
                })
                .collect()
        });
        forest.pending.insert(key, (fine, plant));
    }
}
