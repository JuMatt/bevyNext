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

#[path = "rivers.rs"]
pub mod rivers;
#[path = "ocean_fft.rs"]
pub mod ocean_fft;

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
const CANOPY_HEIGHT: f32 = 24.0;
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
    /// Rivers, waterfalls and lakes found in the model.
    pub rivers: rivers::Rivers,
    /// Longitude and latitude of the north-west cell's corner, degrees per cell.
    pub geo: (f64, f64, f64, f64),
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
        eprintln!("Tahiti: {filled_voids} cells of interpolated ground given relief (cell 1180,1650 now {:.1}, was {:.1}).", data[1180 * width + 1650], raw[1180 * width + 1650]);
        let filled_pockets = fill_inland_sea(&mut data, width, height);
        if filled_pockets > 0 {
            info!("Tahiti: {filled_pockets} inland cells below sea level made land.");
        }
        let land: Vec<bool> = data.iter().map(|&h| h > 0.5).collect();
        let coast = distance_field(&land, width, height, east, south);
        let sea: Vec<bool> = land.iter().map(|l| !l).collect();
        let inland = distance_field(&sea, width, height, east, south);
        let mut rivers = rivers::Rivers::find(&data, width, height, east, south);
        let geo = (number("lon0"), number("lat0"), number("dlon"), number("dlat"));
        // Lake Vaihiria, Tahiti's one natural lake (about 470 m up, sources say), dammed by an
        // old landslide. The model has its basin: a closed hollow floored at 464 m, its rim
        // overflowing at about 479 m, centred near 17.6759 S 149.4166 W; broad at its north
        // end, narrowing south to where the valley rises and its stream comes in (the delta
        // in the photographs, which look north down the lake from above it). Measured on a
        // photograph, cars on its far shore give it about 230 m across there.
        let world = |lat: f64, lon: f64| {
            Vec2::new(
                ((lon - geo.0) / geo.2) as f32 * east - width as f32 * east * 0.5,
                ((geo.1 - lat) / geo.3) as f32 * south - height as f32 * south * 0.5,
            )
        };
        rivers.add_lake(world(-17.6759, -149.4166), Vec2::new(-0.43, -0.90), Vec2::new(210.0, 100.0), 472.0);
        let dem = Self { width, height, east, south, data, coast, inland, authored, rivers, geo };
        dem.report_rivers();
        dem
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
        // The shoreline from a signed distance (land positive), not the model's 30 m cells,
        // which drew low islands and points with stair-stepped edges; noise wobbles it so it
        // reads as a natural shore at any scale
        let wobble = (fbm(x / 45.0 + 17.0, z / 45.0 - 3.0, 3)) * 14.0 + fbm(x / 11.0, z / 11.0, 2) * 4.0;
        let signed = self.inland_distance(x, z) - self.coast_distance(x, z) + wobble;
        let shore = ((signed + 8.0) / 16.0).clamp(0.0, 1.0);
        let shore = shore * shore * (3.0 - 2.0 * shore);
        if shore < 1.0 {
            let sea = -self.sea_depth(x, z).max(0.4);
            let land = if self.model(x, z) > 0.5 { self.land_ground(x, z) } else { 0.6 };
            return sea + (land.max(0.4) - sea) * shore;
        }
        self.land_ground(x, z)
    }

    /// The ground on land (see [`Dem::ground`]).
    fn land_ground(&self, x: f32, z: f32) -> f32 {
        let model = self.model(x, z).max(0.6);
        let slope = self.slope(x, z);
        let inland = self.inland_distance(x, z);
        // Beaches: a gentle rise over the first tens of metres
        let beach = (inland / 60.0).clamp(0.0, 1.0);
        // Detail: rolling relief everywhere, sharper and stronger on steep ground
        let rough = fbm(x / 140.0, z / 140.0, 5) * (2.0 + 10.0 * slope.min(1.5));
        let fine = fbm(x / 18.0 + 31.0, z / 18.0 - 7.0, 3) * (0.3 + 1.5 * slope.min(1.5));
        // Gullies cut by runoff down every slope, at three scales; none on flat ground
        let steep = ((slope - 0.12) / 0.6).clamp(0.0, 1.0);
        let mut gullies = 0.0;
        if steep > 0.0 {
            let downhill = self.downhill(x, z);
            gullies = gully(x, z, downhill, 150.0, 11) * 26.0
                + gully(x, z, downhill, 55.0, 23) * 9.0
                + gully(x, z, downhill, 19.0, 37) * 2.5;
            gullies *= steep * steep;
        }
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
        let free = 1.0 - self.bilinear(&self.authored, x, z);
        let crest = if convex * high * free > 0.0 {
            let ridged = |px: f32, pz: f32, o: u32| {
                let n = fbm(px, pz, o);
                let r = 1.0 - (n * 2.2).abs().min(1.0);
                r * r * r
            };
            (ridged(x / 160.0 + 3.0, z / 160.0 - 7.0, 3) * 26.0 + ridged(x / 48.0 - 5.0, z / 48.0 + 1.0, 2) * 9.0
                + ridged(x / 14.0, z / 14.0, 2) * 2.5 - 9.0)
                * convex * high * free
        } else {
            0.0
        };
        let detail = (rough + fine + gullies + crest) * beach * (0.25 + 0.75 * clear);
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
        // River beds and lake floors cut in last
        let carved = self.rivers.carve(x, z, g);
        // Land stays above the sea, or the ocean shows through it in the sea texture's square
        // cells (a fan graded at a river mouth went below it)
        if carved.is_finite() { carved.max(0.3) } else { model }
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
        let d = self.coast_distance(x, z);
        let reef = self.reef_distance(x, z);
        if d < reef {
            // Lagoon: sandy, a metre deep at the shore, deeper towards the reef, with patches
            let t = d / reef;
            let patches = fbm(x / 90.0, z / 90.0, 3) * 1.5;
            (0.6 + 7.0 * t.powf(0.8) + patches).max(0.3) * self.pass_factor(x, z)
        } else {
            // Reef crest just awash, then the outer slope; a real pass cuts a deep channel
            // through the crest
            let out = d - reef;
            let slope = 0.4 + out * 0.35 + (out / 120.0).powi(2) * 60.0;
            slope.max(30.0 * self.known_pass(x, z))
        }
    }

    /// Distance from the coast to the reef crest, in metres.
    pub fn reef_distance(&self, x: f32, z: f32) -> f32 {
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
        let made_up = ((n - 0.32) / 0.1).clamp(0.0, 1.0);
        1.0 + 4.0 * made_up.max(self.known_pass(x, z))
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
        let inland = smooth(30.0, 160.0, self.inland_distance(x, z));
        let slope = self.slope(x, z);
        // Tahiti's cliffs are green nearly to the top: only the sheerest faces go bare
        let cliffs = 1.0 - smooth(2.2, 3.6, slope);
        let clearings = smooth(-0.3, -0.1, fbm(x / 700.0 + 2.0, z / 700.0 + 9.0, 3) + 0.25 - 0.35 * (1.0 - inland));
        // No forest in river beds or lakes
        (inland * cliffs * clearings * self.rivers.clearance(x, z)).clamp(0.0, 1.0)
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

    /// The ground's colour (sRGB) at `x`, `z`, before the canopy texture.
    fn colour(&self, x: f32, z: f32, normal: Vec3) -> Vec3 {
        let model = self.model(x, z);
        if model <= 0.5 {
            // Sea floor, seen through the water: pale sand in the lagoon, dark coral and rubble
            // on the reef flat and crest, dark rock down the outer slope
            let depth = self.sea_depth(x, z);
            let reef = self.coast_distance(x, z) - self.reef_distance(x, z);
            let sand = Vec3::new(0.48, 0.45, 0.38) * (0.85 + 0.3 * fbm(x / 25.0, z / 25.0, 2));
            let coral = Vec3::new(0.11, 0.10, 0.07) * (0.7 + 0.6 * fbm(x / 9.0 + 3.0, z / 9.0, 3));
            let rock = Vec3::new(0.05, 0.055, 0.05);
            let flat = 1.0 - ((-reef - 250.0) / 150.0).clamp(0.0, 1.0);
            let patches = ((fbm(x / 60.0 + 9.0, z / 60.0, 3) - 0.1) / 0.2).clamp(0.0, 1.0);
            let mut c = sand.lerp(coral, (flat.max(patches * 0.7)).clamp(0.0, 1.0));
            c = c.lerp(rock, ((reef - 20.0) / 80.0).clamp(0.0, 1.0).max(((depth - 15.0) / 20.0).clamp(0.0, 1.0)));
            return c;
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let steep = 1.0 - normal.y;
        // Bare faces are mossy basalt, not grey stone
        let rock = Vec3::new(0.17, 0.20, 0.12);
        // The mean of the shader's sand texture, so the far beach matches the near one
        let sand = Vec3::new(0.70, 0.62, 0.50);
        // (an olive tropical grass, not lawn green)
        let grass = Vec3::new(0.16, 0.27, 0.07) * (0.9 + 0.2 * fbm(x / 60.0, z / 60.0, 2));
        // Rainforest canopy: a bright, yellowish green in the sun (the shader adds the crowns)
        let forest = Vec3::new(0.06, 0.2, 0.03) * (0.85 + 0.3 * fbm(x / 300.0 + 3.0, z / 300.0, 3));
        let cover = self.forest_cover(x, z);
        let mut c = grass.lerp(forest, cover);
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

/// Real passes through the reef: name, latitude, longitude (degrees), radius (m). The
/// positions are approximate (public sources agree to a few hundred metres).
const KNOWN_PASSES: &[(&str, f64, f64, f32)] = &[
    // Hava'e pass, the Teahupo'o break, off the village (-17.8465, -149.267)
    // The Hava'e pass at Teahupo'o (-17.85983, -149.25263 on satellite imagery), a channel
    // through the reef running in to the shore along the photographs' line of sight
    ("Hava'e (Teahupo'o)", -17.85983, -149.25263, 300.0),
    ("Hava'e outer", -17.86235, -149.25367, 280.0),
    ("Hava'e channel", -17.85820, -149.25196, 380.0),
    // and the bay inside it, deep and dark in front of the village
    ("Hava'e bay", -17.85600, -149.25100, 520.0),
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

fn authored_mask(folder: &std::path::Path, data: &[f32], w: usize, h: usize) -> Vec<f32> {
    let Ok(bytes) = std::fs::read(folder.join("height_orig.r32")) else {
        return vec![0.0; w * h];
    };
    let orig: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    if orig.len() != data.len() {
        return vec![0.0; w * h];
    }
    let edited: Vec<f32> = data.iter().zip(&orig).map(|(a, b)| if (a - b).abs() > 0.5 { 1.0 } else { 0.0 }).collect();
    // Grow by 3 cells
    let mut out = vec![0.0f32; w * h];
    for j in 0..h {
        for i in 0..w {
            let mut m = 0.0f32;
            for dj in -3i32..=3 {
                for di in -3i32..=3 {
                    let (a, b) = (i as i32 + di, j as i32 + dj);
                    if a >= 0 && b >= 0 && a < w as i32 && b < h as i32 && edited[b as usize * w + a as usize] > 0.0 {
                        let d = ((di * di + dj * dj) as f32).sqrt();
                        m = m.max(1.0 - d / 4.0);
                    }
                }
            }
            out[j * w + i] = m;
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
        let mut tmp = vec![0.0f32; w * h];
        for j in 0..h {
            for i in 0..w {
                let mut acc = 0.0;
                for (t, k) in (-r..=r).zip(&kernel) {
                    let x = (i as i32 + t).clamp(0, w as i32 - 1) as usize;
                    acc += src[j * w + x] * k;
                }
                tmp[j * w + i] = acc / total;
            }
        }
        let mut out = vec![0.0f32; w * h];
        for j in 0..h {
            for i in 0..w {
                let mut acc = 0.0;
                for (t, k) in (-r..=r).zip(&kernel) {
                    let y = (j as i32 + t).clamp(0, h as i32 - 1) as usize;
                    acc += tmp[y * w + i] * k;
                }
                out[j * w + i] = acc / total;
            }
        }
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
fn surface(dem: &Dem, x: f32, z: f32, lod: usize) -> (f32, f32, f32) {
    let ground = dem.ground(x, z);
    let cover = dem.forest_cover(x, z);
    if cover <= 0.0 {
        return (ground, 0.0, ground);
    }
    let bumps = if lod <= CROWN_DETAIL_LOD {
        0.55 + 0.35 * crowns(x, z, 9.0) + 0.2 * crowns(x + 5.0, z - 3.0, 26.0)
    } else {
        0.78
    };
    (ground + CANOPY_HEIGHT * cover * bumps, cover * bumps, ground)
}

/// Builds the mesh of chunk (`cx`, `cz`) at level `lod`.
fn chunk_mesh(dem: &Dem, cx: usize, cz: usize, lod: usize) -> Mesh {
    let half = dem.half_extent();
    let origin = Vec2::new(
        (cx * CHUNK) as f32 * dem.east - half.x,
        (cz * CHUNK) as f32 * dem.south - half.y,
    );
    let size = Vec2::new(CHUNK as f32 * dem.east, CHUNK as f32 * dem.south);
    grid_mesh(dem, origin, size, LOD_QUADS[lod], 0.0, &|x, z| surface(dem, x, z, lod))
}

/// Side of the fine terrain patch around the camera, in metres, and its vertex spacing.
const PATCH_SIZE: f32 = 320.0;
const PATCH_QUADS: usize = 320;
/// Width of the patch's border band, where it blends into the coarse terrain's surface.
const PATCH_BLEND: f32 = 28.0;
/// Added to the patch's sand share (second UV set, y) so the shaders can tell it apart.
const PATCH_MARK: f32 = 4.0;

/// The surface the finest chunk level draws at `x`, `z`: its triangles over the level-0
/// lattice, so the fine patch can meet it exactly.
fn coarse_surface(dem: &Dem, x: f32, z: f32) -> (f32, f32, f32) {
    let half = dem.half_extent();
    let step = Vec2::new(dem.east, dem.south) * (CHUNK as f32 / LOD_QUADS[0] as f32);
    let g = (Vec2::new(x, z) + half) / step;
    let cell = g.floor();
    let f = g - cell;
    let at = |i: f32, j: f32| {
        let p = (cell + Vec2::new(i, j)) * step - half;
        surface(dem, p.x, p.y, 0)
    };
    let (a, b, c, d) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0));
    // The chunks split each quad along its b-c diagonal
    let mix3 = |p: (f32, f32, f32), q: (f32, f32, f32), r: (f32, f32, f32), u: f32, v: f32| {
        (
            p.0 + (q.0 - p.0) * u + (r.0 - p.0) * v,
            p.1 + (q.1 - p.1) * u + (r.1 - p.1) * v,
            p.2 + (q.2 - p.2) * u + (r.2 - p.2) * v,
        )
    };
    if f.x + f.y <= 1.0 {
        mix3(a, b, c, f.x, f.y)
    } else {
        mix3(d, c, b, 1.0 - f.x, 1.0 - f.y)
    }
}

/// The fine patch: the full surface at a metre's spacing, blending into the coarse surface
/// across its border band.
fn patch_mesh(dem: &Dem, origin: Vec2) -> Mesh {
    let size = Vec2::splat(PATCH_SIZE);
    grid_mesh(dem, origin, size, PATCH_QUADS, PATCH_MARK, &|x, z| {
        let edge = (x - origin.x).min(origin.x + PATCH_SIZE - x).min(z - origin.y).min(origin.y + PATCH_SIZE - z);
        let t = (edge / PATCH_BLEND).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        if t >= 1.0 {
            return surface(dem, x, z, 0);
        }
        let (fine, coarse) = (surface(dem, x, z, 0), coarse_surface(dem, x, z));
        // A couple of centimetres up at the very edge, where it overlaps the coarse surface
        let lift = 0.03 * (1.0 - t);
        (
            coarse.0 + (fine.0 - coarse.0) * t + lift,
            coarse.1 + (fine.1 - coarse.1) * t,
            coarse.2 + (fine.2 - coarse.2) * t,
        )
    })
}

/// A terrain grid of `quads` x `quads` over `size` metres from `origin`; `sample` gives the
/// surface height, the canopy's share of the colour and the ground under it; `mark` is added
/// to the sand share in the second UV set.
fn grid_mesh(
    dem: &Dem,
    origin: Vec2,
    size: Vec2,
    quads: usize,
    mark: f32,
    sample: &dyn Fn(f32, f32) -> (f32, f32, f32),
) -> Mesh {
    let step = size / quads as f32;
    let row = quads + 1;
    // Heights with a one-sample border, for normals
    let border = row + 2;
    let mut heights = vec![(0.0, 0.0, 0.0); border * border];
    for j in 0..border {
        for i in 0..border {
            let p = origin + Vec2::new(i as f32 - 1.0, j as f32 - 1.0) * step;
            heights[j * border + i] = sample(p.x, p.y);
        }
    }
    let at = |i: usize, j: usize| heights[(j + 1) * border + (i + 1)];
    let (mut positions, mut normals, mut colours, mut uvs, mut canopies) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for j in 0..row {
        for i in 0..row {
            let p = origin + Vec2::new(i as f32, j as f32) * step;
            let (y, canopy, ground) = at(i, j);
            // How far the canopy stands above the ground, for the shader to sink it near by,
            // and how much of the ground is beach sand, for the shader's sand detail
            // (mud as a negative share: sand and mud never meet)
            let sand = dem.sand(p.x, p.y);
            let mud = dem.mud(p.x, p.y);
            let share = if mud > sand { -mud } else { sand };
            canopies.push([y - ground, share + mark]);
            let dx = heights[(j + 1) * border + i + 2].0 - heights[(j + 1) * border + i].0;
            let dz = heights[(j + 2) * border + i + 1].0 - heights[j * border + i + 1].0;
            let normal = Vec3::new(-dx, 2.0 * step.x, -dz * step.x / step.y).normalize();
            positions.push([p.x, y, p.y]);
            normals.push(normal.to_array());
            let mut c = dem.colour(p.x, p.y, normal);
            // Canopy: crowns lit on top, gaps dark, as much as there is forest (`canopy` is cover
            // times the crowns' bumps: at the forest's edge, where cover thins out and light
            // gets in, the old factor darkened the ground most, a dark band along every edge)
            if canopy > 0.0 {
                let cover = dem.forest_cover(p.x, p.y).max(1e-3);
                let bumps = (canopy / cover).min(1.2);
                c *= 1.0 + (0.45 + 0.8 * bumps * bumps - 1.0) * cover;
            }
            // Alpha (unused by the opaque material): height above the water a fan of sediment
            // runs into, over 1.5 m, for the shader's wet line
            let mut colour = Color::srgb(c.x, c.y, c.z).to_linear().to_f32_array();
            if share < 0.0 {
                if let (_, Some((fan, _))) = dem.rivers.fan_at(p) {
                    colour[3] = ((ground - fan.level) / 1.5).clamp(0.0, 1.0);
                }
            }
            colours.push(colour);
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
/// (follows [`tree_radius`]: the canopy is full again just past the last real trees)
pub fn canopy_fade() -> (f32, f32) {
    let r = tree_radius();
    (r - 140.0, r + 10.0)
}
/// Distances over which the lower canopy among the real trees rises from the ground, so the
/// ground stays open where the camera walks.
pub const UNDER_CANOPY_FADE: (f32, f32) = (60.0, 150.0);

/// The terrain material: [`StandardMaterial`] with the canopy sinking near the camera.
pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct TerrainExtension {
    /// x, y: [`canopy_fade`]; z, w: [`UNDER_CANOPY_FADE`].
    #[uniform(100)]
    pub fade: Vec4,
    /// Beach sand (Poly Haven's CC0 `coast_sand_01`): albedo, OpenGL normal, AO/roughness/metal.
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
    pending: Option<(Vec2, Task<Mesh>)>,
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
    /// The beach sand, for the sea floor seen through the water.
    #[texture(3)]
    #[sampler(4)]
    pub sand: Handle<Image>,
    /// The wind sea, a looping spectrum ([`ocean_fft::ocean_texture`]).
    #[texture(5, dimension = "2d_array")]
    #[sampler(6)]
    pub spectrum: Handle<Image>,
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
    let (mut positions, mut uvs, mut flow) = (Vec::new(), Vec::new(), Vec::new());
    let mut along = 0.0;
    for k in 0..p.len() {
        let dir = (p[(k + 1).min(p.len() - 1)].xz - p[k.saturating_sub(1)].xz).normalize_or(Vec2::X);
        let side = Vec2::new(-dir.y, dir.x);
        if k > 0 {
            along += p[k].xz.distance(p[k - 1].xz);
        }
        // (no ribbon where a lake swallows the river)
        let half = if p[k].half_width > 0.0 { p[k].half_width + 0.6 } else { 0.0 };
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
            flow.push([p[k].slope, p[k].half_width]);
        }
    }
    let mut indices = Vec::new();
    for k in 0..p.len() as u32 - 1 {
        let (a, b, c, d) = (k * 2, k * 2 + 1, k * 2 + 2, k * 2 + 3);
        // Both windings: which side faces up depends on which way the river turns
        indices.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
    }
    let count = positions.len();
    Some((
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count])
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
) {
    use bevy::camera::visibility::VisibilityRange;
    let material = materials.add(RiverMaterial { tint: Vec4::ONE });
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
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material.clone()), NotShadowCaster));
    }
}

/// Whether the sea is `bevy_fft`'s GPU FFT ocean (`OCEAN=fft`, the default) rather than this
/// file's own shader (`OCEAN=classic`).
pub fn fft_ocean() -> bool {
    super::env_or("OCEAN", "fft".to_string()) != "classic"
}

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

fn calm_texture(dem: &Dem, sun: &[u8]) -> Image {
    let half = dem.half_extent();
    let mut data = Vec::with_capacity(dem.width * dem.height);
    for j in 0..dem.height {
        for i in 0..dem.width {
            let x = (i as f32 + 0.5) * dem.east - half.x;
            let z = (j as f32 + 0.5) * dem.south - half.y;
            let calm = if dem.data[j * dem.width + i] > 0.5 {
                0.0
            } else {
                let depth = dem.sea_depth(x, z);
                let shallow = ((depth - 0.3) / 6.0).clamp(0.0, 1.0);
                let shallow = shallow * shallow * (3.0 - 2.0 * shallow);
                let lagoon = dem.coast_distance(x, z) < dem.reef_distance(x, z);
                shallow * if lagoon { 0.35 } else { 1.0 }
            };
            data.push((calm * 255.0) as u8);
            // The land's baked shadow on the water (the lighting bake's sun visibility)
            data.push(sun.get(j * dem.width + i).copied().unwrap_or(255));
        }
    }
    let mut image = Image::new(
        Extent3d { width: dem.width as u32, height: dem.height as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

/// Spawns the FFT ocean's cascades; [`spawn_fft_surface`] adds the surface once they are ready.
fn spawn_fft_ocean(commands: &mut Commands) {
    use bevy_fft::prelude::*;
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
                wind_speed: if index == 0 { 14.0 } else { 9.0 },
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
    extension.optics.extinction = JerlovWaterType::OceanI.extinction();
    extension.optics.max_distance = 160.0;
    extension.optics.trace_steps = 6;
    if let Some(calm) = &calm {
        extension.calm_map = Some(calm.map.clone());
        extension.calm_rect = calm.rect;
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
        Ok("bed_normal") => 10,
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
                    let mut lit = 1.0f32;
                    let mut d = step;
                    while d < 12_000.0 {
                        let ray = h0 + 1.5 + d * tan_sun;
                        if ray > highest {
                            break;
                        }
                        let p = sun_dir * d;
                        let g = at(i + (p.x / dem.east).round() as i32, j + (p.y / dem.south).round() as i32);
                        lit = lit.min(((ray - g) / (d * 0.06)).clamp(0.0, 1.0));
                        if lit <= 0.0 {
                            break;
                        }
                        d += step * (1.0 + d / 1500.0);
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
                    *c = CANOPY_HEIGHT * 0.78 * dem.forest_cover(x, z);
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
    sand: [Handle<Image>; 3],
    sediment: [Handle<Image>; 7],
    towards_sun: Vec3,
    river_materials: &mut Assets<RiverMaterial>,
) {
    // (`RIVERS=0` leaves them out, to tell their pixels from others)
    if super::env_or("RIVERS", 1u8) != 0 {
        spawn_rivers(commands, &dem, meshes, river_materials);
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
    commands.insert_resource(TreeBake { bake: bake.clone(), bounce: bounce.clone(), grid: Vec4::new(-dem.half_extent().x, -dem.half_extent().y, dem.east, dem.south) });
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
            fade: Vec4::new(canopy_fade().0, canopy_fade().1, UNDER_CANOPY_FADE.0, UNDER_CANOPY_FADE.1),
            sand_albedo: sand[0].clone(),
            sand_normal: sand[1].clone(),
            sand_arm: sand[2].clone(),
            bake_grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
            bake,
            bounce,
            patch: NO_PATCH,
            mud_albedo: sediment[0].clone(),
            mud_normal: sediment[1].clone(),
            gravel_albedo: sediment[2].clone(),
            gravel_normal: sediment[3].clone(),
            gravel_arm: sediment[4].clone(),
            floor_albedo: sediment[5].clone(),
            floor_normal: sediment[6].clone(),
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
                    if dem.data[j * dem.width + i] > 0.5 || dem.coast[j * dem.width + i] < reach {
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

    // The ocean: a grid that follows the camera, waves in its vertex shader
    let sea = images.add(sea_texture(&dem));
    let ocean = ocean_materials.add(OceanMaterial {
        grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
        waves: Vec4::new(0.8, 0.6, 1.0, 0.0),
        sea,
        sand: sand[0].clone(),
        spectrum: images.add(ocean_fft::ocean_texture(Vec2::new(0.8, 0.6), 9.0)),
    });
if fft_ocean() {
        let _ = ocean;
        spawn_fft_ocean(commands);
        commands.insert_resource(FftCalm {
            map: images.add(calm_texture(&dem, &sun_on_water)),
            rect: Vec4::new(-half.x, -half.y, half.x * 2.0, half.y * 2.0),
        });
        // The reef's surf over it: this file's breakers (lip, rolling whitewater, sets along an
        // irregular crest, shore break), drawn alone as a blended layer just above the water
        let foam = ocean_materials.add(OceanMaterial {
            grid: Vec4::new(-half.x, -half.y, dem.east, dem.south),
            waves: Vec4::new(0.8, 0.6, 1.0, 1.0),
            sea: images.add(sea_texture(&dem)),
            sand: sand[0].clone(),
            spectrum: images.add(ocean_fft::ocean_texture(Vec2::new(0.8, 0.6), 9.0)),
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
            .spawn((MeshMaterial3d(material.clone()), NotShadowCaster, Visibility::Hidden))
            .id(),
        shown: None,
        pending: None,
    };
    commands.insert_resource(Island { dem, chunks, material, patch });
}

/// Keeps the fine patch around the camera: rebuilt in the background once the camera has
/// moved a fifth of its side from its centre, hidden from high up (where a metre is far below
/// a pixel), and the chunks told where to bury themselves under it.
fn update_patch(
    commands: &mut Commands,
    island: &mut Island,
    eye: Vec3,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<TerrainMaterial>,
) {
    let dem = island.dem.clone();
    let above = if std::env::var("PATCH").is_ok_and(|v| v == "0") {
        f32::INFINITY
    } else {
        eye.y - dem.ground(eye.x, eye.z).max(0.0)
    };
    let set_rect = |materials: &mut Assets<TerrainMaterial>, handle: &Handle<TerrainMaterial>, rect: Vec4| {
        if let Some(mut material) = materials.get_mut(handle)
            && material.extension.patch != rect
        {
            material.extension.patch = rect;
        }
    };
    if above > 220.0 {
        if island.patch.shown.take().is_some() {
            commands.entity(island.patch.entity).insert(Visibility::Hidden);
            set_rect(materials, &island.material, NO_PATCH);
        }
        return;
    }
    // A finished build replaces the patch shown
    if let Some((origin, task)) = &mut island.patch.pending
        && let Some(mesh) = block_on(future::poll_once(task))
    {
        let origin = *origin;
        island.patch.pending = None;
        commands
            .entity(island.patch.entity)
            .insert((Mesh3d(meshes.add(mesh)), Visibility::Visible));
        island.patch.shown = Some(origin);
        // The chunks bury what lies inside the band where the patch is its own surface
        let inner = PATCH_BLEND * 0.5;
        set_rect(
            materials,
            &island.material,
            Vec4::new(origin.x + inner, origin.y + inner, origin.x + PATCH_SIZE - inner, origin.y + PATCH_SIZE - inner),
        );
    }
    let centre = |origin: Vec2| origin + Vec2::splat(PATCH_SIZE * 0.5);
    let far = island
        .patch
        .shown
        .is_none_or(|origin| centre(origin).distance(eye.xz()) > PATCH_SIZE * 0.2);
    if far && island.patch.pending.is_none() {
        // Snapped, so small moves back and forth reuse the same patch
        let origin = ((eye.xz() - Vec2::splat(PATCH_SIZE * 0.5)) / 16.0).round() * 16.0;
        let dem = dem.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { patch_mesh(&dem, origin) });
        island.patch.pending = Some((origin, task));
    }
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
/// Keeps the ocean's grid centred under the camera (its waves are fixed in the world).
pub fn follow_ocean(
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut oceans: Query<&mut Transform, (With<OceanSurface>, Without<SurfLayer>)>,
    mut layers: Query<&mut Transform, With<SurfLayer>>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let eye = camera.translation();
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
    mut shown: Query<&mut Mesh3d>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
) {
    let (Some(mut island), Some(camera)) = (island, cameras.iter().next()) else {
        return;
    };
    update_patch(&mut commands, &mut island, camera.translation(), &mut meshes, &mut materials);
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
pub struct TreeKind {
    pub bark: Handle<bevy::pbr::experimental::meshlet::MeshletMesh>,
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
}

/// The real trees around the camera, in cells of [`TREE_CELL`] metres.
#[derive(Resource)]
pub struct Forest {
    pub kinds: Vec<TreeKind>,
    /// Each kind's bark and leaf materials with the bake, made once the bake exists.
    baked: Vec<(Handle<TreeMaterial>, Handle<TreeMaterial>)>,
    /// Entities of each cell, and the distance band it was planted for.
    cells: HashMap<(i32, i32), (Vec<Entity>, u8)>,
}

impl Forest {
    pub fn new(kinds: Vec<TreeKind>) -> Self {
        Self { kinds, baked: Vec::new(), cells: HashMap::default() }
    }
}

/// Side in metres of a cell of streamed trees.
const TREE_CELL: f32 = 64.0;
/// Trees stand within this many metres of the camera.
/// Real trees stand within this many metres of the camera (`TREE_RADIUS`).
pub fn tree_radius() -> f32 {
    static RADIUS: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *RADIUS.get_or_init(|| super::env_or("TREE_RADIUS", 6000.0))
}
/// Planting grid spacing in metres.
/// (the island trees' crowns are 15 to 25 m across: closer planting only stacks crowns)
const TREE_SPACING: f32 = 8.0;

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
/// Distance bands of tree cells: full forest near, then fewer and broader trees, each still
/// filling the canopy, where a tree covers only a few pixels (far cells cost a quarter of the
/// instances). Edges in metres.
const THIN_BANDS: [f32; 3] = [800.0, 2000.0, 4000.0];

fn band_for(distance: f32) -> u8 {
    THIN_BANDS.iter().filter(|&&edge| distance > edge).count() as u8
}

fn plant_cell(dem: &Dem, kinds: &[TreeKind], key: (i32, i32), band: u8) -> Vec<Vec<Transform>> {
    let broadleaf: Vec<usize> = (0..kinds.len()).filter(|&k| !kinds[k].palm).collect();
    let palms: Vec<usize> = (0..kinds.len()).filter(|&k| kinds[k].palm).collect();
    let mut out = vec![Vec::new(); kinds.len()];
    let per_side = (TREE_CELL / TREE_SPACING) as i32;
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
            // No trees, palms included, in rivers, lakes or on the lake's delta and meadow
            if dem.model(x, z) <= 0.5 || dem.rivers.clearance(x, z) < 0.6 {
                continue;
            }
            let cover = dem.forest_cover(x, z);
            let (kind, chance) = if h(3) < palm_density(dem, x, z) && !palms.is_empty() {
                (pick(&palms, h(4)), 1.0)
            } else if !broadleaf.is_empty() {
                // Closed forest: every point with real cover gets a tree
                (pick(&broadleaf, h(4)), cover.sqrt())
            } else {
                continue;
            };
            if h(5) >= chance {
                continue;
            }
            // Far bands: keep one point in 2, 5, then 12, saplings dropped, the rest broader so
            // their crowns still close the canopy
            let keep = [1.0, 0.5, 0.2, 0.08][band as usize];
            let sapling = !kinds[kind].palm && kinds[kind].weight < 1.0;
            if band > 0 && (h(9) >= keep || sapling) {
                continue;
            }
            let grow = [1.0, 1.25, 1.65, 2.4][band as usize];
            let (lo, hi) = kinds[kind].scale;
            let scale = (lo + (hi - lo) * h(6)) * grow;
            let (wlo, whi) = kinds[kind].widen;
            let wide = scale * (wlo + (whi - wlo) * h(8)) * [1.0, 1.1, 1.3, 1.5][band as usize];
            out[kind].push(
                Transform::from_xyz(x, dem.ground(x, z) - 0.3, z)
                    .with_rotation(Quat::from_rotation_y(h(7) * std::f32::consts::TAU))
                    .with_scale(Vec3::new(wide, scale, wide)),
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
    tree_bake: Option<Res<TreeBake>>,
    standard: Res<Assets<StandardMaterial>>,
    mut tree_materials: ResMut<Assets<TreeMaterial>>,
) {
    use bevy::pbr::experimental::meshlet::{MeshletCell, MeshletMesh3d, MeshletTwoSided, MeshletWindSway};
    let (Some(mut forest), Some(island), Some(camera), Some(tree_bake)) =
        (forest, island, cameras.iter().next(), tree_bake)
    else {
        return;
    };
    if forest.baked.is_empty() {
        let mut make = |h: &Handle<StandardMaterial>, crown: Vec4, leaf: bool| {
            tree_materials.add(TreeMaterial {
                base: standard.get(h).cloned().unwrap_or_default(),
                extension: TreeBakeExtension {
                    bake: tree_bake.bake.clone(),
                    bake_grid: tree_bake.grid,
                    bounce: tree_bake.bounce.clone(),
                    crown,
                    flags: Vec4::new(if leaf && super::env_or("CROWNS", 1u8) != 0 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0),
                },
            })
        };
        let baked = forest
            .kinds
            .iter()
            .map(|k| (make(&k.bark_material, k.crown, false), make(&k.leaf_material, k.crown, true)))
            .collect();
        forest.baked = baked;
    }
    let eye = camera.translation().xz();
    let reach = (tree_radius() / TREE_CELL).ceil() as i32 + 1;
    let centre = ((eye.x / TREE_CELL).floor() as i32, (eye.y / TREE_CELL).floor() as i32);
    let distance = |key: (i32, i32)| {
        let lo = Vec2::new(key.0 as f32, key.1 as f32) * TREE_CELL;
        eye.clamp(lo, lo + Vec2::splat(TREE_CELL)).distance(eye)
    };
    forest.cells.retain(|key, (entities, band)| {
        let d = distance(*key);
        // Replanted when it moves into another band (with 100 m of hysteresis)
        let wanted = band_for(d);
        let settled = wanted == *band || band_for(d + 100.0 * (wanted as f32 - *band as f32).signum()) == *band;
        if d <= tree_radius() + TREE_CELL && settled {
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
        .filter(|(_, d)| *d <= tree_radius())
        .collect();
    missing.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (key, _) in missing.into_iter().take(24) {
        let band = band_for(distance(key));
        let planted = plant_cell(&island.dem, &forest.kinds, key, band);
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
                        MeshMaterial3d(forest.baked[kind].0.clone()),
                        MeshletWindSway(super::TREE_SWAY),
                        cell.clone(),
                    ))
                    .id(),
            );
            entities.push(
                commands
                    .spawn((
                        MeshletMesh3d(k.leaves.clone()),
                        MeshMaterial3d(forest.baked[kind].1.clone()),
                        MeshletWindSway(super::TREE_SWAY * if k.palm { 3.0 } else { 1.0 }),
                        MeshletTwoSided,
                        cell,
                    ))
                    .id(),
            );
        }
        forest.cells.insert(key, (entities, band));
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
    // The crown: fronds arching out from the top of the trunk, each a midrib carrying many
    // narrow leaflets on both sides (the feathery look of a coconut palm), young fronds upright,
    // old ones drooping, a few dead ones hanging brown against the trunk, coconuts under them
    let crown = spine(1.0);
    let count = 22 + (h(4) * 7.0) as u32;
    for f in 0..count {
        let fh = |k: u32| h(100 + f * 13 + k);
        // Spread round the crown by the golden angle, as fronds grow
        let azimuth = f as f32 * 2.399963 + fh(1) * 0.3;
        let age = (f as f32 + fh(3) * 2.0) / count as f32;
        palm_frond(&mut fronds, crown, azimuth, age, false, &fh);
    }
    // Dead fronds, folded and hanging along the trunk (bark-coloured, with the trunk)
    for f in 0..(2 + (h(5) * 3.0) as u32) {
        let fh = |k: u32| h(500 + f * 17 + k);
        let azimuth = fh(1) * std::f32::consts::TAU;
        palm_frond(&mut trunk, crown - Vec3::Y * 0.2, azimuth, 1.0, true, &fh);
    }
    // Coconuts: a cluster under the fronds
    for c in 0..(5 + (h(6) * 7.0) as u32) {
        let ch = |k: u32| h(700 + c * 11 + k);
        let a = ch(1) * std::f32::consts::TAU;
        let centre = crown + Vec3::new(a.cos(), 0.0, a.sin()) * (0.25 + 0.15 * ch(2)) - Vec3::Y * (0.25 + 0.35 * ch(3));
        let r = 0.11 + 0.03 * ch(4);
        let base = trunk.positions.len() as u32;
        const LAT: usize = 5;
        const LON: usize = 8;
        for i in 0..=LAT {
            let v = i as f32 / LAT as f32 * std::f32::consts::PI;
            for k in 0..=LON {
                let u = k as f32 / LON as f32 * std::f32::consts::TAU;
                let n = Vec3::new(v.sin() * u.cos(), v.cos(), v.sin() * u.sin());
                trunk.vertex(centre + n * r * Vec3::new(1.0, 1.15, 1.0), n, [u, v]);
            }
        }
        for i in 0..LAT as u32 {
            for k in 0..LON as u32 {
                let a = base + i * (LON as u32 + 1) + k;
                let b = a + LON as u32 + 1;
                trunk.indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
            }
        }
    }
    (trunk.into_mesh(), fronds.into_mesh())
}

/// One frond: a midrib from `crown` out along `azimuth`, arching up then down (more the older
/// it is, `age` 0 to 1), with leaflets on both sides: rising in a V near the base, hanging
/// towards the tip, longest a third of the way out, each a tapered strip that droops along its
/// length. `dead`: folded down along the trunk. Texture coordinates: u a per-leaflet tone (the
/// frond texture's columns), v from the leaflet's base (0) to its tip (1); the midrib at u 0.02.
fn palm_frond(b: &mut super::MeshBuilder, crown: Vec3, azimuth: f32, age: f32, dead: bool, fh: &dyn Fn(u32) -> f32) {
    let out = Vec3::new(azimuth.cos(), 0.0, azimuth.sin());
    let length = if dead { 3.2 + fh(2) * 1.0 } else { 3.0 + (1.0 - (age - 0.45).abs()) * 2.2 + fh(2) * 0.8 };
    let (rise, droop) = if dead { (-2.4, 0.3) } else { (1.1 - age * 1.4, 0.45 + age * 0.55) };
    let reach = if dead { 0.25 } else { 1.0 };
    let point = |t: f32| crown + out * (length * t * reach) + Vec3::Y * (length * (rise * t - droop * t * t));
    let tangent = |t: f32| (point((t + 0.01).min(1.0)) - point((t - 0.01).max(0.0))).normalize();
    // The midrib: a tapered strip, edge-on to the light less than flat
    const SEGMENTS: usize = 20;
    for k in 0..SEGMENTS {
        let (t0, t1) = (k as f32 / SEGMENTS as f32, (k + 1) as f32 / SEGMENTS as f32);
        let (p0, p1) = (point(t0), point(t1));
        let across = tangent(t0).cross(Vec3::Y).normalize_or(Vec3::X);
        let (w0, w1) = (0.05 * (1.0 - t0 * 0.8), 0.05 * (1.0 - t1 * 0.8));
        let n = (p1 - p0).cross(across).normalize_or(Vec3::Y);
        let n = if n.y < 0.0 { -n } else { n };
        let a = b.vertex(p0 - across * w0, n, [0.02, 0.0]);
        let c = b.vertex(p0 + across * w0, n, [0.02, 0.0]);
        let d = b.vertex(p1 - across * w1, n, [0.02, 1.0]);
        let e = b.vertex(p1 + across * w1, n, [0.02, 1.0]);
        b.indices.extend_from_slice(&[a, d, c, c, d, e]);
    }
    // Leaflets
    let pairs = if dead { 30 } else { 64 };
    for k in 0..pairs {
        let t = 0.1 + 0.88 * k as f32 / (pairs - 1) as f32;
        let p = point(t);
        let along = tangent(t);
        let across = along.cross(Vec3::Y).normalize_or(Vec3::X);
        let frond_up = across.cross(along).normalize_or(Vec3::Y);
        let frond_up = if frond_up.y < 0.0 { -frond_up } else { frond_up };
        let mut size = 1.15 * (1.0 - (t - 0.35).powi(2) * 2.3).clamp(0.18, 1.0);
        if dead {
            size *= 0.75;
        }
        for (si, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let j = |q: u32| fh(1000 + k * 7 + si as u32 * 3 + q);
            // The V: up near the base, down towards the tip; a little random per leaflet
            let lift = if dead { -1.2 } else { 0.55 - 1.05 * t - age * 0.35 } + (j(1) - 0.5) * 0.25;
            let dir = (across * side * lift.cos() + frond_up * lift.sin() + along * (0.35 + 0.15 * j(2))).normalize();
            let length = size * (0.85 + 0.3 * j(3));
            let tone = 0.1 + 0.88 * j(4);
            // A tapered strip in four segments, drooping along its length
            const STEPS: usize = 4;
            let mut prev: Option<(u32, u32)> = None;
            for s in 0..=STEPS {
                let f = s as f32 / STEPS as f32;
                let centre = p + dir * (length * f) - Vec3::Y * (length * 0.32 * f * f);
                let width = 0.042 * (1.0 - f).powf(0.7) + 0.003;
                let flat = (dir - Vec3::Y * (0.64 * f)).normalize().cross(along).normalize_or(Vec3::Y);
                let flat = if flat.y < 0.0 { -flat } else { flat };
                // Normals lean up, so the crown lights as a mass rather than as edge-on paper
                let n = (flat + Vec3::Y * 0.6).normalize();
                let a = b.vertex(centre - along * width, n, [tone, f]);
                let c = b.vertex(centre + along * width, n, [tone, f]);
                if let Some((pa, pc)) = prev {
                    b.indices.extend_from_slice(&[pa, a, pc, pc, a, c]);
                }
                prev = Some((a, c));
            }
        }
    }
}

/// The fronds' colour (sRGB, 64 x 64): columns are leaflet tones (yellow-green to deep green, a
/// few yellowed), rows run from the leaflet's base to its tip, which browns; column 0 the
/// midrib's pale yellow-green.
pub fn palm_frond_texture() -> Image {
    let n = 64usize;
    let mut data = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let tone = x as f32 / (n - 1) as f32;
            let along = y as f32 / (n - 1) as f32;
            let h = hash2(x as i32 * 13 + 7, 3);
            // Mostly green, some leaflets lighter or yellowing
            let green = Vec3::new(0.11, 0.22, 0.04).lerp(Vec3::new(0.26, 0.36, 0.08), tone);
            let yellowed = Vec3::new(0.55, 0.50, 0.20);
            let mut c = green.lerp(yellowed, if h > 0.9 { 0.6 } else { 0.0 });
            // Paler at the base, a dry brown tip
            c = c.lerp(c * 1.25, (1.0 - along * 4.0).max(0.0) * 0.5);
            c = c.lerp(Vec3::new(0.40, 0.32, 0.18), ((along - 0.82) / 0.18).clamp(0.0, 1.0) * 0.7);
            if x < 3 {
                c = Vec3::new(0.42, 0.45, 0.18);
            }
            let to_srgb = |v: f32| ((v.clamp(0.0, 1.0)).powf(1.0 / 2.2) * 255.0) as u8;
            data[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&[to_srgb(c.x), to_srgb(c.y), to_srgb(c.z), 255]);
        }
    }
    let mut image = Image::new(
        Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}
