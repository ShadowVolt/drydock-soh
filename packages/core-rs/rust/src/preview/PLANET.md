# Preview: the game's own planets. Read this first

FLIGHT.md holds here too: the frames, the field, the tiles, "at rest all is as it was". Cites are `OpenShoresMain@063e763 src/lib/...`: **gen** math/auterraingen.h, **globe** atom/entities/celestial/daworldglobe.cpp, **vol** graphics/auvolclouds.cpp, **sh/** graphics/resources/shaders. **All of it is written** and joined with the enemy's half (VESSEL.md). The land, look, weather and noises were compared once with the box's recordings; the picture was never drawn, and no other case has run.

**The switch** is `world::PLANET`, on. It crosses as `PreviewWorld.planet`; there is no second one. Off, the land is the old one and there is no stage, as every picture is at Simple. Where the stage or `bringClouds` fails, the page says so in its log and goes on as at Simple, or without clouds. That is also how it has to end on a weak machine. `hills`, `Land`, `lies`, `preview.ground` and the old ground shader go after the testing phase.

## The worlds
`world::ROLLED`, by HOME, MOON, OTHER: all the game rolls for a world and we have chosen. Fixed in version 1. Home looks like Earth, the other star's planet is red rock; the moon has craters, and nobody else a landform. Snow and frost, never rain.
- **The look is chosen, not rolled** (`Wanted`): a row of the biomes, a row of the earth families. All of the game's rolls are still made, in its order, so `Wanted::default()` gives the game's answer for an id, which the box can check.
- **Home is the owner's pick** of fifty the game's own code drew: number 44. Its seed and Neighbor I's were chosen by how much of the sky they cloud (weather/recorded.rs). Moon and Neighbor I have first picks of offsets and frequency.
- `Terrain::of(k)` makes a land once a process and keeps it (some 10 ms, reasoned). `Globe::terrain` is None while the switch is off.

**The start.** The field stays: flat to the bit within 1,000 ft, the land from 3,000 on, now at the land's own height at a chosen place. `Terrain::level_place` and `deep_place` have the rules and find it. The answers are written in: `START_ON_LAND`, 5 ft over the sea with the sea ahead, and `START_AT_SEA`, over 1,629 ft of water.

**Landing.** Other places are level nowhere. In the game a pilot asks the slope alone (daworldglobe.cpp:15197-15316). Ours also asks `World::uneven` for the ship's reach against what its gear takes (`Ship::gear_takes`), and takes the least uneven place where none will do; `orders::landing_site` gives a zone up after 64 level or 400 dry places, as all of it is asked in one thought. `go_down` asks nothing again, as it is flown over that site alone.

**Craters** come last in `Terrain::high`, so all have them alike: people, the ship, tiles, normals. 16 of 220 to 1,090 ft in radius, strewn by our own dice within the game's bounds (augeologicalfeature.cpp:1132-1147).

**Asks cost** 4 to 6 µs each (reasoned). `heights` is one, `surface` and `normal` three. Ask for a normal only where it is used.

## A tile's corner
Position, normal and UV as before, and `corners`, three floats: **feet over the sea's level, growth 0 to 1, snow 0 to 1**. In place of `lies`, which is empty then. The band, the picture, rock on slopes, sand and grass are the shader's to choose at each pixel. The bands (`Bands`), colors and the sea come once a world in `PreviewGroundLook`. Normals come from the tile's own heights and one row round it (`patch_on` says how edges match).

**Rims and shores** (ground/creases.rs). A crater's rim is a true knife edge, in the game too, and the land begins far flatter than the sea's floor; a grid's corners meet either line by chance alone, which makes a tooth in every cell. So the faces that such a line crosses are cut along it. No corner moves and the height function has no part in it. The new points come after the 33 x 33, and such a tile has faces of its own (`PreviewGround.parts`, `faces`) in place of a list of `cuts`. A new point is worked out from the two ends of a side alone, in one order, and beside a coarser tile from the coarser one's ends: any other rule opens gaps. On a rim there are two points at one place, with the normal of each side; on a shore `corners` and `sea` are 0 to the bit.

**The ground's thread:** `worker/ground-worker.ts`, a core of its own, no run. Each ask carries `PreviewWorld.made`, the setting and the ship's lowest point, of which `World::of` makes the very same world. So nothing is handed over when the ship starts elsewhere, and an answer of an old start falls by its number (`FlyingWorld.ground`). Messages: `shared/ground-protocol.ts`. If it is lost, Preview ends as when its own thread is.

## From space, and the water
- **Out of the air the game draws another planet:** no water and no near ground, but one globe with a baked picture (globe RenderNearGlobe, CreatePlanetTexture; sh/GlobeFlora, NearGlobe). Its sea goes by depth, dark navy but for the shallows; its land has no rock on slopes, no dry sand and no patches; over both lies the air's color (`veil`, DrawFarTint). We bake nothing: the ground's shader works out the same terms at each pixel (`afar`, 0 at .9 of the air's height, 1 at 1.3), lifts the sea's floor to the sea's level, and the sea's own surface isn't drawn. A globe without air keeps its near look.
- **Heights near the sea's level cross from corner to pixel as roots** (`BENT`, in the ground's and the sea's shader alike), so `vCorner.x` isn't feet: `unbent` gives them. The sea counts .6% nearer than it is, as the ground's straight faces stick out of it.
- **Noises made in a shader have no smaller copies.** In the sea's each octave goes to its mean before it is finer than a pixel (`soft3`, `layered`), and no threshold is narrower than one (`step3`).
- Otherwise than the game: the sun's disk on the water is softer, and the more so the farther; the surf has soft edges and a grain; the largest ripples go where a pixel is wide.

## The far scene
`far-stage.ts`. **All that is far hangs in `FarThings.group`,** in the ship's frame, and nobody cares where that is drawn:

| Who | Adds | Order |
|---|---|---|
| aboard-light.ts | the sky | -101 to -70 |
| flying.ts | for each globe, far ones first: air, ground, sea, and a place for its clouds | from -70, four each |
| flying.ts | specks, the tunnel | -30, -29 |
| clouds.ts | balls and spheres | the globe's fourth place |
| fight-view.ts `far` | target, bubble, the far half of the effects | -45 on, -25 |

`round.group` keeps what is drawn among the ship: near tiles, trail, near effects, a target that is nearer than the ship is long. FightView moves the target and its bubble between the two by itself.

**One of two ways to draw it.** Simple: the group lies beside the ship and goes to the canvas in one call, depth cleared after it, as before. Else: `Viewport.render` calls `Surroundings.before`, the stage draws the group into its target, the passes follow, and the canvas's first object is the finished picture (order -200), then the ship.

**Depth:** one projection for all far things, no far plane, z = w - 2 `farNear`; read back it is 1 - near / distance ahead (`FAR_GLSL farOff`; the game's `depthP` goes). `farNear` is .4 of the way to the nearest ground, 1.6 ft at least. Off by .3 ft at 3,000 ft and 30 at 30,000, reasoned.

**The order,** the game's from within (vol, globe:5766 on): far things, the clouds' shadow, second air, clouds, haze. `PASS` has the numbers. Our shell of air is drawn with the far things, behind the ground: the same, as the shadow leaves the open sky alone. **One thing is not the game's:** before a cloud the haze ends at the cloud (`Clouds.cover`: how much it hides and its mean distance, which the history keeps). The game's goes on to what stands behind, and draws the planet's edge across a closed bank of clouds. With less haze before them the sunlit tops would be one flat white, so for an eye above them their light is toned as it is laid over the picture (`UP_FRAGMENT`, `toningAt`); from below and within it is the game's.

**The view from above** is one of the main ways to fly, so it has all that the eye has. The hole in the sea is there only while the one looked down on is under it. Clouds stay, with a gap before the ship while they lie between it and the eye (`gapAt`, `GAP_GLSL`); the game leaves all of them out.

**Who owns what:** the stage alone makes whole-size targets and passes on the picture; a pass owns its smaller ones and what it keeps from the picture before, and lets go at `forget`. The game's names stay for uniforms.

**Everything a pass reads is by one globe,** the nearest, in **its own frame**, feet from its middle (`FarView`; the weather goes by latitude and longitude). Other globes keep haze by corners, and clouds as a ball. `view` is flying.ts's to write; null between the stars, and then there is no stage.

**Near tiles with a stage (P4).** For an eye outside, tiles near the ship are drawn again among it, and would lack shadow, second air and clouds. So: ground writes its depth and no color, before the ship, as its picture is there already. That needs the far things' near plane at the true distance and not at `NEAR_FT / 5`. A tile with a sea is drawn again in all its colors, ground and water, only where something may show through the water: about a ship that reaches below the sea's level, and about an eye less than 60 ft over it, for one who swims (flying.ts `coloredAgain`). These few lack shadow, second air and haze.

## Numbers that air and clouds read
- **Air** (`AirUniforms`): FillAir and FillLights, P4 writes them once a picture, the march reads the same. Under water (`FarView.wet`) no pass has anything to do: every `wants` says no.
- **Weather** (`PreviewWeather`): 10 cells round for each 100 m of radius, 5 from pole to pole (640 x 320); two logarithms a cell, the south pole's row first, longitude 0 on the left edge. On the card as half floats. It stands; two offsets run with time (`runs`, turns a second). No wind, no storm.
- **Noises:** 96 cubed and 64 squared, byte for byte. Their thread, `worker/clouds-worker.ts`, answers once a page. The scatter needs the blue one: `Clouds.blue`, and until that is there it has none and goes on.

## The three levels, and the two kinds of clouds
`planet-level.ts`. flying.ts asks `LevelKeeper` once a picture, `FarThings.at` says what it gets, and hands that on:

| | Full | Medium | Simple | Asked in |
|---|---|---|---|---|
| A target of its own | yes | yes | **never** | `FarThings.at` |
| New clouds | march at half the screen | at a quarter | the old ones | `Clouds.follow`, `FarPass.wants` |
| Their shadow | yes | no | no | the shadow's `wants` |
| Second air, with the new clouds alone | yes | yes | no | its `wants` |
| Old clouds | a pass, whole size | the same | spheres | `Clouds.follow`, the flat pass's `wants` |
| Haze | by pixel | by pixel | by corners | flying.ts `draw` |
| Bumps, finest grain | yes | no | no | `GroundOf.level` |

**Old and new** are the game's own two (its CloudMode 0 and 1, auglobal.cpp:265-268): the setting `previewClouds`, Old by default, by the owner's choice; the game's is New. Old is DrawClouds 1, one bare shell where the new ones' floor is, moved by the same map. With it the game draws neither the second air nor a shadow (daworldglobe.cpp:5583-5600); the first air and the haze stay. Two things are ours: the haze ends at the shell, and in the view from above the clouds stay but for the gap, where the game leaves all of them out.
- The near globe's shell is a pass after the haze (`PASS.flat`), each pixel with its own haze to where it is. That is the same as one haze that ends at the cloud, and needs nothing from the haze's pass. Other globes, and all at Simple, have a sphere among the far things.

**`auto`** starts at Full and only goes down, by the page's time from picture to picture and the card's own for the stage's part (`card-time.ts`): over 20 ms for long enough, 36 on a screen of 30 a second. How quick the screen is, is kept for the page (`SCREEN`) and first seen while it waits for the shaders. With the new clouds: Medium, then the old clouds, then Simple. Another choice begins again from the top.

**Both change in flight.** Simple and the others have different programs: until the other set is built (`FarThings.ready`), the pictures stay as they are. The user's own choice is a setting (`previewPlanets`); its row in Preferences is there only with the switch on, which the build reads out of world.rs (vite-core.ts `planetSwitch`).

## Where the right answer comes from
| Part | Source | How it is held to it |
|---|---|---|
| gen | gen:57-552 | the box: `Make`'s numbers, height, moisture, growth at 2,000 places a style, to 1e-6 ft |
| Craters | augeologicalfeature.cpp:1234-1272 | the box, else by hand at 0, .1, 1 and 1.1 radii |
| Look, bands, sea | globe:60-691; daworldll.cpp:4075-4150, :4752-4768 | the box, for ids; `Wanted` by hand |
| Growth, snow | globe:10510-10645; daworldglobe.h:1298-1339; daworldll.cpp:3932-3943 | the box, else by hand |
| Ground shader | sh/H_TerrainLook, H_Land, TerrainLitFlora.f; numbers dasolarsystem.cpp:2625-2696 | the lines; by eye |
| Air, haze | vol:1217-1435, :1605-1671; sh/VolCloudScatter, H_VolCloudAir, H_VolCloudLight, AtmScatter | the lines; by eye |
| Weather | atom/core/auweather.cpp; globe:4619-4708, :5216-5298, :7853-7889 | the box |
| Noises | vol:93-149, :696-781 | the box, byte for byte |
| March, shadow, history, ball | vol:1139-1160, :1403-1435, :2836-3095; sh/VolCloud* | the lines; by eye |
| Tiles, thread, stage, levels | ours | cases beside them; by eye |

The recordings are in the wave's folder `planet-box`, whose README has their forms. Two picture means that no world of ours uses and 113 of the weather's logarithms are known to be off, and stay so.

## Where what is
| What | Files |
|---|---|
| Land and worlds | `land.rs`, `world.rs` |
| Tiles | `ground.rs`, `ground/creases.rs`, `api/ops/ground.rs`, `ground-worker.ts`, `ground-protocol.ts`, `ground-link.ts` |
| Coloring | `land_look.rs`, `ground-look.ts` |
| Far scene, air, levels | `flying.ts`, `flying-look.ts`, `far-stage.ts`, `air-look.ts`, `planet-level.ts`, `aboard-light.ts`; the setting in ipc.ts, settings.ts, prefs.ts, text.ts |
| Clouds | `weather.rs`, `cloud_noise.rs`, `api/ops/clouds.rs`, `clouds-worker.ts`, `clouds-protocol.ts`, `clouds.ts`, `cloud-look.ts` |

## Traps
- **three encodes nothing into a target:** a material of its own kind (the other ship's) writes linear values there, where the canvas gets stored ones. other-ship.ts now encodes by itself, the same on both; another such material among the far things must do so too. A clear color is turned to linear as well: give `nothing` as if it were linear.
- three resolves depth with 4 samples only when the target has a `depthTexture` and `resolveDepthBuffer`. Tried with 0.187 on one card (D3D11): right. An edge pixel has the depth of one of its samples, and the color of all.
- three keeps a material's `uniforms` from when its program is built: another object put there later does nothing. So `far` and `air` of a pass are the same objects for the whole run.
- three only logs a program that doesn't link. The stage listens (`debug.onShaderError`) and gives up, else a pass that replaces would leave rubbish.
- The sky's bake draws into targets of its own from inside the far things' drawing (sky.ts `watch`). It puts the target back.
- gen takes offsets as **floats made doubles**, and `(int32_t)(xoff*100.)` cuts. The gradient's octaves are turned back once each (`RotateT`).
- A normal must be the same from both sides of a tile's edge, over the cube's edges too.
- The kept walks begin on the field and in the sea: their numbers may not move by a bit.
- Two cases know the old land and ask for it by `World::of_with` (the normal by its heights in world.rs, the finest faces in ground.rs); they go with it.

## With the other ship
- **One `World` for both ships.** `World::of` is asked where the user's ship starts, and by the ground's thread for the same two numbers; the enemy's `Outside` is a copy of the user's.
- **A fight with a crew is in open space,** some 130 km and more from its middle by Home, in the same world. Home is the nearest globe there and still large enough to go by, so there is a stage; its clouds are the ball, as the march has ended by then. The near plane goes by the target (`Shown.nearest`).
- **A ship that is put elsewhere in the same world** sends no `world`. `PutElsewhere` (between.ts) tells the page, and the trail, what flew and the measuring of late pictures begin anew.
- At Simple the target hangs in the far group beside the ship, as it did before there was a stage.

## Known and left
- A ship in a cloud stands clear of it, and no cloud's shadow falls on it. Bursts and beams before a cloud are covered by it: they leave no depth. Fights are in open space in version 1.
- Left out: every landform but craters, mineral tints, plants, city lights, storms, wind, the ambient shade near by.
