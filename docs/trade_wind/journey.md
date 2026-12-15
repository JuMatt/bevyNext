# Alizé Air (working title): the seaplane game, as built

**The game is designed in the user's
[Seaplane game design document](https://claude.ai/artifact/U3R6DRoK84Lfax2NYouwpb#021039ac-ba84)
(15 December 2026). All the artwork and every detail are there.** The artwork covers the cast's
portraits, concept art of the aircraft, boats, pontoons and base buildings, mock-ups of the screens, and
the prompts that made each one. The details cover the story and its mystery, the 20 missions with their
scripts and dialogue, the flight rules, the places with their coordinates, the aircraft's figures, the
economy and its sources, the company, the interface, the sound and the languages. Read it before designing
anything. This file sums it up, says what the build already has for it, and keeps the reference for the
engine and the code. On the game the design document is right; on the code, this file is.

## Where it stands: 15 December 2026

- **The direction changed on 15 December.** Until then this was Trade Wind, the flight of a white
  tropicbird over the Society Islands, with a story (the bird leading a lost canoe to land) that the user
  put on hold on the 14th for free flight. Then: "i m going to change the game direction, its not gonna be
  about a bird anymore but about a pilot life and seaplanes". The bird game's design and its history, day
  by day, are in this file as it was: `git show 19d675e09:docs/trade_wind/journey.md`.
- **Nothing of the new design is built, and the work has not started.** The user: "once the document is
  updated dont start the work yet. i want to keep playin for a while before we go on". Wait for their word.
- **What they play** is the build as it stands. It has free flight over the islands as the bird, in the
  seaplane (a Grumman Goose) or on foot, plus the time attack and the bird's story. To play (the prebuilt
  program; build first after any change):

  ```
  cd ~/Games/bevyNext/bevy-0.20 && BEVY_ASSET_ROOT=$PWD LAYOUT=tahiti FLY=1 GAME=1 ./target/release/examples/meshlet_forest
  ```

- **Not yet judged by the user:** the seaplane's recorded sounds, the mix and its radio (measured, never
  judged by ear). Also not judged: the seaplane's detail and speeds, the finer forest along the shores, and
  the birds that come out to meet the bird (`visitors.rs`). The seaplane's cockpit is still crude, but the
  design has no cockpit view.
- **Asked, not answered (do not press):** whether to keep the seven pods of dolphins in free flight
  (`DOLPHINS=0` hides them). Also: a fork of the water library under the user's account, so that others
  can build the branch; updating the public README; deleting the old map kept beside the new one
  (`assets/trade_wind/islands_before_north_sea`, 427 MB) and other caches.

## The first build: the user's decisions

Made on 15 December, after the design document. Where the document says otherwise, these win for the
first build.

- **It goes to mission 19** ("first build of the game only go to mission 19"). The last mission is
  Calder's Wager, the race to Bora Bora. Mission 20 (Overdue: Maupiti, the telegram, Iris's last letter)
  is left out, so Maupiti, which is not on the map, is not needed. How the first build closes after mission
  19 is not decided yet.
- **The soundtrack is jazz, for now** ("keep the jazz music as art direction for now, like thats the
  soundtrack of the game for now"). It is the six 1950s-style jazz pieces the seaplane plays on its radio
  today (Kevin MacLeod, incompetech.com, CC BY 4.0, credited on screen), and it sets the direction for the
  game's music. It takes the place of the document's period music (ukulele, guitar, hand drums, a dance
  band).
- **Free flight in the Goose stays in the main menu** ("kept the free flight mode that use the goose in
  the main menu"). The build has it now: FREE FLIGHT, then THE SEAPLANE. The new game's title screen keeps
  it beside the document's Continue, New game, Options and Quit.

## The game in brief

From the design document. Its numbers are starting values and estimates.

You fly a seaplane for hire in the Society Islands in 1936, then build your own small airline, one lagoon
at a time.

- **Scope:** parts 1 and 2. A tutorial of three flights as a hired pilot, then your own company, then the
  airline. It ends on the telegram that Iris is missing (the first build stops at mission 19). Part 3, the
  far island, is not designed yet.
- **Length:** 20 story missions and free contracts. About 12½ hours of story flying, and 21 to 24 hours
  to the telegram with the company.
- **Platforms:** Steam on Windows and Mac, made to play well at 30 fps.
- **Tone:** warm pulp adventure, dry humour, a slowly growing unease.
- **Pillars:** reach is earned (fuel, charts and caches decide how far you go); the business flies while
  you fly (proven routes go to hired pilots); real place, warm people (a photoreal world, and stylised
  characters who live only in portraits and on paper).

### Story

Max Rivière, 26, comes to Papeete to fly for Marcel Guégan. Marcel's air service is one tired floatplane,
*Mademoiselle*. In the tutorial Marcel's eyesight fails, and he offers Max the plane.

- **Part 1:** Max buys the plane with a bank loan and charts landing lanes. He wins over the mechanic
  Hina, takes the Moorea mail from his rival Rex Calder, and flies Dr Iris Calloway, an archaeologist,
  low over old stone sites.
- **Part 2:** fuel caches open the way west to the Leeward Islands. Max buys a twin amphibian, wins the
  Leeward mail and flies Iris more and more. Three things unsettle it: a cold, green-black carved stone,
  the collector Ezra Voss, and a black seaplane that follows at a distance.
- **The ending:** Voss pays for Iris's expedition. Her schooner is found adrift and she is not aboard.
  Her last letter holds a bearing that runs off every chart, and Marcel says they will need a bigger
  plane.

The mystery is never shown or named in parts 1 and 2. The game's own systems carry it: a compass that
swings, birds that do not come, music that stops. The document fixes its truth for the team: the stone is
a piece of a chart that leads to an island on no map.

### Cast

There are 21 people, all shown as portraits (a radio card in flight, a framed card at the dock, a stamp on
paper), never as walking 3D figures.

- **Main:** Max, Iris and Marcel.
- **Secondary:** Hina the mechanic, Anatole Brévin the banker, Commandant Lagarde the harbourmaster, Rex
  Calder the rival, and Ezra Voss the collector.
- **Others:** 13 more, among them the doctor, the postmistress, a wholesaler, the island agents and
  elders, and the pilots you hire.

A Tahitian cultural adviser is to review the Polynesian characters and the scene at the marae.

### Missions

There are twenty missions. Each teaches one skill and unlocks one thing. Free contracts fill the time
between them, and the story waits six times for the company to catch up.

| Part | Missions | Where | What they teach |
|---|---|---|---|
| Tutorial | 1 to 3 | Papeete, Moorea, Tahiti's coasts | Take-off, the channel, a lagoon landing, mooring; passengers; reading the water's colour, a dusk landing |
| 1, the lagoon hopper | 4 to 8 | Tahiti and Moorea | The loan and the contract board; surveying lanes; meeting a ship at sea; low, slow photo passes; a deadline against Rex through a squall line |
| 2a, open water | 9 to 13 | Tetiaroa, Maiao | Compass-and-clock navigation; payload against range, the first fuel cache; night flying; the stone; an overweight take-off at night |
| 2b, the Leeward line | 14 to 20 | Huahine to Maupiti | Leapfrogging caches, landfall; a long deadline round squalls; checking a pilot; the twin and an engine failure; a race against Rex; the longest flight, to Maupiti |

Each mission casts off at a set hour in one of six weather presets: fair trades, fresh trades, calm, a
squall line, low overcast, or night. It has one scripted moment and one test of success.

### Flying

- **Double rate offshore:** more than 8 km from any land or reef, ground speed, fuel flow and the clock run
  twice as fast. The rate eases in between 4 and 8 km. Handling, animation, waves and birds stay at the
  normal rate, and nothing on screen shows the change. Wind, squalls, boats and other aircraft are scaled
  the same way.
- **Clock and light:** the sun is up at 06:00 and down at 18:00, with usable light from 05:35 to 18:25. The
  clock runs only while the engine runs; at a mooring, Wait moves it on. You fly at night in lanes lit by
  lanterns, with a landing lamp as an upgrade.
- **Crashes and saving:** any touchdown on water is safe. Land, a reef that breaks the surface, a tree, a
  building or a boat destroys the plane. You then go back to the last save, made at every mission start,
  every mooring and every dawn. With dry tanks you glide.
- **Controls:** arcade. Let go of the stick and she flies straight and level. Turns are coordinated, so the
  rudder is only for the water, a crosswind or an engine out. The throttle stays where it is put. There is
  no speed dial: you hear and feel your speed (the engine note, the wind, a shake near the stall).
- **Camera:** one chase view and no cockpit view. It sits 12 m behind and 3 m above a light floatplane, up
  to 18 m and 4.5 m for the twins. It follows turns half a second late. Looking round springs back after
  2 seconds. It tips down near the water, sits lower and closer afloat, and swings to a three-quarter view
  of plane and pontoon when you moor.
- **Traffic:** Rex's red plane on its routes, your pilots' planes within 20 km of you, and the black
  seaplane far astern (from mission 12). On the water: trading schooners, the mail steamer, canoes and
  whaleboats, and the navy's flying boat at Fare Ute.

### World and aircraft

- **Places:** 2 towns, 12 village pontoons and about 20 bare sites with a buoy each. The document gives
  each one's position, landing water and what stands there. They are built from kits: a town (about 15
  buildings), a pontoon (jetty, huts, fuel drums, buoy, windsock, name board) and a bare site.
  - Towns: Papeete, with the home base on Fare Ute point, and Uturoa, the second base.
  - Pontoons: Tautira, Taravao, Teahupo'o, Paopao, Haapiti, the copra camp on Tetiaroa, Maiao, Fare,
    Patio, Opoa, Vaitape, and Vai'ea on Maupiti.
- **Aircraft,** each after a real one, with four upgrade tracks each (tanks, engine, instruments, cabin):

  | Game plane | After | Cruise |
  |---|---|---|
  | The light floatplane, *Mademoiselle*'s kind | Fairchild 24 on floats | 160 km/h, 100 km radius |
  | The six-seat floatplane | Fairchild 71 | 190 km/h |
  | The fast mail plane, and Rex's | Lockheed Vega 5C on floats | 250 km/h |
  | Grande Dame | Douglas Dolphin | 220 km/h |
  | The new twin amphibian, after mission 19 | Grumman G-21 Goose | 300 km/h |
  | The black seaplane | Northrop Delta on floats | 280 km/h |
  | Feu Follet, Hina's racing and stunt floatplane | After the Supermarine S.6B | 380 km/h, top 450, rolls in a second |
- **Economy and company:** real 1936 French Oceania prices, in francs, with one played day standing for a
  week. You borrow from Brévin, and fuel caches, lanes, agents and weather stations extend your reach.
  From mission 8, hired pilots fly lines between your bases and the places you have opened, and are paid
  each dawn. A company tree holds the buildings, aircraft and crew. The calendar starts in March 1936 and
  brings a steamer week, the July fête, quarter marks and New Year. The model for keeping the company
  alive is Game Dev Story.

### Interface, sound and language

- **In flight:** only three small brass dials (compass, fuel, clock). There is no minimap and no chart in
  flight. Wind is read from the water and the windsocks, lane buoys show only in lagoons you have
  surveyed, and a radio portrait with a subtitle appears when someone speaks.
- **Birds:** now and then, approaching an island, a flock joins the plane for about 30 seconds. It glides
  in from the screen's edge, settles off one wing and peels away toward the land. It never appears or
  vanishes in view, so it doubles as a sign of landfall.
- **Menus:** one paper menu with six tabs (Chart, Contracts, Hangar, Company, Journal, Options), two levels
  deep at most and built for the gamepad first. The style is 1930s airline posters: cream paper, lagoon
  turquoise, navy ink, coral red. Its screens are the contract board (telegrams on cork), the chart table,
  the ledger, the hangar, the office, the letters and the album.
- **Sound:** the engine is the main instrument. Wind, wires and the stall's shake give the speed. You hear
  floats on the water, surf and birds before landfall, rain on the fabric and radio crackle, and each
  place has its own bed of sound.
- **Music** (for now the soundtrack is jazz instead, see the first build): at the dock, in the menu, at
  take-off and at landfall, never in the cruise. One cue carries
  the unease, and the music stops when the black seaplane appears.
- **Language:** no voice acting. English and French at launch, from one table of strings.

### Questions the document leaves open

- How much company time to allow between missions.
- Whether a week can close without a flight.
- The income of a free day, which has never been timed.
- The length of the long flights.
- The offshore rate (2 or 3).
- The part 3 plane.
- Feu Follet's speed: 450 km/h low over an island depends on how fast the engine can stream the islands
  on the M2 Pro.
- Sixty contract cards a day, read on a gamepad.

## What the build has for it, and what it lacks

| Need | In the build | Missing |
|---|---|---|
| The islands | The Society Islands at 1:1, 321 × 173 km: Tahiti, Moorea, Tetiaroa, Maiao, Huahine, Raiatea, Taha'a and Bora Bora, with their reefs, motus and lagoons (Bora Bora's depths read from a satellite picture) | Every 1936 building, pontoon and buoy. Maupiti (Vai'ea, mission 20) lies at 152.25°W, west of the map's edge at 151.89°W; the first build, which stops at mission 19, does not need it |
| The aircraft | The Grumman G-21 Goose, modelled in detail by script (`goose.py`, `goose_textures.py`), flying and afloat at the G-21's real speeds, with recorded engines (`seaplane.rs`, `recordings.rs`). In the design it is the late game's new twin. Its paint here is red and cream after the user's references; the design's is bare metal with a cream top and a turquoise stripe | The other six, starting with the light floatplane, built by the same kind of script. Each plane's figures (load, fuel and burn, take-off run, ceiling, stall), the twin's single-engine flight, the upgrades |
| Flight rules | An arcade flight model: it levels itself when the stick is let go, turns are coordinated, the throttle stays where it is put. Afloat it rides the waves, comes up on the step, takes off past 30 m/s and leaves a wake and spray | The double rate offshore (`Dem::coast_distance` and the reef already give the distance to land), fuel and weight, wind drift, the stall's shake, mooring and taxiing to pontoons and buoys, the crash rules (reef, trees, buildings, boats), the saves |
| Camera | A chase camera (`chase.rs`) with free look, and the seaplane's cockpit view | The design's distances, its half-second lag, a look-round that springs back (the user had it stay where it was left, for the bird), the tilt near the water, the moored three-quarter view. No cockpit view is needed |
| Time and weather | The sun at any hour (the story ran a clock), with virtual shadows and voxel light that follow it. Grown cumulus, rain and squalls, lightning, fog and haze; swell and whitecaps that follow the wind | The day clock run by the engine. Night: moon or none, lamps where people live, lanterns in lanes, the landing lamp. The six presets, squall lines 10 to 60 km long with gaps, low overcast at 300 m. A known hitch: when the sun has moved a little, single frames take 100 to 160 ms. The branch `trade-wind-sun-bake` hands that work over a few rows at a time; it builds but has never been run |
| Water | The FFT ocean, lagoon colours and depths, coral heads, the reef's surf, waves that run up the beaches, ripples, wakes and spray | Lane buoys and the clear strips to land on |
| Birds alongside | `visitors.rs`, built for the bird on 15 December to the same brief: birds come out to meet her as she comes in to an island from the open sea, enter and leave out of view, and stay half a minute | For the plane: a loose flock of about a dozen off one wing, peeling away toward the land. None join while the stone is aboard (mission 12) |
| Life and traffic | Dolphins, whales, rays, seabird colonies, and the story's canoe with cloth sails | Schooners, the steamer, whaleboats, Rex's plane, your pilots' planes, the black seaplane |
| Sound | Recorded radial engines crossfaded over the rpm; the hull's water, wind, sea, surf, lapping, forest and falls, mixed by loudness. A 1950s jazz radio plays in the seaplane | Radio crackle, rain on fabric, each place's bed, paper sounds. The music is settled for now: the seaplane's jazz is the game's soundtrack |
| Interface | Menus, options and bindings, pause, captions, photo mode, the gamepad on the Mac (`interface.rs`, `mac_gamepad.rs`) | All of the design's: the dials, radio and dock cards, paper menus, telegrams, the chart, the ledger; strings in English and French. The new title screen keeps free flight in the Goose |
| Game systems | None | Contracts, the economy, the company, the calendar, saves, story scripts, portraits |
| Platforms | macOS on the M2 Pro only (Metal, MetalFX upscaling, the DualSense read by `mac_gamepad.rs`) | Windows has never been tried. The fork's meshlet changes were made and measured on Metal only, and MetalFX does not exist on Windows |
| 30 fps | 25 to 44 ms a frame in flight on the M2 Pro, rendering 900p upscaled to 1440p | Speed comes last (the user's rule); the list is under Performance below |

## Working with the user

- Commit, and push the branch `trade-wind-0.20` to the user's own fork (`origin`, public). Open no pull
  request unless asked. In `../bevy_fft`, commit only: its remote belongs to its author.
- Nothing private in a commit: no home folder paths, no email address.
- One test run at a time, never in front of the user's windows, and none while the user plays: check
  `pgrep -lx meshlet_forest` first. That goes for builds too: replacing the program while it runs can stop
  the user's game. Never rewrite a map file or an asset the running game reads.
- Test runs must not write the player's save or options. Setting `SCREENSHOT` keeps the options unwritten.
- No change of detail, shadow or light may be noticed in flight. Judge it on recorded flights (`FILM`, then
  `pops.py`), not on stills.
- Distances the user gives are impressions ("5 to 10 m" was 40 to 150 m). Measure on their capture first.
- Judge midday against `../targets/target_midday_ridge.jpg`, for its rendering rather than its
  composition.
- Look before frame rate: the user takes a cost in frame time for quality they can see now ("optimization
  always come last"). Say what each change costs, and put it on the list under Performance.
- Only a person can judge sounds, music, how a plane feels and the gamepad's buttons. Say so rather than
  claim them.
- Say plainly what is not there yet and what was not checked.
- MetalFX is the temporal scaler, never the spatial one.
- Keep GPU recordings (`xctrace`) to a few seconds and delete them at once: on 13 December they filled the
  disk.

## Tech reference: what the engine and the code can do

For a new session: what exists, where it is, and how to try it. The engine's own changes are listed one by
one in `TRADE_WIND.md` ("What the fork changes"), with how each was measured.

### The engine, a Bevy 0.20 fork

- **Virtual geometry (meshlets) on the M2 Pro.** Upstream needs 64-bit texture atomics, from the M3 on.
  - Millions of instances grouped in cells (`MeshletCell`).
  - Voxel levels of detail where triangles cannot simplify further, and foliage that becomes a crown
    (`MeshletFoliage`), whose leaf levels dissolve into one another.
  - Instances that fade in and out with distance (`MeshletFade`), wind sway (`MeshletWind`), two-sided
    leaves.
  - Detail is chosen by an error of 2 px (`MeshletLodSettings`). Instances marked `MeshletNearDetail` keep
    half of it out to 120 m; the trees within 300 m of the sea are marked.
- **Virtual shadow maps:** one sharp map of the sun's shadows, keeping only the parts in view. Ordinary
  meshes use cascades, the far ones staggered and held.
- **Light from voxels** (`voxel_light.rs`, `trade_wind_voxels.wesl`): a map of what stands within 1.5 km
  gives the sky each point sees and one bounce of the sun, and follows the sun. Screen-space light
  (`ssgi.rs`) sits on top. The old baked light stays as a fallback (`VSM=0 VOXELS=0`).
- **A world larger than single precision:** the origin moves every 9 km of flight (`origin.rs`, the fork's
  `WorldOrigin`). Everything held at run time is in render coordinates; the map is in map coordinates,
  converted with `MapOrigin::map` and `::render`. Read `origin.rs`'s header before touching any position.
- **Atmosphere** with aerial-perspective settings (`AtmosphereSettings::aerial_view_*`). **MetalFX**
  temporal upscaling (`metalfx.rs`).

### The islands

- **The map** is `assets/trade_wind/society`: 10,898 × 5,636 cells of about 30 m, from SRTM and
  Copernicus heights. It is not in the repository. Built by `docs/trade_wind/merge_islands.py`,
  `add_leeward_islands.py`, `leeward_reefs.py` and `lagoon_depth.py`. Map coordinates (x east, z south,
  metres) come from `Dem::world_at(lat, lon)`.
- **`tahiti::Dem`** answers, anywhere on the map:
  - heights: the ground with relief below the cell size (`ground`), and the elevation model alone
    (`model`);
  - distances: to the nearest land at sea (`coast_distance`) and to the sea on land (`inland_distance`);
  - water: its depth (`sea_depth`: lagoons, passes, the outer slope), the reef (`reef_distance`,
    `reef_offset`) and surf;
  - cover: sand, forest cover and canopy height.

  It is the cheapest way to know where a plane is against the land.
- **Terrain:**
  - erosion gullies, and summits fitted to photographed skylines;
  - cliffs broken into lit blocks (`rock_blocks`), and a fine patch round the eye that blends in;
  - rivers and 739 waterfalls (`rivers.rs`, `FALLS_LIST=1`);
  - beaches that keep marks in the sand, and coral heads in the lagoons (`coral_heads`,
    `trade_wind_terrain_fragment.wesl`).
- **Vegetation:**
  - grown trees and palms, planted by place (`planting.rs`, `palms.rs`, `docs/trade_wind/grow_trees.py`);
  - streamed in cells of 64 m and blocks of 256 m out to 4.5 km;
  - crowns in clumps from 60 m, and their shade past the shadow maps (`canopy_shade.rs`).

### Sky, weather, water

- **Sky and weather:** grown cumulus (`cumulus.rs`, `grow_clouds.py`), a sea of cloud, and the clouds'
  shade and the wind's marks on the sea (`sea.rs`). Haze; rain, squalls, lightning and fog (`weather` and
  `rain` in `journey.rs`). The sun at any hour, and free flight's midday and sunset.
- **The ocean** (`../bevy_fft`, a path dependency whose commits stay on this Mac):
  - FFT waves, and a swell that follows the wind (`journey_air::Swell`);
  - whitecaps and foam, the sun's road and its glitter, lagoon colours by depth;
  - ripples 64 m round the eye (`Ripples`), wakes, and `Spray` for splashes and mist;
  - `SeaLevel`, the sea's height read back from the GPU for whatever floats;
  - waves that shoal and run up the beaches (`shore_map`).

### What moves

- **The Goose** (`seaplane.rs`):
  - arcade flight at the G-21's speeds: 306 km/h at nine tenths throttle, 323 km/h at full;
  - afloat on the real waves: taxiing, the step, take-off, a landing anywhere on water; a crash on land
    starts the flight again;
  - a wake and spray, and a cockpit view;
  - `SEAPLANE_AUTO=takeoff|land|taxi` flies it for tests.

  It is built in Blender by script. `docs/trade_wind/goose.py` makes the parametric hull, wing and
  engines, the wheels in their wells, and fine details placed by casting rays. `goose_textures.py`
  paints it, with wear and stencils.
- **The bird** (`bird.rs`, `fly` in `game.rs`, `perched.rs`) and **walking** (`walk.rs`), kept for now.
- **Creatures** (`journey_life.rs`, one system for anything alive or afloat):
  - dolphins (`dolphins.rs`: pods, leaps, ripples and spray);
  - seabird colonies drawn in a vertex shader (`seabirds.rs`);
  - the birds that come to meet you (`visitors.rs`);
  - the canoe with cloth sails (`SailCloth`, `trade_wind_sail.wesl`).

### Sound

- **Recordings** (`recordings.rs`): CC0 recordings from Freesound, cut into loops by
  `docs/trade_wind/sound_loops.py` (`fetch`, `loops`, `radio`, into `assets/trade_wind/audio`, credits in
  `CREDITS.txt`). They give the radial engines crossfaded over the rpm, the hull's water, and the sea,
  surf, lapping, forest and falls. The radio plays Kevin MacLeod's music (CC BY 4.0, credited on screen).
  All are decoded once, on a thread.
- **Synthesis** (`sounds.rs`): wind, music, the world's layers, and one-off sounds such as splashes and
  calls.
- **The mix** goes by loudness (the LUFS constants in `recordings.rs`). `SOUND_TAP=dir` writes what every
  source plays, so the mix can be measured.
- Never play an endless source with `PlaybackSettings::LOOP`: rodio's `repeat_infinite` keeps all it has
  played, 3.5 GB an hour. Endless sources are played once.

### Interface and input

- `interface.rs`: the title and menus, options (kept in `assets/trade_wind/cache/options.txt`), controls
  that can be rebound, the pause, captions with ticks toward the sound, and a photo mode (pictures in
  `~/Pictures/TradeWind`).
- `mac_gamepad.rs`: the DualSense on macOS.
- The font is Mona Sans.

### Performance on the M2 Pro (16 GB)

- Rendering 900p upscaled to 1440p by MetalFX, with both new lights. Milliseconds a frame:

  | View | ms |
  |---|---|
  | A hillside at midday | 25.6 |
  | The forest | 31.5 |
  | Standing still, the mean of ten views | 39.7 |
  | From the sea to the land at 200 km/h | 41.7 |
  | Along a coast at 130 km/h | 43.7 |

  The target is 33.3 ms. The game takes 8.8 GB of memory with the Society map.
- **For the end** (the user: optimisation comes last), with what each costs:
  - the shore trees' finer detail: 5 ms low over the forest where it applies;
  - the sun-bake hitches (above, under Time and weather);
  - fast flight along the coast: about 50 ms;
  - the summit in cloud: 46 to 61 ms.

### Tools for checking

- `FILM=frames,fps,shrink,every` writes every frame of a flight. `docs/trade_wind/pops.py` measures what
  jumps from one frame to the next, and `against.py` compares two films. This is how a transition is
  proved imperceptible.
- Stills without the window: `SCREENSHOT=path.png STILL_IMAGE=1` (`2` while the screen is locked),
  `WARMUP_SECS=45`. Add `STILL_UI=1` for the interface.
- Logs: `CAMERA_LOG=1`, `FRAME_LOG=1`, `FRAME_TIMES=1`, `GAME_LOG=1`, `SEAPLANE_LOG=1`, `VISITORS_LOG=1`
  (or `2`).

### Test switches

- **Getting into a flight:**
  - `GAME_START=free|time` goes straight into a flight; `GAME_SPOT=n` starts free flight from the n-th
    spot (5 Moorea, 6 Tetiaroa, 7 Maiao, 8 Tetiaroa's lagoon, 9 to 12 Huahine, Raiatea, Taha'a and Bora
    Bora).
  - `GAME_POSE=x,y,z,yaw[,pitch]` starts there, in map coordinates (yaw 0 north, 90 east). `GAME_HOLD=1`
    stays there. `GAME_AUTO=height,km/h` flies on its own straight ahead over the canopy, and
    `GAME_AUTO=level,km/h[,sink]` holds the height it starts from.
  - `FREE_TIME=midday` (sunset without it). `GAME_MENU=options|controls|spots|pause`. `GAME_BLUR=0`
    keeps a moving test camera sharp.
- **Cameras:** `EYE=x,y,z,yaw[,pitch]` puts the camera there, wherever the plane is (`EYE=x,+2.4,z,yaw`:
  that high over the ground).
- **Input:** `KEYS=V@30,G@40.5` presses keys at those seconds. `STICKS=right:1,0@6-9;flap:1@0-20` moves
  the pad's sticks and buttons.
- **Seaplane:** `SEAPLANE_START=water`, `SEAPLANE_AUTO=takeoff|land|taxi`, `SEAPLANE_VIEW=cockpit`.
- **Light:** `VSM=0|1` and `VOXELS=0|1` force the light either way. `LIGHT_LINE=1` shows what T shows.
  `PIXEL_ERROR` sets the meshlets' allowed error. `SHORE_DETAIL=metres` (300) sets how far from the sea
  trees keep the finer detail, 0 for none.
- **World:** `MAP=islands|tahiti` loads the smaller maps. `ORIGIN=0` fixes the origin; `ORIGIN_FLIP=n`
  switches it every n frames, as a pop test. `DOLPHINS=0`. `VISITORS=0|2`: never, or at every approach.
  `SEABIRDS=0`.
- **Listing:** `FALLS_LIST=1` lists the waterfalls, `SURF_LIST=1` the breaking beaches, and
  `PLANT_LIST=x,z` the plants near a place.
- **Sound:** `SOUND_TAP=dir`. `RADIO_CREDIT=1` shows the radio's credit on test pictures.
- **The old story** (still in the build): `JOURNEY=n[,b]`, `JOURNEY_AUTO=1`, `JOURNEY_CAM=...`. Its other
  switches are in the old version of this file.

### Where the code is

Everything is one Bevy example, `examples/3d/meshlet_forest.rs`, with its modules in
`examples/3d/meshlet_forest/`. Shaders are read at run time from `assets/shaders/`; the fork's own are
under `crates/bevy_pbr/src/meshlet/` and need a build.

| File | What it holds |
|---|---|
| `meshlet_forest.rs` | The scene, its settings and every switch of the bench (a table at its top) |
| `game.rs` | Menus' state, the flight model (`fly`), the bird's rig, starting spots, the course; registers the modules below |
| `seaplane.rs`, `recordings.rs` | The Goose: its flight, the water, its camera and cockpit; recorded engines, hull, world sounds and the radio |
| `chase.rs` | The chase camera and the turn round the plane |
| `interface.rs`, `light_switches.rs` | The menus, options, bindings, pause, captions, photo mode; switching the lights in flight |
| `tahiti.rs` | The islands: the map, the ground, reefs, lagoons, beaches, the trees' streaming |
| `planting.rs`, `palms.rs`, `canopy_shade.rs`, `relief.rs` | Where plants stand, the palms, the forest's shade, the land's fine relief and light near the eye |
| `cumulus.rs`, `sea.rs`, `sky_light.rs`, `rivers.rs` | Clouds, the clouds' shade and wind on the sea, sky light, rivers and falls |
| `ocean_fft.rs`, `afloat.rs`, `wave.rs`, `boil.rs` | The ocean's setup, the sea's height and spray, the wave at Teahupo'o, a school of bait fish |
| `voxel_light.rs`, `ssgi.rs`, `metalfx.rs`, `origin.rs`, `threads.rs` | Light from voxels, screen-space light, the upscaler, the moving origin, thread priorities |
| `journey.rs`, `journey_life.rs`, `journey_air.rs` | The old story, its creatures, its weather and the swell (rising air, the wind) |
| `dolphins.rs`, `seabirds.rs`, `visitors.rs`, `perched.rs`, `bird.rs` | Dolphins, seabird colonies, the birds that meet you, a bird at rest, the bird's model |
| `walk.rs`, `mac_gamepad.rs`, `sounds.rs`, `film.rs` | Walking, the Mac's gamepad, synthesised sound, films of a flight |

### Building and what lives outside git

```
cargo build --release --example meshlet_forest --features "meshlet meshlet_processor free_camera"
```

- `assets/trade_wind/` is not in the repository. It holds the maps, the trees, the bird and the Goose
  (`goose/goose.glb`), the recorded audio, the old story's models (`journey/`) and the caches.
- `../bevy_fft` is the ocean library, a path dependency. Its branch `trade-wind` has commits that exist
  only on this Mac: the game does not build without them.
- `../targets/` holds the reference pictures.
- The Blender scripts that make the models are in `docs/trade_wind/`: `goose.py`, `goose_textures.py`,
  `dolphin.py`, `tropicbird_ground.py`, `tropicbird_perched.py`, `props_kit.py`, `tree_kit.py`. They run in
  Blender 5.2 in the background. For the Goose, paint its maps first with plain Python
  (`python3 docs/trade_wind/goose_textures.py <maps folder>`, with numpy and Pillow), then:
  `GOOSE_TEXTURES=<maps folder> Blender -b --factory-startup -P docs/trade_wind/goose.py -- assets/trade_wind/goose/goose.glb`.
