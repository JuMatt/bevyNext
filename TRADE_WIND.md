# Trade Wind engine notes

Working notes for the private Bevy fork behind Trade Wind, an albatross flight game over
Tahiti and Moorea rebuilt 1:1. Read this first when picking the work up.

## Ground rules

- **Private.** `origin` is the public fork `JuMatt/bevyNext`. Do not push this branch there,
  and do not open upstream pull requests. Work stays in local commits until a private remote
  exists.
- **Target machine only:** Apple M2 Pro, 16 GB, Metal. No other GPU matters.
- **Performance target:** 1080p at 30 fps (33.3 ms per frame). Rendering at 720p with a
  spatial upscaler is acceptable. No temporal upscaling, no frame interpolation, no ray tracing.
- **Architecture chosen by Julien:**
  - cluster LOD (virtual geometry) with voxels for far representations, no impostors;
  - screen-space + voxel hybrid global illumination;
  - proxies without instance data for very far representations.
- `assets/trade_wind/` is git-ignored: it holds a licensed tree and baked caches.

## Layout

- This worktree: branch `trade-wind-0.20`, based on Bevy `v0.20.1` (Rust 1.97.1, wgpu 30).
  Avian 0.8 and Hanabi 0.20 need exactly this Bevy version.
- `../bevyNext`: the main checkout, branch `meshlet-storage-visibility-buffer` on Bevy main.
  Not used for the game. Its `.git` holds some `stale-*` files left by a sandboxed shell that
  could not delete git lock files; they can be deleted.
- `../000N-*.patch`: the same commits as patch files. Redundant with the branch.
- `../tree_japanese_medlar_01_usd`, `../tree_japanese_medlar_01_glb`: the test tree (four
  variants A to D in USD, variant A converted to glTF, no textures in the download).
- `../grass_clumps_rbojr_ue_mid`: alpha-card grass clumps with textures. Not used yet.

## What the fork changes (all under `crates/bevy_pbr/src/meshlet/` unless noted)

1. **Runs on the M2 Pro.** Upstream needs 64-bit texture atomics (M3 and later). Without
   them the visibility buffer is now a storage buffer written with 64-bit atomic max
   (`MESHLET_VISIBILITY_BUFFER_STORAGE` shader def). Images match the texture path exactly.
   Also fixes an upstream bug in `bevy_core_pipeline`'s `downsample_depth.wesl`, where the
   meshlet depth pyramid read cluster ids instead of depth.
2. **Voxel levels of detail** (`from_mesh.rs`). Where triangle simplification cannot reduce a
   group well, the group becomes voxel proxy triangles: one per voxel side, with the summed
   area, facing the way one source triangle faces (drawn in proportion to area). Rules:
   - only loose geometry (8 or more separate pieces) or thin geometry (narrower than its
     voxels) may become voxels; continuous surfaces stay triangles;
   - voxels are taken when their error beats the simplifier's, or when simplification has
     lost a fifth of the surface area;
   - an error budget per level stops one badly collapsed group from holding a whole branch
     of the hierarchy at full detail (this was the cause of two separate stalls).
3. **`MeshletLodSettings`** (resource): allowed error in pixels for cameras, in texels for
   shadow maps, and a cap that stops shadow casters refining past what the camera could
   resolve on the caster.
4. **`MeshletTwoSided`** (component): draw and light both faces of an instance. Leaves use
   it instead of baked back faces, which also lets them simplify far better.
5. Hidden entities are no longer extracted, and level-of-detail selection honours instance
   scale under perspective.
6. `MeshletMesh::read_from` / `write_to` / `cluster_count` / `cut_at_error` for baking and
   inspecting outside the asset processor.

The builder logs one line per level at debug level:
`RUST_LOG=warn,bevy_pbr::meshlet=debug,meshlet_forest=info`.

## The bench

```
cargo run --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

Plants 2,500 trees on 400 m x 400 m, flies the same arc once per stage and prints a table.
The first stage is the scene before planting, so "forest ms" is the forest alone. Options are
environment variables, documented at the top of `examples/3d/meshlet_forest.rs`
(`TREES`, `HEIGHT=720`, `FLY=1`, `SCREENSHOT`, ...). The first run after a builder change
rebakes the tree (about 11 s); bump `BAKE_VERSION` in the example when the builder changes
what it produces.

Per-pass GPU timings are not available on Metal through Bevy's diagnostics, so the stages
are the only breakdown. Light stages (a few ms) are noisy; trust differences of several ms.

### History on the M2 Pro (2,500 trees, 1080p, mean frame time)

| Build | No shadows | With shadows |
|---|---|---|
| Stock cluster LOD | - | 937 ms |
| First voxel levels | 13.1 ms | 53.3 ms |
| + two-sided leaves, thresholds, area-preserving voxels | 10.7 ms | 49.8 ms |
| + error budget (current) | 4.1 ms | 14.0 ms |

Current table: empty scene 2.6 ms; 1 px without shadows 4.1 ms; 1 px with shadows at full
detail 17.7 ms; 1 px with shadows matched to the camera 14.0 ms; the 2 px stages are no
faster, so the remaining shadow cost (about 10 ms for four 2048 cascades) is no longer
bound by triangle count.

## Not done yet, roughly in order

1. **Scaling to millions of instances.** Today every instance is an entity, re-sent to the GPU
   every frame, and tested one by one. Needed before any large-world test:
   - cells of trees culled and streamed as units;
   - drawing a far tree's coarsest level straight from the instance test, skipping the
     hierarchy walk;
   - one merged proxy per forest patch beyond some distance (the "proxies without instance
     data" of the architecture).
2. **Terrain through the cluster path.** Only cluster geometry occludes cluster geometry, so
   mountains must be clusters to hide the forest behind them.
3. **Shadows.** Options, cheapest first: update far cascades less often; coarser shadow maps
   plus Bevy's screen-space contact shadows for near detail; virtual shadow maps (best
   quality, largest build, and it needs item 1 first).
4. **Wind, textures, grass.** The bench tree is untextured and static. The cluster path has
   no vertex animation and no alpha masking; the grass asset is alpha cards.
5. **Spatial upscaling.** `bevy_metalfx` 0.5 targets Bevy 0.20 and wgpu 30 and has a spatial
   mode. Untested with this fork.
6. Sky, volumetric clouds, water, global illumination. Bevy 0.20.1 ships atmospheric
   scattering, volumetric fog, screen-space reflections, contact shadows, visibility-bitmask
   ambient occlusion and AgX tonemapping. It has no water, no volumetric clouds and no
   virtual shadow maps.

## Things that cost time once already

- Homebrew on this Mac is the Intel build under Rosetta and cannot upgrade Rust. Rust comes
  from rustup (`stable-aarch64-apple-darwin`); `which rustc` must print `~/.cargo/bin/rustc`.
- Bakes are not bit-identical between machines, so judge the builder by the per-distance
  table it prints here, not by numbers from elsewhere.
- The cluster path needs `Msaa::Off` and opaque materials.
