# Turrets: the decisions every writer shares

A turret is one part to the game and two things to its builder: a gun outside, and a gunner's place inside. This page has what the three jobs share. The signatures are in the files named here; a wrong one goes to the controller, not round it.

| Files | Job |
|---|---|
| `build/turret_builder.rs` (edits, points, questions), `checks/turret_fire.rs` (pose, shots, sweep), `checks/diagnostics_turret.rs`, `api/turret.rs`, `packages/core-rs/src/api/turret.ts` | 1 |
| The Turret menu, the panel, its marks and drags; the gunner in Interior | 2 |
| The map in Systems; Claude's tools | 3 |

## What the part stores
- One mesh for each **state**: 0 **Base**, 1 **Gun**, 2 **GunnerScreen**, 3 to 22 the firing and reloading frames, which the game never shows on a ship (OpenShoresMain@063e763 src/lib/atom/core/auschelpers.cpp:315-318).
- Its points: base pivot and axis, gun pivot and axis, muzzle and firing direction, the sight, the gunner's place and facing, the posture, the module. The four pivot limits are stored and never read. Drydock keeps them and shows them nowhere.
- So a turret has **no record in the companion**. What the page shows comes from `turretInfo`, asked again after each edit.
- Meshes and points are stored as drawn: turn 0, tilt 0.

## Words and units
- x is starboard, y the bow, z up. Feet. `turn` and `tilt` are **radians**; a name that ends in `Deg` is degrees.
- `turn`: the gunner's heading in the ship, 0 facing the bow, right-handed about the **base axis**, free all the way round. `tilt`: their head's, right-handed about the **gun axis**, a quarter turn up and down.
- **As drawn** is what the file has; **manned** is once somebody sat down and looks straight ahead. To the user the second is "when someone sits down here".
- `Way` ('forward', 'port', ...) is the ship's side nearest to a direction. Sentences are the page's and the tools' own; `facts.problem` and refusals are shown as they come.

## The points
- **The gun axis is firing direction × base axis**, of length 1. That keeps the gunner's view the right way up against the base, and lets crew aim (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21424-21443, src/lib/atom/entities/actors/dasentient.cpp:4744-4789).
- One rule, `changed_points`, for the edits and for marks under a drag:
  1. `gunAxis` given: that line. Of its two ways the one whose view is upright against the base, and as given where neither is.
  2. `gunAxis` null: worked out.
  3. `gunAxis` left out: as it is while base axis and barrel keep their directions. Else worked out again if it was the worked-out one before the change, or if the old line would now run along the barrel; else the user's line stays and only its way is chosen again.
- No answer (`gunAxis: null` in an answer) when the barrel runs along the base axis. Then the user has to pick a line. `makeTurret` refuses without one, and so does a `setTurretPoints` that would lose it.
- A line is picked with `gearHinge(design, part, elements)`. It takes any part with faces, and of a turret its base and gun as drawn. It gives `{ at, axis }`: for the base that is `{ basePivot: at, baseAxis: axis }`, for the gun `{ gunPivot: at, gunAxis: axis }`. **`axis` has no sense of its own there:** for the base take the way nearer to the base axis it has now.
- `sight` null means the muzzle, and moves with it. One that is stored stays where it is.

### What is proposed (`turretDefaults`)
| Point | From |
|---|---|
| Which part is the gun | The longest for its thickness, when it is at least twice as long as thick and there are two parts or more. Else the one farthest from the hull |
| Base axis | Upright; up when the base is over the middle of the hull above and below it, else down |
| Base pivot | The middle of the base's box |
| Barrel | Along the gun's length, square to a ship's axis when within 10 degrees of one; the muzzle is the middle of the end farther from the base axis |
| Gun pivot | On the barrel's line, at the middle of where gun and base overlap, or at the gun's near end |
| All base, no gun | It fires forward from the base's front |

### Worked examples (cases for the testing phase)
Level head; the first two drawn forward, +y.
1. Base axis +z, seat facing port (-x): the gun points to port.
2. Hung below, base axis -z, the same seat: it points to **starboard**. Its gun axis is -x.
3. Base axis +z, drawn aft (-y), seat facing aft: it points forward.

## The edits
- `makeTurret(base, { gun?, points?, module? })`: Mesh and Hull parts, as `makeGear` takes them, with their panel lines and decals. `points` changes what is proposed, so it can be all of the points or one. The turret takes the first part's group and a free id. Refused: other types, a part that is taken out of gear, a placed prop's, a room's own.
- **Making and dragging:** Make first, then amend that step with the whole set of options, as the gear panel does. Before Make, and while a mark is dragged, only `changedTurretPoints` and `turretPose` are asked: they make no meshes.
- `setTurretGunner(id, { on?, at?, facing?, posture?, screen? })`
  - `on`: a click on a floor. The gunner goes there at the height the posture takes (a seat's 20 in, or 0) and the screen stands before them at a new station's distance. The way they face is `facing`, else the way they faced, else the bow, which leaves the gun as drawn.
  - `at`: the gunner alone, by their own place, as `setOperatorPlace` does; a stored facing moves with them.
  - A turret without a screen gets one with any of these.
  - A new posture lifts or lowers them, when they were at the old one's height over a floor.
- `setOperatorPlace` takes a turret and does the same as `at` and `facing` here. Interior's figure and grips go through it.
- The set (seat, console) stays, as a station's does. `moveTurretPiece(id, 'gunner', m)` brings it along.
- `takeOutTurretPiece` leaves the state in the turret **without faces**; the points stay. `useAsTurretPiece` puts parts in; a shape that was there comes out as a Mesh part, so nothing is lost and nothing is refused for it. A turret that never had a gun (no Gun state at all) gets the points proposed for this one.
- There is nothing to put back by itself and Finalize refuses nothing: a check names a piece that is out.
- Linked copies are unlinked and live symmetry ends for the parts that go in, with a note. A mirrored turret is `model/transform.rs`'s work, as before.

## Showing it
- `turretPose(id, { turn, tilt })` gives `starts` and `matrices` for `placedRuns` (`ship-scene.ts`), over the drawing of the **whole part** (no state). The runs are in the order the view draws them, which is the order of the file, so **don't take run 0 for the base**. The last run is what stands still.
- Unmanned is `{ turn: 0, tilt: 0 }`, manned `{ turn: info.manned.turn, tilt: 0 }`.
- The ring goes round `basePivot` about `baseAxis`; the arc round the gun's pivot **where the base has carried it**: `matrices` of the gun's run move a drawn point there.
- `TurretDefaults` and `TurretInfo` give parts and points, never sentences.

## The sweep
- `turretSweepSteps(design, id, state?)` in a thread of its own (`fit-run.ts` is the pattern): the map at 6 degrees, then at 2. Stop and any edit end the thread. States: left out it is Flight, gear up and doors **shut** (`FLIGHT_STATE` has them open); `LANDED_STATE`, and `{ doors: 'stored', gear: 'stored', canUnlockDoors: true }` for As stored.
- It throws `facts.problem` when that is set, so ask `turretInfo` first.
- `cells`: 0 clear, 1 hits the ship, 2 crew hold fire. `player.clear` counts 2 as clear. `far` is from the muzzle.
- The game tests a shot against the ship as stored, the turret's own base and gun in their drawn pose among it. So a turret can be in its own way, and is then named like any part.

## The checks (`checks/diagnostics_turret.rs`, called from `play_diagnostics`)
| Id | Level |
|---|---|
| `turret-no-screen`: nobody can man it | Warning; a note for one that is all base, which may be decor |
| `turret-piece-out`: its base or gun is there without faces | Warning |
| `turret-shots-unknown`: its points don't say where shots go, in `facts.problem`'s words | Warning |
| `turret-unused-frames`: firing or reloading frames and their size; repair `clear-turret-frames` | Note |

## Where the plan is done otherwise
| Plan | Here, and why |
|---|---|
| `makeTurret({ base, gun, points, module })` | `makeTurret(base, opts?)`, as `makeGear(ids, spec?)`: ids then pass the usual checks |
| `turretDefaults(base, gun)` | `turretDefaults(ids, gun?)`: it also guesses which is the gun |
| Nothing for marks under a drag | `changedTurretPoints(points, change)`, so the rule for the gun axis is in one place |
| A click on a floor through `at` | `on`, apart from `at`, which is the body's own place as for any operator |
| Use as Gun while there is a gun | The old one comes out |
| `turretPose` gives two runs | Three: what stands still has one of its own |
