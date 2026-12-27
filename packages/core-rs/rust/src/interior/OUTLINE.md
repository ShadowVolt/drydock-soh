# The interior: read this first

Rooms, links, lifts and crew paths, for the plan `2026-12-20-plan-interior-i1.md` (Tasks 4, 5, 8, 9, 11, 12, 14, 15, 16; Task 3, the stored record, is in `companion/rooms.rs`, `build/room_owned.rs` and `build/path_frames.rs`). The crate's own page, `../OUTLINE.md`, holds here too: what borrows and what owns, one home for each helper, how an op is written.

Every type, function and edit is here, and every body is written. The doc lines say what each does; **the plan's task says every rule of it**, and wins over a doc line that is shorter.

A wrong signature in your own file that nobody else calls: change it. One that others call: tell the controller, go on.

## Decisions

**Frames and units.** Feet, f64. A room's shapes are in its own frame, +z up out of its floor; `RoomRecord.frame` takes them to the ship. A `WantedPart` is in its owner's frame. A link's frame is its first end (`link_frame`), +z into the first room. Places a caller gives (`at`) are in the ship. The room's `frame` says where it stands, and nothing else does: there are no decks. The heights of the ship's floors are read from the rooms (`floors.rs`).
**Pitfall:** `rebuild_owned` turns a wanted part's faces into the ship, not its settings. A void's `gravity_up` is given in the ship's frame.

**Tolerances.** Each has one home; use the name, never the number.

| What | Where |
|---|---|
| the same outline, 0.005 ft | `companion/rooms.rs` SAME_OUTLINE_FT |
| plan corners, 0.001 ft, snapped before joining | `plan.rs` STEPS_PER_FT |
| one floor: 0.25 ft | `floors.rs` SAME_FLOOR_FT |
| least slab, 1 ft | `slabs.rs` LEAST_SLAB_FT |
| two patches' overlap, 0.05 ft; every other limit that is only the game's cost | `costs.rs` |
| moved there and back: 1e-9 ft | `proof/mod.rs` |

**The game's rules are called, not written again:** `path_blocked` (a step), `height_above_floor`, `is_inside_void` and `void_containing`, `is_inside_hull` (aboard), `explain_route` and `closest_path_node`, `crew_reach` and `close_enough_to_sit`, `landed_ground`, `room_void_gravity_up` (a void's down), `hull_volume`. They are ported and compared with the original bit for bit, so they are the right answers here.
What the interior adds from the game's source is cited as `OpenShoresMain@063e763 src/lib/...:line`; that clone stands at that commit. The plan's cites at 1c4a45c have moved: open the line before you cite it. Two I met: the nearest joint is `OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7866-7904` (the plan's upstream table has 7615-7653), and a ship's rest height is `OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5643-5655`, not `OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3706-3720`, which is about stairs.

**One room, one part.** A room's walked space is one closed outer shell in one part, cut into more only for light, for a down that turns, where pieces can't share a shell, or where a room from a hull part, or one with platforms, has more faces than a walked part may (`split.rs`). Never an inner wall. A second shell in one part only as a hollow: what is cut out of the middle of a space and touches none of its sides. Rooms people walk in are Artificial, else Zero. A room shaped by its points in which people float has all of its inside as a room from a hull part has it (`body_room.rs body_shells`); with a floor to walk on it is fitted to that.

**A room from a hull part** has `Space::Filled` for its walked space, and its seen space is the hull itself, or a lining copied from it (Inner Walls). `filled.rs` works the space out; `inside.rs whole_space` is the one place that turns any record into its space, for the room's own parts and for what is cut out of others. A hull part that gives no space is refused by the edit that makes or refits the room (`make.rs check_space_there`); made again later for another reason, the room keeps the parts it has.
**Its hull part mirrored** takes everything in the room and in its walls along mirrored, as if all of it had been picked, gravity too. A record's frames stay turns: each room, link and part is turned over in itself first (`follow.rs insides_turned_over`, `own_mirror`), and from there on it goes along as with a part that is turned. A joint or room mirrored in any other way would look the wrong way or have its shape on the wrong side.

**A platform is a room** with a mark in its `extra` (`platforms.rs`), named in `inside` by the room it stands in: whatever moves, copies or places one asks `to_their_rooms` which that is now. `settle` brings both up to date first of all in `remake`: the two are always made together. Its space and its place in the room overlap by `PATCH_OVERLAP_FT`, so people step across, held edges too: those have a barrier and no gap. Its slab is `floor p1`, `side p1.N` and `under p1`, and goes by the record's floor surface. It has its room's light, and its room's group, as long as its record has the mark `lightFollows`, which goes when somebody gives it one of its own; then it has a group of its own, as a light area has. To the game a room is a group, so without that a platform would be a second room. In its room's group its slab is a Mesh and no Room part (`make.rs seen_as`), since the game draws every Mesh of a group once more with each Room part of it; a barrier in the slab's middle stops the shots a Mesh lets through (`under`). Whatever goes from a group to a room asks `light_follows` too (`contents.rs lit_by`, `rename.rs`, `light_carriers`).
**One that nobody can stand on anywhere in its room is out of it** (`Deck::out`) and has no parts at all, until it is in the room again. **Two in one place** are refused only by the edit that puts one farther into the other than it was (`check_place`): a hull made smaller can push them together, and they have to come apart again.

**What opens onto a platform is in the wall of its room** (`open_ends.rs`, "mouths before a platform"): the joint's end is the platform's, since people come out onto that, and the hole, its lining and whether there is a wall for it are its room's (`walled_by`). `share_mouths` gives each joint to the platform it opens onto, or to the room, whenever the two are made, so a platform that is deleted leaves the opening to the room. One that is moved takes a hallway along as any room does; where that would come out of the wall, fold or run through something, the hallway stays as it is, and the answer says so (`follow.rs plan_or_stay`). A hallway that ends at a platform's edge in the open is that platform's alone, and follows it as it would any room. It opens onto a platform where its own floor is at most 1.5 ft over or under the platform's, or higher while people's middle is still in the platform's gravity there; else into the room. **After a move it can be walked or it is apart and says so** (`follow.rs remake_and_tell`, `links.rs settle_shut`): for a room in a hull part the game's step rule is asked from the mouth into the room and into the hallway (`open_ends.rs stopped_between`), since in no space people walk in any hull part there stops them.

**Steps open a ceiling only where they lead through it** (`steps.rs through_ceiling`): to a room over it, not to a platform in the room or another floor under that ceiling. A platform has no ceiling of its own: over steps that go up from one it is that of its room, which gets the hole.

**What is cut out of a room** is `inside.rs cutters_of`: its platforms, the rooms in it, and for a room from a hull part or a platform every other room that reaches in (`gives_way`). **By its sides:** a side the inner room draws, and its floor, take 0.1 ft more, which holds people there; a side it leaves open takes less than the space itself, so they step across. Only for a room with the mark `meetsOuter`: one cut out before that has the gap all round until somebody cuts it out or fits it again.

**Stairs and slopes hold people by a sheet of barrier** on the walked line (`steps.rs`), never by the void's floor alone: a fall goes on through every room under it. A flight's own space in a room's `walked_record` says where people are, the sheet where they stand.

**A way down follows the ground.** `entrances::follow_ground` lays a ramp, stairs or a ladder again when a step left the landed ship on another ground. The document calls it once a step (`model/document.rs`), a preview doesn't.

**A hole in a hull or a modeled wall** is Drydock's to close again (`cuts.rs`). It remembers the very faces it went through, and closing gives those back. Holes that share faces are closed together, the last first, and cut again in the order of the links, so a wall depends on which holes it has and not on how they came. `with_walls_whole` does this round a hull tool that needs a closed part (`cutPart`, `addPlates`, `filletParts`, `bridge`); a joint that can't be cut again after it is a gap, `through-hull`. A new tool that calls `check_closed_solid` on a part of the design goes through it too. Closing one by its rim alone (`openings.rs healed`) is left for a wall that has been painted or changed since.

**What is nearby** is asked of the part boxes: `d.parts.index().parts(&d.parts)` (`model/index.rs`, a `BoxTree` carried from edit to edit). The plan's `nearParts` is this; write no other grid.

## An edit
1. `Work::begin(before)` (`work.rs`).
2. Change the record: `set_room`, `set_link`, `change_rooms`, the `with_new_*` functions. Move or add parts with the work's methods, so the companion keeps up.
3. `make::remake(&mut w, &Remake { .. })`: the only way hidden parts are made. An edit that changes a room's shape goes through `make::remake_beside`, which has the rooms beside it made again too, without notes: their edges, holes and walked tops may depend on it.
4. Sentences for the user: `w.note(..)`. Then `Ok(w.finish(before))`.

**What an edit writes is read back.** `finish` has the file's own reader read every record the edit changed (`companion/rooms.rs unreadable`), and the edit is refused when one would be kept aside at the next open. That is the net, not the cure: a new way to write such a record is mended where it is written.
**A rooms record this version can't use** (a newer one, or one with a bad header) is kept as it was: `Work::begin` refuses while it is held (`work.rs rooms_locked`), and a question takes `Work::reading`.
**A part that goes** is taken out of every record that names it, in the same step (`Work::removed`, `companion/drop.rs untie_parts`): numbers are given again.

Warn, don't refuse: refuse only what would lose work or write a file the game can't read, and end with "Nothing was changed."

All the edits are rows of `model/op_table.rs`, made with `makers.own`, which keeps them out of the harness for good. They are on the design's side, those that change the record alone too: the companion's own edits are compared with the original's.

## How parts are made again
`remake` has one order, at the function: walked spaces; plain surfaces; links; what depends on those (edge, sight and aboard barriers, solids); crew paths. Each contributor gives `WantedPart`s and changes nothing.

- **Theirs or ours** is `rebuild_owned`'s to say, by the outline each part had when written. Follows: replaced under its own number. Edited, or not made here: left, and said. Deleted: left out unless `bring_back` names it. One Room part's surfaces match one by one. No lane keeps a second rule.
- **Keys are how a part is found again,** so they never depend on order or count: piece and side (`p1.3`), leg (`l2.left`), patch (`a1.w3`), link. A key that would come to mean another place is a bug.
- **Untouched stays the same `Arc`.** Make only the rooms and links the edit touched, and neighbors whose walked top, hole or edge depends on them.
- An edited part still moves with its room. When the room outgrew it: `room-outgrown`, and the edit's own answer says it (`theirs::say_outgrown`). For a part made elsewhere, that is asked of the two shapes, in plan and in height, never of the boxes round them.
- **A walked part of the user's is never made over** (`theirs::not_over_theirs`; `proof::sound` asks it of every ship). A split cuts it in two that stay the user's (`split_theirs`), a merge keeps both under one group, `letDrydockKeep` hands all of a room's over, `fitRoomToWalked` makes the room fit them. An edit that gives a room another shape hands them over in the same step only with `walkedToo`, which is the user's yes (`make::walked_too`). A platform has to be cut out of them, so without that yes it is refused, a pull by hand too (`make::check_their_walk`).

- **Paint and walls changed by hand go along** when an edit gives a room other parts: `looks.rs`, `worn` before the change, `hand_on` after it and before `remake`, `retie` last. By place, never by key. What has no successor goes, and the answer says so.
- **A joint that an edit of a room's shape takes apart is said** (`follow.rs say_apart`). A hallway's whole end goes along with the wall, however little that goes: `openings.rs on_wall` gives it an outline whose corners `wall_under` takes for on the wall, by the one limit both ask (`off_wall_ft`). A door keeps its size.
- **A side is known by where it lies** (`sides.rs`) when an edit draws a room anew: edges left open, barriers changed or taken away, joints' sides, and paint and hand-made walls through `looks.rs`. A dragged side or corner keeps its number, and an outline that only begins elsewhere is turned to begin where the old one did. An edge is left open only where all of it was; every other is guarded, and the answer says so.
- **An open edge is nothing to tell of.** People hop railings anyway. That they leave the ship is told, by the places they stand at (`walked-off-ship`). `proof::sound` asks that Drydock itself leaves no edge open that nobody opened.
- **A platform's edges are open until somebody holds them** (`edges.rs Choice`): it has `extra.heldEdges`, any other room has `openEdges` for what is left open. Ask `chosen_edges` and write `with_chosen_edges`, never one of the two lists, and what was chosen goes along with a split, a merge, a copy and a new outline. The rim of an opening to space is open until it is held as well (`rim.rs with_hold`).
- **A room trimmed to the hull stops people there too** (`trim.rs walked_in_hull`). Its edges are those of its walked parts, under the names of the drawn sides they lie on. It is made again when its hull has another shape: `trim::follow_trimmed`, once a step (`model/document.rs with_followers`), not in previews. One without the mark `walkedAtHull` is from before this and stays as it is until somebody trims it again.
- **Nobody is carried up a wall.** The game takes whatever face of a walked space is under somebody for their floor, however steep. So with gravity a space made to a hull goes straight up over its floors and only from out of reach on out to a side that leans (`filled.rs held_upright`), and people stand on the hull's own floors, not over them by the distance they stay from its walls. Over a platform it goes straight up at every side that leans outward, however little (`platforms.rs straight_up`): its gravity may end 4 ft up.
- **How far people stay from the hull** is `costs.rs hull_inset_ft`: 2.35 ft, at which the game stops everybody, and in a part too narrow for that as much as leaves a person room, unless the room has a number of its own: `insetFt` in the space of a room from a hull part, `extra.hullInsetFt` of a trimmed one. Any number that leaves a person room is right, and no check speaks of it.
- **People are stopped at another hull part in a room from a hull part** (`solids.rs sheet_in`), but not at one that a joint, a platform, steps or another walked space leads through (`led_through`): then there is no barrier at it at all.
- **A texture that was slid, turned or flipped is the user's**: `room_owned.rs lies_as_made` knows where Drydock lays one (`surfaces.rs texture_axes`).
- **What was made for a part goes with it** (`companion/drop.rs made_for`): the barrier that stops people at a thing, the inner side of a window with a light fix. `Work` does it for every edit here, and `deletePart` through `work.rs deleted_with_its_own`.
- **A Room part with only the user's faces left** (its plain surfaces turned off, its room deleted) stays: `rebuild_owned` alone would take it whole, so `Work::rebuild` leaves those faces first (`leave_users_faces`).

## How a room drags what is tied to it
`moveRooms` and the Model tools' own move both come to `moves::move_rooms(w, [(room, matrix)])` or `follow::after_transform`:
1. what belongs to each room moves by the room's matrix (`contents.rs`);
2. `plan_follow`, from the companion **at the start** and the whole matrices, says which corridors stretch and which links become gaps. One hop: the far room and every other corridor keep their bytes. A gap names the first reason in `GapReason`'s order. Gaps on moved rooms are tried again;
3. `follow` carries it out and gives what to make again.

A corridor's leg moved aside takes a jog; one too short for that leans from door to door (`Leg.facing`, runs.rs), and is a gap only when it would be narrower than a door.

The move always happens, but for one: a platform isn't put where another one is, or farther into it than it was (`platforms.rs check_place`), since nobody could tell which of the two one stands on. Never work from the last frame of a drag, and never from the ship's parts where the record has the number: that is where drift comes from.

## What stands in a room, arranged
`arrange.rs` has five edits (`placeOn`, `arrayContents`, `mirrorContents`, `alignContents`, `spaceContents`) and the question `contact_on`; `contact.rs` has the geometry, on points and triangles alone. The rules are Drydock's own.
- **What goes along** is `whole_set`'s to say: the prop a part is in, a station's set, what is attached. A room's own parts and a joint's are refused. No edit here scales anything.
- **Up** is `up_at`: the gravity up of the walked part at the place, or nearest it. Directions are along the room's axes unless the ship's are asked for; places are in the ship.
- **The base** is the side of the box round what one sees, or a prop's stated foot. It lies flat on the surface, on the highest thing under it that is low enough to be a step (`STEP_FT`).
- **A triangle faces** the other way from a right hand's normal (`contact.rs face_of`): the game stores them clockwise.
- A set put in another room is handed over to it: its attachments, what stops people at it, its light's group.

## A drag, without a step in the history
A preview is the edit itself: `Command::run(&start, &mut Cx::default())` on the state at the drag's start, its result shown and dropped (`model/edit.rs`). Nothing here has a preview of its own. `place::drag_figures(&start, &shown, rooms)` gives the figures beside it. Release sends the same edit once.
So an op must be quick for the room it touches. Answers that depend on the record alone are kept in a `RoomKept` (`kept.rs`): shells, surfaces, patches, run stations. What depends on a part's faces alone is kept in a `MeshKept`, and what is made anew at every step of a drag but stays the same in the room's frame in a `PrintKept`. A move makes a new record that says the same in the room's frame: call `carry`. A fit is asked for first with `fit::fit_of` and a step function, so the edit finds it done. Budgets are the plan's Task 2: a whole torus's 576 patches in 2 s; `game_load` of a deck in 50 ms.

## For the app's api
The edits come by the op table. These questions need a binding, by whoever has `api/`: `room_list`, `propose_room`, `not_recovered`, `owned_states`, `room_edges`, `void_troubles`, `room_contents`, `deck_list`, `deck_outline`, `deck_fits`, `section_area`, `snap_points`, `room_placed`, `drag_figures`, `plan_follow`, `find_way`, `walls_at`, `entrance_drop`, `bay_fit`, `fit_of` (long: steps, can be stopped), `game_load`, `crew_segments`, `paint_lost`, `room_uses`, `solidity_of`, `overboard`, `path_score`, `route_across_decks`, `lift_dependents`, `interior_problems`, `unanswered`, `dim_fixes`, `dim_room_notes`, `light_faces`, `bake_slice` (long: asked until it is done).

## Room light (I2's Task 3)
- **The bake** (`room_light.rs`) writes corner glow and nothing else. Which parts are a room's is the game's own sorting (`preview/light.rs lit_by`), and what was there before is in the companion's surface entry (`companion/baked_light.rs`). `bake_slice` works a bake out ahead, some places at a time; the edit finds what is done.
- **A Dim room's fixes** (`dim_fixes.rs`) are light areas with no pieces and a `fix`. `cut_to_lights` cuts a seat's boxes out of the walked space as it does pieces; `light_carriers` makes a window's sealed walked space. `remake` brings them up to date first (`settle_fixes`), and once more after the crew paths, since a seat's area reaches to the last joint.
- **Copies.** A room is copied from its ship without its fixes (`dim_fixes::lifted`: whole windows, parts in the groups they had) and a record that still describes them; `put_on` makes them where the copy stands. So a cached prop never has a window in two parts, `own` and `prop_overrides` never see a fix, and update and revert take the fixes off first (`Lifted::round`) and put them on after (`merged_fixes`: one made or taken off in the copy stays so). One part copied alone comes from `plain_part`.
- **The record of a bake goes with every copy** (`room_light::told_of_copies`). The runner of edits (`model/edit.rs`) asks it of each new part, and it finds what the part was copied or cut from by the exact colors on it. A prop keeps its library's record in the design's cache (`CachedProp.baked`).
- A surface with glow on it counts as painted (`room_owned.rs mark_states`), so a room made again keeps its light.

