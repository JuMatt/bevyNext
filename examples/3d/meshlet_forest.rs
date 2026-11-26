//! Trade Wind R2 bench: a forest of one tree drawn as meshlet clusters, timed at 1080p.
//!
//! The tree is a glTF made of instanced parts. On the first run the parts are merged into
//! one mesh per material, converted to meshlet meshes and cached next to the glTF, which
//! takes a few minutes. Later runs load the cache.
//!
//! Settings are environment variables:
//!
//! | Variable     | Default | Meaning |
//! |--------------|---------|---------|
//! | `TREES`      | 2500    | Trees planted. `0` gives the empty-scene baseline. |
//! | `SPACING`    | 8       | Grid spacing in metres, jittered. |
//! | `BENCH_SECS` | 20      | Seconds measured after warm-up. `0` = fly freely, no exit. |
//! | `WARMUP_SECS`| 6       | Seconds ignored before measuring. |
//! | `ALTITUDE`   | 60      | Camera height in metres on the bench path. |
//! | `SHADOWS`    | 1       | Sun shadow cascades on or off. |
//! | `TWO_SIDED`  | 1       | Bake leaf cards with back faces, since meshlets cull back faces. |
//! | `LEAVES`     | 1       | Plant the leaf meshes. `0` draws bare trees. |
//! | `SLOTS_LOG2` | 21      | log2 of `MeshletPlugin::cluster_buffer_slots`. |
//! | `TREE`       | trade_wind/Tree_Japanese_Medlar_01_A.glb | Asset path of the tree. |
//! | `SCREENSHOT` | none    | Path of a PNG saved when measuring starts. |
//! | `MAX_PARTS`  | all     | Bake only the first N parts (quick tests; uses its own cache). |

use bevy::{
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin},
    diagnostic::DiagnosticsStore,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    pbr::experimental::meshlet::{
        MeshletMesh, MeshletMesh3d, MeshletPlugin,
        MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR,
    },
    prelude::*,
    render::view::screenshot::{save_to_disk, Screenshot},
    window::{PresentMode, WindowResolution},
};
use std::{
    f32::consts::{PI, TAU},
    fs::File,
    io::{BufReader, BufWriter},
    path::PathBuf,
    time::Instant,
};

/// Part of the cache file names. Bump it when the baking code changes what it produces.
const BAKE_VERSION: &str = "voxel1";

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
    bench_secs: f32,
    warmup_secs: f32,
    altitude: f32,
    shadows: bool,
    two_sided: bool,
    leaves: bool,
    tree: String,
    max_parts: usize,
}

impl Config {
    fn from_env() -> Self {
        Self {
            trees: env_or("TREES", 2500),
            spacing: env_or("SPACING", 8.0),
            bench_secs: env_or("BENCH_SECS", 20.0),
            warmup_secs: env_or("WARMUP_SECS", 6.0),
            altitude: env_or("ALTITUDE", 60.0),
            shadows: env_or("SHADOWS", 1u8) != 0,
            two_sided: env_or("TWO_SIDED", 1u8) != 0,
            leaves: env_or("LEAVES", 1u8) != 0,
            tree: env_or(
                "TREE",
                "trade_wind/Tree_Japanese_Medlar_01_A.glb".to_string(),
            ),
            max_parts: env_or("MAX_PARTS", usize::MAX),
        }
    }

    /// Half the side of the square the forest covers, in metres.
    fn half_extent(&self) -> f32 {
        (self.trees.max(1) as f32).sqrt().ceil() * self.spacing * 0.5
    }

    fn cache_path(&self, part: &str) -> PathBuf {
        let stem = std::path::Path::new(&self.tree)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "tree".into());
        let sides = if self.two_sided { "2s" } else { "1s" };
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
                "{stem}_{part}_{sides}{parts}_{BAKE_VERSION}.meshlet_mesh"
            ))
    }
}

/// The two halves of a tree. Leaves get their own mesh so they can have their own material.
struct TreeMeshes {
    bark: Handle<MeshletMesh>,
    leaves: Handle<MeshletMesh>,
}

#[derive(Resource)]
enum Phase {
    WaitingForGltf(Handle<Gltf>),
    Running,
}

#[derive(Resource, Default)]
struct Bench {
    started: Option<Instant>,
    frame_ms: Vec<f32>,
    done: bool,
}

#[derive(Component)]
struct BenchCamera;

fn main() {
    let config = Config::from_env();
    let slots_log2: u32 = env_or("SLOTS_LOG2", 21).min(25);

    App::new()
        .insert_resource(DirectionalLightShadowMap { size: 2048 })
        .insert_resource(GlobalAmbientLight {
            brightness: 300.0,
            ..default()
        })
        .insert_resource(ClearColor(Color::srgb(0.55, 0.72, 0.9)))
        .insert_resource(config)
        .init_resource::<Bench>()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Trade Wind: meshlet forest bench".into(),
                    resolution: WindowResolution::new(1920, 1080).with_scale_factor_override(1.0),
                    present_mode: PresentMode::AutoNoVsync,
                    ..default()
                }),
                ..default()
            }),
            MeshletPlugin {
                cluster_buffer_slots: 1 << slots_log2,
            },
            FreeCameraPlugin,
        ))
        .add_systems(Startup, setup)
        .add_systems(Update, (bake_when_loaded, fly_bench_path, measure).chain())
        .run();
}

fn setup(
    mut commands: Commands,
    config: Res<Config>,
    asset_server: Res<AssetServer>,
    mut meshlets: ResMut<Assets<MeshletMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let half = config.half_extent();

    let mut camera = commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        Projection::Perspective(PerspectiveProjection {
            far: 20_000.0,
            ..default()
        }),
        Transform::from_xyz(half * 0.6, config.altitude, half * 0.6)
            .looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::Y),
    ));
    if config.bench_secs > 0.0 {
        camera.insert(BenchCamera);
    } else {
        camera.insert(FreeCamera::default());
    }

    commands.spawn((
        DirectionalLight {
            illuminance: light_consts::lux::FULL_DAYLIGHT,
            shadow_maps_enabled: config.shadows,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            first_cascade_far_bound: 30.0,
            maximum_distance: 600.0,
            ..default()
        }
        .build(),
        Transform::from_rotation(Quat::from_euler(EulerRot::ZYX, 0.0, PI * -0.2, PI * -0.22)),
    ));

    let ground = half * 2.0 + 400.0;
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(ground, ground))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.26, 0.12),
            perceptual_roughness: 1.0,
            ..default()
        })),
    ));

    if config.trees == 0 {
        info!("TREES=0: empty-scene baseline, nothing baked or planted.");
        commands.insert_resource(Phase::Running);
        return;
    }

    // Load the cached meshlet meshes if both are there, else wait for the glTF and bake.
    let cached = ["bark", "leaves"].map(|part| {
        let path = config.cache_path(part);
        let mesh = File::open(&path)
            .ok()
            .and_then(|f| MeshletMesh::read_from(&mut BufReader::new(f)).ok());
        (path, mesh)
    });
    match cached {
        [(bark_path, Some(bark)), (_, Some(leaves))] => {
            info!(
                "Loaded cached meshlet meshes from {}",
                bark_path.parent().unwrap().display()
            );
            report_tree(&bark, &leaves);
            let tree = TreeMeshes {
                bark: meshlets.add(bark),
                leaves: meshlets.add(leaves),
            };
            plant_forest(&mut commands, &config, &tree, &mut materials);
            commands.insert_resource(Phase::Running);
        }
        _ => {
            info!("No meshlet cache yet, loading {} to bake it.", config.tree);
            commands.insert_resource(Phase::WaitingForGltf(asset_server.load(&config.tree)));
        }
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
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Phase::WaitingForGltf(handle) = &*phase else {
        return;
    };
    if asset_server.load_state(handle).is_failed() {
        panic!("could not load {}, see the error above", config.tree);
    }
    if !asset_server.is_loaded_with_dependencies(handle) {
        return;
    }
    let gltf = gltfs.get(handle).expect("the glTF just finished loading");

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
                leaves.append(source, &world, config.two_sided);
            } else {
                bark.append(source, &world, false);
            }
        }
    }
    info!(
        "Merged {parts} parts: bark {} triangles, leaves {} triangles{}.",
        bark.indices.len() / 3,
        leaves.indices.len() / 3,
        if config.two_sided {
            " (leaf back faces included)"
        } else {
            ""
        },
    );
    assert!(
        !bark.indices.is_empty() && !leaves.indices.is_empty(),
        "expected both bark and leaf geometry in {}",
        config.tree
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

        let path = config.cache_path(part);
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

    let tree = TreeMeshes {
        bark: meshlets.add(bark),
        leaves: meshlets.add(leaves),
    };
    plant_forest(&mut commands, &config, &tree, &mut materials);
    *phase = Phase::Running;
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
        base_color: Color::srgb(0.13, 0.33, 0.08),
        perceptual_roughness: 0.7,
        ..default()
    });

    let side = (config.trees as f32).sqrt().ceil() as usize;
    let half = config.half_extent();
    for i in 0..config.trees {
        let seed = i as u32 * 4 + 17;
        let (col, row) = ((i % side) as f32, (i / side) as f32);
        let jitter = Vec2::new(hash(seed), hash(seed + 1)) - 0.5;
        let transform = Transform::from_xyz(
            (col + 0.5 + jitter.x * 0.8) * config.spacing - half,
            0.0,
            (row + 0.5 + jitter.y * 0.8) * config.spacing - half,
        )
        .with_rotation(Quat::from_rotation_y(hash(seed + 2) * TAU))
        .with_scale(Vec3::splat(0.8 + hash(seed + 3) * 0.6));

        commands.spawn((
            MeshletMesh3d(tree.bark.clone()),
            MeshMaterial3d(bark_material.clone()),
            transform,
        ));
        if !config.leaves {
            continue;
        }
        commands.spawn((
            MeshletMesh3d(tree.leaves.clone()),
            MeshMaterial3d(leaf_material.clone()),
            transform,
        ));
    }
    info!(
        "Planted {} trees ({} meshlet instances) over {:.0} m x {:.0} m.",
        config.trees,
        config.trees * if config.leaves { 2 } else { 1 },
        half * 2.0,
        half * 2.0
    );
}

/// A slow circle over the forest, looking ahead and down, like a glide over the canopy.
fn fly_bench_path(
    config: Res<Config>,
    bench: Res<Bench>,
    mut camera: Query<&mut Transform, With<BenchCamera>>,
) {
    let Ok(mut transform) = camera.single_mut() else {
        return;
    };
    let seconds = bench.started.map_or(0.0, |s| s.elapsed().as_secs_f32());
    let radius = (config.half_extent() * 0.55).max(20.0);
    // About 25 m/s, an albatross glide, whatever the forest size.
    let angle = seconds * 25.0 / radius;
    let position = Vec3::new(angle.cos() * radius, config.altitude, angle.sin() * radius);
    let ahead = Vec3::new(-angle.sin(), 0.0, angle.cos());
    let target = position + ahead * (radius * 1.2).min(150.0) - Vec3::Y * config.altitude * 0.9;
    *transform = Transform::from_translation(position).looking_at(target, Vec3::Y);
}

fn measure(
    config: Res<Config>,
    phase: Option<Res<Phase>>,
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    mut bench: ResMut<Bench>,
    mut exit: MessageWriter<AppExit>,
    mut commands: Commands,
) {
    if config.bench_secs <= 0.0 || bench.done {
        return;
    }
    if !matches!(phase.as_deref(), Some(Phase::Running)) {
        return;
    }
    let started = *bench.started.get_or_insert_with(Instant::now);
    let elapsed = started.elapsed().as_secs_f32();
    if elapsed < config.warmup_secs {
        return;
    }
    if bench.frame_ms.is_empty()
        && let Ok(path) = std::env::var("SCREENSHOT")
    {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    }
    bench.frame_ms.push(time.delta_secs() * 1000.0);
    if elapsed < config.warmup_secs + config.bench_secs {
        return;
    }
    bench.done = true;

    let mut sorted = bench.frame_ms.clone();
    sorted.sort_by(f32::total_cmp);
    let at = |q: f32| sorted[((sorted.len() - 1) as f32 * q) as usize];
    let mean = sorted.iter().sum::<f32>() / sorted.len() as f32;

    println!("\n===== meshlet_forest bench =====");
    println!(
        "trees {}  spacing {} m  altitude {} m  shadows {}  leaves {}  two-sided leaves {}",
        config.trees,
        config.spacing,
        config.altitude,
        config.shadows,
        config.leaves,
        config.two_sided
    );
    println!(
        "frames {}  mean {:.2} ms ({:.1} fps)  median {:.2}  p95 {:.2}  p99 {:.2}  max {:.2}",
        sorted.len(),
        mean,
        1000.0 / mean,
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    );
    let mut passes: Vec<(String, f64)> = diagnostics
        .iter()
        .filter(|d| d.path().as_str().ends_with("elapsed_gpu"))
        .filter_map(|d| Some((d.path().as_str().to_string(), d.average()?)))
        .filter(|(_, ms)| *ms >= 0.05)
        .collect();
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    if passes.is_empty() {
        println!("(no per-pass GPU timings available on this device)");
    } else {
        println!("GPU time per pass, average ms:");
        for (path, ms) in passes {
            println!("  {ms:7.2}  {path}");
        }
    }
    println!("================================\n");
    exit.write(AppExit::Success);
}
