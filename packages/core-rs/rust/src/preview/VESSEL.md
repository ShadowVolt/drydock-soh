# Preview: the other ship fights back. Read this first

FIGHT.md, FLIGHT.md, CREW.md and OUTLINE.md hold here too. Cites are `OpenShoresMain@063e763 src/lib/...`; a line number alone is of `atom/entities/actors/dasentient.cpp`; `ves`, `sc`, `mis` are `davessel.cpp`, `dasc.cpp`, `damissile.cpp` in `atom/entities/vehicles/`. The facts of a fight, with their lines, are in the wave's notes/combat.md.

**All of it is written** and joined, and its switch `fight::ENEMY` is on. No case and no recording has been run with it yet: that is the testing phase's. Off, `pick_target` takes a target that stands still alone, `ShipOrder::Attack` is refused, and none of this is reached.

**The new rules hold only against an enemy with a crew** (`Gunnery::against_a_crew`), and not wherever the switch is on: who may fire, the cloak, bodies on a beam's line, flying round the target. Before a target that stands still, and with none, all is as it was before there were enemies.

## Decisions
**One `Run`, two ships.** `Run::own` is a `Vessel`: copy, asks, ship, outside, instruments, crew, guns, damage. `Run::other` is `Other::Still(Foe)` or `Other::Crewed(Enemy)`, whose `vessel` is the same type. The user, their camera and panels, the clock and `Fight` (dice of hits, what flies, the list, the picture) are about both.
**Whoever acts for a ship** gets it by `fight::manned(who, own, other, fight)`: `World` for its people, and `Gunnery` for its guns, with the other ship in it as a `Party`. There is no other way in, and none that knows who the user is.
**Shooter and other.** `Who` names a ship; `me` is who asks, `me.other()` whom they fire at. `Field` has both parties and says whose shot it is (`by`). `By::Crew(ship, place)` has its ship, so nobody can be asked for in the wrong crew. Two rules alone go by the user: their ship is never gone, and of two ships at one place it is asked first.
**The target that stands still stays as it is** (foe.rs): no design kept, shields always powered, its second with the user's. It is one of the four behaviors.
**One posture a ship** (`Works::posture`), as an officer gives all aboard their own. `Behaves` picks it: fights on = Berserk, attacks = Offensive, fires back = Defend self. The user's crew have Defend area: they fire at what they reach and don't hunt, as today. The hold-fire switch goes before it.
**Attack has no target in it.** There is one other ship.
**The order Attack is no `Destination`:** `AtHelm::quarry` says where the ship is, now, at each thought. No waypoint is laid for it, and any waypoint comes before it (:16806-16868).
**One world.** `World::of` is called where a start is made, for the user's ship. The enemy's `Outside` is a copy of the user's seen from its own place (`Enemy::put`). The user's own crew choose a landing place by `World::uneven` (`orders::landing_site`); an enemy never lands.
**Open space alone** in version 1. By a globe nobody hunts, and a pilot with the order holds; the mission window says why (`Lacks::ByAPlanet`). Every start lies in Home's sway (107 km), so picking a crewed enemy puts both ships out of it, at rest (`Run::to_open_space`, `enemy::open_space`), and `Fight::cleared` says so in every frame. Not when both would be out already. Whoever flies back has the game's rules there. The page lets nothing slide on that way: `PutElsewhere` (between.ts) tells it from flying.
**Another start takes a crewed enemy away** (`Run::fight_moved`), as every start lies by a planet: `Fight::left` has when, the panel says so, and "Load it again" is there. A target that stands still is put at its range from the new place.
**The user's ship would be lost:** `Fight::lost` stops the fight until "mend both": what is on its way comes to nothing, the enemy's orders end, nobody fires, the user neither, and fire and acid stand still. Mending makes the enemy ready anew (`Enemy::make_ready`), where it is. Only a crewed enemy sets it.
**The enemy begins** charged, plant and drive on, its people seated by the game's own rule, its first officer with the con. Its shields are up and its sensors on only if somebody sits at them, as in the game nobody else sees to them. Its passengers are left out, as nobody sees them walk.
**All goes as in the game,** also where that surprises (`Quirk`).

## Ticks and dice
**The game has no order between two ships.** Each ship, person and missile is an atom of its own; several threads take whichever is due (atom/simulation/dttick.cpp:35-60, global/simulation/auatomticktock.h), and all throw one stream (`AuDice m_Dice`, global/core/auglobal.h:501, :1705). So any order is the game's, and ours is free to be the one that changes nothing for the user's ship:

| In a tick | The user's ship | then the enemy's |
|---|---|---|
| 10 ms | player, hands, flight, trigger | `enemy::fly`: helm, turrets, flight |
| 33 ms | its crew | its crew; then all that flies, oldest first |
| a second, by its own clock | doors, power, lifts, fire, bays | `enemy::tock`, the same |

**Dice.** Each crew has a stream (`Crew::dice`), each ship's drifts have one (`Works::dice`), all hits have `Fight::dice`. The first two of the user's ship never feel the enemy. Hits are thrown in the order they fall, whosever they are: with a crewed enemy the user's own hits fall otherwise than without, and that is the only place. The enemy's crew and works have seeds of their own (enemy.rs), as `Dice::seeded(1)` twice makes twins.
**A recorded duel** has one stream, but each throw says whose it is (`throw <who>`, -1 the ship): the reader deals them out to the three.

## Where what is
combat.md has the game's lines for each. The box's recordings are read by `fight/duels.rs`.

| What | Files | The right answer |
|---|---|---|
| Pilot and officer | `attack.rs`, `pilot.rs`, `orders.rs`, `duty.rs` | the box: `pilot/`, `officer/`, thought by thought (`attack/replay.rs`) |
| Gunners | `fight/{crew_fire,bays,guns,thrown,blast,hit}.rs` | the box: `beams/`, `gunners/`; recorded.rs as before |
| Start, end, speed | `fight/{enemy,foe,party}.rs`, `fight/mod.rs`, `vessel.rs`, `run.rs`, `ship.rs`, `crew/{mod,board,mind}.rs`, `works.rs`, `api/ops/fight.rs` | the lines; the kept walks, crews and seconds unchanged; figures by measuring |
| The app | `core-rs/src/api/ops.ts`, `renderer/preview/{fight-panel,fight-view,enemy-view,other-ship,mission-window,crew-lines,preview-mode}.ts`, `preview-runner.ts`, `text.ts` | in the window |

- **What a cloak hides** is one rule for gunners, missiles, pilot, officer and the user's scopes: `guns::cloaked_from_ft`, in floats.
- **What the crew know of an enemy** (`Mission::watch`) begins anew with each target.
- **Nobody says** `underAttack` or `inAir`: in the game they come with lost cargo or leaked fuel, and with pirates, which Preview hasn't.
- **What the user's ship tells of its shots** (`party::says_hit`, `Word::Away`) goes into its `Mission::said` beside what its crew say, with nobody's name. The enemy's is cleared each second, as nobody hears it.
- `Why::Unhurt` can't show for the user's crew, who always have Defend area.
- The user is the ship's captain, so their own beams count as the ship's as the crew's do, and set `Hittable::harmed_at` (IsCrewOrTroop, src/lib/atom/core/auroster.h:107-124).
- **A cloak that hides the enemy from the user's ship** takes it off the scopes and the marks (`Run::look`), and the page is told (`hidden`). Nearer it is an "Unidentified Contact".
- The recordings' lines on cloaks (`Line::Cloak`) are read, and no case compares them yet.
- **In the picture** a crewed enemy is drawn between two ticks as the user's ship is (enemy-view.ts). With a stage it stands in the far target with its lamps and trail, and hides clouds and air behind it by its depth; its glows leave no depth, as all effects.

## What it costs
**Measured** 2026-12-22: a native release build (16 units) below normal priority on a PC that compiled other things, five of the largest ships at hand (11 to 33 stations, 14 to 40 aboard without passengers, up to 15 turrets), each against its own double at 1,000 m in space, 3,000 steps of one tick and a frame. The app runs the same code as WebAssembly, which is slower by a factor nobody has measured here.

| | The user's ship alone | A target that stands still | A crewed enemy |
|---|---|---|---|
| A step, mean | 0.11 to 0.45 ms | 0.11 to 0.42 | 0.13 to 0.45 |
| 99 of 100 under | 0.5 to 1.7 ms | 0.5 to 1.6 | 0.6 to 1.8 |
| The longest | 9.6 ms, once; else 5.4 | 2.3 | 3.9 |
| Kept, beside the user's own | | 5 to 9 MB | 12 to 21 MB, of which 11 to 17 the design's |
| The fight's part of a frame, mean | up to 0.4 kB | 0.4 | 0.9; at most 2.2 |

**No step came to 10 ms, so nothing has to come less often.** The dear steps are those with the crew's tick, and most of it is there without any enemy. **The measuring lacks three things,** which the testing phase has: the enemy didn't fly, as hunting wasn't joined; some of its bays never fired, as its sensors were off at first (mended since); and nobody had 50 turrets in reach. A shot's cost is small beside the rest: 24 shots in 30 s made no difference that shows.

What follows was reasoned before, for a ship with `n` people, `t` turrets, `b` bays:
- **Thoughts a second:** the pilot 7 to 14 while the ship moves (:10487-10496), a gunner 2 to 3 for 2.5 s after a shot (:10510-10515), all others one in 3.3 to 4.5 s. So some `10 + 2.5 t + 0.25 n`. With 100 people and 50 turrets that is 160 a second, five a crew's tick. Each has `crew::gather` go over all others: 16,000 short looks a second.
- **Lines of sight:** a turret's shot asks two, each of both ships: at one shot in 2 s and 50 turrets a side, 200 asks a second over a whole ship's faces from both sides together, twice today's. `Seen::sight` finds the face lists near a line by an index.
- **A thought may not come less often.** The game's rate hangs on order, seat and rank alone, and on nobody's watching (:10483-10572, :23448-23465). What can be left out is ours: bones and pictures of the crew (`unseen`), light, prompts, routes, and `gather` for one who sits and has nobody to move. The game ticks a body at rest too while it sits at a console or in a turret (dacreature.cpp:982-1010), with nothing to see of it.
- **Bytes a frame:** `EnemyOut` 37 numbers and `StandingOut` 24, some 500 bytes each time, and 20 for each turret that turns: 1.5 kB with 50. The list has 40 shots of each ship where it had 40.
- **Memory:** a second `ShipAsks` with its model with every door shut, `Seen`, `Places`, and the running copy, which shares every part it can with the design the page dropped. A target that stands still keeps none of that. On two of the largest ships this comes on top of the document's own.

## Traps
- **`Foe` in a name is the still target; `Who::Foe` is the other ship,** crewed or not.
- `Party::hurt()` and `shape()` are None for a ship whose hit points can't be worked out. Then nothing meets it.
- An enemy that was destroyed neither flies, thinks nor has a second. Its waiting bays end in the next tick; what it threw flies on.
- `Told` keeps 400 shots for both ships. `last_shot` asks it for a gunner's own clock, so with two ships that shoot fast a gunner's last shot can fall out sooner. If a count shows it, the clock goes to `Guns`.
- `Run::look` makes both `sees::Target`s anew at each tick of a crewed enemy, names and all.
- A body in flight whose ship was changed for another keeps `by`, and seeks what is there now.
- `Mission::end` keeps no posture, as that is in `Works`.
- Nothing carries the people of one ship to the other, and the enemy's crew never see the user (`others` has nobody without a number): `may_leave` needs their officer.

