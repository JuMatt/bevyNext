# Trade Wind: the journey, as built

The design is the user's "Trade Wind — The Tern and the Canoe: Journey Design" (7 December
2026): a white tern leads a lost voyaging canoe to land, six chapters and an epilogue, no words,
no fail state. This file says how that design is realised in `examples/3d/meshlet_forest`, and
where the build is thinner than the design. It is the reference for anyone continuing the work.

## The design was updated on 8 December 2026: what is still to build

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
- [ ] The wind made visible: spray off crests, streaks on the water, canopy, sails; asking the
      wind (hold look); the gust when off course; taken away in squall and cloud
- [ ] Something every few seconds: flying fish ahead of a fast bird (caught by flying through,
      a chime), wild birds joining within 30 m, foam lines and cloud rows with lift, lift off
      the canoe's sails, its bow wave a crest
Phase 2: chapters 1 and 2 rebuilt short (sections 7, 8)
- [~] Prologue and chapter 1 beats (ends at the cloud tower; no gate)
- [~] Chapter 2 beats (gate: three birds joined; the pile streams downwind to Maiao)
Phase 3: chapters 3 to 6 and the epilogue against sections 9 to 13
- [~] 3 (pass rehearsal with a waiting canoe, five then four more birds, camp fires)
- [ ] 4 (no prompt, no objective; the call unanswered)   - [ ] 5   - [ ] 6 (torn sail, sets at the pass)
- [~] Epilogue (look and call only; the valley moves on when looked back at; credits)
Phase 4: interface (section 16) and free flight (section 13)
- [~] Title on live sea; pause arc with chapters to replay; cards 4 s (seen in stills, no key
      pressed yet)   - [ ] call ring
- [~] Optional aids: the stamina arc and prompts always on are built; the options for lift
      streaks and answer ticks exist (`GameSettings::aid_lift`, `aid_answers`) and wait for
      what draws them (answers: `Captions::push` with a place draws the tick)
- [~] Accessibility: flap toggle, captions, less field-of-view change, remapping with two
      one-handed layouts are built; `assist_level` and `calm_passes` are options the flight
      and the passes have yet to read
- [~] Photo mode   - [ ] free flight after the credits with the six skies, the flock, the signs
Phase 5: music in layers (section 17)
- [ ] Surf layer, theme (first, complete, full), call in harmony, flock voices, lift tone,
      drum pulse by the canoe, strings at the reveals, silence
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
Open in the design itself: the summit (the model tops out at 1,836 m; Orohena is 2,240 m).

## Where the code is

| File | What it holds |
|---|---|
| `game.rs` | Menus, the flight model (`fly`), the chase camera, the bird's rig. `Mode::Journey` switches the flight model to the journey's rules (stamina, lift, sink). |
| `journey.rs` | The journey's state (`Journey`), its clock and sky, the chapters and their beats (`story`), cards and prompts, saving. |
| `journey_air.rs` | Rising air: ridge lift from the elevation model, placed thermals, wave lift, the gust front, valley wind. One function, `air_at`. |
| `journey_life.rs` | Everything alive or afloat: the canoe and its crew, the flock, the bird pile, the frigatebird, flying fish, dolphins, the whales, rays, drift, the settlement of the epilogue. |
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
  fins, and breach with white water; **dolphins** beat their tails through each leap.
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
- **Sea life.** Whales and dolphins move tail and fins on rigid bodies; fish boils and rays
  are drawn on the water.
- **Sound.** All synthesised (see above); no theme written for the journey, no voices.
- **Interface.** Built (see "The interface" below) but never operated by hand: the call's
  ring, lift streaks and the answers' ticks are not drawn yet, and two options (hold height,
  calm reef passes) are not read yet.
- **Free flight after the credits** is the existing free flight; the thirty signs are not there.

## What has been checked, and how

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
  `cache/journey.save` (`journey::reached`).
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
  arc as if the journey had come to chapter n.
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
  even when the screen is locked or the window covered.
