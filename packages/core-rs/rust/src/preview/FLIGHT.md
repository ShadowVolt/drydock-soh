# Preview: the ship flies. Read this first

STATIONS.md, CREW.md and OUTLINE.md hold here too. Cites are `OpenShoresMain@063e763 src/lib/...`; `davessel`, `dasc` are in `atom/entities/vehicles/`, `daatom` in `atom/entities/base/`, celestial files in `atom/entities/celestial/`. All of it is written: the world (`world.rs`), its ground in tiles (`ground.rs`), the frames (`frames.rs`), the outside asked from a flying ship (`outside.rs`, `around.rs`), carrying (`run.rs ship_went`), the three views (`camera.rs`), the tick (`flight.rs`) and the helm (`helm.rs`), the ops, and the picture (`renderer/preview/flying.ts`). While `stations::OPEN` is false, nothing flies.

## Decisions
**Two frames.** Everything in Preview is in the ship's frame, in feet, those outside included. The world has one of its own, that the ship began in: origin on the ground (or the sea) under the start, y ahead and north, z up. `Lies` (place, attitude) is the one link; `Motion` has it, `Outside.lies` is its copy for whoever asks. `speed` is in the ship's frame and turns with it, as in the game; a rocket's and a dead drive's keep their way, which is `helm::turned`'s and `leveled`'s to do.
**One way the ship moves:** `Run::ship_went(step)`. A `Step` is a move and then a turn, in the frame before it. The ship goes on by it, and the user, the crew, their last camera and place go back by it. Those aboard aren't touched, and their surroundings aren't asked anew, where the game does it for all of them each tick with the same answer. In and out of a globe's shell of air everybody's are, and they are set going, as the pull changes.
**In a tick:** player; user's hands (`helm::hear`); `flight::tick`; crew; seconds. All after the flight has the new places. One who steps out keeps the ship's speed, one who comes in loses it (`motion.rs`). They don't get the speed of its turning, there as here.
**Heights are levels:** `dot(place, up)`, from the ship's origin (`Spot`) or the world's (`Here`). A hang is a difference of two. Where up is z a level is the z to the bit. `Outside::at(place)` is for people, `World::here(place)` for the ship and its needles.
**The land is the game's own** (PLANET.md), and `World::heights` the one place that says how high it is. `world::hills`, the land before it, is there while the switch `world::PLANET` is. The page draws tiles of it (ground.rs): `World::ground_for` picks them for an eye, whole at every moment and without a gap, and `World::patch` makes each. The page works out no height of its own.
**Two ways in for a pilot,** one record: `helm::hear` the user's held keys, `helm::obey` a crew pilot's `Orders` (angles still to turn, throttle, thrusts, brakes, set outright). `Controls::pilot` says who. By the source a crew pilot's thrusts and brakes do **not** lapse while they have the helm (davessel.cpp:17322-17325); the user's do after 20 ms, with nobody there after 250, two steps a tick. A turning key takes 500 ms to its full strength. A thrust key held at its most falls off it and climbs again, as in the game (`helm::push`). A pilot asks the world by `Outside::up` (pitch and roll), `ground_z`, `place_of`, `over`, `landing_under`, `Sway`; the pilot themselves is another job's.
**Too fast** warns and counts, in `flight::strain_second` alone. Nothing is ever damaged, slowed or lost by it.
**A cold ship** is held where it was put until its drive has worked once (`Motion::drive_has_worked`), then the game's rules hold for good.
**Choosing a setting,** the same one too (`again`), puts the ship at its start with nothing thrusting, no FTL drive engaged and no mission. `Outside::setting` is where the ship is by now, `Choices::setting` the start.

## At rest all is as it was
The kept walks must not change by a bit. So:
- The start has a **field**: within 1,000 ft of it the ground (in Water the sea) is the plane z = 0, returned as that and not worked out, and up is exactly z; by 3,000 ft it is the ball. The ball falls 24 ft in the first 1,000.
- Over the field **people** have the air .5 and the pull 32 up to 1,500 ft; the ship has the true figures by its height.
- Ground more than 500 ft below isn't there for people or `ground_z`: so Air and Water still have none. The ship's own rules ask `World::here`.
- The start's place is `-lowest` to the bit, the attitude the identity, each star's place counted from the start, so `to_sun` is the old one.
- A move without a turn multiplies no matrix. Settling on the gear (`find_the_ground`) goes by `ship_went`, with the old rule of who is told.

Three things differ on purpose, none in a kept walk: one who drops out of a ship low over the ground goes on outside (`holds`, 100 ft); the camera from above; the start asked for and not to be had isn't said again at each other choice.

## Numbers
| | Value | From |
|---|---|---|
| Home planet | 6,400 m (20,997 ft), pull 32 ft/s² at the sea, by the square of the distance | audef.h:1371-1386, :1528; daworldglobe.h:250 |
| Its air | .5 at the sea, straight down to 0 at 1,500 m | audef.h:1288; daworld.h:330-346 |
| Moon | 2,400 m, pull 12, **no air, no sea**: under 2,900 m a globe has none. Its shell of 1,500 m still counts as atmosphere: it pulls, the ship has gravity inside, and no speed is unsafe | daworldglobe.cpp:2214-2230, .h:520; daatom.cpp:3968-3972 |
| Its distance | 34,600 m from middle to middle, the second of six orbits; the game takes any | audef.h:1349-1367; daworldsphere.cpp:916-975 |
| Whose sway | Moon 7,900 m, planet 107,400 m, star half a system, 5,316 km; beyond that between, by the nearest star | daworldglobe.cpp:18164-18191; dastar.cpp:71; dasolarsystem.cpp:3672-3737 |
| Home star | G2, 1 au (859 km) off, .115 au in radius | dastar.cpp:262-272, :3499; audef.h:1354-1362 |
| Other star | K0, pale orange, **one parsec** (106,326 km) off; planet of standard size at .75 au, its habitable orbit; no moon | dastar.cpp:774-790, :6197; dasector.cpp:205-352 |
| Light, warp n | 177 km/s; n x 886 km/s | audef.h:1500-1514 |
| Between the stars | 120 s at warp 1, 12 s at warp 10. The drive is hot 49 s at a time, so at warp 1 it takes 3 engagements | the same |
| Starts | Ground: on it, 75 m over the sea, the coast 2 km to starboard. Air 300 m. Space 6,500 m, 5 km over the air. Water 30 m down, 640 m deep, at another spot | ours |
| Land | PLANET.md, The worlds | the game's |

**Nothing goes round anything,** and no globe turns. Moon, stars and the sun's height are the same at every start, so Water is another hour of another day. The names (`Example`, `Neighbor`) are drafts.

## How both hold: places far off and steps of a hundredth of a foot
Doubles, one frame, no moved origin. One can be told from the next at 4e-12 ft by the planet, 6e-8 at the other star, 3e-7 a billion feet out; the smallest thing any rule asks is 1e-5. So **passing from star to star is no event:** `World::rules` answers another star past the middle, up points away from that one, its light falls, and no number changes. (The order had a place as a system and a point in it, as the game has; that is needed for the game's galaxy, not for two stars, and it would add a hand-over in the middle of a warp.) `World::star_of` gives the system of a place to whoever wants it.
People aboard have places of their own ship and no part in this. One outside is moved by the step while within 10,000 ft of the ship, farther off by their place in the world (`frames::Gone`); one who stays where they are has it worked out from the spot they stand on each time (`Stayed`), so nothing adds up over a long flight. The page keeps doubles until the eye is taken off (`flying.ts`).

**The sky from each star:** the baked stars are the same everywhere, as they are parsecs of the game's galaxy away. The star whose system one is in is the sun, drawn by its true size (`radius` by distance; now a fixed .115). The other is a point among the near stars, in its true way (`starsSeen`), and grows into a sun as one comes. No wormhole falls out of the record; none is there.

## Order of the tick
In `flight::tick`, with what each step is ported from: lapsed by a step, held at start (ours), woken, leveled to the ground, sped, limited, moved, rested, turned, lapsed by a step again. `frames::Step::then` joins the leveling, the move and the turn. FTL's clock is `works::second`'s (job 3.1, there): it stops the ship as the drive goes cold; `limited` only asks `Ship::ftl_hot`.

