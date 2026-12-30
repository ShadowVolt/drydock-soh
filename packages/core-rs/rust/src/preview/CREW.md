# Preview, stage 2 (the crew): read this first

OUTLINE.md holds here too. Cites are `OpenShoresMain@063e763 src/lib/...`. The clock, the frame, the order stack, the log, the list and the crosshair are written in full; the rest refuses by name (`later!`, `to_come!` in ../given.rs). **`board` refuses first, so `Run::enter` does, and nothing that stops by name is reached.**

## Decisions
**One clock for what is written, another for the picture.** `World.now` in a crew tick is the run's time (40), so no time runs back; the tick is stamped with when it was due (33), so the picture goes on evenly.
**The frame** has the crew's ticks since the last one, none to two (`Frame.crew`), not a now and a before: nothing is sent twice. The page keeps them and draws the crew 33 ms behind the eye, always between two it has. The user (`you`) comes with each frame unless manning a turret (drawn in first person too, with the near plane clipping the head) and is drawn at the eye's own moment. `jumped`: nothing is drawn between.
**Order in a tick:** all move and turn, then those due think. A body moves by the pose and limit of its last thought.
**Others in a lift or doorway.** `World.others` has everyone but the one whose turn it is; `with_everyone` calls lifts and doors for all, `put_back` moves those taken along and tells the crew (`walk::carried`).
**Thinking again:** `think` leaves `think_at` alone and `rests_ms` is asked after it; `Wants::soon` wins over that.
**Figures don't come from the run.** The preview worker can't read files. `figure.make {body, outfit}` is asked of the document worker; the run sends only bones. Everybody has one DNA, so there are two figures at most, told apart by `wears`.
**Bones:** 61, in the game's order, all sent. Worked out for a frame alone.
**Names** are the game's by its own rule (names.rs), from the berth alone (its part's number and role), with dice of their own: no kept walk changes by them.
**One route search a tick** for the whole ship: `Found::Later` counts as `Went::Going`.
**Out in the air** one is put back at the berth, where the user falls. The crew count as in the user's scene always.

