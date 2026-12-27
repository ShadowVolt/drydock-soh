# Faces: the decisions every writer shares

A **stored face** is what the file has: a triangle, a quad or a polygon. A **face** is what the user clicks: one stored face, or several in one **group**. The **cut** is a face's triangles. The signatures are in the files named here; a wrong one goes to the controller, not round it.

## The group column (`mesh/groups.rs`, written)
- `Mesh::groups` names, for each stored face, the lowest stored face of its group. `None` when all stand alone. It is no part of the game's file: a mesh that differs in it alone saves the same bytes, but is another mesh with another `Rev`.
- Moving corners through `Columns` keeps groups. Hints go then; groups don't.
- **A group comes along whole or it comes apart.** `MeshBuilder` counts: `copy_face(s)` and `as_in` name a stored face of the source, and a group that lacks one at the end is loose faces. A face named twice begins the group's second copy.
- Three ways to say more: `one_face(faces)`, these are one face whatever they were; `pieces_in(range, m, face)`, these are what `face` was cut into; the same with an empty range, nothing is left of `face` and its group doesn't come apart for that.
- `Columns::set_groups` names faces by a stored face's number. To take a group apart, name all of its faces.

## Groups in a tool (`hull/kernel.rs`, written)
- `MeshTri::group` goes with the triangle wherever `face` does. `NO_GROUP`: loose.
- Two kinds of number. Below 2^31 it is the mesh's own, from `to_mesh`, and `mesh_faces` keeps it only if every triangle of every stored face of the group is there with its `face` and its `group`. From 2^31 on it is a tool's, from `new_group()`, and is kept as it is. **So: a face your tool changed needs a `new_group()`, for all of its triangles, the kept ones too.** Do nothing and it comes apart, which is safe.
- A stored polygon of several triangles has a number of its own from `to_mesh`. A quad or triangle standing alone has none.
- Triangles of a mesh your tool made (`faces_from_corners`) go into another through `NewGroups`, or their numbers would be another face's. The same where `mesh_faces` is given no original: it keeps none of the mesh's own numbers, so `renamed` first.
- `faces_from_corners` makes each `Poly` one face: always with four corners, with more when flat.

## What a face is (`hull/faces.rs`)
- One answer, `face_numbers`: a group; else the stored quad or polygon; else two loose triangles that pair (`quad_pairs`); else the triangle. A triangle in a group is never half of a pair.
- A face's number is its lowest stored face. Any stored face of it names it.
- Loops in stored winding: the outer one first, clockwise from outside, holes the other way. Points on straight sides are in them. An outline that meets itself in a point is two loops there. A loop of two points is a slit: an edge with the face on both sides and a third face standing on it.
- Where a face ends, for a join: another attribute block, or another paint color in the corners' trailers at a shared edge. Not UVs, a second UV, a glow or shading. An edge with three users or more is always a border.

## Flat, and folding (`hull/fold.rs`; `fitted_plane` and `plane_of_loops` are written)
- `FACE_FLAT_FT` is 0.001, always from the face's own fitted plane, never from neighbor to neighbor.
- `FacePlane::n` points out of the side the loops run counterclockwise on: for stored loops, **into** the hull.
- An edit folds a face only where a moved corner ends off the plane by more than the larger of `FACE_FLAT_FT` and the face's `off` before. If all corners moved, the plane is fitted again first. Four corners bend and never fold.
- The crease joins the unmoved neighbors at the two ends of a run of moved corners, where that line lies inside. A run of three or more has a second one, from its first corner to its last, so what moved stays one face and a strip of four corners lies between. Else the best cut's own lines. A crease with both sides in one plane is left out. Fold first, relight after: a crease is a new edge.
- Points inside a face can't be picked: they go where its whole outline goes (`points_inside`).
- A face that stays flat but whose cut no longer fits (a corner slid in the plane) is cut again whole. Where a cut can't be made nothing is refused: the old triangles stay, and the net parts what doesn't hold.
- `folds_ahead` is what the page shows from the start of a drag. It works them out by the same code (`folded`), but for a crease that ends flat.
- `model/faces_kept.rs` is the net: called by the runner after the overlays follow. Groups made by cutting (doors, wall openings) can fall in two pieces, and nothing but the net parts them.

## Cut again (`hull/recut.rs`)
- One cutter, `triangulate` through `rebuild_flat`, no points added inside. The corners' places decide between equal cuts, never their order.
- Hidden lines (uneven UVs, shading, trailers inside a face) are kept. Where one meets a new side it puts a point there, in `Cut::border`; the caller gives it to the neighbor too.
- A slit (a loop of two points) stays an edge of the cut.
- Dissolve goes through it, holes and all; only a bent region can't have one. An edge's end that a hidden line comes to stays, and a point named goes with its hidden lines.
- A cut or a union names what is left of each face it touched as one face for each piece. `boolean_joined`, for the user's own cuts (`cutPart`), also cuts each again whole, without the points that only edges inside the two faces put on the meeting line. `boolean_faces` leaves the triangles as they fall: the fillets and the interior stand on it.
- A bevel cuts both halves of a four-sided face, stored or paired, where they carry the same at the points they share (`Plan::half`).
- A window's cut goes over the border between faces that look alike, but not over a joined face's outline. What is left of a face is one face; a piece cut from several loose ones is triangles.
- What corners carry is read from the old triangles, never from the new cut. An outline that didn't change is not cut again.
- The way through it: `loops_of` (an outline as it is), `hidden_lines`, `cut_again`, `Cut::put_in`, and `split_sides` once at the end with the border points of every cut of the edit. All hidden lines may be given on; what lies outside the new outline is left out.
- A point of the old face keeps what it carries wherever it went, so the picture stretches. For a picture that stays, name the new place as a new point: any other point is read by its place, outside the old face too.
- Uneven means seen: UVs off by more than an eighth of a texel of a 2048 image, normals by 0.06 degrees at a corner, color by half a step.

## Tools
- `resolve_faces` gives whole faces and `edges_of` leaves out edges inside one: whoever uses them gets faces. `quad_pairs` pairs only triangles of one face; `quad_faces` keeps those that are a whole four-sided face.
- What gives stored faces something of their own by number (paint) takes `whole_groups`: joined faces whole, a loose triangle's partner not. Else painting two loose triangles one after the other would paint both in the last color.
- A tool says what is one face by `group`, and never finds out by geometry. Refusals judge the outline and name a place on it.

## The record (`companion/faces.rs`)
- While a design is open the column is the truth. The record is made when a text is written and put on when one is read, and that is no edit: no undo step, no unsaved mark, the same bytes.
- Text key `faces`, with a version. A ship without groups has no key.
- `companion/inside.rs` is where both happen: `text_of` calls `record_of`, `take_in` calls `put_on`. A design that travels without its companion goes by `bytes_with_faces` and `design_with_faces` (ops `inside.bytes`, `inside.design`).
- A state whose stored faces are joined as another state's names that state and has no outlines of its own.
- Faces are found by their outlines, and an outline doesn't tell every face. A save tries the search: where it doesn't give the very same faces, their numbers go into the text too (`stored`). They are taken only where they give the record's outlines again, so a part that was changed elsewhere is searched.
- A part that lies in one plane has three anchors, not none: a panel that was moved is found too.
- What another program painted in two colors comes apart, as a join there would be refused.
- Linked copies count a join as a change of their shape. A placed prop doesn't: no override, no newer library.

## Undo and the page (written)
- A packed undo step holds the absent column whole. `same_faces` and `SameColumns` leave groups out.
- The page's patch carries it as bit 128 of a mesh's columns. The byte is full.
- `mirror.load` reads the file's bytes, which have no groups: they cross beside it as the section `faces`, made by `mirror.faces`. It is the columns themselves and not the record, as both are of one state.

## Outside
- Faces given and answered as data have `group`, left out for one that stands alone. The harness never sees it: `format/view.rs` gives it to callers of the main module alone.
- `draw.topology` has `face`, `inner`, and the loops.
- Edits: `joinFaces(id, faces)`, `joinFlatFaces(ids)`. Questions: `draw.folds`, `draw.flatSurface`.

## Where the plan was wrong, or is done otherwise
| Plan | Here, and why |
|---|---|
| `HullMesh::new_group()` | `kernel::new_group()`, a count like `Rev`'s: a number of the mesh's own would clash when meshes are put together, and some 20 places make a `HullMesh` by its two fields |
| `one_face(Range)` | Any faces: the two end caps of a part turn come in turns |
| `as_in` alone | `pieces_in` beside it, for faces cut in pieces and faces that vanish |
| `fold_moved(before, m, moved)` | Also `into`, the points about to be merged, as it runs before `merge_in_mesh`. It refuses nothing |
| `pairs` goes | It stays beside `face` until job 10 has moved the page off it; job 10 takes it out |
| `MeshTopology` through the api | The api's `meshTopology` is the binding the harness compares, so it stays as it was. The new fields are in `draw.topology`; job 12 reads faces there |
| `hull/shade.rs`, its edits | Lane M's, whole |
| Quads by pairs as the last step | Triangles of two faces no longer pair. `meshTopology`, `edgesOf`, `quadPairs` and what stands on them differ from the old core on polygons for that, and leave the harness |
| 18 places | Also `build/repairs.rs` (a quad on its other diagonal), `build/clean.rs` by pieces, `interior/cuts.rs` (a hole closed again), and a room's surfaces: each flat one is one face |
| A turned shape's caps | A disc about the axis is one face; a flat ring stays quads |
| Live symmetry | `joinFaces` is in neither list: a join changes no shape, so nothing is rebuilt. The op itself joins the mirrored faces alike, and one face over the plane where both halves are named. When a later edit makes the part whole, `symmetry.rs face_names` keeps the faces, those over the plane too |

## Whose files
Jobs 1 to 12 as in the plan. From here `mesh/*`, `hull/{kernel, quads, welded_view}.rs` and `core-rs/src/api` are job 1's: ask on the board. `later` and `later_trap` in `hull/mod.rs` go with the last body.
