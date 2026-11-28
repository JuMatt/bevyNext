# [![Bevy](https://bevy.org/assets/bevy_logo_light_dark_and_dimmed.svg)](https://bevy.org)

[![License](https://img.shields.io/badge/license-MIT%2FApache-blue.svg)](https://github.com/bevyengine/bevy#license)
[![Crates.io](https://img.shields.io/crates/v/bevy.svg)](https://crates.io/crates/bevy)
[![Downloads](https://img.shields.io/crates/d/bevy.svg)](https://crates.io/crates/bevy)
[![Docs](https://docs.rs/bevy/badge.svg)](https://docs.rs/bevy/latest/bevy/)
[![Discord](https://img.shields.io/discord/691052431525675048.svg?label=&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/bevy)

## Trade Wind fork

This branch (`trade-wind-0.20`) is a fork of Bevy 0.20.1 built for Trade Wind, a flight game
over the island of Tahiti at 1:1 scale: you fly a white-tailed tropicbird over forests, valleys,
reefs and lagoons at sunset. It targets an Apple M2 Pro, rendering at 720p, upscaled by MetalFX
to 1440p, at 30 fps, and pushes Bevy's virtual geometry (meshlet) renderer towards lush forests
at a giant scale. Working notes, design and benchmark history are in
[`TRADE_WIND.md`](TRADE_WIND.md).

**Minimum requirement: a Mac with an Apple M2 Pro** (macOS, Metal).

What the fork adds to Bevy:

- **Virtual geometry without 64-bit texture atomics.** The meshlet visibility buffer has a
  storage-buffer path, and an upstream depth-pyramid bug is fixed.
- **Voxel levels of detail.** Foliage that triangle simplification cannot reduce turns into
  area-preserving voxel proxies, so whole trees stay cheap at any distance.
- **`MeshletLodSettings`**: detail error in pixels for cameras and shadow maps, with shadows
  capped to what the camera can resolve.
- **`MeshletTwoSided`**: two-sided leaves without baked back faces.
- **`MeshletCell`**: one entity draws thousands of instances. Instance data persists on the
  GPU, cells are culled and streamed as units, and a million trees render to an 8 km horizon.
- **`ShadowCascadeUpdateInterval`**: far shadow cascades redrawn every N frames, staggered
  (12.2 ms to 6.9 ms on the forest scene).
- **`MeshletWind` / `MeshletWindSway`**: gusting wind on trees, grass and flowers, identical in
  both rasterizers, with correct motion vectors and culling.
- **Atmosphere with meshlets**: Bevy's procedural atmosphere works on meshlet views; its sky
  pass is a public system set (`RenderSkySystems`) to order passes against, and the sun disk
  gets an aureole, the glow haze scatters around a low sun.
- **Meshlet materials**: contact shadows on meshlet views, and the instance's origin and axes
  in the meshlet vertex output (per-tree shading such as crown domes).
- **Regular meshes in front of meshlets keep their motion vectors.** The meshlet prepass ran
  after the regular prepass and overwrote the normals and motion vectors of anything in front
  of meshlets, so moving objects took the ground's velocity and TAA and motion blur smeared
  them see-through. It now runs first.
- Robustness: TAA drops non-finite colours instead of letting them spread over the frame,
  prepass pipelines name their entry points, fixes to the cluster builder's bounding spheres
  and hidden-entity extraction.

The `meshlet_forest` example is the benchmark, showcase and game:

- **`LAYOUT=tahiti`**: Tahiti from its elevation model, streamed terrain with procedural detail,
  rainforest and coconut palms streamed around the camera, rivers and waterfalls, an FFT ocean
  with a made-up reef and lagoon (`bevy_fft`, patched), raymarched clouds, a moist Pacific
  atmosphere at sunset. Lighting is baked where real-time shadows do not reach: mountain and
  canopy shadows, sky occlusion and bounce light, blended into the shadow maps, screen-space
  bounce light and reflections near the camera.
- **`GAME=1`**: the flight game. A rigged tropicbird at real size with procedural flapping,
  gamepad controls (bank to turn, trigger barrel rolls, right-stick camera), free flight and a
  time attack over three tracks (the Papenoo valley, the north coast, a summit climb),
  synthesised wind, bird call and music, a foam and spray trail when skimming the sea, motion
  blur, and a menu with display and audio settings.

```sh
BEVY_ASSET_ROOT=$PWD LAYOUT=tahiti FLY=1 GAME=1 \
  cargo run --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

The forest benchmark of the earlier history still runs:

```sh
FLY=1 FLY_PITCH=10 LAYOUT=meadow TREES=50000 SPACING=9 TREE_SCALE=3 CELL=64 HILLS=60 GRASS=100 ALTITUDE=15 \
  cargo run --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

The tree, bird and elevation assets are licensed or generated and not in the repository
(`assets/trade_wind/` is git-ignored); see `TRADE_WIND.md` for how they are made. The water
needs `bevy_fft` checked out next to this repository, on its `trade-wind` branch.

## What is Bevy?

Bevy is a refreshingly simple data-driven game engine built in Rust. It is free and open-source forever!

## WARNING

Bevy is still in the early stages of development. Important features are missing. Documentation is sparse. A new version of Bevy containing breaking changes to the API is released [approximately once every 3 months](https://bevy.org/news/bevy-0-6/#the-train-release-schedule). We provide [migration guides](https://bevy.org/learn/migration-guides/), but we can't guarantee migrations will always be easy. Use only if you are willing to work in this environment.

**MSRV:** Bevy relies heavily on improvements in the Rust language and compiler.
As a result, the Minimum Supported Rust Version (MSRV) is generally close to "the latest stable release" of Rust.

## Design Goals

* **Capable**: Offer a complete 2D and 3D feature set
* **Simple**: Easy for newbies to pick up, but infinitely flexible for power users
* **Data Focused**: Data-oriented architecture using the Entity Component System paradigm
* **Modular**: Use only what you need. Replace what you don't like
* **Fast**: App logic should run quickly, and when possible, in parallel
* **Productive**: Changes should compile quickly ... waiting isn't fun

## About

* **[Features](https://bevy.org):** A quick overview of Bevy's features.
* **[News](https://bevy.org/news/)**: A development blog that covers our progress, plans and shiny new features.

## Docs

* **[Quick Start Guide](https://bevy.org/learn/quick-start/introduction):** Bevy's official Quick Start Guide. The best place to start learning Bevy.
* **[Bevy Rust API Docs](https://docs.rs/bevy):** Bevy's Rust API docs, which are automatically generated from the doc comments in this repo.
* **[Official Examples](https://github.com/bevyengine/bevy/tree/latest/examples):** Bevy's dedicated, runnable examples, which are great for digging into specific concepts.
* **[Community-Made Learning Resources](https://bevy.org/assets/#learning)**: More tutorials, documentation, and examples made by the Bevy community.

## Community

Before contributing or participating in discussions with the community, you should familiarize yourself with our [**Code of Conduct**](./CODE_OF_CONDUCT.md).

* **[Discord](https://discord.gg/bevy):** Bevy's official discord server.
* **[Reddit](https://reddit.com/r/bevy):** Bevy's official subreddit.
* **[GitHub Discussions](https://github.com/bevyengine/bevy/discussions):** The best place for questions about Bevy, answered right here!
* **[Bevy Assets](https://bevy.org/assets/):** A collection of awesome Bevy projects, tools, plugins and learning materials.

### Contributing

If you'd like to help build Bevy, check out the **[Contributor's Guide](https://bevy.org/learn/contribute/introduction)**.
For simple problems, feel free to [open an issue](https://github.com/bevyengine/bevy/issues) or
[PR](https://github.com/bevyengine/bevy/pulls) and tackle it yourself!

For more complex architecture decisions and experimental mad science, please open a [GitHub Discussion](https://github.com/bevyengine/bevy/discussions) so we can brainstorm together effectively!

## Getting Started

We recommend checking out the [Quick Start Guide](https://bevy.org/learn/quick-start/introduction) for a brief introduction.

Follow the [Setup guide](https://bevy.org/learn/quick-start/getting-started/setup) to ensure your development environment is set up correctly.
Once set up, you can quickly try out the [examples](https://github.com/bevyengine/bevy/tree/latest/examples) by cloning this repo and running the following commands:

```sh
# Switch to the correct version (latest release, default is main development branch)
git checkout latest
# Runs the "breakout" example
cargo run --example breakout
```

To draw a window with standard functionality enabled, use:

```rust
use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .run();
}
```

### Fast Compiles

Bevy can be built just fine using default configuration on stable Rust. However for really fast iterative compiles, you should enable the "fast compiles" setup by [following the instructions here](https://bevy.org/learn/quick-start/getting-started/setup).

## [Bevy Cargo Features][cargo_features]

This [list][cargo_features] outlines the different cargo features supported by Bevy. These allow you to customize the Bevy feature set for your use-case.

[cargo_features]: docs/cargo_features.md

## Thanks

Bevy is the result of the hard work of many people. A huge thanks to all Bevy contributors, the many open source projects that have come before us, the [Rust gamedev ecosystem](https://arewegameyet.rs/), and the many libraries we build on.

A huge thanks to Bevy's [generous sponsors](https://bevy.org). Bevy will always be free and open source, but it isn't free to make. Please consider [sponsoring our work](https://bevy.org/donate/) if you like what we're building.

<!-- This next line need to stay exactly as is. It is required for BrowserStack sponsorship. -->
This project is tested with BrowserStack.

## License

Bevy is free, open source and permissively licensed!
Except where noted (below and/or in individual files), all code in this repository is dual-licensed under either:

* MIT License ([LICENSE-MIT](LICENSE-MIT) or [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))
* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))

at your option.
This means you can select the license you prefer!
This dual-licensing approach is the de-facto standard in the Rust ecosystem and there are [very good reasons](https://github.com/bevyengine/bevy/issues/2373) to include both.

Some of the engine's code carries additional copyright notices and license terms due to their external origins.
These are generally BSD-like, but exact details vary by crate:
If the README of a crate contains a 'License' header (or similar), the additional copyright notices and license terms applicable to that crate will be listed.
The above licensing requirement still applies to contributions to those crates, and sections of those crates will carry those license terms.
The [license](https://doc.rust-lang.org/cargo/reference/manifest.html#the-license-and-license-file-fields) field of each crate will also reflect this.

The [assets](assets) included in this repository (for our [examples](./examples/README.md)) typically fall under different open licenses.
These will not be included in your game (unless copied in by you), and they are not distributed in the published bevy crates.
See [CREDITS.md](CREDITS.md) for the details of the licenses of those files.

### Your contributions

Unless you explicitly state otherwise,
any contribution intentionally submitted for inclusion in the work by you,
as defined in the Apache-2.0 license,
shall be dual licensed as above,
without any additional terms or conditions.
