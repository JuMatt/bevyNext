//! Trade Wind R2 bench: a forest of one tree drawn as meshlet clusters, timed at 1080p.
//!
//! The tree is a glTF made of instanced parts. On the first run the parts are merged into
//! one mesh per material, converted to meshlet meshes and cached next to the glTF. Later
//! runs load the cache.
//!
//! By default the bench flies the same arc over the forest once per stage, each stage with
//! different level-of-detail and shadow settings, then prints one table and exits. The first
//! stage is the scene before any tree is planted, so the table can show what the forest
//! alone costs.
//!
//! Settings are environment variables:
//!
//! | Variable      | Default | Meaning |
//! |---------------|---------|---------|
//! | `TREES`       | 2500    | Trees planted. |
//! | `SPACING`     | 8       | Grid spacing in metres, jittered. |
//! | `CHURN`       | 0       | With `CELL`: cells despawned and spawned again every frame, to time streaming. |
//! | `CELL`        | 0       | Side in metres of the square cells trees are grouped into, one entity per cell and part (`MeshletCell`). `0` = one entity per tree and part. |
//! | `ALTITUDE`    | 60      | Camera height in metres above the ground on the bench path. |
//! | `GRASS`       | 0       | Grass blades per square metre, in 2 m patches streamed around the camera. `0` = no grass. Try 100. |
//! | `GRASS_RADIUS`| 200     | With `GRASS`: radius in metres of the grass around the camera. |
//! | `LOOK`        | 1       | Sunlight exposure, AgX tonemapping, SMAA and haze. `0` = the plain look of the earlier history rows. |
//! | `SKY`         | 1       | With `LOOK`: Bevy's physical atmosphere for the sky and aerial perspective, instead of a flat colour and distance fog. |
//! | `SKY_ENV_SIZE`| 0       | With `SKY`: side of the environment map the atmosphere lights the scene with. `0` = a constant sky-coloured ambient instead, 2.6 ms cheaper. |
//! | `CLOUDS`      | 0.42    | With `LOOK`: coverage threshold of volumetric cumulus 1.8 km up (lower = more cloud). `0` = no clouds. |
//! | `CLOUD_STEPS` | 40 (`valley`: 0) | Most view-ray samples through the cloud slab (the march takes longer steps with distance, and stops when the cloud is opaque). `0` = a cheap flat layer of soft clouds instead of the volume; negative = the earlier height-field cumulus found with that many steps and bisection. |
//! | `CLOUD_STREETS` | 0.6 | Cloud streets: how strongly the cumulus gather into rows running downwind, 0 (scattered) to 1. |
//! | `CLOUD_BASE`  | 1800 (`tahiti`: 1300) | Altitude of the cloud base in metres. |
//! | `SHAFTS`      | 0 (`tahiti`: 1) | Sun shafts: Bevy's volumetric fog in a box around the camera, cut by the sun's shadows. `SHAFT_DENSITY` (0.001), `SHAFT_STEPS` (12). |
//! | `CLOUD_THICKNESS` | 1000 | Depth of the cloud slab in metres. |
//! | `WIND`        | 1       | Wind strength (`MeshletWind`); trees, grass and flowers sway (`MeshletWindSway`). `0` = still. |
//! | `FOG`         | 9000    | With `LOOK`: distance in metres at which haze hides most of the view. |
//! | `LAYOUT`      | grid    | `grid` plants every grid point. `meadow` keeps a point with the probability of a forest-cover field, giving forest masses and open meadows; `TREES` then counts grid points, not trees, and grass thins under the canopy. `valley` is one composed shot (`../targets/target_valley_meadow.png`): a meadow at the foot of a steep grassy slope, forest ahead and on the left, a forested hill 2 km away; it has its own terrain (`HILLS` is ignored), camera, and PBR-textured trees from `trade_wind/pbr` (see `docs/trade_wind/usd_to_glb.py` and `leaf_atlas.py`). Real trees stop about 300 m out; farther forest is canopy-coloured bumps on the terrain. |
//! | `LAYOUT=tahiti` | - | The island of Tahiti at 1:1 from `assets/trade_wind/tahiti/height.r32` (`docs/trade_wind/dem_to_raw.py`): streamed terrain with procedural detail, made-up lagoon and reef, ocean, streamed trees and coconut palms, grass. See `examples/3d/meshlet_forest/tahiti.rs`. |
//! | `HLOD`        | 0       | With `CELL`: metres past which a cell of trees is drawn as a voxel canopy (surface nets over the trees' crowns); cells past 4x that are drawn as one coarser canopy per 4 x 4 cells only with `HLOD_BLOCKS=1`. Distant cells start hidden, so memory follows what is near. Try 100. |
//! | `SHRUB`       | none (`valley`: the beech, maple and aspen saplings) | Comma-separated asset paths of shrubs planted along forest edges and in a few meadow clumps. |
//! | `FOV`         | 45 (`valley`: 55) | Vertical field of view in degrees. |
//! | `SUN_YAW`, `SUN_PITCH` | per layout | Sun direction in degrees: yaw from the camera's starting view direction (`valley`), elevation above the horizon. |
//! | `AO`          | 0 (`valley`: 1; off on the island: about 15 ms there, the normal prepass of every tree) | Screen-space ambient occlusion (visibility bitmask) on the sky ambient. `AO_RADIUS` (2) is its reach in metres. |
//! | `UPSCALE`     | off (`tahiti`: `metalfx`, to 1440p) | `metalfx`: render at `HEIGHT` and upscale with MetalFX's spatial scaler to a window `OUT_HEIGHT` (1080) pixels high (macOS only). |
//! | `AA`          | smaa (`tahiti`: taa) | Anti-aliasing: `smaa`, `taa` (temporal; adds a depth and motion-vector prepass), `fxaa` (cheapest) or `off`. Runs before `UPSCALE=metalfx`. |
//! | `REFLECTIONS` | 1 (`tahiti`) | Screen-space reflections on the sea (adds a depth prepass). |
//! | `AIR`         | 1 (`tahiti`: 0.6) | Density of the atmosphere (haze) relative to Bevy's Earth. |
//! | `SATURATION`, `CONTRAST` | 1.18, 1.08 (`tahiti`) | Colour grade on the island: saturation after tonemapping, midtone contrast. |
//! | `ASPECT`      | 16/9 (`VIEW=teahupoo`: 0.8) | Width over height of the window. |
//! | (gamepad)     | -       | With `FLY=1`: a gamepad flies the camera (a DualSense works natively on macOS): left stick moves, right stick looks, R2/L2 climb and descend, R1 held 10x faster, L1 held 5x slower, D-pad up/down double or halve the cruising speed; speed grows with height above the ground. |
//! | `FLY_SPEED`   | 0       | With `FLY=1 SCREENSHOT=...`: after the warm-up the camera flies straight ahead at this many m/s, so the reported frame times measure flight. |
//! | `VIEW_Y`      | -       | With `LAYOUT=tahiti`: the camera's absolute altitude, instead of `VIEW_HEIGHT` above the ground. |
//! | `VIEW`        | -       | With `LAYOUT=tahiti`: `teahupoo`, the aerial shot of the Teahupo'o break at sunset; `vaihiria`, Lake Vaihiria from above its inlet. |
//! | `BLOOM`       | 0 (`tahiti`: 1) | Bevy's `Bloom::NATURAL`. |
//! | `AUTO_EXPOSURE` | 0     | Bevy's histogram auto-exposure on top of the fixed exposure. |
//! | `TONEMAP`     | agx (`valley`, `tahiti`: tony) | `agx`, `tony` (TonyMcMapface), `aces`, or `none`: the scene's own light, to measure it (with `EV100=16.5`, so nothing clips). |
//! | `EV100`       | 13.5    | With `SKY`: camera exposure. |
//! | `STAGES`      | all     | Comma-separated stage numbers to measure, e.g. `1,3`. The empty scene (0) always runs. |
//! | `CASCADES`    | 4 (`valley`, `tahiti`: 2) | Sun shadow cascades. |
//! | `SHADOW_DIST` | 600     | Distance in metres the sun's shadows reach. |
//! | `SHADOW_MAP`  | 2048 (`tahiti`: 1024) | Side in texels of each cascade's shadow map. |
//! | `CASCADE_EVERY` | 2 (`tahiti`: 3) | Render the sun's cascades after the first every N frames, staggered (`ShadowCascadeUpdateInterval`). |
//! | `TERRAIN_SHADOWS` | 1   | With `HILLS`: whether the terrain casts shadows. |
//! | `HILLS`       | 0       | Height in metres of rolling hills under the forest. `0` = flat ground. |
//! | `TERRAIN`     | clusters (`valley`: mesh) | With `HILLS`: `clusters` draws the hills as a meshlet mesh, so they hide the trees behind them; `mesh` draws an ordinary mesh, which hides nothing from meshlet culling. The valley's 4 km terrain breaks as clusters (stray giant triangles that stall the GPU). |
//! | `HEIGHT`      | 1080    | Window height in pixels, at 16:9. `720` shows what rendering at 720p for an upscaler would cost. |
//! | `STAGE_SECS`  | 8       | Seconds measured per stage. |
//! | `SETTLE_SECS` | 3       | Seconds ignored at the start of each stage. |
//! | `WARMUP_SECS` | 6       | Seconds ignored at the start of the first two stages. |
//! | `FLY`         | 0       | `1` = no bench: fly freely with the settings below. |
//! | `FLY_PITCH`   | 0       | With `FLY`: degrees to tilt the starting view up. |
//! | `VIEW_X`, `VIEW_Z`, `VIEW_HEIGHT`, `VIEW_YAW` | 12, 0, 2, 12 | With `valley`: camera position in metres, eye height above the ground, and degrees turned right from looking up the valley. |
//! | `PIXEL_ERROR` | 1       | With `FLY`: detail error allowed on screen, in pixels. |
//! | `SHADOW_ERROR`| 2 (`tahiti`: 10) | With `FLY`: detail error allowed in shadows, in camera pixels (0 = off). |
//! | `SHADOW_CASTERS` | `tahiti`: 34 | With `tahiti`: how tall a caster is at most, metres: those too far towards the sun for their shadow to reach the shadow maps' boxes are left out (0 = all cast). |
//! | `GPU_TIMES`   | 0       | `1`: log the render passes' times every three seconds (CPU side only where the GPU gives no timestamps, as on Metal here). |
//! | `CLEAR_DEBUG` | 0       | `1`: a magenta clear colour, to tell pixels nothing painted. |
//! | `STREAM_LOG`, `MESHLET_DEBUG` | unset | Log what the terrain and tree streaming change each frame; count cells extracted without a material. |
//! | `SHADOWS`     | 1       | With `FLY`: sun shadows on or off. |
//! | `LEAVES`      | 1       | Plant the leaf meshes. `0` draws bare trees. |
//! | `BACK_FACES`  | 0       | Bake leaf back faces instead of drawing leaves two-sided. |
//! | `SLOTS_LOG2`  | 21 (`valley`: 23) | log2 of `MeshletPlugin::cluster_buffer_slots`. More clusters in view than slots makes the culling write outside its buffers: garbage geometry, black frames, frames ten times slower, and possibly a GPU timeout. |
//! | `TREE`        | the four medlar variants (`valley`: the four English oaks) | Comma-separated asset paths of the trees to plant; each tree picks one at random. |
//! | `TREE_SCALE`  | 1       | Scale applied to every tree. |
//! | `FRAMES`      | 0       | With `FLY` and `SCREENSHOT`: also save the next N frames as `<path>_<k>.png`, to catch flicker. |
//! | `SCREENSHOT`  | none    | Path prefix: saves `<prefix>_<stage>.png` as each stage starts measuring. With `FLY`: path of one still, saved after the warm-up, then the bench quits. |
//! | `MAX_PARTS`   | all     | Bake only the first N parts (quick tests; uses its own cache). |

#[path = "meshlet_forest/tahiti.rs"]
mod tahiti;
// The moving origin that keeps positions small on a map 209 km wide.
#[path = "meshlet_forest/origin.rs"]
mod origin;
#[path = "meshlet_forest/props.rs"]
mod props;
// The land's relief and light, traced on worker threads around the camera
#[path = "meshlet_forest/relief.rs"]
mod relief;
// The trade wind's cumulus, grown as solid shapes
#[path = "meshlet_forest/cumulus.rs"]
mod cumulus;
// Where the island's grown plants stand
#[path = "meshlet_forest/palms.rs"]
mod palms;
#[path = "meshlet_forest/planting.rs"]
mod planting;
#[path = "meshlet_forest/canopy_shade.rs"]
mod canopy_shade;
#[path = "meshlet_forest/threads.rs"]
mod threads;
// Light from voxels round the camera, to be compared with the baked bounce
#[path = "meshlet_forest/voxel_light.rs"]
mod voxel_light;
// The clouds' shade on the sea, the wind's marks, the foam's pattern.
#[path = "meshlet_forest/sea.rs"]
mod sea;
#[path = "meshlet_forest/seabirds.rs"]
mod seabirds;
#[cfg(target_os = "macos")]
#[path = "meshlet_forest/metalfx.rs"]
mod metalfx;
#[path = "meshlet_forest/film.rs"]
mod film;
#[path = "meshlet_forest/sky_light.rs"]
mod sky_light;
#[path = "meshlet_forest/ssgi.rs"]
mod ssgi;
#[path = "meshlet_forest/sounds.rs"]
mod sounds;
#[path = "meshlet_forest/game.rs"]
mod game;
#[path = "meshlet_forest/bird.rs"]
mod bird;
#[cfg(target_os = "macos")]
#[path = "meshlet_forest/mac_gamepad.rs"]
mod mac_gamepad;

use bevy::platform::collections::HashMap;
use bevy::{
    anti_alias::{smaa::Smaa, taa::TemporalAntiAliasing},
    asset::RenderAssetUsages,
    image::{
        CompressedImageFormats, ImageAddressMode, ImageFilterMode, ImageSampler,
        ImageSamplerDescriptor, ImageType,
    },
    camera::Exposure,
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin, FreeCameraState},
    core_pipeline::tonemapping::Tonemapping,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    light::{
        atmosphere::ScatteringMedium, Atmosphere, AtmosphereEnvironmentMapLight,
        CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster,
        CascadeShadowConfig, FogVolume, HeldShadowCascades, ShadowCascadeUpdateInterval, SunDisk, VolumetricFog, VolumetricLight,
    },
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::experimental::meshlet::{
        MeshletAabb, MeshletBuildSettings, MeshletCell, MeshletFoliage, MeshletLeafLevel, MeshletLodSettings, MeshletMesh, MeshletMesh3d,
        MeshletPlugin,
        MeshletTwoSided, MeshletWind, MeshletWindSway,
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    },
    pbr::{
        AtmosphereSettings, DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion,
        ScreenSpaceAmbientOcclusionQualityLevel,
    },
    prelude::*,
    render::{
        render_resource::{
            AsBindGroup, Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor,
            TextureViewDimension,
        },
        view::screenshot::{save_to_disk, Screenshot},
    },
    shader::ShaderRef,
    window::{PresentMode, WindowResolution},
    winit::{UpdateMode, WinitSettings},
};
use std::{
    f32::consts::{PI, TAU},
    fs::File,
    io::{BufReader, BufWriter},
    path::PathBuf,
    time::Instant,
};

/// Scale of each leaf triangle about its centre at bake, to close decimated crowns.
const LEAF_INFLATION: f32 = 1.0;

/// Bands of darkening in the leaf atlases, along u (see `Soup::shade_as_crown`).
const CROWN_BANDS: u32 = 8;

/// Part of the cache file names. Bump it when the baking code changes what it produces.
const BAKE_VERSION: &str = "voxel7crown4";

/// Virtual shadow maps (`VSM=1`; `VSM_PIXELS`, `VSM_SMEAR`, `VSM_ERROR`, `VSM_PAGES`, `VSM_REFRESH`: a number a
/// level, with commas between them).
fn virtual_shadow_settings() -> bevy::pbr::VirtualShadowMaps {
    let mut settings = bevy::pbr::VirtualShadowMaps { enabled: env_or("VSM", 0u8) != 0, ..default() };
    settings.pixels_per_texel = env_or("VSM_PIXELS", settings.pixels_per_texel);
    settings.smear = env_or("VSM_SMEAR", settings.smear);
    settings.error_texels = env_or("VSM_ERROR", settings.error_texels);
    settings.pool_pages = env_or("VSM_PAGES", settings.pool_pages);
    settings.behind = env_or("VSM_BEHIND", settings.behind);
    for (level, frames) in env_or("VSM_REFRESH", String::new()).split(',').enumerate() {
        if let (Some(refresh), Ok(frames)) = (settings.refresh.get_mut(level), frames.trim().parse()) {
            *refresh = frames;
        }
    }
    settings
}

/// One pass over the bench arc with fixed settings.
struct Stage {
    name: &'static str,
    /// Whether the forest is planted yet.
    trees: bool,
    shadows: bool,
    lod: MeshletLodSettings,
}

const fn lod(camera: f32, shadow_texels: f32, shadow_camera: f32) -> MeshletLodSettings {
    MeshletLodSettings {
        camera_pixel_error: camera,
        shadow_pixel_error: shadow_texels,
        shadow_camera_pixel_error: shadow_camera,
        shadow_camera_cascades: usize::MAX,
        shadow_caster_height: 0.0,
        open_crowns: 0.0,
    }
}

const STAGES: &[Stage] = &[
    Stage {
        name: "empty scene",
        trees: false,
        shadows: true,
        lod: lod(1.0, 1.0, 0.0),
    },
    Stage {
        name: "1 px, no shadows",
        trees: true,
        shadows: false,
        lod: lod(1.0, 1.0, 0.0),
    },
    Stage {
        name: "1 px, shadows at full detail",
        trees: true,
        shadows: true,
        lod: lod(1.0, 1.0, 0.0),
    },
    Stage {
        name: "1 px, shadows matched to camera",
        trees: true,
        shadows: true,
        lod: lod(1.0, 1.0, 2.0),
    },
    Stage {
        name: "2 px, no shadows",
        trees: true,
        shadows: false,
        lod: lod(2.0, 1.0, 0.0),
    },
    Stage {
        name: "2 px, shadows matched to camera",
        trees: true,
        shadows: true,
        lod: lod(2.0, 2.0, 4.0),
    },
];

fn env_or<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[derive(Resource, Clone)]
struct Config {
    trees: usize,
    spacing: f32,
    cell: f32,
    hills: f32,
    grass: f32,
    look: bool,
    sky: bool,
    clouds: f32,
    cloud_steps: i32,
    /// How strongly the cumulus line up in rows downwind, 0 to 1.
    cloud_streets: f32,
    /// Altitude of the cloud base in metres.
    cloud_base: f32,
    cloud_thickness: f32,
    wind: f32,
    stages: Option<Vec<usize>>,
    cascades: usize,
    shadow_distance: f32,
    shadow_map: usize,
    terrain_shadows: bool,
    cascade_every: u32,
    meadow: bool,
    /// The composed `valley` shot; also `meadow`.
    valley: bool,
    fog: f32,
    grass_radius: f32,
    terrain_clusters: bool,
    churn: usize,
    altitude: f32,
    height: u32,
    /// Width over height of the frame (`ASPECT`; 16/9, the Teahupo'o view 0.8 like its photograph).
    aspect: f32,
    /// MetalFX spatial upscaling to a window this many pixels high, if set.
    upscale_to: Option<u32>,
    stage_secs: f32,
    settle_secs: f32,
    warmup_secs: f32,
    fly: bool,
    back_faces: bool,
    leaves: bool,
    /// Canopy trees first, then shrubs.
    tree_paths: Vec<String>,
    /// How many of `tree_paths` are canopy trees; the rest are shrubs.
    canopy_variants: usize,
    tree_scale: f32,
    fov: f32,
    sun_yaw: f32,
    sun_pitch: f32,
    max_parts: usize,
    screenshot: Option<String>,
    /// With `CELL`: distance in metres past which a cell of trees is drawn as one voxel
    /// canopy proxy instead of its instances (0: never).
    hlod: f32,
    /// The `tahiti` layout's elevation model.
    tahiti: Option<std::sync::Arc<tahiti::Dem>>,
}

impl Config {
    fn from_env() -> Self {
        let layout = env_or("LAYOUT", "grid".to_string());
        let valley = layout == "valley";
        let island = layout == "tahiti";
        let teahupoo = island && env_or("VIEW", String::new()) == "teahupoo";
        let list = |name: &str, default: String| -> Vec<String> {
            env_or(name, default)
                .split(',')
                .map(|path| path.trim().to_string())
                .filter(|path| !path.is_empty())
                .collect()
        };
        // The valley's trees come from `docs/trade_wind/usd_to_glb.py` with UVs kept, for
        // their PBR textures
        let folder = if valley || island { "trade_wind/pbr" } else { "trade_wind" };
        let variants = |stem: &str| {
            ["A", "B", "C", "D"]
                .map(|v| format!("{folder}/{stem}_{v}.glb"))
                .join(",")
        };
        // The island's trees: the kit `docs/trade_wind/tree_kit.py` makes from Poly Haven's CC0
        // island trees and jacaranda (whose fern-like leaves stand for the valleys' rain trees
        // and acacias), three variants of each; its small tree is the understory
        let kit = |species: &[&str]| {
            species
                .iter()
                .flat_map(|name| ["A", "B", "C"].map(|variant| format!("trade_wind/kit/{name}_{variant}.glb")))
                .collect::<Vec<_>>()
                .join(",")
        };
        // The plants `docs/trade_wind/grow_trees.py` grows, which took the kit's place
        // (`FOREST=kit` for that)
        let grown = env_or("FOREST", "grown".to_string()) == "grown";
        let mut tree_paths = list(
            "TREE",
            if island && grown {
                tahiti::GROWN.map(|name| format!("trade_wind/grown/{name}.glb")).join(",")
            } else if island {
                kit(&["Tree_Island_01", "Tree_Island_02", "Tree_Island_03", "Tree_Jacaranda"])
            } else {
                variants(if valley { "Tree_English_Oak_Forest_01" } else { "Tree_Japanese_Medlar_01" })
            },
        );
        let canopy_variants = tree_paths.len();
        tree_paths.extend(list(
            "SHRUB",
            if island && grown {
                String::new()
            } else if island {
                // (the understory of a tropical forest, planted 7 to 13 m tall under the canopy)
                kit(&["Tree_Small_02"])
            } else if valley {
                [
                    variants("Tree_European_Beech_Saplings_01"),
                    variants("Tree_Norway_Maple_Sapling_01"),
                    variants("Tree_European_Aspen_Sapling_01"),
                ]
                .join(",")
            } else {
                String::new()
            },
        ));
        Self {
            trees: env_or("TREES", 2500),
            spacing: env_or("SPACING", if valley { 5.0 } else { 8.0 }),
            cell: env_or("CELL", 0.0),
            hills: env_or("HILLS", 0.0),
            grass: env_or("GRASS", if valley { 320.0 } else if island { 200.0 } else { 0.0 }),
            look: env_or("LOOK", 1u8) != 0,
            sky: env_or("SKY", 1u8) != 0,
            // (the sunset shot has a blue sky with a few clouds: a higher coverage threshold;
            // on the island, above the noise's maximum: its cumulus only formed at rare peaks,
            // each a lone, smooth egg of a cloud, and the deck and cirrus make its sky)
            clouds: env_or("CLOUDS", if valley { 0.56 } else if teahupoo { 0.82 } else if island { 1.05 } else { 0.42 }),
            // The volume march everywhere but the valley shot (the height-field clouds the island
            // had read as smooth cones with hard outlines)
            cloud_steps: env_or("CLOUD_STEPS", if valley { 0 } else { 40 }),
            cloud_streets: env_or("CLOUD_STREETS", 0.6),
            cloud_base: env_or("CLOUD_BASE", if island { 1300.0 } else { 1800.0 }),
            cloud_thickness: env_or("CLOUD_THICKNESS", if valley { 1500.0 } else { 1000.0 }),
            wind: env_or("WIND", 1.0),
            stages: std::env::var("STAGES").ok().map(|list| {
                list.split(',')
                    .filter_map(|stage| stage.trim().parse().ok())
                    .collect()
            }),
            // (the island: two cascades over 300 m (160 m cost the same), 1024 texels, the second every third frame, 10 px
            // of error: its trees take their shade from the bake beyond 140 m, and three
            // cascades over 450 m at 2048 cost 21 ms of a 47 ms frame low over the forest;
            // these cost 5)
            cascades: env_or("CASCADES", if valley { 2 } else if island { 3 } else { 4 }),
            shadow_distance: env_or("SHADOW_DIST", if valley { 200.0 } else if island { 300.0 } else { 600.0 }),
            shadow_map: env_or("SHADOW_MAP", 2048),
            terrain_shadows: env_or("TERRAIN_SHADOWS", 1u8) != 0,
            cascade_every: env_or("CASCADE_EVERY", if island { 3 } else { 2 }),
            meadow: layout == "meadow" || valley || island,
            valley,
            fog: env_or("FOG", 9000.0),
            // (the island's 30 % further than its first 70 m: the user, 10 December)
            grass_radius: env_or("GRASS_RADIUS", if valley { 120.0 } else if island { 91.0 } else { 200.0 }),
            // The valley's 4 km terrain as clusters breaks (coarse clusters kilometres across
            // decode to stray giant triangles); it is a mesh, dense near the camera, instead
            terrain_clusters: env_or("TERRAIN", if valley { "mesh" } else { "clusters" }.to_string())
                != "mesh",
            churn: env_or("CHURN", 0),
            altitude: env_or("ALTITUDE", 60.0),
            // The valley and the island are budgeted at 720p, for a spatial upscale to 1080p
            height: env_or("HEIGHT", if valley || island { 720 } else { 1080 }),
            aspect: env_or("ASPECT", if teahupoo { 0.8 } else { 16.0 / 9.0 }),
            // The island renders at 720p and MetalFX upscales it to 1440p by default (macOS)
            upscale_to: (env_or("UPSCALE", if island && cfg!(target_os = "macos") { "metalfx" } else { "" }.to_string())
                == "metalfx")
                .then(|| env_or("OUT_HEIGHT", if island { 1440u32 } else { 1080 })),
            stage_secs: env_or("STAGE_SECS", 8.0),
            settle_secs: env_or("SETTLE_SECS", 3.0),
            warmup_secs: env_or("WARMUP_SECS", 6.0),
            fly: env_or("FLY", 0u8) != 0,
            back_faces: env_or("BACK_FACES", 0u8) != 0,
            leaves: env_or("LEAVES", 1u8) != 0,
            tree_paths,
            canopy_variants,
            tree_scale: env_or("TREE_SCALE", if valley { 1.45 } else { 1.0 }),
            // (the Teahupo'o photograph: 44 degrees tall, fitted)
            fov: env_or("FOV", if valley { 46.0 } else if teahupoo { 44.0 } else { 45.0 }),
            // The island's default view looks south at the peaks: a morning sun in the east
            // lights them from the side (from the south it backlit them, flat and dark)
            // `VIEW=teahupoo`: the classic aerial shot of the break at sunset, the sun low in
            // the west-north-west lighting the peaks' western faces
            // (the island: sunset, the sun 4 degrees up in the west)
            sun_yaw: env_or("SUN_YAW", if valley { 150.0 } else if teahupoo { 248.0 } else if island { 258.0 } else { f32::NAN }),
            sun_pitch: env_or("SUN_PITCH", if valley { 52.0 } else if teahupoo { 11.0 } else if island { 4.0 } else { f32::NAN }),
            max_parts: env_or("MAX_PARTS", usize::MAX),
            screenshot: std::env::var("SCREENSHOT").ok(),
            hlod: env_or("HLOD", 0.0),
            tahiti: island.then(|| std::sync::Arc::new(tahiti::Dem::load())),
        }
    }

    /// Ground height in metres at `x`, `z`: a few octaves of crossed waves, rotated against
    /// each other so no ridge lines up with the planting grid. Between 0 and `HILLS`.
    fn ground_height(&self, x: f32, z: f32) -> f32 {
        if let Some(dem) = &self.tahiti {
            return dem.ground(x, z);
        }
        if self.valley {
            return self.valley_height(x, z);
        }
        if self.hills <= 0.0 {
            return 0.0;
        }
        self.hills * rolling(x, z, 500.0)
    }

    /// Whether there is terrain to draw rather than a flat plane.
    fn has_terrain(&self) -> bool {
        self.valley || self.hills > 0.0 || self.tahiti.is_some()
    }

    /// Height of the steep grassy slope on the right of the `valley` shot, which also carries
    /// the forest along its crest.
    fn valley_slope(&self, x: f32, z: f32) -> f32 {
        // The slope runs away from the camera, turned a little to the right of its view
        let (sin, cos) = VALLEY_SLOPE_ANGLE.to_radians().sin_cos();
        let across = x * cos + z * sin;
        let wobble = 6.0 * (z / 90.0).sin() + 3.0 * (z / 37.0 + 1.0).sin();
        let t = ((across + wobble - 2.0) / 90.0).clamp(0.0, 1.0);
        // Concave foot, steepest in the middle, rounded crest, then a gentle climb
        46.0 * t * t * (3.0 - 2.0 * t) + 0.15 * (across - 92.0).max(0.0)
    }

    /// The `valley` shot's terrain: a meadow floor at the foot of the right-hand slope, a
    /// hillside rising on the left, a rounded hill 2 km ahead, and small undulations.
    fn valley_height(&self, x: f32, z: f32) -> f32 {
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let left = 95.0 * smooth(110.0, 420.0, -x - 0.4 * z);
        let hill = 170.0 * (-(Vec2::new(x - 60.0, z + 2000.0).length() / 700.0).powi(2)).exp();
        // The meadow falls away ahead of the camera into the valley bottom, so the forest
        // beyond sits below eye level
        let fall = -9.0 * smooth(0.0, 260.0, -z);
        let bumps = 5.0 * rolling(x, z, 140.0);
        self.valley_slope(x, z) + left + hill + fall + bumps
    }

    /// Fraction of the ground covered by forest at `x`, `z`, from 0 (meadow) to 1 (closed
    /// canopy). Always 1 on the `grid` layout.
    fn forest_cover(&self, x: f32, z: f32) -> f32 {
        if !self.meadow {
            return 1.0;
        }
        if let Some(dem) = &self.tahiti {
            return dem.forest_cover(x, z);
        }
        if self.valley {
            return self.valley_cover(x, z);
        }
        (self.cover_noise(x, z) * 5.0 + 0.5).clamp(0.0, 1.0)
    }

    /// Forest cover of the `valley` shot: open meadow on the valley floor and the lower right
    /// slope; forest ahead beyond about 170 m, on the left hillside, along the slope's crest and
    /// behind the camera, with ragged edges.
    fn valley_cover(&self, x: f32, z: f32) -> f32 {
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let ragged = self.cover_noise(x * 3.0, z * 3.0) * 60.0;
        let ahead = smooth(100.0, 125.0, -z + ragged * 0.6);
        let left = smooth(85.0, 110.0, -x - 0.35 * z + ragged * 0.6);
        let crest = smooth(30.0, 38.0, self.valley_slope(x, z) + ragged * 0.15);
        let behind = smooth(70.0, 100.0, z + ragged);
        ahead.max(left).max(crest).max(behind)
    }

    /// Smooth noise around 0 (about -0.5 to 0.5) that shapes forest edges.
    fn cover_noise(&self, x: f32, z: f32) -> f32 {
        let (mut sum, mut amplitude, mut total, mut wavelength) = (0.0, 1.0, 0.0, 700.0);
        for octave in 0..4 {
            let (sin, cos) = (octave as f32 * 2.3 + 1.1).sin_cos();
            let u = x * cos - z * sin + 1234.0;
            let v = x * sin + z * cos - 567.0;
            sum += amplitude
                * (u / wavelength * TAU + octave as f32).sin()
                * (v / (wavelength * 0.8) * TAU + octave as f32 * 2.0).cos();
            total += amplitude;
            amplitude *= 0.5;
            wavelength /= 2.3;
        }
        sum / total
    }

    /// Half the side of the square the forest covers, in metres.
    fn half_extent(&self) -> f32 {
        if self.valley {
            return VALLEY_PLANTED.1.x.max(-VALLEY_PLANTED.0.x).max(-VALLEY_PLANTED.0.y);
        }
        (self.trees.max(1) as f32).sqrt().ceil() * self.spacing * 0.5
    }

    /// The rectangle trees are planted in (min and max corners in x, z), with how many grid
    /// points `step` apart fill it per row, and how many in all.
    fn planting_grid(&self, step: f32) -> (Vec2, Vec2, usize, usize) {
        if self.valley {
            let (min, max) = (VALLEY_PLANTED.0, VALLEY_PLANTED.1);
            let size = max - min;
            let cols = (size.x / step).ceil() as usize;
            let rows = (size.y / step).ceil() as usize;
            return (min, max, cols, cols * rows);
        }
        let half = self.half_extent();
        let count = if step == self.spacing {
            self.trees
        } else {
            ((half * 2.0 / step).ceil() as usize).pow(2)
        };
        let side = (count as f32).sqrt().ceil() as usize;
        (Vec2::splat(-half), Vec2::splat(half), side, count)
    }

    /// Side of the terrain square in metres.
    fn ground_size(&self) -> f32 {
        if self.valley {
            VALLEY_GROUND
        } else {
            self.half_extent() * 2.0 + 400.0
        }
    }

    /// In the `valley`, height the forest's canopy adds to the terrain where no tree is
    /// planted: far forest is drawn as bumpy ground the colour of treetops.
    fn far_canopy(&self, x: f32, z: f32) -> f32 {
        if !self.valley {
            return 0.0;
        }
        let (min, max) = VALLEY_PLANTED;
        // Distance outside the planted rectangle, so the fake canopy starts past the trees
        let outside = Vec2::new(
            (min.x - x).max(x - max.x).max(0.0),
            (min.y - z).max(z - max.y).max(0.0),
        )
        .length();
        let ramp = (outside / 40.0).clamp(0.0, 1.0).max(self.valley_interior(x, z));
        let cover = self.valley_cover(x, z);
        // Single crowns over rounder bulges of a few trees
        let bumps = 0.55 + 0.3 * crowns(x, z, 11.0) + 0.25 * crowns(x + 7.0, z - 3.0, 37.0);
        VALLEY_CANOPY_HEIGHT * ramp * cover * bumps
    }

    /// In the `valley`, how deep inside a closed forest `x`, `z` is, from 0 (within
    /// `VALLEY_EDGE_BAND` of an edge, or near the camera) to 1. Trees are planted only along the
    /// edges; deeper in, the forest is canopy-coloured bumps on the terrain ([`Self::far_canopy`])
    /// that the edge trees hide all but the top of: a coarse stand-in for the whole stand, so
    /// the renderer does not walk and overdraw hundreds of hidden crowns.
    fn valley_interior(&self, x: f32, z: f32) -> f32 {
        if !self.valley {
            return 0.0;
        }
        let near_camera = Vec2::new(x - 12.0, z).length();
        if near_camera < 60.0 {
            return 0.0;
        }
        let mut least = self.valley_cover(x, z);
        for k in 0..8 {
            let (sin, cos) = (k as f32 * TAU / 8.0).sin_cos();
            least = least.min(self.valley_cover(x + cos * VALLEY_EDGE_BAND, z + sin * VALLEY_EDGE_BAND));
        }
        let t = ((least - 0.9) / 0.09).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t) * ((near_camera - 60.0) / 40.0).clamp(0.0, 1.0)
    }

    fn cache_path(&self, part: &str) -> PathBuf {
        self.cache_path_for(&self.tree_paths[0], part)
    }

    /// Where the meshlet mesh of one `part` of `tree` is cached.
    fn cache_path_for(&self, tree: &str, part: &str) -> PathBuf {
        let stem = std::path::Path::new(tree)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "tree".into());
        let sides = if self.back_faces { "2s" } else { "1s" };
        let parts = if self.max_parts == usize::MAX {
            String::new()
        } else {
            format!("_p{}", self.max_parts)
        };
        let root = std::env::var("CARGO_MANIFEST_DIR")
            .unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
        PathBuf::from(root)
            .join("assets/trade_wind/cache")
            .join(format!(
                "{stem}_{part}_{sides}{parts}_{}.meshlet_mesh",
                env_or("BAKE_VERSION", BAKE_VERSION.to_string())
            ))
    }
}

/// Rolling ground from 0 to 1: a few octaves of crossed waves, rotated against each other so
/// no ridge lines up with the planting grid. `wavelength` is the largest one in metres.
fn rolling(x: f32, z: f32, wavelength: f32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut wavelength) = (0.0, 1.0, 0.0, wavelength);
    for octave in 0..4 {
        let (sin, cos) = (octave as f32 * 1.1 + 0.3).sin_cos();
        let u = x * cos - z * sin;
        let v = x * sin + z * cos;
        sum += amplitude
            * (u / wavelength * TAU + octave as f32 * 1.7).sin()
            * (v / (wavelength * 1.3) * TAU + octave as f32 * 0.9).cos();
        total += amplitude;
        amplitude *= 0.45;
        wavelength /= 2.1;
    }
    0.5 * (sum / total + 1.0)
}

/// Angle in degrees between the camera's view in the `valley` shot and the line the right-hand
/// slope runs along.
const VALLEY_SLOPE_ANGLE: f32 = 14.0;

/// Corners (x, z) of the rectangle the `valley` plants real trees in; forest beyond it is
/// drawn as canopy-coloured bumps on the terrain ([`Config::far_canopy`]).
const VALLEY_PLANTED: (Vec2, Vec2) = (Vec2::new(-300.0, -320.0), Vec2::new(200.0, 30.0));

/// Side in metres of the `valley` terrain, wide enough for the hill 2 km ahead.
const VALLEY_GROUND: f32 = 4000.0;

/// Depth in metres of the band of real trees along the `valley`'s forest edges.
const VALLEY_EDGE_BAND: f32 = 30.0;

/// Height in metres of the fake far canopy at its tallest.
const VALLEY_CANOPY_HEIGHT: f32 = 22.0;

/// The two halves of a tree. Leaves get their own mesh so they can have their own material
/// and be drawn two-sided.
#[derive(Resource)]
struct TreeMeshes {
    /// Bark and leaves of each tree in `TREE`.
    variants: Vec<(Handle<MeshletMesh>, Handle<MeshletMesh>)>,
    /// The bounding box of each variant's leaves, in tree units: its crown.
    crowns: Vec<MeshletAabb>,
    /// A grown tree's twigs, which its bark is without.
    twigs: Vec<Option<Handle<MeshletMesh>>>,
}

type TreeVariant = (Handle<MeshletMesh>, Handle<MeshletMesh>, MeshletAabb, Option<Handle<MeshletMesh>>);

impl TreeMeshes {
    fn new(done: Vec<Option<TreeVariant>>) -> Self {
        let mut trees = Self { variants: Vec::new(), crowns: Vec::new(), twigs: Vec::new() };
        for (bark, leaves, crown, twigs) in done.into_iter().flatten() {
            trees.variants.push((bark, leaves));
            trees.crowns.push(crown);
            trees.twigs.push(twigs);
        }
        trees
    }
}

#[derive(Resource)]
enum Phase {
    /// Trees whose glTF is loading to be baked, by index in `TREE`, and the trees ready so far.
    Baking {
        pending: Vec<(usize, Handle<Gltf>)>,
        done: Vec<Option<TreeVariant>>,
    },
    Ready,
}

/// Progress through [`STAGES`].
#[derive(Resource, Default)]
struct Sweep {
    stage: usize,
    stage_started: Option<Instant>,
    planted: bool,
    /// The stage the forest was planted in, which needs the long warm-up.
    first_tree_stage: usize,
    frame_ms: Vec<f32>,
    /// Mean and 95th percentile frame time of each finished stage, in milliseconds.
    results: Vec<(f32, f32)>,
}

#[derive(Component)]
struct BenchCamera;

/// `VIEW_RIVER=x,z,up`: stands in the river whose mouth is nearest to map position `x`, `z`
/// (the mouths are logged at load), `up` metres upstream of it, `VIEW_HEIGHT` (3 m) above the
/// water and `VIEW_SIDE` (0) of its half width towards the right bank, looking upstream.
fn river_view(dem: &tahiti::Dem) -> Option<Transform> {
    let text = std::env::var("VIEW_RIVER").ok()?;
    let v: Vec<f32> = text.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let (near, up) = (Vec2::new(*v.first()?, *v.get(1)?), *v.get(2)?);
    let river = dem
        .rivers
        .rivers
        .iter()
        .filter(|r| r.points.len() > 4)
        .min_by(|a, b| a.points.last().unwrap().xz.distance(near).total_cmp(&b.points.last().unwrap().xz.distance(near)))?;
    // Walk upstream from the mouth
    let mut left = up;
    let mut k = river.points.len() - 1;
    while k > 1 && left > 0.0 {
        left -= river.points[k].xz.distance(river.points[k - 1].xz);
        k -= 1;
    }
    let (here, ahead) = (river.points[k], river.points[k.saturating_sub(6)]);
    let upstream = (ahead.xz - here.xz).normalize_or(Vec2::X);
    let right = Vec2::new(-upstream.y, upstream.x);
    let at = here.xz + right * here.half_width * env_or("VIEW_SIDE", 0.0_f32);
    info!("VIEW_RIVER: at {at} (map), level {:.1} m, half width {:.1} m, catchment {:.1} km2.", here.level, here.half_width, here.area);
    Some(
        Transform::from_xyz(at.x, here.level + env_or("VIEW_HEIGHT", 3.0_f32), at.y)
            .looking_to(Vec3::new(upstream.x, 0.0, upstream.y), Vec3::Y)
            .with_rotation_local_x(env_or("FLY_PITCH", -4.0_f32).to_radians()),
    )
}

/// `VIEW_PEAK=x,z,back,up`: looks at the highest ground within 1.5 km of map position `x`,
/// `z` from `back` metres away (60) and `up` metres above it (8), `VIEW_TURN` degrees round it.
fn peak_view(dem: &tahiti::Dem) -> Option<Transform> {
    let text = std::env::var("VIEW_PEAK").ok()?;
    let v: Vec<f32> = text.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let near = Vec2::new(*v.first()?, *v.get(1)?);
    let mut top = (near, f32::MIN);
    for j in -100..=100 {
        for i in -100..=100 {
            let p = near + Vec2::new(i as f32, j as f32) * 15.0;
            let h = dem.ground(p.x, p.y);
            if h > top.1 {
                top = (p, h);
            }
        }
    }
    let (back, up) = (v.get(2).copied().unwrap_or(60.0), v.get(3).copied().unwrap_or(8.0));
    let turn = env_or("VIEW_TURN", 0.0_f32).to_radians();
    let out = Vec3::new(turn.cos(), 0.0, turn.sin());
    let peak = Vec3::new(top.0.x, top.1, top.0.y);
    let eye = peak + out * back + Vec3::Y * up;
    let eye = eye.with_y(eye.y.max(dem.ground(eye.x, eye.z) + 2.0));
    info!("VIEW_PEAK: summit at {peak} (map), summit share {:.2}.", dem.summit(peak.x, peak.z));
    Some(Transform::from_translation(eye).looking_at(peak, Vec3::Y))
}

/// `VIEW_FALL=n,back,up`: looks at the n-th tallest waterfall of the drawn rivers (0 the tallest) from `back`
/// metres out from its foot (120), `up` metres above the foot (40), `VIEW_TURN` degrees round it.
fn fall_view(dem: &tahiti::Dem) -> Option<Transform> {
    let text = std::env::var("VIEW_FALL").ok()?;
    let v: Vec<f32> = text.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    // (of the rivers large enough to be drawn)
    let mut falls: Vec<&tahiti::rivers::Fall> = dem.rivers.falls.iter().filter(|f| f.area >= 3.0).collect();
    falls.sort_by(|a, b| b.drop.total_cmp(&a.drop));
    let fall = falls.get(*v.first()? as usize)?;
    let (back, up) = (v.get(1).copied().unwrap_or(120.0), v.get(2).copied().unwrap_or(40.0));
    let out = (fall.bottom - fall.top).with_y(0.0).normalize_or(Vec3::X);
    let out = Quat::from_rotation_y(env_or("VIEW_TURN", 0.0_f32).to_radians()) * out;
    let eye = fall.bottom + out * back + Vec3::Y * up;
    let eye = eye.with_y(eye.y.max(dem.ground(eye.x, eye.z) + 3.0));
    info!("VIEW_FALL: {:.0} m drop, top {}, foot {}, catchment {:.1} km2.", fall.drop, fall.top, fall.bottom, fall.area);
    Some(Transform::from_translation(eye).looking_at(fall.bottom.lerp(fall.top, 0.45), Vec3::Y))
}

/// `VIEW_BEACH=x,z`: stands on the beach nearest to map position `x`, `z` towards the sea,
/// where the sand is a metre above it, `VIEW_HEIGHT` (2 m) up, looking along the shore with
/// the sea on the right (`VIEW_TURN` degrees further right).
fn beach_view(dem: &tahiti::Dem) -> Option<Transform> {
    let text = std::env::var("VIEW_BEACH").ok()?;
    let v: Vec<f32> = text.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let (p, out) = beach_near(dem, Vec2::new(*v.first()?, *v.get(1)?));
    let along = Vec2::new(out.y, -out.x);
    let turn = env_or("VIEW_TURN", 20.0_f32).to_radians();
    let look = along * turn.cos() + out * turn.sin();
    info!("VIEW_BEACH: at {p} (map), ground {:.1} m.", dem.ground(p.x, p.y));
    Some(
        Transform::from_xyz(p.x, dem.ground(p.x, p.y).max(0.0) + env_or("VIEW_HEIGHT", 2.0_f32), p.y)
            .looking_to(Vec3::new(look.x, 0.0, look.y), Vec3::Y)
            .with_rotation_local_x(env_or("FLY_PITCH", -6.0_f32).to_radians()),
    )
}

/// The beach nearest to a point of the map towards the sea, where its sand is a metre above it, and the way
/// to the sea there.
fn beach_near(dem: &tahiti::Dem, mut p: Vec2) -> (Vec2, Vec2) {
    let seaward = |p: Vec2| {
        let d = |q: Vec2| dem.inland_distance(q.x, q.y);
        Vec2::new(d(p - Vec2::X * 20.0) - d(p + Vec2::X * 20.0), d(p - Vec2::Y * 20.0) - d(p + Vec2::Y * 20.0)).normalize_or(Vec2::X)
    };
    for _ in 0..4000 {
        if dem.ground(p.x, p.y) < 1.0 {
            break;
        }
        p += seaward(p) * 2.0;
    }
    (p, seaward(p))
}

/// `GPU_TIMES=1`: every three seconds, the time the GPU spent in each render pass that took
/// more than 0.3 ms (smoothed), to find what a slow frame is made of.
struct GpuTimes;

impl Plugin for GpuTimes {
    fn build(&self, app: &mut App) {
        if env_or("GPU_TIMES", 0u8) == 0 {
            return;
        }
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin)
            .add_systems(Last, |time: Res<Time<Real>>, mut next: Local<f32>, store: Res<bevy::diagnostic::DiagnosticsStore>| {
                if time.elapsed_secs() < *next {
                    return;
                }
                *next = time.elapsed_secs() + 3.0;
                // (the GPU's own times where it gives timestamps; Metal here does not, and the
                // times spent encoding each pass on the CPU are listed instead)
                let list = |suffix: &str| {
                    let mut spans: Vec<(f64, String)> = store
                        .iter()
                        .filter(|d| d.path().as_str().ends_with(suffix))
                        .filter_map(|d| Some((d.smoothed()?, d.path().as_str().trim_end_matches(suffix).trim_start_matches("render/").to_string())))
                        .filter(|(ms, _)| *ms > 0.3)
                        .collect();
                    spans.sort_by(|a, b| b.0.total_cmp(&a.0));
                    spans.iter().map(|(ms, path)| format!("{path} {ms:.1}")).collect::<Vec<_>>().join(" | ")
                };
                let gpu = list("/elapsed_gpu");
                if gpu.is_empty() {
                    info!("GPU_TIMES: no GPU timestamps; CPU (ms): {}", list("/elapsed_cpu"));
                } else {
                    info!("GPU_TIMES (ms): {gpu}");
                }
            });
    }
}

/// Keeps the window's last reference out of the render thread's hands. At the end the main thread
/// waits for the render thread to finish its frame; if that thread then held the last of the window,
/// letting go of it waited for the main thread (macOS closes windows there only), and the game stood
/// still instead of ending, now and then. One reference is never given back; the window goes
/// with the program.
fn hold_window(windows: Query<&bevy::window::RawHandleWrapper, Added<bevy::window::RawHandleWrapper>>) {
    for window in &windows {
        std::mem::forget(window.clone());
    }
}

/// Keeps the game no more than two frames ahead of the GPU (`FRAMES_AHEAD`). The screen does that as a
/// rule, by the pictures it gives out to be drawn on; behind other windows it gives none, nothing
/// held the game back, and it ran twenty frames ahead: what is read back from the GPU, the height of
/// the sea, came half a second late, and the canoe and the dolphins hung over the water or under it.
#[cfg(target_os = "macos")]
fn few_frames_ahead(
    device: Res<bevy::render::renderer::RenderDevice>,
    queue: Res<bevy::render::renderer::RenderQueue>,
    mut sent: Local<std::collections::VecDeque<wgpu::SubmissionIndex>>,
    mut most: Local<usize>,
) {
    if *most == 0 {
        *most = env_or("FRAMES_AHEAD", 2usize).max(1);
    }
    sent.push_back(queue.submit(std::iter::empty::<wgpu::CommandBuffer>()));
    while sent.len() > *most {
        let _ = device.poll(wgpu::PollType::Wait { submission_index: sent.pop_front(), timeout: Some(std::time::Duration::from_millis(500)) });
    }
}

struct FewFramesAhead;

impl Plugin for FewFramesAhead {
    fn build(&self, app: &mut App) {
        #[cfg(target_os = "macos")]
        if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render_app.add_systems(bevy::render::Render, few_frames_ahead.in_set(bevy::render::RenderSystems::Cleanup));
        }
    }
}

fn main() {
    if let Ok(dir) = std::env::var("SCORE_DUMP") {
        sounds::dump_score(&dir);
        return;
    }
    let config = Config::from_env();
    let wind = config.wind;
    // Whether the atmosphere draws the sky
    let sky = config.look && config.sky;
    // More clusters in view than slots makes the culling write outside its buffers, which
    // corrupts other GPU memory (garbage vertices, black frames, stalls); the valley at 1080p
    // needs more than 2^22
    let slots_log2: u32 = env_or("SLOTS_LOG2", if config.valley || config.tahiti.is_some() { 23 } else { 21 }).min(25);
    let window_height = config.upscale_to.unwrap_or(config.height);
    let width_of = |h: u32| ((h as f32 * config.aspect) as u32 / 2 * 2).max(2);
    let resolution = WindowResolution::new(width_of(window_height), window_height)
        .with_scale_factor_override(1.0);

    App::new()
        .insert_resource(DirectionalLightShadowMap {
            size: config.shadow_map,
        })
        .insert_resource(
            // (also with the FFT ocean, which adds any ambient light to the water as a flat veil:
            // the sky's environment map lights the scene instead)
            if config.look
                && config.sky
                && (env_or("SKY_ENV_SIZE", 0u32) > 0 || (config.tahiti.is_some() && tahiti::fft_ocean()))
            {
                // The atmosphere lights the scene
                GlobalAmbientLight::NONE
            } else if config.look {
                // Sky light, at sunlight exposure. Brighter under the atmosphere, whose camera
                // exposure is lower
                GlobalAmbientLight {
                    color: Color::srgb(0.85, 0.92, 1.0),
                    // (at sunset the sky gives far less light: deep, shadowed valleys)
                    brightness: if env_or("VIEW", String::new()) == "teahupoo" {
                        2600.0
                    } else if config.sky {
                        12000.0
                    } else {
                        6000.0
                    },
                    ..default()
                }
            } else {
                GlobalAmbientLight {
                    brightness: 300.0,
                    ..default()
                }
            },
        )
        .insert_resource(ClearColor(if env_or("CLEAR_DEBUG", 0u8) != 0 {
            // (to tell a pixel nothing painted from one painted wrongly)
            Color::srgb(1.0, 0.0, 1.0)
        } else if sky {
            // (space: the atmosphere adds its light to what is behind it. It was the flat sky's
            // pale blue below, which shone through the air at a fixed brightness, by day and by
            // night: the sky twice too bright and washed out, and the land dark beside it)
            Color::BLACK
        } else {
            Color::srgb(0.55, 0.72, 0.9)
        }))
        // The water's LOD data reaching 2 km and more (the aerial shots), and its medium the
        // clear tropical water of the extinction the surface uses
        .insert_resource(bevy_fft::prelude::WaterLodSettings {
            slice_count: 12,
            // (12.5 cm finest texels, still below a pixel at 720p: the twelve slices then reach
            // 32 km around the camera, not 8, which from high up ended the waves in a hard line)
            base_texel_size: 1.0 / env_or("WATER_TEXELS_PER_M", 8.0_f32),
            resolution: env_or("WATER_LOD_RES", 256u32),
            ..default()
        })
        // Fewer whitecaps than the library's Monahan-Woolf calibration at this wind: the
        // photographs show a nearly clean sea outside the reef (coverage falls about tenfold
        // per 0.01 of the cutoff)
        .insert_resource(bevy_fft::prelude::OceanSurfaceSettings {
            // (`OCEAN_FOAM`, `OCEAN_CHOP`, `OCEAN_AMP`: to try other sea states)
            foam_cutoff: bevy_fft::prelude::OceanSurfaceSettings::default().foam_cutoff - env_or("OCEAN_FOAM", 0.12_f32),
            far_foam_cutoff: bevy_fft::prelude::OceanSurfaceSettings::default().far_foam_cutoff - env_or("OCEAN_FOAM", 0.12_f32),
            // (crests drawn in sharper than the library has them, 0.35: its sea was all rounded
            // backs; the breaking threshold above is lowered to go with it, the same clean sea)
            choppiness: env_or("OCEAN_CHOP", 0.7_f32),
            amplitude: env_or("OCEAN_AMP", 1.0_f32),
            ..default()
        })
        .insert_resource(bevy_fft::prelude::WaterMedium(bevy_fft::prelude::WaterMediumUniform::jerlov(
            bevy_fft::prelude::JerlovWaterType::OceanI,
        )))
        .insert_resource(config)
        .init_resource::<Sweep>()
        // Bevy's default updates an unfocused window at 60 Hz, which turned every bench run
        // made while another app had focus into a 16.67 ms reading
        .insert_resource(WinitSettings {
            focused_mode: UpdateMode::Continuous,
            unfocused_mode: UpdateMode::Continuous,
        })
        .init_resource::<GrassCells>()
        .insert_resource(MeshletWind {
            direction: Vec2::new(1.0, 0.3),
            strength: wind,
        })
        .add_plugins((
            // (twice the threads Bevy gives to work in the background, three of ten cores: the
            // land, its forest and its light are all made there, round a bird that flies fast)
            DefaultPlugins.set(TaskPoolPlugin {
                task_pool_options: bevy::app::TaskPoolOptions {
                    async_compute: bevy::app::TaskPoolThreadAssignmentPolicy {
                        min_threads: 3,
                        max_threads: 6,
                        percent: 0.6,
                        // (whether they yield to the threads a frame waits for: `threads.rs`)
                        on_thread_spawn: threads::in_the_background(),
                        on_thread_destroy: None,
                    },
                    ..default()
                },
            }).set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Trade Wind: meshlet forest bench".into(),
                    resolution,
                    present_mode: PresentMode::AutoNoVsync,
                    // (a test run never takes the keyboard from what the user is doing; one that
                    // draws its pictures offscreen has no window to show: it stood there grey)
                    focused: std::env::var_os("SCREENSHOT").is_none(),
                    visible: !(std::env::var_os("SCREENSHOT").is_some() && env_or("STILL_IMAGE", 0u8) == 1),
                    ..default()
                }),
                ..default()
            }),
            MeshletPlugin {
                cluster_buffer_slots: 1 << slots_log2,
            },
            FreeCameraPlugin,
            #[cfg(target_os = "macos")]
            metalfx::MetalFxPlugin,
            MaterialPlugin::<CloudMaterial>::default(),
            (cumulus::CumulusPlugin, canopy_shade::CanopyShadePlugin, voxel_light::VoxelLightPlugin, sea::SeaPlugin, film::FilmPlugin, seabirds::SeabirdsPlugin),
            MaterialPlugin::<tahiti::OceanMaterial>::default(),
            MaterialPlugin::<tahiti::TerrainMaterial>::default(),
            MaterialPlugin::<tahiti::TreeMaterial>::default(),
            ssgi::SsgiPlugin,
            relief::ReliefPlugin,
            MaterialPlugin::<tahiti::RiverMaterial>::default(),
            // The sun never moves: the sky's environment light is filtered once, not every frame
            sky_light::StaticSkyLightPlugin,
            bevy_fft::prelude::FftPlugin,
            bevy_fft::prelude::OceanPlugin,
        ))
        // (a test run is silent)
        .insert_resource(bevy::audio::GlobalVolume::new(if std::env::var_os("SCREENSHOT").is_some() {
            bevy::audio::Volume::SILENT
        } else {
            bevy::audio::Volume::Linear(1.0)
        }))
        .init_resource::<origin::MapOrigin>()
        .init_resource::<tahiti::SandMarks>()
        .add_systems(PostUpdate, tahiti::apply_sand_marks.after(tahiti::apply_origin))
        .init_resource::<tahiti::SunBake>()
        .init_resource::<tahiti::CloudFloor>()
        .add_systems(Update, day_grade)
        .add_systems(PostStartup, |config: Res<Config>, mut bake: ResMut<tahiti::SunBake>| {
            // (the bakes made at load were for the configured sun: what free flight's sunset
            // swaps back to)
            if config.tahiti.is_some() {
                bake.made_for(sun_rotation(&config) * Vec3::Z);
            }
        })
        .add_systems(Update, (tahiti::rebake_sun, tahiti::shadows_in_the_shade))
        .init_resource::<bevy::render::globals::WorldOrigin>()
        .add_message::<origin::OriginShifted>()
        .add_systems(
            PostUpdate,
            (origin::rebase, origin::shift_cascades, origin::planet_under_camera, tahiti::apply_origin, cloud_origin)
                .chain()
                .before(bevy::transform::TransformSystems::Propagate)
                .before(bevy::asset::AssetEventSystems),
        )
        .add_systems(Startup, (setup, cpu_light_clustering, props::load_kit))
        .add_plugins(FewFramesAhead)
        .add_systems(Update, hold_window)
        .add_systems(
            Update,
            gamepad_flight.after(bevy::camera_controller::free_camera::run_freecamera_controller),
        )
        .add_systems(Update, scripted_flight)
        .insert_resource(virtual_shadow_settings())
        // The flight game (`GAME=1`; the plugin does nothing otherwise)
        .add_plugins(game::GamePlugin)
        .add_plugins(GpuTimes)
        .add_systems(
            Update,
            (
                bake_when_loaded,
                run_sweep,
                fly_bench_path,
                churn_cells,
                stream_grass,
                follow_clouds,
                update_hlod,
                tahiti::stream_terrain,
                tahiti::stream_trees,
                planting::list,
                props::finish_kit,
                props::stream_props,
                tahiti::follow_ocean,
                tahiti::spawn_fft_surface,
            )
                .chain(),
        )
        .run();
}

/// The bench has no point, spot or rect lights, probes or decals to cluster. GPU clustering
/// read back a garbage index-list size (2^31) and crashed allocating it in the 500,000 instance
/// valley scene, so it is turned off.
fn cpu_light_clustering(settings: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    if let Some(mut settings) = settings {
        settings.gpu_clustering = None;
    }
}

fn setup(
    mut commands: Commands,
    config: Res<Config>,
    asset_server: Res<AssetServer>,
    mut meshlets: ResMut<Assets<MeshletMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut scattering_media: ResMut<Assets<ScatteringMedium>>,
    mut cloud_materials: ResMut<Assets<CloudMaterial>>,
    mut ocean_materials: ResMut<Assets<tahiti::OceanMaterial>>,
    mut terrain_materials: ResMut<Assets<tahiti::TerrainMaterial>>,
    mut river_materials: ResMut<Assets<tahiti::RiverMaterial>>,
    mut map_origin: ResMut<origin::MapOrigin>,
    #[cfg(target_os = "macos")] mut presents: ResMut<Assets<metalfx::PresentMaterial>>,
) {
    let half = config.half_extent();
    if config.look && config.sky {
        // The air: over the island, mid-Pacific marine air (`MOIST=0` for the earlier clear air)
        let medium = if config.tahiti.is_some() && env_or("MOIST", 1u8) != 0 {
            // Sea-salt aerosol, humid and low (a 1.5 km marine layer): about three times the
            // continental Mie scattering and little of its absorption, for a soft glow around
            // the low sun and a milky distance. `MIE`, `MIE_ABSORB` tune it
            use bevy::light::atmosphere::{Falloff, PhaseFunction, ScatteringTerm};
            ScatteringMedium::new(
                256,
                256,
                [
                    ScatteringTerm {
                        absorption: Vec3::ZERO,
                        scattering: Vec3::new(5.802e-6, 13.558e-6, 33.100e-6),
                        falloff: Falloff::Exponential { scale: 8.0 / 60.0 },
                        phase: PhaseFunction::Rayleigh,
                    },
                    ScatteringTerm {
                        absorption: Vec3::splat(env_or("MIE_ABSORB", 0.6e-6)),
                        scattering: Vec3::splat(env_or("MIE", 4.0e-6)),
                        falloff: Falloff::Exponential { scale: 1.5 / 60.0 },
                        phase: PhaseFunction::Mie { asymmetry: 0.78 },
                    },
                    ScatteringTerm {
                        absorption: Vec3::new(0.650e-6, 1.881e-6, 0.085e-6),
                        scattering: Vec3::ZERO,
                        falloff: Falloff::Tent { center: 0.75, width: 0.3 },
                        phase: PhaseFunction::Isotropic,
                    },
                ],
            )
            .with_label("pacific_atmosphere")
        } else {
            ScatteringMedium::earth(256, 256).with_density_multiplier(env_or(
                "AIR",
                if env_or("VIEW", String::new()) == "teahupoo" {
                    // (the photograph's evening air is crisp)
                    0.35
                } else if config.tahiti.is_some() {
                    0.6
                } else {
                    1.0
                },
            ))
        };
        commands.spawn(Atmosphere::earth(scattering_media.add(medium)));
    }

    // The valley shot stands in the meadow at eye height, looking up the valley
    let start = if let Some(dem) = &config.tahiti {
        // On the coast west of Papeete, among the palms, looking up at the island's peaks.
        // `VIEW_X=-23000 VIEW_Z=-21400 VIEW_HEIGHT=450 VIEW_YAW=137 FLY_PITCH=-6` looks at
        // the lagoon and reef from the air
        // `VIEW=teahupoo`, as the photograph: found by fitting the elevation model's skyline and
        // shoreline to the photograph's (10 px RMS): 1.9 km out to sea south-south-west of the
        // Hava'e pass, 440 m up, looking at it on a bearing of 21 degrees, 44 degrees tall
        let teahupoo = env_or("VIEW", String::new()) == "teahupoo";
        let (x0, z0, eye0, yaw0, pitch0) = if teahupoo {
            (11_700.0_f32, 18_450.0_f32, 440.0_f32, 21.0_f32, -10.5_f32)
        } else {
            (-20_900.0, -19_900.0, 6.0, 165.0, 4.0)
        };
        let (x, z) = (env_or("VIEW_X", x0), env_or("VIEW_Z", z0));
        let eye = env_or("VIEW_HEIGHT", eye0);
        let yaw = env_or("VIEW_YAW", yaw0).to_radians();
        // `VIEW_Y`: an absolute altitude instead of a height above the ground
        let y = env_or("VIEW_Y", dem.ground(x, z).max(0.0) + eye);
        let view = Transform::from_xyz(x, y, z)
            .looking_to(Vec3::new(yaw.sin(), 0.0, -yaw.cos()), Vec3::Y)
            .with_rotation_local_x(env_or("FLY_PITCH", pitch0).to_radians());
        // `VIEW=vaihiria`: above the lake's inlet, 170 m over the water, looking down the lake
        match (env_or("VIEW", String::new()).as_str(), dem.rivers.known_lakes.first()) {
            ("vaihiria", Some(lake)) => {
                let eye = Vec3::new(lake.upstream.x, lake.level + env_or("VIEW_HEIGHT", 170.0_f32), lake.upstream.y);
                let target = Vec3::new(lake.centre.x, lake.level, lake.centre.y);
                let flat = (target - eye).with_y(0.0).normalize_or(Vec3::X);
                Transform::from_translation(eye)
                    .looking_to(flat, Vec3::Y)
                    .with_rotation_local_x(env_or("FLY_PITCH", -26.0_f32).to_radians())
            }
            _ => river_view(dem).or_else(|| beach_view(dem)).or_else(|| fall_view(dem)).or_else(|| peak_view(dem)).unwrap_or(view),
        }
    } else if config.valley {
        let (x, z) = (env_or("VIEW_X", 12.0_f32), env_or("VIEW_Z", 0.0_f32));
        let eye = env_or("VIEW_HEIGHT", 2.0_f32);
        // Positive yaw turns the view right, towards the slope
        let yaw = env_or("VIEW_YAW", 12.0_f32).to_radians();
        Transform::from_xyz(x, config.ground_height(x, z) + eye, z)
            .looking_to(Vec3::new(yaw.sin(), 0.0, -yaw.cos()), Vec3::Y)
            .with_rotation_local_x(env_or("FLY_PITCH", 3.0_f32).to_radians())
    } else {
        Transform::from_xyz(
            half * 0.6,
            config.ground_height(half * 0.6, half * 0.6) + config.altitude,
            half * 0.6,
        )
        .looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::Y)
        .with_rotation_local_x(env_or("FLY_PITCH", 0.0_f32).to_radians())
    };
    let default_tonemap = if config.valley || config.tahiti.is_some() { "tony" } else { "agx" };
    let tonemapping = match env_or("TONEMAP", default_tonemap.to_string()).as_str() {
        "tony" => Tonemapping::TonyMcMapface,
        "aces" => Tonemapping::AcesFitted,
        // (to measure the scene's own light: with `EV100=16.5`, so nothing clips)
        "neutral" => Tonemapping::KhronosPbrNeutral,
        "filmic" => Tonemapping::BlenderFilmic,
        "none" => Tonemapping::None,
        _ => Tonemapping::AgX,
    };
    // With MetalFX, the camera renders into an image the scaler reads
    let upscale_target = config.upscale_to.and_then(|out_height| {
        #[cfg(target_os = "macos")]
        return Some(metalfx::setup(
            &mut commands,
            &mut images,
            &mut meshes,
            &mut presents,
            UVec2::new(((config.height as f32 * config.aspect) as u32 / 2 * 2).max(2), config.height),
            UVec2::new(((out_height as f32 * config.aspect) as u32 / 2 * 2).max(2), out_height),
            config.tahiti.is_some() && env_or("AA", "metalfx".to_string()) == "metalfx",
        ));
        #[cfg(not(target_os = "macos"))]
        {
            warn!("UPSCALE=metalfx needs macOS; rendering at {out_height}p without upscaling.");
            None
        }
    });
    let mut camera = commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        Projection::Perspective(PerspectiveProjection {
            fov: config.fov.to_radians(),
            far: if config.tahiti.is_some() { 250_000.0 } else { 20_000.0 },
            ..default()
        }),
        start,
    ));
    if let Some(target) = upscale_target {
        camera.insert(target);
    }
    // The sea's screen-space reflections march through a depth prepass
    if config.tahiti.is_some() && env_or("REFLECTIONS", 1u8) != 0 {
        // and read the opaque scene's colour, copied before the transmissive pass
        camera.insert((
            bevy::core_pipeline::prepass::DepthPrepass,
            bevy::pbr::ScreenSpaceTransmission::default(),
        ));
        if tahiti::fft_ocean() {
            camera.insert(bevy_fft::prelude::WaterTransmission);
        }
    }
    // The island's grade: a little more saturation and midtone contrast, as a photograph of
    // the tropics has (free: it runs inside the tonemapping pass)
    if config.tahiti.is_some() && config.look {
        let mut grading = bevy::render::view::ColorGrading::default();
        grading.global.post_saturation = env_or("SATURATION", 1.18);
        grading.midtones.contrast = env_or("CONTRAST", 1.08);
        camera.insert(grading);
    }
    // Bloom: bright highlights (the sun's glint on water, sunlit cloud edges) roll off into a
    // soft glow instead of clipping. `BLOOM=0` turns it off
    if config.look && env_or("BLOOM", if config.tahiti.is_some() { 1u8 } else { 0 }) != 0 {
        camera.insert(bevy::post_process::bloom::Bloom {
            // (a little more than `NATURAL`'s 0.15: a glow around the low sun)
            intensity: env_or("BLOOM_INTENSITY", 0.2),
            ..bevy::post_process::bloom::Bloom::NATURAL
        });
    }
    // Screen-space bounce light near the camera (`SSGI=0` off, `SSGI_GAIN` its strength),
    // fading by 120 m into the baked bounce. Needs the depth and normal prepasses
    if config.look && config.tahiti.is_some() && env_or("SSGI", 1u8) != 0 {
        camera.insert((
            bevy::core_pipeline::prepass::NormalPrepass,
            ssgi::Ssgi { intensity: env_or("SSGI_GAIN", 1.0), ..default() },
        ));
    }
    // Contact shadows (`CONTACT=0` off): a short screen-space ray towards the sun per pixel,
    // the leaves and branches shadowing each other and the trunks the ground where the shadow
    // maps are too coarse (all of the crown's detail at 50 m and beyond)
    if config.look && config.tahiti.is_some() && env_or("CONTACT", 1u8) != 0 {
        camera.insert(bevy::pbr::ContactShadows { linear_steps: 12, thickness: 0.4, length: 2.5 });
    }
    // Auto-exposure (`AUTO_EXPOSURE=1`): the eye adapting between the dark forest floor and the
    // bright sea, on top of the fixed exposure
    if config.look && env_or("AUTO_EXPOSURE", if config.tahiti.is_some() { 1u8 } else { 0 }) != 0 {
        camera.insert(bevy::post_process::auto_exposure::AutoExposure::default());
    }
    // Anti-aliasing, before any MetalFX upscale (which expects an anti-aliased image)
    if config.look {
        // TAA on the island: its foliage shimmers under SMAA, and with the upscale it costs
        // the same within a millisecond
        // The island: MetalFX's temporal super-resolution, which is anti-aliasing too, where it
        // upscales (`AA=taa` for the temporal anti-aliasing and spatial upscale before it)
        let super_resolution = cfg!(target_os = "macos") && config.upscale_to.is_some();
        let default_aa = if config.tahiti.is_none() { "smaa" } else if super_resolution { "metalfx" } else { "taa" };
        match env_or("AA", default_aa.to_string()).as_str() {
            #[cfg(target_os = "macos")]
            "metalfx" if super_resolution => {
                // (textures as sharp as the output's pixels can show, not the render's:
                // `MIP_BIAS`)
                camera.insert((metalfx::MetalFxTemporal, bevy::render::camera::MipBias(env_or("MIP_BIAS", -1.7))));
            }
            "taa" => {
                camera.insert(TemporalAntiAliasing::default());
                // Temporal anti-aliasing softens what the 720p render already has little of:
                // the sea's fine waves and the foam's edges most. Contrast-adaptive sharpening
                // after it gives the edges back (`SHARPEN`, 0 to 1; 0 = off).
                let sharpen = env_or("SHARPEN", if config.tahiti.is_some() { 0.7_f32 } else { 0.0 });
                if sharpen > 0.0 {
                    camera.insert(bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening {
                        enabled: true,
                        sharpening_strength: sharpen,
                        denoise: false,
                    });
                }
            }
            "fxaa" => {
                camera.insert(bevy::anti_alias::fxaa::Fxaa::default());
            }
            "off" => {}
            _ => {
                camera.insert(Smaa::default());
            }
        }
    }
    if config.look && env_or("SHAFTS", if config.tahiti.is_some() { 1u8 } else { 0 }) != 0 {
        camera.insert(VolumetricFog {
            ambient_intensity: 0.0,
            step_count: env_or("SHAFT_STEPS", 12),
            jitter: 0.0,
            ..default()
        });
    }
    // The valley's summer haze: the atmosphere alone barely tints a hill 2 km away
    if config.valley && config.look {
        camera.insert(DistanceFog {
            color: Color::srgba(0.62, 0.72, 0.84, 1.0),
            directional_light_color: Color::srgba(1.0, 0.95, 0.85, 0.4),
            directional_light_exponent: 16.0,
            falloff: FogFalloff::from_visibility_colors(
                env_or("HAZE", 7000.0),
                Color::srgb(0.30, 0.22, 0.14),
                Color::srgb(0.45, 0.55, 0.70),
            ),
        });
    }
    if config.look && config.sky {
        camera.insert((
            Exposure {
                // The sunset shot is exposed for its sunlit slopes, as the photograph is
                ev100: env_or(
                    "EV100",
                    if env_or("VIEW", String::new()) == "teahupoo" { 12.0 } else { 13.5 },
                ),
            },
            tonemapping,
            // Lighter than the defaults: these are rebuilt every frame and the sky changes
            // slowly at this scale
            AtmosphereSettings {
                transmittance_lut_samples: 20,
                multiscattering_lut_dirs: 32,
                multiscattering_lut_samples: 10,
                sky_view_lut_size: UVec2::new(256, 128),
                // (the haze the physical air lays over the land stops growing past this:
                // Bevy's 32 km turned Tahiti, 35 km off across the channel, into a blue ghost
                // where the journey's chapter 3 wants it green under its cap of cloud. Further
                // off, the journey's own veil fades the world into the horizon. `AERIAL_MAX`)
                aerial_view_lut_max_distance: env_or("AERIAL_MAX", if config.tahiti.is_some() { 14_000.0 } else { 3.2e4 }),
                // (`targets/target_midday_ridge.jpg`: black shade in the forest below, blue shade on
                // the hills behind, a dark blue island 30 km off. Physical air laid a pale curtain
                // over everything from the first kilometre and made the island a ghost: so it
                // comes in slowly, stops growing, and only towards the horizon goes into the
                // sky's white. `AERIAL_ONSET`, `AERIAL_REACH`, `AERIAL_HORIZON`, metres, 0 =
                // physical; `AERIAL_BLUE`, 1 = physical)
                aerial_view_onset: env_or("AERIAL_ONSET", if config.tahiti.is_some() { 20_000.0 } else { 0.0 }),
                aerial_view_reach: env_or("AERIAL_REACH", if config.tahiti.is_some() { 16_000.0 } else { 0.0 }),
                aerial_view_saturation: env_or("AERIAL_BLUE", 1.0),
                aerial_view_horizon: env_or("AERIAL_HORIZON", if config.tahiti.is_some() { 100_000.0 } else { 0.0 }),
                ..default()
            },
        ));
        // (the FFT ocean reflects the sky through the environment map)
        let env_size: u32 = env_or("SKY_ENV_SIZE", if config.tahiti.is_some() && tahiti::fft_ocean() { 64 } else { 0 });
        if env_size > 0 {
            camera.insert(AtmosphereEnvironmentMapLight {
                size: UVec2::splat(env_size),
                // (the sunset shot: the sky's light weaker against the low sun, for the
                // photographs' contrast between lit faces and shaded valleys)
                intensity: if env_or("VIEW", String::new()) == "teahupoo" { 0.45 } else { 1.0 },
                ..default()
            });
        }
    } else if config.look {
        camera.insert((
            Exposure::SUNLIGHT,
            tonemapping,
            DistanceFog {
                color: Color::srgb(0.72, 0.80, 0.88),
                directional_light_color: Color::srgb(1.0, 0.92, 0.78),
                directional_light_exponent: 24.0,
                falloff: FogFalloff::from_visibility(config.fog),
            },
        ));
    }
    // Ambient occlusion: Bevy's screen-space pass is a visibility bitmask per pixel, the near
    // field of the design in TRADE_WIND.md. It darkens the sky ambient inside crowns, under
    // shrubs and between grass blades
    // (not on the island: its plants know how open they are, leaf by leaf, and from the branch to
    // the air nothing was seen to change with it but the frame, by some milliseconds)
    if env_or("AO", if config.valley { 1u8 } else { 0 }) != 0 {
        camera.insert(ScreenSpaceAmbientOcclusion {
            quality_level: ScreenSpaceAmbientOcclusionQualityLevel::Medium,
            radius: env_or("AO_RADIUS", 2.0),
            ..default()
        });
    }
    // A still is taken from the scripted view: no controller, so a mouse moving over the
    // window cannot turn it
    if !config.fly {
        camera.insert(BenchCamera);
    } else if config.screenshot.is_none() && !game::enabled() {
        camera.insert(FreeCamera::default());
    }

    // Sun shafts: Bevy's volumetric fog, a short march through the shadow maps per pixel
    let sun_shafts = (config.look && env_or("SHAFTS", if config.tahiti.is_some() { 1u8 } else { 0 }) != 0)
        .then(|| env_or("SHAFT_DENSITY", 0.0004_f32));
    let sun_entity = commands.spawn((
        DirectionalLight {
            illuminance: if config.look {
                light_consts::lux::RAW_SUNLIGHT
            } else {
                light_consts::lux::FULL_DAYLIGHT
            },
            // Golden near the horizon, on top of what the atmosphere takes out (our clear air
            // alone barely warms it)
            // (white: the atmosphere reddens the low sun itself; tinting it too doubled it into
            // a yellow cast over everything)
            color: Color::WHITE,
            shadow_maps_enabled: true,
            ..default()
        },
        if config.tahiti.is_some() && config.cascades == 3 {
            // As far as the canopy's own shade takes over (`canopy_shade.rs`), each a little
            // coarser than the one before it, and gone over into slowly
            CascadeShadowConfig { bounds: vec![20.0, 58.0, 150.0], overlap_proportion: 0.35, minimum_distance: 0.1 }
        } else if config.tahiti.is_some() && config.cascades == 4 {
            // (before that: two that follow the view near by; two that lie around the camera and
            // are kept, `HeldShadowCascades`)
            CascadeShadowConfig {
                bounds: vec![28.0, 120.0, env_or("SHADOW_MID", 520.0), env_or("SHADOW_FAR", 2400.0)],
                overlap_proportion: 0.2,
                minimum_distance: 0.1,
            }
        } else {
            CascadeShadowConfigBuilder {
                num_cascades: config.cascades,
                first_cascade_far_bound: 30.0_f32.min(config.shadow_distance * 0.25),
                maximum_distance: config.shadow_distance,
                ..default()
            }
            .build()
        },
        ShadowCascadeUpdateInterval(config.cascade_every),
        // A little larger than the true 0.53 degrees, as the eye and a camera's glare make it
        // look at sunset (`SUN_SIZE` in degrees)
        // Dimmer than physical (`SUN_DISK`): at full strength it clipped to a flat white dot;
        // here its core keeps the low sun's yellow-orange and the bloom draws its glow
        SunDisk { angular_size: env_or("SUN_SIZE", 0.8_f32).to_radians(), intensity: env_or("SUN_DISK", 0.15) },
        Transform::from_rotation(sun_rotation(&config)),
    )).id();
    if config.tahiti.is_some() && config.cascades == 4 {
        commands.entity(sun_entity).insert(HeldShadowCascades { from: 2, width: 1.3, slack: 0.12, depth: 6000.0, max_age: 240 });
    }
    if let Some(sun) = sun_shafts {
        commands.entity(sun_entity).insert(VolumetricLight);
        // The air around the camera, where the sun's shadows cut shafts: a box that follows
        // the camera (the shafts only exist inside the shadow cascades anyway)
        commands.spawn((
            FogVolume {
                fog_color: Color::srgb(0.85, 0.92, 1.0),
                density_factor: sun,
                // Humid air: scatters without absorbing, and not only forward, so it glows
                // in every direction instead of darkening the view away from the sun
                absorption: 0.0,
                scattering: 0.5,
                scattering_asymmetry: 0.35,
                ..default()
            },
            Transform::from_scale(Vec3::new(SHAFT_VOLUME.x, SHAFT_VOLUME.y, SHAFT_VOLUME.x)),
            AroundCamera,
        ));
    }

    if config.look && config.clouds > 0.0 {
        let towards_sun = sun_rotation(&config) * Vec3::Z;
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::new(
                Vec3::NEG_Y,
                Vec2::splat(CLOUD_LAYER_HALF_SIDE),
            ))),
            MeshMaterial3d(cloud_materials.add(CloudMaterial {
                params: Vec4::new(config.clouds, 0.12, 6.0, 2.0),
                sun: towards_sun.extend(if config.valley || config.tahiti.is_some() { 1.35 } else { 1.0 }),
                slab: Vec4::new(
                    config.cloud_base,
                    config.cloud_thickness,
                    // (under 1: the high layers alone; the cumulus are `cumulus.rs`')
                    if config.tahiti.is_some() && cumulus::enabled() { 0.5 } else { config.cloud_steps as f32 },
                    CLOUD_LONGEST_MARCH,
                ),
                origin: Vec4::ZERO,
                streets: Vec4::new(0.0, 0.0, config.cloud_streets, 2600.0),
                row: Vec4::ZERO,
                field: images.add(cloud_field()),
                detail: images.add(cloud_detail()),
                high: images.add(high_clouds()),
            })),
            Transform::from_xyz(0.0, config.cloud_base, 0.0),
            NotShadowCaster,
            CloudLayer,
        ));
    }

    let ground = config.ground_size();
    let ground_texture = config
        .valley
        .then(|| images.add(valley_ground_texture(&config, ground)));
    let ground_material = MeshMaterial3d(materials.add(StandardMaterial {
        base_color_texture: ground_texture,
        base_color: if config.valley {
            Color::WHITE
        } else if false {
            // The colour of the grass seen from afar, so the meadow carries on past the grass
            Color::srgb(0.20, 0.36, 0.05)
        } else if config.look {
            Color::srgb(0.12, 0.25, 0.04)
        } else {
            Color::srgb(0.20, 0.26, 0.12)
        },
        perceptual_roughness: 1.0,
        ..default()
    }));
    if let Some(dem) = &config.tahiti {
        let _ = ground_material;
        let canopy = images_canopy(&mut images);
        // (the colour maps carry the surface's height in alpha, for parallax occlusion mapping)
        let sand = ["diffh", "nor_gl", "arm"].map(|map| {
            images.add(texture_with_mips(
                &format!("trade_wind/pbr/textures/sand_03_{map}_2k.png"),
                map == "diffh",
            ))
        });
        let sediment = [
            ("brown_mud_03_diffh_2k", true),
            ("brown_mud_03_nor_gl_2k", false),
            ("ganges_river_pebbles_diffh_2k", true),
            ("ganges_river_pebbles_nor_gl_2k", false),
            ("ganges_river_pebbles_arm_2k", false),
            // Rainforest floor: leaf litter over mud (Poly Haven's CC0 `brown_mud_leaves_01`)
            ("forest_floor_diffh_2k", true),
            ("forest_floor_nor_gl_2k", false),
        ]
        .map(|(name, srgb)| images.add(texture_with_mips(&format!("trade_wind/pbr/textures/{name}.png"), srgb)));
        // The mountains' photographed moss, rock and lichen rock, one layer each (colour with
        // height in alpha; normal with occlusion in alpha): `docs/trade_wind/mountain_textures.py`
        let mountain = [("diffh", true), ("nor", false)].map(|(map, srgb)| {
            // (then the photoscanned walls of `docs/trade_wind/cliff_tile.py`)
            let paths = ["moss", "rock", "lichen", "ribs", "broken", "mossy"].map(|layer| format!("trade_wind/pbr/textures/mountain_{layer}_{map}_2k.png"));
            images.add(texture_array_with_mips(&paths, srgb))
        });
        let tiles = ["albedo", "normal"].map(|map| {
            let paths = tahiti::FOLIAGE_TILES.map(|kind| format!("trade_wind/grown/tiles/{kind}_{map}.png"));
            images.add(texture_array_with_mips(&paths, map == "albedo"))
        });
        let forms = ["a", "b"].map(|map| {
            let paths = tahiti::GROWN.map(|name| format!("trade_wind/grown/forms/{name}_{map}.png"));
            images.add(texture_array_with_mips(&paths, false))
        });
        let tiles =
            tahiti::FoliageTiles { albedo: tiles[0].clone(), normal: tiles[1].clone(), forms, form_sizes: tahiti::form_sizes() };
        commands.insert_resource(tiles.clone());
        tahiti::spawn(
            &mut commands,
            dem.clone(),
            &mut meshes,
            &mut terrain_materials,
            &mut images,
            &mut ocean_materials,
            canopy,
            sand,
            sediment,
            mountain,
            tiles,
            sun_rotation(&config) * Vec3::Z,
            &mut river_materials,
            &mut map_origin,
        );
    } else if !config.has_terrain() {
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::default().mesh().size(ground, ground))),
            ground_material,
        ));
    } else if config.terrain_clusters {
        let mut terrain = commands.spawn((
            MeshletMesh3d(meshlets.add(terrain_meshlet_mesh(&config, ground))),
            ground_material,
        ));
        if !config.terrain_shadows {
            terrain.insert(NotShadowCaster);
        }
    } else {
        let mut terrain = commands.spawn((
            Mesh3d(meshes.add(terrain_mesh(&config, ground))),
            ground_material,
        ));
        if !config.terrain_shadows {
            terrain.insert(NotShadowCaster);
        }
    }

    if config.grass > 0.0 {
        // Blade colours come from a texture (a column per blade colour, root to tip down the
        // rows); the materials only tint whole patches a little
        let blade_colours = images.add(grass_colour_texture());
        // The valley's meadow is a little more muted than the blade colours
        // (and the island's is the deep green of its forest's edge: the lime of a spring lawn
        // glowed beside the rainforest and the palms)
        let muted = if config.valley { (1.12, 1.08, 0.9) } else if config.tahiti.is_some() { (0.6, 0.66, 0.6) } else { (1.0, 1.0, 1.0) };
        let shades = [(1.0, 1.0, 1.0), (1.06, 1.04, 0.9), (0.86, 0.9, 0.92)]
            .map(|(r, g, b)| (r * muted.0, g * muted.1, b * muted.2));
        let shade_materials = shades
            .map(|(r, g, b)| {
                materials.add(StandardMaterial {
                    base_color: Color::srgb(r, g, b),
                    base_color_texture: Some(blade_colours.clone()),
                    perceptual_roughness: 0.85,
                    reflectance: 0.35,
                    diffuse_transmission: 0.3,
                    ..default()
                })
            })
            .to_vec();
        let mut material = |(r, g, b): (f32, f32, f32), roughness: f32| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                perceptual_roughness: roughness,
                reflectance: 0.35,
                diffuse_transmission: 0.3,
                ..default()
            })
        };
        let (grass_mesh, stems, heads) = grass_meshlet_meshes(&config);
        commands.insert_resource(GrassAssets {
            patch: meshlets.add(grass_mesh),
            materials: shade_materials,
            flower_stems: meshlets.add(stems),
            flower_heads: meshlets.add(heads),
            stem_material: material((0.12, 0.30, 0.04), 0.9),
            head_materials: vec![
                material((1.0, 0.80, 0.18), 0.6),
                material((0.94, 0.92, 0.70), 0.6),
            ],
        });
    }

    // Load each tree's cached meshlet meshes if both are there, else load its glTF to bake it.
    let mut pending = Vec::new();
    let mut done = Vec::new();
    for (index, tree) in config.tree_paths.iter().enumerate() {
        let cached = |part: &str| {
            File::open(config.cache_path_for(tree, part))
                .ok()
                .and_then(|f| MeshletMesh::read_from(&mut BufReader::new(f)).ok())
        };
        let [bark, leaves] = [bark_part(tree), leaf_part(tree)].map(cached);
        let grown = grown_name(tree).is_some();
        let twigs = grown.then(|| cached(GROWN_TWIGS)).flatten();
        if let (Some(bark), Some(leaves), true) = (bark, leaves, twigs.is_some() || !grown) {
            info!("Loaded the cached meshlet meshes of {tree}.");
            report_tree(&bark, &leaves);
            let crown = leaves.aabb();
            done.push(Some((meshlets.add(bark), meshlets.add(leaves), crown, twigs.map(|twigs| meshlets.add(twigs)))));
        } else {
            info!("No meshlet cache yet for {tree}, loading it to bake it.");
            pending.push((index, asset_server.load(tree.clone())));
            done.push(None);
        }
    }
    if pending.is_empty() {
        commands.insert_resource(TreeMeshes::new(done));
        commands.insert_resource(Phase::Ready);
    } else {
        commands.insert_resource(Phase::Baking { pending, done });
    }
}

/// Merged triangle soup for one material.
#[derive(Default)]
struct Soup {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Soup {
    fn append(&mut self, mesh: &Mesh, world: &Transform, two_sided: bool) {
        let Some(positions) = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(VertexAttributeValues::as_float3)
        else {
            return;
        };
        let Some(indices) = mesh.indices() else {
            return;
        };
        let normals = mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .and_then(VertexAttributeValues::as_float3);
        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uvs)) => Some(uvs),
            _ => None,
        };

        let matrix = world.to_matrix();
        let normal_matrix = Mat3::from_mat4(matrix).inverse().transpose();
        // A mirrored instance flips the winding of its triangles.
        let mirrored = Mat3::from_mat4(matrix).determinant() < 0.0;

        let sides: &[f32] = if two_sided { &[1.0, -1.0] } else { &[1.0] };
        for &side in sides {
            let base = self.positions.len() as u32;
            for (i, position) in positions.iter().enumerate() {
                self.positions
                    .push(matrix.transform_point3(Vec3::from(*position)).to_array());
                let normal = normals.map_or(Vec3::Y, |n| Vec3::from(n[i]));
                self.normals
                    .push(((normal_matrix * normal).normalize_or(Vec3::Y) * side).to_array());
                self.uvs.push(uvs.map_or([0.0, 0.0], |uv| uv[i]));
            }
            let indices: Vec<u32> = indices.iter().map(|i| i as u32).collect();
            for triangle in indices.chunks_exact(3) {
                let flip = mirrored != (side < 0.0);
                let [a, b, c] = [triangle[0], triangle[1], triangle[2]];
                let (b, c) = if flip { (c, b) } else { (b, c) };
                self.indices.extend([base + a, base + b, base + c]);
            }
        }
    }

    /// Shades a tree's leaves as one crown: normals are bent towards the direction out from
    /// the crown's centre, so the crown lights like a rounded volume (lit top and sides, dark
    /// underside), and each leaf triangle moves to one of `CROWN_BANDS` darker bands of the
    /// leaf atlas (along u) by how deep and low it sits in the crown, which bakes the crown's
    /// occlusion into the texture (cluster meshes carry no vertex colours). Triangles get their
    /// own vertices so that none spans two bands.
    fn shade_as_crown(self) -> Self {
        if self.positions.is_empty() {
            return self;
        }
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in &self.positions {
            lo = lo.min(Vec3::from(*p));
            hi = hi.max(Vec3::from(*p));
        }
        let centre = (lo + hi) * 0.5;
        let radii = ((hi - lo) * 0.5).max(Vec3::splat(0.05));
        let last_band = (CROWN_BANDS - 1) as f32;
        let mut out = Soup::default();
        for triangle in self.indices.chunks_exact(3) {
            let corners = [triangle[0], triangle[1], triangle[2]].map(|i| Vec3::from(self.positions[i as usize]));
            let centroid = (corners[0] + corners[1] + corners[2]) / 3.0;
            let depth = ((centroid - centre) / radii).length();
            let height = (centroid.y - lo.y) / (hi.y - lo.y).max(0.01);
            let t = ((depth - 0.25) / 0.7).clamp(0.0, 1.0);
            let open = (0.3 + 0.7 * t * t * (3.0 - 2.0 * t)) * (0.7 + 0.3 * height);
            let band = ((1.0 - open) * last_band).round().clamp(0.0, last_band);
            for &i in triangle {
                let i = i as usize;
                // Leaves a little larger than modelled: decimated crowns would show holes
                let p = centroid + (Vec3::from(self.positions[i]) - centroid) * LEAF_INFLATION;
                let outward = ((p - centre) / radii).normalize_or(Vec3::Y);
                let mut normal = Vec3::from(self.normals[i]);
                if normal.dot(outward) < 0.0 {
                    normal = -normal;
                }
                let bent = normal.lerp(outward, 0.55).normalize_or(outward);
                let [u, v] = self.uvs[i];
                out.indices.push(out.positions.len() as u32);
                out.positions.push(p.to_array());
                out.normals.push(bent.to_array());
                out.uvs.push([(u.clamp(0.0, 1.0) + band) / CROWN_BANDS as f32, v]);
            }
        }
        out
    }

    fn into_mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The island's grade by daylight, against `targets/target_midday_ridge.jpg`: a photograph's
/// curve, its contrast in stops about middle grey (shade goes black, sunlit things bright), a
/// little lighter. It comes in as the sun climbs from 6 to 22 degrees: sunsets keep the softer
/// grade they were made with, and the eye opens for them (`LOW_SUN_EXPOSURE`, stops; less what
/// the journey has opened it by already). (`DAY_CONTRAST`, 1 = none; `DAY_EXPOSURE` in stops;
/// `DAY_SATURATION`)
fn day_grade(
    time: Res<Time>,
    lights: Query<(&GlobalTransform, &DirectionalLight)>,
    mut commands: Commands,
    suns: Query<(Entity, Has<VolumetricLight>), With<DirectionalLight>>,
    mut cameras: Query<(&mut bevy::render::view::ColorGrading, &Exposure, Option<&mut bevy::post_process::bloom::Bloom>, &GlobalTransform)>,
    mut base: Local<Option<(bevy::render::view::ColorGrading, f32)>>,
    mut glow: Local<Option<f32>>,
    mut day: Local<Option<f32>>,
    eyes: Option<Res<game::Eyes>>,
    #[cfg(target_os = "macos")] mut print: Option<ResMut<metalfx::Print>>,
) {
    // (a walker's, in the shade of the wood: stops, and how far they are from the open air's)
    let opened = eyes.map_or(0.0, |eyes| eyes.0);
    let in_the_wood = (opened / 3.0).min(1.0);
    let (Some((sun, light)), Ok((mut grading, exposure, bloom, eye))) = (lights.iter().next(), cameras.single_mut()) else {
        return;
    };
    let (base, base_ev) = &*base.get_or_insert_with(|| (grading.clone(), exposure.ev100));
    let height = sun.back().y.clamp(-1.0, 1.0).asin().to_degrees();
    let t = ((height - 6.0) / 16.0).clamp(0.0, 1.0);
    // (by its strength too: the journey's nights are lit by this light from overhead, faintly)
    let strong = ((light.illuminance / light_consts::lux::RAW_SUNLIGHT - 0.05) / 0.2).clamp(0.0, 1.0);
    let wanted = t * t * (3.0 - 2.0 * t) * strong;
    // (eased: lightning turns the sun for a few frames)
    let now = day.get_or_insert(wanted);
    *now += (wanted - *now) * (1.0 - (-1.2 * time.delta_secs()).exp());
    let mix = |from: f32, to: f32| from + (to - from) * *now;
    #[cfg(target_os = "macos")]
    if let Some(print) = &mut print {
        print.0 = *now * env_or("DAY_PRINT", 1.0) * (1.0 - 0.75 * in_the_wood);
    }
    let contrast = mix(1.0, env_or("DAY_CONTRAST", 1.28) - 0.2 * in_the_wood);
    let mut new = base.clone();
    let open = (env_or("LOW_SUN_EXPOSURE", 1.3_f32) - (base_ev - exposure.ev100).max(0.0)).max(0.0);
    new.global.exposure = mix(base.global.exposure + open, env_or("DAY_EXPOSURE", 0.25)) + opened;
    new.global.post_saturation = mix(base.global.post_saturation, env_or("DAY_SATURATION", 1.08));
    new.midtones.contrast = mix(base.midtones.contrast, 1.0);
    for section in [&mut new.shadows, &mut new.midtones, &mut new.highlights] {
        // 0.18 (x / 0.18) ^ contrast, as the grade's own (x gain) ^ (1 / gamma)
        section.gamma = 1.0 / contrast;
        section.gain = 0.18_f32.powf((1.0 - contrast) / contrast);
    }
    // (an eye in a valley's shade under a bright evening sky opens for the valley and keeps the sky: the
    // dark half of the picture is lifted, the rest stays. `LOW_SUN_SHADE`)
    new.shadows.gamma *= mix(env_or("LOW_SUN_SHADE", 1.16), 1.0);
    *grading = new;
    // The glow is the low sun's: by day it lay over the whole picture as a veil, and the dark
    // between the leaves was grey (`DAY_BLOOM`)
    if let Some(mut bloom) = bloom {
        // (and it is the sun's: with the back to it there is nothing to glow, and a fifth of the bright
        // sky lay over the land's shade as a grey veil. `LOW_SUN_VEIL`)
        let facing = ((eye.forward().dot(*sun.back()) - 0.1) / 0.75).clamp(0.0, 1.0);
        let low = *glow.get_or_insert(bloom.intensity);
        let low = env_or("LOW_SUN_VEIL", 0.06) + (low - env_or("LOW_SUN_VEIL", 0.06)) * facing * facing * (3.0 - 2.0 * facing);
        bloom.intensity = mix(low, env_or("DAY_BLOOM", 0.045));
    }
    // (so are the shafts between the trees: by day the air they need was a brown veil)
    // (and their pass, a millisecond and a half, is not drawn)
    if let Some((sun, true)) = suns.iter().next()
        && *now > 0.6
    {
        commands.entity(sun).remove::<VolumetricLight>();
    } else if let Some((sun, false)) = suns.iter().next()
        && *now < 0.4
        && env_or("SHAFTS", 1u8) != 0
    {
        commands.entity(sun).insert(VolumetricLight);
    }
}

fn bake_when_loaded(
    mut commands: Commands,
    config: Res<Config>,
    mut phase: ResMut<Phase>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    gltf_nodes: Res<Assets<GltfNode>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    source_meshes: Res<Assets<Mesh>>,
    mut meshlets: ResMut<Assets<MeshletMesh>>,
) {
    let Phase::Baking { pending, .. } = &*phase else {
        return;
    };
    // One tree per frame, whichever finished loading first
    for (index, handle) in pending {
        if asset_server.load_state(handle).is_failed() {
            panic!(
                "could not load {}, see the error above",
                config.tree_paths[*index]
            );
        }
    }
    let Some((index, handle)) = pending
        .iter()
        .find(|(_, handle)| asset_server.is_loaded_with_dependencies(handle))
        .cloned()
    else {
        return;
    };
    let tree = config.tree_paths[index].clone();
    let gltf = gltfs.get(&handle).expect("the glTF just finished loading");

    // Which material is the leaf one. Megaplants trees name it "TwoSided".
    let leaf_materials: Vec<AssetId<GltfMaterial>> = gltf
        .named_materials
        .iter()
        .filter(|(name, _)| {
            let name = name.to_lowercase();
            name.contains("twosided") || name.contains("leaf") || name.contains("leaves")
        })
        .map(|(_, handle)| handle.id())
        .collect();

    // Walk the node tree from its roots, carrying world transforms down.
    let mut is_child = vec![false; gltf.nodes.len()];
    for node in gltf.nodes.iter().filter_map(|h| gltf_nodes.get(h)) {
        for child in node.children.iter().filter_map(|h| gltf_nodes.get(h)) {
            is_child[child.index] = true;
        }
    }
    let mut stack: Vec<(&GltfNode, Transform)> = gltf
        .nodes
        .iter()
        .filter_map(|h| gltf_nodes.get(h))
        .filter(|node| !is_child[node.index])
        .map(|node| (node, node.transform))
        .collect();
    stack.reverse();

    let (mut bark, mut leaves) = (Soup::default(), Soup::default());
    let mut parts = 0;
    while let Some((node, world)) = stack.pop() {
        for child in node.children.iter().filter_map(|h| gltf_nodes.get(h)) {
            stack.push((child, world * child.transform));
        }
        let Some(mesh) = node.mesh.as_ref().and_then(|h| gltf_meshes.get(h)) else {
            continue;
        };
        if parts >= config.max_parts {
            continue;
        }
        parts += 1;
        for primitive in &mesh.primitives {
            let Some(source) = source_meshes.get(&primitive.mesh) else {
                continue;
            };
            let is_leaf = primitive
                .material
                .as_ref()
                .is_some_and(|m| leaf_materials.contains(&m.id()));
            if is_leaf {
                leaves.append(source, &world, config.back_faces);
            } else {
                bark.append(source, &world, false);
            }
        }
    }
    info!(
        "Merged {parts} parts: bark {} triangles, leaves {} triangles{}.",
        bark.indices.len() / 3,
        leaves.indices.len() / 3,
        if config.back_faces {
            " (leaf back faces included)"
        } else {
            ""
        },
    );
    assert!(
        !bark.indices.is_empty() && !leaves.indices.is_empty(),
        "expected both bark and leaf geometry in {tree}"
    );

    // A grown tree's leaves thin out over its crown's closed surface with distance
    let grown = grown_name(&tree);
    let bake = |part: &str, soup: Soup| {
        let start = Instant::now();
        info!("Building the {part} cluster hierarchy, this is the slow step...");
        let meshlet_mesh = if part == FOLIAGE_PART {
            grown_foliage(grown.unwrap())
        } else if part == GROWN_BARK || part == GROWN_TWIGS {
            MeshletMesh::from_mesh_with(
                &soup.into_mesh(),
                MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
                MeshletBuildSettings { drop_small_pieces: true, no_voxels: true, ..default() },
            )
            .expect("a tree's wood converts to a meshlet mesh")
        } else {
            // (leaves are drawn two-sided; twigs may go where they are too small to see)
            MeshletMesh::from_mesh_with(
                &soup.into_mesh(),
                MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
                MeshletBuildSettings { two_sided: part == "leaves" && !config.back_faces, drop_small_pieces: part == "bark", ..default() },
            )
            .expect("mesh should convert to a meshlet mesh")
        };
        info!("  {part}: done in {:.1} s.", start.elapsed().as_secs_f32());

        let path = config.cache_path_for(&tree, part);
        let saved = std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|()| File::create(&path))
            .map_err(|e| e.to_string())
            .and_then(|f| {
                let mut writer = BufWriter::new(f);
                meshlet_mesh
                    .write_to(&mut writer)
                    .map_err(|e| e.to_string())
            });
        match saved {
            Ok(()) => info!("  {part}: cached at {}", path.display()),
            Err(e) => warn!("  {part}: could not write the cache ({e}), will rebake next run."),
        }
        meshlet_mesh
    };
    // (a grown tree's twigs apart from its trunk, limbs and branches: they are three quarters of its
    // wood's triangles, and thinner than a pixel from thirty metres on, where they thin out)
    let (bark, twigs) = match grown {
        Some(name) => {
            let stout = grown_file(name, "stout");
            let stout = u32::from_le_bytes(stout[..4].try_into().unwrap()) as usize * 3;
            let part = |indices: &[u32]| Soup { indices: indices.to_vec(), positions: bark.positions.clone(), normals: bark.normals.clone(), uvs: bark.uvs.clone() };
            (part(&bark.indices[..stout]), Some(part(&bark.indices[stout..])))
        }
        None => (bark, None),
    };
    let twigs = twigs.map(|twigs| bake(GROWN_TWIGS, twigs));
    let bark = bake(bark_part(&tree), bark);
    // (a grown tree's leaves know how deep in the crown they are)
    let leaves = bake(leaf_part(&tree), if grown.is_some() { Soup::default() } else { leaves.shade_as_crown() });
    report_tree(&bark, &leaves);

    let Phase::Baking { pending, done } = &mut *phase else {
        unreachable!();
    };
    pending.retain(|(i, _)| *i != index);
    let crown = leaves.aabb();
    done[index] = Some((meshlets.add(bark), meshlets.add(leaves), crown, twigs.map(|twigs| meshlets.add(twigs))));
    if pending.is_empty() {
        commands.insert_resource(TreeMeshes::new(core::mem::take(done)));
        *phase = Phase::Ready;
    }
}

fn report_tree(bark: &MeshletMesh, leaves: &MeshletMesh) {
    info!(
        "Tree: {} bark clusters + {} leaf clusters across all levels of detail.",
        bark.cluster_count(),
        leaves.cluster_count()
    );
    // Triangles one tree costs at a given distance, if a one-pixel error is tolerated
    // at 1080p with the default 45 degree field of view.
    let metres_per_pixel = 2.0 * (PI / 8.0).tan() / 1080.0;
    for distance in [0.0, 25.0, 50.0, 100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0, 12800.0, f32::INFINITY] {
        let error = if distance.is_finite() {
            distance * metres_per_pixel
        } else {
            1.0e30
        };
        let (bark_clusters, bark_triangles) = bark.cut_at_error(error);
        let (leaf_clusters, leaf_triangles) = leaves.cut_at_error(error);
        info!(
            "  at {distance:>5} m: {:>8} triangles in {:>6} clusters (bark {bark_triangles}, leaves {leaf_triangles})",
            bark_triangles + leaf_triangles,
            bark_clusters + leaf_clusters,
        );
    }
}

/// Small deterministic hash, so every run plants the same forest.
/// Tree crowns seen from afar, from 0 (gap between crowns) to 1 (top of a crown): rounded
/// bumps on jittered points about `size` metres apart, of uneven sizes.
fn crowns(x: f32, z: f32, size: f32) -> f32 {
    let (cx, cz) = ((x / size).floor() as i32, (z / size).floor() as i32);
    let mut best = 0.0_f32;
    for dj in -1..=1 {
        for di in -1..=1 {
            let (i, j) = (cx + di, cz + dj);
            let seed = (i as u32).wrapping_mul(73_856_093) ^ (j as u32).wrapping_mul(19_349_663);
            let centre = Vec2::new(
                (i as f32 + 0.15 + hash(seed) * 0.7) * size,
                (j as f32 + 0.15 + hash(seed + 1) * 0.7) * size,
            );
            let radius = size * (0.55 + hash(seed + 2) * 0.35);
            let d = Vec2::new(x, z).distance(centre) / radius;
            best = best.max((1.0 - d * d).max(0.0).sqrt());
        }
    }
    best
}

fn hash(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

/// A cell of trees with its voxel canopy proxy (HLOD), see [`update_hlod`].
struct HlodCell {
    centre: Vec2,
    /// The cell's meshlet entities (bark and leaves of each variant).
    entities: Vec<Entity>,
    /// None when the cell's canopy came out empty: its instances are drawn instead.
    proxy: Option<Entity>,
    /// What is drawn: 0 the instances, 1 this proxy, 2 the block's proxy.
    state: u8,
}

/// `HLOD_BLOCK` x `HLOD_BLOCK` cells with one coarser proxy for all of them.
struct HlodBlock {
    centre: Vec2,
    /// None when the block's coarse canopy came out empty: its cells then stay on their own.
    proxy: Option<Entity>,
    cells: Vec<HlodCell>,
    far: bool,
}

/// Cells per block side.
const HLOD_BLOCK: i32 = 4;

#[derive(Resource, Default)]
struct HlodCells(Vec<HlodBlock>);

/// Two levels of forest-patch proxies: past `HLOD` metres a cell of trees is drawn as its own
/// voxel canopy (4 m voxels), past 4 x `HLOD` its whole block of cells as one coarser canopy
/// (12 m voxels); inside, as its instances. 10% hysteresis keeps boundary cells from flipping
/// every frame. Hidden meshlet cells are not extracted, so far forest costs the proxies alone.
fn update_hlod(
    config: Res<Config>,
    hlod: Option<ResMut<HlodCells>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut visibility: Query<&mut Visibility>,
) {
    let (Some(mut hlod), Some(camera)) = (hlod, cameras.iter().next()) else {
        return;
    };
    let eye = camera.translation().xz();
    let mut set = |entity: Entity, shown: bool| {
        if let Ok(mut v) = visibility.get_mut(entity) {
            let wanted = if shown { Visibility::Inherited } else { Visibility::Hidden };
            if *v != wanted {
                *v = wanted;
            }
        }
    };
    let beyond = |distance: f32, limit: f32, was: bool| {
        distance > limit * if was { 0.9 } else { 1.1 }
    };
    for block in &mut hlod.0 {
        block.far = block.proxy.is_some()
            && std::env::var_os("HLOD_BLOCKS").is_some()
            && beyond(block.centre.distance(eye), config.hlod * 4.0, block.far);
        if let Some(proxy) = block.proxy {
            set(proxy, block.far);
        }
        for cell in &mut block.cells {
            let state = if block.far {
                2
            } else if cell.proxy.is_some()
                && beyond(cell.centre.distance(eye), config.hlod, cell.state == 1)
            {
                1
            } else {
                0
            };
            if state == cell.state {
                continue;
            }
            cell.state = state;
            if let Some(proxy) = cell.proxy {
                set(proxy, state == 1);
            }
            for &entity in &cell.entities {
                set(entity, state == 0);
            }
        }
    }
}

/// The canopy texture, as an image asset.
pub fn images_canopy(images: &mut Assets<Image>) -> Handle<Image> {
    images.add(canopy_texture())
}

/// Metres covered by one repeat of [`canopy_texture`].
const CANOPY_TILE: f32 = 32.0;

/// A tiling grey texture of treetops seen from afar (lit crowns, dark gaps between them), which
/// the canopy proxies multiply by their foliage colour; with mipmaps.
fn canopy_texture() -> Image {
    const SIDE: usize = 512;
    let mut level: Vec<f32> = Vec::with_capacity(SIDE * SIDE);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (x, z) = (i as f32 / SIDE as f32 * CANOPY_TILE, j as f32 / SIDE as f32 * CANOPY_TILE);
            // Tiling: average the pattern with its wrapped copies near the edges is costly, so
            // the crown grid size divides the tile
            let small = crowns_tiled(x, z, 4.0);
            let large = crowns_tiled(x + 3.0, z + 5.0, 8.0);
            level.push(0.62 + 0.3 * small * small + 0.12 * large);
        }
    }
    let mut data = Vec::new();
    let mut side = SIDE;
    let mut mips = 0;
    loop {
        for v in &level {
            let b = (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
            data.extend_from_slice(&[b, b, b, 255]);
        }
        mips += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        let mut next = Vec::with_capacity(half * half);
        for j in 0..half {
            for i in 0..half {
                let at = |di: usize, dj: usize| level[(j * 2 + dj) * side + i * 2 + di];
                next.push((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25);
            }
        }
        level = next;
        side = half;
    }
    let mut image = Image::new(
        Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..SIDE * SIDE * 4].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: env_or("ANISO", 16),
        ..default()
    });
    image
}

/// [`crowns`] on a grid that wraps every [`CANOPY_TILE`] metres (`size` must divide it).
fn crowns_tiled(x: f32, z: f32, size: f32) -> f32 {
    let cells = (CANOPY_TILE / size).round() as i32;
    let (cx, cz) = ((x / size).floor() as i32, (z / size).floor() as i32);
    let mut best = 0.0_f32;
    for dj in -1..=1 {
        for di in -1..=1 {
            let (i, j) = (cx + di, cz + dj);
            let (wi, wj) = (i.rem_euclid(cells), j.rem_euclid(cells));
            let seed = (wi as u32).wrapping_mul(73_856_093) ^ (wj as u32).wrapping_mul(19_349_663);
            let centre = Vec2::new(
                (i as f32 + 0.15 + hash(seed) * 0.7) * size,
                (j as f32 + 0.15 + hash(seed + 1) * 0.7) * size,
            );
            let radius = size * (0.55 + hash(seed + 2) * 0.35);
            let d = Vec2::new(x, z).distance(centre) / radius;
            best = best.max((1.0 - d * d).max(0.0).sqrt());
        }
    }
    best
}

/// A voxel canopy standing in for the trees of one `size`-metre cell from `min` (x, z): each
/// tree's crown (`crowns[variant]`, the bounding box of its leaves) adds an ellipsoid of
/// density to a grid of `voxel_size`, and the faces between filled and empty voxels make the mesh. Normals
/// follow the density gradient, so each crown shades as a round lump; colours are the
/// species' foliage colour, darker low in the canopy where it is shaded.
pub fn forest_patch_proxy(
    crowns: &[MeshletAabb],
    colours: &[Vec3],
    trees: &[(Transform, usize)],
    min: Vec2,
    size: f32,
    voxel_size: f32,
) -> Option<Mesh> {
    const VOXEL_MIN_RADIUS: f32 = 0.5;
    if trees.is_empty() {
        return None;
    }
    // Each tree's crown ellipsoid in world space, with its colour
    let ellipsoids: Vec<(Vec3, Vec3, Vec3)> = trees
        .iter()
        .map(|(t, v)| {
            let crown = crowns[*v];
            let centre = t.transform_point(crown.center);
            let radii = (crown.half_extent * t.scale).max(Vec3::splat(VOXEL_MIN_RADIUS)) * 1.05;
            (centre, radii, colours[*v])
        })
        .collect();
    let bottom = ellipsoids.iter().map(|(c, r, _)| c.y - r.y).fold(f32::MAX, f32::min);
    let top = ellipsoids.iter().map(|(c, r, _)| c.y + r.y).fold(f32::MIN, f32::max);
    // The grid reaches two voxels past the patch on every side, filled from the neighbours'
    // trees too, so that the surfaces of neighbouring patches meet; each patch emits only the
    // quads of grid edges inside its own square
    const MARGIN: usize = 2;
    let n = (size / voxel_size).ceil() as usize + 2 * MARGIN + 2;
    let ny = ((top - bottom) / voxel_size).ceil() as usize + 2;
    let origin = Vec3::new(
        min.x - (MARGIN + 1) as f32 * voxel_size,
        bottom - voxel_size,
        min.y - (MARGIN + 1) as f32 * voxel_size,
    );
    let owned = |x: usize, z: usize| {
        let p = origin.xz() + (Vec2::new(x as f32, z as f32) + 0.5) * voxel_size;
        p.cmpge(min).all() && p.cmplt(min + Vec2::splat(size)).all()
    };
    let index = |x: usize, y: usize, z: usize| (y * n + z) * n + x;
    let mut density = vec![0.0f32; n * n * ny];
    let mut colour = vec![Vec3::ZERO; n * n * ny];
    // Crowns smaller than a voxel would be missed by sampling voxel centres: each tree also
    // adds its crown's volume, as a fraction of a voxel, to the voxel holding its centre, so a
    // stand of small trees still fills a coarse grid
    let voxel_volume = voxel_size * voxel_size * voxel_size;
    for &(centre, radii, tint) in &ellipsoids {
        let cell = ((centre - origin) / voxel_size).floor();
        if cell.cmpge(Vec3::ZERO).all() {
            let (x, y, z) = (cell.x as usize, cell.y as usize, cell.z as usize);
            if x < n && y < ny && z < n {
                let volume = 4.18879 * radii.x * radii.y * radii.z;
                density[index(x, y, z)] += volume / voxel_volume;
                colour[index(x, y, z)] = tint;
            }
        }
    }
    for &(centre, radii, tint) in &ellipsoids {
        let lo = ((centre - radii - origin) / voxel_size).floor().max(Vec3::ZERO);
        let hi = ((centre + radii - origin) / voxel_size).ceil();
        for y in lo.y as usize..(hi.y as usize).min(ny) {
            for z in lo.z as usize..(hi.z as usize).min(n) {
                for x in lo.x as usize..(hi.x as usize).min(n) {
                    let p = origin + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * voxel_size;
                    let d = ((p - centre) / radii).length_squared();
                    if d < 1.0 && 1.0 - d > density[index(x, y, z)] {
                        density[index(x, y, z)] = 1.0 - d;
                        colour[index(x, y, z)] = tint;
                    }
                }
            }
        }
    }
    for d in &mut density {
        *d = d.min(1.0);
    }
    // Surface nets: one vertex per grid cell the iso-surface passes through, at the average of
    // its edge crossings, and a quad for each grid edge it crosses. Smooth, rounded crowns for
    // the same cost as cube faces.
    const ISO: f32 = 0.08;
    let value = |x: usize, y: usize, z: usize| density[index(x, y, z)];
    let corners: [UVec3; 8] = core::array::from_fn(|c| {
        UVec3::new((c & 1) as u32, ((c >> 1) & 1) as u32, ((c >> 2) & 1) as u32)
    });
    const EDGES: [(usize, usize); 12] = [
        (0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    let mut cell_vertex = vec![u32::MAX; n * n * ny];
    let (mut positions, mut normals, mut colours_out, mut indices) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for y in 0..ny - 1 {
        for z in 0..n - 1 {
            for x in 0..n - 1 {
                let v: [f32; 8] = core::array::from_fn(|c| {
                    let o = corners[c];
                    value(x + o.x as usize, y + o.y as usize, z + o.z as usize)
                });
                let inside = v.iter().filter(|&&d| d > ISO).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let mut sum = Vec3::ZERO;
                let mut crossings = 0.0;
                for (a, b) in EDGES {
                    if (v[a] > ISO) != (v[b] > ISO) {
                        let t = (ISO - v[a]) / (v[b] - v[a]);
                        sum += corners[a].as_vec3().lerp(corners[b].as_vec3(), t);
                        crossings += 1.0;
                    }
                }
                let local = sum / crossings;
                // Normal: down the density gradient across the cell
                let gradient = Vec3::new(
                    (v[1] + v[3] + v[5] + v[7]) - (v[0] + v[2] + v[4] + v[6]),
                    (v[2] + v[3] + v[6] + v[7]) - (v[0] + v[1] + v[4] + v[5]),
                    (v[4] + v[5] + v[6] + v[7]) - (v[0] + v[1] + v[2] + v[3]),
                );
                let normal = (-gradient).normalize_or(Vec3::Y);
                let height = (y as f32 + local.y) / ny as f32;
                let shade = 0.42 + 0.33 * height.powf(0.7);
                let base = colour[index(x, y, z)].max(colour[index(x, (y + 1).min(ny - 1), z)]) * shade;
                cell_vertex[index(x, y, z)] = positions.len() as u32;
                positions.push((origin + (Vec3::new(x as f32, y as f32, z as f32) + local + 0.5) * voxel_size).to_array());
                normals.push(normal.to_array());
                colours_out.push([base.x, base.y, base.z, 1.0]);
            }
        }
    }
    // A quad around every grid edge the surface crosses, from the four cells sharing it
    let vertex = |x: usize, y: usize, z: usize| cell_vertex[index(x, y, z)];
    let mut quad = |a: u32, b: u32, c: u32, d: u32, flip: bool| {
        if [a, b, c, d].contains(&u32::MAX) {
            return;
        }
        // Counter-clockwise seen from outside the canopy
        if flip {
            indices.extend_from_slice(&[a, b, c, a, c, d]);
        } else {
            indices.extend_from_slice(&[a, c, b, a, d, c]);
        }
    };
    for y in 1..ny - 1 {
        for z in 1..n - 1 {
            for x in 1..n - 1 {
                if !owned(x, z) {
                    continue;
                }
                let here = value(x, y, z) > ISO;
                if here != (value(x + 1, y, z) > ISO) && x + 1 < n {
                    quad(vertex(x, y - 1, z - 1), vertex(x, y, z - 1), vertex(x, y, z), vertex(x, y - 1, z), here);
                }
                if y + 1 < ny && here != (value(x, y + 1, z) > ISO) {
                    quad(vertex(x - 1, y, z - 1), vertex(x - 1, y, z), vertex(x, y, z), vertex(x, y, z - 1), here);
                }
                if z + 1 < n && here != (value(x, y, z + 1) > ISO) {
                    quad(vertex(x - 1, y - 1, z), vertex(x, y - 1, z), vertex(x, y, z), vertex(x - 1, y, z), here);
                }
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    // World-space UVs for the tiling canopy texture, one repeat per `CANOPY_TILE` metres
    let uvs: Vec<[f32; 2]> = positions
        .iter()
        .map(|p| [p[0] / CANOPY_TILE, p[2] / CANOPY_TILE])
        .collect();
    // Vertex colours are taken as linear by the shader
    let colours_linear: Vec<[f32; 4]> = colours_out
        .iter()
        .map(|c| Color::srgba(c[0], c[1], c[2], 1.0).to_linear().to_f32_array())
        .collect();
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours_linear)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_indices(Indices::U32(indices)),
    )
}

/// Albedo, normal and ARM (occlusion, roughness, metal) maps, for bark and for leaves.
struct SpeciesTextures {
    bark: [Handle<Image>; 3],
    leaf: [Handle<Image>; 3],
}

/// The name of a plant `docs/trade_wind/grow_trees.py` grew, from its asset path.
fn grown_name(path: &str) -> Option<&str> {
    path.strip_prefix("trade_wind/grown/")?.strip_suffix(".glb")
}

/// The part a tree's leaves are cached as: a grown plant's foliage is built in its own way (the
/// number goes up whenever that changes what it gives).
const FOLIAGE_PART: &str = "foliage13";

/// The same for its wood: the trunk, limbs and branches, and what is thinner than four centimetres.
const GROWN_BARK: &str = "wood5";
const GROWN_TWIGS: &str = "twigs1";

fn bark_part(tree: &str) -> &'static str {
    if grown_name(tree).is_some() { GROWN_BARK } else { "bark" }
}

fn leaf_part(tree: &str) -> &'static str {
    if grown_name(tree).is_some() { FOLIAGE_PART } else { "leaves" }
}

/// A grown plant's foliage, from its leaves, its crown's core and its shell.
///
/// What happens at which distance hangs on how long its leaves are: their outline is drawn in full
/// where they are some twenty pixels long or more, they lose their fold at fifteen, their last
/// corners at eight (pixels of the picture as it is shown, 1.6 to one of those it is rendered in, two
/// of error allowed: `MeshletLodSettings`). From there on they go, those left growing for them, each as
/// large on the screen as there: 48 to 170 m for the large trees. Only then the crown's closed surface
/// comes in, whole by 240 m, and the last leaves go before it by 320. (It came in as soon as the first
/// leaf went, at 35 m: from there on a crown was one smooth lump with leaves painted on it, like clay.)
fn grown_foliage(name: &str) -> MeshletMesh {
    let file = grown_file(name, "leaves");
    assert!(file.starts_with(b"TWLV"), "{name}.leaves: not a plant's leaves");
    let mut at = 4;
    let mut words = |count: usize| -> Vec<u32> {
        let part = &file[at..at + count * 4];
        at += count * 4;
        part.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect()
    };
    let vertices = |words: Vec<u32>| -> Vec<[f32; 8]> { words.chunks_exact(8).map(|v| std::array::from_fn(|k| f32::from_bits(v[k]))).collect() };
    let [count, length, patches] = words(3)[..] else { unreachable!() };
    let length = f32::from_bits(length);
    let patches = words(patches as usize);
    let mut levels: Vec<MeshletLeafLevel> = (0..words(1)[0])
        .map(|_| {
            let [points, triangles, _pieces] = words(3)[..] else { unreachable!() };
            let triangles = words(triangles as usize * 3).chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
            MeshletLeafLevel { points: points as usize, triangles, vertices: vertices(words((count * points * 8) as usize)), until: 0.0 }
        })
        .collect();
    let [core_points, core_indices] = words(2)[..] else { unreachable!() };
    let core = vertices(words(core_points as usize * 8));
    let core = plant_mesh(&core, words(core_indices as usize));
    let [shade_points, shade_indices] = words(2)[..] else { unreachable!() };
    let shade = vertices(words(shade_points as usize * 8));
    let shade = plant_mesh(&shade, words(shade_indices as usize));
    // (a frond is many blades: it keeps them longer, and is gone sooner than a leaf of its length)
    let frond = levels[0].points > 40;
    let [round, fold, corners] = if frond { [0.014 + 0.055 * length, 0.018 + 0.095 * length, 0.025 + 0.16 * length] } else { [0.012 + 0.11 * length, 0.016 + 0.16 * length, 0.025 + 0.3 * length] };
    let far = if frond { 0.12 + 0.6 * length } else { 0.115 + 0.92 * length };
    for (level, until) in levels.iter_mut().zip([round, fold, corners]) {
        level.until = until;
    }
    let shell = crown_shell(name);
    MeshletMesh::from_foliage(
        &MeshletFoliage {
            shell: &shell,
            shell_in: [far, far * 1.43],
            // (it comes in at two or three hundred metres: no finer than that takes)
            shell_error: [0.85, 3.3],
            shell_simplify: 0.2,
            core_simplify: 0.07,
            core: &core,
            core_until: 0.0,
            core_coarser: &[[0.1, 0.16], [0.28, 0.34]],
            shade: Some(&shade),
            levels: &levels,
            patches: &patches,
            thin: [corners, far * 1.96],
            keep_size: false,
        },
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    )
    .expect("a plant's foliage converts to a meshlet mesh")
}

/// A file `grow_trees.py` made for a plant.
fn grown_file(name: &str, kind: &str) -> Vec<u8> {
    let root = std::env::var("BEVY_ASSET_ROOT").or_else(|_| std::env::var("CARGO_MANIFEST_DIR")).unwrap_or_else(|_| ".".into());
    let path = PathBuf::from(root).join(format!("assets/trade_wind/grown/{name}.{kind}"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run docs/trade_wind/grow_trees.py)", path.display()))
}

/// A mesh from points with their normals and texture coordinates.
fn plant_mesh(vertices: &[[f32; 8]], indices: Vec<u32>) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices.iter().map(|v| [v[0], v[1], v[2]]).collect::<Vec<_>>())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vertices.iter().map(|v| [v[3], v[4], v[5]]).collect::<Vec<_>>())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vertices.iter().map(|v| [v[6], v[7]]).collect::<Vec<_>>())
        .with_inserted_indices(Indices::U32(indices))
}

/// The closed surface of a grown plant's crown (`grow_trees.py` describes the file).
fn crown_shell(name: &str) -> Mesh {
    let bytes = grown_file(name, "shell");
    assert!(bytes.starts_with(b"TWSH"), "{name}.shell: not a crown's shell");
    let word = |i: usize| <[u8; 4]>::try_from(&bytes[i * 4..i * 4 + 4]).unwrap();
    let (vertices, indices) = (u32::from_le_bytes(word(1)) as usize, u32::from_le_bytes(word(2)) as usize);
    let points: Vec<[f32; 8]> = (0..vertices).map(|v| std::array::from_fn(|k| f32::from_le_bytes(word(3 + v * 8 + k)))).collect();
    plant_mesh(&points, (0..indices).map(|i| u32::from_le_bytes(word(3 + vertices * 8 + i))).collect())
}

/// The species of a tree of the island's kit, from its asset path: the file's name without its
/// variant's letter (`docs/trade_wind/tree_kit.py`).
fn kit_species(path: &str) -> Option<&str> {
    let file = path.strip_prefix("trade_wind/kit/")?.strip_suffix(".glb")?;
    Some(file.rsplit_once('_')?.0)
}

/// The PBR maps of a tree species, by the words in its asset path: CC0 bark scans from Poly
/// Haven and leaf atlases from `docs/trade_wind/leaf_atlas.py`, in `trade_wind/pbr/textures`.
fn species_textures(species: &str, images: &mut Assets<Image>) -> Option<SpeciesTextures> {
    // The island's kit: the leaf atlases `tree_kit.py` makes, the bark of the source trees
    if let Some(name) = kit_species(species) {
        let mut load = |path: String, srgb: bool| images.add(texture_with_mips(&path, srgb));
        return Some(SpeciesTextures {
            bark: [("diff", true), ("nor_gl", false), ("arm", false)]
                .map(|(map, srgb)| load(format!("trade_wind/pbr/textures/{name}_bark_{map}_1k.png"), srgb)),
            leaf: [("albedo", true), ("normal", false), ("arm", false)]
                .map(|(map, srgb)| load(format!("trade_wind/kit/textures/{name}_leaf_{map}.png"), srgb)),
        });
    }
    let (bark, leaf) = [
        ("oak", "jolcham_oak_bark_01", "oak_leaf"),
        ("beech", "japanese_sycamore", "beech_leaf"),
        ("maple", "trident_maple_bark", "maple_leaf"),
        ("aspen", "bark_willow", "aspen_leaf"),
        ("island_01", "Tree_Island_01_bark", "Tree_Island_01_leaf"),
        ("island_02", "Tree_Island_02_bark", "Tree_Island_02_leaf"),
        ("island_03", "Tree_Island_03_bark", "Tree_Island_03_leaf"),
        ("jacaranda", "Tree_Jacaranda_bark", "Tree_Jacaranda_leaf"),
        ("small_02", "Tree_Small_02_bark", "Tree_Small_02_leaf"),
    ]
    .into_iter()
    .find(|(word, ..)| species.contains(word) && species.contains("/pbr/"))
    .map(|(_, bark, leaf)| (bark, leaf))?;
    let mut load = |name: String, srgb: bool| {
        images.add(texture_with_mips(&format!("trade_wind/pbr/textures/{name}.png"), srgb))
    };
    Some(SpeciesTextures {
        bark: [
            load(format!("{bark}_diff_1k"), true),
            load(format!("{bark}_nor_gl_1k"), false),
            load(format!("{bark}_arm_1k"), false),
        ],
        leaf: [
            load(format!("{leaf}_albedo"), true),
            load(format!("{leaf}_normal"), false),
            load(format!("{leaf}_arm"), false),
        ],
    })
}

/// Loads a PNG from the assets folder with a full mip chain (box filtered) and a repeating,
/// trilinear, anisotropic sampler, so textures stay calm in the distance.
fn texture_with_mips(path: &str, srgb: bool) -> Image {
    let root = std::env::var("BEVY_ASSET_ROOT")
        .or_else(|_| std::env::var("CARGO_MANIFEST_DIR"))
        .unwrap_or_else(|_| ".".into());
    let file = PathBuf::from(root).join("assets").join(path);
    let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let mut image = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        srgb,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    image.convert(if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    })
    .map(|converted| image = converted);
    let (mut width, mut height) = (image.width() as usize, image.height() as usize);
    let mut level = image.data.clone().expect("image data");
    let mut data = level.clone();
    let mut mips = 1;
    while width > 1 || height > 1 {
        let (w, h) = ((width / 2).max(1), (height / 2).max(1));
        let mut next = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| {
                        let (sx, sy) = ((x * 2 + dx).min(width - 1), (y * 2 + dy).min(height - 1));
                        level[(sy * width + sx) * 4 + c] as u32
                    };
                    next[(y * w + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                }
            }
        }
        data.extend_from_slice(&next);
        level = next;
        (width, height) = (w, h);
        mips += 1;
    }
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: env_or("ANISO", 16),
        ..default()
    });
    image
}

/// Textures of one size as the layers of one array, each with its mipmaps (see
/// [`texture_with_mips`]), with its sampler.
fn texture_array_with_mips(paths: &[String], srgb: bool) -> Image {
    let layers: Vec<Image> = paths.iter().map(|p| texture_with_mips(p, srgb)).collect();
    let mut image = layers[0].clone();
    let mut data = Vec::new();
    for layer in &layers {
        assert_eq!(layer.size(), layers[0].size(), "{paths:?}: the layers' sizes differ");
        data.extend_from_slice(layer.data.as_ref().expect("image data"));
    }
    image.data = Some(data);
    image.texture_descriptor.size.depth_or_array_layers = layers.len() as u32;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image
}

fn plant_forest(
    commands: &mut Commands,
    config: &Config,
    tree: &TreeMeshes,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    meshlets: &mut Assets<MeshletMesh>,
) {
    // The average sRGB colour of each variant's foliage, for the voxel canopy proxies
    let leaf_colours: Vec<Vec3> = config
        .tree_paths
        .iter()
        .map(|path| {
            let species = path.to_lowercase();
            if species.contains("oak") {
                Vec3::new(0.17, 0.27, 0.07)
            } else if species.contains("/pbr/") {
                Vec3::new(0.25, 0.38, 0.11)
            } else if config.look {
                Vec3::new(0.10, 0.28, 0.04)
            } else {
                Vec3::new(0.13, 0.33, 0.08)
            }
        })
        .collect();
    // Bark and leaf materials per variant, tinted by species and a little per variant
    let mut kit_materials: HashMap<String, (Handle<StandardMaterial>, Handle<StandardMaterial>)> = HashMap::default();
    let variant_materials: Vec<(Handle<StandardMaterial>, Handle<StandardMaterial>)> = config
        .tree_paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            // The grown trees: one pair of materials for all of them (each material is a
            // full-screen pass of the meshlets'): their leaves share an atlas
            if grown_name(path).is_some() {
                if let Some(pair) = kit_materials.get("grown") {
                    return pair.clone();
                }
                let mut load = |path: String, srgb: bool| images.add(texture_with_mips(&path, srgb));
                let bark = ["diff", "nor_gl", "arm"].map(|map| load(format!("trade_wind/pbr/textures/Tree_Island_01_bark_{map}_1k.png"), map == "diff"));
                let leaf = ["albedo", "normal", "arm"].map(|map| load(format!("trade_wind/grown/atlas_{map}.png"), map == "albedo"));
                let bark = materials.add(StandardMaterial {
                    base_color_texture: Some(bark[0].clone()),
                    normal_map_texture: Some(bark[1].clone()),
                    metallic_roughness_texture: Some(bark[2].clone()),
                    occlusion_texture: Some(bark[2].clone()),
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    ..default()
                });
                let leaf = materials.add(StandardMaterial {
                    base_color_texture: Some(leaf[0].clone()),
                    normal_map_texture: Some(leaf[1].clone()),
                    metallic_roughness_texture: Some(leaf[2].clone()),
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    reflectance: 0.3,
                    diffuse_transmission: 0.25,
                    ..default()
                });
                kit_materials.insert("grown".to_string(), (bark.clone(), leaf.clone()));
                return (bark, leaf);
            }
            // The island's kit: one pair of materials for a species' variants (each material is
            // a full-screen pass of the meshlets'), its leaves' green already in their atlas
            if let Some(name) = kit_species(path) {
                if let Some(pair) = kit_materials.get(name) {
                    return pair.clone();
                }
                let set = species_textures(path, images).expect("the kit's textures");
                let bark = materials.add(StandardMaterial {
                    base_color_texture: Some(set.bark[0].clone()),
                    normal_map_texture: Some(set.bark[1].clone()),
                    metallic_roughness_texture: Some(set.bark[2].clone()),
                    occlusion_texture: Some(set.bark[2].clone()),
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    ..default()
                });
                let leaf = materials.add(StandardMaterial {
                    base_color_texture: Some(set.leaf[0].clone()),
                    normal_map_texture: Some(set.leaf[1].clone()),
                    metallic_roughness_texture: Some(set.leaf[2].clone()),
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    reflectance: 0.25,
                    diffuse_transmission: if config.look { 0.2 } else { 0.0 },
                    ..default()
                });
                kit_materials.insert(name.to_string(), (bark.clone(), leaf.clone()));
                return (bark, leaf);
            }
            let species = path.to_lowercase();
            let (leaf, bark) = if species.contains("oak") {
                ((0.15, 0.31, 0.06), (0.20, 0.17, 0.13))
            } else if species.contains("beech") {
                ((0.13, 0.31, 0.05), (0.30, 0.28, 0.24))
            } else if species.contains("maple") {
                ((0.17, 0.35, 0.06), (0.25, 0.20, 0.15))
            } else if species.contains("aspen") {
                ((0.12, 0.29, 0.07), (0.38, 0.38, 0.32))
            } else if config.look {
                ((0.10, 0.28, 0.04), (0.23, 0.17, 0.12))
            } else {
                ((0.13, 0.33, 0.08), (0.23, 0.17, 0.12))
            };
            let tint = 0.9 + hash(index as u32 * 31 + 7) * 0.2;
            // Full PBR maps where the species has them (the `valley` trees)
            if let Some(set) = species_textures(&species, images) {
                let bark = materials.add(StandardMaterial {
                    base_color_texture: Some(set.bark[0].clone()),
                    normal_map_texture: Some(set.bark[1].clone()),
                    metallic_roughness_texture: Some(set.bark[2].clone()),
                    occlusion_texture: Some(set.bark[2].clone()),
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    ..default()
                });
                let leaf = materials.add(StandardMaterial {
                    // The island's rainforest is a lusher, yellower green than the oak leaves
                    base_color: if species.contains("island") {
                        // (the island trees' photographed leaves are already a tropical green,
                        // a little darker for the rainforest's shade)
                        Color::srgb(0.72 * tint, 0.8 * tint, 0.66)
                    } else if config.tahiti.is_some() {
                        // (darker and less saturated: the photographs' rainforest is a deep green,
                        // the texture's oak leaves read flashy under the tropical sun)
                        Color::srgb(0.6 * tint, 0.72 * tint, 0.42)
                    } else {
                        Color::srgb(tint, tint, 1.0)
                    },
                    base_color_texture: Some(set.leaf[0].clone()),
                    normal_map_texture: Some(set.leaf[1].clone()),
                    metallic_roughness_texture: Some(set.leaf[2].clone()),
                    perceptual_roughness: 1.0,
                    metallic: 1.0,
                    reflectance: 0.25,
                    diffuse_transmission: if config.look { 0.2 } else { 0.0 },
                    ..default()
                });
                return (bark, leaf);
            }
            let bark = materials.add(StandardMaterial {
                base_color: Color::srgb(bark.0, bark.1, bark.2),
                perceptual_roughness: 0.95,
                ..default()
            });
            let leaf = materials.add(StandardMaterial {
                base_color: Color::srgb(leaf.0 * tint, leaf.1 * tint, leaf.2),
                perceptual_roughness: 0.85,
                reflectance: 0.25,
                diffuse_transmission: if config.look { 0.35 } else { 0.0 },
                ..default()
            });
            (bark, leaf)
        })
        .collect();

    // The island streams its own trees around the camera
    if config.tahiti.is_some() {
        let mut kinds: Vec<tahiti::TreeKind> = tree
            .variants
            .iter()
            .zip(&variant_materials)
            .enumerate()
            .map(|(index, ((bark, leaves), (bark_material, leaf_material)))| tahiti::TreeKind {
                bark: bark.clone(),
                twigs: tree.twigs.get(index).cloned().flatten(),
                leaves: leaves.clone(),
                bark_material: bark_material.clone(),
                leaf_material: leaf_material.clone(),
                crown: tahiti::crown_of(&format!(
                    "{}/assets/{}",
                    std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into()),
                    config.tree_paths.get(index).map(String::as_str).unwrap_or("")
                )),
                // Canopy trees, then the understory of saplings
                scale: if index < config.canopy_variants {
                    (0.9 * config.tree_scale, 1.4 * config.tree_scale)
                } else {
                    (1.4 * config.tree_scale, 2.6 * config.tree_scale)
                },
                // (the island trees are broad already)
                widen: if index < config.canopy_variants { (1.0, 1.3) } else { (1.2, 1.5) },
                // (below 1: the understory)
                weight: if index < config.canopy_variants {
                    match config.tree_paths.get(index).and_then(|path| kit_species(path)) {
                        Some("Tree_Island_01") => 1.7,
                        Some("Tree_Island_02") => 1.4,
                        Some("Tree_Island_03") => 1.3,
                        _ => 1.0,
                    }
                } else {
                    0.35
                },
                palm: false,
                grown: config.tree_paths.get(index).and_then(|path| grown_name(path)).and_then(tahiti::Grown::named),
            })
            .collect();
        // A species' variants share their materials, and so one crown to shade by: their mean
        let species: Vec<Option<&str>> = config.tree_paths.iter().map(|path| kit_species(path)).collect();
        let mut shared = kinds.iter().map(|kind| kind.crown).collect::<Vec<_>>();
        for (index, name) in species.iter().enumerate().take(kinds.len()) {
            if name.is_some() {
                let same: Vec<Vec4> = (0..kinds.len()).filter(|&k| species[k] == *name).map(|k| kinds[k].crown).collect();
                shared[index] = same.iter().sum::<Vec4>() / same.len() as f32;
            }
        }
        for (kind, crown) in kinds.iter_mut().zip(shared) {
            kind.crown = crown;
        }
        // (a photographed coconut trunk: Poly Haven's CC0 `palm_tree_bark`)
        let mut bark = |map: &str, srgb: bool| images.add(texture_with_mips(&format!("trade_wind/pbr/textures/palm_tree_bark_{map}_1k.png"), srgb));
        let bark_arm = bark("arm", false);
        let trunk_material = materials.add(StandardMaterial {
            // (a coconut trunk is grey: the photograph's is a warmer brown)
            base_color: Color::srgb(0.66, 0.67, 0.68),
            base_color_texture: Some(bark("diff", true)),
            normal_map_texture: Some(bark("nor_gl", false)),
            metallic_roughness_texture: Some(bark_arm.clone()),
            occlusion_texture: Some(bark_arm),
            perceptual_roughness: 1.0,
            metallic: 1.0,
            ..default()
        });
        let frond_material = materials.add(StandardMaterial {
            // (tones per leaflet and dry tips from the texture)
            base_color: Color::WHITE,
            base_color_texture: Some(images.add(palms::texture())),
            // (as the forest's leaves: glossier, the fronds mirrored the sky and read grey-blue
            // beside it)
            perceptual_roughness: 0.7,
            reflectance: 0.25,
            diffuse_transmission: 0.2,
            ..default()
        });
        for seed in 0..palms::PALMS {
            let trunk = MeshletMesh::from_mesh(&palms::trunk(seed), MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR)
                .expect("a palm's trunk converts to a meshlet mesh");
            kinds.push(tahiti::TreeKind {
                bark: meshlets.add(trunk),
                twigs: None,
                leaves: meshlets.add(palms::foliage(seed)),
                bark_material: trunk_material.clone(),
                leaf_material: frond_material.clone(),
                crown: palms::crown(seed),
                scale: (0.85, 1.15),
                widen: (1.0, 1.0),
                weight: 1.0,
                palm: true,
                grown: None,
            });
        }
        commands.insert_resource(tahiti::Forest::new(kinds));
        return;
    }

    let half = config.half_extent();
    let canopy = config.canopy_variants.min(tree.variants.len()).max(1);
    let shrubs = tree.variants.len() - canopy;
    // (x, z, variant, scale)
    let mut plants: Vec<(f32, f32, usize, f32)> = Vec::new();
    let (min, _, side, count) = config.planting_grid(config.spacing);
    for i in 0..count {
        let seed = i as u32 * 4 + 17;
        let (col, row) = ((i % side) as f32, (i / side) as f32);
        let jitter = Vec2::new(hash(seed), hash(seed + 1)) - 0.5;
        let (x, z) = (
            (col + 0.5 + jitter.x * 0.8) * config.spacing + min.x,
            (row + 0.5 + jitter.y * 0.8) * config.spacing + min.y,
        );
        if hash(seed + 5) >= config.forest_cover(x, z) || config.valley_interior(x, z) > 0.5 {
            continue;
        }
        let variant = (hash(seed + 6) * canopy as f32) as usize % canopy;
        // In the valley, trees near the edge are younger and smaller, so the crowns step down
        // to the meadow instead of standing as one wall of trunks
        let size = if config.valley {
            let edge = 1.0 - config.valley_interior(x, z);
            let young = (edge * (1.0 - config.forest_cover(x, z) * 0.6)).clamp(0.0, 1.0);
            (0.75 + hash(seed + 3) * 0.55) * (1.0 - 0.45 * young * hash(seed + 7))
        } else {
            0.7 + hash(seed + 3) * 0.6
        };
        plants.push((x, z, variant, size * config.tree_scale));
    }
    // Shrubs: thick along forest edges, in a few clumps out in the meadow
    if shrubs > 0 {
        let step = config.spacing * if config.valley { 0.45 } else { 0.6 };
        let (min, _, side, count) = config.planting_grid(step);
        for i in 0..count {
            let seed = i as u32 * 4 + 90_001;
            let (col, row) = ((i % side) as f32, (i / side) as f32);
            let jitter = Vec2::new(hash(seed), hash(seed + 1)) - 0.5;
            let (x, z) = (
                (col + 0.5 + jitter.x * 0.9) * step + min.x,
                (row + 0.5 + jitter.y * 0.9) * step + min.y,
            );
            let cover = config.forest_cover(x, z);
            let chance = if cover > 0.04 && cover < 0.8 {
                if config.valley { 1.0 } else { 0.75 }
            } else if cover <= 0.04 {
                // Clumps: a slow field decides where, most of the meadow stays open
                let clump = (x / 23.0 + 1.3).sin() * (z / 19.0 + 0.4).cos();
                // Never right in front of the `valley` camera
                let clear = !config.valley || Vec2::new(x, z).length() > 40.0;
                if clump > 0.93 && clear { 0.5 } else { 0.0 }
            } else {
                0.0
            };
            if hash(seed + 5) >= chance {
                continue;
            }
            let variant = canopy + (hash(seed + 6) * shrubs as f32) as usize % shrubs;
            // The valley's saplings grow into a bushy wall along the forest edge
            let size = if config.valley { 1.5 + hash(seed + 3) * 1.3 } else { 0.9 + hash(seed + 3) * 0.9 };
            plants.push((x, z, variant, size * config.tree_scale));
        }
    }

    let mut cells: HashMap<(i32, i32, usize), Vec<Transform>> = HashMap::default();
    let planted = plants.len();
    for (index, &(x, z, variant, scale)) in plants.iter().enumerate() {
        let seed = index as u32 * 3 + 5;
        // Sunk a little so roots stay in the ground on slopes
        // Canopy trees a little wider than tall-grown forest oaks
        // Kept round: stretching a crown sideways spreads its leaves apart (and costs a third
        // more raster work in the valley)
        let spread = 1.0;
        let transform = Transform::from_xyz(x, config.ground_height(x, z) - 0.3, z)
            .with_rotation(Quat::from_rotation_y(hash(seed) * TAU))
            .with_scale(Vec3::new(scale * spread, scale, scale * spread));
        let (bark, leaf) = &tree.variants[variant];
        let (bark_material, leaf_material) = &variant_materials[variant];

        if config.cell > 0.0 {
            let key = (
                (transform.translation.x / config.cell).floor() as i32,
                (transform.translation.z / config.cell).floor() as i32,
                variant,
            );
            cells.entry(key).or_default().push(transform);
            continue;
        }

        commands.spawn((
            MeshletMesh3d(bark.clone()),
            MeshMaterial3d(bark_material.clone()),
            MeshletWindSway(TREE_SWAY),
            transform,
        ));
        if !config.leaves {
            continue;
        }
        let mut leaves = commands.spawn((
            MeshletMesh3d(leaf.clone()),
            MeshMaterial3d(leaf_material.clone()),
            MeshletWindSway(TREE_SWAY),
            transform,
        ));
        if !config.back_faces {
            leaves.insert(MeshletTwoSided);
        }
    }

    let cell_count = cells.len();
    // Per cell position: its meshlet entities, and its trees for the canopy proxy
    let mut patches: HashMap<(i32, i32), (Vec<Entity>, Vec<(Transform, usize)>)> =
        HashMap::default();
    // With proxies, cells start hidden and `update_hlod` shows the near ones: otherwise the
    // first frame would extract every instance (gigabytes at 10 million trees) and the instance
    // buffers would stay that large
    let start_hidden = config.hlod > 0.0 && config.cell > 0.0;
    let initial = if start_hidden { Visibility::Hidden } else { Visibility::Inherited };
    for ((cx, cz, variant), instances) in cells {
        let patch = patches.entry((cx, cz)).or_default();
        if config.hlod > 0.0 {
            patch.1.extend(instances.iter().map(|t| (*t, variant)));
        }
        let cell = MeshletCell::new(instances);
        let (bark, leaf) = &tree.variants[variant];
        let (bark_material, leaf_material) = &variant_materials[variant];
        patch.0.push(
            commands
                .spawn((
                    MeshletMesh3d(bark.clone()),
                    MeshMaterial3d(bark_material.clone()),
                    MeshletWindSway(TREE_SWAY),
                    cell.clone(),
                    initial,
                ))
                .id(),
        );
        if !config.leaves {
            continue;
        }
        let mut leaves = commands.spawn((
            MeshletMesh3d(leaf.clone()),
            MeshMaterial3d(leaf_material.clone()),
            MeshletWindSway(TREE_SWAY),
            cell,
            initial,
        ));
        if !config.back_faces {
            leaves.insert(MeshletTwoSided);
        }
        patch.0.push(leaves.id());
    }

    // Forest-patch proxies (HLOD): one voxel canopy mesh per cell, drawn instead of its
    // instances past `HLOD` metres
    if config.hlod > 0.0 && config.cell > 0.0 {
        let started = Instant::now();
        let proxy_material = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(images.add(canopy_texture())),
            perceptual_roughness: 0.85,
            reflectance: 0.25,
            ..default()
        });
        let mut blocks: HashMap<(i32, i32), (Vec<HlodCell>, Vec<(Transform, usize)>)> =
            HashMap::default();
        let mut triangles = 0;
        let mut proxies = 0;
        let mut spawn_proxy = |mesh: Mesh, commands: &mut Commands| {
            triangles += mesh.indices().map_or(0, |i| i.len() / 3);
            proxies += 1;
            commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(proxy_material.clone()),
                    NotShadowCaster,
                    Visibility::Hidden,
                ))
                .id()
        };
        // Trees of each patch, to fill proxies' margins from the neighbours
        let trees_at: HashMap<(i32, i32), Vec<(Transform, usize)>> =
            patches.iter().map(|(k, (_, t))| (*k, t.clone())).collect();
        let gather = |x0: i32, z0: i32, x1: i32, z1: i32| {
            let mut out = Vec::new();
            for cz in z0..=z1 {
                for cx in x0..=x1 {
                    if let Some(t) = trees_at.get(&(cx, cz)) {
                        out.extend_from_slice(t);
                    }
                }
            }
            out
        };
        for ((cx, cz), (entities, trees)) in patches {
            let min = Vec2::new(cx as f32, cz as f32) * config.cell;
            let around = gather(cx - 1, cz - 1, cx + 1, cz + 1);
            let proxy = forest_patch_proxy(&tree.crowns, &leaf_colours, &around, min, config.cell, 4.0)
                .map(|mesh| spawn_proxy(mesh, commands));
            let block = blocks
                .entry((cx.div_euclid(HLOD_BLOCK), cz.div_euclid(HLOD_BLOCK)))
                .or_default();
            block.0.push(HlodCell {
                centre: min + Vec2::splat(config.cell * 0.5),
                entities,
                proxy,
                // Nothing shown yet: `update_hlod` decides on its first run
                state: u8::MAX,
            });
            block.1.extend(trees);
        }
        let mut hlod = HlodCells::default();
        let block_size = config.cell * HLOD_BLOCK as f32;
        for ((bx, bz), (cells, trees)) in blocks {
            let min = Vec2::new(bx as f32, bz as f32) * block_size;
            let _ = &trees;
            let around = gather(
                bx * HLOD_BLOCK - 1,
                bz * HLOD_BLOCK - 1,
                bx * HLOD_BLOCK + HLOD_BLOCK,
                bz * HLOD_BLOCK + HLOD_BLOCK,
            );
            let proxy = forest_patch_proxy(&tree.crowns, &leaf_colours, &around, min, block_size, 12.0)
                .map(|mesh| spawn_proxy(mesh, commands));
            hlod.0.push(HlodBlock {
                centre: min + Vec2::splat(block_size * 0.5),
                proxy,
                cells,
                far: false,
            });
        }
        info!(
            "Built {} forest-patch proxies ({} triangles) in {:.1} s.",
            proxies,
            triangles,
            started.elapsed().as_secs_f32()
        );
        commands.insert_resource(hlod);
    }

    let parts = if config.leaves { 2 } else { 1 };
    info!(
        "Planted {} trees and shrubs ({} meshlet instances, {}) over {:.0} m x {:.0} m.",
        planted,
        planted * parts,
        if cell_count > 0 {
            format!("{} cells of {} m", cell_count * parts, config.cell)
        } else {
            "one entity each".to_string()
        },
        half * 2.0,
        half * 2.0
    );
}

/// Steps through [`STAGES`]: applies each stage's settings, measures it, and prints the table
/// at the end. With `FLY` it only plants the forest and applies the settings from the
/// environment.
fn run_sweep(
    mut commands: Commands,
    config: Res<Config>,
    phase: Option<Res<Phase>>,
    tree: Option<Res<TreeMeshes>>,
    time: Res<Time<Real>>,
    mut sweep: ResMut<Sweep>,
    mut lod_settings: ResMut<MeshletLodSettings>,
    mut lights: Query<&mut DirectionalLight>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut meshlets: ResMut<Assets<MeshletMesh>>,
    mut exit: MessageWriter<AppExit>,
    upscaled: Option<Res<metalfx::MetalFxImages>>,
    mut strip: Local<usize>,
) {
    let (Some(Phase::Ready), Some(tree)) = (phase.as_deref(), tree) else {
        return;
    };
    // `STILL_IMAGE=1`: the still is the picture the window would show, upscaled and sharpened, but
    // drawn into an image (the window is black while the screen is locked or it is covered). It
    // has no interface on it.
    let still = || match upscaled.as_ref().filter(|_| env_or("STILL_IMAGE", 0u8) != 0) {
        // (2: the image before the upscale)
        Some(images) => Screenshot::image(images.shown.as_ref().unwrap_or(&images.input).clone()),
        None => Screenshot::primary_window(),
    };

    if config.fly {
        if !sweep.planted {
            sweep.planted = true;
            sweep.stage_started = Some(Instant::now());
            plant_forest(&mut commands, &config, &tree, &mut materials, &mut images, &mut meshes, &mut meshlets);
            // The valley's budget (720p under 33 ms) takes 2 px of error and coarse shadows
            // (the island 3 px: the same look, its forest seen from the air rasterised in about
            // half the time)
            // (2 with the temporal upscaler, which shows twice the detail that is rendered: at 3,
            // leaves 6 pixels across on the screen stood in the crowns as shards)
            let (pixel, shadow) = if config.tahiti.is_some() {
                (if config.upscale_to.is_some() && env_or("AA", "metalfx".to_string()) == "metalfx" { 2.0 } else { 3.0 }, 10.0)
            } else if config.valley {
                (2.0, 6.0)
            } else {
                (1.0, 2.0)
            };
            *lod_settings = lod(
                env_or("PIXEL_ERROR", pixel),
                env_or("PIXEL_ERROR", pixel),
                env_or("SHADOW_ERROR", shadow),
            );
            // The island's trees cast shadows only from where a 34 m tree's shadow can reach what the
            // shadow maps cover, under the sun as it stands (`SHADOW_CASTERS`, that height; 0 = all of
            // them): under a low sun each cascade drew a column of forest kilometres long towards
            // it, 14 ms for one cascade in low flight at sunset, 25 at dawn under the mountain
            if config.tahiti.is_some() {
                lod_settings.shadow_caster_height = env_or("SHADOW_CASTERS", 34.0);
                // (the far cascades are kept for hundreds of frames: `HeldShadowCascades`)
                lod_settings.shadow_camera_cascades = env_or("SHADOW_CAMERA_CASCADES", if config.cascades == 4 { 2 } else { config.cascades });
            }

            for mut light in &mut lights {
                light.shadow_maps_enabled = env_or("SHADOWS", 1u8) != 0;
            }
        }
        // With a screenshot path: save one still from the starting viewpoint, then quit
        // (`FILM` keeps every frame of a flight instead: `film.rs`)
        if let (Some(path), Some(started)) = (config.screenshot.as_ref().filter(|_| !film::on()), sweep.stage_started) {
            let elapsed = started.elapsed().as_secs_f32();
            // `FRAME_LOG=1`: the mean and the longest frame of every second, from the start
            static FRAME_LOG: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| env_or("FRAME_LOG", 0u8) != 0);
            if *FRAME_LOG {
                static SECOND: std::sync::Mutex<(f32, f32, u32, f32)> = std::sync::Mutex::new((0.0, 0.0, 0, 0.0));
                if let Ok(mut s) = SECOND.lock() {
                    let ms = time.delta_secs() * 1000.0;
                    (s.1, s.2, s.3) = (s.1 + ms, s.2 + 1, s.3.max(ms));
                    if elapsed - s.0 >= 1.0 {
                        info!("FRAME_LOG: {elapsed:.0} s: {} frames, {:.1} ms, longest {:.0}", s.2, s.1 / s.2 as f32, s.3);
                        *s = (elapsed, 0.0, 0, 0.0);
                    }
                }
            }
            // (from when a flight that was asked for is well on its way)
            static BEGUN: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
            let begun = {
                let mut begun = BEGUN.lock().unwrap();
                if begun.is_none() && elapsed > config.warmup_secs && film::flight_settled() {
                    *begun = Some(elapsed);
                }
                begun.unwrap_or(f32::INFINITY)
            };
            if elapsed >= begun && sweep.frame_ms.is_empty() {
                sweep.frame_ms.push(0.0);
                commands
                    .spawn(still())
                    .observe(save_to_disk(path.clone()));
            } else if elapsed >= begun {
                // Frame times after the still, reported on exit
                sweep.frame_ms.push(time.delta_secs() * 1000.0);
                // `FRAMES=N`: also save the N frames after the still, as <path>_<k>.png, to
                // catch flicker
                let extra = sweep.frame_ms.len() - 1;
                if extra <= env_or("FRAMES", 0usize) {
                    let numbered = path.replace(".png", &format!("_{extra:03}.png"));
                    if std::env::var("STREAM_LOG").is_ok() {
                        info!("STREAM_LOG: still {extra:03}");
                    }
                    commands
                        .spawn(still())
                        .observe(save_to_disk(numbered));
                }
            }
            // `STILLS=n,seconds`: n more stills, one every so many seconds, as <path>_s<k>.png
            // (a strip of film, to look at what moves)
            let strip_text = env_or("STILLS", String::new());
            let mut strip_parts = strip_text.split(',').filter_map(|v| v.trim().parse::<f32>().ok());
            let (strip_count, strip_gap) = (strip_parts.next().unwrap_or(0.0) as usize, strip_parts.next().unwrap_or(1.0));
            if *strip < strip_count && elapsed > begun + strip_gap * (*strip + 1) as f32 {
                *strip += 1;
                commands.spawn(still()).observe(save_to_disk(path.replace(".png", &format!("_s{}.png", *strip))));
            }
            if elapsed > begun + config.settle_secs.max(strip_count as f32 * strip_gap + 1.0) {
                let times = &sweep.frame_ms[1..];
                if !times.is_empty() {
                    let mean = times.iter().sum::<f32>() / times.len() as f32;
                    let worst = times.iter().copied().fold(0.0, f32::max);
                    let mut sorted = times.to_vec();
                    sorted.sort_unstable_by(f32::total_cmp);
                    let at = |share: f32| sorted[((sorted.len() - 1) as f32 * share) as usize];
                    // `FRAME_TIMES=1`: each of the last sixty, to see which frames are the long ones
                    if env_or("FRAME_TIMES", 0u8) != 0 {
                        info!("Frames: {}", times.iter().rev().take(60).rev().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" "));
                    }
                    info!(
                        "Still: {mean:.1} ms per frame on average, median {:.1}, 95 % under {:.1}, worst {worst:.1} ms.",
                        at(0.5),
                        at(0.95)
                    );
                }
                exit.write(AppExit::Success);
            }
        }
        return;
    }

    let Some(stage) = STAGES.get(sweep.stage) else {
        return;
    };

    // Skip stages left out of `STAGES`
    if sweep.stage_started.is_none()
        && sweep.stage > 0
        && config
            .stages
            .as_ref()
            .is_some_and(|stages| !stages.contains(&sweep.stage))
    {
        sweep.results.push((f32::NAN, f32::NAN));
        sweep.stage += 1;
        if sweep.stage == STAGES.len() {
            print_results(&config, &sweep);
            exit.write(AppExit::Success);
        }
        return;
    }

    // Entering a stage
    let Some(stage_started) = sweep.stage_started else {
        *lod_settings = stage.lod;
        for mut light in &mut lights {
            light.shadow_maps_enabled = stage.shadows;
        }
        if stage.trees && !sweep.planted {
            sweep.planted = true;
            sweep.first_tree_stage = sweep.stage;
            plant_forest(&mut commands, &config, &tree, &mut materials, &mut images, &mut meshes, &mut meshlets);
        }
        sweep.stage_started = Some(Instant::now());
        sweep.frame_ms.clear();
        info!("Stage {}: {}", sweep.stage, stage.name);
        return;
    };

    // The first stage compiles the ordinary pipelines, the second the meshlet ones
    let settle = if sweep.stage == 0 || sweep.stage == sweep.first_tree_stage {
        config.warmup_secs
    } else {
        config.settle_secs
    };
    let elapsed = stage_started.elapsed().as_secs_f32();
    if elapsed < settle {
        return;
    }
    if sweep.frame_ms.is_empty()
        && let Some(prefix) = &config.screenshot
    {
        commands
            .spawn(still())
            .observe(save_to_disk(format!("{prefix}_{}.png", sweep.stage)));
    }
    sweep.frame_ms.push(time.delta_secs() * 1000.0);
    if elapsed < settle + config.stage_secs {
        return;
    }

    // Leaving a stage
    let mut sorted = std::mem::take(&mut sweep.frame_ms);
    sorted.sort_by(f32::total_cmp);
    let mean = sorted.iter().sum::<f32>() / sorted.len() as f32;
    let p95 = sorted[((sorted.len() - 1) as f32 * 0.95) as usize];
    sweep.results.push((mean, p95));
    sweep.stage += 1;
    sweep.stage_started = None;
    if sweep.stage < STAGES.len() {
        return;
    }

    print_results(&config, &sweep);
    exit.write(AppExit::Success);
}

/// Prints the table of [`STAGES`] results.
fn print_results(config: &Config, sweep: &Sweep) {
    let empty = sweep.results[0].0;
    println!("\n===== meshlet_forest bench =====");
    println!(
        "{} trees, {} m spacing, {}, {}, camera at {} m, {}x{}, leaves {}",
        config.trees,
        config.spacing,
        match (config.has_terrain(), config.terrain_clusters) {
            _ if config.grass > 0.0 => format!(
                "{} blades/m2 grass to {} m, {} m hills{}",
                config.grass,
                config.grass_radius,
                config.hills,
                if config.terrain_clusters {
                    " as clusters"
                } else {
                    ""
                }
            ),
            (false, _) => "flat ground".to_string(),
            (true, true) => format!("{} m hills as clusters", config.hills),
            (true, false) => format!("{} m hills as a mesh", config.hills),
        },
        if config.cell > 0.0 {
            format!(
                "{} m cells, {} streamed per frame",
                config.cell, config.churn
            )
        } else {
            "one entity per tree".to_string()
        },
        config.altitude,
        (config.height as f32 * config.aspect) as u32,
        config.height,
        match (config.leaves, config.back_faces) {
            (false, _) => "off",
            (true, false) => "two-sided",
            (true, true) => "with baked back faces",
        }
    );
    println!(
        "{:<34} {:>9} {:>7} {:>10} {:>8}",
        "stage", "frame ms", "fps", "forest ms", "p95 ms"
    );
    for (stage, (mean, p95)) in STAGES.iter().zip(&sweep.results) {
        if mean.is_nan() {
            continue;
        }
        let forest = if stage.trees {
            format!("{:.2}", mean - empty)
        } else {
            "-".into()
        };
        println!(
            "{:<34} {:>9.2} {:>7.1} {:>10} {:>8.2}",
            stage.name,
            mean,
            1000.0 / mean,
            forest,
            p95
        );
    }
    println!("================================\n");
}

/// A slow circle over the forest, looking ahead and down, like a glide over the canopy.
/// Every stage flies the same arc.
fn fly_bench_path(
    config: Res<Config>,
    sweep: Res<Sweep>,
    mut camera: Query<&mut Transform, With<BenchCamera>>,
) {
    let Ok(mut transform) = camera.single_mut() else {
        return;
    };
    let seconds = sweep
        .stage_started
        .map_or(0.0, |s| s.elapsed().as_secs_f32());
    let radius = (config.half_extent() * 0.55).max(20.0);
    // About 25 m/s, an albatross glide, whatever the forest size.
    let angle = seconds * 25.0 / radius;
    let ahead = Vec3::new(-angle.sin(), 0.0, angle.cos());
    let (x, z) = (angle.cos() * radius, angle.sin() * radius);
    let distance = (radius * 1.2).min(150.0);
    // Stay `ALTITUDE` above the ground under the camera and a little ahead of it
    let ground = config
        .ground_height(x, z)
        .max(config.ground_height(x + ahead.x * 40.0, z + ahead.z * 40.0));
    let position = Vec3::new(x, ground + config.altitude, z);
    let mut target = position + ahead * distance;
    target.y = config.ground_height(target.x, target.z) + config.altitude * 0.1;
    *transform = Transform::from_translation(position).looking_at(target, Vec3::Y);
}

/// Despawns `CHURN` cells every frame and spawns identical ones in their place, so the bench
/// measures what streaming cells in and out costs.
fn churn_cells(
    mut commands: Commands,
    config: Res<Config>,
    cells: Query<(
        Entity,
        &MeshletMesh3d,
        &MeshMaterial3d<StandardMaterial>,
        &MeshletCell,
        Has<MeshletTwoSided>,
    )>,
    mut next: Local<usize>,
) {
    let count = cells.iter().len();
    if config.churn == 0 || count == 0 {
        return;
    }
    for (entity, mesh, material, cell, two_sided) in cells
        .iter()
        .cycle()
        .skip(*next % count)
        .take(config.churn.min(count))
    {
        commands.entity(entity).despawn();
        let mut new = commands.spawn((mesh.clone(), material.clone(), cell.clone()));
        if two_sided {
            new.insert(MeshletTwoSided);
        }
    }
    *next += config.churn;
}

/// A square heightfield of side `size` centred on the origin, following
/// [`Config::ground_height`], with about one vertex every 4 m.
fn terrain_mesh(config: &Config, size: f32) -> Mesh {
    if config.valley {
        return valley_terrain_mesh(config, size);
    }
    let quads = ((size / 4.0).ceil() as u32).clamp(16, 1024);
    let step = size / quads as f32;
    let row = quads + 1;
    let mut positions = Vec::with_capacity((row * row) as usize);
    let mut normals = Vec::with_capacity((row * row) as usize);
    let mut uvs = Vec::with_capacity((row * row) as usize);
    for j in 0..row {
        for i in 0..row {
            let x = i as f32 * step - size * 0.5;
            let z = j as f32 * step - size * 0.5;
            let height = |x: f32, z: f32| config.ground_height(x, z) + config.far_canopy(x, z);
            positions.push([x, height(x, z), z]);
            let dx = height(x + step, z) - height(x - step, z);
            let dz = height(x, z + step) - height(x, z - step);
            normals.push(Vec3::new(-dx, 2.0 * step, -dz).normalize().to_array());
            uvs.push([i as f32 / quads as f32, j as f32 / quads as f32]);
        }
    }
    let mut indices = Vec::with_capacity((quads * quads * 6) as usize);
    for j in 0..quads {
        for i in 0..quads {
            let a = j * row + i;
            let (b, c, d) = (a + 1, a + row, a + row + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

/// Colour of the `valley` terrain, `size` metres across: the meadow's green, and darker,
/// lumpy treetop colours where there is forest, so far forest (drawn as terrain) and the
/// floor between planted trees read as canopy. With its mipmaps.
fn valley_ground_texture(config: &Config, size: f32) -> Image {
    const SIDE: usize = 2048;
    // The colour between grass blades near by, which far away is the grass seen edge on
    let meadow = Vec3::new(0.19, 0.31, 0.05);
    let canopy = Vec3::new(0.075, 0.16, 0.04);
    let mut level: Vec<Vec3> = Vec::with_capacity(SIDE * SIDE);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let x = (i as f32 + 0.5) / SIDE as f32 * size - size * 0.5;
            let z = (j as f32 + 0.5) / SIDE as f32 * size - size * 0.5;
            let cover = config.valley_cover(x, z);
            // Lit crowns and shaded gaps, a few metres to a few tens of metres across
            let lit = crowns(x, z, 11.0);
            let crowns = 0.25 + 1.1 * lit * lit + 0.25 * crowns(x + 7.0, z - 3.0, 37.0);
            // The meadow paler on the slope, richer in the hollows
            let lush = 0.9 + 0.2 * rolling(x * 2.0 - 40.0, z * 2.0 + 11.0, 140.0);
            level.push(meadow * lush * (1.0 - cover) + canopy * crowns * cover);
        }
    }
    // The colours are already sRGB
    let to_srgb = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut data = Vec::new();
    let mut side = SIDE;
    let mut mips = 0;
    loop {
        for c in &level {
            data.extend_from_slice(&[to_srgb(c.x), to_srgb(c.y), to_srgb(c.z), 255]);
        }
        mips += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        let mut next = Vec::with_capacity(half * half);
        for j in 0..half {
            for i in 0..half {
                let at = |di: usize, dj: usize| level[(j * 2 + dj) * side + i * 2 + di];
                next.push((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25);
            }
        }
        level = next;
        side = half;
    }
    let mut image = Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data[..SIDE * SIDE * 4].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: env_or("ANISO", 16),
        ..default()
    });
    image
}

/// The `valley` terrain, `size` metres across, on a grid that is dense around the camera's
/// start and stretches towards the edges: quads about a metre wide at the camera, 3 to 4 m at
/// 100 m, 16 m on the far hills. UVs span the square, for [`valley_ground_texture`].
fn valley_terrain_mesh(config: &Config, size: f32) -> Mesh {
    const QUADS: u32 = 640;
    let centre = Vec2::new(env_or("VIEW_X", 12.0_f32), env_or("VIEW_Z", 0.0_f32));
    let half = size * 0.5;
    // Grid coordinate -1..1 to metres from the centre: mostly quadratic, a little linear
    let warp = |g: f32| g.signum() * half * (0.06 * g.abs() + 0.94 * g * g);
    let row = QUADS + 1;
    let mut positions = Vec::with_capacity((row * row) as usize);
    let mut normals = Vec::with_capacity((row * row) as usize);
    let mut uvs = Vec::with_capacity((row * row) as usize);
    let height = |x: f32, z: f32| config.ground_height(x, z) + config.far_canopy(x, z);
    for j in 0..row {
        for i in 0..row {
            let gx = i as f32 / QUADS as f32 * 2.0 - 1.0;
            let gz = j as f32 / QUADS as f32 * 2.0 - 1.0;
            // Clamped to the square the ground texture covers
            let x = (centre.x + warp(gx)).clamp(-half, half);
            let z = (centre.y + warp(gz)).clamp(-half, half);
            let step = (warp(gx.abs() + 1.0 / QUADS as f32) - warp(gx.abs()))
                .max(warp(gz.abs() + 1.0 / QUADS as f32) - warp(gz.abs()))
                .max(0.5);
            positions.push([x, height(x, z), z]);
            let dx = height(x + step, z) - height(x - step, z);
            let dz = height(x, z + step) - height(x, z - step);
            normals.push(Vec3::new(-dx, 2.0 * step, -dz).normalize().to_array());
            uvs.push([(x + half) / size, (z + half) / size]);
        }
    }
    let mut indices = Vec::with_capacity((QUADS * QUADS * 6) as usize);
    for j in 0..QUADS {
        for i in 0..QUADS {
            let a = j * row + i;
            let (b, c, d) = (a + 1, a + row, a + row + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

/// [`terrain_mesh`] as a meshlet mesh, baked once and cached next to the tree.
fn terrain_meshlet_mesh(config: &Config, size: f32) -> MeshletMesh {
    let shape = if config.valley {
        "valley12".to_string()
    } else {
        format!("{:.0}m", config.hills)
    };
    let path = config.cache_path(&format!("terrain_{size:.0}m_{shape}"));
    if let Some(mesh) = File::open(&path)
        .ok()
        .and_then(|f| MeshletMesh::read_from(&mut BufReader::new(f)).ok())
    {
        return mesh;
    }
    let started = Instant::now();
    let mesh = MeshletMesh::from_mesh(
        &terrain_mesh(config, size),
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    )
    .expect("terrain mesh converts to a meshlet mesh");
    info!(
        "Baked the terrain in {:.1} s ({} clusters).",
        started.elapsed().as_secs_f32(),
        mesh.cluster_count()
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(file) = File::create(&path) {
        let _ = mesh.write_to(&mut BufWriter::new(file));
    }
    mesh
}

/// Wind sway of trees and of grass and flowers (`MeshletWindSway`).
// (about 25 cm at the top of a 20 m tree in a gust)
const TREE_SWAY: f32 = 0.0007;
const GRASS_SWAY: f32 = 0.3;

/// Side in metres of one grass patch mesh.
const GRASS_PATCH: f32 = 2.0;
/// Side in metres of the cells grass patches are streamed in.
const GRASS_CELL: f32 = 16.0;
/// Fraction of `GRASS_RADIUS` from which grass thins out towards the edge.
const GRASS_FADE_START: f32 = 0.55;
/// Flowers per grass patch where flowers are densest.
const FLOWERS_PER_PATCH: u32 = 160;

#[derive(Resource)]
struct GrassAssets {
    patch: Handle<MeshletMesh>,
    /// A few shades; each cell spreads its patches over all of them.
    materials: Vec<Handle<StandardMaterial>>,
    flower_stems: Handle<MeshletMesh>,
    flower_heads: Handle<MeshletMesh>,
    stem_material: Handle<StandardMaterial>,
    /// One per flower colour; each flower patch takes one.
    head_materials: Vec<Handle<StandardMaterial>>,
}

/// Grass cells currently spawned, by cell coordinates: the fade band they were built for and
/// their entities.
#[derive(Resource, Default)]
struct GrassCells(HashMap<(i32, i32), (u32, Vec<Entity>)>);

/// Mesh data under construction.
#[derive(Default)]
struct MeshBuilder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn vertex(&mut self, position: Vec3, normal: Vec3, uv: [f32; 2]) -> u32 {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.uvs.push(uv);
        self.positions.len() as u32 - 1
    }

    fn into_mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_indices(Indices::U32(self.indices))
    }

    /// A curved strip tapering to a point: `rows` of (height fraction, width fraction) then
    /// the tip. Normals lean up so blades light like a lawn rather than like paper.
    fn blade(
        &mut self,
        base: Vec3,
        height: f32,
        half_width: f32,
        facing: f32,
        bend: f32,
        rows: &[(f32, f32)],
    ) {
        self.blade_coloured(base, height, half_width, facing, bend, rows, None);
    }

    /// [`Self::blade`], with every vertex at `column` across the texture if given (one colour
    /// per blade), the rows running from the root (v = 1) to the tip (v = 0).
    fn blade_coloured(
        &mut self,
        base: Vec3,
        height: f32,
        half_width: f32,
        facing: f32,
        bend: f32,
        rows: &[(f32, f32)],
        column: Option<f32>,
    ) {
        let across = Vec3::new(facing.cos(), 0.0, facing.sin());
        let lean = Vec3::new(-facing.sin(), 0.0, facing.cos());
        let point = |t: f32| base + Vec3::Y * (height * t) + lean * (bend * height * t * t);
        let tangent = (point(0.5) - point(0.4)).normalize();
        let normal = (tangent.cross(across).normalize() * 0.4 + Vec3::Y).normalize();
        let first = self.positions.len() as u32;
        for &(t, width) in rows {
            let centre = point(t);
            for side in [-1.0, 1.0] {
                let uv = match column {
                    Some(u) => [u, 1.0 - t],
                    None => [(side + 1.0) * 0.5, t],
                };
                self.vertex(centre + across * (side * half_width * width), normal, uv);
            }
        }
        let tip = match column {
            Some(u) => [u, 0.0],
            None => [0.5, 1.0],
        };
        self.vertex(point(1.0), normal, tip);
        let rows = rows.len() as u32;
        for row in 0..rows - 1 {
            let a = first + row * 2;
            self.indices
                .extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        let last = first + (rows - 1) * 2;
        self.indices.extend_from_slice(&[last, last + 1, last + 2]);
    }

    /// A blade `length` long that arches over: it leaves the ground `tilt` radians from upright
    /// towards `facing`'s lean side and curls a further `curl` radians by the tip, so long
    /// blades droop. Each row has its own normal along the curve, bent part way up so the
    /// blade's lighting rolls over the arch without going dark underneath.
    #[expect(clippy::too_many_arguments, reason = "one blade's shape")]
    fn arched_blade(
        &mut self,
        base: Vec3,
        length: f32,
        half_width: f32,
        facing: f32,
        tilt: f32,
        curl: f32,
        rows: &[(f32, f32)],
        column: f32,
    ) {
        let across = Vec3::new(facing.cos(), 0.0, facing.sin());
        let lean = Vec3::new(-facing.sin(), 0.0, facing.cos());
        let direction = |t: f32| {
            let angle = tilt + curl * t * t;
            Vec3::Y * angle.cos() + lean * angle.sin()
        };
        // Integrate the curve in small steps
        let point = |t: f32| {
            const STEPS: u32 = 12;
            let mut p = base;
            let step = t / STEPS as f32;
            for k in 0..STEPS {
                p += direction((k as f32 + 0.5) * step) * (length * step);
            }
            p
        };
        let first = self.positions.len() as u32;
        for &(t, width) in rows {
            let centre = point(t);
            let normal = (direction(t).cross(across).normalize() * -0.6 + Vec3::Y * 0.4).normalize();
            for side in [-1.0, 1.0] {
                self.vertex(centre + across * (side * half_width * width), normal, [column, 1.0 - t]);
            }
        }
        let tip_normal = (direction(1.0).cross(across).normalize() * -0.6 + Vec3::Y * 0.4).normalize();
        self.vertex(point(1.0), tip_normal, [column, 0.0]);
        let rows = rows.len() as u32;
        for row in 0..rows - 1 {
            let a = first + row * 2;
            self.indices
                .extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        let last = first + (rows - 1) * 2;
        self.indices.extend_from_slice(&[last, last + 1, last + 2]);
    }
}

/// Grass blades per patch at `GRASS` per square metre. Blade heights follow clumps inside the
/// patch, and a few long thin stems stand above the rest.
fn grass_patch_mesh(config: &Config) -> Mesh {
    let blades = (config.grass * GRASS_PATCH * GRASS_PATCH).round() as u32;
    let mut mesh = MeshBuilder::default();
    // Blades lean mostly downwind, as long meadow grass combed by the wind does
    let downwind = Vec2::new(1.0, 0.3).normalize();
    let downwind_facing = (-downwind.x).atan2(downwind.y);
    for blade in 0..blades {
        let seed = blade * 8 + 1001;
        let base = Vec3::new(
            (hash(seed) - 0.5) * GRASS_PATCH,
            0.0,
            (hash(seed + 1) - 0.5) * GRASS_PATCH,
        );
        // Taller in clumps a few tens of centimetres across
        let clump = 0.5 + 0.5 * (base.x * 4.1 + 0.7).sin() * (base.z * 3.7 + 1.9).cos();
        let facing = if hash(seed + 7) < 0.7 {
            downwind_facing + (hash(seed + 4) - 0.5) * 1.6
        } else {
            hash(seed + 4) * TAU
        };
        let column = grass_colour_column(hash(seed + 3));
        let kind = hash(seed + 6);
        if kind < 0.05 {
            // A seed stem, standing above the rest
            let length = 0.7 + hash(seed + 2) * 0.35;
            mesh.arched_blade(
                base,
                length,
                0.0025,
                facing,
                0.1 + hash(seed + 5) * 0.2,
                0.3,
                &[(0.0, 1.0), (0.5, 0.9), (0.8, 0.9), (0.9, 2.2)],
                column,
            );
        } else if kind < 0.11 {
            // A broad leaf of a meadow weed, spread low
            let length = 0.12 + hash(seed + 2) * 0.14;
            mesh.arched_blade(
                base,
                length,
                0.014 + hash(seed + 7) * 0.012,
                hash(seed + 4) * TAU,
                0.9 + hash(seed + 5) * 0.4,
                0.4,
                &[(0.0, 0.25), (0.25, 0.9), (0.55, 1.0), (0.8, 0.7)],
                grass_colour_column(0.6),
            );
        } else if kind < 0.55 {
            // The low mat of short curled leaves that hides the ground
            let length = 0.08 + hash(seed + 2) * 0.14;
            mesh.arched_blade(
                base,
                length,
                0.004 + hash(seed + 7) * 0.006,
                hash(seed + 4) * TAU,
                0.4 + hash(seed + 5) * 0.6,
                1.2,
                &[(0.0, 1.0), (0.4, 0.9), (0.75, 0.6)],
                grass_colour_column(hash(seed + 3) * 0.75),
            );
        } else {
            // Long fine blades in clumps, arching over under their own weight
            let length = (0.35 + hash(seed + 2).powf(1.2) * 0.5) * (0.65 + clump * 0.7);
            let half_width = 0.0035 + hash(seed + 7) * 0.0045;
            let tilt = 0.12 + hash(seed + 5) * 0.45;
            let curl = (0.4 + hash(seed + 5).powf(0.7) * 1.6) * (length / 0.6).min(1.4);
            mesh.arched_blade(
                base,
                length,
                half_width,
                facing,
                tilt,
                curl,
                &[(0.0, 1.0), (0.2, 0.95), (0.4, 0.88), (0.6, 0.72), (0.8, 0.48), (0.93, 0.22)],
                column,
            );
        }
    }
    mesh.into_mesh()
}

/// Blade colours of [`grass_colour_texture`]: (share of blades, colour half way up, colour at
/// the tip), in sRGB. Lush lime and mid greens with a few darker, yellower and dry blades.
const GRASS_COLOURS: [(f32, [f32; 3], [f32; 3]); 6] = [
    (0.30, [0.33, 0.55, 0.10], [0.60, 0.74, 0.22]),
    (0.28, [0.24, 0.47, 0.07], [0.46, 0.66, 0.15]),
    (0.16, [0.16, 0.36, 0.06], [0.30, 0.52, 0.10]),
    (0.12, [0.40, 0.56, 0.12], [0.74, 0.76, 0.32]),
    (0.09, [0.20, 0.42, 0.10], [0.36, 0.60, 0.22]),
    (0.05, [0.50, 0.50, 0.24], [0.78, 0.72, 0.46]),
];

/// The texture column, from 0 to 1, of the blade colour picked by `pick` (0 to 1).
fn grass_colour_column(pick: f32) -> f32 {
    let mut total = 0.0;
    for (index, (share, _, _)) in GRASS_COLOURS.iter().enumerate() {
        total += share;
        if pick < total {
            return (index as f32 + 0.5) / GRASS_COLOURS.len() as f32;
        }
    }
    (GRASS_COLOURS.len() as f32 - 0.5) / GRASS_COLOURS.len() as f32
}

/// Grass blade colours: one column per [`GRASS_COLOURS`] entry, from the tip (top row) down to
/// a dark root (bottom row), sampled without filtering across columns.
fn grass_colour_texture() -> Image {
    const ROWS: usize = 64;
    let columns = GRASS_COLOURS.len();
    let mut data = Vec::with_capacity(columns * ROWS * 4);
    for row in 0..ROWS {
        // 1 at the tip, 0 at the root
        let up = 1.0 - row as f32 / (ROWS - 1) as f32;
        for (_, mid, tip) in GRASS_COLOURS {
            let colour: [f32; 3] = core::array::from_fn(|c| {
                if up < 0.45 {
                    let t = up / 0.45;
                    mid[c] * (0.32 + 0.68 * t * t)
                } else {
                    let t = (up - 0.45) / 0.55;
                    mid[c] + (tip[c] - mid[c]) * t
                }
            });
            data.extend(colour.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
            data.push(255);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: columns as u32,
            height: ROWS as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// Flowers for one patch: green stems, and heads as small upward-facing discs, in two meshes so
/// they can have their own materials.
fn flower_patch_meshes() -> (Mesh, Mesh) {
    let mut stems = MeshBuilder::default();
    let mut heads = MeshBuilder::default();
    for flower in 0..FLOWERS_PER_PATCH {
        let seed = flower * 8 + 50_021;
        let base = Vec3::new(
            (hash(seed) - 0.5) * GRASS_PATCH,
            0.0,
            (hash(seed + 1) - 0.5) * GRASS_PATCH,
        );
        // Heads at the height of the grass tips, where they show
        let height = 0.45 + hash(seed + 2) * 0.4;
        let facing = hash(seed + 3) * TAU;
        let bend = hash(seed + 4) * 0.15;
        stems.blade(base, height, 0.004, facing, bend, &[(0.0, 1.0), (0.9, 1.0)]);

        let lean = Vec3::new(-facing.sin(), 0.0, facing.cos());
        let top = base + Vec3::Y * height + lean * (bend * height);
        let radius = 0.014 + hash(seed + 5) * 0.008;
        let normal = (Vec3::Y + lean * 0.4).normalize();
        let tangent = normal.any_orthonormal_vector();
        let bitangent = normal.cross(tangent);
        let centre = heads.vertex(top + normal * 0.005, normal, [0.5, 0.5]);
        const PETALS: u32 = 6;
        for k in 0..PETALS {
            let angle = k as f32 / PETALS as f32 * TAU;
            let rim = tangent * angle.cos() + bitangent * angle.sin();
            heads.vertex(
                top + rim * radius,
                normal,
                [0.5 + angle.cos() * 0.5, 0.5 + angle.sin() * 0.5],
            );
        }
        for k in 0..PETALS {
            heads.indices.extend_from_slice(&[
                centre,
                centre + 1 + k,
                centre + 1 + (k + 1) % PETALS,
            ]);
        }
    }
    (stems.into_mesh(), heads.into_mesh())
}

/// Bakes `mesh` into a meshlet mesh, or loads it from the cache at `name`.
fn bake_cached(config: &Config, name: &str, mesh: impl FnOnce() -> Mesh) -> MeshletMesh {
    let path = config.cache_path(name);
    if let Some(mesh) = File::open(&path)
        .ok()
        .and_then(|f| MeshletMesh::read_from(&mut BufReader::new(f)).ok())
    {
        return mesh;
    }
    let started = Instant::now();
    let mesh = MeshletMesh::from_mesh(&mesh(), MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR)
        .unwrap_or_else(|error| panic!("{name} converts to a meshlet mesh: {error:?}"));
    info!(
        "Baked {name} in {:.1} s ({} clusters).",
        started.elapsed().as_secs_f32(),
        mesh.cluster_count()
    );
    if let Ok(file) = File::create(&path) {
        let _ = mesh.write_to(&mut BufWriter::new(file));
    }
    mesh
}

/// The grass patch, flower stems and flower heads as meshlet meshes.
fn grass_meshlet_meshes(config: &Config) -> (MeshletMesh, MeshletMesh, MeshletMesh) {
    let grass = bake_cached(config, &format!("grass6_{:.0}", config.grass), || {
        grass_patch_mesh(config)
    });
    let stems = bake_cached(config, "flower_stems5", || flower_patch_meshes().0);
    let heads = bake_cached(config, "flower_heads5", || flower_patch_meshes().1);
    (grass, stems, heads)
}

/// Where flowers grow, from 0 (none) to 1: drifts a few tens of metres across, in meadows.
fn flower_density(config: &Config, x: f32, z: f32) -> f32 {
    let drift =
        (x / 37.0 + 0.4).sin() * (z / 29.0 + 1.3).cos() + 0.5 * (x / 13.0 - z / 17.0 + 2.1).sin();
    let open = 1.0 - config.forest_cover(x, z);
    // The valley's meadow is speckled with buttercups nearly everywhere, thicker in drifts
    let floor = if config.valley { 0.55 } else { 0.0 };
    ((drift + 0.1) * 1.5).clamp(floor, 1.0) * open
}

/// Keeps grass cells spawned within `GRASS_RADIUS` of the camera and despawns the rest, a few
/// cells per frame. Grass gets shorter over the outer part of the radius, so it has no hard edge;
/// a cell there is rebuilt when the camera has moved enough to change its density. Grass and
/// flowers receive shadows but cast none.
fn stream_grass(
    mut commands: Commands,
    config: Res<Config>,
    grass: Option<Res<GrassAssets>>,
    mut cells: ResMut<GrassCells>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    map_origin: Res<origin::MapOrigin>,
    tree_bake: Option<Res<tahiti::TreeBake>>,
    standard: Res<Assets<StandardMaterial>>,
    mut tree_materials: ResMut<Assets<tahiti::TreeMaterial>>,
    mut baked: Local<Option<(Vec<Handle<tahiti::TreeMaterial>>, Handle<tahiti::TreeMaterial>, Vec<Handle<tahiti::TreeMaterial>>)>>,
) {
    let (Some(grass), Ok(camera)) = (grass, camera.single()) else {
        return;
    };
    // The grass in the trees' material once the island's lighting bake exists: the mountains'
    // baked shadows and the canopy's shade fall on it as on the ground it grows from. (In a
    // plain material it stood sunlit in the mountains' shadow: within its reach the ground was
    // bright green, past it nearly black.) Cells planted before then keep the plain one.
    if baked.is_none()
        && let Some(tree_bake) = &tree_bake
    {
        let mut bake = |material: &Handle<StandardMaterial>| {
            tree_materials.add(tahiti::TreeMaterial {
                base: standard.get(material).cloned().unwrap_or_default(),
                extension: tahiti::TreeBakeExtension {
                    bake: tree_bake.bake.clone(),
                    bake_grid: tree_bake.grid,
                    bounce: tree_bake.bounce.clone(),
                    crown: Vec4::ZERO,
                    flags: Vec4::new(0.0, 0.0, 1.0, 0.0),
                    relief_near: crate::relief::map(0),
                    relief_far: crate::relief::map(1),
                    tile_albedo: None,
                    tile_normal: None,
                    cloud_shades: crate::cumulus::SHADE_MAP,
                    canopy_shades: canopy_shade::SHADE_MAP,
                    voxel_ground: voxel_light::GROUND,
                    voxel_sunlit: voxel_light::SUNLIT,
                    voxel_sky: voxel_light::SKY,
                    form_a: None,
                    form_b: None,
                    form_sizes: [Vec4::ONE; tahiti::GROWN.len()],
                },
            })
        };
        let patches = grass.materials.iter().map(&mut bake).collect();
        let stem = bake(&grass.stem_material);
        let heads = grass.head_materials.iter().map(&mut bake).collect();
        *baked = Some((patches, stem, heads));
        // (the cells already planted again, in it)
        for (_, (_, entities)) in cells.0.drain() {
            for entity in entities {
                commands.entity(entity).despawn();
            }
        }
    }
    // (grass is fixed to the map: planted in map coordinates, under the map's root)
    let eye = map_origin.map(camera.translation());
    let eye2 = Vec2::new(eye.x, eye.z);
    let radius = config.grass_radius;
    let fade_start = radius * GRASS_FADE_START;
    let reach = (radius / GRASS_CELL).ceil() as i32 + 1;
    let centre = (
        (eye.x / GRASS_CELL).floor() as i32,
        (eye.z / GRASS_CELL).floor() as i32,
    );
    let distance = |(i, j): (i32, i32)| {
        let middle = Vec2::new(i as f32 + 0.5, j as f32 + 0.5) * GRASS_CELL;
        // Nearest point of the cell to the camera
        let nearest = eye2.clamp(middle - GRASS_CELL * 0.5, middle + GRASS_CELL * 0.5);
        nearest.distance(eye2)
    };
    // Cells inside the fade start are full; outside, the band changes every few metres
    let band = |key: (i32, i32)| {
        let d = distance(key);
        if d < fade_start - GRASS_CELL {
            0
        } else {
            1 + ((d - fade_start + GRASS_CELL) / 6.0) as u32
        }
    };

    cells.0.retain(|key, (built_band, entities)| {
        if distance(*key) <= radius + GRASS_CELL && *built_band == band(*key) {
            return true;
        }
        for entity in entities.drain(..) {
            commands.entity(entity).despawn();
        }
        false
    });

    // Nearest missing cells first, a bounded number per frame
    let mut missing: Vec<((i32, i32), f32)> = (-reach..=reach)
        .flat_map(|di| (-reach..=reach).map(move |dj| (centre.0 + di, centre.1 + dj)))
        .filter(|key| !cells.0.contains_key(key))
        .map(|key| (key, distance(key)))
        .filter(|(_, d)| *d <= radius)
        .collect();
    missing.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (key, _) in missing.into_iter().take(24) {
        let shades = grass.materials.len();
        let colours = grass.head_materials.len();
        let mut patches = vec![Vec::new(); shades];
        let mut flowers = vec![Vec::new(); colours];
        let per_side = (GRASS_CELL / GRASS_PATCH) as i32;
        for pi in 0..per_side {
            for pj in 0..per_side {
                let seed = ((key.0 * 7919 + key.1 * 104_729) * 64 + pi * per_side + pj) as u32;
                let x = (key.0 as f32 * GRASS_CELL)
                    + (pi as f32 + 0.5 + (hash(seed) - 0.5) * 0.5) * GRASS_PATCH;
                let z = (key.1 as f32 * GRASS_CELL)
                    + (pj as f32 + 0.5 + (hash(seed + 1) - 0.5) * 0.5) * GRASS_PATCH;
                // Shorter towards the edge of the radius, down into the ground
                let d = Vec2::new(x, z).distance(eye2);
                let keep = ((radius - d) / (radius - fade_start)).clamp(0.0, 1.0);
                let keep = keep * keep * (3.0 - 2.0 * keep);
                if keep < 0.08 {
                    continue;
                }
                // Little grass under a closed canopy
                if config.meadow && hash(seed + 6) < config.forest_cover(x, z) * 1.2 - 0.3 {
                    continue;
                }
                // None at sea, on the beach, in rivers and lakes, on bare mud or on the story's
                // bare rock (`tahiti::BARE`)
                if let Some(dem) = &config.tahiti {
                    if dem.model(x, z) <= 0.5
                        || dem.inland_distance(x, z) < 35.0
                        || dem.mud(x, z) > 0.35
                        || dem.rivers.clearance(x, z) < 0.3
                        || dem.bare(x, z) < 0.5
                    {
                        continue;
                    }
                }
                // Tilt the patch onto the ground
                let step = 0.5;
                let normal = Vec3::new(
                    config.ground_height(x - step, z) - config.ground_height(x + step, z),
                    2.0 * step,
                    config.ground_height(x, z - step) - config.ground_height(x, z + step),
                )
                .normalize();
                // Not on walls (past some 45 degrees), nor on the open scrub of the crests and
                // walls, which the terrain draws in moss, fern and rock (`Dem::scrub`)
                if normal.y < 0.72 || config.tahiti.as_ref().is_some_and(|dem| dem.scrub(x, z) > 0.2) {
                    continue;
                }
                // Taller grass in hollows and open meadow
                let lush = if config.valley {
                    1.0 - config.valley_slope(x, z) / 60.0
                } else {
                    1.0 - config.ground_height(x, z) / config.hills.max(1.0)
                };
                let tall = (0.8 + 0.3 * lush.clamp(0.0, 1.0) + hash(seed + 3) * 0.2) * keep;
                // Turned only a little, so the blades keep leaning downwind
                let rotation = Quat::from_rotation_arc(Vec3::Y, normal)
                    * Quat::from_rotation_y((hash(seed + 2) - 0.5) * 0.8);
                let origin = Vec3::new(x, config.ground_height(x, z) - 0.03, z);
                patches[(hash(seed + 4) * shades as f32) as usize % shades].push(
                    Transform::from_translation(origin)
                        .with_rotation(rotation)
                        .with_scale(Vec3::new(1.0, tall, 1.0)),
                );
                if hash(seed + 8) < flower_density(&config, x, z) {
                    let colour = if hash(seed + 9) < 0.92 { 0 } else { 1 };
                    flowers[colour % colours].push(
                        Transform::from_translation(origin)
                            .with_rotation(rotation)
                            .with_scale(Vec3::new(1.0, tall, 1.0)),
                    );
                }
            }
        }
        let mut entities = Vec::new();
        let sway = MeshletWindSway(if config.wind > 0.0 { GRASS_SWAY } else { 0.0 });
        let mut spawn = |mesh: &Handle<MeshletMesh>,
                         material: &Handle<StandardMaterial>,
                         lit: Option<&Handle<tahiti::TreeMaterial>>,
                         transforms: Vec<Transform>| {
            if transforms.is_empty() {
                return;
            }
            let mut entity = commands.spawn((
                ChildOf(map_origin.root),
                MeshletMesh3d(mesh.clone()),
                MeshletCell::new(transforms),
                MeshletTwoSided,
                NotShadowCaster,
                sway,
            ));
            match lit {
                Some(lit) => entity.insert(MeshMaterial3d(lit.clone())),
                None => entity.insert(MeshMaterial3d(material.clone())),
            };
            entities.push(entity.id());
        };
        let lit = baked.as_ref();
        for (k, (transforms, material)) in patches.into_iter().zip(&grass.materials).enumerate() {
            spawn(&grass.patch, material, lit.map(|b| &b.0[k]), transforms);
        }
        let all_flowers: Vec<Transform> = flowers.iter().flatten().copied().collect();
        spawn(&grass.flower_stems, &grass.stem_material, lit.map(|b| &b.1), all_flowers);
        for (k, (transforms, material)) in flowers.into_iter().zip(&grass.head_materials).enumerate() {
            spawn(&grass.flower_heads, material, lit.map(|b| &b.2[k]), transforms);
        }
        cells.0.insert(key, (band(key), entities));
    }
}

/// The sun's orientation: light travels along its -Z. `SUN_YAW` turns it from the camera's
/// starting view direction (-Z), clockwise seen from above; `SUN_PITCH` is its elevation.
fn sun_rotation(config: &Config) -> Quat {
    if config.sun_yaw.is_nan() || config.sun_pitch.is_nan() {
        return Quat::from_euler(EulerRot::ZYX, 0.0, PI * -0.2, PI * -0.22);
    }
    let (yaw, pitch) = (config.sun_yaw.to_radians(), config.sun_pitch.to_radians());
    let towards_sun = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos());
    Transform::default()
        .looking_to(-towards_sun, Vec3::Y)
        .rotation
}

/// Longest stretch of a view ray marched through the cloud slab, in metres.
const CLOUD_LONGEST_MARCH: f32 = 3500.0;
/// Half the side in metres of the cloud plane, which follows the camera.
// (wide: the high deck reaches down to a degree above the horizon through it)
const CLOUD_LAYER_HALF_SIDE: f32 = 90_000.0;

/// Volumetric cumulus marched from a plane at the cloud base (`assets/shaders/trade_wind_clouds.wesl`).
#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct CloudMaterial {
    /// Coverage threshold, edge softness, wind x and z in m/s.
    #[uniform(0)]
    params: Vec4,
    /// Direction towards the sun, and brightness of the sunlit tops.
    #[uniform(1)]
    sun: Vec4,
    /// Base altitude, thickness, view-ray steps, longest march in metres.
    #[uniform(2)]
    slab: Vec4,
    /// x, y: map coordinates of the render origin (see `origin.rs`): the clouds are fixed to the map.
    #[uniform(3)]
    origin: Vec4,
    /// Cloud streets. x, z: the direction the rows run along (zero: along the wind of `params`),
    /// z: how strongly the clouds gather into rows, 0 to 1, w: metres from one row to the next.
    #[uniform(4)]
    streets: Vec4,
    /// One row of cumulus laid along a line by the journey (chapter 2's dawn, with lift under
    /// it): x, z where it begins and z, w to where it ends (map coordinates); all zero: none.
    #[uniform(9)]
    pub row: Vec4,
    /// Where the clouds are, seen from above ([`cloud_field`]).
    #[texture(5)]
    #[sampler(6)]
    field: Handle<Image>,
    /// The billows that shape their surfaces ([`cloud_detail`]).
    #[texture(7, dimension = "3d")]
    #[sampler(8)]
    detail: Handle<Image>,
    /// The high layers' patterns ([`high_clouds`]).
    #[texture(10)]
    #[sampler(11)]
    high: Handle<Image>,
}

/// The patterns of the high clouds (`docs/trade_wind/grow_sky.py`), altocumulus and cirrus, with
/// their mips. Without the file an even half, which is no cloud at all.
fn high_clouds() -> Image {
    const N: usize = 2048;
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    let file = std::fs::read(format!("{root}/assets/trade_wind/grown/high_clouds.bin")).ok().filter(|b| b.len() == N * N * 2);
    if file.is_none() {
        warn!("No high clouds: run docs/trade_wind/grow_sky.py");
    }
    let mut level = file.unwrap_or_else(|| vec![0; N * N * 2]);
    let (mut data, mut side, mut mips) = (Vec::with_capacity(N * N * 8 / 3), N, 0);
    loop {
        data.extend_from_slice(&level);
        mips += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        let mut next = Vec::with_capacity(half * half * 2);
        for y in 0..half {
            for x in 0..half {
                for c in 0..2 {
                    let at = |i: usize, j: usize| level[((y * 2 + j) * side + x * 2 + i) * 2 + c] as u32;
                    next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        level = next;
        side = half;
    }
    let mut image = Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..N * N * 2].to_vec(),
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        // (seen at a slant all the way to the horizon)
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

/// Side in texels of the cumulus field, and the side in metres of the square of sky it covers
/// before it repeats (64 m a texel: the smallest clouds are a few texels across).
const CLOUD_FIELD_SIDE: usize = 1024;
/// Side in texels of the cube of billow noise.
const CLOUD_DETAIL_SIDE: usize = 64;

/// A number in 0..1 for a lattice point.
fn cloud_hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (z as u32).wrapping_mul(0xC2B2_AE3D)
        ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// Smooth noise in 0..1 that repeats every `cells` lattice cells; `p` is in cells.
fn cloud_value(p: Vec3, cells: i32, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let at = |dx: i32, dy: i32, dz: i32| {
        cloud_hash((x + dx).rem_euclid(cells), (y + dy).rem_euclid(cells), (z + dz).rem_euclid(cells), seed)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    lerp(
        lerp(lerp(at(0, 0, 0), at(1, 0, 0), u.x), lerp(at(0, 1, 0), at(1, 1, 0), u.x), u.y),
        lerp(lerp(at(0, 0, 1), at(1, 0, 1), u.x), lerp(at(0, 1, 1), at(1, 1, 1), u.x), u.y),
        u.z,
    )
}

/// Distance in cells to the nearest of the points scattered one to a lattice cell, repeating
/// every `cells` cells; `p` is in cells. `flat`: in the plane z = 0 only. Its inverse is a field
/// of round bulges, which is what the surface of a cumulus is made of.
fn cloud_worley(p: Vec3, cells: i32, seed: u32, flat: bool) -> f32 {
    let i = p.floor();
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let mut nearest = f32::MAX;
    let depth = if flat { 0..=0 } else { -1..=1 };
    for dz in depth {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (cx, cy, cz) = (x + dx, y + dy, z + dz);
                let (wx, wy, wz) = (cx.rem_euclid(cells), cy.rem_euclid(cells), cz.rem_euclid(cells));
                let point = Vec3::new(
                    cx as f32 + cloud_hash(wx, wy, wz, seed),
                    cy as f32 + cloud_hash(wx, wy, wz, seed + 1),
                    if flat { 0.0 } else { cz as f32 + cloud_hash(wx, wy, wz, seed + 2) },
                );
                nearest = nearest.min(point.distance_squared(p));
            }
        }
    }
    nearest.sqrt()
}

/// Domes scattered one to a lattice cell (some cells empty), of different widths and heights:
/// each is one cumulus, or one swelling of a larger one. `p` is in cells. 0 outside them.
fn cloud_domes(p: Vec2, cells: i32, seed: u32, radius: (f32, f32)) -> f32 {
    let i = p.floor();
    let (x, y) = (i.x as i32, i.y as i32);
    let mut best = 0.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (x + dx, y + dy);
            let (wx, wy) = (cx.rem_euclid(cells), cy.rem_euclid(cells));
            if cloud_hash(wx, wy, 0, seed + 3) < 0.4 {
                continue;
            }
            let centre = Vec2::new(
                cx as f32 + 0.15 + 0.7 * cloud_hash(wx, wy, 0, seed),
                cy as f32 + 0.15 + 0.7 * cloud_hash(wx, wy, 0, seed + 1),
            );
            let size = cloud_hash(wx, wy, 0, seed + 2);
            let r = radius.0 + (radius.1 - radius.0) * size * size;
            // (the wider, the taller)
            let height = 0.45 + 0.55 * size;
            let d = centre.distance(p) / r;
            best = best.max(height * (1.0 - d * d));
        }
    }
    best
}

fn half_float(v: f32) -> [u8; 2] {
    let bits = v.to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let half = if v <= 0.0 || exponent <= 0 {
        0
    } else {
        ((exponent.min(30) as u16) << 10) | ((bits >> 13) & 0x3ff) as u16
    };
    half.to_le_bytes()
}

/// The cumulus field seen from above, a square of sky that repeats. Red: how much cloud wants to
/// be at each point, cut by the shader's coverage threshold (lower threshold: more of the field
/// is cloud). Separate round cumulus of many sizes gathered into loose groups, rather than the
/// continents with ragged coasts that thresholded fractal noise gives. Green: turrets, which vary
/// the height of the tops across one cloud. Blue: slow noise that makes the cloud streets wander.
fn cloud_field() -> Image {
    const N: usize = CLOUD_FIELD_SIDE;
    let mut raw = vec![0.0f32; N * N];
    let mut data = vec![0u8; N * N * 8];
    for j in 0..N {
        for i in 0..N {
            let p = Vec2::new((i as f32 + 0.5) / N as f32, (j as f32 + 0.5) / N as f32);
            let value = |cells: i32, seed: u32| cloud_value((p * cells as f32).extend(0.0), cells, seed);
            // Groups of clouds and clear lanes, 3 to 13 km across
            let groups = value(5, 1) * 0.5 + value(10, 2) * 0.3 + value(21, 3) * 0.2;
            // Outlines that are not circles: the domes are looked up a little way off
            let warp = Vec2::new(value(64, 4) - 0.5, value(64, 5) - 0.5) * 0.012
                + Vec2::new(value(160, 6) - 0.5, value(160, 7) - 0.5) * 0.004;
            let q = p + warp;
            // A few cloud masses two or three kilometres across, cumulus up to a kilometre, and
            // small ones a third that, which are also the swellings of the larger: a sky of
            // clouds all one size reads as popcorn
            let masses = cloud_domes(q * 19.0, 19, 10, (0.3, 0.8));
            let large = cloud_domes(q * 52.0, 52, 20, (0.3, 0.64));
            let small = cloud_domes(q * 128.0, 128, 30, (0.34, 0.76));
            let fine = value(180, 8) * 0.6 + value(420, 9) * 0.4;
            raw[j * N + i] = groups * 0.4 + masses * 0.5 + large * 0.34 + small * 0.2 + fine * 0.1;
            let turrets = (1.0 - cloud_worley((p * 150.0).extend(0.0), 150, 40, true)).max(0.0) * 0.65
                + (1.0 - cloud_worley((p * 340.0).extend(0.0), 340, 50, true)).max(0.0) * 0.35;
            let wander = value(6, 60) * 0.55 + value(13, 61) * 0.3 + value(27, 62) * 0.15;
            let at = (j * N + i) * 8;
            data[at + 2..at + 4].copy_from_slice(&half_float(turrets.clamp(0.0, 1.0)));
            data[at + 4..at + 6].copy_from_slice(&half_float(wander));
            data[at + 6..at + 8].copy_from_slice(&half_float(1.0));
        }
    }
    // Spread the values like the fractal noise the coverage thresholds were chosen for (bell-
    // shaped about 0.5, deviation 0.15): the same threshold then covers the same share of sky
    let mut order: Vec<u32> = (0..(N * N) as u32).collect();
    order.sort_unstable_by(|&a, &b| raw[a as usize].total_cmp(&raw[b as usize]));
    for (rank, &texel) in order.iter().enumerate() {
        let share = (rank as f32 + 0.5) / (N * N) as f32;
        let deviations = (share / (1.0 - share)).ln() / 1.702;
        let at = texel as usize * 8;
        data[at..at + 2].copy_from_slice(&half_float((0.5 + 0.15 * deviations).clamp(0.0, 1.0)));
    }
    let mut image = Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// A cube of noise that repeats, for the surfaces of the clouds. Red: billows, round bulges of
/// three sizes (the cauliflower). Green: smooth noise, for wisps. Blue: finer billows. Alpha: the
/// finest. With its mips, so that distant clouds are sampled smoothed rather than as grain.
fn cloud_detail() -> Image {
    const N: usize = CLOUD_DETAIL_SIDE;
    let mut level = vec![0.0f32; N * N * N * 4];
    for k in 0..N {
        for j in 0..N {
            for i in 0..N {
                let p = Vec3::new(i as f32 + 0.5, j as f32 + 0.5, k as f32 + 0.5) / N as f32;
                let bulges = |cells: i32, seed: u32| (1.0 - cloud_worley(p * cells as f32, cells, seed, false)).max(0.0);
                let value = |cells: i32, seed: u32| cloud_value(p * cells as f32, cells, seed);
                let at = ((k * N + j) * N + i) * 4;
                level[at] = bulges(3, 70) * 0.55 + bulges(6, 73) * 0.3 + bulges(12, 76) * 0.15;
                level[at + 1] = value(4, 80) * 0.5 + value(8, 81) * 0.3 + value(16, 82) * 0.2;
                level[at + 2] = bulges(7, 90) * 0.65 + bulges(14, 93) * 0.35;
                level[at + 3] = bulges(16, 96);
            }
        }
    }
    // Each channel stretched to the whole of 0..1
    for channel in 0..4 {
        let values = || level.iter().skip(channel).step_by(4).copied();
        let (low, high) = (values().fold(f32::MAX, f32::min), values().fold(f32::MIN, f32::max));
        for v in level.iter_mut().skip(channel).step_by(4) {
            *v = (*v - low) / (high - low);
        }
    }
    let mut data = Vec::with_capacity(N * N * N * 5);
    let mut side = N;
    let mut mips = 0;
    loop {
        data.extend(level.iter().map(|v| (v * 255.0 + 0.5) as u8));
        mips += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        let mut next = Vec::with_capacity(half * half * half * 4);
        for k in 0..half {
            for j in 0..half {
                for i in 0..half {
                    for channel in 0..4 {
                        let mut sum = 0.0;
                        for d in 0..8 {
                            let (x, y, z) = (i * 2 + (d & 1), j * 2 + ((d >> 1) & 1), k * 2 + (d >> 2));
                            sum += level[((z * side + y) * side + x) * 4 + channel];
                        }
                        next.push(sum / 8.0);
                    }
                }
            }
        }
        level = next;
        side = half;
    }
    let mut image = Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: N as u32 },
        TextureDimension::D3,
        data[..N * N * N * 4].to_vec(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Tells the clouds where the render origin is, when it moved.
fn cloud_origin(map_origin: Res<origin::MapOrigin>, mut materials: ResMut<Assets<CloudMaterial>>, mut applied: Local<Option<Vec2>>) {
    if *applied == Some(map_origin.offset) || materials.is_empty() {
        return;
    }
    let ids: Vec<_> = materials.ids().collect();
    for id in ids {
        if let Some(mut material) = materials.get_mut(id) {
            material.origin = Vec4::new(map_origin.offset.x, map_origin.offset.y, 0.0, 0.0);
        }
    }
    *applied = Some(map_origin.offset);
}

impl Material for CloudMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_clouds.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    // (before the cumulus, which stand in front of the high layers)
    fn depth_bias(&self) -> f32 {
        -1.0e5
    }
}

#[derive(Component)]
struct CloudLayer;

/// Keeps the cloud plane above the camera; the clouds themselves are fixed in the world.
fn follow_clouds(
    config: Res<Config>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    mut clouds: Query<&mut Transform, (With<CloudLayer>, Without<AroundCamera>)>,
    mut around: Query<(&mut Transform, &mut FogVolume), With<AroundCamera>>,
    map_origin: Res<origin::MapOrigin>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    for mut transform in &mut clouds {
        let eye = camera.translation();
        // (the high layers alone are wherever the eye looks up: at the cumulus' base they were
        // gone as soon as the bird had climbed above it)
        let high_only = config.tahiti.is_some() && cumulus::enabled();
        let y = if high_only { eye.y + 900.0 } else { config.cloud_base };
        transform.translation = Vec3::new(eye.x, y, eye.z);
    }
    for (mut transform, mut fog) in &mut around {
        transform.translation = camera.translation();
        // Humid air near the ground: from high up the box would lay a milky veil over the view
        // (the atmosphere's own haze is enough there)
        let at = map_origin.map(camera.translation());
        let above = at.y - config.ground_height(at.x, at.z).max(0.0);
        let full = env_or("SHAFT_DENSITY", 0.0004_f32);
        fog.density_factor = full * (1.0 - ((above - 25.0) / 80.0).clamp(0.0, 1.0));
    }
}

/// Follows the camera (the sun shafts' fog volume).
#[derive(Component)]
struct AroundCamera;

/// Size in metres of the sun shafts' fog volume around the camera: side, height.
const SHAFT_VOLUME: Vec2 = Vec2::new(700.0, 400.0);

trait RotateLocalX {
    fn with_rotation_local_x(self, angle: f32) -> Self;
}

impl RotateLocalX for Transform {
    fn with_rotation_local_x(mut self, angle: f32) -> Self {
        self.rotate_local_x(angle);
        self
    }
}

/// Flying with a gamepad (a DualSense works natively on macOS): left stick moves, right stick
/// looks, R2 climbs and L2 descends, R1 held is ten times faster and L1 held five times slower,
/// the D-pad up and down change the cruising speed. Speed grows with the height above the
/// ground, so the same stick crosses a beach at walking pace and the island in a minute.
fn gamepad_flight(
    time: Res<Time<Real>>,
    config: Res<Config>,
    gamepads: Query<&Gamepad>,
    mut cameras: Query<(&mut Transform, &mut FreeCameraState), With<FreeCamera>>,
    mut cruise: Local<Option<f32>>,
    mut previous: Local<(bool, bool)>,
    mut announced: Local<(bool, bool)>,
    mut frames: Local<u32>,
    map_origin: Res<origin::MapOrigin>,
    // GameController is read on the main thread
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    let o = map_origin.offset;
    let Ok((mut transform, mut state)) = cameras.single_mut() else {
        return;
    };
    // The controller's state: Apple's GameController first (macOS), else Bevy's gamepads
    let mut pad_state = None;
    #[cfg(target_os = "macos")]
    if let Some((s, name)) = mac_gamepad::poll() {
        if !announced.0 {
            info!("Gamepad: {name} (Apple GameController).");
            announced.0 = true;
        }
        pad_state = Some(s);
    }
    if pad_state.is_none()
        && let Some(pad) = gamepads.iter().next()
    {
        if !announced.1 {
            info!("Gamepad: through Bevy's gamepad input (gilrs).");
            announced.1 = true;
        }
        let axis = |a: GamepadAxis| pad.get(a).unwrap_or(0.0);
        pad_state = Some(PadInput {
            left: [axis(GamepadAxis::LeftStickX), axis(GamepadAxis::LeftStickY)],
            right: [axis(GamepadAxis::RightStickX), axis(GamepadAxis::RightStickY)],
            l2: pad.get(GamepadButton::LeftTrigger2).unwrap_or(0.0),
            r2: pad.get(GamepadButton::RightTrigger2).unwrap_or(0.0),
            l1: pad.pressed(GamepadButton::LeftTrigger),
            r1: pad.pressed(GamepadButton::RightTrigger),
            up: pad.pressed(GamepadButton::DPadUp),
            down: pad.pressed(GamepadButton::DPadDown),
            ..default()
        });
    }
    let Some(pad) = pad_state else {
        return;
    };
    // `PAD_DEBUG=1`: the state twice a second
    *frames += 1;
    if *frames % 30 == 0 && std::env::var("PAD_DEBUG").is_ok() {
        info!("Gamepad state: {:?}", (pad.left, pad.right, pad.l2, pad.r2, pad.l1, pad.r1));
    }
    let dt = time.delta_secs();
    let cruise = cruise.get_or_insert(1.0);
    if pad.up && !previous.0 {
        *cruise *= 2.0;
    }
    if pad.down && !previous.1 {
        *cruise *= 0.5;
    }
    *previous = (pad.up, pad.down);
    let dead = |v: f32| if v.abs() < 0.12 { 0.0 } else { (v - 0.12 * v.signum()) / 0.88 };
    let left = Vec2::new(dead(pad.left[0]), dead(pad.left[1]));
    let right = Vec2::new(dead(pad.right[0]), dead(pad.right[1]));
    let climb = pad.r2 - pad.l2;
    // Look: up to 120 degrees a second, a little curve for fine aim
    let look = right * right.length();
    if look != Vec2::ZERO {
        state.yaw -= look.x * 2.1 * dt;
        state.pitch = (state.pitch + look.y * 1.6 * dt).clamp(-1.54, 1.54);
        transform.rotation = Quat::from_euler(EulerRot::ZYX, 0.0, state.yaw, state.pitch);
    }
    if left == Vec2::ZERO && climb == 0.0 {
        return;
    }
    let ground = config.ground_height(transform.translation.x + o.x, transform.translation.z + o.y).max(0.0);
    let above = (transform.translation.y - ground).max(1.0);
    let mut speed = (above * 0.8).clamp(6.0, 600.0) * *cruise;
    if pad.r1 {
        speed *= 10.0;
    }
    if pad.l1 {
        speed *= 0.2;
    }
    // Forward along the view, levelled, so looking down does not dive into the ground
    let forward = (transform.forward().as_vec3() * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
    let right_dir = transform.right().as_vec3();
    let movement = (forward * left.y + right_dir * left.x) * speed + Vec3::Y * climb * speed * 0.7;
    transform.translation += movement * dt;
    // Never below the ground
    let floor = config.ground_height(transform.translation.x + o.x, transform.translation.z + o.y).max(0.0) + 1.5;
    transform.translation.y = transform.translation.y.max(floor);
}

/// A gamepad's state, from either source.
#[cfg(not(target_os = "macos"))]
#[derive(Default, Clone, Copy, Debug)]
struct PadInput {
    left: [f32; 2],
    right: [f32; 2],
    l2: f32,
    r2: f32,
    l1: bool,
    r1: bool,
    up: bool,
    down: bool,
}
#[cfg(target_os = "macos")]
use mac_gamepad::PadState as PadInput;

/// `FLY_SPEED=m/s` (with `FLY=1 SCREENSHOT=...`): after the warm-up, the still's camera flies
/// straight ahead at that speed, its height above the ground kept, so the frame times measure
/// flight (streaming trees and terrain), not a parked camera.
fn scripted_flight(
    time: Res<Time<Real>>,
    config: Res<Config>,
    sweep: Res<Sweep>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    mut height: Local<Option<f32>>,
    map_origin: Res<origin::MapOrigin>,
) {
    let o = map_origin.offset;
    let speed: f32 = env_or("FLY_SPEED", 0.0);
    if speed <= 0.0 || config.screenshot.is_none() {
        return;
    }
    let Some(started) = sweep.stage_started else { return };
    if started.elapsed().as_secs_f32() < config.warmup_secs {
        return;
    }
    let Some(mut transform) = cameras.iter_mut().next() else { return };
    let ground = |t: &Transform| config.ground_height(t.translation.x + o.x, t.translation.z + o.y).max(0.0);
    let above = *height.get_or_insert_with(|| transform.translation.y - ground(&transform));
    let forward = (transform.forward().as_vec3() * Vec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
    transform.translation += forward * speed * time.delta_secs();
    let floor = ground(&transform);
    // Follow the ground smoothly (the height kept above the highest of here and 200 m ahead)
    let ahead = config.ground_height(
        transform.translation.x + o.x + forward.x * 200.0,
        transform.translation.z + o.y + forward.z * 200.0,
    );
    let target = floor.max(ahead) + above;
    transform.translation.y += (target - transform.translation.y) * (time.delta_secs() * 1.5).min(1.0);
}
