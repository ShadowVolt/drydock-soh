# Preview, stage 4 (you fire): read this first

OUTLINE.md, CREW.md, STATIONS.md and FLIGHT.md hold here too. **This page is about a target that stands still. For one with a crew, and for how the two ships are held since, read VESSEL.md:** where this page says `Ships`, the user's half is in `Vessel` and the target in `Run::other`. Cites are `OpenShoresMain@063e763 src/lib/...`; `davessel`, `dasc` and `damissile` are in `atom/entities/vehicles/`, `daatom` in `atom/entities/base/`, `dasentient` in `atom/entities/actors/`. All of it is in `preview/fight/`. **Written in full:** the target (`foe.rs`), what a ship has to take (`hurt.rs`), what a line meets (`meet.rs`), rounds and loads (`arms.rs`), the list (`told.rs`), the clock, the frame and choosing the target (`mod.rs`), the ops (`api/ops/fight.rs`) and their types in ops.ts. Since then all the rest as well.
**`fight::OPEN`** turns the fight off by itself. All the jobs below are written and joined, and nothing refuses by name any more.

## Decisions
**One record for both ships.** `Hurt` is hit points by system, scrambled sides, stun, fire, acid. The user's shield charge stays in `Works`, the target's is in `Foe`; `hit::Struck` brings them together. All shots end in `Field::hit`, all lines in `Field::meets`, both in the **world's frame**.
**The target keeps no design:** its sight faces (`asks.rs Seen::standing`), what says that a place is inside its hull (`foe.rs Inside`: the solids' shadows, the open hull voids and the build zones), bubble, hit points and aim point. Doors shut, gear up, shields up and full, power always enough. It stands still, level, headed as the user's ship was, at a range and bearing from it, raised clear of the ground. It never fires.
**The game's own sight test, not ray_index.rs:** a line that begins on a plane meets it there, and blasts live by that.
**The bubble** is there while any side holds. A beam goes in through a side that is down. **What flies bursts at it on every side:** short of it where the side holds, a little inside where it is down, and then it counts on that side. So with a side down the hull takes a blast only where its radius bridges that gap, half a ship's length at the bow, and a small ship takes more than a large one (measured, a recorder of the game code (not in this repository) `sides`).
**What flies goes on every 33 ms,** the server's tick (atom/simulation/dttick.h:52), and not every 10: a blocked body bursts where its tick began, so the tick's length decides how far off.
**What flies is taken as within a star's or world's zone,** as the game has it there (dasolarsystem.cpp:3805-3816). The rest of a solar system isn't ported.
**It flies as in space everywhere:** no air, pull or ground. The page says so in air.
**The user's own ship** can be hurt by its own shots, in its systems too. It is never lost and the run never ends by it.
**The hold** has every round at one quality and never runs out. An empty turret loads at the next pull. Bays and turrets begin with the crew's first choice.
**Said, not hidden:** tractor and harvester bays do nothing; bombs stay where they are dropped for 15 s. Preview names no winner.
**One stream of dice,** `Fight::dice`, in the order at `hit::hit`. Another order can't be compared with a recording.

## Read in the source since the reading of the stage
- **A blocked body bursts where it was at the start of its tick,** up to a tick's way short, as whatever is blocked counts as on the ground (damissile.cpp:530-535; daatom.h:3309-3312). In its first 50 ms alone it bursts where its way met the ship. Measured but for the 50 ms.
- **Three of the four shells (PiRa, PiBl, PiAc) give one plain, whole hit** with their first effect (daatom.cpp:6203-6245), only the second is a blast. **The ship gets it only from a shell that got into the bubble, within 5 m of its face, or into the hull** (damissile.cpp:559-577; dacapsule.cpp:1143-1156). A blocked one's goes to the star or world, and its dice are thrown all the same.
- **The blast's line to a ship's origin ends no farther than the radius from the body,** not from the burst (daatom.cpp:5936-5942). As nearly all burst at the body, it is the same; in the first 50 ms it isn't.
- **A framework's hit points are no system's** (auscreport.cpp:5819-5825) and count in the structure's (:3958-3964). `hit::drawn` and the estimate draw by the systems that are left, as the game does (dasc.cpp:3148-3152).
- A hit goes whole into one system, past its end too (audamage.cpp:171-197). The structure's and the systems' parts of a critical hit are 32-bit figures, added as the game adds them (`hit::damage`, notes in hit.rs).
- The blip stands at the aim point and shows the structure's hits alone (dasc.cpp:10219-10343).

## The picture (4.6)
`renderer/preview/fight-view.ts` draws what the frame's `PreviewFight` says; its head has how far and near go together. `fight-path.ts` has what each burst, trail, fire and smoke is made of, with the game's lines; `fight-look.ts` the shaders. The target is drawn from one record, `worker/ship-picture.ts`, made in the runner's thread while the design is open for `preview.target`.
How a beam, burst or splash looks is worked out in `fight::picture` from the list and both ships: who fires or hits pushes `Ray`, `Bang` and `Told::ended` and nothing for the page. A beam's line has to be ended in the list before the frame goes out.

## Read since
A turret fires on F and the left button (daperson.cpp:209-212, :385-389). A stunned ship's shields don't charge (dasc.cpp:4398), and it has no acceleration, engages no warp and doesn't cloak; it still turns.
