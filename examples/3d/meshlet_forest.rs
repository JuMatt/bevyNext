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
//! | `CLOUD_STEPS` | 16      | View-ray samples through the cloud slab. |
//! | `CLOUD_THICKNESS` | 1000 | Depth of the cloud slab in metres. |
//! | `WIND`        | 1       | Wind strength (`MeshletWind`); trees, grass and flowers sway (`MeshletWindSway`). `0` = still. |
//! | `FOG`         | 9000    | With `LOOK`: distance in metres at which haze hides most of the view. |
//! | `LAYOUT`      | grid    | `grid` plants every grid point. `meadow` keeps a point with the probability of a forest-cover field, giving forest masses and open meadows; `TREES` then counts grid points, not trees, and grass thins under the canopy. |
//! | `STAGES`      | all     | Comma-separated stage numbers to measure, e.g. `1,3`. The empty scene (0) always runs. |
//! | `CASCADES`    | 4       | Sun shadow cascades. |
//! | `SHADOW_DIST` | 600     | Distance in metres the sun's shadows reach. |
//! | `SHADOW_MAP`  | 2048    | Side in texels of each cascade's shadow map. |
//! | `CASCADE_EVERY` | 2     | Render the sun's cascades after the first every N frames, staggered (`ShadowCascadeUpdateInterval`). |
//! | `TERRAIN_SHADOWS` | 1   | With `HILLS`: whether the terrain casts shadows. |
//! | `HILLS`       | 0       | Height in metres of rolling hills under the forest. `0` = flat ground. |
//! | `TERRAIN`     | clusters | With `HILLS`: `clusters` draws the hills as a meshlet mesh, so they hide the trees behind them; `mesh` draws an ordinary mesh, which hides nothing from meshlet culling. |
//! | `HEIGHT`      | 1080    | Window height in pixels, at 16:9. `720` shows what rendering at 720p for an upscaler would cost. |
//! | `STAGE_SECS`  | 8       | Seconds measured per stage. |
//! | `SETTLE_SECS` | 3       | Seconds ignored at the start of each stage. |
//! | `WARMUP_SECS` | 6       | Seconds ignored at the start of the first two stages. |
//! | `FLY`         | 0       | `1` = no bench: fly freely with the settings below. |
//! | `FLY_PITCH`   | 0       | With `FLY`: degrees to tilt the starting view up. |
//! | `PIXEL_ERROR` | 1       | With `FLY`: detail error allowed on screen, in pixels. |
//! | `SHADOW_ERROR`| 2       | With `FLY`: detail error allowed in shadows, in camera pixels (0 = off). |
//! | `SHADOWS`     | 1       | With `FLY`: sun shadows on or off. |
//! | `LEAVES`      | 1       | Plant the leaf meshes. `0` draws bare trees. |
//! | `BACK_FACES`  | 0       | Bake leaf back faces instead of drawing leaves two-sided. |
//! | `SLOTS_LOG2`  | 21      | log2 of `MeshletPlugin::cluster_buffer_slots`. |
//! | `TREE`        | the four medlar variants | Comma-separated asset paths of the trees to plant; each tree picks one at random. |
//! | `TREE_SCALE`  | 1       | Scale applied to every tree. |
//! | `SCREENSHOT`  | none    | Path prefix: saves `<prefix>_<stage>.png` as each stage starts measuring. With `FLY`: path of one still, saved after the warm-up, then the bench quits. |
//! | `MAX_PARTS`   | all     | Bake only the first N parts (quick tests; uses its own cache). |

use bevy::platform::collections::HashMap;
use bevy::{
    anti_alias::smaa::Smaa,
    camera::Exposure,
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin},
    core_pipeline::tonemapping::Tonemapping,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    light::{
        atmosphere::ScatteringMedium, Atmosphere, AtmosphereEnvironmentMapLight,
        CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster,
        ShadowCascadeUpdateInterval, SunDisk,
    },
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::experimental::meshlet::{
        MeshletCell, MeshletLodSettings, MeshletMesh, MeshletMesh3d, MeshletPlugin,
        MeshletTwoSided, MeshletWind, MeshletWindSway,
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    },
    pbr::{AtmosphereSettings, DistanceFog, FogFalloff},
    prelude::*,
    render::{
        render_resource::AsBindGroup,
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

/// Part of the cache file names. Bump it when the baking code changes what it produces.
const BAKE_VERSION: &str = "voxel5";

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
    cloud_steps: u32,
    cloud_thickness: f32,
    wind: f32,
    stages: Option<Vec<usize>>,
    cascades: usize,
    shadow_distance: f32,
    shadow_map: usize,
    terrain_shadows: bool,
    cascade_every: u32,
    meadow: bool,
    fog: f32,
    grass_radius: f32,
    terrain_clusters: bool,
    churn: usize,
    altitude: f32,
    height: u32,
    stage_secs: f32,
    settle_secs: f32,
    warmup_secs: f32,
    fly: bool,
    back_faces: bool,
    leaves: bool,
    tree_paths: Vec<String>,
    tree_scale: f32,
    max_parts: usize,
    screenshot: Option<String>,
}

impl Config {
    fn from_env() -> Self {
        Self {
            trees: env_or("TREES", 2500),
            spacing: env_or("SPACING", 8.0),
            cell: env_or("CELL", 0.0),
            hills: env_or("HILLS", 0.0),
            grass: env_or("GRASS", 0.0),
            look: env_or("LOOK", 1u8) != 0,
            sky: env_or("SKY", 1u8) != 0,
            clouds: env_or("CLOUDS", 0.42),
            cloud_steps: env_or("CLOUD_STEPS", 16),
            cloud_thickness: env_or("CLOUD_THICKNESS", 1000.0),
            wind: env_or("WIND", 1.0),
            stages: std::env::var("STAGES").ok().map(|list| {
                list.split(',')
                    .filter_map(|stage| stage.trim().parse().ok())
                    .collect()
            }),
            cascades: env_or("CASCADES", 4),
            shadow_distance: env_or("SHADOW_DIST", 600.0),
            shadow_map: env_or("SHADOW_MAP", 2048),
            terrain_shadows: env_or("TERRAIN_SHADOWS", 1u8) != 0,
            cascade_every: env_or("CASCADE_EVERY", 2),
            meadow: env_or("LAYOUT", "grid".to_string()) == "meadow",
            fog: env_or("FOG", 9000.0),
            grass_radius: env_or("GRASS_RADIUS", 200.0),
            terrain_clusters: env_or("TERRAIN", "clusters".to_string()) != "mesh",
            churn: env_or("CHURN", 0),
            altitude: env_or("ALTITUDE", 60.0),
            height: env_or("HEIGHT", 1080),
            stage_secs: env_or("STAGE_SECS", 8.0),
            settle_secs: env_or("SETTLE_SECS", 3.0),
            warmup_secs: env_or("WARMUP_SECS", 6.0),
            fly: env_or("FLY", 0u8) != 0,
            back_faces: env_or("BACK_FACES", 0u8) != 0,
            leaves: env_or("LEAVES", 1u8) != 0,
            tree_paths: env_or(
                "TREE",
                ["A", "B", "C", "D"]
                    .map(|v| format!("trade_wind/Tree_Japanese_Medlar_01_{v}.glb"))
                    .join(","),
            )
            .split(',')
            .map(|path| path.trim().to_string())
            .filter(|path| !path.is_empty())
            .collect(),
            tree_scale: env_or("TREE_SCALE", 1.0),
            max_parts: env_or("MAX_PARTS", usize::MAX),
            screenshot: std::env::var("SCREENSHOT").ok(),
        }
    }

    /// Ground height in metres at `x`, `z`: a few octaves of crossed waves, rotated against
    /// each other so no ridge lines up with the planting grid. Between 0 and `HILLS`.
    fn ground_height(&self, x: f32, z: f32) -> f32 {
        if self.hills <= 0.0 {
            return 0.0;
        }
        let (mut sum, mut amplitude, mut total, mut wavelength) = (0.0, 1.0, 0.0, 500.0);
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
        self.hills * 0.5 * (sum / total + 1.0)
    }

    /// Fraction of the ground covered by forest at `x`, `z`, from 0 (meadow) to 1 (closed
    /// canopy). Always 1 on the `grid` layout.
    fn forest_cover(&self, x: f32, z: f32) -> f32 {
        if !self.meadow {
            return 1.0;
        }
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
        // About half the land under forest, with edges a few tens of metres wide
        let t = (sum / total) * 5.0 + 0.5;
        t.clamp(0.0, 1.0)
    }

    /// Half the side of the square the forest covers, in metres.
    fn half_extent(&self) -> f32 {
        (self.trees.max(1) as f32).sqrt().ceil() * self.spacing * 0.5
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

/// The two halves of a tree. Leaves get their own mesh so they can have their own material
/// and be drawn two-sided.
#[derive(Resource)]
struct TreeMeshes {
    /// Bark and leaves of each tree in `TREE`.
    variants: Vec<(Handle<MeshletMesh>, Handle<MeshletMesh>)>,
}

#[derive(Resource)]
enum Phase {
    /// Trees whose glTF is loading to be baked, by index in `TREE`, and the trees ready so far.
    Baking {
        pending: Vec<(usize, Handle<Gltf>)>,
        done: Vec<Option<(Handle<MeshletMesh>, Handle<MeshletMesh>)>>,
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

fn main() {
    let config = Config::from_env();
    let wind = config.wind;
    let slots_log2: u32 = env_or("SLOTS_LOG2", 21).min(25);
    let resolution = WindowResolution::new(config.height * 16 / 9, config.height)
        .with_scale_factor_override(1.0);

    App::new()
        .insert_resource(DirectionalLightShadowMap {
            size: config.shadow_map,
        })
        .insert_resource(
            if config.look && config.sky && env_or("SKY_ENV_SIZE", 0u32) > 0 {
                // The atmosphere lights the scene
                GlobalAmbientLight::NONE
            } else if config.look {
                // Sky light, at sunlight exposure. Brighter under the atmosphere, whose camera
                // exposure is lower
                GlobalAmbientLight {
                    color: Color::srgb(0.85, 0.92, 1.0),
                    brightness: if config.sky { 12000.0 } else { 6000.0 },
                    ..default()
                }
            } else {
                GlobalAmbientLight {
                    brightness: 300.0,
                    ..default()
                }
            },
        )
        .insert_resource(ClearColor(Color::srgb(0.55, 0.72, 0.9)))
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
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Trade Wind: meshlet forest bench".into(),
                    resolution,
                    present_mode: PresentMode::AutoNoVsync,
                    ..default()
                }),
                ..default()
            }),
            MeshletPlugin {
                cluster_buffer_slots: 1 << slots_log2,
            },
            FreeCameraPlugin,
            MaterialPlugin::<CloudMaterial>::default(),
        ))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                bake_when_loaded,
                run_sweep,
                fly_bench_path,
                churn_cells,
                stream_grass,
                follow_clouds,
            )
                .chain(),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    config: Res<Config>,
    asset_server: Res<AssetServer>,
    mut meshlets: ResMut<Assets<MeshletMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut scattering_media: ResMut<Assets<ScatteringMedium>>,
    mut cloud_materials: ResMut<Assets<CloudMaterial>>,
) {
    let half = config.half_extent();
    if config.look && config.sky {
        commands.spawn(Atmosphere::earth(
            scattering_media.add(ScatteringMedium::earth(256, 256)),
        ));
    }

    let mut camera = commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        Projection::Perspective(PerspectiveProjection {
            far: 20_000.0,
            ..default()
        }),
        Transform::from_xyz(
            half * 0.6,
            config.ground_height(half * 0.6, half * 0.6) + config.altitude,
            half * 0.6,
        )
        .looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::Y)
        .with_rotation_local_x(env_or("FLY_PITCH", 0.0_f32).to_radians()),
    ));
    if config.look && config.sky {
        camera.insert((
            Exposure { ev100: 13.5 },
            Tonemapping::AgX,
            Smaa::default(),
            // Lighter than the defaults: these are rebuilt every frame and the sky changes
            // slowly at this scale
            AtmosphereSettings {
                transmittance_lut_samples: 20,
                multiscattering_lut_dirs: 32,
                multiscattering_lut_samples: 10,
                sky_view_lut_size: UVec2::new(256, 128),
                ..default()
            },
        ));
        let env_size: u32 = env_or("SKY_ENV_SIZE", 0);
        if env_size > 0 {
            camera.insert(AtmosphereEnvironmentMapLight {
                size: UVec2::splat(env_size),
                ..default()
            });
        }
    } else if config.look {
        camera.insert((
            Exposure::SUNLIGHT,
            Tonemapping::AgX,
            Smaa::default(),
            DistanceFog {
                color: Color::srgb(0.72, 0.80, 0.88),
                directional_light_color: Color::srgb(1.0, 0.92, 0.78),
                directional_light_exponent: 24.0,
                falloff: FogFalloff::from_visibility(config.fog),
            },
        ));
    }
    if config.fly {
        camera.insert(FreeCamera::default());
    } else {
        camera.insert(BenchCamera);
    }

    commands.spawn((
        DirectionalLight {
            illuminance: if config.look {
                light_consts::lux::RAW_SUNLIGHT
            } else {
                light_consts::lux::FULL_DAYLIGHT
            },
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: config.cascades,
            first_cascade_far_bound: 30.0_f32.min(config.shadow_distance * 0.25),
            maximum_distance: config.shadow_distance,
            ..default()
        }
        .build(),
        ShadowCascadeUpdateInterval(config.cascade_every),
        SunDisk::EARTH,
        Transform::from_rotation(sun_rotation()),
    ));

    if config.look && config.clouds > 0.0 {
        let towards_sun = sun_rotation() * Vec3::Z;
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::new(
                Vec3::NEG_Y,
                Vec2::splat(CLOUD_LAYER_HALF_SIDE),
            ))),
            MeshMaterial3d(cloud_materials.add(CloudMaterial {
                params: Vec4::new(config.clouds, 0.12, 6.0, 2.0),
                sun: towards_sun.extend(1.0),
                slab: Vec4::new(
                    CLOUD_ALTITUDE,
                    config.cloud_thickness,
                    config.cloud_steps as f32,
                    CLOUD_LONGEST_MARCH,
                ),
            })),
            Transform::from_xyz(0.0, CLOUD_ALTITUDE, 0.0),
            NotShadowCaster,
            CloudLayer,
        ));
    }

    let ground = half * 2.0 + 400.0;
    let ground_material = MeshMaterial3d(materials.add(StandardMaterial {
        base_color: if config.look {
            Color::srgb(0.12, 0.25, 0.04)
        } else {
            Color::srgb(0.20, 0.26, 0.12)
        },
        perceptual_roughness: 1.0,
        ..default()
    }));
    if config.hills <= 0.0 {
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
        let mut material = |(r, g, b): (f32, f32, f32), roughness: f32| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                perceptual_roughness: roughness,
                reflectance: 0.35,
                ..default()
            })
        };
        let shades = [(0.16, 0.38, 0.04), (0.24, 0.46, 0.06), (0.12, 0.30, 0.04)];
        let (grass_mesh, stems, heads) = grass_meshlet_meshes(&config);
        commands.insert_resource(GrassAssets {
            patch: meshlets.add(grass_mesh),
            materials: shades.map(|shade| material(shade, 0.9)).to_vec(),
            flower_stems: meshlets.add(stems),
            flower_heads: meshlets.add(heads),
            stem_material: material((0.12, 0.30, 0.04), 0.9),
            head_materials: vec![
                material((0.95, 0.78, 0.18), 0.6),
                material((0.92, 0.92, 0.82), 0.6),
            ],
        });
    }

    // Load each tree's cached meshlet meshes if both are there, else load its glTF to bake it.
    let mut pending = Vec::new();
    let mut done = Vec::new();
    for (index, tree) in config.tree_paths.iter().enumerate() {
        let [bark, leaves] = ["bark", "leaves"].map(|part| {
            File::open(config.cache_path_for(tree, part))
                .ok()
                .and_then(|f| MeshletMesh::read_from(&mut BufReader::new(f)).ok())
        });
        if let (Some(bark), Some(leaves)) = (bark, leaves) {
            info!("Loaded the cached meshlet meshes of {tree}.");
            report_tree(&bark, &leaves);
            done.push(Some((meshlets.add(bark), meshlets.add(leaves))));
        } else {
            info!("No meshlet cache yet for {tree}, loading it to bake it.");
            pending.push((index, asset_server.load(tree.clone())));
            done.push(None);
        }
    }
    if pending.is_empty() {
        commands.insert_resource(TreeMeshes {
            variants: done.into_iter().flatten().collect(),
        });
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

    fn into_mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_indices(Indices::U32(self.indices))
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

    let bake = |part: &str, soup: Soup| {
        let start = Instant::now();
        info!("Building the {part} cluster hierarchy, this is the slow step...");
        let meshlet_mesh = MeshletMesh::from_mesh(
            &soup.into_mesh(),
            MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
        )
        .expect("mesh should convert to a meshlet mesh");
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
    let bark = bake("bark", bark);
    let leaves = bake("leaves", leaves);
    report_tree(&bark, &leaves);

    let Phase::Baking { pending, done } = &mut *phase else {
        unreachable!();
    };
    pending.retain(|(i, _)| *i != index);
    done[index] = Some((meshlets.add(bark), meshlets.add(leaves)));
    if pending.is_empty() {
        commands.insert_resource(TreeMeshes {
            variants: core::mem::take(done).into_iter().flatten().collect(),
        });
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
    for distance in [0.0, 10.0, 25.0, 50.0, 100.0, 200.0, 400.0, f32::INFINITY] {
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
fn hash(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

fn plant_forest(
    commands: &mut Commands,
    config: &Config,
    tree: &TreeMeshes,
    materials: &mut Assets<StandardMaterial>,
) {
    let bark_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.23, 0.17, 0.12),
        perceptual_roughness: 0.95,
        ..default()
    });
    let leaf_material = materials.add(StandardMaterial {
        base_color: if config.look {
            Color::srgb(0.10, 0.28, 0.04)
        } else {
            Color::srgb(0.13, 0.33, 0.08)
        },
        perceptual_roughness: 0.7,
        ..default()
    });

    let side = (config.trees as f32).sqrt().ceil() as usize;
    let half = config.half_extent();
    let variants = tree.variants.len();
    let mut cells: HashMap<(i32, i32, usize), Vec<Transform>> = HashMap::default();
    let mut planted = 0;
    for i in 0..config.trees {
        let seed = i as u32 * 4 + 17;
        let (col, row) = ((i % side) as f32, (i / side) as f32);
        let jitter = Vec2::new(hash(seed), hash(seed + 1)) - 0.5;
        let (x, z) = (
            (col + 0.5 + jitter.x * 0.8) * config.spacing - half,
            (row + 0.5 + jitter.y * 0.8) * config.spacing - half,
        );
        if hash(seed + 5) >= config.forest_cover(x, z) {
            continue;
        }
        planted += 1;
        // Sunk a little so roots stay in the ground on slopes
        let transform = Transform::from_xyz(x, config.ground_height(x, z) - 0.3, z)
            .with_rotation(Quat::from_rotation_y(hash(seed + 2) * TAU))
            .with_scale(Vec3::splat(
                (0.8 + hash(seed + 3) * 0.6) * config.tree_scale,
            ));
        let variant = (hash(seed + 6) * variants as f32) as usize % variants;
        let (bark, leaf) = &tree.variants[variant];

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
    for ((_, _, variant), instances) in cells {
        let cell = MeshletCell::new(instances);
        let (bark, leaf) = &tree.variants[variant];
        commands.spawn((
            MeshletMesh3d(bark.clone()),
            MeshMaterial3d(bark_material.clone()),
            MeshletWindSway(TREE_SWAY),
            cell.clone(),
        ));
        if !config.leaves {
            continue;
        }
        let mut leaves = commands.spawn((
            MeshletMesh3d(leaf.clone()),
            MeshMaterial3d(leaf_material.clone()),
            MeshletWindSway(TREE_SWAY),
            cell,
        ));
        if !config.back_faces {
            leaves.insert(MeshletTwoSided);
        }
    }

    let parts = if config.leaves { 2 } else { 1 };
    info!(
        "Planted {} trees ({} meshlet instances, {}) over {:.0} m x {:.0} m.",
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
    mut exit: MessageWriter<AppExit>,
) {
    let (Some(Phase::Ready), Some(tree)) = (phase.as_deref(), tree) else {
        return;
    };

    if config.fly {
        if !sweep.planted {
            sweep.planted = true;
            sweep.stage_started = Some(Instant::now());
            plant_forest(&mut commands, &config, &tree, &mut materials);
            *lod_settings = lod(
                env_or("PIXEL_ERROR", 1.0),
                env_or("PIXEL_ERROR", 1.0),
                env_or("SHADOW_ERROR", 2.0),
            );
            for mut light in &mut lights {
                light.shadow_maps_enabled = env_or("SHADOWS", 1u8) != 0;
            }
        }
        // With a screenshot path: save one still from the starting viewpoint, then quit
        if let (Some(path), Some(started)) = (&config.screenshot, sweep.stage_started) {
            let elapsed = started.elapsed().as_secs_f32();
            if elapsed > config.warmup_secs && sweep.frame_ms.is_empty() {
                sweep.frame_ms.push(0.0);
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path.clone()));
            }
            if elapsed > config.warmup_secs + config.settle_secs {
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
            plant_forest(&mut commands, &config, &tree, &mut materials);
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
            .spawn(Screenshot::primary_window())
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
        match (config.hills > 0.0, config.terrain_clusters) {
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
        config.height * 16 / 9,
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
            positions.push([x, config.ground_height(x, z), z]);
            let dx = config.ground_height(x + step, z) - config.ground_height(x - step, z);
            let dz = config.ground_height(x, z + step) - config.ground_height(x, z - step);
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

/// [`terrain_mesh`] as a meshlet mesh, baked once and cached next to the tree.
fn terrain_meshlet_mesh(config: &Config, size: f32) -> MeshletMesh {
    let path = config.cache_path(&format!("terrain_{size:.0}m_{:.0}m", config.hills));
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
const TREE_SWAY: f32 = 0.002;
const GRASS_SWAY: f32 = 0.3;

/// Side in metres of one grass patch mesh.
const GRASS_PATCH: f32 = 2.0;
/// Side in metres of the cells grass patches are streamed in.
const GRASS_CELL: f32 = 16.0;
/// Fraction of `GRASS_RADIUS` from which grass thins out towards the edge.
const GRASS_FADE_START: f32 = 0.55;
/// Flowers per grass patch where flowers are densest.
const FLOWERS_PER_PATCH: u32 = 90;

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
        let across = Vec3::new(facing.cos(), 0.0, facing.sin());
        let lean = Vec3::new(-facing.sin(), 0.0, facing.cos());
        let point = |t: f32| base + Vec3::Y * (height * t) + lean * (bend * height * t * t);
        let tangent = (point(0.5) - point(0.4)).normalize();
        let normal = (tangent.cross(across).normalize() * 0.4 + Vec3::Y).normalize();
        let first = self.positions.len() as u32;
        for &(t, width) in rows {
            let centre = point(t);
            for side in [-1.0, 1.0] {
                self.vertex(
                    centre + across * (side * half_width * width),
                    normal,
                    [(side + 1.0) * 0.5, t],
                );
            }
        }
        self.vertex(point(1.0), normal, [0.5, 1.0]);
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
    for blade in 0..blades {
        let seed = blade * 8 + 1001;
        let base = Vec3::new(
            (hash(seed) - 0.5) * GRASS_PATCH,
            0.0,
            (hash(seed + 1) - 0.5) * GRASS_PATCH,
        );
        // Taller in clumps a few tens of centimetres across
        let clump = 0.5 + 0.5 * (base.x * 4.1 + 0.7).sin() * (base.z * 3.7 + 1.9).cos();
        let facing = hash(seed + 4) * TAU;
        let bend = 0.1 + hash(seed + 5) * 0.4;
        if hash(seed + 6) < 0.08 {
            // A seed stem
            let height = 0.7 + hash(seed + 2) * 0.5;
            mesh.blade(
                base,
                height,
                0.006,
                facing,
                bend * 0.5,
                &[(0.0, 1.0), (0.6, 0.8), (0.85, 1.6)],
            );
        } else {
            let height = (0.2 + hash(seed + 2).powf(1.5) * 0.4) * (0.6 + clump * 0.9);
            let half_width = 0.012 + hash(seed + 3) * 0.012;
            mesh.blade(
                base,
                height,
                half_width,
                facing,
                bend,
                &[(0.0, 1.0), (0.45, 0.8), (0.8, 0.45)],
            );
        }
    }
    mesh.into_mesh()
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
        let height = 0.55 + hash(seed + 2) * 0.5;
        let facing = hash(seed + 3) * TAU;
        let bend = hash(seed + 4) * 0.15;
        stems.blade(base, height, 0.004, facing, bend, &[(0.0, 1.0), (0.9, 1.0)]);

        let lean = Vec3::new(-facing.sin(), 0.0, facing.cos());
        let top = base + Vec3::Y * height + lean * (bend * height);
        let radius = 0.035 + hash(seed + 5) * 0.025;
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
    let grass = bake_cached(config, &format!("grass2_{:.0}", config.grass), || {
        grass_patch_mesh(config)
    });
    let stems = bake_cached(config, "flower_stems2", || flower_patch_meshes().0);
    let heads = bake_cached(config, "flower_heads2", || flower_patch_meshes().1);
    (grass, stems, heads)
}

/// Where flowers grow, from 0 (none) to 1: drifts a few tens of metres across, in meadows.
fn flower_density(config: &Config, x: f32, z: f32) -> f32 {
    let drift =
        (x / 37.0 + 0.4).sin() * (z / 29.0 + 1.3).cos() + 0.5 * (x / 13.0 - z / 17.0 + 2.1).sin();
    let open = 1.0 - config.forest_cover(x, z);
    ((drift + 0.1) * 1.5).clamp(0.0, 1.0) * open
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
) {
    let (Some(grass), Ok(camera)) = (grass, camera.single()) else {
        return;
    };
    let eye = camera.translation();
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
                // Tilt the patch onto the ground
                let step = 0.5;
                let normal = Vec3::new(
                    config.ground_height(x - step, z) - config.ground_height(x + step, z),
                    2.0 * step,
                    config.ground_height(x, z - step) - config.ground_height(x, z + step),
                )
                .normalize();
                // Taller grass in hollows and open meadow
                let lush = 1.0 - config.ground_height(x, z) / config.hills.max(1.0);
                let tall = (0.75 + 0.5 * lush.clamp(0.0, 1.0) + hash(seed + 3) * 0.3) * keep;
                let rotation = Quat::from_rotation_arc(Vec3::Y, normal)
                    * Quat::from_rotation_y(hash(seed + 2) * TAU);
                let origin = Vec3::new(x, config.ground_height(x, z) - 0.03, z);
                patches[(hash(seed + 4) * shades as f32) as usize % shades].push(
                    Transform::from_translation(origin)
                        .with_rotation(rotation)
                        .with_scale(Vec3::new(1.0, tall, 1.0)),
                );
                if hash(seed + 8) < flower_density(&config, x, z) {
                    let colour = if hash(seed + 9) < 0.8 { 0 } else { 1 };
                    flowers[colour % colours].push(
                        Transform::from_translation(origin)
                            .with_rotation(rotation)
                            .with_scale(Vec3::new(1.0, tall, 1.0)),
                    );
                }
            }
        }
        let mut entities = Vec::new();
        let mut spawn = |mesh: &Handle<MeshletMesh>,
                         material: &Handle<StandardMaterial>,
                         transforms: Vec<Transform>| {
            if transforms.is_empty() {
                return;
            }
            entities.push(
                commands
                    .spawn((
                        MeshletMesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        MeshletCell::new(transforms),
                        MeshletTwoSided,
                        NotShadowCaster,
                        MeshletWindSway(if config.wind > 0.0 { GRASS_SWAY } else { 0.0 }),
                    ))
                    .id(),
            );
        };
        for (transforms, material) in patches.into_iter().zip(&grass.materials) {
            spawn(&grass.patch, material, transforms);
        }
        let all_flowers: Vec<Transform> = flowers.iter().flatten().copied().collect();
        spawn(&grass.flower_stems, &grass.stem_material, all_flowers);
        for (transforms, material) in flowers.into_iter().zip(&grass.head_materials) {
            spawn(&grass.flower_heads, material, transforms);
        }
        cells.0.insert(key, (band(key), entities));
    }
}

/// The sun's orientation: light travels along its -Z.
fn sun_rotation() -> Quat {
    Quat::from_euler(EulerRot::ZYX, 0.0, PI * -0.2, PI * -0.22)
}

/// Height in metres of the cloud layer.
const CLOUD_ALTITUDE: f32 = 1800.0;
/// Longest stretch of a view ray marched through the cloud slab, in metres.
const CLOUD_LONGEST_MARCH: f32 = 3500.0;
/// Half the side in metres of the cloud plane, which follows the camera.
const CLOUD_LAYER_HALF_SIDE: f32 = 18_000.0;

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
}

impl Material for CloudMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trade_wind_clouds.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

#[derive(Component)]
struct CloudLayer;

/// Keeps the cloud plane above the camera; the clouds themselves are fixed in the world.
fn follow_clouds(
    camera: Query<&GlobalTransform, With<Camera3d>>,
    mut clouds: Query<&mut Transform, With<CloudLayer>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    for mut transform in &mut clouds {
        let eye = camera.translation();
        transform.translation = Vec3::new(eye.x, CLOUD_ALTITUDE, eye.z);
    }
}

trait RotateLocalX {
    fn with_rotation_local_x(self, angle: f32) -> Self;
}

impl RotateLocalX for Transform {
    fn with_rotation_local_x(mut self, angle: f32) -> Self {
        self.rotate_local_x(angle);
        self
    }
}
