# Core library and soh command line

The core library reads, writes, edits and checks designs. The desktop app, the Claude tools and the `soh` command line are all built on it. Its supported interface is the curated API, which our code imports as `@drydock-soh/core/api`. The library is written in Rust, and the API is TypeScript over it (`packages/core-rs/src/api`). [Core](core.md) tells how the parts work together, and how to build it.

In a page of a browser, wait for `ready()` (from `@drydock-soh/core-rs`) before you call the API. In Node and in a worker, the first call loads the core. A design that the API gives is an object that stands for a design in the core. Its fields are read when you ask for them. Never change them: use an edit.

## `.SoH` files

Drydock's file-format code reads and saves every spacecraft and building blueprint in the archive without changing a byte. The archive is the set of designs shipped with the game's released source (v.7b2). The same holds for files saved by the current OpenShores game client.

For now, every part of Drydock built on the file-format code works on spacecraft only. That means the library's supported interface and the `soh` command-line tool (see [soh command line](#soh-command-line)), except for the `soh roundtrip` command. Buildings aren't supported yet: Drydock refuses a building design with a message saying so.

## Editing

You can add, move, scale and replace parts, change part settings and design properties, and undo every edit.

Drydock reads and sets a design's name, description, structure and streamlining the same way the designer's Properties dialog does. In the library, use `designProperties` and `setDesignProperties`; `soh info` shows them. Drydock trims the name, and the name has to be one the game accepts: at most 30 characters, single spaces only, and none of `/ \ : ! | % < > &`.

## Game checks

This part of the library ports the game designer's Finalize report. It finds the same problems at the same severities and calculates the same values (mass, acceleration, power, hull volume). The values were checked against the game's report for one design (Rocket, from the archive), and the warnings for three: Scout and Atlantis from the archive, and Lancer, a player's design.

## Collision and crew-pathing checks

The game doesn't run these checks. They catch the usual causes of "I popped out into the hull" and "my crew won't go there":

- Room voids run through walls, leave gaps between them, or have holes.
- Walk paths don't join into one network, or run through solid parts.
- The crew can't reach a station, berth or post. A station counts as reached when a berth of the right kind puts its crew member close enough to sit down, or in a clear straight line to it, as the game decides. Then the station needs no walk path.
- A ladder has its top end first, so the crew climb it upside down (`ladder-points-down`, a warning). The game's climber goes from end 1 to end 2, so end 1 has to be the bottom.
- The game silently drops a lift stop.
- A door's paths aren't tied to its Open state.

Walk-throughs of test ships in the game's designer confirmed the collision predictions.

One room check is about light rather than walking. It finds Mesh parts in a room's group when the room has no Room part. The room's lights never reach those parts, so they stay in outside light whatever the light switch is set to.

## Play checks

Finalize can pass a design even when it doesn't work properly in flight. Every one of these problems came up while flying the Marram Light, one of Drydock's test ships. For each, the checks add a note with the fix, and the note is a warning when the problem can leave you stuck:

- No player can reach the hold. The cargo window only opens from a room set as a hold, so with no hold room you can't open it at all.
- A transporter has no module, no pads or no range. The game then says the ship isn't equipped with a transporter. Or the transporter works but reaches nowhere, because the ship's sensors set its maximum range.
- The power plant or capacitor can't keep the warp drive running, so the ship drops out of warp.
- You can't board through a ground hull door, or can't open it from outside. With no crew aboard to run the transporter, that door is the only way in, so you're locked out of your own ship.
- There's no Mission Status display, console or Command Station, so only the pilot sees the ship's time to arrival, on the helm HUD. A console's lower screen shows that time, and from a command seat the sidebar opens the helm display, which shows it too.
- A boarding ramp moves walkers to the top in one step, or leaves them standing on air past its end.
- Stepping off the side of a boarding ramp or stair leaves you standing on air (a warning). You're outside the ramp's room void, but the game still counts you as aboard, so it finds no floor below you and moving up or down from there can be blocked. To get out, step back onto the ramp, or walk outward until the game lets go and you fall.
- A shut-door void lets people walk straight through a closed door.
- The head of a doorway is too low (`doorway-low`, a note). The game does not draw what is very near to the eyes of a person. When a person walks below a low head, the view goes through it. The note is for the default human of the game, and gives the height that is necessary, approximately 75 in. It does not look at doorways that have no door.
- A turret's gunner view is turned over against its base (`turret-view-turned`, a note). The game's Symmetrical Copy leaves a mirrored turret in this condition (`OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1399-1431`). The repair turns the gun axis over and swaps the base limits, as Drydock's own mirror does. A turret with no Gun shape, as a decor figure often is, gets no note. This comes from the source and is not tried in the game yet.

## Textures

Drydock handles palette slots and images, plus wrap mapping to keep plating continuous over curved hulls. A palette planner keeps a design within the game's palette and memory limits. Drydock also makes strake plating, wall panels, markings, windows and windscreens, and LCARS-style screens. The lettering on the screens uses two fonts bundled in `packages/core-rs/assets`, under the SIL Open Font License.

Drydock keeps trim strips, texts and displays as settings, not as pixels, and draws them with the sheet. It also keeps a record of each mark and each network of panel lines, and makes them again from this record when you change them. These records are in the companion data in the `.SoH` file. The game does not read them. It gets only the sheets and the parts.

### Prop sheets

A prop brings its sheet with it: the strips, the layers, the screen styles, the colors that have a name, and the fonts. In the ship, you can change this sheet as you change your own. All the props of a library that use the sheet share it, thus they share one palette slot.

When the sheet changes in the library, Update Props does one of these:

| Sheet in the ship | Result of Update Props |
|---|---|
| Unchanged | Drydock replaces it, in the same slot. The faces of the props get their new places on it. The other faces that you put on the sheet stay on their strips. |
| Changed | Drydock keeps your sheet. The sheet of the library comes in as a second texture, on a different slot. A note gives the two names. |
| Changed, with no free slot | The prop stays as it is, and a note tells you. |

Drydock reads the layers and the fonts of a library only from the `textures` folder next to the library, and never writes in that folder when you place or update a prop.

A sheet with a picture of the game's own library carries this fact with it, and the ship then has the notice of the license of that picture.

## Renders

Previews come from a port of the game's renderer, with materials, lights, engine glow, screens and cutaways. They approximate the game client, so you still need to look at the design in the game. Drydock draws each library texture (ids 0 to 128) from a copy of the official repository's image, bundled in `packages/core-rs/assets/textures`. It draws the game's pictures (consoles, access panels, status screens, the world map) from `packages/core-rs/assets/pictures`. These files are licensed for use in Shores of Hazeron ships, and each folder keeps the official license alongside them.

## Boarding ramps

`addBoardingRamp` builds a ramp people can walk up from the ground, both when the ship is landed and in space. On some sides of a ramp, stepping off the side, or walking up to it from the ground, would leave you standing on air. The builder leaves those sides open, so you step off and fall, just as at the end of the ramp.

Drydock builds every ramp the same way and checks it with the same tests. When the builder can't make a clean ramp (when it runs out past the hull, for example), it tells you so and where the problem is.

The crew path ends 0.05 ft past the join plane (where the ramp meets the ground), just outside the hull. That puts the end the game sends crew to at the ramp's mouth rather than out on the ground. This hasn't been tested in the game yet, and until it is, crew ordered aboard from the ground may not be able to use the ramp.

## Hull tools

The library has eighteen tools for shaping the hull itself, each one an undoable edit. Scripts and Claude can use them: `add_section_loft`, `slice_part`, `cut_part`, `add_plates`, `loop_cut`, `push_pull`, `inset`, `subdivide_parts`, `bevel_edges`, `fillet_parts`, `symmetrize_part`, `edit_with_symmetry`, `array_part`, `bridge_openings`, `deform_part`, `decimate_parts`, `shell_part` and `knife_cut`.

Live symmetry is the `edit_with_symmetry` wrapper. It runs a list of edits, then rebuilds the far half of each linked part from the half it kept. A small deform can push corners off the plane (up to 5 cm, a twist of a degree or two). The wrapper snaps them back onto it, the way Blender's Mirror modifier holds them with Clipping, and the edit's notes say how many corners moved and how far.

Every tool refuses to make faulty geometry. Sometimes a refusal suggests a working value (a radius, a width), and the tool builds the edit with that value before suggesting it. Every edit is plain data and replays to the same bytes, so you can keep a list of edits as a recipe, and `run_script` can run the whole list at once.

## Building from code (library only)

The library can build:

- Shapes (boxes, wedges, cylinders, extrusions and more).
- Rooms with their voids.
- Doors between rooms.
- Landing gear.
- Stations and berths.
- Generated walk paths.

The app and the Claude tools make most of these with newer functions:

- `makeRoom` makes the same parts as `addRoom`, and also keeps a record of the room. `reshapeRoom` and `removeRoom` then change or remove it.
- `setSolid` makes objects stop people, with a box or with a few flat pieces that follow their shape.
- `placeProps` places furniture from a prop library, and the copies stay linked to it.
- `makeGear` makes landing gear that folds, from Mesh and Hull parts.

The functions in the first list keep no record of what they make.

A room can start Bright, Dim or Dark, and you can keep it out of the sunlight. A room furnished with kit pieces can have no walls of its own (`walls: 'none'`). It gets its void and a small hidden Room part, which lights the kit pieces. Kit pieces don't block sight, so a room with no walls doesn't block sight into the next room.

`addBarrierBox` adds an invisible box nobody can walk through. Use it for furniture, railings and the sides of stairs, since kit pieces don't block walking either. Make it run from the floor to head height, because people walk over a low box.

The library can also repair the problems the checks find, and `fitReport` shows how the rooms fit the hull.

Keep every room and kit piece inside the box the Hull parts occupy. When you're not aboard, the game only draws a ship's rooms while you're within that box's diagonal plus 250 m of the ship's origin. When the ship is behind you and more than one diagonal away, the game draws none of it. The Claude tools (see [Claude tools](claude-tools.md)) offer these edits, the checks and `fitReport`.

The library built three gate ships, test ships for comparing Drydock's output with the real game:

- Gate13 is a small shuttle, built from an empty design. It passes Finalize in Drydock's checks, but nobody has walked it in the game yet.
- Gate14 is a detailed, textured version built the same way. It has a lofted hull, nacelles, generated plating, markings, lit windows and LCARS-style screens, all placed by the palette planner. It also passes Finalize in Drydock's checks, but it failed its checks in the game.
- The Marram Light (`packages/tools/src/cli/newgate/`) is the gate ship people have walked and flown in the game: a textured shuttle with stations, a transporter, warp, a boarding ramp and screens. One command builds it.
  - With `--version 13`, the design is named "Marram Light (V13)".
  - Drydock saves it as a Starship when it has its FTL drive, and as a Spaceship without one, because the game fails a Starship with no FTL drive.
  - `looks.ts` and `finish-looks.ts` accept the version as `--version 13`, `--version=V13` or `--version v13`. They refuse a `--version` with no value, or with another flag where the value should be, and print a message.

Without an empire, a render shows a neutral placeholder name and flag, with themed faces in the game designer's colors.

## Functions for the app

These parts of the library serve the desktop app and the Claude tools, and all of them are in the curated API (`@drydock-soh/core/api`). Each one that takes a design refuses a building.

- **All checks in one call.** `allChecks(design, { shapeNotes })` runs the game's checks, the collision and pathing checks, and the notes about badly placed operators together, with the notes after the problems. The `check` tool and the app's problem list both use it, so they agree.
- **Route failures.** `explainRoute(design, from, to, state)` follows the crew route the way the game does. It returns the route's legs, each with its length and climb. A leg is a straight line, a walk path, a ladder, a lift, or the route around the hull. When the route fails, `explainRoute` says why:
  - No walk path end is in clear line of the start or the target.
  - No path leads out through the hull.
  - The walk-path network is in separate pieces. The result then also gives the nearest gap, the paths turned off by a door's or the landing gear's state, and every lift stop the game drops.

  For every route that doesn't fail, the result matches `route`. `pathNetwork`, `isInsideShip`, `partStateIn`, `pathEnds`, `partFamily`, `canTransform`, `faceAttributes` and `facePaint` give the app the data it needs to draw and select the same things.
- **Crew positions.** `crewSpots` gives the position and facing of each of these, as the game places them: a station's operator, a console's user, a turret's gunner, a berth's sleeper, a post's occupant, and the patient at a medic station. `facesOf` reads from the same spots. `setOperatorPlace` moves or turns a station's operator as one undo step. A console's crew sit at its face, so to move them, move the console.
- **Turret pieces.** In the game, a turret is one part. `moveTurretPiece(id, piece, matrix)` moves, turns, scales or mirrors one piece of a turret as one undo step, and does not change the other pieces:
  - `'base'`: the Base shape, the base axis, the base pivot and the base limits.
  - `'gun'`: the Gun shape and its firing and reloading frames, the gun axis, the gun pivot, the gun limits, the muzzle and the sight. The gun pivot is the gun's hinge, so it moves with the gun.
  - `'screen'`: the gunner screen.
  - `'gunner'`: the gunner's place and the point the gunner looks at.

  The fields go with the piece that the game turns them with when it aims and fires the turret. A mirror of one piece uses the same rule as a mirror of the whole turret. Overlays, UV pins, seams and face marks on the moved piece go with it. `turretPiecePivots` gives the point that each piece turns about: the base pivot, the gun pivot, the center of the gunner screen's box, and the gunner's place.

  A move of the gunner screen alone, or of the gunner's place alone, can turn the gunner. The game levels the gunner's frame with the room's gravity and points it from the gunner's place to the center of the gunner screen's box. Only a stored facing point turns the gunner away from that direction (`OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21328-21349`). Thus, when the turret has no facing point, the gunner always faces the screen. A move of the gunner's place takes a stored facing point with it. A move of the gunner screen also moves the parts of the turret's set that are nearer to the screen. A move of the gunner's place also moves the parts of the set that are nearer to the gunner. `turretSetSides` gives the two lists. A move of the base or the gun moves no other part. This rule is Drydock's own: the game's designer moves a turret only as one part, and `transformParts` still does that. The tool is `move_turret_piece`.
- **Modules on parts.** `partModule(design, id)` gives the module of a station, console or turret, the modules that fit it, and, for shields and sensors, whether this station is the one that counts. It is null for a part with no module to choose, and for a turret that an older version of the game saved. `setPartModule(id, cid)` swaps the module as one undo step and changes only that setting. The ship uses the shield module and the sensor module of one station each. Drydock takes the station with the lowest part id, and the report uses the same station (`OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6110-6134`). The report has a CREW section, as the game prints it (`OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:2939-2959`).
- **Crew roles.** `crewRoles(design, { quality, problems })` gives what the app's Crew section shows: whether the ship flies itself, whether an officer is ready, a row for each station, console and turret, the bays crewed, the transporter and its needs, the berths, the life support and the doors. Give it the problems that you have already, or it runs the checks. `CREW_JOBS` gives the order of the rows.
- **Working parts in props.** A prop can hold stations, consoles, their fittings and turrets, as [the app guide](guide/furniture.md) lists. `PROP_PART_TYPES` gives each part type that a prop can hold, with its role and its group. A second table gives every other part type with the reason that a prop cannot hold it. A test fails when a new part type is in neither table. Ties inside a prop are numbered again in each copy, so a panel in one copy names the station of that copy. After a placement, notes tell what each new working part needs.

  A placed copy keeps the library's module, crew spots and turret pose until you change them on the copy. Then each is an override: `propOverrides` names `module` and `spots`, and a changed turret pose is a `shape` override. Update keeps an override and Revert gives the library's value back.
- **Rooms of a placed prop.** `placedRooms(design, lib, prop, matrix, companion?)` gives the room group for the prop, and for a door prop the room on each side. For a prop with no door, the room is the one that holds the middle of the prop. In a doorway, that is the room on the side of the door where the middle is, and on the door itself the door's stored front. A side with no room is in `unfound`. The app panel, a linked paste and `place_prop` all use it, so they agree.
- **Door records in props.** Two door records match when they have the same keys and each number is within 1e-6 of the other. Thus a value that is a little different across a rounding edge is not a change. The prop's standing, Update and Revert use this same test. Revert, as Update does, keeps a path whose marks are laid out in another way than the library's path, and says so.
- **Type of new shapes.** `newPartTypeOf(companion)` and `setNewPartType('Hull' | 'Mesh')` read and set the Hull or Mesh choice that the app's **As Mesh (detail)** tick keeps in the companion. A value that Drydock does not know is kept as read and is not used.
- **Station sets.** `stationSets` finds the parts making up one terminal with each station or console: its screen plate, chair and furniture. A part joins the nearest station's set when the center of its box is within 3.5 ft of the station's screen or crew spot, and no side of its box is over 3 m. A part in the station's room joins the set whatever its group is called. Running `transformParts` on a set's members moves the whole terminal as one undo step. A turret is the center of a set too (`kind: 'turret'`), from two points: the center of its gunner screen's box and its gunner's place. A turret never joins the set of a station, and a companion entry that adds one to a station's set is stale.
- **Things and groups.** `belongings(design, companion)` gives what belongs to which part: the panel lines of a hull, and the set of a station, console or turret. `linesOn(design, companion, parts)` gives the faces of panel lines that lie on these hulls. `volumeParts(design)` gives the boxes that Finalize added for hull volume. The edits `groupParts`, `setGroup` and `ungroup` keep named groups in the companion. They do not change the group field that the game reads.
- **More interior edits.** These are for rooms with no record. For a room from `makeRoom`, use `reshapeRoom` and `removeRoom`. `editRoom` reshapes a room together with its room voids, and `deleteRoom` removes a room together with its room voids, each as one undo step. In their notes, each names the other voids in the room's group, and the doors and paths left at a deleted void.

  `addLift` builds a lift with its car, room void and stops, and `setLiftStops` replaces the stops. A new lift has Artificial gravity, like the community's lifts. A lift can have at most 31 stops: the game's designer allows more, but stores the count in 5 bits, so extra stops read back wrong.
- **Companion.** The game has nowhere to keep rooms, station-set changes or saved route probes, so Drydock keeps them in a block of its own behind the bytes the game reads in the `.SoH`. The game stops where its data ends, so the ship is the same to it. `packages/core-rs/rust/src/companion/block.rs` has the block's layout, `inside.rs` makes its text and reads it, and the tools' `companion-inside.ts` (`splitSoh`, `withCompanion`) takes a file apart and puts it together. `loadDesign` reads a file with a block as it reads one without. `readCompanion` and `writeCompanion` read and write the text alone: the joined faces of a ship are in the text, but stand in the meshes of an open design, so only `inside.takeIn` and a save (`inside.beside`) carry them. `companion/faces.rs` has their layout and how they are found again after another program changed the ship. `companionPathOf` gives the name of the file next to the design, `<design name>.drydock.json`, that an earlier Drydock kept the text in; it is still read, and taken into the design at the next save.

  When an edit deletes a part, what the companion keeps for that part goes with it in the same undo step: its name, its place in a station set, its hidden faces and its texture marks. An undo brings them back. So a new part that gets the same id does not get them.

  `staleEntries` lists entries naming parts that the design doesn't hold, for example after another program deleted a part. Drydock reports them, and they stay in the file until `dropStaleEntries` removes them.

  Drydock never overwrites a companion written by a newer Drydock, nor an old companion file it can't use. The design opens with a warning, a save puts a newer block back as it was, and Drydock refuses station-set and probe edits until it's repaired or removed. Entries and keys this version doesn't know are written back unchanged, and so are the decks and outfits an earlier version kept.

  `setStationSet`, `saveProbe` and `deleteProbe` are companion edits, each one undo step in the same history as the design's edits.
- **Separate checks.** `CheckHost` holds a document and its history and runs the checks after every edit. `CheckClient` is the other end of a message port. The view gets the edit at once, and the problem list shows it's updating until the check for that version arrives. A result older than the one already held is discarded.

  A drag step asks for no check, and checks never run during one. `checksFor(version)` lets a caller, such as a Claude call, wait for the check of its own edit. The wait ends if a drag prevents that check or the check fails. If a check throws, the host reports it through `onChecksFailed` and keeps going.

  `setShapeNotes` turns on shape notes for the checks. `save()` returns the design's bytes and the companion's text. The text is `null` when the design has no companion, and also when the design's companion file couldn't be read, in which case the host keeps what is there. `save()` also says whether the companion was unreadable when the design opened.

  `save()` also gives a text for a design with nothing to keep: a host writes that one when an old companion file lies where the design is saved, so its entries are never read for this design. The host reports how long each check took (`onTiming`).

  In `packages/tools`, `startCheckWorker` runs a `CheckHost` on a Node worker thread, so checks don't block the standalone server or Electron's main process. The worker starts through a small boot file (`check-worker-boot.mjs`), which loads the TypeScript entry.
  On the AEC Starseeker (1,236 parts), the first check takes about 1 second, and a check after one edit takes about 0.3 seconds. [Core](core.md) has the figures and the command that measures them.

- **Contents of rooms.** `placeOn`, `arrayContents`, `mirrorContents`, `alignContents` and `spaceContents` place and arrange what stands in a room, and `contactOn` tells where `placeOn` would put it.
- **Saved rooms.** `saveRoom`, sent to a prop library, keeps rooms as a prop. `placeRoom` and `placeProps` place them. `savedRooms` and `roomCopies` tell what a library and a design have.
- **Cost.** `roomCost` and `roomCosts` tell what each room takes of the game's memory limit.

The Claude tools offer these functions too; [Claude tools](claude-tools.md) describes them. The interior edits are available in `run_script`.

## Import, smoothing, shape checks and fitting

`importMesh` imports an OBJ, STL or glTF/GLB model. You give it the file's unit and up axis, and it scales the model to feet. For a Y-up file such as glTF, it also turns the model so Z is up, as the game expects. You have to say what the model becomes, since there's no default. `target: 'hull'` makes Hull parts, which block walking. `target: 'mesh'` makes Mesh parts, which people can walk through, as with the game's own import.

Before anything changes, `previewImport` shows how much of the game's 120,000,000-byte memory limit the import will use. The import keeps the file's winding and only turns faces wound against the rest of their shell. `orient: 'outward'` also turns every closed shell to face out. For pieces you wound exactly as you want them, such as interior kit pieces seen from one side, use `orient: 'file'` (`soh import --winding file`), and the import turns no faces at all.

Drydock refuses a file before building anything when:

- The file is over 64 MB.
- Its triangles can't fit under Drydock's safety limit of 1,200,000,000 bytes (ten times the game's limit).
- It has more triangles than Drydock has memory to build in one import. The message gives about how many fit.

An import past the game's limit is still made, with a note saying Finalize will refuse the design.

Interior kit pieces come in from Blender through the same import, with a few more options. You pick a palette slot for each named material's faces, and can give a material self-illumination (for screens and light panels) or opacity (for decals). `group` puts all of a piece's parts in one group. `normals: 'file'` keeps the normals you modeled. `glow` turns glTF vertex colors into the game's corner glow, converted so they look the way they did in Blender.

For furniture that you use in many designs, a prop library is usually better: refer to [Furniture](guide/furniture.md). For kit pieces, import every piece into one library design, then place pieces into a ship with `placeKit` (`soh place` on the command line). A piece is the set of parts sharing a group name. Each placement copies the piece, moves it and puts it in the room's group. It puts the pictures of the piece onto shared sheets of the palette, but not those that the ship already has.

Drydock smooths normals by crease angle, 40 degrees by default, so curves look round and sharp edges stay sharp. If a run of faces bends by more than that angle in total, Drydock cuts it at its sharpest bend, so shading never blends across that bend. The round shape builders use smooth shading by default. `smoothParts` and `flattenParts` change the shading of existing parts.

One builder call makes at most 10,212,765 triangles. This is Drydock's safety limit, ten times what a full design can have in the game. `array`, `mesh`, `loft` with lengthwise strips, `placeKit` and `splitLengthwise` count the triangles they'd make before building, and refuse if the count is over that. An `extrude` or `loft` profile can have at most 512 points, and a loft's sections at most 8,192 points in total.

A script run counts the triangles it builds and its edits add, up to 40,851,060 in total. [Claude tools](claude-tools.md#triangles) has the reasons for these limits. A loaded design keeps its own normals until you tell Drydock to change them.

`setEffectIntensity(faces, value, at?)` sets how strongly the surface effect shows at the corners of the faces. It's 1 unless a corner has another value.

`projectPartUV` maps UVs with the game designer's planar, cylindrical and spherical projections, and its numbers match the game's exactly.

On the command line, `soh import` imports a model as Hull or Mesh parts, into a new design or a copy of an existing one. `soh fit` scores how well a design's outline matches drawings of the ship. `soh render` draws the design. The full list of commands is below. The import smooths by crease angle (`--crease`). Changing the shading of existing parts and texture projection are library-only.

`soh check --shape` adds shape notes. In the library, `checkDesign(design, { shapeNotes: true })` does the same. Its other option, `exactCompressed: false`, gives a quick figure for the compressed size of a large design. It refuses any other option. The notes find faces lit from behind, collapsed and sliver faces, T-junctions in hulls, void shells the game's inside test reads wrong, ragged seams, thin wedges, flat bands on a smooth part, and breaks in the light. (The inside test is how the game decides whether a point is inside a void.)

The [Blender workflow](blender-workflow.md) shows how to build a hull in plain Blender and import it into a design, from setting up the scene to loading the design in the game.

## soh command line

The `soh` command-line tool runs from `packages/tools`:

```bash
cd packages/tools
npm run soh -- info path/to/Design.SoH
npm run soh -- check path/to/Design.SoH
```

Every command except `roundtrip` works on spacecraft only. Buildings aren't supported yet, so a building design is refused.

| Command | Description |
|---|---|
| `info <file>` | Summarizes a design: name, structure, streamlining and description (as the designer's Properties dialog shows them), type, parts by kind, format versions. |
| `check [--shape] <file>` | Runs the game's Finalize checks and the collision and pathing checks. For each problem it shows a reason, a fix, and the parts and points involved. `--shape` adds the shape notes: normals lit from behind, collapsed and sliver faces, T-junctions in hulls, void shells the game's inside test reads wrong, ragged seams, thin wedges, flat bands and breaks in the light. |
| `paths <file>` | Lists the walk paths and ladder paths, with their ends in meters and feet. |
| `render <file> <out.png> [--view v[,v...]]` | Draws the design to a PNG: one view, or a contact sheet when you give several. Or it draws from a camera with `--eye x,y,z --target x,y,z`. Other options set cutaways, overlays (voids, paths, problems), size, look, background, textures, lighting, empire colors, and door and gear states. `npm run soh -- help` lists them all. |
| `import <mesh> --out <design.SoH> [--into <design.SoH>] [--name <name>] [--units m\|ft\|<feet per unit>] [--up y\|z] [--target hull\|mesh] [--split] [--crease <deg>]` | Turns an OBJ, STL, glTF or glb model into Hull parts, or Mesh parts with `--target mesh`, in a new design. With `--into`, it goes into a copy of an existing design, written to `--out`. A new design is named after the model file, trimmed and cleaned into a name the game accepts; `--name` gives another. It first shows the triangles, the faces it turned, the parts and the memory, and refuses the import if it would push the design past the game's limits. For kit pieces, `--material <name>=<slot>`, `--self-illumination <name>=<0-1>`, `--opacity <name>=<0-1>`, `--group <name>`, `--normals file`, `--glow` and `--winding file` match the library options above. `--help` explains each option. |
| `place <design.SoH> --library <kit.SoH> --plan <placements.json> --out <design.SoH>` | Places interior kit pieces from a library design into a design, following a JSON plan. A piece is the set of library parts sharing a group name. It writes only `--out`, and writes nothing if it refuses a placement. `--help` explains the plan and how palette slots are copied. |
| `fit <design.SoH> --ref <view>=<png>... --length-ft <n> [--beam-ft <n>] [--height-ft <n>] [--out <dir>] [--parts hull\|hull+mesh]` | Scores how well the design's outline matches drawings of the ship, one view at a time. With `--out`, it writes an overlay for each view. Against a real drawing, even a perfect fit scores a little under 1.000, by an amount depending on the drawing's resolution. A kept piece under 15 % of the largest piece's size gets a warning naming the view and the piece; it may be a label or a stray mark, and it still counts in the score. `--help` explains this and each option. |
| `roundtrip <dir>` | Loads and re-saves every `.SoH` in a folder and its subfolders, and reports each file that doesn't come back byte for byte. On the archive's full `Blueprints` folder it reports the two item designs (`Items/Brain.SoH`, `Items/Lungs.SoH`) as not OK and exits with 1. That's expected, since item designs are out of scope. For a clean pass, run it on `Blueprints/Spacecraft` or `Blueprints/Buildings`. |
| `gate <Scout.SoH> <outdir> [--sample <file>] [--gear <file>]` | Writes the gate ships for checking this tool against the game. `--sample` adds Gate4, the named design re-saved with only its name changed. `--gear` names the ship with landing gear to build Gate11 from. Without `--gear`, Gate11 uses the archive file `Pirates/SeledonShipMilitary.SoH`, next to Scout's folder. |
| `gate --max <outdir>` | Rebuilds Gate14 and raises its detail step by step until it hits the game's first limit. It writes `limits.md` with each step's measurements and saves the last step under every limit as `Gate14-Max.SoH`, or nothing if no step stayed under them all. The output is for measuring, not for walking in the game. |
