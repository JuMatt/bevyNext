# Trade Wind: the journey, as built

The design is the user's "Trade Wind — The Tern and the Canoe: Journey Design" (7 December
2026): a white tern leads a lost voyaging canoe to land, six chapters and an epilogue, no words,
no fail state. This file says how that design is realised in `examples/3d/meshlet_forest`, and
where the build is thinner than the design. It is the reference for anyone continuing the work.

## Where the code is

| File | What it holds |
|---|---|
| `game.rs` | Menus, the flight model (`fly`), the chase camera, the bird's rig. `Mode::Journey` switches the flight model to the journey's rules (stamina, lift, sink). |
| `journey.rs` | The journey's state (`Journey`), its clock and sky, the chapters and their beats (`story`), cards and prompts, saving. |
| `journey_air.rs` | Rising air: ridge lift from the elevation model, placed thermals, wave lift, the gust front, valley wind. One function, `air_at`. |
| `journey_life.rs` | Everything alive or afloat: the canoe and its crew, the flock, the bird pile, the frigatebird, flying fish, dolphins, the whales, rays, drift, the settlement of the epilogue. |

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

## Where the build is thinner than the design

Stated plainly, so nobody takes the build for the finished four-hour game:

- **Length.** Each chapter's beats exist and chain, but a chapter plays in 8 to 15 minutes, not
  35 to 45: the long legs are shortened and the canoe sails faster than a real one.
- **Crew.** Rigid figures. Heads turn to the bird and the navigator's arm rises; there are no
  looping body animations.
- **Sea life.** The whales, dolphins and fish are rigid models moved along arcs; fish boils,
  rays and sharks are drawn on the water.
- **Sound.** Wind, the bird's call and the existing music; no whale song, surf bed or theme
  written for the journey.
- **Interface.** Chapter cards and first-use prompts only; no pause arc, photo mode,
  accessibility options or remapping.
- **Free flight after the credits** is the existing free flight; the thirty signs are not there.

## What has been checked, and how

The Mac's screen was locked for most of this work, so nothing was played by hand. Checked:

- Every chapter from the prologue to the epilogue runs its beats in order and hands over to
  the next under `JOURNEY_AUTO=1`, except the end of chapter 6: there the canoe was seen
  sailing its course to the pass behind the bird and waiting when the bird flew wide, but the
  test was not run long enough to see it through, ground and the bird take its branch.
- Stills (`STILL_IMAGE=2`, 720p, no interface on them) of: the bird on the masthead; the canoe
  and crew at sea; dawn and the cloud tower in chapter 1; the pile's birds; Moorea at dawn; the
  squall's rain and gloom; the cloud's floor from above with the summits standing out of it;
  the canoe under Tahiti Iti; the glade with houses, terraces and the platform; the nest tree.
- Not looked at: the prologue's lightning, the frigatebird's chase, the dolphins, the whale's
  breach, the rays, the flying fish, the forest birds, the squall wall as it comes, the
  inside of the cloud, the flock (formation, circling in lift, leaving), the crew's heads
  turning and the navigator's arm, the cards, prompts and title, the pass with the canoe
  in it, the egg and chick on the branch. These are written and compile; expect to tune them.

## Test switches

- `JOURNEY=n` (with `GAME=1`): start in chapter n (0 the prologue, 7 the epilogue); `JOURNEY=n,b`
  at beat b.
- `JOURNEY_AUTO=1`: the bird flies itself to each beat's objective, to check the journey can be
  completed and to take stills.
- `JOURNEY_SPEED=x`: the story clock and the autopilot run x times faster.
- `JOURNEY_LOG=1`: logs each beat as it starts.
- `JOURNEY_JUMP=1` (with the autopilot): long legs are skipped.
- `JOURNEY_CAM=canoe[,distance]`, `pile` or `site`: the camera stands off the canoe, the bird
  pile or the epilogue's glade.
- `JOURNEY_HUD=1`: speed, height and the story's state as text.
- `STILL_IMAGE=2` (with `SCREENSHOT=`): the still is read from the render image, which is drawn
  even when the screen is locked or the window covered.
