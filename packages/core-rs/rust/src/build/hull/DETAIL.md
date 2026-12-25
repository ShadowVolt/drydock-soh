# Detail tools: snapping, slide, proportional editing, the knife

The files hold every type and signature; this page holds what they can't. FACES.md comes first. Behavior and keys are Blender's manual, never its source. A signature that is wrong goes to the controller.

## Who writes what
| Job | Bodies | Turns on |
|---|---|---|
| 1 | `falloff.rs`, `slide.rs`; `fold.rs` where many points move each its own way; `extrude_edges.rs`: a new point that lands on a corner | |
| 2 | app `view/snap-targets.ts`; `ViewPane.slide` and `modalExtra`; the wheel in a move; the header's buttons, with `proportional.menu` registered there; `lock-lines.ts` at 3.5 | `snapping`, `slide`, `proportional` |
| 3 | `knife.rs` | |
| 4 | app `model/knife-tool.ts`, `view/knife-lines.ts` | `knife` |
| 7 | the tools' words, docs | `DETAIL_WRITTEN` (core-rs/src/api/detail-docs.ts) |

**Switches.** `DETAIL_TOOLS` (app/src/shared/detail-tools.ts), a line a tool: while it is false its keys, menu rows, shelf button and actions aren't there. The one who turns it on also brings the lists in the app's keys, model-menus, registry and smoke tests up to date. `snap-targets.ts` is job 2's; job 4 calls it.

**Whole already:** op rows, live symmetry, the api, the questions, keys, menus, first texts, `TransformChoices` and its actions, `points_placed` (each point to a place of its own, then merge, fold, UVs, light), the pointer's double, right and Shift clicks, and the tool's own keys and Ctrl+Z.

## For all
- One undo step. Esc or a right click leaves everything as it was.
- **The page previews what the edit does,** by the same rule from the same answer of the core. Where both have a formula it stands here.
- **Live symmetry:** the edit runs on the kept half and the other is made from it. A plane's points stay on it by `clip`, which `live_symmetry.rs` adds to `moveElements` and `slideElements`. A pick on the far half is mirrored, `side` too when all of it is.
- **Linked copies:** `withLinked` carries the new shape over; nothing to do.
- **Panel lines, pins, marks:** they follow `HullMotion`. `points_moved` gives each point's way; `remade_in_place` says none moved, so nothing follows a knife. Paint stays with its face, through `new_group` and `cut_again`.
- Rooms don't move with a hull.

## Snapping
- On screen within `SNAP_PX`: a point before an edge before the face under the pointer. In sight only.
- What moves is no target, nor its mirrored half; the part's points that stay are.
- One depth picture a session, without what moves; made again when the camera moves. Places on screen go in a grid of cells.
- With a lock the way to the target is put onto the lock (`ontoLock`). Moves only: R and S keep their steps.
- Ctrl does the opposite of the switch while held. With the grid step alone chosen, that is today's Ctrl.
- **Right answer:** after the edit the point has the target's own coordinates, to the bit.

## Slide
- **Rails** are straight, from where the point is. A point's: its edges, all of them; the one whose unit direction has the largest dot with `side` is used. An edge's point has two, one a side: the unpicked edge there; where the face has none, as both of its edges at the point are picked, the line in the face on which both keep their distance. A side with no face has a rail of no length.
- **A rail inside a face** ends where both edges, each parallel to itself, have gone in by their depth. An edge's depth is that of the rail along an edge at its other end (the lesser of two), or that of the nearest edge of the chain that has one. Where none has, as with a face's whole outline, it is the depth at which the first side closes up: the middle of a square. No rail goes past the face's outline.
- Edges come from `faces.rs`, never a hidden cut line. Sides are settled on the first edge and walked along the chain. Refused with the place: a fork, an edge of three faces.
- **Formula.** Factor f, point P, ends A (above 0) and B (below). Not even: `P + f (A - P)`, or `P + |f| (B - P)`. Even: the first point is put so; every other one goes on its own way B, P, A to where it is as far from A as the first is from its A (with `flip`, from B). Of points, which have one rail, even goes as far from P as the first does, and flip as far from the end. `clamp` stops f at -1 and 1 and each point at its ends; there, points merge as in any move.
- UVs always `correct`, whatever the header says.
- **Right answer:** a box's loop slid halfway, even and flipped, in numbers; the same volume on flat sides.

## Proportional editing
- `draw.reach` gives distances once a drag; the page weighs. Shares, with t = 1 - distance / reach: smooth `t²(3 - 2t)`, sphere `√(t(2 - t))`, root `√t`, sharp `t²`, linear `t`, constant 1. From the reach on, 0; at distance 0, 1.
- Connected: Dijkstra with the triangle update of Kimmel and Sethian (1998), as edges alone read too long.
- A turn is shared by its **angle** (`Partly`), read from the matrix, so the shorter way round: the page takes it from the session's matrix too, and past half a turn shows what the edit will do. Anything else by the way from the point to its place.
- Points inside a face go by their own distance, but for a face picked with its whole outline: theirs is 0, as it moves whole. `folds_ahead` is asked with every point reached, again when the reach changes.
- UVs as the header says. **Right answer:** the formulas; reach 0 is `moveElements` byte for byte.

## Knife
- A segment lies in the plane through its view and its two points and is walked from face to face. **All places first,** each worked out once from its edge and shared by both faces; then each face is cut, every piece through `cut_again` with a `new_group()`.
- Within `SNAP_FT` of a corner a crossing is that corner. Lines that cross share a place. A bent quad is cut by its triangles. A face beside a line's end on an edge gets the point too (`split_sides`).
- A loose end inside a face is left off, with a note. A line that leaves the surface seen is a `stop`: the page shows it, the edit refuses.
- **Live symmetry:** a line over the plane comes twice, as drawn and mirrored. Where the two lie on each other they are one line.
- UVs, light and paint are read from the old face; marks go to every piece (`companion/face_marks.rs`).
- A closed line ends with its first point. The page begins a new line where the camera moved, at the last point.
- **Right answer:** the same volume and outer outline (`same_outlines`), corner data by place, no open edge that wasn't there.

## Other than the plan
| Plan | Here, and why |
|---|---|
| `knifeCut(id, { eye or along, lines, closed })` | The view stands with each line: the camera may turn between clicks, and each line is mirrored alone. `closed` is the first point given again |
| `side` of a slide | A direction, which holds for points and edges, and under a mirror |
| Mesh › Knife | With the other hull tools, in Mesh › Hull Tools and on the shelf |
