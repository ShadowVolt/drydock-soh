# Landing gear that folds: the decisions every writer shares

A gear part stores one mesh for each **state**: 0 **landed**, 1 to 9 the **steps**, 10 **flying**. The game stores nothing else. What the gear is made of and how it moves is in the companion, the **record**. The signatures are in the files named here; a wrong one goes to the controller, not round it.

Written: the record with all its wiring (`companion/folding.rs`), the motion, the edits, the questions and what follows an edit (job 1). Two helpers know nothing of gear and are for whoever needs them: `build/hinge_line.rs` finds a line to turn about on a shape, `build/with_lines.rs` takes picked parts with their panel lines.

## The record (`companion/folding.rs`, written)
- **The landed mesh is the only source.** A state Drydock makes comes straight from it by one matrix a piece, never from the state before. Nothing of a mesh is in the record, no fingerprint either.
- Piece i is the next `faces` stored faces of the landed mesh. `GearInfo::starts` has the sums. Every state Drydock makes has the same faces in the same order, groups too, so painting "all states" fits.
- A piece is named by its `key` everywhere but in `makeGear`, where there are no keys yet and the picked part's id stands for it. A new piece takes `next_key`; no key is given twice.
- Places and directions are **in the ship with the gear landed**. No piece has a frame of its own.
- Times run from 0 landed to 1 flying; state k is time k/10. Every move is nothing at time 0.
- `between`: every step the part stores. `yours`: the states among them, 10 too, that Drydock never changes. A step without faces is the user's as well. `Folding::makes(s)` is the question to ask.
- `modeled`: the pose that stays when the moves change.
- `out`: the parts standing for something taken out, in the order they are joined again. The page hides a gear with `out` for as long as pieces are in it; for a step the gear stays shown.
- Text key `folding`, `{ version, parts }`. A ship without a record has no key. A record that can't be read stays aside with a warning. A newer version stays whole, and `with_folding` refuses to put anything beside it.
- Go through `with_folding`, `follow_folding`, `copy_folding`, `drop_folding`, `out_by_new`; never write `Companion::folding` yourself.

**What follows by itself, in every edit:** a gear moved whole takes its moves along (`follow_parts`); a deleted part leaves `out` and `twin`; what a part that is out was sliced or separated into is out as the same piece; a duplicate gets a record of its own, without twin and with nothing out. A duplicated door keeps its motion too (`copy_door_record`).

## The motion (`build/pieces_motion.rs`, job 1)
- `W(piece, t) = W(what it rides on, t) · m1(t) · m2(t) ...`, and a landed point p stands at `W · p`. The first move in the list is the outermost: it carries the ones after it.
- A hinge at time t is `translation(at) · rotation(axis, angle · share) · translation(-at)`. **The angle is divided, never the matrix,** or 270 degrees goes the short way. `share` is exactly 0 and 1 at the ends, and `rotation` is exact at quarter turns.
- A piece nothing moves at t gets the identity itself and is copied byte for byte. State 0 is the landed mesh, the same `Arc`.
- Corners and normals through `transform_faces`' work; UVs, paint, glow and trailers copied. **A triangle whose stored normals are the game's own for it (`recalc_normal`, bit for bit) gets the game's own again after the turn,** as a turned one costs 24 bytes more. The file keeps places and normals in 64 bits, so nothing is rounded first. Of a quad both triangles or neither, and only where both get the same normal to the bit: a quad whose shared corners differ is stored as two whole triangles, which costs far more. A polygon keeps the turned ones: it stores its normals anyway.
- **A mirror** turns the sense of a turn round: `moved_how` negates the mirrored axis and the angle stays over 0. The winding is `transform_faces`' work.
- **A turn once, in the landed mesh** (`turned`), when something is chosen:
  - *Modeled flying:* the piece's landed faces become `W_new(1)⁻¹ · W_old(1)` times what they are (for `makeGear`, `W_new(1)⁻¹`). The moves in a spec are always the landed ones; for the first hinge of a piece riding on nothing the line is the same in both poses.
  - *Modeled landed, with a cover that stays open:* what was modeled is the pose with the cover shut. So when moves change, that pose stays, not the open one: the faces become `L_new⁻¹ · L_old` times what they are, `L` being what `stay_open` gives for shutting every cover.
  - *A cover stays open* (`stay_open`): let `K` run down the chain from the outermost piece, multiplied by each move as it stands when open: the full move for one there and back, nothing for the others. Move i with `K` before it becomes `K · mᵢ · K⁻¹` (`moved_how` with `K`), and for one there and back also the axis or slide negated, `opens = go`, `go = back`, no `back`. The piece's landed faces are turned by its last `K`. Pieces riding on it start from that `K`, so they move along and stay right. Undone the same way with the inverse.

### Worked examples (feet; cases for the testing phase)
1. **Quarter turn.** Hinge at (0, 0, 4), axis (1, 0, 0), 90 degrees, go [0, 1]. The point (0, 0, 0): state 5 (0, 2.828427, 1.171573), flying (0, 4, 4).
2. **Foot on a strut.** Strut: that hinge with go [0.3, 0.7]. The foot rides on it: hinge at (0, 0, 0), axis (-1, 0, 0), 90 degrees, go [0.3, 0.7]; so it stays level. Its toe (0, 1, 0): states 0 to 3 unmoved, state 5 (0, 3.828427, 1.171573), 7 to 10 (0, 5, 4).
3. **Cover there and back.** Hinge at (1, 0, 4), axis (0, -1, 0), 90 degrees, go [0, 0.3], back [0.7, 1]. Its far edge (0, 0, 4): state 1 (30 degrees) (0.133975, 0, 3.5), states 3 to 7 (1, 0, 3), 8 (60 degrees) (0.5, 0, 3.133975), 0 and 10 where it was.
4. **The cover stays open.** The edge is stored at (1, 0, 3). Its hinge: axis (0, 1, 0), go [0.7, 1], opens [0, 0.3]. States 0 to 7 as landed, 8 (0.5, 0, 3.133975), flying (0, 0, 4).
5. **All of it mirrored** across x = 0. The strut's axis is (1, 0, 0) still. The cover's hinge is at (-1, 0, 4) with axis (0, 1, 0), and its edge goes to (-1, 0, 3). Mirrored twice gives the first record, and every mesh back to the byte where nothing but signs changed.

## The edits (`build/gear_builder.rs`, job 1)
- `makeGear(ids, spec?)` takes Mesh and Hull parts, one piece each in the order picked. Their panel lines and decals join as faces of the same piece, after its own, on a Mesh part as on a Hull part (`lines_of_picked` in `build/belongs.rs`). The gear takes the first part's group and a free id. Without moves all states are the landed mesh. The gear is stored **Extended**.
- All nine steps unless `between` says otherwise. A step left out is taken out of the part with its collision shape; a step the user modeled leaves `yours` with it, and a note says so.
- Every state whose shape changed gets an invalid collision shape, which Finalize makes again (`invalid_silhouette`); one that is added gets one too. `with_states_made` is the one place for that.
- `leave` takes a piece out for good, as a Mesh part. Refused while another piece rides on it, and for the last piece.
- `takeOutGear`: one part for each piece, named by `out_name`, in the gear's group. For a step that Drydock made: its pieces the same way; for one of the user's: one part. Refused while anything of the gear is out.
- `putBackGear`: parts of one piece are joined in their order in `out` and its faces counted. **A piece none of whose parts is left was deleted,** and what rode on it rides on what it rode on. With all parts gone `out` is empty and the gear is as it was. Parts in `add` that weren't taken out go in too, each a new piece after the others: landed, riding on nothing, without moves. They may go in with nothing out, but not while a step is. A step put back is `yours`.
- `setGearMotion`, `setGearStep` and `mirrorGear` refuse while pieces are out.
- `mirrorGear` sets the twin on both. When it brings the twin up to date it mirrors the meshes, steps of the user's too, and the record, and leaves the other's id, group, name, settings and ties.
- Refused: gear or doors among the ids, a part of a placed prop, a room's own part.
- `gearPose` is asked at each move of the pointer, with the spec under the drag. It makes no mesh. With a spec that turns a piece once, that turn is in the matrix, so the page turns the faces it has.

## After an edit (`model/gear_kept.rs`, job 1)
The runner calls `gear_kept` last, once an edit, with the meshes and the record as they will be; `keep` gets only gear with a record whose `rev` changed. A second call must find nothing to do: wrappers run it once for each edit inside and once for themselves.

A state is **as made** when `is_made` says so: within `FUZZ` (`geometry/rasterise.rs`) in place and normal, the rest to the byte.

| Found | Then |
|---|---|
| The landed mesh has another number of faces than the pieces | `Folding::of_one_piece(next_key, faces, states)`, with the twin and the extra keys of the old one and nothing out. A note |
| The landed mesh or the moves changed | Each state Drydock makes that isn't as made any more is made again, if it was as made before the edit; else it is `yours` |
| Neither did, and a state isn't as made | It is `yours` |
| A state came or went | `between` and `yours` follow; one that came is `yours` |

A gear moved, turned, mirrored or scaled evenly is as made by itself, as its record moved with it. Scaled unevenly its steps aren't, so they are made again, and only then is there a note. A ship that another program changed is judged by the first edit that touches the gear, never by opening it; until then `GearState::differs` says it.

**What is marked on faces** (detail weights, own texels, mask faces) goes by the number of the face, as the edits know which went where (`FaceRun`, `marks_by_face`). A step Drydock makes gets the landed mesh's marks and keeps those it had of its own; a mark that is taken off the landed mesh alone stays on the steps that have it. A piece that is taken out has the gear's marks, and at Put Back its own take their place. Gear has no hidden faces: only Mesh and Hull parts have.

## The checks (`checks/diagnostics_gear.rs`, job 2)
- `checkDesign` is given no companion. So there are two lists: `gear_diagnostics(d)` for any gear, and `gear_record_problems(d, c)` for what takes the record, which the api gives as `gearProblems`. The app and Claude's tools show both, as they do with `interiorProblems`.
- `gear_diagnostics` is called from `play_diagnostics`. All ids have rows in `catalogue.rs`, those of `gear_record_problems` too. `gear-refused` and `gear-no-obstruction` have repairs (`store-gear-landed`, `make-gear-solid`), as they are found in gear without a record.
- **A snug fit or a cut** (`checks/gear_solid.rs`): a wall that crosses a piece counts only where it lies deeper in it than its slack, half its volume over its surface: an eighth of a bar's thickness, at most 3 in. A sheet has to reach 3 in past the wall on both sides. The game draws the stored states and nothing between, so no swept shape is made.
- A step is told of only where neither pose of the gear is within 6 in of the place, and hull inside another hull part doesn't count. Pieces that go through each other are spared the same way, each place followed on its own triangle into the poses. Between a piece and the one it rides on only the steps are asked. A cover (a move there and back) is spared 0.02 ft alone, as a leg lies right over its shut cover in flight.
- Finalize goes by `out_refusal`, written already: `finalizeCopy` refuses at the call.

## The page (jobs 3 and 4)
- `companion.folding[id]` is the record itself (`api/types/companion/folding.ts`); `gearInfo` adds what has to be worked out. `packages/core-rs/src/api/gear.ts` has all the rest.
- Making and dragging: the step is amended, as the door panel does, with the whole spec each time. While a value is dragged only `gearPose` is asked.
- `shared/text.ts` still says that new landing gear is stored Retracted, in `emptyState` and `storedLine`. Job 3 changes both.

## Preview (job 5)
It reads states alone. Whether there is a record makes no difference there.

## Where the plan was wrong, or is done otherwise
| Plan | Here, and why |
|---|---|
| Keys are never used again | It takes a counter: `next_key` |
| "Modeled flying" turns the faces once | It is kept (`Piece::modeled`), or the next change of an angle would move the pose the user modeled |
| Covers stay open, for the gear | For each piece (`staysOpen`); the panel's switch sets it for all covers. `Move::opens` keeps the time of the opening, or it couldn't be undone, and it is how a cover that stays open is told from any other piece |
| `out: Vec<(PartId, OutAs)>`, one part a piece | A list of `OutPart`, several to a piece: what was sliced is that piece still |
| `Twin { part, plane: MirrorPlane }` | An axis and a place: there are two types of that name, and one has a side that means nothing here |
| `moved_axis -> Option`, in the motion file | `moved_how` in the record's, always an answer: the record has to follow where the scale is uneven too, and `is_made` tells the rest |
| `follow_folding` and `copy_folding` as given | `follow_folding` can't refuse. `copy_folding` takes `None` for a copy in place |
| Checks as one list | Two, see above |
| Nothing to take a single piece out for good | `leave` in setGearMotion, for the panel's offer |
| `makeGear`'s linked copies | It is in `OWN_REFUSAL_OPS`, or `handEdits` would wrap it |
