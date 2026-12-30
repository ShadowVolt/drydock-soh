# Core Library and `soh` Command Line

The core library parses, saves, edits, and checks spacecraft designs. The desktop app, MCP tools, and `soh` CLI all build on its curated TypeScript API (`@drydock-soh/core/api`), which wraps the Rust/WebAssembly engine in `packages/core-rs/src/api`. See [Core](core.md) for architecture and build instructions.

In a browser renderer, await `ready()` from `@drydock-soh/core-rs` before calling the API. In Node.js and workers, the first API call loads the core automatically. Designs returned by the API are read-only handles backed by WASM memory—never mutate their fields directly; apply edits instead.

## `.SoH` files

Drydock reads and re-saves every spacecraft and building blueprint from the released Shores of Hazeron source archive (v.7b2) byte-for-byte, as well as files saved by the current OpenShores client.

Currently, all higher-level features—the curated API and every `soh` command except `soh roundtrip`—support **spacecraft only**. Opening a building blueprint returns a clear refusal message.

## Editing

You can add, move, scale, and replace parts, edit part settings and design properties, and undo every change.

Design names, descriptions, structure, and streamlining are read and written exactly like the game designer's Properties dialog using `designProperties` and `setDesignProperties` (or inspected with `soh info`). Drydock trims names and enforces the game's validation rules: at most 30 characters, single spaces only, and none of `/ \ : ! | % < > &`.

## Game checks

The library ports the game designer's Finalize report, matching its problems, severities, and computed metrics (mass, acceleration, power, hull volume). Metrics were verified against the game's report on Rocket (archive), and warnings were matched against Scout and Atlantis (archive) plus Lancer (community design).

## Collision and crew-pathing checks

Beyond what the game checks, Drydock catches common causes of clipping into hulls and stalled crew:

- Room voids extending through walls, leaving gaps, or containing holes.
- Disconnected walk-path networks or paths intersecting solid parts.
- Unreachable stations, berths, or posts. A station counts as reached when a compatible berth places a crew member within sitting range or clear line of sight (matching game rules), in which case no walk path is needed.
- Ladders pointing downward (`ladder-points-down`, warning). Crew climb from end 1 to end 2, so end 1 must be the bottom.
- Lift stops silently dropped by the game.
- Door walk paths not linked to the door's Open state.

Collision predictions were verified by walking test ships inside the game's designer.

One room check addresses lighting rather than pathfinding: it flags Mesh parts grouped under a room that has no Room part, because room lights never affect those parts and leave them lit as exterior geometry regardless of the light switch.

## Play checks

A ship can pass Finalize and still misbehave in flight. Drydock adds diagnostics (notes with suggested fixes, promoted to warnings when players can get stuck) for issues encountered while flying the Marram Light test ship:

- No player-reachable hold (the cargo window only opens from a room designated as a hold).
- Transporter missing a module, pads, or range—the game reports the ship lacks a transporter, or sensors limit its range to zero.
- Power plant or capacitor unable to sustain the warp drive, dropping the ship out of warp.
- Ground hull door that cannot be boarded or opened from outside (leaving you locked out with no crew aboard to operate the transporter).
- No Mission Status display, console, or Command Station—leaving only the pilot able to view time to arrival on the helm HUD (consoles show it on their lower screen, and command seats open the helm display via the sidebar).
- Boarding ramp teleporting walkers straight to the top or stranding them in midair past the end.
- Stepping off the side of a boarding ramp or stair into midair (warning). Outside the ramp's void, the game still treats you as aboard with no floor below, potentially blocking vertical movement until you step back on or walk out far enough to fall.
- Shut-door void allowing walkers to pass straight through a closed door.
- Low doorway header (`doorway-low`, note). The game clips geometry very close to the camera, letting you see through low door heads. Checked against the default human height (~75 in required); openings without doors are skipped.
- Inverted turret gunner view (`turret-view-turned`, note). The game's Symmetrical Copy leaves mirrored turrets flipped (`OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1399-1431`). Repair flips the gun axis and swaps base limits to match Drydock's mirror. Turrets without a Gun shape (often decorative figures) are ignored. Derived from source; not yet tested in game.

## Textures

Drydock manages palette slots, custom images, and wrap mapping for continuous plating across curved hulls. Its palette planner keeps designs within palette and memory limits, and built-in generators produce strake plating, wall panels, markings, windows, windscreens, and LCARS-style screens. Screen text uses two SIL Open Font License fonts bundled in `packages/core-rs/assets`.

Trim strips, text, and displays are stored parametrically alongside each sheet rather than baked solely into pixels, and markings and panel-line networks keep generator records so they can be regenerated after edits. These records live in Drydock's companion block inside the `.SoH` file; the game ignores them and reads only the sheets and parts.

### Prop sheets

A prop carries its texture sheet—strips, layers, screen styles, named colors, and fonts. Placed props share one palette slot per library sheet, and you can edit that sheet inside the ship like any other texture.

When the library sheet changes, **Update Props** behaves as follows:

| Ship sheet state | Update Props behavior |
|---|---|
| Unchanged | Replaces the sheet in the same slot and updates prop face coordinates. Other faces assigned to the sheet stay on their strips. |
| Changed | Keeps your customized sheet and imports the updated library sheet into a second slot, adding a note naming both sheets. |
| Changed, no free slot | Leaves the prop unchanged and reports a note. |

Drydock only reads library layers and fonts from the `textures` folder next to the library and never writes to it when placing or updating props.

Sheets containing a library image from the game retain that provenance flag so ships using them carry the appropriate license notice.

## Renders

Previews use a port of the game's renderer with materials, lighting, engine glow, screens, and cutaways. Because previews approximate the client, still inspect finished ships in game.

Library textures (IDs 0–128) are loaded from unmodified copies of the official repository images in `packages/core-rs/assets/textures`. Game pictures (consoles, access panels, status screens, world map) live in `packages/core-rs/assets/pictures`. Both folders ship with the official license permitting use in Shores of Hazeron designs.

## Boarding ramps

`addBoardingRamp` builds ramps you can walk up from the ground both landed and in space. Where stepping off a side or approaching from the ground would leave walkers floating, the builder leaves that edge open so walkers step off and fall naturally, just like at the ramp's end.

Every ramp uses the same builder and validation checks. If a ramp cannot be generated cleanly (for example, extending past the hull), Drydock reports the problem and its location.

The crew path ends 0.05 ft past the ground join plane so crew target the ramp mouth rather than standing out on the terrain. This has not yet been tested in game, so crew ordered aboard from the ground may be unable to use the ramp until verified.

## Hull tools

Undoable hull-shaping, loft, canopy, primitive, shape-editing, cut, and topology tools are available to scripts and Claude, including:

- **Lofts & hull wrapping:** `add_section_loft`, `add_loft_by_corners`, `edit_loft`, `convert_to_loft`, `remake_from_sections`, `replace_loft`, `set_follows_loft`, `wrap_rooms_in_hull`.
- **Cuts, booleans & plates:** `slice_part`, `cut_part`, `unite_parts`, `list_cuts`, `change_or_remove_cut`, `add_plates`, `loop_cut`, `knife_cut`.
- **Shaping & surface:** `push_pull`, `inset`, `subdivide_parts`, `bevel_edges`, `fillet_parts`, `bridge_openings`, `deform_part`, `decimate_parts`, `shell_part`, `conform_to_surface`, `split_faces_lengthwise`, `extrude_edges`.
- **Primitives, curves & canopy windows:** `add_shape`, `set_primitive`, `set_line_default`, `set_shape_points`, `set_shape_lines`, `set_shape_areas`, `make_canopy_window`, `set_canopy_window`.
- **Symmetry & arrays:** `symmetrize_part`, `edit_with_symmetry`, `keep_symmetric`, `keep_on_both_sides`, `array_part`.
- **Topology & part editing:** `move_elements`, `slide_elements`, `merge_points`, `merge_by_distance`, `dissolve`, `delete_elements`, `join_parts`, `separate_parts`, `join_faces`, `join_flat_faces`, `shade_faces`, `shade_parts_smooth`, `shade_parts_flat`, `mark_edges`, `change_part_type`, `extract_face_to_part`.

`edit_with_symmetry` provides live symmetry: it executes a batch of edits and mirrors the kept half onto the opposite side of every linked part. Small deformations can shift seam vertices slightly off the mirror plane (up to 5 cm or a couple degrees of twist); the wrapper snaps them back to the plane like Blender's Mirror modifier with Clipping, noting how many vertices moved and by how far.

Every hull tool refuses to generate invalid geometry. When a refusal suggests a working parameter (such as a radius or width), Drydock validates that value first by building the edit internally. All edits are plain serializable data that replay deterministically, so you can store edit recipes and execute them via `run_script`.

## Building from code (library only)

The library provides builders for:

- Shapes (boxes, wedges, cylinders, extrusions, and more)
- Rooms and their voids
- Doors between rooms
- Landing gear
- Stations and berths
- Generated walk paths

Newer tracked builders supersede most of the legacy helpers:

- `makeRoom` creates the same geometry as `addRoom` while recording room metadata so `reshapeRoom` and `removeRoom` can edit or delete it cleanly.
- `setSolid` adds blocking collision using a box or thin flat pieces matching the object's shape.
- `placeProps` inserts furniture from a prop library while staying linked to it.
- `makeGear` constructs folding landing gear from Mesh and Hull parts.

Legacy builders in the first list leave no metadata record.

Rooms can start Bright, Dim, or Dark and can be shielded from sunlight. Kit-furnished rooms can use `walls: 'none'`, generating a void plus a small hidden Room part to light the kit pieces (note that kit pieces do not block sightlines).

Use `addBarrierBox` to place invisible collision boxes for furniture, railings, and stair sides, since kit pieces do not block walking either. Extend each barrier from floor to head height—people can walk over low boxes.

The library also includes automatic repairs for check findings and `fitReport` to evaluate how rooms sit inside the hull.

Keep all rooms and kit pieces inside the Hull parts' bounding box. When outside a ship, the game renders its interior rooms only while you are within that box's diagonal plus 250 m of the ship's origin—and draws none of them if the ship is behind you beyond one diagonal. See [Claude tools](claude-tools.md) for the MCP wrappers around these edits, checks, and `fitReport`.

Three gate ships verify Drydock output against the game:

- **Gate13** — small shuttle built from scratch. Passes Finalize in Drydock; not yet walked in game.
- **Gate14** — detailed, textured shuttle with a lofted hull, nacelles, generated plating, markings, lit windows, and LCARS-style screens laid out by the palette planner. Passes Finalize in Drydock, but failed checks in game.
- **Marram Light** (`packages/tools/src/cli/newgate/`) — textured shuttle with stations, transporter, warp, boarding ramp, and screens that has been walked and flown in game. Built with a single command:
  - `--version 13` names it `Marram Light (V13)`.
  - Saved as a Starship when equipped with an FTL drive, or a Spaceship otherwise (since the game rejects a Starship without FTL).
  - `looks.ts` and `finish-looks.ts` accept `--version 13`, `--version=V13`, or `--version v13`, and reject missing values or another flag placed where the value belongs.

Without an empire, renders display a neutral placeholder name and flag styled in the game designer's colors.

## Functions for the app

All app- and tool-facing functions live in `@drydock-soh/core/api`, and every function taking a design rejects buildings.

- **Unified checks.** `allChecks(design, { shapeNotes })` combines game checks, collision/pathing checks, and operator-placement notes (appended after problems) so the `check` tool and the app's Launch tab always agree.
- **Route diagnostics.** `explainRoute(design, from, to, state)` traces crew routing using game rules and returns legs with lengths and climbs (straight line, walk path, ladder, lift, or hull exterior). On failure, it identifies the cause: no walk-path end with clear line of sight to start or target, no exit path through the hull, or a disconnected network (reporting the nearest gap, paths disabled by door/gear state, and dropped lift stops). Successful routes match `route`. Helpers `pathNetwork`, `isInsideShip`, `partStateIn`, `pathEnds`, `partFamily`, `canTransform`, `faceAttributes`, and `facePaint` keep selection and viewport rendering consistent.
- **Crew positions.** `crewSpots` returns world position and facing matching the game for station operators, console users, turret gunners, berth sleepers, post occupants, and medic patients (`facesOf` reads the same spots). `setOperatorPlace` moves or rotates a station operator as one undo step; console crew sit at the console face, so move the console instead.
- **Turret pieces.** Turrets are a single part in the game, but `moveTurretPiece(id, piece, matrix)` transforms one piece at a time as an undo step without disturbing the others:
  - `'base'` — Base shape, base axis, base pivot, and base limits.
  - `'gun'` — Gun shape, firing/reloading frames, gun axis, gun pivot (moves with the gun), gun limits, muzzle, and sight.
  - `'screen'` — gunner screen.
  - `'gunner'` — gunner position and look target.

  Fields move with the piece the game rotates during aiming and firing; single-piece mirroring matches full-turret mirroring; overlays, UV pins, seams, and face marks move along. `turretPiecePivots` returns the pivot of each piece (base pivot, gun pivot, gunner screen box center, and gunner position).

  Moving only the gunner screen or gunner position can rotate the gunner: the game levels the gunner frame to room gravity and aims it toward the screen box center unless a stored facing point overrides it (`OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21328-21349`). Moving the gunner position moves any stored facing point along with it. Moving the screen or gunner position also moves turret-set parts closest to that side (`turretSetSides` returns both lists); moving base or gun moves no other parts. Unlike the game designer (which only transforms entire turrets via `transformParts`), `move_turret_piece` exposes this per-piece edit.
- **Part modules.** `partModule(design, id)` returns the active module, valid options, and—for shield/sensor stations—whether that station is the active one (`null` if unconfigurable or a legacy turret). `setPartModule(id, cid)` swaps only the module as one undo step. The ship uses the lowest-ID shield station and lowest-ID sensor station (`OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6110-6134`). Reports include the game's CREW section (`OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:2939-2959`).
- **Crew roles.** `crewRoles(design, { quality, problems })` backs the Crew section: autopilot status, officer readiness, per-station/console/turret rows, crewed bays, transporter requirements, berths, life support, and doors. Pass precomputed problems or let it run checks; `CREW_JOBS` defines row order.
- **Working parts in props.** Props may contain stations, consoles, fittings, and turrets (see [Furniture](guide/furniture.md)). `PROP_PART_TYPES` lists allowed types with their roles and groups, while a companion table lists every disallowed type and why (enforced by tests whenever new part types are added). Internal ties are remapped per placed copy so panels reference their own copy's station. Placement notes report what each new working part needs.

  Placed copies inherit library modules, crew spots, and turret poses until customized; edits become overrides (`propOverrides` reports `module`, `spots`, and `shape`). Update preserves overrides and Revert restores library defaults.
- **Placed prop rooms.** `placedRooms(design, lib, prop, matrix, companion?)` determines a prop's room group—and both side rooms for door props. Non-door props use the room containing their center; door props use the room containing the center on the front side and the stored front direction. Missing rooms appear in `unfound`. The app panel, linked paste, and `place_prop` share this helper.
- **Door record matching.** Two door records count as equal when they share identical keys and every numeric field agrees within `1e-6`, avoiding false diffs from rounding. Prop standing, Update, and Revert use this rule. Like Update, Revert preserves paths whose waypoint layout differs from the library and reports a note.
- **New shape type.** `newPartTypeOf(companion)` and `setNewPartType('Hull' | 'Mesh')` persist the **As Mesh (detail)** checkbox in companion data; unknown values are preserved untouched.
- **Station sets.** `stationSets` groups a station, console, or turret with its terminal fittings (screen plate, chair, furniture). Parts join the nearest set when their bounding-box center is within 3.5 ft of the screen or crew spot and no box dimension exceeds 3 m; parts in the station's room join regardless of group name. Passing the full set to `transformParts` moves the terminal as one undo step. Turret sets (`kind: 'turret'`) anchor to the gunner screen center and gunner position; turrets never join station sets, so stale companion entries attempting to add one are flagged.
- **Assemblies and groups.** `belongings(design, companion)` maps panel lines to their hull and fittings to their station/console/turret set; `linesOn(design, companion, parts)` returns panel-line faces on given hulls; `volumeParts(design)` lists boxes added by Finalize for hull volume. `groupParts`, `setGroup`, and `ungroup` manage named groups in companion data without altering the game's group field.
- **Untracked interior edits.** For rooms created without a Drydock record (`makeRoom` rooms use `reshapeRoom` and `removeRoom`), `editRoom` and `deleteRoom` modify or remove a room and its voids as one undo step, reporting sibling voids plus any doors or paths left behind.

  `addLift` builds a lift with car, void, and stops; `setLiftStops` replaces stops. New lifts use Artificial gravity to match community designs. Lifts are capped at 31 stops—the game allows creating more, but stores the count in 5 bits, corrupting higher counts on reload.
- **Companion block.** Drydock appends metadata the game cannot store—rooms, station-set edits, saved route probes—in a trailing block inside `.SoH` files after the game's data, leaving the file unchanged to the game client. See `packages/core-rs/rust/src/companion/block.rs` for the layout, `inside.rs` for serialization, and `packages/tools/src/companion-inside.ts` (`splitSoh`, `withCompanion`) for splitting/merging. `loadDesign` handles files with or without a block; `readCompanion` and `writeCompanion` access text alone (joined-face metadata lives in open-design meshes, so only `inside.takeIn` and saves via `inside.beside` persist it; see `companion/faces.rs` for how faces are re-matched after external edits). `companionPathOf` returns the legacy `<design name>.drydock.json` path, still read and folded into the design on the next save.

  Deleting a part removes its companion entries (name, station-set membership, hidden faces, texture marks) in the same undo step, and undo restores them—preventing ID reuse from inheriting stale metadata.

  `staleEntries` reports entries referencing missing parts (for instance after external edits); they persist until cleared via `dropStaleEntries`.

  Drydock never overwrites a companion written by a newer version or an unreadable legacy file: the design opens with a warning, newer blocks pass through untouched on save, and station-set/probe edits stay refused until fixed or removed. Unknown fields—and decks/outfits from older versions—round-trip untouched.

  `setStationSet`, `saveProbe`, and `deleteProbe` are companion edits sharing the design's undo history.
- **Asynchronous checks.** `CheckHost` holds a document and history and runs checks after each edit; `CheckClient` connects over a message port. Viewport updates render immediately while the problem list indicates it is updating; stale check results are discarded.

  Drag steps skip checks and pause check execution until the drag ends. `checksFor(version)` awaits the check for a specific edit version (resolving early if a drag blocks it or checking fails). Errors are forwarded to `onChecksFailed` without halting the host.

  `setShapeNotes` toggles shape notes. `save()` returns design bytes plus companion text (`null` when absent or unreadable, preserving what is on disk) and reports whether the companion was unreadable on open. It also emits a companion payload for empty companions when a legacy sidecar file sits at the target path, preventing stale sidecar entries from loading later. Timing callbacks fire via `onTiming`.

  In `packages/tools`, `startCheckWorker` is a library helper that runs `CheckHost` on a Node.js worker thread via `packages/tools/src/worker/check-worker-boot.mjs`. The Electron desktop app runs its own `packages/app/src/worker/check-worker.ts`, and the standalone MCP server runs `Session` in-process. On AEC Starseeker (1,236 parts), the first check takes ~1 s and subsequent checks take ~0.3 s (see [Core](core.md) for benchmark details).
- **Room contents.** `placeOn`, `arrayContents`, `mirrorContents`, `alignContents`, and `spaceContents` place and arrange objects inside rooms, and `contactOn` previews where `placeOn` will land.
- **Saved rooms.** `saveRoom` writes rooms into an open prop library; `placeRoom` and `placeProps` insert them; `savedRooms` and `roomCopies` inspect libraries and designs.
- **Cost.** `roomCost` and `roomCosts` report each room's share of the game's memory limit.

All of these helpers are exposed via [Claude tools](claude-tools.md); interior edits are also accessible from `run_script`.

## Import, smoothing, shape checks, and fitting

`importMesh` imports OBJ, STL, and glTF/GLB models. Specify the source unit and up axis so Drydock scales to feet and rotates Y-up formats (such as glTF) to Z-up. You must explicitly choose a target: `'hull'` creates blocking Hull parts, while `'mesh'` creates walkable-through Mesh parts (matching the game's import).

Run `previewImport` first to check how much of the game's 120,000,000-byte memory budget the import consumes. Imports preserve file winding and flip only faces opposing their shell; use `orient: 'outward'` to point closed shells outward, or `orient: 'file'` (`soh import --winding file`) to leave winding completely untouched (ideal for single-sided interior kit pieces).

Drydock rejects imports before allocating geometry if:

- The file exceeds 64 MB.
- Triangle count cannot fit within Drydock's 1,200,000,000-byte safety cap (10× the game limit).
- Available WASM memory cannot build the import in one pass (the error estimates how many triangles fit).

Imports exceeding the game limit still complete, accompanied by a note that Finalize will reject the design.

For Blender interior kit pieces, you can assign palette slots per material, configure self-illumination (screens/light panels) and opacity (decals), set a shared `group`, preserve authored normals with `normals: 'file'`, and convert glTF vertex colors to corner glow via `glow`.

For reusable furniture, prefer a prop library ([Furniture](guide/furniture.md)). For kit pieces, import everything into one library design (grouping parts by piece name) and insert them with `placeKit` (or `soh place`), which copies the piece, transforms it, assigns the room's group, and merges new images onto shared palette sheets without duplicating images already in the ship.

Drydock smooths normals by crease angle (40° default), splitting any face run whose cumulative bend exceeds the angle at its sharpest crease. Round shape builders default to smooth shading; `smoothParts` and `flattenParts` update shading on existing parts.

Each builder call is capped at 10,212,765 triangles (Drydock's 10× safety limit). `array`, `mesh`, `loft` (with lengthwise strips), `placeKit`, and `splitLengthwise` preflight triangle counts and refuse oversized builds. Profiles for `extrude` and `loft` allow up to 512 points; loft sections allow up to 8,192 points total. Scripts allow up to 40,851,060 total triangles across all builds and edits (see [Claude tools](claude-tools.md#triangles)). Loaded designs keep their existing normals until you change them.

`setEffectIntensity(faces, value, at?)` scales surface-effect strength per face corner (default `1`).

`projectPartUV` matches the game designer's planar, cylindrical, and spherical UV projections numerically.

`soh check --shape` and `checkDesign(design, { shapeNotes: true })` enable shape notes: back-lit faces, collapsed/sliver faces, hull T-junctions, void shells misread by the game's inside test, ragged seams, thin wedges, flat bands on smooth parts, and shading lines. `checkDesign` also accepts `exactCompressed: false` for fast approximate sizing on large ships and rejects unknown options.

See the [Blender workflow](blender-workflow.md) for modeling hulls in Blender and importing them into Drydock.

## `soh` command line

Run `soh` from `packages/tools` (examples commonly write generated files under `packages/tools/out/`):

```bash
cd packages/tools
npm run soh -- info path/to/Design.SoH
npm run soh -- check path/to/Design.SoH
```

Every command except `roundtrip` supports spacecraft only and refuses building blueprints.

| Command | Description |
|---|---|
| `info <file>` | Prints design summary: name, structure, streamlining, description (matching the Properties dialog), type, part counts by kind, and format versions. |
| `check [--shape] <file>` | Runs Finalize, collision, and pathing checks with reasons, fixes, and affected parts/points. `--shape` appends shape notes (back-lit normals, collapsed/sliver faces, hull T-junctions, misread void shells, ragged seams, thin wedges, flat bands, shading lines). |
| `paths <file>` | Lists walk paths and ladder paths with endpoints in meters and feet. |
| `render <file> <out.png> [--view v[,v...]]` | Renders a PNG view, multi-view contact sheet, or custom camera (`--eye x,y,z --target x,y,z`). Supports cutaways, overlays (voids, paths, problems), size, look, background, textures, lighting, empire colors, and door/gear states. Run `npm run soh -- help` for all flags. |
| `import <mesh> --out <design.SoH> [--into <design.SoH>] [--name <name>] [--units m\|ft\|<feet per unit>] [--up y\|z] [--target hull\|mesh] [--split] [--crease <deg>] [--normals smooth\|file] [--winding keep\|outward\|file]` | Imports an OBJ, STL, glTF, or GLB model as Hull parts (or Mesh with `--target mesh`) into a new design or a copy of `--into` written to `--out`. New designs default to a sanitized filename (`--name` overrides). Prints triangles, flipped faces, parts, and memory first; imports over the 120,000,000-byte game limit still write with a warning (only refusing above the 10× safety limit or 64 MiB file cap). Kit flags: `--material <name>=<slot>`, `--self-illumination <name>=<0-1>`, `--opacity <name>=<0-1>`, `--group <name>`, `--normals smooth\|file`, `--glow`, `--winding keep\|outward\|file`. Run with `--help` for details. |
| `place <design.SoH> --library <kit.SoH> --plan <placements.json> --out <design.SoH>` | Places interior kit pieces (grouped by name) from a library design according to a JSON plan. Writes only to `--out` and writes nothing if any placement is refused. Run with `--help` for plan format and palette rules. |
| `fit <design.SoH> --ref <view>=<png>... --length-ft <n> [--beam-ft <n>] [--height-ft <n>] [--contrast <n>] [--out <dir>] [--parts hull\|hull+mesh]` | Scores how well the design silhouette matches reference drawings per view, optionally writing overlays to `--out`. Real drawings score slightly below `1.000` depending on resolution. Warns when a kept piece is under 15% of the largest piece (possible label/stray mark that still counts toward the score). Run with `--help` for details. |
| `roundtrip <dir>` | Loads and re-saves every `.SoH` recursively under `<dir>`, reporting byte mismatches. On the full archive `Blueprints` folder, exiting `1` due to `Items/Brain.SoH` and `Items/Lungs.SoH` is expected (item designs are out of scope); run against `Blueprints/Spacecraft` or `Blueprints/Buildings` for a clean pass. |
| `gate <Scout.SoH> <outdir> [--sample <file>] [--gear <file>]` | Generates gate ships for in-game comparison. `--sample` adds Gate4 (the named design with only its name changed). `--gear` specifies the landing-gear source (defaults to archive `Pirates/SeledonShipMilitary.SoH` next to Scout's folder). |
| `gate --max <outdir>` | Rebuilds Gate14 with increasing detail until hitting the first game limit, writing `limits.md` with measurements and saving `Gate14-Max.SoH` (the highest passing step, if any). Intended for measurement rather than in-game testing. |
