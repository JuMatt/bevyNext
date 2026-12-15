# Trade Wind: the journey, as built

The design is the user's "Trade Wind — The Tern and the Canoe: Journey Design" (7 December
2026): a white tern leads a lost voyaging canoe to land, six chapters and an epilogue, no words,
no fail state. This file says how that design is realised in `examples/3d/meshlet_forest`, and
where the build is thinner than the design. It is the reference for anyone continuing the work.

## State of the game and what remains: 14 December 2026

**Read this first.** The sections after this one are the history: what was built, how, and what was
measured. Where one of them disagrees with this one, this one is right. On the evening of the 13th the
user asked to "finish the tree transition then work on virtual shadow maps and voxel global illumination.
but make sure i can revert to current render", to compare them on look and frame rate, and to be able to
switch them on and off: all built ("The light, three ways"). On the 14th, having seen the comparison: "just
make those new render feature default when i launch the game", and before that: "forget about the story for
now. i just care about the free flight mode". So the story's part of the list below waits.

**Everything is saved.** This repository: branch `trade-wind-0.20`, pushed to the user's fork. The
water library, `../bevy_fft`: branch `trade-wind`, committed on this machine only (5675aaf). The
game does not build without it. The tag `trade-wind-before-vsm-gi`, in both, is the render as it was
before the lighting was touched.

To play (the prebuilt program is up to date):

```
cd ~/Games/bevyNext/bevy-0.20 && BEVY_ASSET_ROOT=$PWD LAYOUT=tahiti FLY=1 GAME=1 ./target/release/examples/meshlet_forest
```

`JOURNEY=n` in front of `GAME=1` starts at chapter n (0 the prologue, 7 the epilogue). To build:
`cargo build --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"`.

### Where it stands

| Part | State | Judged from |
|---|---|---|
| Free flight, midday and sunset | Done: grown forest and palms, clouds, lagoons, the light of both hours | The user's own flights ("it look better for sure already") |
| Trees | Remade on 13 December after the user's "bit blocky in their shape": leaves with their own outlines, crowns of separate leaves out to 170 m, grown from their branches. Since the 14th one level of leaves dissolves into the next and twigs thin out | The user: "shape is ok". What changes as one flies: recorded flights |
| The light | Virtual shadow maps and light from voxels, on from the start since the 14th; the light before them still there, each with its switch | Stills and recorded flights of both; the user flies with it now |
| The camera in free flight | Nearer since the 14th ("a bit closer to the bird"): 2.8 m from her at 80 km/h, 3.5 at 130, 3.9 at 180; it was 3.9, 5.6 and 7.2. The right stick takes it all the way round her at any speed, under and over her too; it stays where it is left, and a press on the stick takes it back behind her. D-pad down or C: the chapters' nearer camera, remembered | Its arithmetic, flown on paper at every speed. In the game: the user's own flights |
| Dolphins | New model and motion. The water answers them: ripples, splashes, foam, breath; seen from above they waver with the surface. Seven pods in free flight | Films |
| The atoll (Tetiaroa) | Quality pass done: one ring of reef and motus, its lagoon floor, its birds | Stills and recorded flights |
| Sea to the north | 3 km more, in the world and on the menu's map | Stills |
| Prologue, chapters 1, 4 and 5 | Reworked on 13 December | Stills and film strips, flown by the autopilot |
| Chapter 6 | In the middle of its pass: the wave at Teahupo'o and the canoe's way in beside it are there | Film strips |
| Chapters 2 and 3, the epilogue | Built from 8 to 10 December. Since then only chapter 2's boil of fish, the lens of chapter 3's reveal and that chapter's start were worked on | Old stills, from before the new trees, clouds and water; one of each on the 14th, some twenty seconds in |
| Interface | Built | Stills of 10 December; the options again on the 14th, with keys pressed by a test |
| Sound and music | All synthesised | Measurements. Nobody has listened to any of it |

### The light, three ways

| | What it is | Switch |
|---|---|---|
| The old light | Two near shadow cascades and two held ones, the forest's shade traced over the map past them; a sky share and one bounce of the sun baked for each 30 m of land; light between near things on the screen (`ssgi.rs`) | Both options off |
| Virtual shadow maps | One sharp map of the sun's shadows, of which only the parts in the picture are kept (fork change 38 in `TRADE_WIND.md`). It takes the place of the cascades for the land and the plants | On from the start. V, SHADOWS in the options, `VSM=0` |
| Light from voxels | A map of what stands within 1.5 km, filled from the plants as they stand; each voxel sends 64 rays: how much of the sky it sees and where, and what the sunlit land and trees send it (`voxel_light.rs`, `trade_wind_voxels.wesl`). It takes the place of what is baked | On from the start. G, BOUNCE LIGHT in the options, `VOXELS=0` |

T shows a line that says which are on and how long a frame takes. They can be switched at any moment in
flight. What the options have is kept; what V and G have changed, to compare, is for that flight. `VSM=0` and
`VOXELS=0` force the old light for a run, and a comparison has to say so now.

Milliseconds a frame on an M2 Pro, 900p to 1440p with motion blur, each flight flown twice in each way (the two
within half a millisecond):

| | Old light | Virtual shadows | Voxels | Both |
|---|---|---|---|---|
| Hillside, midday, 60 km/h | 28.7 | 24.9 | 28.9 | 25.6 |
| West coast, 130 km/h | 43.7 | 42.9 | 44.5 | 43.7 |
| Into Moorea's forest, 130 km/h | 32.5 | 30.6 | 33.0 | 31.5 |
| From the sea to the land, 200 km/h | 42.6 | 40.9 | 43.5 | 41.7 |
| Hillside, sunset | 31.4 | 29.3 | 31.6 | 30.1 |
| Standing still, mean of ten views | 40.2 | 39.2 | 40.6 | 39.7 |

Both together cost most right beside a crown (2 to 2.7 ms more than the old light) and save most in a valley (4 at
midday, 6 at sunset). Voxels cost 0.32 ms for each tile whose probes send rays, four in a frame while the camera
gets to new ground, and nothing once it stands still.

Look, measured on the hillside at midday: how dark the darkest 2, 5, 10, 25, 50 and 75 % of the forest are beside its
sunlit leaves. With both the six lie within 6 % of the user's photograph on average, the old light's a third off (its
darkest parts twice as light). Steadiness, on films of the slow flight (`pops.py`, % of the picture a second): midday
2.4 with the old light, 2.8 with both; sunset 0.6 and 0.1.

What is not there: the bird, the canoe and the other ordinary meshes cast their shadows through the
cascades in either case, and get the voxels' light only if their material is the island's. A voxel knows no
rock or trunk, only foliage and the ground. In the story, where an hour goes by in forty seconds, the voxels'
bounce is some twenty seconds behind the sun.

Found on the way, and mended in every mode:

- The ground between the trees was black on slopes 600 to 1,450 m away (small plants go from 600 m on, and it
  was drawn as them only from 950), in sunlit gaps and on walls too steep for shrubs.
- Whenever the world's origin moved, every nine kilometres of flight, the cumulus could stand in another place
  for one frame, and the crowns round the camera in the sun. `ORIGIN_FLIP=45` in a film shows that kind of fault:
  it should count no more pops than the same flight without it.
- The hour chosen for a free flight was set when the flight had begun, and all that follows the sun caught up in
  front of the player. It is set behind the takeoff card now (`free_hour`), and the voxels have their light before the
  card goes. `KEYS` walks through the menu as a player does: such things do not show in a flight a test starts.

### In the middle of it: the evening of 14 December

The user flew with the new light and the nearer camera ("right stick is fixed by the way") and asked for four things (and two more since: 5 and 6).
Then: "dont worry about performance for now, just do the imrprovments". Paused by them twice since; this is where it stands.
The program at the usual place has all of it (the version before, which they had flown, is
`target/release/examples/meshlet_forest_before`). The commits here and in `../bevy_fft` need each other.

1. **On foot: done** (`walk.rs`; "a walking mode starting on papette beach, first person view, so i can check up close the
   map and explore the forest"). Free flight with nobody in the air (`Flight::on_foot`): ON FOOT in the title's
   list, with the hour; Square or F down from a flight and up again. Trunks, boulders and logs stand in the way, deep water is
   swum. Tried: a filmed walk, the menu, taking off with F. Not tried: coming down with F, swimming along, the pad's buttons.
   For it the wood was lit from the inside: light that comes down through the crowns (`voxel_light` in
   `trade_wind_land.wesl`), eyes that open for the shade (`walk::adapt`, `day_grade`), crowns overhead without their dark core
   (`MeshletLodSettings::open_crowns`). What could be better there: the ground under the trees is rather bare.
   Three of the first starts on foot ran at two frames a second for as long as they lasted (530 ms, the GPU's),
   only ever with virtual shadows on; some twenty since at 33 to 43 ms. Not explained.
2. **The water's glitter: done, for them to judge** ("when i fly fast near it, it kinda move, feel like relative to the camera ...
   also the effect is a bit too strong overall"). Found: the sparks stood in rings and sectors round the camera; ripples a hand
   long were drawn sharp while the sea goes by more than a metre a frame; the motion blur had the sea bed's motion, not the
   sea's; and the sun's road had a bright stretch, a dull one and a bright one at fixed distances from the eye. Now: sparks in
   nets that lie on the sea; ripples averaged over what a pixel sees while a frame lasts
   (`WaterSurfaceUniform::passing`), what is lost of them widening the sun's reflection; the blur by the whole picture's
   motion; brightness eased off (`sun_road`), and white, not cream, where the sun is high. Films, 130 km/h towards the sun
   at midday, 8 m up: the sea flickers by 32 % of its brightness where it was 46, and no part of it is burnt out (it was 1 %). Looked
   at from 6, 8, 25 and 40 m, at both hours. `SEA_FRAME`, `SEA_SPARKS`, `SEA_SUN` try other amounts without a build.
3. **Mountains up close: done, for them to judge** ("terrain and texture change a lot wen flying real close to it, and the change
   is visible in real timen ... look sometimes just better from afar than up close"). Found on a film flown level at a wall at 100 km/h
   (`pops2.py` in the scratchpad: the share of the picture that jumps in a frame, followed by the optical flow): at one frame, 29 % of
   it. The fine patch came in by the height of the eye over the ground under it, so flown level over a valley it came in all at once a
   hundred metres from the wall; and the ground's meshes had their own normals only, so slopes, light and rock against plants changed
   at once wherever a level took over (`grid_mesh` packs the next level's normal beside its own now, `ground_normal` goes over from
   one to the other as the points do; the patch comes in by the nearest ground within 210 m). Now: 1 % at the worst, and that the
   tool's own error along a ridge's edge; a ridge and an inland flight at 200 km/h under 1 %. Up close the walls were a net of
   scratches (the fractures' scan at 7.6 m a tile) with straight seams down them (each plane's texture shift went with its rank, not
   the plane: where a wall turned through 45 degrees the picture jumped, `plane_shift`). Now near by they are broken into blocks a
   couple of metres and a few tens of centimetres across, each face lit its own way, with plants in the open joints and on the ledges
   (`rock_blocks`). Judged on stills of two walls from 15 m to 1.4 km, midday. Not looked at: sunset. The two hooked summits seen from
   the lagoon are the fitted skyline (`fit_skyline.py`), as the user's photographs have them; left so.
4. **Trees from some 200 m: done, for them to judge** ("look too blocky ... its subtle"). From some 60 m on, where single leaves are no
   longer told apart, the crowns hang in clumps of 1.6 to 2.5 m, each turned its own way, lit on its side and dark where it meets the
   next (`crown_clumps` in `trade_wind_tree.wesl`); as light in sum as before. A subtle change, as asked; stills of one crown from 60 to
   300 m and of two forest views, and two films (no more jumps than without it).

5. **Waterfalls: done** (the user's capture of 19:52: "look too white, not like a real waterfall"). `falling_water` in
   `tahiti.rs`, `falling`, `beaten` and `spray` in `trade_wind_river.wesl`: three curved sheets that follow the rock, gouts with their
   tails that keep their water and stretch as they fall, real shade and sky on them, foam and puffs of spray at the foot. The
   streams get the light there is as well (they were milk under the trees). `FALLS_LIST=1` lists all 739 with where to stand.
   Judged on stills at midday, four falls. Not looked at: in motion, at sunset, from the air.
6. **Where the sea meets the beach: done** (their capture of 19:43: "weird white artefact ... either remove them or manage to do
   a better result"). Three things drew there, none knowing of the others: the sand its own foam, on a pattern far too coarse
   for somebody standing on it (the orange strings); a flat sheet of surf laid over the sea, which cut through the beach higher
   up than the water (the white slivers); and the sea's waves, whose troughs went under the sand (the brown holes). Now the
   water has a map of the land within 200 m of the eye, made with the fine patch (`shore_map` in `tahiti.rs`,
   `WaterSurfaceExtension::shore_map`): the waves go down as it shoals, small ones come in and run up the sand, with a fringe of
   bubbles, and draw back (`shore.wesl` and `water_edge` in `bevy_fft`); the sand's shader asks the same sums what is wet and
   what shines. Where the swell gets in they break: one such beach on the whole map (`SURF_LIST=1`). The sheet of surf is
   left for such shores from afar. Close to, the finest ripples are drawn too, and what stands by the water is mirrored in it
   drawn out, not in scraps. Looked at on foot, midday and sunset, on black sand and white, and from 12 to 170 m up. `WALK_EDGE=height,pitch`
   stands the walker where the ground is that high. Not there: the walker makes no ripples, and has no feet.

Seen once, in a test: the program ended inside Apple's own upscaler ("ANE inference operation failed", MetalFX).

### 15 December: the Leeward Islands

The user sent OpenTopography's SRTM GL1 for the Leeward Islands ("here are the society islands data, please add them to the
map, and add flying start points for free flight mode on each new islands"; the slope and roughness rasters with it are worked
out from the same heights, which the game does itself), then four satellite pictures of Bora Bora, Taha'a, Raiatea and Huahine
"to help". And, for after: a seaplane to fly instead of the bird, "about fulfilling a fantasy, not a pure fly simulator", that "shall
look like a Grumman G-21 Goose", "ultra details (also cockpit view)".

- **The map** is `assets/trade_wind/society` now (the game takes it first; `MAP=islands` or `MAP=tahiti` the smaller ones):
  the Windward map as it was, edits and all, and the Leeward Islands west and north of it, 10,898 by 5,636 cells, 321 by 173 km,
  written by `docs/trade_wind/add_leeward_islands.py`. SRTM's cells are half a cell off Copernicus': its heights are taken at
  the map's cells' middles (cubic, linear at the coast). The radar's spikes (27), pits (3) and too-sharp cross-sections (46
  cells) are taken out first. Its summits are low, as 30 m cells make them: Otemanu 590 m (727), Pahia 559 (661), Tefatua 979
  (1,017), Ohiri 563 (590); Turi on Huahine 745 (669: a radar streak, drawn back from 784). Otemanu's relief above 350 m is
  stretched until it stands at 660 m, which the game's sharpening takes to about 730 (`OTEMANU=0` leaves it). Bora Bora to Tahiti Iti: 301 km on
  the map, 302 on the globe (the user's own reference: about 303).
- **What it costs:** 8.8 GB for the game where it was 7.5 (the sea's texture went to half floats, or it would have been a
  gigabyte more). Loading as fast as before: the far terrain took 20 s until `fft_ocean()` was read once instead of once a cell
  (now 9.7 s, where the smaller map took 10.8); the calm water's map, the sharpening and the photographed cells' mask use all
  the cores now. Streaming the map's data by tiles would cut the memory; not needed at this size (the user asked).
- **Reefs and motus** (`reef_rim.r32`, `motus.u8`, `reef_flat.u8` beside the map, `Leeward` in `tahiti.rs`): the motus stand
  on the reef and the lagoons are kilometres wide, so the reef made up from the distance to the nearest land would have ringed
  every motu and put the ocean's depths in Bora Bora's lagoon. The reef runs round the high islands from motu to motu (a closing
  of land and motus, `add_leeward_islands.py`), then `docs/trade_wind/leeward_reefs.py` draws it as the user's pictures show it:
  each laid on the map by its land (correlation 0.82 to 0.92), the crest the outermost pale turquoise along 720 rays from the
  island's middle, the flats' share of each cell kept. In the game the flats are a metre or so deep, the lagoon between them
  and the shores 10 to 17 m, shoaling to every beach; the motus are flattened as Tetiaroa's are (sand 1 to 4 m over the sea,
  coconut groves); no passes are made up there. Where a picture's edge cut the ring (north of Bora Bora, Huahine, Taha'a) the
  reef worked out from the motus stays. Not there: the real passes (bridged over by the tracing), Lake Fa'una Nui on Huahine
  (the model has it as low land, made dry ground), Otemanu's sheer walls (it is a steep peak, not the block it is). The
  pictures and what was traced from them stay on this Mac, beside the map (not in the repository).
- **Bora Bora's lagoon, deep and shallow, from a picture** (a Pleiades picture the user sent, half a metre a pixel, CNES
  2014 / Airbus DS): `docs/trade_wind/lagoon_depth.py` lays it on the map by its vegetation (correlation 0.89) and reads
  the depth from the water's green over the white sand (Lyzenga: ln((Gb - Gd)/(G - Gd)) / 0.13 m, Gb and Gd the
  picture's own brightest and darkest lagoon; dark-bottomed patches, coral, taken as shallow), on a grid of 4 m
  (`lagoon_depth.u16`, `.json`): flats under a metre, the basin west of the main island and the channel down its east
  side 20 to 25 m. In the game (`FineDepth`) it is the lagoon's depth there, coral heads on top, still shoaling to the
  beaches; where it comes up to the reef deep (the Teavanui pass) the reef is open. The picture and the depths stay
  on this Mac. The water draws such a lagoon paler than the picture's turquoise (as Tahiti's): the water's colour, not
  the depths.
- **Start spots:** Huahine, Raiatea, Taha'a and Bora Bora at the end of free flight's list, 700 m off the shore that faces Tahiti,
  across their lagoons to the motus (`GAME_SPOT=9` to `12`). Tetiaroa's own spot was missing all along (its middle is in its
  lagoon, more than the 1.5 km of water the ray took for open sea): back. Thirteen spots; the list's rows are smaller to fit.
- Looked at: the menu; each new spot at midday; Bora Bora from the air before and after the traced lagoons, Raiatea and Taha'a,
  Huahine. Not looked at: sunset there, on foot there, the motus close to.


### 15 December, evening: the lagoons' coral, the forest's middle distance

- "the rocks under water look ok up close but kinda bad from far away ... like a repeted ugly asset": the lagoon
  floor's coral heads were the terrain shader's `crowns`, one dome in every 26 m cell, all of a size; seen from a
  few hundred metres up, a grid of dots. Now `coral_heads`: each cell's head its own height (most low, a few tall:
  sand between), size and long axis, in fields and runs (a 230 m and a 75 m pattern) with bare sand between.
  Judged on stills over Taha'a's lagoon from 800 m, before and after.
- "i wish the jungle details drawing distance would be more generous in the 30m - 400m area, less blocky": past
  a hundred metres or so a crown is drawn with its coarser levels (voxel faces where its leaves were), as the 2 px
  error allows. Tried and not kept: 1 px everywhere (13 ms more a frame, 39 to 51, and the middle distance mushier,
  its leaves under a pixel); half the error within 150 m, the whole from 400 m, 7 ms more for a change seen only
  side by side. Then the user: "maybe instead of 200M, lets try 120m". Kept: half the error out to 120 m, the
  whole again by 200 m (`near_error_share` in `crates/bevy_pbr/src/meshlet/cull_shared.wesl`; the allowed error
  never falls with distance, so the cut stays consistent), so a tree at 120 m has the detail one at 60 m had:
  finer leaves, rounder crowns, fewer flat facets. 5 ms more a frame low over the forest (39 to 44 ms in the held
  view over Taha'a, `GAME_HOLD=1 GAME_BLUR=0`), nothing over the sea. The user: "when i in a lagoon and look at
  the beach and trees behind the beach it look good and now it does. but yeah its a shame for the framerate. but i ve
  rad than in game develoment, optimization always come last". Then: "the setting we just change for distance render
  of the tree would impact only trees that are within 300M from the shore, rest of the islands could use the old
  setting to keep framerate decent". So it is a mark now, `MeshletNearDetail` (a flag bit read by the meshlet
  culling), on the trees of each 64 m cell within 300 m of the sea (`SHORE_DETAIL`, 0 for none): inland the held
  view over Taha'a is back to 38.5 ms (44.1 with every tree marked, 38.8 with none); along the shores the trees
  behind the beaches keep the finer detail within 120 m of the eye.

### 15 December, night: birds that come out to meet her

- "did you add the birds comign sometimes to fly near me ?": no, only the story had them (wild terns that join the
  flock when called). Then: "yeah but only when i approach a island from the city, they need to stay around 30
  seconds, and enter and exit the camera gracefully" (read as "from the sea"). `visitors.rs`, free flight only, as
  the bird: once she has been out on the open sea, more than 1.8 km from any land, and comes in towards a coast,
  1.2 km off it, closing on it, below 400 m, two or three of her kind come (the first approach of a flight always,
  one in two after that; `VISITORS=2` every time, `VISITORS=0` never). Each sets out from where the camera does not
  see it, behind her and above, wide on its own side (other ways round if the camera looks there), overtakes in a
  long shallow glide, calls on the way (the story's answering call, now heard in free flight too, and only that),
  and settles a few metres to her side and a little ahead, where the picture has it (a share of the camera's width,
  so it stays in the picture whatever the speed and the lens). Half a minute there, drifting about its place, then
  each in turn banks away outwards and falls behind, and is taken away only once the picture no longer has it (or
  1.5 km off). If she lands, walks or boards the seaplane they leave at once. The story's flock birds: the player's
  model, the story's wing work (`journey_life::rigs`, run in free flight as well). The model is loaded at the start
  and kept, and drawn even out of the picture: in the first film the birds were in their places some seconds before
  they were drawn there (their model loading behind Moorea's trees as they streamed in), which would have been a
  pop. `VISITORS_LOG=1` says what they do, `2` where each is about her four times a second: on the way in they keep
  within 0.3 to 0.6 m of their path, in place within 0.1 to 0.2 m. Not yet judged by the user.

### What remains, in this order

0. **The seaplane: first version in** (asked 15 December, after the Leeward Islands: a Grumman G-21 Goose, "about
   fulfilling a fantasy, not a pure fly simulator", "ultra details (also cockpit view)", "the fly part can be arcade ...
   just need to feel good"). FREE FLIGHT's list ends with FLYING THE BIRD / THE SEAPLANE.
   - The model: `docs/trade_wind/goose.py` builds it in Blender from parametric sections at the G-21A's size (11.7 m,
     14.95 m span): the hull with its chines and step, its windows open; the wing with ailerons; the R-985s' nine finned
     cylinders inside their cowls, exhaust stacks; two-blade propellers, their hubs, and the disc they blur into; floats on
     struts; fin and tailplane with rudder and elevator; wheels in their wells; lights, pitot, mast. Inside: the panel with
     19 instruments (dials, ticks and figures as geometry, needles, the attitude ball, the heading card), switches, two
     control wheels, the throttles, propeller and mixture levers hanging from the ceiling as on the Goose, pedals, seats,
     the cabin's seats. 170,000 faces; `assets/trade_wind/goose/goose.glb` (not in the repository, as the other models).
     Its skin: panel seams and rivet rows as normal maps drawn along the hull's stations and section and the wing's span
     and chord (frames every 52 cm, ribs every 50 cm, the spars' lines, the door, the bow hatch), dirt in the seams and a
     waterline's stain multiplying the paint; cream with a deep blue cheatline, cowl lips, rudder and elevator; the mark
     F-OTWD (made up, French Polynesia's prefix) laid on the rear hull. Repainted after the user's references (a
     red-and-white Goose rendered for a film, and one from a flight simulator: "i want that quality"):
     `docs/trade_wind/goose_textures.py` paints each part's colour, roughness-metal and normal maps along its own
     coordinates (`goose.py` gives every part them, `GOOSE_TEXTURES=folder` for where the maps are): glossy red over
     cream, a deep red pinstripe, the belly bare aluminium; red cowls with polished lips, cowl flaps and the carburettors'
     scoops, red spinners; red floats; the fin red with a cream band; silver wings with red tips, narrow walkways, soot
     behind the exhausts; "Trade Wind" in Brush Script behind the nose; worn back to the metal along seams and edges,
     a waterline's stain; the main wheels out at the skin in their painted wells, hubs and spokes. The bow fuller.
     No clear coat: this engine laid it over the paint like a white veil (the red came out pink).
   - The flight (`seaplane.rs`): the bird's entity carries it (the chase camera follows it farther back); the stick sets a
     bank and the wings level when it is let go, as the bird's; the flap button (Cross, R1, Space) opens the throttles,
     the brake (Circle, L1, Shift) closes them; the barrel rolls' (L2, R2; Q, E), held, are the rudder; the camera button
     (D-pad down, C): the pilot's seat (the right stick turns the head) or behind. It goes where its nose points; below 29 m/s it sinks. Afloat it rides the real waves (`SeaLevel::bed`),
     taxis, comes up onto the step, lifts off past 30 m/s with the stick back; it lands wherever there is water, a hard
     landing throws a splash; onto land or into trees it starts again where the flight began. Its hull draws a wake in the
     water (`Ripples`), spray off its bows on the hump, foam behind the step (`afloat::Spray`). Its engines are heard:
     recorded radials (below), the synthesised `sounds::Engine` (nine firings in two turns, the blades' beat, the two
     engines out of step) when the recordings are not there.
   - Its sounds and its radio (`recordings.rs`, asked 15 December with the repaint: "improve the sounds overall ... the
     mixing is also all over the place", and "a jazzy 1950's instrumental track that could have been in a real plane at
     that time"). Loops cut from public-domain (CC0) field recordings on Freesound by `docs/trade_wind/sound_loops.py`
     (`fetch`, `loops`, `radio`; into `assets/trade_wind/audio`, not in the repository; credits in its `CREDITS.txt`):
     outside, a propeller plane taxiing and a WWII fighter's radial run up; from the seat, a C-47's two radials idling
     and run up, an airliner's takeoff power; each crossfaded over the rpm (equal power), its pitch with it, 9 dB from
     idle to full. Water slapping the hull afloat, rushing past as it runs, higher the faster; a splash where it comes
     down and where it lifts off. The radio: six of Kevin MacLeod's 1950s-style jazz pieces (incompetech.com, CC BY
     4.0: "Night in Venice", "Cool Vibes", "George Street Shuffle", "Sidewalk Shade", "Vivacity", "Long Stroll"),
     shuffled, each credited at the bottom of the screen as it starts ("ON THE RADIO ..."); clean from outside, from the
     cockpit as a 1950s receiver gave the AM band (one channel, 300 Hz to 3 kHz, squeezed, a little hiss); paused with
     the game, at the music's level. The bird's island tune, her call, her wings and her feet on the water are not heard
     in the seaplane; the wind is, quieter.
   - The world, for the bird too: the sea offshore (the Atlantic), surf on a tropical beach, water lapping at the shore,
     a rainforest's morning, a big waterfall, all stereo, in place of the synthesised layers (their levels as before,
     from `journey::world_sound`; the creatures' voices are still synthesised). The bird's wind: stereo now, its level
     set by loudness and no longer clipping in a dive (it reached about -9 dBFS; -38 dB at a glide to -22 at 70 m/s).
   - The mix, by loudness (LUFS, `recordings.rs`'s constants; each loop levelled to -20 by the script, its own level in
     `levels.json`). Measured in the game with `SOUND_TAP=dir` (every source writes what it plays; the sum's short-term
     loudness and peaks worked out from them): the seaplane outside, the engines about -21 at full power and the radio
     about the same, the whole about -16 LUFS, peaks under -4 dBFS; from the cockpit the same within 2 dB; the bird at
     25 m/s, the wind -27, her tune -24 to -29, the world about -32, the whole about -23; at 55 m/s, the wind -17.
   - After the user's flight in it (15 December, evening): "i saw you kept the bird inside the plane ... get rid of
     that": `perched::change` showed her flying model again every frame (it knew nothing of the seaplane), so she rode
     inside the hull; both of hers stay hidden while it flies. Its speeds the G-21's ("Max Speed: 201 mph ... 323
     km/h, Cruise Speed: ~191 mph ... 307 km/h"): the air's drag 0.686 (was 1.05, which held it near 275 km/h level
     at full throttle, faster only diving), so full throttle settles at 323 km/h and nine tenths of it, where a flight
     in the air now begins, at 306 (checked: it holds 85 m/s hands off); no faster than some 400 km/h in a dive.
     "make the seaplane more detailed, also the wheel look like shit. add fine details overall": the main wheels in
     real wells cut in the hull (a dark cup, a lip), each a ribbed tyre with its sidewall bead on a cast wheel of
     fourteen spokes, hub cap, bolts and nut, the brake drum behind, as the user's reference film shows them; the tail
     wheel a tyre in a fork on its castor; the engines' faces grey nose cases and heads on dark finned barrels, two
     pushrod tubes each, the ignition harness's ring and leads, behind a dark cowl lining; the radio's wire from the
     mast to the fin with its insulators and the loop aerial's housing on the roof; fuel caps, NO STEP and FUEL 100
     OCT. stencils on the wing; the landing light in the left wing's leading edge; the oil coolers' scoops; the bow's
     cleat, the towing eye, the cabin door's handle (`build_fine_details`, placed by rays onto the parts). Not yet:
     the cockpit as fine as the outside (its inner skin round the glazing reads as wide flat arches).
   - A leak found on the way: every endless sound was played looped (`PlaybackSettings::LOOP`), and a loop keeps all
     it has played (rodio's `repeat_infinite` buffers its source to start it again): about 10 MB a minute for each of
     six, some 3.5 GB an hour. They are played once now (they never end); the footprint stays flat in a long flight.
   - Looked at: from behind, flying and afloat; the cockpit; a takeoff from Huahine's lagoon and a landing at sea, filmed
     (`SEAPLANE_AUTO=takeoff|land|taxi` flies it for tests, `SEAPLANE_START=water`, `SEAPLANE_VIEW=cockpit`,
     `SEAPLANE_LOG=1`; `FILM_BIRD=1` or films hide it with the bird). Not yet: the sounds listened to by a person,
     the cockpit as finely made as the outside (its inner skin's arches, the windshield's flat panes, the panel's
     colour), the cockpit looked at in motion. Asked by the user while trying it (15 December): can
     the water's waves give the takeoff and landing their drag where the hull meets them? (It rides them and draws its
     wake in them already; slams on each crest, spray off them, drag rising with the sea's state are not there.)
1. **Free flight, after what the user finds in it** with the new light on. Once they are sure of it, what only the
   old light needs can go, or stay as the way for slower machines. (2 to 7 are the story, and wait.)
2. **Chapter 6, the pass.**
   - *Her look back at the canoe beside the breaking wave comes too late.* It is the one image this
     chapter is for. On the autopilot the wave breaks best 30 to 45 seconds into beat 4; the view
     turns back at 83 to 90 seconds, when the canoe is a speck on the horizon. In `the_pass`
     (`journey.rs`) the wave is called with the canoe 60 m in (`abreast > 60.0`) and the look back
     starts at 170 m. Either have the canoe nearer when she gets to the reef, or start from where
     she is as well.
   - The lagoon at sunset and the tree: not looked at yet.
   - Seats on the nest tree's bare branch for the flock (last beat) and for the epilogue's second
     bird. Its tops, in the model's own frame (x about 0): z -4.0, y 5.06; z -2.5, y 5.09; z -1.9,
     y 5.08. The nest is at (0.037, 5.049, -3.27). Place them with `nest_tree` and `nest_yaw`.
3. **Chapter 2.** Its one image is the pile from a kilometre away: a column of white birds over a
   silver patch of sea. Then look again at the company on the way, the frigatebird's chase, the
   dolphins (beat 5) and the pile streaming towards the land.
4. **Chapter 3.** The reveal from the high ridge (a 42 degree lens) with the new trees, clouds and
   water; and its new start from the player's own camera (the canoe now gets under way as she
   leaves the mast, with dolphins at its bows).
5. **Chapter 4.** Its one image is the sail in a lightning flash, far away. The flashes stand at 260,
   620 and 1,150 m, and one sees 420 m in the storm.
6. **The epilogue**, with the new trees, clouds and water: the nest tree from near, the second bird,
   the village's things.
7. **The whole journey again on the autopilot**, from the prologue to the credits. The last complete
   run was on 10 December, before all of the changes since.
8. **The water and what swims in it, to finish.** Never looked at: rings of ripples in calm water from
   near, the bird's skim, the dolphins at the bows from near. Not measured: what the ripples cost
   the GPU. The whale still meets the water the old way; `dolphins.rs` has what it needs. Only
   the dolphins are drawn through the water as swimmers (they write an alpha under 0.75 below the
   surface, `trade_wind_dolphin.wesl`); the whale, the fish and the canoe's hulls could do the same.
9. **Smaller things.** The far sea's grid seen from the ridge; the bird flat in foggy light; how the
   flare, the brake and the hover feel; the captions and aids, checked against what is heard; the
   credits' wording. If there is time: the sounds of a bird colony, rays and turtles in the
   atoll's lagoon, beach rocks and driftwood.
10. **Speed, last** (the user: "final optimization can happen at the end"). The aim is 33 ms a frame on
   an M2 Pro at 720p to 900p, upscaled to 1440p. At 900p most views take 20 to 37 ms. Over it: fast
   flight along the lagoon and the coast (about 50 ms), the summit and the dive through the cloud
   (46 to 61 ms). The new leaves cost a forest view about 3 ms (30 to 33).
    In chapter 5 the sun runs, and each time it has gone a little way all that it lights is worked out
    again on the other threads (`relief.rs`, `canopy_shade.rs`, the bake): for some five seconds in ten
    single frames take 100 to 160 ms. In every mode. It is not for want of a core (`threads.rs`, which
    also has what is to be gained by keeping those threads off the fast ones: 2 ms and more): three textures
    of 117 MB each go over in one frame. The branch `trade-wind-sun-bake` (on this machine only) hands them over a
    few rows at a time and keeps the other hour's for free flight. It compiles and has never been run.

### Only a person can judge

- Every sound and the music.
- How it flies: the swell, the surf chain, the flare, the hover.
- Every button of the gamepad, the near camera's first of all: no test can press one. (Keys can be: `KEYS`)

### Waiting for the user's word

- The seven pods of dolphins in free flight were added before the user had answered. Keep them or take
  them out (`free_pods` in `dolphins.rs`; `DOLPHINS=0` hides them).
- Where the water library's changes go. Its remote belongs to its author, so publishing them takes a
  fork of it under the user's account. Until then nobody else can build the pushed branch.

### The rules the user has set

- Commit, and push this repository's branch to the user's own fork. No pull request unless asked.
  `../bevy_fft`: commit only; its remote is its author's.
- One test run at a time, never in front of the user's windows, and none while the user plays.
  Test runs do not write the player's save.
- No change of detail, shadow or light may be noticed in flight. Judge that on recorded flights
  (`FILM`, then `pops.py`), not on stills.
- Midday is judged against `../targets/target_midday_ridge.jpg`, for its rendering, not its
  composition. The sea of cloud follows *Sky: Children of the Light*.
- The island is pure nature in free flight. MetalFX is the temporal scaler, never the spatial one.
- Recordings stay small. A GPU recording (`xctrace`) leaves gigabytes in `$TMPDIR`
  (`instruments*.ktrace`); on 13 December they filled the disk and a build failed. Record a few
  seconds and delete them at once.
- Say plainly what is not there yet and what was not checked.

### Open in the older lists

Not looked at again since the forest, the clouds and the light were remade on 12 and 13 December, so
some of it may be gone: no jungle to walk through under the trees; moss and few plants on the high
ground within 20 m; a faint grid of white dots on the open sea from 9 km up; a thin bright line
across the mountains at the eye's own height. On hold by the user's word: a path-traced bake for
free flight's two hours. Kept on purpose: `assets/trade_wind/islands_before_north_sea` (427 MB), the
map before its northern sea; delete it once the new one is accepted.

A still with the interface on it: `STILL_IMAGE=1 STILL_UI=1`, with the screen locked as well (14 December;
the day before every such picture had come out black).

## The design was updated on 8 December 2026: what was still to build then

The text of the updated design is in `journey_design_2026-12-08.txt` (from the PDF). It
replaces the flight of the first build (section 4: the first build's sea "asked nothing of the
player") and rebuilds chapters 1 and 2 around surfing. This list is the work against it; tick
what is done *and seen working* (`[~]`: built and run on the autopilot, not yet played by hand).

Notes on what was built (8 December): the swell is 75 m crest to crest at 36 km/h, not the
design's 150 m at 45 km/h (a gliding bird met a crest only every 20 s); `SURF_TEST=height` holds
the bird over the swell and logs each crest; the wind's particles are `trade_wind_wind.wesl`
(20 000, `WIND_PARTICLES`); `JOURNEY_ASK=1` holds the ask button; chapters 0 to 2 have a wind
that blows east along the route (3 to 6 still have the trade wind of the first build); the
score (`sounds::Score`) is wired by `journey::score_state`; `SCORE_DUMP=dir` writes it as WAVs;
the render height is a setting (720, 900, 1080; `RENDER_SWITCH=h` changes it 25 s in).

Phase 1, the gate: flying is fun for ten minutes with nothing to do
- [~] One wind per chapter, blowing toward the chapter's goal; everything reads it (swell,
      sails, spray, streaks, clouds, sound)
- [~] The swell: one wave train, 2 to 3 m, 150 m crest to crest, 45 km/h with the wind, drawn
      in the sea and known to the flight (and to what floats)
- [~] Surfing: within 8 m; down a face adds speed; a crest crossed within 3 m kicks up and
      adds 20 km/h; the chain raises top speed 100 to 160 km/h; broken above 20 m or after 4 s;
      wingtip spray tightens the turn; hitting the water costs speed and the chain
- [~] Above 20 m no free push: a level glide slowly loses speed
- [ ] Speeds: 70 km/h level, 130 fast, 200+ dive, 30 flaring; flare and brake; hover by the canoe
- [~] Camera: 3 m behind, 1 m above; 62 to 90 degrees with speed; skim framing within 8 m;
      6 m back in a dive
- [~] The wind made visible: spray off crests (drops, 10 Dec), streaks in the air, sails (cloth,
      10 Dec), the canopy leaning in the chapter's wind (10 Dec); asking the wind (hold look);
      the gust when off course; taken away in squall and cloud
- [~] Something every few seconds: flying fish ahead of a fast bird (caught by flying through,
      a chime), wild birds joining within 30 m, foam lines and cloud rows with lift (10 Dec),
      lift off the canoe's sails, its bow wave a crest
Phase 2: chapters 1 and 2 rebuilt short (sections 7, 8)
- [~] Prologue and chapter 1 beats (ends at the cloud tower; no gate)
- [~] Chapter 2 beats (gate: three birds joined; the pile streams downwind to Maiao)
Phase 3: chapters 3 to 6 and the epilogue against sections 9 to 13
- [~] 3 (pass rehearsal with a waiting canoe, five then four more birds, camp fires)
- [~] 4 (no prompt, no objective; the call unanswered)   - [~] 5   - [~] 6 (torn sail, sets at the pass)
- [~] Epilogue (look and call only; the valley moves on when looked back at; credits)
Phase 4: interface (section 16) and free flight (section 13)
- [~] Title on live sea; pause arc with chapters to replay; cards 4 s (seen in stills, no key
      pressed yet)   - [~] call ring
- [~] Optional aids: the stamina arc and prompts always on are built; the options for lift
      streaks and answer ticks exist (`GameSettings::aid_lift`, `aid_answers`) and wait for
      what draws them (answers: `Captions::push` with a place draws the tick)
- [~] Accessibility: flap toggle, captions, less field-of-view change, remapping with two
      one-handed layouts are built; `assist_level` and `calm_passes` are options the flight
      and the passes have yet to read
- [~] Photo mode   - [~] free flight after the credits with the six skies, the flock, the signs
Phase 5: music in layers (section 17)
- [~] Surf layer, theme (first, complete, full), call in harmony, flock voices, lift tone,
      drum pulse by the canoe, strings at the reveals, silence (all wired, synthesised; never
      listened to)
Last, a polish pass (asked for on 8 December): every chapter's starting point, every
animation and detail to a high standard. Known: the bird on the mast lies on its belly with no
legs or feet to be seen (a perched pose, standing, feet gripping, is needed on mast, spar,
branch, ledge); the nest tree is crude close to.
Also asked for on 8 December: the sea drawn better still; the clouds drawn better.
The user's two target pictures (8 December, shown in the conversation, not in the repo) set the
bar for the look: chapter 3 from Moorea's high ridge (a deep blue channel, Tahiti across it
green under a white cap of cumulus, a turquoise lagoon inside white lines of surf on the reef,
the canoe small in the bay, the flock below the eye over a green knife ridge) and chapter 5
above the cloud (a white sea of soft, billowed cloud to a dark blue horizon, lit low from one
side with long shadows in its folds, wisps tearing round a dark summit, far peaks standing out,
the bird large in the foreground banking). Reference given for sea and cloud technique: the
Sea of Thieves talk (SIGGRAPH 2018): sea colour blended deep to sub-surface by view, sun and a
wave-peak mask; foam blurred with feedback; clouds as blurred low-resolution opaque shapes
with distorted fluffy edges.
Test runs go through `scratchpad/one.sh` (one instance of the game at a time).
Progress since: chapters 3 to 6 and the epilogue brought to the design ([~]); free flight after
the credits is chapter `journey::FREE` (`GAME_CHAPTER=9`; D-pad left and right change the sky;
`journey::SIGHTS`); the perched bird stands on its feet, held to the hull.
Open in the design itself: the summit (the model topped out at 1,836 m; raised to Orohena's
2,241 m on 10 December, `raise_summit.py`).

## Since the handover: 8 December evening and 9 to 10 December 2026

(History. What remains today is in the section at the top of this file.)

Done on 8 December after the handover (commits 3d5c5c926, e9aa23104): the credits and
`mark_finished`; hold height (`assist_level`), calm reef passes (sets at the pass), lift streaks
(`aid_lift`), answer ticks; the winds of chapters 4 and 5 along their routes; chapter 4 shows no
objective; chapter 6: a call tightens the canoe's line.

Done since (seen in stills, `STILL_IMAGE=2`; nothing played by hand):
- **The sea of cloud** (chapter 5, `trade_wind_weather.wesl` `cloud_sea`) rebuilt against the
  user's chapter 5 picture: piled over Tahiti (crests at `FLOOR_TOP` 1,720 m over the summit,
  700 m lower far out, so Tahiti Iti's and Moorea's peaks stand out; `journey::cloud_floor` is
  the same shape on the CPU and sets what is "in the cloud"); heaps of varied size with
  cauliflower near the eye; a soft volumetric skin, long soft shadows in the folds, mist torn
  round the summits, the floor to the horizon; the eye stops down 0.35 EV above it. The
  above-cloud beat is at 15:12 (low sun, "white and gold"). Cost about 6 ms at 900p (it was 26
  before the integer hashes and the plane-fitted skin). Seen: reads as a sea of cloud with
  summits standing out. Not yet the target: the sky above is paler than the picture's dark
  blue; near puffs can read as dimples with the sun ahead; no wisps visible in the judged view.
- **The water's land shadow** followed the first sun only (the calm map's second channel):
  long mountain shadows from the bench's 4 degree sun lay across the sea at every hour, the
  dark rays in the chapter 3 picture. It is rewritten at each sun rebake now.
- **Chapter 3's picture** (`JOURNEY=3,5 JOURNEY_VIEW=ridge`): the atmosphere's haze over the
  land is capped nearer on clear days (from the sky's visibility: 14 km at 110 km, 5.6 km at
  240 km), so Tahiti is green-grey with its relief, not a blue ghost; the lagoon's channel is
  10 m deep with soft walls (turquoise lagoon, blue-teal channel, not navy bands); Tahiti's
  **cap of cloud** sits on the mountains (`cap_density`: over land above 950 m, heaped over the
  mountain's mass; a coarse height map of the land is bound to the weather's shader,
  `Dem::coarse_heights`) and its box now reaches down to it (the box's floor at 1,400 m cut the
  island off flat at the eye's level from Moorea). The view places the canoe in the lagoon below
  and the flock (both out of the chase camera's frame in the still). Seen: matches the picture's
  description but for the canoe and flock in frame; the cap's texture streaks vertically.
- `JOURNEY_VIEW` now holds its moment (no beat runs on, no reveal takes the camera).
- **Winds along every chapter's way**: chapter 3 from the bay to the high ridge (Rotui's
  windward face moved with it; autopilot: +0.8 m/s on Rotui, +2.2 at the ridge); chapter 6 down
  the long ridge to Tahiti Iti (a little across it from the north) and then west to the pass.
- **Chapter 2's row of cloud with lift under it** (`Sky::row`, `CloudMaterial::row`): small
  cumulus along the line from the canoe to the bird pile, thermals of 1.9 m/s every 550 m under
  it (autopilot: +1.2 to +1.9 along it).
- **Chapter 1's line of foam** when the wind is asked (`Sky::foam`, bevy_fft `foam_line`): a
  windrow running downwind to where the tower is revealed. Seen from 45 m up.
- **The canoe's sails as cloth** (`SailCloth`, `trade_wind_sail.wesl`): the cloth moved in the
  vertex shader by wind and gusts, filling, rippling, flogging when slack. Seen still only.
- bevy_fft (committed since, 0b52e3e): `foam_line`; whitecaps past a few metres drawn from
  the foam pattern at 9 and 81 times the scale instead of the mean coverage (soft blobs). The
  white patches in the chapter 1 still from 45 m are probably cumulus reflected in the sea.
- **The summit at its real 2,241 m** (`docs/trade_wind/raise_summit.py`: the model's summit
  massif above 800 m stretched about its top, fully within 2.5 km, easing out by 7 km; the same
  done to `height_orig.r32` so the authored cells stay only Tahiti Iti's; the originals are kept
  as `*_before_summit.r32`). The model was some 600 m low over the whole massif (Aorai 1,464
  for 2,066). The Orohena sight moved onto the model's summit.
- **Lift read from real things** (unaided): mist drawn up the slopes where the air rises over
  them, and up the falls' amphitheatre (`trade_wind_wind.wesl`, the lift particles' second
  form; `MIST=0` to compare: it costs nothing measurable). Seen on Rotui's windward face.
- **Camp fires** (chapter 3's dusk): flames drawn from noise on quads turned to the eye
  (`FireMaterial`, `trade_wind_fire.wesl`), sparks, charred wood; placed on dry sand clear of
  the stream (one burned in its water).
- **River mouths**: every river ended in a square of river water lying on the sea (the ribbon
  ran on under the sea to the model's coast); they now narrow to nothing on the beach.
- **Chapters' first frames**: a perched bird's camera rises behind it (or turns to the open
  side) and stays above the grass; ferns and stones are kept off the journey's ground perches
  (`props::KEEP_CLEAR`; the summit's perch was inside a fern); the eye opens up to 1.6 EV at a
  low sun (dawn on the ledge was black); chapter 5 dawns at 6:54. The wind's streaks no longer
  shine like rain at night.
- **The ledge of chapters 4 and 5**: the model has no sea cliff on the west coast (a plain:
  the best drop near the Punaruu's mouth is 15 m over 60 m), and the steepest ground there was a
  forested knob, black at dawn. It is now a low rock at the water's edge, 4 m up on the black
  sand, clear of rivers (`tahiti::BARE` keeps forest and grass off it and must move with it),
  the bird standing on it facing the open sea: "a grey, dripping dawn on an empty shore". Seen
  from the side. Not yet right: the chase camera's first frame there looks down on the bird from
  above (the camera rises over a perched bird when the ground behind is in the way, and looks
  down by as much; on this beach it rose too far), the sea out of frame; and chapter 4's "a
  black cliff" is a beach.
- **Forest birds** dark and small (the noddy's model), not white specks. **The crew at work**:
  the paddler strokes, the sail's handler hauls, the man at the mast shifts his weight (whole
  bodies about their seats: the model has no limbs to move but the navigator's arm).
- **The swell's spray** back on (`WIND_SPRAY`, default 1) as small glinting drops in bursts off
  the higher crests near the eye. Seen: subtle, no longer cloud on the water.
- **Cumulus** 880 m deep on fair days (`CLOUD_DEPTH`), crisper outlines, greyer bases. Still soft
  cotton, grainy in their shade: the Sea of Thieves finish (a blurred low-resolution cloud
  buffer composited with a distortion map) is still the next step for them.
- Checked on the autopilot: chapter 2 chains through every beat into chapter 3, and its
  frigatebird beat ends by a theft or a shake, not its 80 s limit.
- **The interface, seen in window captures** (the screen was unlocked: `STILL_IMAGE=0`): the
  picture now fills the window whatever its shape (`metalfx::fit_window`: on a 16:10 screen the
  16:9 image sat between black bars and the captions fell in the lower one); the title opens on
  live sea, the low sun's path on the water and Moorea's teeth (it looked at a wall of forest),
  with a faint shade behind its list; the pause's arc and list stand high, clear of the bird;
  the chapter's card has a faint shade in its corner (it stood in the sun's path on the sea).
  Options, buttons and keys, chapters, the aids (stamina arc, ticks, captions) seen and right.
  The photo mode now says how to take a picture and leave (four seconds, never in a picture);
  the credits and the title have a faint band of shade behind them. Still not exercised by
  hand: every key and button path.
- **The whole journey chains** after all of this, on the autopilot at four times speed
  (`JOURNEY=0 JOURNEY_AUTO=1 JOURNEY_JUMP=1 JOURNEY_SPEED=4`): prologue, chapters 1 to 6 and the
  epilogue to its last beat, about eleven minutes, no error.
- **The flight against the design's numbers** (read from `fly`, the surf run on `SURF_TEST`):
  level glide 70 km/h low or in lift, easing toward 52 above 20 m with nothing under the wings;
  a tucked dive 140 to 220 km/h; each clean crest kicks and the chain lifts the top speed from
  100 to 160 km/h; stamina 4 a second flapping, 1 gliding, 3 in lift or a chain, 10 perched, 40
  a fish. One was wrong and is fixed: flapping climbed 1.6 m/s net (the glide's sink paid on
  top), not the design's 3 (75 m a bar of stamina). The wind's streaks in the air are fainter
  unasked (they read as scratches on the lens).
- **The mountains by height, steepness and exposure** (the user's ask: no full-grown trees on
  the tops, rock and cliffs where they belong, the real Tahiti look). In `tahiti.rs`:
  `stature_at` (the forest's height by zone height: full below 380 m, about three quarters at
  800, a third at 1,250, a few metres of dwarf cloud forest near the tree line, none above
  it), `Dem::zone_height` (the height plus up to 260 m on exposed crests, less in hollows,
  ragged), `TREE_LINE` 1,800 m, `Dem::summit` (the share above it), `Dem::canopy_height`
  (cover times stature times 24 m: the drawn canopy, the shadow bake and the bird's collision
  all use it). No trees on the sheerest faces: from 66 degrees in the lowlands, 52 high up.
  The streamed trees shrink with stature; above the tree line the saplings stand as knee- to
  head-high thickets near the eye; summit boulders fewer and none on steep faces. The terrain
  shader has the same `stature` (a full canopy up high is a lower one), smaller and mossier
  crowns in the cloud forest, a carpet above the trees (dark shrub, uluhe fern in sweeps,
  olive sedge on the highest tops, small crowns and their gaps), basalt outcrops by
  steepness and height, and on the high faces the lava layers bare from 45 degrees (their
  seams only on bare rock: over ferns they drew a net). The relief: knife-edge crests (ground
  above its surroundings raised up to 35 m), ravines fluting the slopes above 650 m (360 and
  130 m apart, up to 85 and 24 m), saw-toothed crags on the summits, cut in only on the
  highest so they keep their height (the model's radar holes at the summits were filled as
  smooth domes). The chapter 5 summit is found on the model first (`peak_near`), so a made-up
  tooth on Aorai cannot take it. On the summits' cones the lava layers are broken off (level
  all round, benches and seams ringed each cone like a beehive) and the rock is rough at a few
  metres. Seen: Orohena and Aorai from 60 m to 2.5 km, the sea of cloud's view, Moorea's
  Tohivea and the chapter 3 ridge, the tallest falls (their walls keep their forest). Frame
  times: unchanged where measured against the code before (the sea of cloud's view measured
  41 ms with that code too on 10 December evening, against 33 earlier the same day: the
  machine's state, not the change; recheck the budget there on a fresh boot).
- **Palms with their roots in the sea**: the drawn shoreline wanders some 20 m about the
  model's, so a palm 12 m inland by the model could stand in the water. Every trunk now needs
  the drawn ground 1.2 m up at its foot (0.8 for other trees) and most of that 1.5 m around
  (`dry_foot`). Seen on four beaches (Teahupo'o, Punaauia, Tautira, Moorea).
- **The lagoon's floor from the air** (the user: "a tiled look from above", in the shallows):
  a grid of squares 2 m apart over the whole lagoon. The sand photograph is 15 % lighter at
  one corner than the other, and every 2 m tile showed through the clear water. The shader
  now keeps only what in the photograph is finer than about 15 cm (`sand_tone`: over its own
  mip around it), which mends the beaches seen from the air too. And the whole sea floor was
  that one beach sand: the island's coral heads, reef flat and fringing reef (`Dem::sea_floor`)
  were painted over. The floor's sand share now goes to the shader as the beach's does, the
  coral keeps its colour (not the canopy's 32 m texture the material lays over all ground),
  and the sand under water has drifts tens of metres across, olive weed patches and rubble
  in clusters. Seen from 45 m over Punaauia's lagoon and on its beach.

- **The mountains against the user's photographs** (Mouaputa's crest from a couple of hundred
  metres: a dense mat of shrubs, ferns and yellow-green rosettes over grey lichened rock;
  Tohivea and Mouaroa from the valley: walls of rock hundreds of metres high under a crown of
  scrub, forest at their feet). What was done, for every island at once (it all reads the
  elevation model):
  - *Crests to edges* (`Dem::arete`): the ground under each crest lowered by its depth below
    the crest, worked out from the model's slope and curvature across it (a parabola's), to
    nothing at the crest and 200 m below; rounded by the crest's own curvature over a mesh
    spacing and a half (sharper, every vertex on a crest was a tooth: a comb far off, a saw
    near). From 200 m up. The lava steps (`strata`) and the crest knobs are kept off crests.
  - *Walls* (`raise_walls`, at load, `WALLS=0` off): where the ground stands 280 m and more
    above the low ground within a kilometre, each point's height between that low ground and
    the top within 450 m is remapped: the rise pressed into a wall (a steep sigmoid at 62 % of
    the way up), the lower slopes gentler, the crown keeping the model's shape. Valley floors
    and summits keep their heights; the rivers, forest and cliffs are found on it. The
    sideways fluting of the sheerest faces (`flutes`) is now on (`FLUTES=0` off).
  - *Scrub where the photographs have it*: no tall forest on narrow crests from 500 m
    (`forest_cover`'s `exposed`), as on Mouaputa; `Dem::scrub` says where the open scrub is
    (high, no canopy) and the props strew ferns and mossy rocks on all of it (they were on the
    summits above 1,650 m only). Rocks are sunk by the drawn slope (they stood out of the
    sharpened walls like shelves) and kept off it past 50 degrees.
  - *Photographed textures* (`docs/trade_wind/mountain_textures.py` makes them from
    ambientCG's Moss002 and Rock012 and Poly Haven's mossy_rock, CC0; two texture arrays,
    bindings 127 to 129): read biplanar (Quilez: the two planes a surface faces most, with
    explicit gradients) so walls are textured as slopes are. The moss's height map is a mass
    of cushions; read 12, 40 and 130 m a tile it is the tufts, shrubs and thickets, and it is
    their light and shade that draws the scrub from afar (`plant_cover`); the colour is the
    island's palette, nudged by the photograph's own blotches. Rock at two sizes, lichen on it
    high up (`rock_cover`); plants and rock meet by their heights (`height_blend`). The walls'
    green is now most of them, bare rock in runs down the sheerest (it was bare from 45
    degrees above 1,500 m: grey-mauve sugar loaves).
  - *The thickets as relief near the eye*: the fine patch (1 m, 320 m round the camera) takes
    the same 130 m read of the moss's height map (`Dem::thickets`, loaded from the PNG), so
    near crests are lumpy with what the shader shades.
  How it holds by distance (the user asked for the plan): up to 150 m, the fine patch's
  thickets, props (ferns, mossy rocks; meshlets, to 300 m) and the 12 m read (tufts, leaves'
  speckle, rock grain and lichen); 150 m to 2 km, mesh levels 0 and 1 (7.5 and 15 m), the
  40 and 130 m reads (shrubs, thickets), crests rounded to the spacing; past 2 km the textures'
  mipmaps give their mean, so nothing shimmers, and the shapes (crests, walls) are in the
  geometry at every level. The forest's own chain is unchanged: meshlet trees near, the voxel
  canopy (HLOD) of cells further, the canopy drawn as the terrain's bumps beyond; where forest
  gives way to scrub the shader's weight is the canopy's height, the same at every level, so
  the tree line does not move with distance. Seen: Orohena's and Aorai's summits from 14 m
  to 6 km, Tohivea from the Opunohu side, the chapter 3 and 5 views. Frame times: up to
  +2 to 3 ms in views full of high ground (23 to 24 ms at 720p where 20 to 21 before).
  Not yet: within 20 m the plants are moss and a few thin fern props (a real shrub and
  rosette kit is wanted: none of the CC0 libraries searched has one; Blender could make
  them); Tohivea's crown is blunter than the photograph's; a thin bright line crosses the
  mountains at the eye's own height (the cloud layer, not the terrain).
- **The map 2 km larger to the north** (`docs/trade_wind/pad_map.py`: 66 rows of sea added
  to every heightfield of `assets/trade_wind/islands`, `lat0` and `z0` moved with them, so
  the world's coordinates do not change; the originals kept in
  `assets/trade_wind/islands_before_north_sea`).
- **Another 3 km to the north** (13 December, `pad_map.py ... 3000`: 98 rows), and on the menu's map,
  which is cut round the land and had stayed as it was.
- **Tetiaroa an atoll** (`Atoll`, `atoll_depth`, `Dem::reef_offset`): it was its motus, each
  in its own belt of shallows, round deep ocean. Its reef is now a ring (the outline round
  its motus, rounded, wandering), a reef flat under a metre of water between the motus, the
  crest 120 m outside them with the fore reef beyond, and inside a shallow lagoon (pale sand
  4 to 8 m down, coral heads coming up near the surface). Every test of "in a lagoon" goes
  through `reef_offset` (the calm map, the sea texture's reef channel, the swell's damping,
  the surf's sound). Free flight's spots gain "Tetiaroa, the atoll" (`GAME_SPOT=8`): low over
  its lagoon, looking south over the motus to Moorea and Tahiti.
- **The reef flat**: behind every crest a band of 150 m, whole at first, then breaking into
  pieces of reef and rock with sand between (the user's request with the Punaauia photograph;
  the floor's colour and sand share only: the surf is still the overlay's).

- **The user's free flight in daylight, and "black to green" grass** (10 December, after the
  above): an autopilot test run to the credits had written the player's own save
  (`assets/trade_wind/cache/journey.save`, "finished"), so the title's free flight became the
  journey's, in its 10 o'clock sky with cumulus based at 900 m over the forest. Test runs
  (`JOURNEY`, `JOURNEY_AUTO`, `SCREENSHOT`, `STILL_IMAGE`, `GAME_CHAPTER`) no longer write it;
  the save was put back to `0 0 0`. And the journey rebaked the island's lighting for its sun
  only in chapters 2 to 6: in free flight after the credits the ground kept the bench
  sunset's long mountain shadows under a high sun, dark, while the grass (a plain material,
  lit by the sun alone) stood bright green against it. Now every chapter rebakes, and the
  grass is drawn in the trees' material, through the bake (and kept off walls and the crests'
  scrub). The daylight skies of free flight have fewer clouds, based higher.
- **Free flight's hour** (the user: sunset or midday, each with its own light and bake): the
  free-flight menu has "TIME OF DAY" (sunset, the bench's own sun, or midday, 12:30 by the
  journey's clock; `FREE_TIME=midday` for a test). `journey::free_hour` puts the sun there,
  with the sky's light and the clouds after it; `SunBake` keeps the bake it replaces as a
  spare and swaps it back at once when that sun is wanted again (each bake some 3 s on a
  worker thread). Free flight after the credits opens on its sunset or midday sky by the same
  choice.
- **The shore's little waves only near**: the overlay's shore break and the swash on the
  sand fade out from 250 to 650 m (from afar they were a white rim round every beach).
- **The vegetation 30 % further** (the user): real trees to 7.8 km (`TREE_RADIUS`, 6 before;
  the terrain's drawn canopy takes over past them, `canopy_fade`), grass to 91 m
  (`GRASS_RADIUS`, 70), the props' tiers to 1,040, 390 and 182 m (800, 300, 140). Cost, measured
  back to back on the same free-flight view: 39.2 ms against 38.8 with the old reaches and 38.4
  without props, so half a millisecond to a millisecond and a half. The same view measured
  31.7 ms twenty minutes earlier: the machine had slowed after a long run of tests, so the
  budget wants checking on a rested machine.

- **The mountains from afar, against the user's photograph of Teahupo'o** (sharp pyramids on
  knife ridges, every slope fluted from crest to floor by branching gullies, crests pale and
  gullies dark, a vivid green): the walls (`raise_walls`) are off by default (`WALLS=1`):
  mesas with flat pale walls, "horrendous". The slopes are carved by an erosion filter
  (`Dem::erosion`, `gully_gradient`: gullies 420, 210, 105, 52 and 26 m apart, each running
  down the slope as the larger have shaped it, so the smaller branch into the larger), which
  replaces the parallel gullies and ravines; the vertex colour is lightened on crests and
  darkened in gullies by the ground's curvature, at every level. The trees' models stand
  within 900 m only (`TREE_RADIUS`; thinned and broadened past 800 m they drew the hills as
  rubble) and the terrain's canopy carries the forest beyond, rising over their last 350 m;
  the walls' plants as dark as the forest; the drawn forest a brighter green.
  Not yet: the band of real trees near the eye is lighter and more broken than the drawn
  canopy beyond; the finest gullies read a little as scales; the trees are temperate models
  (Japanese medlar, beech, maple, aspen saplings) where a Tahitian forest wants mape with
  buttress roots, breadfruit, purau, banyans, tree ferns, pandanus, bamboo, bananas; and up
  close there is no jungle to walk through (one layer of trees, a few fern and broadleaf
  props), which is what the user asked next.

- **The Tahitian tree kit, first step**: the canopy is now four broad tropical trees (Poly
  Haven's CC0 island trees 01 to 03 and its jacaranda, whose fern-like leaves stand for the
  valleys' rain trees), the understory its small tree (planted 7 to 13 m) instead of beech,
  maple and aspen saplings (`docs/trade_wind/island_tree.py`, now taking either naming of a
  trunk's and branches' maps). Still broadleaf woodland, not jungle: the species that make a
  Tahitian forest read as one (tree ferns, bananas, pandanus, banyans, mape with buttress
  roots) are in no CC0 library searched (Poly Haven, ambientCG) and are to be built in Blender.
  Cost, measured: a view 35 m over the west coast's forest at 720p takes 63 ms with the new
  trees, 56 with the two old ones, 45 with almost no trees (`TREE_RADIUS=50`), the same with
  or without grass and props; a reference view (the lagoon from 45 m) 22 ms as in the
  morning. So low views over the forest are far over the 33 ms budget, the new trees adding
  some 7 ms; whether the 45 ms without trees is new is not known (no earlier measure of such
  a view). To profile.

- **Why low views over the forest cost 60 ms, and the HLOD on the island** (10 December,
  measured on a view 35 m over the west coast's forest, 720p, one change at a time, noise
  about 3 ms): full 62 ms; shadows off 48.6 (and 33.4 with almost no trees: the shadows cost
  some 12 ms whatever casts them, CASCADES=1, CASCADE_EVERY=6, SHADOW_DIST=150 change nothing,
  SHADOW_MAP=512 saves 4: the cost is the shading's sampling, or the meshlet shadow views'
  fixed passes); the trees within 250 m 14 ms, those from 250 to 900 m 3; leaves, bloom,
  shafts, grass, props, clouds, the atmosphere, the upscale, TAA against SMAA: a millisecond
  or two each at most. With no trees and no shadows the view still takes 33 ms (the lagoon
  from 45 m: 22): the terrain under the forest (the canopy's crowns in the shader, the
  under-canopy, the meshlet terrain) is the base cost. To be profiled further (Metal gives no
  GPU timestamps: `GPU_TIMES` shows only CPU passes).
  The bench's voxel HLOD now serves the island (`hlod_from`, `HLOD_FROM`, 450 m;
  `plant_proxy`, `Planted::Proxy`, `PROXY_BAND`): past 450 m a cell of trees is one voxel
  canopy (surface nets over the crowns of the very trees the cell would plant, its
  neighbours' too so canopies meet; vertex colours, the canopy texture, the trees' material
  with the bake; no shadows), the trees' models only nearer; the real trees' reach
  (`TREE_RADIUS`) 2.2 km, the terrain's canopy past it. Teahupo'o's view from the lagoon
  (154 m up): 19.5 ms, all canopy, meeting the terrain's at 2.2 km without a seam. Not
  pristine yet: where trees hand over to canopies the line shows a little, and the canopies'
  lumps stand in rows (the planting's grid). The low forest view is unchanged (its cost is
  near). Next: the near cost (the trees within 250 m, the shadows, the terrain under the
  canopy), the kit of 5 species of 3 variants each (asked by the user), then the handover.

- **The forest view's frame, from the GPU itself** (Instruments' Metal System Trace, which
  Metal's missing timestamps do not hide: `xcrun xctrace record --template 'Metal System
  Trace' --launch -- /usr/bin/env VARS... ./target/release/examples/meshlet_forest`, then
  `xctrace export --xpath '...table[@schema="metal-gpu-intervals"]'` and the parser kept as
  `docs/trade_wind/gpu_intervals.py`, summing each pass's GPU time by its label; the export is 150 MB
  and the trace 500: delete them, the disk had 2 GB left). On the view 35 m over the forest
  (62 ms): the meshlets' rasterisation is the frame. `raster_hardware_first` 556 ms of GPU
  time a second in its vertex stage and 114 in its fragment stage, `raster_software_first`
  413 (compute), against 81 for the material pass, 23 the volumetric light, 19 the water's
  foam, 17 the atmosphere, 11 the SSGI, 4 the TAA. Without trees and shadows (32 ms) still
  367 ms a second in the hardware raster's vertex stage, then 96 + 63 the main opaque pass,
  90 the material pass, 83 the software raster: some 12 ms a frame of vertex work with no
  tree drawn, the terrain's clusters (`TERRAIN=clusters`), the props or the grass of the
  clearings (to be traced with each off). The cluster error is 3 px on the island
  (`PIXEL_ERROR`): 1 px costs 154 ms, 2 px 94, 4 px no less than 3, so what is drawn is
  at its coarsest level already: the trees' leaves, cut into geometry (1.4 to 2.4 million
  leaf triangles a model), simplify no further. The ways down: leaves simplified for good
  (each model's coarse voxel levels taken sooner, or fewer, larger leaves in the models), the
  shadow views' casters cut to the near trees, and the base's 12 ms found.

**The yardstick for midday** (the user, 12 December): `../targets/target_midday_ridge.jpg`, a
photograph of the chapter 3 view. After any change to midday's light, forest, water, clouds or
grade, take the same view (`GAME=1 JOURNEY=3,5 JOURNEY_VIEW=ridge`), compare them region by region
and say why ours is not as good: tuning, a missing feature, or something a trick can fake.

The user on that photograph, the same day: it is not its composition that matters but its
**rendering**: look and fidelity, "as detailed as it looks on that photo"; the sea is fine;
mountains, detail, vegetation, sky and clouds do not match; use any advanced technique, and if Bevy
has none, develop it.

What was found against it (12 December), each a fault or a missing thing, not taste:
- The sky was twice too bright and washed out at every hour: the window's pale blue clear colour
  shone through the atmosphere at a fixed brightness. Black now; the sky measures (132, 177, 233)
  high up where the photograph has (135, 181, 222).
- Physical air laid a pale blue curtain over everything from the first kilometre; it now begins
  gradually (`AtmosphereSettings::aerial_view_onset`, `AERIAL_ONSET`, 4 km; the fair-weather veil
  likewise).
- The island's tone curve (TonyMcMapface) is soft: by day a photograph's curve goes before it
  (`day_grade`: contrast in stops about middle grey; `DAY_CONTRAST`, `DAY_EXPOSURE`,
  `DAY_SATURATION`), by the sun's height and strength; at a low sun the eye opens
  (`LOW_SUN_EXPOSURE`). Bevy's grade has two faults met on the way: between shadows and midtones it
  blended in the highlights' settings (fixed), and `gamma` is the inverse of what its
  documentation says.
- Tahiti's cap of cloud wrapped the island from 950 m up; it now stands on the summit, made of the
  cumulus' own billows (`cap_density`), at no cost.
- Free flight's midday is at 14:00 (39 degrees of sun, light and shade), not half past noon.

**Where the work stands (user, 12 December 2026): free flight and the island's own look come
first, judged against `targets/target_midday_ridge.jpg` for rendering and fidelity (not for
composition), "as beautiful as possible, down to micro details". The chapters wait.**

### The sea of cloud (chapter 5), to be redone after *Sky: Children of the Light*

The user, 12 December: ours is bad; "check how Sky: Children of the Light did the cloud
rendering". What could be found out, and what could not:

- **Not published.** No talk, paper or frame breakdown of Sky's clouds turned up (searched GDC,
  SIGGRAPH and CEDEC listings, interviews, forums and a fan database, in English and Japanese).
  The studio's one statement: "we render our clouds in a way nobody else does" (Jenova Chen,
  MCV/DEVELOP, 6 October 2020, <https://mcvuk.com/business-news/pennies-from-heaven-thatgamecompanys-jenova-chen-on-monetisation-in-sky-children-of-the-light/>),
  in their own engine, on phones. People on forums guess at ray marching or at meshes with soft
  edges; nobody from the studio confirms either. So do not quote a technique as theirs.
- **What their pictures show** (App Store screenshots, "Dawn Temple" above all), next to ours:

  | Theirs | Ours today |
  |---|---|
  | Banks with a plan: slopes, canyons and walls round the temple, leading the eye | One plain of domes to the horizon |
  | Folds that run *down* a bank like drapery, each crest crumbling into fine billows | Smooth balloons meeting in hard creases |
  | Crests brighter than the body: light leaks through where the cloud is thin | Light only by which way the surface faces |
  | Shade is coloured (lilac to blue) and close in value to the light; nothing is grey | Grey-white shade |
  | Every bank further off is bluer and softer: haze *between* banks | One haze by distance |
  | Meets the rock softly, sinks round it | A cut line, with dark patches hanging on cliffs |
  | A wall of cloud with the sun behind it glows through | Nothing lit from behind |

- **How to build it here** (ours, not theirs): the same volumetric renderer as free flight's
  cumulus (see "The sky" below), given another density field: a sculpted height of banks (round
  the summits, with canyons where the flight goes), billow noise carried down its slopes, eroded
  only near the surface; the sun's depth through it from the light volume (so crests glow and
  walls light from behind); sky-coloured multiple scattering in the shade; density faded over the
  last 40 m before the ground; the bird's wake cut into it. No second renderer for it.

What remains, most important first (as of 10 December 2026, evening, when the user paused the
work; items 1 to 3 brought up to date on 12 December; nothing here has been played by hand, and the user judges the look against photographs:
"it has to look as a photo, from afar as from up close"; build it good up close first, and
carry that out to the distance):

1. **The forest's frame time: done on 12 December** (budget: 720p under about 33 ms on an M2
   Pro). Medians and means, one machine, one run after another:

   | View | 11 December | 12 December |
   |---|---|---|
   | 35 m over the west coast's forest (`VIEW_X=-20500 VIEW_Z=-19000 VIEW_HEIGHT=35 VIEW_YAW=110 FLY_PITCH=-12 SUN_PITCH=50 SUN_YAW=200`) | 62.6 | 30.6 |
   | Standing under its trees (`VIEW_HEIGHT=1.8 FLY_PITCH=4`) | 56.7 | 30.3 |
   | Above the sea of cloud (`JOURNEY=5,5 JOURNEY_VIEW=above`) | 33.7 | 31.6 |
   | The ridge (`JOURNEY=3,5 JOURNEY_VIEW=ridge`), open sea (`JOURNEY=1`) | 24.8, 19.1 | 25.0, 19.1 |
   | Free flight at midday: the Papenoo, Teahupo'o, Moorea | not measured | 26.3, 20.9, 23.9 |

   What it was (all of it the meshlets' rasterisation: about 23 ms of everything else, then
   43 ms for every million clusters; `MESHLET_COUNTS=1` logs each view's clusters):
   - *Too many trees.* Canopy trees stood 8 m apart with crowns 24 m across: seven crowns over
     every point, 587,000 clusters in the main view (48 triangles a pixel). They now stand 16 m
     apart on their own staggered grid (`CANOPY_PER_SIDE`, 4 a cell's side), about two crowns
     deep as a real closed canopy, with the small tree as an understory between them
     (`UNDERSTORY`, 0.3 of the fine grid's points); palms are where they were. 22 ms, and the
     crowns can be told apart.
   - *Leaves through the hardware rasteriser*: their clusters are large boxes of tiny
     triangles, and it runs 384 vertices a cluster. All two-sided clusters now go to software
     (`MESHLET_SOFTWARE_LEAF_PX`, 4096; the rest still at 128 px, `MESHLET_SOFTWARE_PX`). 8 ms.
   - *Shadow views' near plane* was worked out wrongly (`near_plane_w` in `cull_shared.wesl`
     says how; upstream has it too): for some suns and places nothing was culled by occlusion
     in them and every caster went to hardware. 2.5 ms here.
   - Found on the way: a pass with no software clusters used up as many slots as the pass
     before it (`remap_1d_to_2d_dispatch.wesl`; upstream too), and the hardware path drew the
     back faces of bark, which the software one leaves out (pale specks near the eye).
   Two notes above are wrong: the "12 ms with no tree drawn" were trees (`TREE_RADIUS=50` still
   plants the cells within 50 m; with none the view takes 15 ms), and `PIXEL_ERROR` 4 does cost
   less than 3 (6 px: 35.6 ms where 3 took 53.8), but past 3 px the crowns break into shards.
   Each `xctrace` recording leaves a 4 to 5 GB `instruments*.ktrace` in `$TMPDIR` beside its
   trace: delete both, or attach to the running game for a few seconds (`--attach`, 100 MB).
   With it: the lower canopy between the trees is in their shade (`UNDER_LIGHT`; sunlit domes
   showed through the gaps), and leaves inside a crown no longer mirror the open sky (the
   crowns' shade was blue-grey). Free flight at midday no longer begins with a black island:
   midday's lighting is baked while the title is up (`SunBake::ahead`).
2. **The forest near to far: one forest now (12 December), to be judged by the user.**
   Every tree to `TREE_RADIUS` (2.2 km) is the tree itself, its own coarse levels being voxels of
   its own leaves; the terrain's canopy past that, regraded to the trees' colour
   (`FOREST_GRADE`). The voxel canopies (HLOD) are off (`HLOD_FROM=450` brings them back): they
   drew a hard line at 450 m, leafy crowns on one side and smooth dark lumps in rows on the
   other, and real trees cost 1 ms more. Past 700 m only their leaves are drawn (`LEAVES_ONLY`;
   the bark comes and goes, the leaves stay). Past the shadow maps a crown shades itself (the
   sun's way through its ellipsoid, `crown_sun` in `trade_wind_tree.wesl`), its top clear of its
   neighbours' shade; leaves seen in bulk are matte (their gathered glints were a grey film).
   Still to do: the hand-over at 2.2 km still shows on a low sun or from high up (the terrain's
   canopy is smoother than trees); no wind on the far canopy.
3. **The tree kit: five species, three variants each: made (12 December).**
   `docs/trade_wind/tree_kit.py` makes `assets/trade_wind/kit` (15 trees, not in git) from the
   converted Poly Haven trees in a minute: 8 triangles a leaf for 24 to 64, leaves half as large
   again (a crown covers 55 to 79 % of its ground from above, where 33 to 57), twigs of two or
   three rings, B and C mirrored, twisted, leaning, pruned; leaf atlases graded to a real leaf's
   reflectance. A species' variants share their materials. The three trees added on 10 December
   had been drawn with the wrong leaf maps (a plain photograph on black where the bake wants 8
   bands): most of their leaves were black, and mirrored the sky: the grey-blue crowns.
   The game bakes a new kit on its first run (35 s); delete the kit's files in
   `assets/trade_wind/cache` after changing its geometry.
   Still to do: the species that make a Tahitian forest read as one, which no CC0 library
   searched has: tree ferns first, then bananas, pandanus, banyans, mape with buttress roots,
   breadfruit, purau (build them as the palms are, `tahiti::palm_meshes`, or in Blender); then
   species by habitat (palms and purau on the coast, mape and banyans in the valleys, tree ferns
   up high, bananas in wet gullies).
4. **A jungle to walk through, up close**: layers under the canopy (understory shrubs,
   ferns, monstera and broadleaf plants, vines and lianas, fallen trunks, mossy rocks, root
   clusters: Poly Haven has `shrub_01` to `04`, `fern_02`, `anthurium`, `calathea`,
   `weed_plant_02`, `root_cluster_01/02`, `dead_tree_trunk`), varied by place (wet gullies,
   dry ridges, valley floors); the ground in photographed PBR with relief (parallax on the
   leaf litter exists; add it to the moss and rock layers, `mountain_colour`'s height).
5. **The mountains** (against the user's photographs of Teahupo'o, Mouaputa and Mouaroa):
   - within 20 m the high ground is moss and a few thin fern props: a shrub and rosette kit
     (Freycinetia, Metrosideros, uluhe fern) is wanted;
   - the finest of the erosion's gullies still read a little as scales (`Dem::erosion`,
     depths 95, 46, 17, 6, 2.2 m); the forest's crowns are read from above, so on slopes of 45
     to 65 degrees they streak down the fall line (read them biplanar, as the moss is);
   - the walls (`raise_walls`) are off by default (`WALLS=1`): mesas looked "horrendous" at
     Teahupo'o; Tohivea and Mouaroa do have walls, so they may want them back locally, with
     a crown that comes to a point;
   - the walls' and crests' plant mat is still a little bright from afar; compare with the
     photographs at midday and at sunset.
6. **The water**:
   - the reef's surf (item 8 of the earlier list, kept below as it was written): lines of
     small breaking waves along the reef, not yet the photograph's broad white band; not seen
     up close, in chapter 6's sets, or over Punaauia; the bird skimming the breakers untried;
   - from 9 km up a regular grid of faint white dots lies on the open sea (a repeating
     whitecap texture); not traced;
   - Tetiaroa's lagoon carries the lagoons' 35 % of the ocean's waves and whitecaps: maybe too
     rough for an atoll;
   - the sea near the eye: big steep chop in fresh wind, foam that disperses softly; the far
     whitecaps' 9x/81x pattern checked in play.
7. **The sky**: the cumulus' Sea of Thieves finish and the grain in their shade; the sea of
   cloud's sky (darker blue above), its near puffs reading as dimples with the sun ahead, its
   wisps; a thin bright line crosses the mountains exactly at the eye's height (the cloud
   layer seen edge on).
8. **Light**: a path-traced bake for free flight's two fixed hours (sunset, midday) was
   proposed and put on hold by the user (the fast bake is a 30 m sun and sky visibility with
   one bounce, 3 s; an offline multi-bounce bake with the sky's colour, at 10 m on the high
   ground, cached per hour on disk, keyed on the terrain). The menu's TIME OF DAY and the
   swap of bakes were seen in stills only; check the light at sunset everywhere ("if you
   use baking light in some place it has to be accurate").
9. **From before**: the ledge's first frame; the nest tree up close (flat faceted leaves); the
   flock settling at the last roost; the perches on spar, prow and log and the take-off from
   each; everything heard (synthesised, never listened to); the user must play it (the swell,
   the surf chain, the flight's feel, every input path of the interface).
10. **Housekeeping**: the disk was full on 10 December (2 GB of the scratchpad's traces and
   downloads and Xcode's DerivedData were deleted; the rest of the volume is the user's own,
   the user to choose what goes). Kept on purpose: `target` (a full rebuild otherwise),
   `assets/trade_wind/islands_before_north_sea` (the map before its 2 km of northern sea,
   427 MB: delete once the new map is judged good). Test runs no longer write the player's
   save (`journey::save`); `assets/trade_wind/cache/journey.save` was reset to `0 0 0`.

The earlier list's item on the reef, as it was written:
- The reef's surf, begun (the user, 10 December, with a photograph over Punaauia's lagoon: "a
   2D low-res white plane"): small waves of the swell now rise over the reef's last 200 m,
   steepen at their front, spill at the crest in sections and roll in as whitewater that
   fades, in the FFT water's own geometry and foam (`water_reef_wave`, `water_reef_foam` in
   `bevy_fft`'s `surface.wesl`; the reef's offset and exposure in the calm
   map's blue and alpha, `tahiti::reef_surf`; the same height on the CPU,
   `journey_air::reef_wave`; `REEF_WAVES=amplitude`; the overlay's flat foam only past
   2.5 km). Seen at Teahupo'o from the free-flight start.
   QA after the mountains' work (10 December): the whole journey on the autopilot, chapters 0
   to 7 and free flight, no error; the summit perch found (2,268 m); Lake Vaihiria at 472 m
   with its fan; Teahupo'o's beach, palms dry; a river up the Papenoo; the chapter 3 and 5
   views (with the walls then on: 300 falls where 497, the tallest 610 m).

## Handover: what remains, as of 8 December 2026, 17:00 (for whoever takes this on)

(History: the section at the top of this file replaces it.) This was the state at the moment of
writing, most important first. "Seen" means seen in a still or a log
from a test run; nobody has played any of this by hand yet except the user, briefly. Work was
paused by the user at this point, in the middle of several things: see "Work in progress".

**State of the trees.** `bevy-0.20`, branch `trade-wind-0.20`: everything is committed
(the commit that carries this text); nothing is pushed. The tree compiles
(`cargo build --release --example meshlet_forest --features "meshlet meshlet_processor
free_camera"`). `../bevy_fft` (the water library, its own repo; never committed by us without
the user's word; the user has said it may be reworked freely) carries the patches the game
needs to build and to look as described: `src/water/surface.rs` (the swell's two uniforms,
the foam line's, the reef waves'), `src/water/surface.wesl` (the swell and its crest foam,
the ripple layers, the reflection lobe near the eye, the reef's breaking waves),
`src/water/optics.wesl` (light through the crests; an older fix to the refraction path).
Committed there since (branch `trade-wind`).

**The two side jobs ended at the pause (their work is committed, reviewed in stills only).**
- Clouds (`trade_wind_clouds.wesl`, `CloudMaterial`, `cloud_field()`, `cloud_detail()` in
  `meshlet_forest.rs`): the volume march rewritten. Clouds are placed from a baked texture of
  separate round cumulus of three sizes; flat bases, rounded tops with turrets, a baked 3D
  billow noise; one near and three far sun samples; they pale and fade between 22 and 60 km;
  optional rows downwind (`CloudMaterial::streets`: z strength 0 to 1, w spacing in metres, xy
  direction; `CLOUD_STREETS`, default 0.6); the high deck drawn at 22 % when the sun is high
  (the cream "smeared sheets" of the user's screenshot were that deck). `CLOUD_STEPS` is 40 by
  default now. Cost: no slower than before where measured (about 12 to 17 ms a frame at sea).
  Seen (`scratchpad/clouds/final_play.png`): white cumulus of varied size with grey shading
  and bright rims, sinking into haze: far better than the start, NOT yet the targets. Still
  wrong, by its author's own account: soft cotton rather than crisp turrets and ragged sides;
  bases not dark enough; big masses low and flat (the journey caps the layer at 620 m:
  try 800 to 900 on fair days); a few odd small blobs; weak at dawn (chapter 3); nothing drawn
  when the eye is above the base; underside overhead, rows, chapter 6, Moorea's cap and
  shimmer in motion never checked. The Sea of Thieves finish (a blurred quarter-resolution
  cloud buffer composited with a distortion map) was not done and is the next step.
- Interface (`interface.rs`, a child module of `game.rs`; menus moved there): title, pause
  with the arc of the day and chapter replay, options in two columns (picture, sound,
  controls / flight aids, accessibility), a buttons-and-keys screen with rebinding and
  one-handed layouts, photo mode, the stamina arc, captions with edge ticks, chapter cards
  (4 s), settings saved to `assets/trade_wind/cache/options.txt`, prompts that name the
  current binding. Seen in stills (`scratchpad/ui/`: title, pause, options, controls,
  chapters, spots, aids, photo, card): they look finished. NOT exercised: every key or button
  path (nothing can press a key in a test): rebinding, flap toggle, mouse flight, photo mode's
  controls, the options file's write and reload, the pad path. Known rough edges: the pause
  list sits over the bird; unreached arc marks are faint. To wire (none is read yet):
  `GameSettings::assist_level` (in `fly`), `calm_passes` (chapter 6's pass), `aid_lift` (draw
  lift streaks), `aid_answers` and `Captions::push("ANSWER", Some(render position))` for each
  answering bird, `journey::mark_finished()` where the story ends (then title FREE FLIGHT
  starts `journey::free_flight_from`), the credits (none yet). Switches it added:
  `GAME_MENU=options|controls|tracks|pause`, `GAME_SELECT=n`, `GAME_REACHED=n`,
  `GAME_FINISHED=1`, `GAME_AIDS=1`, `GAME_PHOTO=seconds`, `GAME_PHOTO_SHOT=1`. Only the
  journey's actions follow the bindings; free flight and time attack keep their old layout.

**Work in progress when paused (mine).**
- The two target views were about to be compared with `JOURNEY_VIEW` (the first attempt,
  starting at a late beat, came out at dawn and proved nothing). Do this first:
  `JOURNEY=3,5 JOURNEY_VIEW=ridge` and `JOURNEY=5,5 JOURNEY_VIEW=above` (the switch compiles,
  never yet run), then work on the gap.
- Light through the crests was narrowed to the peaks (it tinted the whole back of a swell
  teal); built, not yet looked at.
- The perched bird's stand (`PERCH_STAND`, `PERCH_PITCH`): seen right on the masthead only.
- The session's scratchpad (a temporary folder: `build.sh`, `one.sh`,
  `jstrip.sh`, `sea*.sh`, `analyse.py`, all stills) is temporary and may be gone: the scripts
  are a few lines each (build with the cargo line above; a still is the game run with
  `SCREENSHOT=path STILL_IMAGE=2 WARMUP_SECS=30` and the `JOURNEY*` switches).

**Rules the user set** (then; today's are at the top). Budget: 720p render under about
33 ms on an M2 Pro (render height is now a setting: 720/900/1080, upscaled to 1440p). Do not
bring the game's window to the front. One test instance of the game at a time
(`scratchpad/one.sh` wraps launches). The
island is pure nature. Judge every look against the user's targets (below) and say plainly
what is not there yet.

**The look (the user is not satisfied yet).**
1. Clouds: "look terrible" (user, 8 Dec, said while the rework was half done). See the side
   job's state above: better, not there. Wanted: varied
   sizes, flat grey bases, sunlit tops with soft self-shadow, wispy edges, haze with distance,
   a cap of cumulus on the high island. Reference: Sea of Thieves (soft, blurred, low-resolution
   cloud shapes with noise-distorted edges, composited) and the user's chapter 3 picture.
2. The sea of cloud of chapter 5 (`trade_wind_weather.wesl`, `cloud_sea`) against the user's
   chapter 5 picture: needs soft billows lit low from one side with long shadows in the folds,
   wisps tearing round the summits, a dark blue sky above. Not yet compared (stills
   `scratchpad/t5*.png` were queued).
3. Chapter 3's view from the high ridge against the user's picture: lagoon turquoise inside
   white surf lines on the reef, deep blue channel, Tahiti green with its cloud cap, the canoe
   in the bay, the flock. Not yet compared (`scratchpad/t3*.png` queued).
4. The sea, against the Sea of Thieves frame the user sent ("do better"): ours now has fine
   ripples, sky mirrored per facet, sharper crests (choppiness 0.7), a surfable swell with a
   lace of foam on its higher crests, and light through the peaks (teal toward the sun).
   Missing: big steep chop close to the eye in fresh wind, sharp glitter, small bursts of spray
   at breaking peaks, foam that disperses softly (theirs is blurred with feedback), and the
   far whitecaps are blurry blobs. The spray off the swell's crests (`trade_wind_wind.wesl`,
   kind < 0.6) is switched OFF (`WIND_SPRAY=1` shows it): it looked like white cloud on the
   water; redo as small glittering drops. The user also saw "pixelisation" on the water at
   720p: try 900p, and check the upscaled output, not only the 720p stills.
5. The swell's numbers are guesses: 75 m, 1.1 m amplitude, 36 km/h. Whether it reads as "dunes"
   and is fun to surf needs a human with a controller.

**The game against the design (`journey_design_2026-12-08.txt`).** Built and run on the
autopilot, not played: the flight of section 4 (surf, chain, cruise that decays above 20 m,
hover, flare, wingtip, striking the water), the camera, the wind's streaks and asking the
wind, catching and joining with no button, chapters 0 to 6 and the epilogue beat by beat, free
flight after the credits (six skies, thirty sights), the score wired to the game. Still to do:
- Interface (section 16): built (see the side job's state above); the wiring listed there and
  the credits remain, and every input path needs a human at the controls.
- Wind per chapter along the route: done for chapters 0 to 2; chapters 3 to 6 still use the
  first build's trade wind (ridge lift on Rotui was placed for it: check before changing).
- Cloud rows with lift under them (chapter 2, design section 8); foam lines as a track.
- Chapter 4 "no objective": the look button and autopilot still have one internally; check
  nothing shows it. Chapter 6: a call tightening the canoe's line; sets of waves at the pass.
- The canoe: cloth sails (the design asks for Verlet cloth; sails only scale now), crew loops.
- Lift made visible by real things (spray blown up at falls, mist drawn up slopes, canopy
  rippling uphill): only the flock circling and the wind streaks exist.
- The summit: the height model tops out at 1,836 m; Orohena is 2,240 m (design, open question).
- Sound: everything is synthesised and measured, NOT listened to: the world's sounds
  (`sounds::Scene`, `Shot`), the score (`sounds::Score`; `SCORE_DUMP=dir` writes WAVs). The user
  must judge them; expect retuning. The theme and its forms are in the score's code.

**Polish pass (asked for by the user, after the build-out).** Every chapter's starting point,
animation and detail to a high standard. Known: the perched bird now stands on its feet on the
masthead (seen), check spar, prow, branch, ledge, log and the take-off from each; camp fires
are three blinking blobs (make flames); the nest tree is crude close to (flat faceted leaves);
forest birds are white specks; crew are rigid; check each chapter's first frame after the
fade (bird on its perch, canoe placed, sky right) and the frigate chase and the flock settling
at the last roost, never yet caught in a still.

**How to test** (see "Test switches" at the end, plus): `SURF_TEST=height` (hold the bird over
the swell, log crests), `JOURNEY_ASK=1`, `GAME_CHAPTER=n` (9: free flight), `RENDER_SWITCH=h`,
`SWELL=amplitude`, `OCEAN_*`, `WIND_PARTICLES`, `WIND_SPRAY`, `PERCH_STAND`, `PERCH_PITCH`,
`SCORE_DUMP`, `MUSIC_DUMP`. Starting at a later beat (`JOURNEY=n,b`) skips what earlier beats
set up (sky, props, flock): judge looks from runs that start at the chapter's first beat.

## Where the code is

| File | What it holds |
|---|---|
| `game.rs` | Menus, the flight model (`fly`), the bird's rig. `Mode::Journey` switches the flight model to the journey's rules (stamina, lift, sink). |
| `journey.rs` | The journey's state (`Journey`), its clock and sky, the chapters and their beats (`story`), cards and prompts, saving. |
| `chase.rs` | The camera behind the bird, of free flight and of the journey, and the player's turn round her. |
| `journey_air.rs` | Rising air: ridge lift from the elevation model, placed thermals, wave lift, the gust front, valley wind. One function, `air_at`. |
| `journey_life.rs` | Everything alive or afloat: the canoe and its crew, the flock, the bird pile, the frigatebird, flying fish, the whales, rays, drift, the settlement of the epilogue. |
| `visitors.rs` | Free flight: two or three birds of her kind that come out to meet her when she comes in to an island from the open sea, stay half a minute beside her and go. |
| `dolphins.rs` | The dolphins: how they swim, breathe, leap and spin, their pods (feeding, at the bows, resting), what they do to the water. Their skin is `trade_wind_dolphin.wesl`. |
| `afloat.rs` | The sea as what flies, floats and swims meets it: its height, read back from the GPU (`SeaLevel`), and the drops and foam thrown up (`Spray`). |
| `boil.rs`, `wave.rs` | A school of small fish driven to the surface (chapter 2); the wave at Teahupo'o (chapter 6 and free flight). |
| `perched.rs` | A bird standing on a perch, the player's and the flock's beside her. |
| `planting.rs`, `palms.rs`, `canopy_shade.rs` | Where the grown plants stand; the coconut palms; the shade the forest casts past the reach of the shadow maps. |
| `cumulus.rs`, `sea.rs`, `seabirds.rs`, `relief.rs` | The grown clouds; the clouds' shade and the wind's marks on the sea; the birds of the coasts and the atoll; the land's fine relief and light round the camera. |
| `film.rs` | Films of a flight, frame by frame, for what only shows in motion. |
| `../bevy_fft/src/ripples` | The ripples that bodies push up, 64 m of them round the eye, laid into the sea's height and slopes. |
| `interface.rs` | The interface (design section 16), a child of `game.rs`: the type, the title and the other menus, the pause's arc, the options and their file, the bindings and their screen, the stamina arc, captions and ticks, the photo mode. |

Assets are in `assets/trade_wind/journey/` (built in Blender by script; listed below).

## The rules of flight (design section 4)

- Height is the resource. Gliding sinks 1.4 m/s at cruise (14 to 1); a dive gains speed, a
  pull-up gives most of it back.
- Flapping climbs 3 m/s and costs 4 stamina a second; stamina is 100. It returns 1 a second
  gliding, 3 in lift, 10 perched; a fish gives 40. With none left the wings only glide.
- Rain adds 30 % to sink.
- No number is shown. Stamina is in the wingbeat (slower, heavier), speed in the wind and the
  camera (it drops back and the view widens in a dive).

## Rising air (`journey_air.rs`)

| Lift | How it is computed | Read from |
|---|---|---|
| Wave | Over open sea, 3 to 15 m above the water: sink cancelled. | Swell lines |
| Bird-marked | Placed columns over the feeding ground and under small cumulus. | The flock circling |
| Ridge | Wind speed times the slope facing the wind (from the model's gradient over 150 m), fading with height above the ground; sink in the lee. Up to 4 m/s. | Slopes facing the trade wind |
| Thermal | Placed columns, 2 to 5 m/s, strongest from mid-morning. | Cumulus, flock |
| Gust front | A moving band ahead of the squall: 6 m/s up, then sink and rain. | The dark wall |
| Valley wind | Placed along the chapter 5 valley and in the amphitheatre of falls; strongest under the cloud base. | Spray, mist |

The wind is fixed per chapter: the trade from the east-south-east, backing north in the squall.

## One chapter is one day

`Journey::clock` runs from dawn to dusk. The sun follows it (southern winter: in the northern
sky), the terrain's lighting bake is redone on a worker thread when the sun has moved 6 degrees
(`tahiti::SunBake`), and the sky's environment light is refiltered (`sky_light::SkyLightRefresh`).
Dusk comes when the chapter's gate is met; flying for land (or the mast) at dusk ends the day.
Chapters change at night, behind a fade.

## Chapters

Positions are latitude and longitude, turned into map coordinates by `Dem::world_at`.

| | Place | Gate | Beats built |
|---|---|---|---|
| Prologue | 60 km west of Maiao | Perch on the mast | Storm flashes, grey dawn, the sail |
| 1 The Empty Sea | West of Maiao | Fish, coconut, cloud tower; back to the mast at dusk | Swells, flying fish, coconut, dark seabirds, the tower reveal |
| 2 The Bird Pile | Feeding ground, then Maiao | Three birds joined; follow the pile east | Outbound bird, the pile, skim, call, frigatebird, dolphins, bird-marked lift, landfall |
| 3 The Green Island | Moorea: Opunohu, Rotui, Tohivea | The high ridge | The pass, the bay, ridge lift, thermals, the reveal of Tahiti, the whales, the camp |
| 4 The Crossing | The channel | None | Calm start, gust front, the wall, the flock and the canoe lost, the drift log, the ledge |
| 5 The Mountain | Punaruu valley to Orohena | The summit perch | The echo, the valley, forest birds, the falls, the cloud, above it, the flock back, the sail |
| 6 The Pass | Tahiti Iti, Te Pari, Hava'e | The canoe through the pass | The dive, the ridge, Te Pari, leading west, the pass, the lagoon, the branch |
| Epilogue | The branch | Time | The egg, the valley's centuries, the chick's glide, the stones under the trees |

## Weather, as drawn

`journey.rs` (`weather`, `rain`) and two shaders.

- **`trade_wind_weather.wesl`**: four things, each marched on the inside of a box with no depth
  test (the shader stops at the prepass's depth itself), ordered in the blended pass by the
  material's `order`:
  - the **veil**: haze, rain, murk and night over the whole view, hiding what is far by how far
    it is, thinning with height in fair weather (so the horizon goes before the zenith) and
    uniform in a squall or inside cloud. It replaced `DistanceFog` and the three shells of murk
    of the first pass, which left a grey wall with a pale lid in hazy weather;
  - the **tower** of cloud over Tahiti: a volume with a flat base, turrets and an anvil, lit by
    a short march to the sun, paling with distance;
  - the **squall**: a shelf of dark cloud running out ahead of its rain, shafts of rain under
    it, kept abreast of the eye; it comes on over the bird and goes on;
  - the **sea of cloud** seen from above: a height field with billows, shaded steeper than it
    is, summits standing out of it.
- **`trade_wind_rain.wesl`**: the rain is 11 000 particles moved in the vertex shader (each
  drop's place in a box, its size and fall are in the mesh; the time gives where it is: falling,
  carried by the wind, swept by gusts, in a box that goes with the eye). Each is a small body of
  water drawn out along its way past the eye. Where it meets the sea near the eye the CPU
  throws up small crowns of spray. (A mesh rewritten on the CPU every frame was tried first: it
  never reached the GPU in this fork.)
- **Lightning**: a flash of the sun from overhead, the veil and the clouds lit from within, a
  jagged bolt where it struck, and thunder (`sounds::Storm`, which is also the rain's hiss).
- **Cumulus**: the existing layer (`trade_wind_clouds.wesl`) with two changes for the journey's
  skies: bodies reach full height a little way in from their edge (they were cones), with
  turrets; and the journey keeps the layer 620 m deep.
- `WEATHER_OFF=bits` hides the veil (1), the tower (2), the squall (4), the sea of cloud (8);
  `JOURNEY_FLASH=seconds` strikes lightning that often.

## What moves

- **The flock** (and the wild birds that join it) is drawn with the player's own rigged model
  (`RIGGED_BIRD`), its wings worked as hers are (`journey_life::rigs`): beating when she beats,
  when they climb and to catch up, the hands lagging the arms, swept back in a fast glide,
  folded at the roost; each banks into its turns. They keep station on her velocity.
- **The canoe**: sails that fill and slacken, the steering paddle, foam down both hulls and
  spray off the bows; the crew lean against the roll, look about them, turn their heads to the
  bird when she is near or calls, and the navigator's arm goes up.
- **Whales** come up to breathe (the back rolls through the surface, a blow), move flukes and
  fins, and breach with white water. **Dolphins** are steered by the shoulders, and the spine
  follows the way they took; they roll up to breathe in pairs, run, leap and spin, ride the bows,
  and race a bird that flies low over them. The waves carry them (`dolphins.rs`).
- **Rays** are drawn on the water as their shadow (the sea is opaque to what swims under it).
- **Spray** everywhere is the bird's own wake's drops and foam (`TrailBit`).

## What is heard

All synthesised as it plays (`sounds.rs`), nothing recorded. `sounds::Scene` is one source whose
levels `journey::world_sound` keeps current from where the bird is and what is near her:

- the **sea** under her (the swell's wash, a hiss at each crest), **surf** on shore and reef
  (by `Dem::surf`), her feet **skimming** the water, her own **wingbeats**;
- the **forest** (leaves, insects, a dove, a warbler, a trill) over wooded land and where the
  forest birds answer; **falling water** by the falls the rivers found;
- **seabirds** by how many are near (terns, boobies, noddies), **whales** (phrases of song,
  through an echo), **dolphins** (whistles, runs of clicks), the **canoe** (water on the hulls,
  a lashing that creaks, a sail filling), and in the epilogue the hamlet's **drums**.

`sounds::Shot` plays once: splashes from a fish's to a whale's, the whale's blow, another
tern's answer when one joins, and the crew's conch a breath after a call from near the canoe.
The sea, surf, forest and falls are heard in free flight and time attack as well.

`MUSIC_DUMP=dir` writes each of these alone as a WAV. They were balanced by measurement
(level, spectrum) against the wind and the music; nobody has listened to them yet.

## The menu's chapters

The main menu has "Chapters": the prologue, the six chapters and the epilogue, any of which
can be begun (`journey::start_at`). `GAME_CHAPTER=n` does the same from the command line, and
`GAME_MENU=chapters` opens on that list.

## The sea goes with the wind

`journey::sea_state` moves the FFT ocean's wind towards the chapter's (`AirEnv::wind_speed`,
more in rain): a calm morning's sea in the channel, a heavy one in the storm and the squall.
`OCEAN_WIND`, `OCEAN_SWELL_WIND`, `OCEAN_CHOP`, `OCEAN_AMP`, `OCEAN_FOAM` try other seas.

The sea's drawing was sharpened for every mode (8 December 2026), after it was found soft and
flat beside other FFT oceans. Three things, the first two in `bevy_fft` (`surface.wesl`, bench
patches, not committed there):

- near the eye the reflection lobe is no longer widened by the whole of the unresolved slope
  variance (the data holds nearly every wave there): each facet mirrors its own part of the
  sky, which is what draws the relief;
- four sliding layers of the ripple field stand for the waves the LOD data is too coarse for
  (its texels are half a metre wide a few tens of metres out, where a pixel covers a hand's
  breadth): centimetre ripples near the eye, metre waves further out;
- choppiness 0.7 (the library's 0.35 gave rounded backs), with the breaking threshold lowered
  to keep the same clean sea.

Doubling the LOD data's resolution (`WATER_LOD_RES=512 WATER_TEXELS_PER_M=16`) costs 5 ms and
shows little; anti-aliasing was not the cause.

## Where the build is thinner than the design

Stated plainly, so nobody takes the build for the finished four-hour game:

- **Length.** Each chapter's beats exist and chain, but a chapter plays in 8 to 15 minutes, not
  35 to 45: the long legs are shortened and the canoe sails faster than a real one.
- **Crew.** Rigid figures that lean with the hull, look about and turn to the bird; the
  navigator's arm rises. No walking, paddling or hauling.
- **Sea life.** The whales move tail and fins on a rigid body (the dolphins bend); rays are
  drawn on the water.
- **Sound.** All synthesised (see above); no theme written for the journey, no voices.
- **Interface.** Built (see "The interface" below) but never operated by hand.
- **Free flight after the credits** has its six skies and thirty sights (`journey::SIGHTS`); nobody
  has played it.

## What has been checked, and how

(As of 8 to 10 December. What has been looked at since is in the section at the top.)

Nothing here was played by hand: the Mac's screen was locked for most of the work, and a
locked screen gives black window shots. Everything below was seen in stills read from the
720p render image (`STILL_IMAGE=2`: no interface on them), the bird flown by `JOURNEY_AUTO=1`.

- **The whole journey chains**: one run from the prologue (`JOURNEY=0 JOURNEY_SPEED=4
  JOURNEY_JUMP=1`) went through every beat of chapters 0 to 5 and into chapter 6; chapter 6
  from the pass to the branch and the epilogue to its last beat were run on their own. The QA
  pass found and fixed one thing that stopped the journey: the canoe halted its following
  distance short of the end of its course and never "arrived" (the Hava'e pass).
- **Seen and judged right**: the canoe and crew close to; the navigator's arm and the heads at
  a call; the wake and the dolphins at the bows; the flock in formation in the player's model;
  boobies, noddies, the frigatebird's model; the pile over its fish; whales surfacing, the
  breach and its white water; dolphins, flying fish, rays, the coconut, the drift log (rebuilt:
  it was a pale, regular club); the cloud tower from 130 km and from Moorea; the hazy morning of
  chapter 1; the squall coming on, the rain in it; the prologue's night storm with rain,
  lightning and its bolt; the climb through cloud and the sea of cloud with its summits; the
  valley and falls of chapter 5 in mist; the landing beach and glade; the epilogue from the
  branch (egg, houses, more houses, chick, the forest back).
- **Seen since, with the screen unlocked**: the menus, the chapter card and a prompt (they
  were small: enlarged); the forest birds of chapter 5 answering a call.
- **Not seen**: the title; the frigatebird's chase; the flock settling beside
  the bird at the last roost (only its arrival); the crew and sails *in motion* (stills show
  poses, not movement); thunder and rain as sound (synthesised, never listened to).
- **Frame times** in these runs (720p, M2 Pro, MetalFX): 16 to 24 ms at sea and in the storm,
  23 to 30 ms near land.

## The interface (design section 16)

All of it is in `interface.rs`, but the journey's cards, prompts and fade (`journey::interface`).

- **Type**: Mona Sans (a variable font) at its light weight, capitals, letter spacing a fifth
  of the size, white with a soft shadow, laid out for a screen 1440 high (`UiScale`); nothing
  over 56 px there (the design's 4 %). The chosen item is full white with a small dot before
  it (or a thin line under its row); the others are at 55 %.
- **Title**: on the live scene, to the left. Begin (or Continue and Begin again), Chapters,
  Free flight, Time attack, Options, Quit.
- **Pause** (`Screen::Pause`): the world dims. In the journey, the arc of the six days from
  dawn to dusk, each chapter's mark at its dawn, the sun at `(chapter - 1 + day) / 6` of the
  way; up from Resume goes onto the arc, left and right along the chapters reached, select
  replays one from its dawn. The furthest chapter reached is the second number in
  `cache/journey.save` (`journey::reached`), and the third is 1 once the credits have been
  seen (`journey::mark_finished`, `finished`): the title's Free flight is then the journey's
  own (`journey::free_flight_from` the spot picked), and its pause shows the sights found.
- **Options** (`Screen::Options`), kept in `assets/trade_wind/cache/options.txt`: picture,
  sound, the aids and the accessibility switches, all off as built. **Buttons and keys**
  (`Screen::Controls`): choose an action, press its new button or key (what was on it takes the
  old one); the sticks' rows swap the sticks; three layouts (standard, one hand right, one hand
  left). `read_controls` reads `interface::Bindings` for the journey's actions; the other
  modes' own (rolls, landing) and the menus' are fixed.
- **Over the flight, when asked for** (`interface::overlay`): the stamina arc under the bird;
  captions (`Captions::push(word, place)`: the word at the bottom of the screen, and a tick at
  the screen's edge towards the place).
- **Photo mode** (D-pad up or P, any flight): `Time<Virtual>` is paused, the interface hidden,
  the camera free within 60 m of the bird; Cross, Enter or Space saves a PNG of the window in
  `~/Pictures/TradeWind`.

## Test switches

- `GAME_MENU=options|controls|tracks|spots|chapters`: opens on that screen. `GAME_MENU=pause`
  (with `JOURNEY=n` or `GAME_START=free`): pauses four seconds into the flight.
  `GAME_SELECT=n`: the screen opens with its n-th item chosen. `GAME_REACHED=n`: the pause's
  arc as if the journey had come to chapter n. `GAME_FINISHED=1`: as if the journey had been
  finished.
- `GAME_AIDS=1`: the stamina arc, captions and ticks on for the run (nothing is saved), with a
  caption and a tick every two seconds. `GAME_PHOTO=seconds`: the photo mode that long into
  the flight, the camera taken round the bird; `GAME_PHOTO_SHOT=1`: and a picture a second on.

- `JOURNEY=n` (with `GAME=1`): start in chapter n (0 the prologue, 7 the epilogue); `JOURNEY=n,b`
  at beat b.
- `JOURNEY_AUTO=1`: the bird flies itself to each beat's objective, to check the journey can be
  completed and to take stills.
- `JOURNEY_SPEED=x`: the story clock and the autopilot run x times faster.
- `JOURNEY_LOG=1`: logs each beat as it starts.
- `JOURNEY_JUMP=1` (with the autopilot): long legs are skipped.
- `JOURNEY_CAM=<what>[,distance[,height[,bearing[,field of view]]]]`: a camera that stands off
  something and looks at it: `canoe`, `crew`, `bird`, `pile`, `site`, `nest`, `at` (the
  objective), or the nearest creature of a kind (`flock`, `wild`, `frigate`, `tern`, `booby`,
  `noddy`, `passing`, `fish`, `dolphin`, `whale`, `calf`, `ray`, `coconut`, `log`, `forest`).
  `JOURNEY_ORBIT=degrees a second` takes it round.
- `STILLS=n,seconds` (with `SCREENSHOT=`): n more stills, one every so many seconds: a strip of
  film, to look at what moves. `GAME_BLUR=0` keeps a moving test camera sharp.
- `JOURNEY_FLASH=seconds`: lightning that often. `WEATHER_OFF=bits`: hide the veil (1), tower
  (2), squall (4), sea of cloud (8).
- `JOURNEY_HUD=1`: speed, height and the story's state as text.
- `STILL_IMAGE=2` (with `SCREENSHOT=`): the still is read from the render image, which is drawn
  even when the screen is locked or the window covered. `STILL_IMAGE=1`: the same for the
  finished picture, upscaled and sharpened; no window is shown. Neither has the interface on it.

Added on 12 and 13 December:

- `FREE_TIME=midday`: free flight at midday (sunset without it). `GAME_NEAR=1`: its near camera.
- `GAME_POSE=x,y,z,yaw[,pitch]`: start there (map coordinates; yaw 0 north, 90 east). `GAME_HOLD=1`:
  stay there. `GAME_AUTO=level,km/h[,sink]`: fly on from there, sinking so many metres a second.
  Leave free flight 26 seconds of `WARMUP_SECS` before a picture.
- `EYE=x,y,z,yaw[,pitch]`: the camera stands there, wherever the bird is.
- `FILM=frames[,fps[,shrink[,every]]]`: every frame of a flight written out; `pops.py` then says how
  much of the picture jumped.
- `PLANT_LIST=x,z`: the plants nearest to that place, and where to stand to see each crown from
  `PLANT_FAR` metres.
- `VISITORS=0` or `2`: never, or at every approach, the birds that come out to meet her (`visitors.rs`);
  `VISITORS_LOG=1`: what they do; `2`: where each is about her, four times a second.
- `DOLPHINS=0`: none in free flight. `DOLPHIN_CAM=metres,height,bearing[,which]`: the eye keeps with
  one of them. `DOLPHIN_LOG=2`: small red balls where the sea is thought to be.
- `SEA_LEVEL=1`: the same about the bird and under the canoe. `CREST_SPRAY=rate` (26).
- `WAVE_AGE=seconds`: the wave at Teahupo'o held at that age.
- `JOURNEY_FLASH_HOLD=1` to `3`: one of the prologue's flashes held.
- `FRAMES_AHEAD=n` (2): how far the game may run ahead of the GPU.

Added on 14 December:

- `VSM=1`, `VOXELS=1` (or 0): virtual shadow maps, light from voxels, whatever the options say. `LIGHT_LINE=1`:
  the line T shows. `LIGHT_SWITCH=seconds`: goes through the four ways in flight, so long in each.
- `VSM_PIXELS` (1), `VSM_SMEAR` (0.08), `VSM_ERROR` (3), `VSM_PAGES` (1536), `VSM_REFRESH=4,4,4,12,...`,
  `VSM_BEHIND` (0.35): what virtual shadows may cost. `VIRTUAL_SHADOW_COUNTS=1` logs their pages and clusters. `VOXEL_JOBS` (4): tiles of
  voxels that send rays in a frame; `VOXEL_LOG=1`: how far each level is.
- `KEYS=V@30,G@40.5,ESC@44`: presses those keys at those seconds, by the names the options have for them (and
  UP, DOWN, LEFT, RIGHT, W, A, S, D).
- `STICKS=right:1,0@6-9;left:0.5,0@10-12;flap:1@0-20;press:1@14-14.1`: the pad's sticks, its flap button and a
  press on the right stick, from one second of the flight to another. `CAMERA_LOG=1`: every frame, how far the
  camera is from the bird, how far round and over her, and where and how large she is in the picture.
- `STILL_UI=1` (with `STILL_IMAGE=1`): the interface on the still.
- `EYE=x,+2.4,z,yaw`: so many metres over the ground. `EYE=beach:x,+2.4,z,yaw`: on the beach nearest to there, the
  yaw turned from the way along the shore with the sea on the right.
- `FRAME_LOG=1`: the mean and the longest frame of every second. `FRAME_TIMES=1`: each of the last sixty.
- `BACKGROUND_THREADS=1` or `2`: the threads that plant, trace and bake yield to the two that draw.
- `MESHLET_SPLIT=1`: each stage of the meshlets' and the virtual shadows' work a pass of its own, named, for a GPU
  trace. `TWIGS_OUT=from,to`: the metres between which twigs thin out.
- A film begins eight seconds into its flight and at the same moment of the game's clock every time, so two
  films of one flight can be laid over each other: `against.py film reference` says how far one is from the
  other, and how much of the picture jumps in each.
