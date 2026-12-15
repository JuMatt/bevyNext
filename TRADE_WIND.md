# Trade Wind engine notes

Working notes for the Bevy fork behind the game, over the Society Islands rebuilt 1:1. Read this first
when picking the work up.

**Since 15 December 2026 the game is a seaplane game,** Alizé Air (working title): a pilot for hire in
1936 who builds a small airline. It is no longer Trade Wind, the bird's flight this file was first written
for. The design is the user's
[Seaplane game design document](https://claude.ai/artifact/U3R6DRoK84Lfax2NYouwpb#021039ac-ba84). The
game in brief, what the build has for it, and the tech reference are in `docs/trade_wind/journey.md`. The
sections below are the engine's history; where they speak of the bird, read the plane.

## Start here (for a new session)

Everything lives in one Bevy example: `examples/3d/meshlet_forest.rs` (the bench, the scene
setup and every env var, documented in the table at the top of the file) plus its modules in
`examples/3d/meshlet_forest/`: `game.rs` (the flight game: menus, map, flight model, chase
camera, rings, tracks), `bird.rs` (the tropicbird, skinning), `tahiti.rs` (the islands),
`origin.rs` (the moving origin: read its header before touching any position),
`ocean_fft.rs`, `rivers.rs`, `sky_light.rs`, `ssgi.rs`, `metalfx.rs`, `sounds.rs`,
`mac_gamepad.rs`. Engine changes are under `crates/bevy_pbr/src/meshlet/` (see "What the fork
changes").

Build (from this worktree, `~/Games/bevyNext/bevy-0.20`):

```
cargo build --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

Play (the way Julien starts it: the prebuilt binary, so rebuild after any change first):

```
cd ~/Games/bevyNext/bevy-0.20 && BEVY_ASSET_ROOT=$PWD LAYOUT=tahiti FLY=1 GAME=1 ./target/release/examples/meshlet_forest
```

- All four variables are needed. Without `FLY=1` the bench runs under the game: its scripted
  camera (`BenchCamera`) fights the chase camera and timed stages run, so the game looks
  broken. Without `BEVY_ASSET_ROOT=$PWD` the git-ignored assets are not found.
- Shortcuts for testing: `GAME_START=free|time`, `GAME_TRACK=n`, `GAME_MENU=spots`,
  `GAME_SKIM=1`, `GAME_REST=1`, `GAME_FULLSCREEN=1`, `GAME_BLUR=0`, `LOADING_SECS`, `TAKEOFF_SECS`,
  `BIRD_CAM=side|front|top|close`, `BIRD_MODEL=blender` (see "The `tahiti` layout"),
  `GAME_SPOT=n` (free flight from the n-th starting spot: 5 Moorea, 6 Tetiaroa, 7 Maiao),
  `GAME_POSE=x,y,z,yaw` (map coordinates), `MAP=tahiti` (Tahiti alone, the old map),
  `ORIGIN=0` (origin fixed at Tahiti), `ORIGIN_FLIP=n` (the origin switched every n frames: a
  pop test), `SEA_HAZE=0`, `FLUTES=1`, `GAME_AUTO=height,km/h` (the bird flies itself straight
  ahead over the canopy: repeatable fast flights), `GAME_LOG=1` (poses once a second, and any
  transform that is not finite).
- A still for checking a change without playing: `SCREENSHOT=<path> FLY=1 LAYOUT=tahiti`
  (with `VIEW=teahupoo|vaihiria` or `VIEW_X/VIEW_Z/VIEW_Y`); it saves after the warm-up and
  quits. Stills come out all black while the screen is locked or the window is hidden
  (macOS draws nothing then): not a bug in the frame. Loading takes about 25 s now, so a
  game still needs `WARMUP_SECS=45`.

Outside git, needed to run (all on Julien's Mac):

- `assets/trade_wind/` (git-ignored): tree glTFs, `pbr/` (textured trees, palms, Poly Haven
  textures), `bird/` (`tropicbird_rigged.glb`, `tropicbird_ground.glb` made from it, `tropicbird.bin`), `tahiti/height.r32` +
  `height.json` (from `~/Downloads/output_hh.tif` via `docs/trade_wind/dem_to_raw.py`),
  `islands/` (the map the game loads when it is there: Tahiti, Moorea, Tetiaroa and Maiao,
  from `~/Downloads/output_hh 3.tif` and `tahiti/` via `docs/trade_wind/merge_islands.py`), and
  `cache/` (baked meshlet meshes; rebuilt automatically, slowly, when missing or when the
  builder changes).
- `../bevy_fft`: path dependency for the ocean, branch `trade-wind` (local commits on top of
  `mate-h/bevy_fft` main: calm map, `water_sun`, shallow-bed lighting). Not pushed anywhere;
  keep that branch checked out.
- `../targets/`: the reference images and progress shots.

Where the game stands (2026-11-28, commit `6cdb659d2`): playable free flight (map of Tahiti,
five starting spots, takeoff card) and time attack (three tracks, best times), menu with
display and audio settings, synthesised music and sounds. Latest camera changes: the chase
camera ignores barrel rolls (horizon stays level) and the right stick turns it freely round
the bird with no return (since 14 December at any speed: `chase.rs`). In progress (2026-12-02, not committed): landing on beaches and
taking off, with the ground model (folded wings, legs); it needs a play test. In progress
(2026-12-05, not committed): the map of four islands with its moving origin, the reef and
mountain passes (see "The `tahiti` layout": "Four islands", "The moving origin", "Reef" and
"Mountains"); none of it has been play-tested, and the cliff flutes are off until looked at.
Fixed on 2026-12-07 (see "Open bugs"): black frames and freezes over the open sea, the blue
specks over the forest, and the frame rate low over the forest (shadows).
Known open issues are in "Open bugs"; island work still to do is at
the end of "The `tahiti` layout"; the long-term order is in "Build order".

Working with Julien: commit each finished change on `trade-wind-0.20` with a `Trade Wind: ...`
subject; keep this file up to date in the same commit; ask before opening any upstream PR.

## Ground rules

- **Public is fine.** `origin` is the public fork `JuMatt/bevyNext`, and this branch may be
  pushed there (`git push origin trade-wind-0.20`). Pull requests to upstream Bevy are a
  separate decision: do not open one unless Julien asks.
- **Target machine only:** Apple M2 Pro, 16 GB, Metal. No other GPU matters.
- **Performance target:** 1080p at 30 fps (33.3 ms per frame). Rendering at 720p with a
  spatial upscaler is acceptable. No temporal upscaling, no frame interpolation, no ray tracing.
- **Architecture chosen by Julien:**
  - cluster LOD (virtual geometry) with voxels for far representations, no impostors;
  - screen-space + voxel hybrid global illumination;
  - proxies without instance data for very far representations.
- `assets/trade_wind/` is git-ignored: it holds a licensed tree and baked caches.

## Target

Two reference images sit in `../targets/` (outside git):

- `target_forest_meadow.png`: a meadow of dense grass and flowers, lone trees, a hillside
  under closed forest with bare rock showing through, hazy forested hills behind, and
  volumetric cumulus clouds. This is the look to reach for vegetation, haze and clouds.
- `target_tahiti_coast.jpg`: jungle-covered volcanic ridges with cloud caps, palms, a black
  rock shore with breaking surf and foam, a lagoon going from turquoise shallows to deep
  blue with a reef break line. This is the look to reach for the island and its water.

Order agreed with Julien:

1. The forest (in progress, see the bench below).
2. Volumetric clouds, sky light scattering, and water with screen-space reflections, or
   anything better that is not ray tracing.
3. The whole island of Tahiti, then Moorea, at 1:1 from the elevation model.

Scale goals: a stress test of 10 million trees on 15 km2 once instance scaling exists; the
whole island after that. Procedural worlds up to planet size are a curiosity for later, and
would also need a floating origin and spherical terrain level of detail.

Water wishes: ocean waves, ripples, and river flow that adapts to rocks and terrain. Avian
is rigid-body physics only; it can float bodies if fed the wave height, it cannot simulate
water.

### Frame budget at 1080p30 (33.3 ms), from the game design document

| Item | Flying (ms) | Landed (ms) |
|---|---|---|
| Terrain | 3.5 | 3.0 |
| Vegetation and rocks | 10.0 | 11.5 |
| Ocean | 3.0 | 1.5 |
| Atmosphere and clouds | 2.5 | 1.5 |
| Shadows | 4.5 | 5.0 |
| Global illumination | 3.0 | 4.0 |
| Close-up lighting | 0.0 | 2.0 |
| Particles | 1.0 | 0.8 |
| Post-processing | 1.5 | 1.5 |
| Bird, UI, other | 0.8 | 0.8 |
| Headroom | 3.5 | 1.7 |

Gates: the forest bench at or under 10 ms for vegetation; global illumination at or under
4 ms when landed; the world and a playable slice at 30 fps. Physics runs at 120 Hz.

## Rendering design to build

This is the design Julien wants followed. It comes from a developer building a similar
engine for the same kind of scene, and it matches the architecture in the ground rules.

### Why no ray tracing, and what the contact's engine achieves

- No hardware ray tracing. With geometry this dense, ray tracing is still an open research
  problem and inefficient. At affordable ray counts it is temporally unstable unless it goes
  through probes or surfels, and then the result is coarse again. Pixel-perfect shadows would
  not make a visible difference.
- Their numbers: about 100 fps (more in aerial views, less close to foliage, never under 70)
  on an RTX 3080, targeting at least 70 fps at high settings; settings scale down a long way
  for weaker hardware.
- Their expected bottleneck is not shading but memory: VRAM, or SSD read speed, depending on
  how much geometry stays resident and how much is streamed continuously. Plan streaming and
  residency with that in mind (16 GB unified memory here).

### Shadows

- High-resolution **virtual shadow maps**, plus **screen-space shadows** for anything
  already visible on screen.
- The principle: people do not notice whether a shadow is pixel-perfect. Some occlusion in
  roughly the right place is enough, so spend on coverage and stability, not on exactness.

### Global illumination and large-scale occlusion

Split into a screen-space near field and a world-space voxel far field.

- **Near field:** a visibility bitmask per pixel works out which directions are blocked,
  and bounce light is gathered from the previous frame's lit surfaces (SSILVB, Therrien,
  Levesque and Gilet 2023).
- **Far field:** cones traced through a camera-centred voxel clipmap. The clipmap is built
  from the terrain and from an opacity volume cooked for each asset. Its voxels store light
  scattered from the sun, the sky and the surrounding canopy.
- **Combining them:** add the near-field bounce, and let far-field light through wherever
  the near field is open. That gives small contact occlusion and the large darkening under
  trees at once.
- Consequence for the asset pipeline: each asset needs a cooked opacity volume next to its
  cluster hierarchy. The builder's voxel levels are the natural source.

### Culling and level of detail

Schedule culling from coarse to fine, and tie geometric complexity to screen footprint.

1. The GPU first skips whole **cells of trees**, by terrain occlusion and frustum.
2. For visible trees it works down from the whole tree to smaller groups of branches and
   leaves. A group is skipped as soon as it is known hidden, and refinement stops at the
   level where finer geometry would make no visible difference (projected screen error).
3. **Shortcut:** keep the coarsest voxel levels of each tree model where the GPU can check
   them while it tests the tree itself. If one is detailed enough for the tree's size on
   screen, draw it directly. The result is what the walk would have picked, without the walk.
4. At far distances an **HLOD** system draws voxel proxies for whole patches of forest, so
   the renderer stops processing trees one by one.

### Tonemapping

AgX, with an added contrast control and preservation of the input colour ratios.

### Upscaling

Anti-aliasing runs before the upscale: `AA=smaa` (default, cheapest, no ghosting), `AA=taa`
(about 1 ms more on the island: depth and motion-vector prepass plus Bevy's TAA; smoother
foliage, meshlet motion vectors include the wind), or `AA=off`.

Spatial only. `UPSCALE=metalfx` (`examples/3d/meshlet_forest/metalfx.rs`): the 3D camera
renders at `HEIGHT` into an `Rgba16Float` image, Apple's `MTLFXSpatialScaler` (linear mode,
reached through the Metal objects under wgpu, in its own command buffer) upscales it to a
window `OUT_HEIGHT` (1080) high, and a 2D camera shows the result. 720p to 1080p on the
Tahiti view costs about 1.6 ms (19.8 to 21.4 ms, including the larger window).

### Where the fork stands against that design

| Piece | State |
|---|---|
| Per-tree coarse-to-fine culling with occlusion and screen error | Done (upstream cluster renderer, steps 2 above) |
| Voxel levels inside each tree | Done (this fork) |
| Cells of trees, culled and streamed as units | Done (this fork, `MeshletCell`) |
| Coarsest-level shortcut | Done (fork change 19) |
| HLOD voxel proxies for forest patches | Bench: `HLOD` with `CELL` (see "Forest-patch proxies") |
| Terrain as clusters, so it can occlude | Bench only: `HILLS` + `TERRAIN=clusters`, one meshlet mesh, no streaming |
| Virtual shadow maps | Done (fork change 38); a resource turns them on, and the game does. Without them: near cascades, far ones held for hundreds of frames, and the forest's shade traced over the map |
| Screen-space shadows | Bevy ships contact shadows (needs a depth prepass); not wired into the bench |
| Near-field GI | Done: `ssgi.rs`, within six metres |
| Far-field voxel clipmap GI, cooked opacity volumes | Done for the island, and on in the game: `examples/3d/meshlet_forest/voxel_light.rs` (probes over the ground in five levels, their opacity from the plants' own leaves). Without it: a sky share and one bounce baked for each 30 m of land |
| AgX | In Bevy and used by the bench (`LOOK`); the contrast control and ratio preservation are missing |
| Volumetric clouds, water | Bench: raymarched cumulus (`assets/shaders/trade_wind_clouds.wesl`); on the island, height-field cumulus capping the peaks. Water on the island: `bevy_fft` FFT ocean plus breakers and foam (see "The `tahiti` layout"). No cloud shadows on the ground |
| Sky scattering, volumetric fog, screen-space reflections | Atmosphere wired into the bench (`SKY`); its sky-driven lighting costs 2.6 ms, so a constant ambient is the default. Volumetric fog and SSR not wired in |
| Grass | Real blade geometry in meshlet patches, streamed cells, swaying in the wind, no shadow casting |
| Wind | Done for meshlets (fork change 11): trees, grass and flowers sway |
| Textures | PBR bark and leaf textures on the valley and island trees, sand on the beaches |
| Spatial upscaling | Done: `UPSCALE=metalfx` (island default, 720p to 1440p with TAA) |

## Layout

- This worktree: branch `trade-wind-0.20`, based on Bevy `v0.20.1` (Rust 1.97.1, wgpu 30).
  Avian 0.8 and Hanabi 0.20 need exactly this Bevy version.
- `../bevyNext`: the main checkout, branch `meshlet-storage-visibility-buffer` on Bevy main.
  Not used for the game. Its `.git` holds some `stale-*` files left by a sandboxed shell that
  could not delete git lock files; they can be deleted.
- `../000N-*.patch`: the same commits as patch files. Redundant with the branch.
- `../tree_japanese_medlar_01_usd`, `../tree_japanese_medlar_01_glb`: the test tree (four
  variants A to D in USD, all converted to glTF, no textures in the download). They are small
  trees, about 4 to 5 m tall; `TREE_SCALE=3` makes forest-sized ones. B is large (3 million
  triangles), C and D young (0.4 and 0.5 million).
- `docs/trade_wind/usd_to_glb.py`: the conversion. Blender imports the USD point instancer
  (which places the leaf and branch clusters) as a geometry-nodes point cloud that neither its
  glTF exporter nor Convert to Mesh realizes, so the script reads the instancer with `usdcat`
  and places linked copies itself. Its A matches the original A.glb triangle for triangle.
  `/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup --python
  docs/trade_wind/usd_to_glb.py -- <in.usd> <out.glb>`, then copy into `assets/trade_wind/`.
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
7. **Cells of instances** (`MeshletCell` component, `instance_manager.rs`, `cull_instances.wesl`).
   One entity draws many copies of a meshlet mesh, each transform relative to the entity. Every
   meshlet entity is now a cell; a plain `MeshletMesh3d` is a cell of one.
   - Instance data persists on the GPU. Each cell owns a slot range (range allocator); a cell
     is rewritten only when its transforms, entity transform, mesh, material slot or flags
     change. Spawning or despawning a cell costs that cell alone.
   - The GPU culls cells first (`cull_cells`: frustum, then last frame's depth pyramid), then
     splits visible cells into 128-instance chunks, one workgroup each
     (`cull_instance_chunks`). Cells hidden in the first pass are tested again in the second
     pass against this frame's pyramid, like instances.
   - Per-view visibility bits (render layers, `NotShadowCaster`) are one per cell, not one per
     instance.
   - Limits: at most 65,535 chunks per pass (8.4 million instances in visible cells); the BVH
     queue holds `cluster_buffer_slots` visible instances, unchecked as upstream. Per-instance
     data is still a full `MeshUniform` plus an AABB (about 220 bytes), so 10 million instances
     would need about 2 GB on the GPU and as much again in the CPU mirror. Slim it before the
     10 million test.
11. **Wind on meshlets** (`MeshletWind` resource, `MeshletWindSway` component, `bindings.wesl`
    `meshlet_wind_offset`). Vertices move sideways by sway x strength x (height above the
    instance origin)^2, with gusts travelling downwind, a per-plant sway phase and tip
    flutter. Applied identically in both rasterizers (time as an immediate, read from
    `GlobalsBuffer`) and in the material resolve (`globals.time`, and the previous frame's
    time for motion vectors). The wind vector and a culling margin live in each instance's
    unused `lightmap_uv_rect` and `tag`; culling grows every box by the margin. Changing
    `MeshletWind` rewrites every swaying instance. `GlobalsUniform` gained `time()` and
    `delta_time()` getters for this.
10. **Atmosphere with meshlets** (`material_pipeline_prepare.rs`). The meshlet main-pass
    pipeline key ignored the atmosphere, so a view with `Atmosphere` failed validation (the
    view bind group had bindings 31 to 33, the pipeline layout did not). Upstream has this too.
9. **Builder sphere fix** (`from_mesh.rs`, `merge_spheres`). Merging lod spheres treated any
   zero radius as "empty" and returned the other sphere, so a degenerate cluster could sit
   outside its group's sphere (2.45 m on medlar variant A re-exported). An explicit empty
   sphere is used instead. Caches were rebaked (`BAKE_VERSION` voxel5). Upstream has the same
   code.
8. **Staggered shadow cascades** (`bevy_light::ShadowCascadeUpdateInterval`, `render/light.rs`).
   On a directional light, cascades after the first are rendered only every N frames,
   staggered. In between a cascade keeps its previous matrices and shadow-map layer, so
   static shadows stay exact; only the edges of its coverage lag. Changing the light's
   direction while cascades are stale is not handled (a frame or two of wrong shadows).

12. **Meshlet prepass works** (`render/pbr_prepass.wesl`, `prepass/bindings.wesl`,
    `meshlet/visibility_buffer_resolve.wesl`, `meshlet/material_shade_nodes.rs`). A depth or
    normal prepass (needed by screen-space ambient occlusion) failed with meshlets: the meshlet
    prepass read undeclared material `flags`/`uv_transform`, the wind code read `globals` at the
    main pass's binding (11, the prepass has it at 1), and the prepass and deferred material
    draws bound the material at group 2 instead of 3. Upstream has the last one too.
13. **Stable material IDs** (`instance_manager.rs`). IDs were handed out again every frame in
    the order pipeline preparation met materials, while cells' stored IDs are fixed a frame
    late; IDs now stay with their material.
14. **Owned depth pyramids** (`resource_manager.rs`). Two per view, used in turn, instead of
    `TextureCache` textures whose previous-frame copy the cache could hand to someone else.
15. **Software raster threshold 128 px** (`cull_clusters.wesl`, was 64). Foliage and grass
    clusters are big boxes of tiny triangles; the hardware path runs 384 vertex invocations
    per cluster whatever its triangle count. About 4 ms saved on the valley at 720p.
16. **Normal mapping without UV gradients** (`visibility_buffer_resolve.wesl`). Degenerate UVs
    (collapsed by simplification) gave a NaN tangent and garish pixels; a perpendicular
    tangent is used instead.

17. **Strict ordering of the meshlet passes** (`meshlet/mod.rs`). The `Core3d` sets are
    chained weakly: systems whose ECS accesses do not conflict stay unordered, and render
    passes depend on each other only through GPU textures the scheduler cannot see. With
    screen-space ambient occlusion added, the executor reordered the meshlet passes against
    the prepass from frame to frame and trees and flowers lost their shading on one frame in
    three (they kept their depth: the clouds showed tree-shaped holes). The visibility raster
    now runs strictly before the prepass set, the meshlet prepass strictly after Bevy's
    prepasses, the meshlet main pass strictly after the prepass set. Any new render system
    must order itself strictly against what it reads, not rely on the set chain. Upstream has
    the same weak chain.

18. **Bounded culling queues** (`cull_instances.wesl`, `cull_bvh.wesl`, `cull_clusters.wesl`).
    Every queue write checks its index against `rightmost_slot`; past the end the counter is
    taken back and the item dropped, so an overflowing frame loses distant geometry instead
    of corrupting GPU memory. The instance cull pass gained `rightmost_slot` in its
    immediates (12 bytes). Forcing overflow (2^19 slots on the valley) now renders cleanly.
19. **Coarsest-level shortcut** (`meshlet_mesh_manager.rs`, `cull_bvh.wesl`). At upload each
    mesh's BVH gets one extra node listing its coarsest groups (with the largest error of
    their clusters); the root's `_padding[0]` points to it. When `cull_bvh` reaches a root
    and every coarsest group is detailed enough, it queues their clusters directly and skips
    the walk. Images are identical (diff 0). `MESHLET_NO_SHORTCUT=1` turns it off.
20. **`MeshletMesh::aabb()`** and `MeshletAabb` are public, for proxies built from a mesh's
    bounds.
21. **Screen-space transmission with meshlets** (`material_pipeline_prepare.rs`). The meshlet
    main-pass view key left out `ScreenSpaceTransmission`, while the view bind group carried
    its texture, so any transmissive material in a meshlet scene broke every meshlet pipeline
    (bind group layout mismatch). Needed by the island sea's screen-space reflections.
22. **Prepass entry points named** (`prepass/mod.rs`, outside `meshlet/`). The prepass pipeline
    left wgpu to infer the `vertex` and `fragment` entry points; with the island terrain's
    extended material wgpu found more than one fragment entry point and refused the pipeline,
    so no depth prepass (AO, TAA, reflections) worked on the island.

Added from 12 to 14 December 2026:

23. **Foliage that goes over into a crown** (`MeshletMesh::from_foliage`, `MeshletFoliage`,
    `MeshletLeafLevel` in `from_mesh.rs`). Leaves in levels of detail near by, then fewer and larger
    ones (`thin`, `foliage_share`; `loose_foliage_share` where they grow as the others go,
    `LOOSE_LEAF_GROWTH`), then the crown's closed surface, which comes in pixel by pixel before the
    last leaf goes. A core seen between the leaves has levels of its own (`core_coarser`). Every
    change is tied to the error tolerated at that distance, so there is no moment at which it happens.
24. **Leaf levels that dissolve** (14 December). From four fifths of the error at which one level of
    leaves ends to all of it both are drawn, each with the pixels the other leaves out
    (`MESHLET_LEAF_LEVELS_MEET`, `MESHLET_FADE_PIXELS_OUT`). The kind of fade stands in the top three bits
    of a cluster's `child_offset`.
25. **A surface of its own for a crown's shade** (`MeshletFoliage::shade`). Only shadow views draw it, so
    the shade is the same whichever leaves are still there. `MESHLET_CROWN_DEPTH`: how far it and the
    crown's surface are put behind the leaves.
26. **Instances that come and go with distance** (`MeshletFade`): each at its own distance between two,
    over the last tenth pixel by pixel, by a grain fixed to the world (`share_has_pixel`); or all alike
    over the whole way (`together`), for twigs.
27. **`MeshletBuildSettings`, `MeshletProxy`**: one voxel proxy for both sides of a two-sided mesh, small
    pieces dropped where they are thinner than a voxel, no voxels at all (`no_voxels`), a stand-in for
    the coarse end.
28. **Far cascades that are held** (`HeldShadowCascades` in `bevy_light`): a square round the camera,
    whichever way it looks, drawn again once in hundreds of frames. `MeshletLodSettings`:
    `shadow_camera_cascades` (how many cascades are judged by the camera's pixels as well) and
    `shadow_caster_height` (cells from which nothing that tall can shade the map are left out: under a
    low sun a cascade is a column of forest kilometres long).
29. **Shadow views keep their depth in a buffer** where the picture's is in one: texture atomics cost an
    M2 some ten times as much. A caster past a shadow map's far plane has a depth below zero, whose sign
    bit made it the greatest of all and wiped the shadows before it: left out now.
30. **Orthographic views are culled by occlusion** (`near_plane_w` in `cull_shared.wesl`): the near plane
    was worked out from the wrong matrix, and every box of a shadow view counted as crossing it.
    Upstream has the same.
31. **A view's work in a handful of compute passes** (`visibility_buffer_raster_node.rs`,
    `empty_queue.wesl`, `downsample_depth_in_pass`): a tiled GPU stands idle some 65 us between two, and
    there were forty a view. 39.9 to 35.4 ms. `MESHLET_SPLIT=1` gives each stage its own, named, for a
    GPU trace; `MESHLET_COUNTS=1` logs each view's clusters.
32. **Cells that have not changed are not looked at** (`instance_manager.rs`): 10 ms a frame with 50,000.
    A cell keeps the material slot it had while no view sees it, and one that streams in has it from its
    first frame (it flashed with another material's texture). A new entity's previous transform is its
    own, not none.
33. **GPU address faults**: the culling lists are never written past their end; views with nothing to
    draw give up last frame's resources; a mesh with morph targets but no weights yet reads none.
34. **A world larger than single precision** (`WorldOrigin`, `globals.origin`): the map coordinates of
    the point drawn at the origin, which the example moves with the camera. Whatever is kept from frame to
    frame has to come along in that one frame: the shadow cascades that are not drawn in it
    (`origin::shift_cascades`), and every material that holds the origin, changed before
    `AssetEventSystems` runs or it is a frame late.
35. **The air as a camera sees it** (`AtmosphereSettings::aerial_view_onset`, `_reach`, `_saturation`,
    `_horizon`), and no less of a thing's light let through than the sea's own air would.
36. **`PbrInput::directional_shadow_far`**: a shadow kept in some other way that takes over from the
    cascades, with how far it does. The example gives it the forest's shade traced over the map
    (`canopy_shade.rs`).
37. **One inverse of the camera's matrix** (`view/mod.rs`): this frame's and the last one's were inverted
    in two ways, which far from the origin gave a still camera motion vectors.
38. **Virtual shadow maps** (`meshlet/virtual_shadows.rs`, `virtual_shadow_*.wesl`,
    `render/virtual_shadows.rs`, `render/virtual_shadow_types.wesl`, `shadows.wesl`; resource
    `VirtualShadowMaps`, off unless enabled). Nine levels of 4096 x 4096 texels, 1.6 cm to 4 m each, in
    pages of 128; only the pages the picture's pixels fall in are kept (1,536 places, 96 MB). One walk
    culls for all levels at once, and only what touches a page to be drawn; what the page showed the
    last time hides what is behind it. A near level is drawn again every fourth frame, as its leaves
    sway, a far page once in up to 600. A texel is as wide as a pixel where it is seen, or, for what the
    camera flies past, a twelfth of how far that runs across the picture in a thirtieth of a second
    (`smear`): finer shade is lost in the blur, and cost 4 ms in low flight. Casters are as detailed as the
    level's texels ask, and far up the way to the sun as coarse as their shade is soft where it falls
    (four times fewer clusters under a low sun). Soft edges by the sun's size, from six looks for what
    stands before a point and eight taps. The shafts in the air read them too. Ordinary meshes keep to the
    cascades, and both are multiplied. As the sun moves, the near levels follow whenever they are drawn,
    the far ones one at a time.
39. **Finer near detail on marked instances** (15 December; `MeshletNearDetail` in `meshlet/mod.rs`, the
    flag `MESH_FLAGS_MESHLET_NEAR_DETAIL_BIT` (bit 25) set in `instance_manager.rs`, `near_error_share`
    in `cull_shared.wesl`). An instance with the component is allowed half the pixel error out to 120 m,
    back to the whole by 200 m; the allowed error never falls with distance, so the cut through the levels
    stays consistent. The game marks the trees of every 64 m cell within 300 m of the sea
    (`SHORE_DETAIL`). With every tree marked it cost 5 ms low over the forest (39 to 44 ms); marked
    along the shores only, nothing measurable inland.

### Forest-patch proxies (HLOD), in the bench

`HLOD=<m>` with `CELL=64`: each cell of trees gets a voxel canopy built from its trees' crowns
(the bounding boxes of their leaves, as ellipsoids splatted into a 4 m grid, meshed by surface
nets, filled from neighbouring cells so patches meet), drawn past that distance instead of the
cell's instances; cells start hidden, so only near ones are extracted and uploaded. A coarser
proxy per 4 x 4 cells (12 m voxels) exists behind `HLOD_BLOCKS=1`; it is off because thin
forests vanish at that voxel size. Numbers at 720p (meadow scene, 500,000 trees): 27.8 ms
without proxies, 14.9 ms with `HLOD=400`. 10 million medlars on 14.4 km2 (spacing 1.2 m):
28.5 ms and 9 GB resident without proxies; 21 ms (`HLOD=100`) and 3.4 GB with. The cost left
is near trees at full detail (the hardware raster path): proxies nearer than 100 m show.

### The `tahiti` layout

`LAYOUT=tahiti FLY=1`: the island at 1:1 from the 30 m elevation model in `~/Downloads/output_hh.tif`
(Tahiti Nui and Iti, 67 x 54 km), converted by `docs/trade_wind/dem_to_raw.py` into
`assets/trade_wind/tahiti/`. Code: `examples/3d/meshlet_forest/tahiti.rs`.

- Ground: the model plus procedural detail below 30 m (fractal noise, stronger on steep
  ground), beaches flattened at the shore.
- Terrain: 348 chunks of 64 x 64 model cells; six levels from 7 m to 236 m quads by distance;
  the two coarsest built for every chunk at start (0.1 s), finer ones on background threads.
  Skirts hide level seams. Only near chunks could cast shadows, and none do (10 ms for little
  visible gain).
- Forest: past about 450 m it is the terrain: canopy bumps in the mesh (24 m high) and crowns
  drawn per pixel by `assets/shaders/trade_wind_terrain_fragment.wesl` (cellular domes at 9 m
  and 27 m, chosen by pixel footprint). Nearer, `trade_wind_terrain.wesl` lowers the canopy to
  60 % of its height, a closed lower canopy the real trees' crowns rise out of (no ground shows
  between them, and the far canopy meets the trees at their height), and sinks it to the
  forest floor within 60 to 150 m, where the camera walks. Real trees stand there, streamed in
  64 m cells; broadleaf crowns are widened 1.5 to 2x horizontally, as open-grown tropical
  trees are, and canopy trees outnumber saplings about 9 to 1 (the PBR oaks and saplings; the
  medlars' 1.4 million-triangle bark cost 15 ms in shadows). Coconut palms are procedural
  (`tahiti::palm_meshes`), in groves along the shore and on the coastal plain.
- Sea: no bathymetry in the model, so depth is made up from the distance to the coast: a
  lagoon to a fringing reef 400 to 1,200 m out, passes where a noise field says, then the
  outer slope. `assets/shaders/trade_wind_ocean.wesl`, no extra pass but the reflections':
  a radial grid that follows the camera (5 cm apart at its centre, 6 % more per ring) lifted
  into five Gerstner trains, damped in the lagoon and the shallows, each fading out of the
  geometry where the grid is too coarse for it; clear water drawn as what it shows: the view
  ray refracts down to a made-up floor (the beach sand texture, lumpy coral patches, animated
  caustics), Beer-Lambert absorption (red first) down and back up, single scattering from
  the water column, sun through the wave crests; foam on the reef crest and in the shore
  break; Fresnel between that and the reflection: screen-space (the reflected ray marched in
  growing steps through the depth prepass and refined by bisection, reading the opaque
  scene's colour from Bevy's transmission copy; `REFLECTIONS=0` turns it off; about 0.4 ms),
  falling back to a sky gradient. Its own prepass shader (flat sea level) gives TAA its
  motion vectors.
- Lighting bake (`tahiti::lighting_bake`, 0.2 s at load on all cores): per model cell, the
  normal of the ground as drawn, a soft sun shadow (a march towards the sun over the
  heightfield, until the ray clears the highest peak), and the sky the ground sees (horizon
  angles in eight directions out to 1.4 km). The terrain shader takes the far terrain's normal
  from it (its meshes are coarser than the model past 1 to 2 km, which smoothed ridges into
  facets) and darkens shadowed slopes and ravines through the albedo. The sun is fixed, so
  this costs nothing per frame; moving the sun would mean baking again (0.2 s).
- Look: the default sun is a morning sun in the east (`SUN_YAW` 105, `SUN_PITCH` 38), which
  lights the default view's peaks from the side; from the south it backlit them, flat and
  dark. Clearer air (`AIR=0.6`, the Earth atmosphere's density). Cliffs keep their forest up
  to near-vertical faces, bare ones are mossy basalt. A colour grade (saturation 1.18,
  midtone contrast 1.08). Canopy crowns each get their own green, in larger patches too.
- Below the model's 30 m (`Dem::ground`): gullies down every slope at 150, 55 and 19 m
  spacing (an erosion filter: Gabor kernels aligned with the flow, sharp crests and rounded
  floors, scaled by steepness); on beaches a berm where the waves stop, scalloped into cusps,
  a steeper swash zone and low dunes behind; on land hummocks and hollows down to about a
  metre. Near the camera a 320 m patch at 1 m spacing (rebuilt in the background as the
  camera moves, hidden above 220 m) carries that detail; its border blends into the chunks'
  exact triangles, and the chunks bury their vertices under it (`fine_patch` uniform), so no
  seam and no discard. Costs nothing measurable.
- Rivers, waterfalls and lakes (`meshlet_forest/rivers.rs`), found in the model at load
  (0.2 s): priority-flood fill, steepest-neighbour drainage, catchment areas; every course
  draining over 1 km2 is traced to the sea, smoothed, its level never rising downstream,
  width and depth from the catchment. Checked against the map: the largest are the Papenoo
  (90.7 km2 at the mouth, ORSTOM measured 79.7 km2 at a station near the coast), Punaruu,
  Taharuu, Tuauru, Vaitepiha, Fautaua, Orofero and Vaihiria; a 283 m cascade lands where
  the Faarumai falls are. Beds are carved into the ground; streams run under the closed
  canopy (only rivers from about 6 km2 open a gap), so from the air they barely show, as
  in reality. Ribbons drawn by `trade_wind_river.wesl`: clear water over a stony bed, mostly
  transparent, ripples moving downstream, white water on rapids and falls, fading out from
  350 m to 1.5 km (falls keep a faint thread); drawn a little towards the camera in
  proportion to distance, since the far terrain's triangles bridge over their beds. Lakes:
  the model flattens water to one height; the only flat land it has is Faa'a airport, so
  none are drawn (Lake Vaihiria is not flattened in it).
- `VIEW=teahupoo`: the aerial shot of the Teahupo'o break at sunset, under 1 km out from
  the Hava'e pass (a real pass cut through the made-up reef, `KNOWN_PASSES`, position
  approximate), sun 8 degrees up in the west-north-west, exposure 12.4. The swell breaks in
  a line on the outer reef edge in sets and rolls across the flat as whitewater.
- Lake Vaihiria (`KnownLake`, `Rivers::add_lake`): found in the model itself, a closed
  hollow floored at 464 m whose rim overflows at about 479 m, near 17.6759 S 149.4166 W,
  broad at its north end and narrowing south where its stream comes in. Sources give about
  470 m; one gives 0.8 km2 and 20 m deep, which does not fit the photographs (cars on the
  far shore put it at about 230 m across there), so it is 420 x 200 m at 472 m. `VIEW=vaihiria`
  looks north down it from above the inlet, as the photographs do. Delta at the inlet: the
  ground flattened into the water (a few cm per metre), bare mud with an organic outline,
  drawn up close by `trade_wind_terrain_fragment.wesl` (braided wet channels, gravel bars,
  cracked dried mud, tufts), no trees or grass on it; a grassy flat at the outlet with clumps
  of trees; dark tannin water. Still procedural and too regular up close (photographic mud
  and gravel textures next), and the close-up view costs 38 ms.
- River sediment, island-wide (`rivers::Fan`, `Rivers::sediment`): what the lake taught,
  applied wherever it makes sense. A fan of mud and gravel where every river of 3 km2 or more
  reaches the sea and where every river enters a lake (its outline lobed by noise, its
  surface graded to the water a few cm per metre and shoaling under it), and gravel bars on
  the slow stretches of rivers of 4 km2 or more. No trees or grass on it. Drawn with Poly
  Haven's CC0 `brown_mud_03` and `ganges_river_pebbles` (2k, darkened to basalt grey), two
  scales each, pebbles on the bars, mud in the hollows, braided wet channels and a wet band
  above the water line (height carried in the vertex colour's alpha). The terrain material
  shares one sampler between all sediment textures and one between the sand's: Metal allows
  16 per stage. The pebble PNGs come 16-bit and are re-saved 8-bit (the loader does not
  convert them).
- Peaks: the model is sharpened at load (`sharpen`: unsharp mask, Gaussian of 4 cells,
  stronger with altitude, at most 80 m either way); a cell-sized mask amplified the model's
  noise into rows of spikes and was dropped.
- Canopy (far forest, terrain shader): crowns at 4.6, 10 and 28 m, brighter lime to dark
  green per crown and in patches, a few pale silvery crowns, dark gaps; grey rock scars,
  streaked down the fall line, in patches on faces steeper than about 60 degrees.
- NaN heights: the gully shaping could raise a slightly negative number to a fractional
  power; the NaN vertices blacked out whole frames whenever such a point was in view. Fixed
  (clamped), and every bench shader now drops NaN and clamps to a finite colour.
- Teahupo'o, matched to a photograph (`VIEW=teahupoo`, portrait 0.8, 44 degree lens): the
  camera was found by fitting the model's skyline and shoreline to the photograph's (10 px
  RMS): 1.9 km out to sea from the Hava'e pass, 440 m up, bearing 21 degrees, which puts the
  pass (-17.85983, -149.25263, from satellite imagery) dead centre, as in the photograph. The
  model was then edited so the silhouette matches (14 to 2 px RMS; `docs/trade_wind/fit_skyline.py`,
  original kept as `height_orig.r32`, edited cells are excluded from sharpening and crests).
  The reef there meets the pass about 330 m out and runs seaward from it on both sides (the
  V of breakers). The sea: Bevy's ambient specular put a warm grey veil over the water, so
  the water shaders take no specular from Bevy's lighting and do the sky's reflection and the
  sun's glint themselves, calibrated to the photograph's deep navy. Sunset light: sun at 248
  degrees, 11 up, ambient 2600, clear air (0.35), EV 12.
- Trees out to 6,000 m (`TREE_RADIUS`), in distance bands: full forest to 2 km, then one
  planting point in three (2 to 4 km) and one in eight (past 4 km), saplings dropped and the
  rest grown 1.45x and 2.1x broader so the canopy stays closed; a cell is replanted when it
  moves into another band (100 m hysteresis). About 3.7 GB resident.
- Canopy trees: Poly Haven's CC0 `island_tree_01`/`02` (photographed bark and leaf textures,
  modelled leaves), converted by `docs/trade_wind/island_tree.py` (trunk and branches packed
  into one bark atlas, scaled to 19 and 15 m) with banded leaf atlases from the photographed
  leaves by `docs/trade_wind/photo_leaf_atlas.py` (background filled with the leaves' mean
  colour, so distant levels stay green). Planted every 8 m (their crowns are 15 to 25 m):
  every 4.6 m stacked crowns for 13 ms more. Distance bands 800 / 2,000 / 4,000 m keep 1/2,
  1/5, 1/12 of the points. 27 ms over the forest, 28 ms flying at 60 m/s (`FLY_SPEED`).
- Rivers: narrower (half width 0.8 + 1.1 sqrt(km2), at most 13 m), only from 3 km2, dark
  water over dark basalt.
- Sunset (island default: sun 4 degrees up, bearing 258): a high cloud deck at 6.5 km
  (altocumulus masses and cloudlets) lit gold beside the sun, pink and purple away from it;
  mid-Pacific marine air (`MOIST`, sea-salt Mie about three times the continental, 1.5 km
  scale height); white sunlight (the atmosphere reddens it; a hand tint doubled it into a
  yellow cast); bloom, auto-exposure, AO, 3 shadow cascades to 450 m on by default; the sea
  reaches about 196 km (`WaterQuadtree` 17 levels, far plane 250 km). The sea reflects the
  sky through the FFT water's environment light; a hand-drawn cloud reflection over part of
  the sea showed as patches along the 30 m sea grid and was dropped.
- Sky in the sea: the surf layer over the FFT water (`SurfLayer`) adds the sunset sky's
  glow by Fresnel, by direction only (water at sunset mirrors a blurred sky, not cloud
  shapes); it rides 0.12 to 3.5 m above sea level with the camera's height (at sea level the
  FFT swell rose through it and hid it in patches, the "polygon" blotches).
- Ground close up: parallax occlusion mapping (`parallax` in the terrain shader: up to 16
  steps, mip-correct gradients, depth fading out by 30 m so it never switches) on beach sand
  (3 cm of relief), river mud (4 cm), river pebbles (6 cm) and a new rainforest floor of leaf
  litter (Poly Haven's CC0 `brown_mud_leaves_01`, 5 cm, blended in over 40 to 120 m where the
  canopy is sunk). Heights are packed into the colour maps' alpha (no extra bindings).
- Rivers: the surface's edges never stand above the bank there (a level sheet hung in the air
  where the ground fell away across the river); the pull towards the camera cut to a few cm.
- The sea: the FFT water alone, plus this bench's surf foam over it; the hand-coloured sky glow
  laid a film with a hard edge over the lagoon and is off.
- Trees take the lighting bake (`TreeMaterial`, `trade_wind_tree.wesl`, made lazily as cells
  stream): the mountains' shadows (long at sunset, far past the cascades) and the sky a
  valley loses now darken the canopy as they darken the ground.
- Baked bounce light (`bounce_bake`, linear RGB per 30 m cell): sunlit surfaces around a
  point, each by its own albedo (canopy, sand, mud, water), sampled at 30/90/250 m in eight
  directions with the cosine at both ends (a plane does not light itself, a flat plain sees
  nothing), added to the sky term in the terrain and tree shaders. `BAKE_DUMP=dir` writes
  both bakes raw for inspection.
- Contact shadows on the island camera (`CONTACT=0` off); the meshlet material pipeline now
  keys contact shadows (binding 16 mismatch crashed the frame otherwise).
- Inland cells at or below sea level are land (`fill_inland_sea`): the Papenoo had ended in
  one 2 km up its valley, drawn as a little sea with a beach. Big rivers keep a gravel bed
  1.7 times the water's width; their water shows to 5 km (streams still fade by 1.5 km).
- The FFT water's waves are scaled by a calm map (`bevy_fft` patched: `calm_map`,
  `calm_rect`): none in the last few metres of depth, a third inside the reef.
- Streams under the canopy mirror its dark undersides, not the sky (pale-blue specks).
- The flight game (`GAME=1`, `meshlet_forest/game.rs`): a white-tailed tropicbird modelled in
  code (white body, black eye bar, black wing bars and outer primaries, yellow-orange bill,
  two tail streamers; wings in two panels that flap, glide and flex), an arcade glide model
  (bank to turn, flap for speed, dives gain speed, stall drops the nose, barrel rolls on
  L2/R2, canopy and sea brushed not crashed into, ceiling 2000 m), chase camera, menu (free
  flight, time attack, settings: motion blur, invert pitch, music), and a time attack of 22
  rings up the Papenoo valley built from the traced river (4.9 km, about three minutes),
  3 s per missed ring, best time. Starts 130 m up at sea. Sounds synthesised as they play
  (`sounds.rs`): wind louder and brighter with speed, the bird's call at take-off, and three
  tracks chosen in the settings: Island strum (Karplus-Strong ukulele), Lagoon (pad chords
  and bells) and Drift (drone, swell, marimba), the ambient two through a small Freeverb-style
  reverb. `GAME_START=free|time` skips the menu; `MUSIC_DUMP=dir` writes them all as WAV.
- The bird: modelled in Blender (`docs/trade_wind/tropicbird.py`, writes
  `assets/trade_wind/bird/tropicbird.bin`): one subdivision surface from a low-poly cage, the
  wings extruded out of the body's flanks so they fair into it, species proportions, a deep
  decurved bill, UVs laid out per part, ambient occlusion baked in Cycles. `bird.rs` skins it
  to a 10-joint skeleton (shoulders, wrists, tail, streamers) with blended weights and paints
  it from a generated feather atlas (colour and normal map: flight feathers, coverts, contour
  feathers, the bar, comma and primaries). `BIRD_CAM=side|front|top|close` frames it;
  `GAME_BLUR=0` starts with motion blur off.
- Engine fix (`bevy_pbr/src/meshlet/mod.rs`): the meshlet prepass now runs before the regular
  prepass. It wrote normals and motion vectors over any regular mesh in front of meshlets, so
  a moving one took the ground's velocity and TAA/motion blur smeared it see-through.
- Controls: the stick banks (to 70 degrees, levelling when released) and pitches (no loops),
  L2/R2 barrel roll, Cross/R1 flap, Circle/L1 brake, the right stick turns the camera freely
  round the bird (it stays where it is left; pressed in, back behind her). A loading screen (`LOADING_SECS`, 10)
  holds the menu until the forest has streamed in. Settings > Display switches to borderless
  fullscreen (`GAME_FULLSCREEN=1` at start): the MetalFX output is stretched to the screen,
  the render resolution is unchanged.
- The bird is now the rigged, textured CharForge model (`assets/trade_wind/bird/tropicbird_rigged.glb`)
  at the real size (0.95 m span); the game drives its humerus, hand, tail and streamer bones
  (`rig_bird`, `BoneRest`); `BIRD_MODEL=blender` falls back to the generated one. The chase
  camera's distances scale with the bird.
- Skimming the sea (to 0.6 m over it): a soft foam wake that spreads and fades, and spray
  drops glinting in the sun (`water_trail`); `GAME_SKIM=1` starts a flight skimming out to sea.
- Time attack tracks (menu > Time attack): Papenoo valley (up the river), North coast (180 m
  off the shore, each step turning as far towards the land as it can), Summit climb (the
  steepest way down from the highest point within 6 km of the coast, flown upwards); best time
  per track. `GAME_START=time GAME_TRACK=n` flies one directly. Settings > Audio: music track,
  music and effects levels (left/right). Loading screen 15 s (`LOADING_SECS`).
- Free flight opens a map of Tahiti (generated from the elevation model: shaded relief, lagoon,
  sea) with five starting spots (the Papenoo, Papeete, the south-west coast, Teahupo'o, the east
  coast), 700 m out to sea, 130 m up. Every new flight goes through a takeoff card
  (`TAKEOFF_SECS`, 6) with the camera already at the start, so the trees stream in before it
  begins. `GAME_MENU=spots` opens the map straight after loading.
- Landing (Triangle, or L): within 40 m of the ground and with a beach ahead (dry sand only:
  not the sea, the lagoon, rivers, grass or forest; `landable`, `touchdown`), the bird comes
  down a curve to it (`Perch`: glide, flare with the nose up and the wings spread forward,
  braking beats, legs down with the webs spread), sets its belly on the sand (tropicbirds
  cannot stand or walk), holds its wings up a moment and folds them. The stick turns it on the
  spot. Triangle again: a crouch as the wings open, a hop, strong beats up and away, its call.
  The HUD says when a landing is possible. `GAME_REST=1` starts resting on the first beach
  ahead; `BIRD_DEBUG=1` logs the clips' state; `BIRD_CLIPS=0` leaves the clips alone.
- The ground model: `docs/trade_wind/tropicbird_ground.py` (Blender, headless) makes
  `assets/trade_wind/bird/tropicbird_ground.glb` from `tropicbird_rigged.glb`, and the game
  loads it when it is there (`BIRD_MODEL=flight` for the old one). It straightens the model
  (it was turned 12.8 degrees in its file), centres and sizes it, flattens the shards under
  the breast, adds the wing fold as four shape keys with the clip `Fold` (each vertex placed
  by where its feather grows: upper arm back, forearm forward, hand back, the feathers
  closing like a fan, tertials on top) and legs (shin, tarsus, webbed foot as rigid parts)
  with the clip `Legs` (0 s tucked, 1 s down with webs spread, 1.3 s bearing weight, 2 s
  folded at rest). The game never plays the clips: it seeks them (`bird_clips`) from
  `Bird::fold` and `Bird::legs`. With a third argument the script renders previews.
  Not yet looked at in the running game: the stills came out black because the window was
  hidden behind another app, so the timing and look of the landing still need a play test.
- Haze over the sea (2026-12-05): Bevy's sky pass, which also lays the air's haze over the
  scene by depth, ran before the sea was drawn (its order with the transmissive pass is left
  open). Land faded with distance and the sea did not: from Tahiti Iti the main island was a
  pale flat shape on a dark sea, and the hazed sea bed showed through the water as a box with
  the model's straight edges. The sky pass now runs after the transmissive pass
  (`ssgi.rs`, `SEA_HAZE=0` for the old order), so the water's surface takes the haze of its own
  distance and the sea fades into the horizon as the land does. The sky pass no longer emits
  NaN on grazing rays to a far sea (`bruneton_functions.wesl`, `render_sky.wesl`). Still there:
  faint vertical streaks in the reflections of a near sea seen from high up.
- Four islands (2026-12-05): the map is `assets/trade_wind/islands` when present (209 x 121 km,
  7081 x 3952 cells): Tahiti's own cells, edits included, inside a wider raster with Moorea,
  Tetiaroa and Maiao (`merge_islands.py` checks the raster equals Tahiti's unedited model in
  the overlap: it does, to the millimetre). The world's origin stays at the centre of Tahiti's
  grid, so every coordinate written down before still holds; `Dem::corner` is the grid's
  north-west corner and `Dem::main` Tahiti's window (the time attack's tracks and Tahiti's
  spots are found there). Free flight has three more starting spots. Everything derived from
  the model (rivers, bakes, reef, trees) covers all four islands by the same code. The open
  sea is skipped where it costs (sea and calm textures, chunks). Loading: about 25 s (it was
  12); 3.8 GB resident.
- The moving origin (`origin.rs`, its header is the reference): what is drawn is at
  `map - MapOrigin::offset`. Map-fixed things (terrain, trees, grass, rivers) are children of
  `MapOrigin::root`, in map coordinates; moving things (camera, bird, rings) are root entities
  in render coordinates; code asking the map about them adds the offset (`MapOrigin::map`,
  `game.rs`'s `Land`); shaders get it as a material uniform (terrain, surf, clouds) or as
  `globals.origin` (trees: `WorldOrigin` in `bevy_render::globals`, added for this. Changing a
  tree material at the switch left the meshlet pass without it for a frame: the whole forest
  blinked). One anchor per island (`anchors`), multiples of 9216 m (the sea's wave tiles
  divide it); Tahiti's is zero. `rebase` switches to the nearest island's anchor in
  `PostUpdate`, with a 2 km margin: mid-channel. Tested with `ORIGIN_FLIP=3` and a still
  camera off Moorea: frames across a switch differ no more than any two frames, but for one
  frame of softer edges (the temporal anti-aliasing starts over). The planet of Bevy's
  atmosphere is kept under the camera (`planet_under_camera`): it was under the origin, which
  put a far sea a kilometre up in thinner air and changed the sky's colour at a switch.
  `bevy_fft` has `WaterOriginShift`, so the foam carried from frame to frame moves with the
  world. Not moved by a switch: the texture phase of sand and other fine detail (in render
  coordinates on purpose: sharp far from Tahiti, and no land is near when a switch happens).
- Reef (2026-12-05), from satellite imagery of Moorea and the surveys' zones: a fringing flat
  against the shore, a deep channel a third of the way out where the lagoon is wide (it comes
  and goes along the coast), the back reef (a broad flat one or two metres down, pale sand
  with coral heads thickening to a pavement before the crest: the bright turquoise band), the
  crest, and a gentler fore reef (20 m down at 150 m out, then the island's flank). Passes
  cut 22 to 26 m deep from the open sea into the channel (`sea_depth`, the sea floor's part
  of `colour`). Teahupo'o's view still matches its photograph.
- Mountains (2026-12-05): a far skyline was a row of spikes because each level of detail
  sampled the full-detail ground at its own coarse spacing: relief finer than the mesh is
  noise there. `Dem::ground_at(x, z, spacing)` leaves out what a mesh of that spacing cannot
  hold (each term less its mean, so levels agree on average), and the levels reach a step
  further (`LOD_DISTANCE`). High ground is read through a Catmull-Rom interpolation
  (`model_smooth`): rounded tops instead of four-sided tents. Crests: one broad crease plus
  blunt knobs at two sizes (the islands' skylines are teeth and notches, not needles). Steep
  ground has benches (lava flows, 13 m). Cliff faces in the shader: layers of dark basalt
  with seams and joints, seeps, ferns on the ledges (`trade_wind_terrain_fragment.wesl`).
  `flutes` (off, `FLUTES=1`): bare near-vertical faces pushed in and out sideways in ribs,
  since a height field cannot carve a wall; written with the screen locked, never looked at.
  Still wrong: a sheer wall across one model cell is a smooth bulge (near -15,000, -14,000 on
  Tahiti, for one); the far peaks are still the model's 30 m cones.
- The resting bird no longer creeps downhill (its target was offset along the ground's
  normal every frame; left alone on a sloping beach it slid into the sea in half a minute).
- Lighting fixes: the forest's crowns shade each other past the shadow maps (`canopy_sun`,
  the bounce bake's alpha); the island's baked shadow reaches the water (calm map green
  channel, `water_sun` in `bevy_fft`); the sun's path wider (capillary slope variance); a faint
  aureole round the sun (`sample_sun_radiance`); no lone cumulus over the island (it formed
  as smooth eggs). The green glow off beaches: submerged sand was glossy and mirrored the low
  sun (now matte under the sea), refraction traces could land on the dry shore (rejected above
  the surface), and the underwater bed light now follows its slope (`underwater_lighting_on`).
- Palms: dense fronds (22 to 28, 64 leaflet pairs each, a V near the base, drooping to the tip,
  per-leaflet tones and dry tips from `palm_frond_texture`), dead fronds and coconuts.
- Forest edge: the canopy's ground darkening and its stand-in crowns scale with the real
  cover (they were full wherever cover passed 3 %, a dark band along every forest edge).
- Clouds: the march stops at the terrain (depth prepass), fading over 250 m; the high deck
  mostly grey-lavender, peach and gold towards the sun, thick parts darker. Sun disc 0.8
  degrees, dimmer so its colour shows; bloom 0.2.
- Shoreline from a signed distance to the coast with noise (the model's cells drew low
  islands with stair-stepped edges); sediment fans only at lake inlets (`SEA_FANS=1` for the
  river-mouth fans, which laid brown plates across the lagoon).
- Frame budget at 6 km (720p, TAA, MetalFX to 1440p): forest views 32.5 ms, coast 16 to 27 ms,
  Teahupo'o 19 ms. Savings: the sky's environment light filtered once instead of every frame
  (`sky_light.rs`, from bevy_fft's beach; 3 ms), thinner far bands (3 ms), the foam overlay
  leaving early away from the reef, an error floor of 2.5 cm in the meshlet LOD selection
  (`cull_shared.wesl`, `MESHLET_ERROR_FLOOR`: no level finer than that is drawn however close).
  Still slow: the camera inside or just above a crown (51 to 73 ms): the few trees against
  the lens are rasterised in hardware at full detail (the vertex stage of `raster_hardware`).
- Black frames, the last causes: `pow` of a negative base and `smoothstep` with reversed
  edges in the surf code (both NaN on Metal), blended in through the foam's alpha. TAA
  (`taa.wesl`) now drops non-finite colours from its history and input, so one NaN pixel can
  no longer spread over the whole frame.
- Geometry: five straight-down shots over the island found no holes or cracks (skirts on
  every chunk, the fine patch blends into the chunks' exact triangles).
- Far canopy (terrain shader): domain-warped crowns (no fish-scale pattern), stands of 80 m,
  sky light cut to 55 % where crowns are below a pixel (a canopy is a volume, lit on top),
  matte leaves (a sheen turned mountainsides sky-grey).
- Wind: whole trees lean and rock slowly; the per-vertex flutter read as writhing branches.
- Water: `bevy_fft` (FFT ocean, 4 cascades incl. a 1 km swell cascade, quadtree surface,
  transmissive optics showing the seabed) plus this bench's breakers as a blended layer.
- Earlier trees out to 3,400 m; the far canopy's crowns, colour and speckle were
  measured against the trees across the hand-over and matched, so the edge does not show.
- Peaks: knife-edge crests from ridged noise where the ground is convex and high.
- Rendering budget: island at 720p, TAA, MetalFX to 1440p by default; tree error 3 px (same
  look, half the raster time). About 15 to 28 ms; the Vaihiria view is at 34 ms.
- Half-float overflow: the sun's glint on calm water exceeded the HDR target's range; the
  infinity turned whole frames black (the "random" black screenshots). Water output is now
  clamped.
- Beach: Poly Haven's CC0 `coast_sand_01` (2k, in `assets/trade_wind/pbr/textures`, not in
  git) on the shore band (the terrain's second UV set carries the sand share), at two scales
  so it does not tile, brightened to pale coral sand; its edge with the grass broken by noise;
  wind ripples that fade before they turn to moire; a dark, glossy wet band at the waterline
  whose edge laps with the swash.
- Grass near the camera on open ground (not sand).
- Sky and light, all cheap: Bevy's atmosphere (its aerial-perspective volume is a froxel
  grid); trade-wind cumulus with bases at 1,300 m that cap the peaks, as height fields:
  each cloud is a flat base curling up at the edges under a billowed top, found along the
  view ray by a short march (12 to 36 steps, more for grazing rays) refined by bisection, so
  neither grain (a jittered volume march without temporal accumulation) nor banding (one
  without jitter) shows; lit from the top's normal, a self-shadow sample towards the sun, grey
  mottled bases, wispy thin edges with a silver lining. No measurable cost. Sun shafts and
  humid haze: Bevy's volumetric fog in a 700 x 400 m box that follows the camera, cut by the
  sun's shadow cascades, scattering without absorbing (about 0.5 to 1 ms; `SHAFTS=0` turns it
  off). The sky's own environment light (`SKY_ENV_SIZE=64`) cost 2.2 ms for no visible change
  and stays off.
- 720p: about 21 ms on the coast and from 70 m over the forest (12.8 ms before the closed
  canopy and the sky work), 9 to 10 ms on the beach looking out to sea.

Still to do on the island (nature only: no villages or towns): reef and lagoon from real data
if a bathymetry source turns up, rivers, rock and cliff detail meshes, wave geometry near the
camera, a more varied far forest (several species, not one crown pattern), and the
far-terrain proxies for the 10 million tree test on the island itself.

### Open bugs (found 2026-11-26)

- ~~Cluster slot overflow corrupts GPU memory~~: fixed by change 18. The valley still uses
  2^23 slots so nothing is dropped.
- **A 4 km terrain as one meshlet mesh** draws stray giant triangles (coarse clusters span
  kilometres; quantization suspected). The valley terrain is an ordinary mesh.
- **Meshlet material pipelines are cached per view key and material type**, not per material
  key, so all `StandardMaterial`s share the variant compiled first.
- **Dark grey sheet over the channel between Moorea and Tahiti** (reported 2026-12-05):
  not seen again after the fix of 2026-12-07 below, and not confirmed gone either. Where it
  was reported (`GAME_START=free GAME_POSE=-36000,1316,-12000,95`) the meshlet passes were
  running on stale buffers (no tree cell exists over the open sea), which drew garbage and
  then blacked the frame out; the still there now shows a plain sea and Tahiti backlit by
  the low sun. Julien is to say whether it still shows in play. If it does, the guesses
  left are the islands' baked shadow on the water (`lighting_bake`'s march stops at 12 km
  though a 4 degree sun throws shadows of 17 to 32 km) and the clouds' shadow near their
  base at 1,300 m.

### Fixed on 2026-12-07 (how they were found, for the next one of the kind)

- **All-black frames and a frozen game over the open sea** (the "crash" reports were the
  frozen process being killed). With no tree cell in the scene,
  `prepare_meshlet_per_frame_resources` returned early and left last frame's resources on the
  views; the culling passes ran again on them, their counters (zeroed by being created anew)
  kept counting, and after a few frames `cull_cells` wrote past the candidate lists: a GPU
  address fault, after which Metal drops every command buffer of the process (a black frame
  in 7 ms, HUD included) or stalls the queue. Fixed: the resources are taken off the views;
  the candidate lists are bounds-checked; `morph::layer_count` no longer reads descriptor
  `u32::MAX` (a mesh with morph targets and no weights: the same kind of fault).
  Found with `MTL_DEBUG_LAYER=1` (names the error: "GPU Address Fault") then
  `MTL_SHADER_VALIDATION=1` (names the shader and the buffer). Both run clean now over the
  channel and from the Tahiti start. A black still is no longer only "the screen is locked".
- **Pale blue specks over the forest in fast, low flight.** Pixels of the terrain that
  nothing painted, showing the clear colour: the terrain's main pass keeps a pixel only
  where its depth is not behind what its depth prepass drew, the two pipelines round the
  displaced vertex (the canopy sinking near the camera) differently, and a few pixels a
  frame lost the test, new ones each frame while the camera moved. Temporal anti-aliasing
  hid most; those it let through were the specks, smeared by the motion blur. Fixed in
  `trade_wind_terrain.wesl` (and the ocean's): the main pass draws 0.002 % nearer. Making
  the two shaders identical statement for statement was not enough. Found with
  `GAME_AUTO=40,150` (the bird flies itself at 40 m over the canopy at 150 km/h),
  `FRAMES=60`, `CLEAR_DEBUG=1` (magenta clear colour) and `AA=off GAME_BLUR=0 UPSCALE=off
  BLOOM=0` (the raw frame: about 7 unpainted pixels a frame before, none after, on two
  routes). Ruled out on the way, with their own fixes kept: a new tree cell given the dummy
  material slot when extracted before its material (now ordered, and the last known slot
  kept), and its material ID only set a system later (now at extraction when known).
- **21 fps low over the forest** (47 ms; the shadowless frame was 25). The sun's shadows
  cost 21 ms there: three cascades over 450 m at 2048 texels, though the trees take their
  shade from the bake beyond 140 m. Now two cascades over 160 m at 1024, the second every
  third frame, 10 px of error, and trees further than the shadow maps' reach plus a 30 m
  tree's shadow cast none (`MeshletLodSettings::shadow_caster_distance`, `SHADOW_CASTERS`):
  30 to 32 ms on three forest flights, 13 ms over the channel, 23 ms off Moorea, the picture
  all but unchanged. The frame is bound by the GPU: planting tree cells on background
  threads (a cell in the wrong band now stays until its replacement is ready, where it used
  to leave a gap) and skipping unchanged cells in the meshlet extraction took 25 ms of CPU
  work out of each frame and changed its length by nothing. The GPU gives no timestamps on
  Metal (`GPU_TIMES=1` lists CPU encoding times only): what a pass costs is found by
  switching it off. Still over budget at times: worst frames of 45 to 55 ms.

## Rivers and beaches up close (2026-12-07)

Asked for: rivers and beaches that hold up from 3 m, no pop-in, photographic assets only.

- **Props** (`meshlet_forest/props.rs`, `PROPS=0` off, `PROPS_LOG=1`): rocks, driftwood,
  shells, ferns and broad-leaved plants as cells of meshlet instances, streamed like the
  trees and planted on background threads. Three tiers by size, each planted from where its
  pieces are about two pixels tall (800, 300 and 140 m), so nothing pops. Rules: boulders in
  and beside rivers (most in small steep ones), cobbles along the water's edge and on gravel
  bars, plants thick on the banks and thinning over 50 m into the jungle's floor (larger
  further in). Beaches get only driftwood, branches and shells: rocks and rubble on sand
  looked dumped and were taken off. The pieces use the trees' material (the lighting bake:
  the mountains' shadow and the canopy's shade fall on them), with `flags.z` for things on
  the ground: the ground's own sky visibility and a darker foot where they meet it (no
  ambient occlusion pass: 15 ms here).
- **The kit** (`assets/trade_wind/props/`, git-ignored, 131 MB): Poly Haven CC0 scans,
  downloaded as glTF and converted in Blender (through its MCP add-on's socket, port 9876:
  `{"type": "execute_code", "params": {"code": ...}}`) by `docs/trade_wind/props_kit.py`
  into `<piece>.mesh` (positions, normals, UVs, triangles) and three PNG maps per set.
  Leaves drawn as alpha cut-outs are cut into real geometry there (subdivide to 3.5 to 5 mm,
  drop what the separate `Alpha` map hides, merge what stays flat): the cluster renderer
  draws no cut-outs. Sets: `rock_moss_set_01`/`02` (13 boulders), `rock_07`, `rock_09`,
  `stone_01`, `sand_rocks_small_01`, `dead_tree_trunk`, `dry_branches_medium_01`,
  `lambis_shell`, `fern_02`, `anthurium_botany_01`, `calathea_orbifolia_01`. `shrub_02`
  lost its thin stems in the cut and is left out. Meshlet bakes are cached in `cache/`.
- **Moss** (`docs/trade_wind/moss_bake.py`, offline): the rock scans carry little moss. Each
  texel of their atlases is given its place and normal on its rock, then Poly Haven's
  scanned `mossy_rock` (three-sided projection) replaces the scan's colour, keeping the
  scan's own light and dark, and its `aerial_grass_rock` moss carpet covers a quarter of
  each rock, on what faces up, taken to a rainforest's dark green. A procedural moss in the
  shader was tried first and looked painted: Julien's verdict, rightly. Nothing is coloured
  by formula now, only placed.
- **River water** (`trade_wind_river.wesl`): a body (half a metre hides most of the bed; it
  was a clear film that read as a wet stain), the sky mirrored from the environment map (a
  fixed blue glowed at dusk) and the banks' forest mirrored where the reflected ray meets a
  16 m wall of crowns a few metres back from each edge: dark along both banks, sky down the
  middle. Fades out later (900 m to 3 km; streams under the canopy 150 to 400 m).
- **Coconut palms** (`palm_meshes`): 12 to 20 m (one in five a young one), slender trunk
  with a swollen foot and Poly Haven's scanned `palm_tree_bark`, fronds arching from upright
  to hanging with 84 pairs of long drooping leaflets in a deep glossy green, five
  individuals. The dead fronds drawn down the trunk in the bark's colour read as frayed
  ropes and are gone.
- **Sand** (`trade_wind_terrain_fragment.wesl`): up close the photograph again at a hand's
  scale for its grain, flecks of pale coral and dark basalt, a sharp line where the last
  wave soaked it and damp sand fading out above.
- **Sea**: contrast-adaptive sharpening after the temporal anti-aliasing (`SHARPEN`, 0.7
  on the island: the 720p render's softness showed most on the water); the surf's foam
  broken into lace near the camera (finer octaves and a ridged one, fading out by 260 m);
  a flat floor 400 m down under the camera where the map has none (`DeepFloor`).
- **Shadows**: two cascades over 300 m (the same cost as over 160 m).
- Views for this work: `VIEW_RIVER=x,z,up` (stands in the river whose mouth is nearest,
  `up` metres upstream), `VIEW_BEACH=x,z`. Frame times at the end of the day: forest
  flight 30.4 ms, default start 34.2, river view 36.9 (35.4 before the props), beach 24,
  channel 13.
- Still to do: the water's dimming at dusk from the lighting bake (it follows the sun's
  height by rule); finer cut for the ferns (stair-stepped edges from 1.5 m); a swash on the
  beaches (asked for "only if it looks great"); the lawn-like grass with buttercups on banks
  and behind beaches (temperate, and it glows at dusk); grass radius (70 m; 140 m costs
  1.3 ms); waterfalls and peaks.

## The valley shot

`LAYOUT=valley FLY=1` reproduces `../targets/target_valley_meadow.png` and is budgeted at
720p under 33 ms (18 ms on 2026-11-27, with ambient occlusion) for a spatial upscale.
Leaves are baked with crown shading (`Soup::shade_as_crown`: normals bent outward, and each
triangle moved to one of 8 darker bands of its leaf atlas by its depth in the crown), the
meadow has 320 blades per m2 to 120 m with buttercups at the grass tips, a summer haze
(`HAZE`, 7 km), and cheap flat clouds. Trees are the four English
oaks and beech, maple and aspen saplings converted with `docs/trade_wind/usd_to_glb.py` (UVs
kept, twigs decimated 0.08 for oaks and 0.3 for saplings, trunk 0.15) into
`assets/trade_wind/pbr/`, with CC0 Poly Haven bark and leaf textures from
`docs/trade_wind/leaf_atlas.py`. Real trees grow only in a 30 m band along forest edges within
300 m; deeper and farther forest is canopy-textured bumps on the terrain (a cheap HLOD). A
Metal System Trace (`xcrun xctrace record --template 'Metal System Trace'`) gives per-pass GPU
times; at 720p nearly all the cost is meshlet rasterisation (hardware vertex stage first).

The builder logs one line per level at debug level:
`RUST_LOG=warn,bevy_pbr::meshlet=debug,meshlet_forest=info`.

## The bench

```
cargo run --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

Plants 2,500 trees on 400 m x 400 m, flies the same arc once per stage and prints a table.
`CELL=64` plants them as 64 m cells instead of one entity per tree and part; `CHURN=N` then
despawns and respawns N cells every frame to time streaming. `HILLS=<m>` puts rolling hills
under the forest (trees and camera follow the ground); `TERRAIN=clusters` (default) draws them
as a meshlet mesh so they occlude trees, `TERRAIN=mesh` as an ordinary mesh. The terrain bake
is cached like the tree (2.7 s for 2 km, 17 s for 4.4 km).

`GRASS=<blades per m2>` streams grass cells (16 m, of 2 m blade patches baked as a meshlet
mesh) within `GRASS_RADIUS` (200 m) of the camera; grass casts no shadow-map shadows. Blade
heights vary in clumps, with taller grass in hollows and a few seed stems; flowers (stems,
yellow and white heads, separate meshes) grow in drifts in the meadows. Over the outer half of
the radius patches get shorter until they sink into the ground, so there is no visible edge;
cells there are rebuilt as the camera moves. Radius 140 m costs about 1.6 ms more than 80 m.
`LAYOUT=meadow` keeps each grid point with the probability of a forest-cover noise field, for
forest masses and open meadows; `TREES` then counts grid points. `LOOK=1` (default) adds
sunlight exposure with raw sunlight, AgX, SMAA, sky ambient and distance haze (`FOG`, 9 km);
`LOOK=0` restores the plain look of the older history rows.

`TREE` takes a comma-separated list of glTF trees (default: medlar A to D); each planted tree
picks one. `TREE_SCALE` scales them all.

`SKY=1` (default) uses Bevy's atmosphere for the sky and aerial perspective;
`SKY_ENV_SIZE=128` also lights the scene from it (2.6 ms). `CLOUDS=<coverage>` (0.42) draws
volumetric cumulus: each pixel of a plane at the cloud base marches its view ray through a
1 km slab (`CLOUD_STEPS`, 16; `CLOUD_THICKNESS`, 1000), with 3 light samples towards the sun,
a multiple-scattering term and a per-pixel jitter. Sunlight comes from the scene's directional
light and, with `SKY`, Bevy's atmosphere transmittance LUT (mesh view bindings 31 to 33), so
the clouds follow the sun's colour and the exposure. 16 steps cost about 1 to 1.5 ms, 32
about 2.5 ms, on the meadow view. Grass out to 200 m instead of 120 m costs about 0.5 to 1 ms. `WIND=<strength>` (1) sways trees, grass and flowers, about
0.5 ms. `FLY_PITCH=<degrees>` tilts the fly-mode start view up.

The scene closest to the reference images so far (25,000 forest-sized trees, closed canopy,
meadows with flowers, atmosphere, volumetric clouds, wind, grass to 200 m; about 23 ms with
shadows matched, 19.5 ms without clouds and with grass to 120 m):

```
LAYOUT=meadow TREES=50000 SPACING=9 TREE_SCALE=3 CELL=64 HILLS=60 GRASS=100 ALTITUDE=15 cargo run --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

Two traps in the table: with cluster terrain, "forest ms" is wrong, because the empty stage
draws the terrain's shadows at full detail and can cost more than later stages. And before
2026-11-26 the bench ran at 60 Hz whenever its window lost focus (Bevy's default
`WinitSettings` update unfocused windows every 1/60 s), so any stage reading exactly 16.67 ms
in older runs is void. The bench now updates continuously.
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
| + error budget | 4.1 ms | 14.0 ms |
| + cells (`CELL=64`) | 4.2 to 4.7 ms | 14.1 ms |

The last column is "shadows matched to camera". At 2,500 trees cells change nothing: the cost is
on the GPU. They matter as the count grows (2026-11-26, 1 px, mean frame time):

| Trees (instances) | One entity per tree, no shadows | 64 m cells, no shadows | 64 m cells, shadows matched |
|---|---|---|---|
| 40,000 (80,000) | 10.0 ms | 5.7 ms | 17.9 ms |
| 250,000 (500,000) | - | 8.1 ms | 22.4 ms |
| 1,000,000 (2,000,000) | - | 14.9 ms | 29.8 ms |

At one entity per tree, 1 px and 2 px cost the same: the time is fixed per-instance work
(extraction and upload every frame), not triangles. With cells, the million-tree forest
renders to its 8 km horizon. Most of its 15 ms is the distant trees, each still walked and
rasterised on its own, which is the job of the coarsest-level shortcut and the HLOD patches.
On hills (250,000 trees, 64 m cells, 120 m hills, camera 25 m above ground, 1 px): no
shadows 7.5 ms with the terrain as a mesh, 6.5 ms as clusters; shadows matched 24.8 and
21.7 ms. Images are identical. The gain is small because the camera sees over most hills.

Shadow cost on the meadow scene (shadows matched minus no shadows, 1 px), by setting:
4 cascades x 2048 12.2 ms; terrain not casting 12.0; 300 m reach 9.5; 3 cascades 8.9;
1024 maps 8.4; 3 x 1024 6.4; far cascades every 2nd frame 6.9; every 3rd frame 5.2. The
meshlet shadow path costs per texel (clear, raster, resolve, depth pyramid per cascade), so
cost follows map area, not casters. The bench now defaults to `CASCADE_EVERY=2`.

The meadow scene above (80,000 trees planted, 100 blades/m2 grass, `LOOK` on, 1 px): no
shadows 5.6 ms without grass, 7.1 ms with; shadows matched 17.4 and 19.2 ms. Grass costs
about 1.5 to 2 ms.

Streaming 8 cells per frame (250,000 trees) costs nothing measurable; 64 cells (about 3,900
trees) per frame costs about 0.7 ms.

Current table: empty scene 2.6 ms; 1 px without shadows 4.1 ms; 1 px with shadows at full
detail 17.7 ms; 1 px with shadows matched to the camera 14.0 ms; the 2 px stages are no
faster, so the remaining shadow cost (about 10 ms for four 2048 cascades) is no longer
bound by triangle count.

## Build order

1. **Scaling to millions of instances.** In order: cells of trees culled and streamed as
   units (done); slimmer per-instance data (needed to fit 10 million); the coarsest-level
   shortcut; HLOD forest patches. Then run the 10 million tree test.
2. **Terrain through the cluster path.** Only cluster geometry occludes cluster geometry, so
   mountains must be clusters to hide the forest behind them, and cells need terrain
   occlusion.
3. **Shadows:** virtual shadow maps plus screen-space shadows. Until then the bench uses
   four 2048 cascades, which cost about 10 ms; updating far cascades less often is a cheap
   interim saving.
4. **Wind, textures, grass.** The bench tree is untextured and static. The cluster path has
   no vertex animation and no alpha masking, and the grass asset is alpha cards. Wind also
   decides how much a shadow cache can save, so settle its design before virtual shadow
   maps are finished.
5. **Global illumination:** near field first (extend the existing visibility-bitmask pass
   to gather bounce light), then opacity volumes in the builder, then the voxel clipmap.
6. **Sky, volumetric clouds, water, AgX controls, spatial upscaling.**

Each step gets a number from the bench or a scene like it before the next one starts.

## Things that cost time once already

- zsh does not split an unquoted `$var` into words: `env $base ...` with `base="A=1 B=2"` sets
  one variable `A` to `1 B=2`. Use an array, `base=(A=1 B=2)`, or `${=base}`.

- This worktree was created inside a sandbox, so its `.git` file and
  `../bevyNext/.git/worktrees/bevy-0.20/gitdir` held `/sessions/...` paths and git failed with
  "not a git repository". `git worktree repair ../bevy-0.20`, run from `../bevyNext`, fixes
  both.

- Homebrew on this Mac is the Intel build under Rosetta and cannot upgrade Rust. Rust comes
  from rustup (`stable-aarch64-apple-darwin`); `which rustc` must print `~/.cargo/bin/rustc`.
- Bakes are not bit-identical between machines, so judge the builder by the per-distance
  table it prints here, not by numbers from elsewhere.
- The cluster path needs `Msaa::Off` and opaque materials.

## Beaches, sand and the shore break (2026-12-07, evening)

- **Sand** (`trade_wind_terrain_fragment.wesl`). Poly Haven's `sand_03` at its real size (2 m a
  tile, a millimetre a texel) replaces `coast_sand_01`, whose ripples striped every beach. Only
  its tone and relief are used; the colour is the beach's. Per-grain tone, tilt and sun-catching
  facets come from an integer hash in cells sized to the pixel. No parallax on sand.
- **Precision.** On Tahiti render and map coordinates are the same numbers, tens of kilometres
  from the origin, where a float steps by 2 mm. The terrain's vertex shader now puts in `uv` the
  position relative to a point near the camera (a multiple of 64 m), and the sand uses that. What
  is drawn with it must repeat over 64 m (texture tiles, grain cells, foam cells do).
- **Black and white sand** (`Dem::sand_zones`, `Dem::white_sand`). Tahiti's own beaches are black
  basalt sand; white coral sand from Punaauia to Paea and at Maui beach; Moorea, Tetiaroa and
  Maiao white. Sources: Air Tahiti Nui's and Les Deux Pieds Dehors' beach guides.
- **Marks in the sand** (`SandMarks`, `sand_marks` in the shader; the bird's belly shuffle in
  `game.rs`). Written, then set aside at the user's request: off unless `SAND_MARKS=1`. They are
  shapes in the sand's shading, not displaced sand.
- **Palms.** Leaflets as wide as they are spaced (the crown was a see-through comb), fronds'
  gloss as the forest's leaves, grey trunks. Odd seeds lean hard (`palm_lean`) and are planted
  only within 45 m of the water, turned to lean out over it.
- **Grass** on the island is tinted to the forest edge's green (it was a lime lawn).
- **Shore break** (`swash`, `foam_cells`, `foam_lace`, the same code in the sea's and the
  terrain's shaders). A bore every 6.5 s comes in over the last 13 m of water, runs up the sand
  as a sheet with a foam front, drains back leaving lace. Strong only where a pass lets the
  swell in (`Dem::surf`, carried in the sand vertices' colour alpha; the sea takes it from its
  texture's pass channel), a lap of thin foam inside the lagoons.
  The sea texture's coast distance is 16 m at the waterline (30 m cells).
- **Lidar** (`docs/trade_wind/lidar_shore.py` mosaics the tiles). SHOM/Litto3D 2015, 5 x 5 km off
  Faa'a, 1 m and 5 m grids, kept outside the repository (7.8 GB, in the user's Downloads).
  Measured and applied to every island's made-up shore: reef flat 0.8 to 1.7 m deep, crest 0.3
  to 0.8 m; the channel a trough 18 to 25 m deep with walls 50 m wide; the fore reef 4 m down
  at 55 m, 15 at 125, 30 at 170, 46 at 250; natural shores rising 1 in 9, 1.5 m up 12 m in
  (`sea_depth`, and the foreshore ceiling in `land_ground`). The survey's own shore is mostly
  the airport's, so its grids are not used as terrain.

Not done: waterfalls and peaks; the river water's dimming from the bake; the ferns' cut edges.

## Shallows, summits, waterfalls, ferns (2026-12-07, night)

- **Facets in shallow water** were the water's, not the bed's: where the screen-space refraction
  trace ran off the frame, `bevy_fft`'s `optics.wesl` fell back on the path along the straight
  view ray, far longer at a grazing view. It now falls back on the refracted ray's path from
  the column (uncommitted in `../bevy_fft`, branch `trade-wind`).
- **Tree line** (`Dem::summit`): crests that stand above their surroundings from 600 m up, and
  everything above 1900 m, carry no forest. The terrain's shader draws moss, grass and basalt
  there (the block before the rock scars), and `props.rs` plants boulders, ferns and stones.
  `VIEW_PEAK=x,z,back,up` stands by the highest ground near a point.
- **Waterfalls** (`rivers::terrace`): each steep run of a drawn river (3 km2) is cut into
  plunges of at most 40 m, lip, foot 3.5 m out, pool, gorge walls (`Segment::wall`,
  `WALL_SLOPE`) carved by `Rivers::carve` and kept clear of trees. The river shader draws the
  plunge as a curtain of strands (slope above 1.1: the slope is taken over 20 m) and the mist
  sheets `river_mesh` stands at each foot (half width 200 marks them).
  `VIEW_FALL=n,back,up` looks at the n-th tallest.
- **Foreshore**: a 25 m backshore rising 1 in 10 behind the 12 m beach before the land lifts.
- **Ferns**: `props_kit.py` slides the cut's edge onto the leaf's outline.
- **Lagoon foam**: thin foam uses the small cells only.

## The journey (2026-12-08)

The story mode after the design "The Tern and the Canoe" is in `game.rs` (`Mode::Journey`),
`journey.rs`, `journey_air.rs` and `journey_life.rs`; how it is built, what is thinner than the
design and what has and has not been checked are in `docs/trade_wind/journey.md`. Its models
are in `assets/trade_wind/journey/`, built by the Blender scripts in
`docs/trade_wind/journey_assets/`. `Dem::glade` keeps the epilogue's valley mouth open, and
`KNOWN_PASSES` has Moorea's Tareu pass.
